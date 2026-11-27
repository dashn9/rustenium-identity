use crate::identity::{Browser, Identity, Os};

const PROPERTY_MODIFIER_JS: &str = include_str!("../../js/property_modifier.js");
const MAIN_WORLD_JS: &str = include_str!("../../js/main_world.js");
const HARDWARE_JS: &str = include_str!("../../js/hardware.js");
const WORKER_SCOPE_JS: &str = include_str!("../../js/worker_scope.js");
const BROWSER_CHROME_JS: &str = include_str!("../../js/browser_chrome.js");
const BROWSER_SAFARI_JS: &str = include_str!("../../js/browser_safari.js");
const BROWSER_EDGE_JS: &str = include_str!("../../js/browser_edge.js");

/// Build the full stealth bootstrap JS string with identity values substituted.
/// None when nothing is set, so nothing (not even the toString hook) is injected.
pub fn build_stealth_script(identity: &Identity) -> Option<String> {
    let persona = identity.ua_persona();
    let seed = fingerprint_seed(identity);
    if identity.memory.is_none() {
        tracing::info!("device memory not spoofed");
    }
    if identity.gpu.is_none() {
        tracing::info!("webgl not spoofed");
    }
    if identity.history_count.is_none() {
        tracing::info!("history length not spoofed");
    }
    if !identity.has_battery {
        tracing::info!("battery not spoofed");
    }
    if seed.is_none() {
        tracing::info!("canvas and font noise not applied: a seed field is unset");
    }
    if persona.is_none()
        && identity.hardware_concurrency.is_none()
        && identity.memory.is_none()
        && identity.gpu.is_none()
        && identity.history_count.is_none()
        && !identity.has_battery
        && seed.is_none()
    {
        return None;
    }

    // On battery: not charging, about 5 hours left at full charge.
    let battery_percentage: u32 = rand::random_range(20..=99);
    let discharging_time = battery_percentage * 180;

    // The trailing `;` is load-bearing. This block is followed by another IIFE, and
    // ASI never inserts a semicolon before `(` — without it the two parse as
    // `(function(){...})()(function(){...})()`, which calls this one's `undefined`
    // result and throws. That killed every patch after this point, hardware.js
    // included, and was invisible: an exception inside a CDP init script does not
    // reach window.onerror.
    let history_block = match identity.history_count {
        Some(count) => format!(
            r#"(function() {{
  var historyCount = {};
  for (var n = 0; n < historyCount; ++n) {{
    if (window.history.length >= historyCount) break;
    window.history.pushState(null, '');
  }}
}})();"#,
            count
        ),
        None => String::new(),
    };

    // On iOS all browsers use WebKit — use Safari block regardless of browser enum
    let browser_block = match persona {
        None => String::new(),
        Some(p) if matches!(p.os, Os::Ios) => BROWSER_SAFARI_JS.to_string(),
        Some(p) => match p.browser {
            Browser::Chrome => BROWSER_CHROME_JS.to_string(),
            Browser::Safari => BROWSER_SAFARI_JS.to_string(),
            Browser::Edge => BROWSER_EDGE_JS.to_string(),
        },
    };

    // Substitutions shared by the main-world and worker-scope templates. The two
    // must agree exactly — a value that differs between the page and a worker is
    // trivially detectable by comparing them. Unset is "" or 0; the JS skips those.
    let gpu = identity.gpu.as_ref();
    let shared: [(&str, String); 6] = [
        ("{{NAVIGATOR_PLATFORM}}", persona.map(|p| escape_js(p.platform.navigator_platform.as_str())).unwrap_or_default()),
        ("{{HARDWARE_CONCURRENCY}}", identity.hardware_concurrency.unwrap_or(0).to_string()),
        ("{{MEMORY}}", identity.memory.unwrap_or(0).to_string()),
        ("{{WEBGL_VENDOR}}", gpu.map(|g| escape_js(&g.webgl_vendor)).unwrap_or_default()),
        ("{{WEBGL_RENDERER}}", gpu.map(|g| escape_js(&g.webgl_renderer)).unwrap_or_default()),
        // Empty on failure; worker_scope.js then leaves the native UA in place.
        ("{{USER_AGENT}}", crate::ua::build_user_agent(identity).map(|s| escape_js(&s)).unwrap_or_default()),
    ];
    let apply = |src: &str| {
        shared.iter().fold(src.to_string(), |acc, (key, val)| acc.replace(key, val))
    };

    let script = apply(MAIN_WORLD_JS)
        .replace("{{HISTORY_BLOCK}}", &history_block)
        .replace("{{HAS_BATTERY}}", &identity.has_battery.to_string())
        .replace("{{CHARGING}}", "false")
        .replace("{{CHARGING_TIME}}", "Infinity")
        .replace("{{DISCHARGING_TIME}}", &discharging_time.to_string())
        .replace("{{BATTERY_PERCENTAGE}}", &battery_percentage.to_string())
        .replace("{{BROWSER_BLOCK}}", &browser_block);

    // Canvas and font noise; only when every seed field is set.
    let hardware = seed
        .map(|seed| HARDWARE_JS.replace("{{FP_SEED}}", &seed.to_string()))
        .unwrap_or_default();

    // Wrap in an IIFE so PropertyModifier and the browser-block locals never
    // become global lexical bindings (otherwise page scripts could detect them).
    //
    // Fragments are joined with a bare `;` (an empty statement) so that a fragment
    // ending in an expression can never swallow the IIFE that opens the next one.
    Some(format!(
        "(function() {{\n{}\n;\n{}\n;\n{}\n}})();",
        PROPERTY_MODIFIER_JS, script, hardware
    ))
}

/// The worker-scope counterpart of `build_stealth_script`.
///
/// Workers are separate targets with separate realms and their own intrinsics, so
/// they need their own copy of PropertyModifier. They also need a *different*
/// script: worker scope has no `window`, no `document`, and no `Navigator` — the
/// interface is `WorkerNavigator` — so the main-world script throws on its first
/// statement there.
///
/// Delivered by CDP: auto-attach freezes each worker before it runs anything and
/// this is evaluated into it. That replaced an earlier approach that patched the
/// `Worker` constructor to re-host workers from a blob: URL — which could not
/// reach service workers at all (the platform rejects blob: for `register()`) and
/// left a trail to cover up (`WorkerLocation`, a `MessageEvent.data` rewrite).
pub fn build_worker_script(identity: &Identity) -> Option<String> {
    let persona = identity.ua_persona();
    if persona.is_none()
        && identity.hardware_concurrency.is_none()
        && identity.memory.is_none()
        && identity.gpu.is_none()
    {
        return None;
    }
    let gpu = identity.gpu.as_ref();
    let shared: [(&str, String); 6] = [
        ("{{NAVIGATOR_PLATFORM}}", persona.map(|p| escape_js(p.platform.navigator_platform.as_str())).unwrap_or_default()),
        ("{{HARDWARE_CONCURRENCY}}", identity.hardware_concurrency.unwrap_or(0).to_string()),
        ("{{MEMORY}}", identity.memory.unwrap_or(0).to_string()),
        ("{{WEBGL_VENDOR}}", gpu.map(|g| escape_js(&g.webgl_vendor)).unwrap_or_default()),
        ("{{WEBGL_RENDERER}}", gpu.map(|g| escape_js(&g.webgl_renderer)).unwrap_or_default()),
        ("{{USER_AGENT}}", crate::ua::build_user_agent(identity).map(|s| escape_js(&s)).unwrap_or_default()),
    ];
    let worker_scope = shared
        .iter()
        .fold(WORKER_SCOPE_JS.to_string(), |acc, (key, val)| acc.replace(key, val));

    Some(format!(
        "(function() {{\n{}\n;\n{}\n}})();",
        PROPERTY_MODIFIER_JS, worker_scope
    ))
}

/// Stable seed for the canvas and font noise; None if any field it hashes is unset.
pub(crate) fn fingerprint_seed(identity: &Identity) -> Option<u32> {
    let os = identity.os.as_ref()?;
    let os_version = identity.os_version.as_ref()?;
    let gpu = identity.gpu.as_ref()?;
    let screen = identity.screen.as_ref()?;
    let hardware_concurrency = identity.hardware_concurrency?;
    let memory = identity.memory?;
    let platform = identity.platform.as_ref()?;
    let material = format!(
        "{:?}|{}|{}|{}|{}|{}x{}|{}|{}|{}",
        os,
        os_version,
        gpu.webgl_vendor,
        gpu.webgl_renderer,
        identity.id.unwrap_or(0),
        screen.original_width,
        screen.original_height,
        hardware_concurrency,
        memory,
        platform.navigator_platform.as_str(),
    );
    // FNV-1a (32-bit).
    let mut h: u32 = 0x811c_9dc5;
    for b in material.as_bytes() {
        h ^= *b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    Some(h)
}

fn escape_js(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}
