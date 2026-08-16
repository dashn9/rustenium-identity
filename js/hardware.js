// ---- Hardware fingerprint protection (deterministic, identity-seeded) ----
// Every value below is a pure function of (FP_SEED, sample index), so a persona's
// canvas and text metrics are stable across sessions AND identical when a page
// renders the same thing twice (FP libs compare two passes) — while differing
// from the host machine's real output and across identities.
//
// Every hook goes through PropertyModifier.spoofMethod so the replacement keeps a
// native shape; these exact methods (getImageData, toDataURL, toBlob, readPixels,
// measureText) are the ones prototype auditors hash to attribute a fingerprint to
// a specific tool.
//
// Two surfaces are deliberately left alone, each documented at its former site:
// audio, and element geometry. Both are checked against exact known-good values,
// so perturbing them is visible without buying meaningful unlinkability.
(function () {
  var FP_SEED = ({{FP_SEED}}) >>> 0;

  // Integer avalanche hash -> u32, deterministic for (seed, n).
  function fpHash(n) {
    var h = (FP_SEED ^ (n >>> 0)) >>> 0;
    h = Math.imul(h ^ (h >>> 16), 0x45d9f3b) >>> 0;
    h = Math.imul(h ^ (h >>> 16), 0x45d9f3b) >>> 0;
    return (h ^ (h >>> 16)) >>> 0;
  }
  function fpRand(n) { return fpHash(n) / 4294967296; }   // [0,1)
  function strHash(s) {
    var h = 0x811c9dc5 >>> 0;
    for (var i = 0; i < s.length; i++) { h = Math.imul(h ^ s.charCodeAt(i), 0x01000193) >>> 0; }
    return h >>> 0;
  }

  var hook = PropertyModifier.spoofMethod;

  // Perturb by ±1 on RGB, but ONLY on pixels that already differ from their left
  // neighbour and are not fully transparent.
  //
  // This restriction is the whole ballgame. Noising unconditionally breaks two
  // invariants that hold on every real GPU, and both are one-line probes:
  //   * a solid fillRect must read back perfectly uniform
  //   * an untouched canvas must be entirely zero
  // Speckling either one is a far louder signal than the true canvas hash ever was.
  // Antialiased glyph edges — where essentially all the fingerprint entropy lives —
  // do vary from their neighbours, so the hash still moves off the host's value.
  //
  // The comparison uses the ORIGINAL neighbour value (tracked in prev*), not the
  // possibly-already-noised buffer, so the result is independent of scan order.
  // Canvases too small to carry hardware entropy are left untouched.
  //
  // Detectors use a tiny fixed render (a 2x2 with an antialiased arc) precisely
  // BECAUSE it is low entropy — the result is identical on every machine of a
  // given engine, which is what makes a known-good lookup table possible. Noising
  // it therefore cannot help unlinkability, and can only move the value off the
  // table, which is itself the signal. The real fingerprint lives in large text
  // and emoji renders, which are well above this threshold.
  var MIN_ENTROPY_PIXELS = 16 * 16;

  function perturbImage(data, width, height) {
    if (!width || !height) return;
    if (width * height < MIN_ENTROPY_PIXELS) return;
    for (var y = 0; y < height; y++) {
      var pr = -1, pg = -1, pb = -1, pa = -1;
      for (var x = 0; x < width; x++) {
        var i = (y * width + x) * 4;
        var r = data[i], g = data[i + 1], b = data[i + 2], a = data[i + 3];
        // Fully-opaque only. Canvas stores pixels premultiplied; getImageData
        // un-premultiplies and putImageData re-premultiplies, and for alpha<255
        // that round-trip is lossy — a forced bit would not survive it, so an
        // encode/decode cycle would disagree with a direct read. At alpha 255 the
        // conversion is exact. Fingerprint canvases draw text over a filled
        // background, so the antialiased glyph pixels that carry the entropy are
        // opaque blends and remain eligible.
        var varies = x > 0 && (r !== pr || g !== pg || b !== pb || a !== pa);
        if (varies && a === 255) {
          // Force the low bit to a deterministic function of position instead of
          // adding ±1. Both change the pixel by at most one level, but forcing is
          // IDEMPOTENT: re-applying it is a no-op. That matters because a canvas
          // can be read back twice through different paths — e.g. encode with
          // toDataURL, decode, draw, then getImageData — and additive noise would
          // accumulate, making the round-trip differ from the direct read. On real
          // hardware a PNG round-trip is lossless and those two agree exactly.
          //
          // Eligibility is stable under re-application: a uniform run is skipped
          // and stays uniform, so no new pixel ever becomes eligible on a later pass.
          data[i]     = (r & 0xFE) | (fpHash(i) & 1);
          data[i + 1] = (g & 0xFE) | (fpHash(i + 1) & 1);
          data[i + 2] = (b & 0xFE) | (fpHash(i + 2) & 1);
        }
        pr = r; pg = g; pb = b; pa = a;
      }
    }
  }

  // ---- Canvas 2D ----
  var Ctx2D = typeof CanvasRenderingContext2D !== 'undefined' ? CanvasRenderingContext2D : null;
  var OffCtx2D = typeof OffscreenCanvasRenderingContext2D !== 'undefined' ? OffscreenCanvasRenderingContext2D : null;
  // Capture the un-hooked reader so noisyClone() noises exactly once.
  var origGetImageData = Ctx2D ? Ctx2D.prototype.getImageData : null;

  function hookGetImageData(proto) {
    if (!proto) return;
    hook(proto, 'getImageData', function (orig) {
      return function getImageData() {
        var img = orig.apply(this, arguments);
        try { perturbImage(img.data, img.width, img.height); } catch (e) {}
        return img;
      };
    });
  }
  hookGetImageData(Ctx2D && Ctx2D.prototype);
  hookGetImageData(OffCtx2D && OffCtx2D.prototype);

  // Encode a noised copy so the source canvas is never mutated. drawImage works for
  // both 2D and WebGL source canvases, so this also covers WebGL toDataURL.
  function noisyClone(canvas) {
    var w = canvas.width, h = canvas.height;
    var tmp = (typeof OffscreenCanvas !== 'undefined' && canvas instanceof OffscreenCanvas)
      ? new OffscreenCanvas(w, h)
      : document.createElement('canvas');
    tmp.width = w; tmp.height = h;
    var tctx = tmp.getContext('2d');
    tctx.drawImage(canvas, 0, 0);
    var img = origGetImageData.call(tctx, 0, 0, w, h);
    perturbImage(img.data, w, h);
    tctx.putImageData(img, 0, 0);
    return tmp;
  }

  if (typeof HTMLCanvasElement !== 'undefined' && origGetImageData) {
    hook(HTMLCanvasElement.prototype, 'toDataURL', function (orig) {
      return function toDataURL() {
        try { return orig.apply(noisyClone(this), arguments); }
        catch (e) { return orig.apply(this, arguments); }
      };
    });
    hook(HTMLCanvasElement.prototype, 'toBlob', function (orig) {
      return function toBlob() {
        try { return orig.apply(noisyClone(this), arguments); }
        catch (e) { return orig.apply(this, arguments); }
      };
    });
  }
  // OffscreenCanvas has its own encode path; without this it reads back unnoised
  // while the 2D context reads back noised, which is its own inconsistency.
  if (typeof OffscreenCanvas !== 'undefined' && origGetImageData) {
    hook(OffscreenCanvas.prototype, 'convertToBlob', function (orig) {
      return function convertToBlob() {
        try { return orig.apply(noisyClone(this), arguments); }
        catch (e) { return orig.apply(this, arguments); }
      };
    });
  }

  // ---- WebGL render output (readPixels) ----
  function hookReadPixels(target) {
    if (typeof target === 'undefined' || !target) return;
    hook(target.prototype, 'readPixels', function (orig) {
      return function readPixels(x, y, width, height, format, type, pixels) {
        orig.apply(this, arguments);
        try {
          // Same edge-only rule as the 2D path — a WebGL clear to a flat colour
          // must read back flat, and RGBA/UNSIGNED_BYTE is the only layout where
          // the 4-bytes-per-pixel walk is valid.
          if (pixels && (pixels instanceof Uint8Array || pixels instanceof Uint8ClampedArray) &&
              format === 6408 /* RGBA */ && type === 5121 /* UNSIGNED_BYTE */) {
            perturbImage(pixels, width, height);
          }
        } catch (e) {}
      };
    });
  }
  hookReadPixels(typeof WebGLRenderingContext !== 'undefined' ? WebGLRenderingContext : null);
  hookReadPixels(typeof WebGL2RenderingContext !== 'undefined' ? WebGL2RenderingContext : null);

  // ---- AudioContext: deliberately NOT spoofed ----
  // Removed after measurement. Detectors hold a table of known-good channel sums
  // per compressor gain, and this machine's natural sum is already in it
  // (124.04347527516074, one of 14 for its gain). Any perturbation lands between
  // known values, and the value is then rendered as a character-level diff against
  // the nearest one — the divergence is displayed digit by digit.
  //
  // The table is small precisely because audio carries little entropy: a handful of
  // legitimate sums covers every machine on an engine. So noising it buys almost no
  // unlinkability while making the value visibly non-standard, which is the same
  // trade the low-entropy canvas skip refuses.
  //
  // Snapping to a *different* known sum would in principle give both — differing
  // from the host while staying in the table — but `includes()` compares floats
  // exactly, and scaling a buffer cannot reliably land a reduce() on a specific
  // float. Not worth the fragility.
  //
  // Removing the hooks also removes what they dragged in: the rendered-buffer
  // WeakSet, the startRendering hook, and the copyFromChannel hook that existed
  // only to stay consistent with the noise.

  // ---- Text metrics (font fingerprint) ----
  // Perturbs absolute text metrics so metric-hash fingerprints differ from the host.
  // The noise is applied on TextMetrics.prototype.width rather than as an own property
  // on the returned object: natively `width` lives on the prototype, so a shadowing
  // own property would make Object.getOwnPropertyNames(metrics) non-empty — a one-line
  // tell. NOTE: this does not hide the installed-font *set* — equal-width fallbacks
  // stay equal — which is not solvable from JS without breaking real rendering.
  if (Ctx2D && typeof TextMetrics !== 'undefined') {
    var metricNoise = new WeakMap();
    hook(Ctx2D.prototype, 'measureText', function (orig) {
      return function measureText(text) {
        var m = orig.apply(this, arguments);
        try { metricNoise.set(m, strHash('' + text + '|' + this.font)); } catch (e) {}
        return m;
      };
    });
    PropertyModifier.spoofAccessor(TextMetrics.prototype, 'width', function (real, self) {
      var key = metricNoise.get(self);
      if (key === undefined) return real;
      return real + (fpRand(key) - 0.5) * 0.0004 * (real || 1);
    });
  }

  // ---- Element geometry: deliberately NOT spoofed ----
  // Removed after testing: DOMRect noise is reliably detected, and the checks use
  // exact equality so there is no safe margin.
  //
  //   * `right - left == width` (and bottom/top, right/x, bottom/y) is asserted on
  //     every rect. Noising width and right but not left means the two sides are
  //     computed by different float paths and disagree in the last ULP — flagged as
  //     "failed math calculation". Deriving all eight fields from one noised value
  //     does not fix it either, because float subtraction is not associative.
  //   * Two identically-sized elements must yield identical left/right. Any noise
  //     keyed on position breaks that ("equal elements mismatch"); noise not keyed
  //     on position is trivially averaged out.
  //
  // Real rect entropy comes from font metrics, zoom and devicePixelRatio, which are
  // browser-level settings (Emulation.setDeviceMetricsOverride, font config). Set
  // there, every rect stays internally consistent because the browser computed it.
})();
