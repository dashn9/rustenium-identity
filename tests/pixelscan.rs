//! Pixelscan — fingerprint consistency, and the browser-version check.
//!
//! Pixelscan scores server-side. The page ships a collector (`fptc.min.js`) that
//! hashes thirteen vectors — audio, canvasHash, fonts, hardwareConcurrency,
//! language, navigatorPlatform, screenResolution, secCh, timezone, ua, webDriver,
//! webglHash, webglMeta — posts them with the request headers, and renders
//! whatever the API decides. So the reason for a verdict is in the traffic, not
//! in the DOM, which is why every test here dumps it.
//!
//! `secCh` is `getHighEntropyValues(['architecture','bitness','brands','mobile',
//! 'model','platform','platformVersion','uaFullVersion'])`. That is the pairing
//! `browser_version_matches_the_binary` guards: the UA and the client hints carry
//! the persona's version while the engine underneath is whatever Chrome the host
//! actually runs, and pixelscan ships explicit checks for "outdated browser
//! versions" and "non-original Chrome browsers".
//!
//! `cargo test --test pixelscan -- --ignored --nocapture`

mod common;

use common::{Detector, dump};
use std::time::Duration;

/// Overridable: pixelscan serves the same scan at more than one path.
fn url() -> String {
    std::env::var("PIXELSCAN_URL").unwrap_or_else(|_| "https://pixelscan.net/fingerprint-check".into())
}

/// The FAQ at the bottom of the page contains the word "consistent", so matching
/// on vocabulary alone reports ready while the scan is still running. The panels
/// say "Collecting Data…" until the API answers; their absence is the real
/// signal.
/// Readiness has to mean "the scan ran", not "the page has words on it".
///
/// Matching on vocabulary reports ready before anything has happened — the FAQ at
/// the bottom contains "consistent", and an empty panel contains nothing. The
/// only honest signal is pixelscan's own API answering: `/s/api/cbv` carries the
/// browser-version verdict and is the last of the scan calls to land.
const READY: &str = r#"(() => {
    const seen = (window.__net || []).some((n) => String(n.url).includes('/s/api/cbv'));
    const t = document.body ? document.body.innerText : '';
    return (seen && !/collecting data/i.test(t)) ? 'yes' : 'no';
})()"#;

/// Every row that carries a judgement, plus the API bodies behind them.
const SCRAPE: &str = r#"(() => {
  const rows = [];
  for (const el of document.querySelectorAll('*')) {
    if (el.children.length) continue;
    const t = (el.textContent || '').trim();
    if (!t || t.length > 90) continue;
    if (!/inconsisten|consisten|mismatch|detected|spoof|masking|integrity|outdated|version/i.test(t)) continue;
    let ctx = el, hops = 0;
    while (ctx.parentElement && hops < 3 && (ctx.innerText || '').trim().length < 60) {
      ctx = ctx.parentElement; hops++;
    }
    const line = (ctx.innerText || '').trim().split('\n').map((s) => s.trim()).filter(Boolean).join(' | ');
    if (line && !rows.includes(line)) rows.push(line.slice(0, 200));
  }
  return JSON.stringify({ rows, bodyHead: (document.body.innerText || '').slice(0, 1200) });
})()"#;

/// What the collector reports about the version, from the same APIs it uses.
const VERSION: &str = r#"(async () => {
  const out = { userAgent: navigator.userAgent };
  try {
    out.secCh = await navigator.userAgentData.getHighEntropyValues(
      ['architecture', 'bitness', 'brands', 'mobile', 'model', 'platform', 'platformVersion', 'uaFullVersion']);
  } catch (e) { out.secChErr = String(e); }
  // Engine-side version tells, which no UA rewrite can move.
  out.engine = {
    // each of these landed in a specific Chromium release
    v110_hasSharedStorage: 'sharedStorage' in window,
    v117_cssRelativeColor: CSS.supports('color: rgb(from red r g b)'),
    v121_hasScrollend: 'onscrollend' in window,
    v125_cssAnchor: CSS.supports('anchor-name: --a'),
    v128_hasScheduler: 'scheduler' in window && 'yield' in (window.scheduler || {}),
    v133_cssIfFunction: CSS.supports('width: if(style(--x: 1): 1px; else: 2px)'),
    v140_hasMomentaryPressure: 'PressureObserver' in window,
  };
  return JSON.stringify(out);
})()"#;

#[tokio::test]
#[ignore = "launches a browser and hits the network"]
async fn fingerprint_is_consistent() {
    let mut d = Detector::open(1, &url()).await;

    if !d.wait_until(READY, Duration::from_secs(120)).await {
        println!("WARNING: pixelscan never settled; it may be blocking the session");
    }
    tokio::time::sleep(Duration::from_secs(5)).await;

    let report = d.eval(SCRAPE).await;
    dump("pixelscan rows", &report);
    let traffic = d.traffic().await;
    dump("traffic", &traffic);
    d.close().await;

    assert!(
        traffic.as_array().is_some_and(|a| a
            .iter()
            .any(|n| n["url"].as_str().is_some_and(|u| u.contains("/s/api/")))),
        "pixelscan's API never answered — the scan did not run, so this proves nothing"
    );

    let body = report["bodyHead"].as_str().unwrap_or("");
    assert!(
        !body.to_lowercase().contains("inconsistent"),
        "pixelscan called the fingerprint inconsistent; the reason is in the traffic dump above"
    );
}

/// The persona's claimed Chromium major must match the binary actually running.
///
/// `IdentitySession::launch` warns about this and deliberately does not correct
/// it — the identity is the source of truth, so a mismatch means the catalogue
/// entry is stale rather than that the launch should rewrite the persona. This
/// test is what turns that warning into a failure.
#[tokio::test]
#[ignore = "launches a browser and hits the network"]
async fn browser_version_matches_the_binary() {
    let mut d = Detector::open(1, &url()).await;
    d.wait_until(READY, Duration::from_secs(120)).await;

    let v = d.eval_async(VERSION).await;
    dump("version surfaces", &v);
    let report = d.eval(SCRAPE).await;
    dump("pixelscan rows", &report);
    let traffic = d.traffic().await;
    dump("traffic", &traffic);
    d.close().await;

    let ua = v["userAgent"].as_str().unwrap_or_default();
    assert!(!ua.is_empty(), "could not read navigator.userAgent — the probe returned {v}");
    let ua_major: u32 = ua
        .split("Chrome/")
        .nth(1)
        .and_then(|s| s.split('.').next())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);

    let hint_major: u32 = v["secCh"]["uaFullVersion"]
        .as_str()
        .and_then(|s| s.split('.').next())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);

    // `/s/api/cbv` is pixelscan's own verdict on the version, and it is far more
    // specific than anything the page renders:
    //   {"match":false,"minorMatch":false,"majorMatch":false,
    //    "isLatest":false,"latestVersion":"151.0.7922","legitimate":true}
    // `legitimate` says the version is a real Chrome release; `majorMatch` says
    // whether it is the current one.
    let cbv = traffic
        .as_array()
        .into_iter()
        .flatten()
        .find(|n| n["url"].as_str().is_some_and(|u| u.ends_with("/s/api/cbv")))
        .and_then(|n| n["res"].as_str())
        .and_then(|r| serde_json::from_str::<serde_json::Value>(r).ok());

    if let Some(cbv) = cbv {
        println!("pixelscan cbv: {}", cbv["value"]);
        let v = &cbv["value"];
        assert_eq!(
            v["legitimate"].as_bool(),
            Some(true),
            "pixelscan does not recognise the claimed version as a real Chrome release"
        );
        assert_eq!(
            v["majorMatch"].as_bool(),
            Some(true),
            "pixelscan: the persona claims a Chromium major that is not current \
             (it reports latestVersion {}). Bump rustenium's downloader::CHROME_VERSION \
             and this catalogue together — claiming the current major on an older \
             binary just moves the contradiction to feature detection.",
            v["latestVersion"],
        );
    } else {
        println!("WARNING: pixelscan's /s/api/cbv response was not captured");
    }

    assert!(
        ua_major > 0 && hint_major > 0,
        "could not parse a version from either surface (UA {ua_major}, hint {hint_major})"
    );
    println!("UA major {ua_major}, uaFullVersion major {hint_major}");
    assert_eq!(
        ua_major, hint_major,
        "the UA claims Chrome {ua_major} while the uaFullVersion client hint says \
         {hint_major}. getHighEntropyValues is read directly by pixelscan's collector."
    );

    // The engine leaks its own release range regardless of what the UA says.
    let engine = &v["engine"];
    println!("engine feature probes: {engine}");
    if ua_major < 140 {
        assert_ne!(
            engine["v140_hasMomentaryPressure"].as_bool(),
            Some(true),
            "the persona claims Chrome {ua_major} but the engine has APIs from 140+. \
             Update the preset's browser_version to the Chromium being shipped."
        );
    }
}

/// The three inputs pixelscan hashes into `ah` (it calls this `legitimateHash`).
///
/// From chunk 230, unobfuscated:
/// ```js
/// const R = X.hashStr(d?.join() ?? "");
/// const j = X.hashStr(F && P ? P.filter(te => te.name.startsWith("Google ")).join() : "");
/// const $ = []; for (const te in navigator) $.push(te);
/// const Y = X.hashStr($.join());
/// legitimateHash = [R, Y, j].join("")
/// ```
/// `hashStr` is MD5. So this is not a version check at all — it is a check on
/// what a real Chrome build exposes.
const LEGITIMATE_INPUTS: &str = r#"(() => {
  const props = [];
  for (const k in navigator) props.push(k);
  let voices = [];
  try {
    voices = (speechSynthesis.getVoices() || [])
      .filter((v) => v.name && v.name.startsWith('Google '))
      .map((v) => v.name);
  } catch (e) {}
  let fp = { exists: false, features: [], allowed: [] };
  try {
    const d = document;
    fp.exists = !!d.featurePolicy;
    if (d.featurePolicy) {
      fp.features = d.featurePolicy.features ? d.featurePolicy.features() : [];
      fp.allowed = d.featurePolicy.allowedFeatures ? d.featurePolicy.allowedFeatures() : [];
    }
    fp.permissionsPolicy = !!d.permissionsPolicy;
  } catch (e) { fp.err = String(e); }
  return JSON.stringify({
    featurePolicy: fp,
    featurePolicyCount: (fp.features || []).length,
    navigatorProps: props.join(),
    navigatorPropCount: props.length,
    googleVoices: voices.join(),
    googleVoiceCount: voices.length,
  });
})()"#;

#[tokio::test]
#[ignore = "launches a browser"]
async fn legitimate_hash_inputs() {
    let mut d = Detector::open(1, "about:blank").await;
    let r = d.eval(LEGITIMATE_INPUTS).await;
    d.close().await;
    println!("featurePolicy: {}", r["featurePolicy"]);
    println!("featurePolicyCount: {}", r["featurePolicyCount"]);
    println!("navigator props ({}): {}", r["navigatorPropCount"], r["navigatorProps"]);
    println!("google voices  ({}): {}", r["googleVoiceCount"], r["googleVoices"]);
}
