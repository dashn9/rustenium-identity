// ---- Hardware fingerprint protection (deterministic, identity-seeded) ----
// Every value below is a pure function of (FP_SEED, sample index), so a persona's
// canvas/audio/text hashes are stable across sessions AND identical when a page
// renders the same thing twice (FP libs compare two passes) — while differing
// from the host machine's real hardware output and across identities.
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
  function fpSign(n) { return (fpHash(n) & 1) ? 1 : -1; }
  function clamp8(v) { return v < 0 ? 0 : (v > 255 ? 255 : v); }
  function strHash(s) {
    var h = 0x811c9dc5 >>> 0;
    for (var i = 0; i < s.length; i++) { h = Math.imul(h ^ s.charCodeAt(i), 0x01000193) >>> 0; }
    return h >>> 0;
  }

  // Install `fn` as a native-looking method on `proto[name]`.
  function define(proto, name, fn) {
    try {
      PropertyModifier.markNative(fn, name);
      Object.defineProperty(proto, name, {
        value: fn, writable: true, enumerable: true, configurable: true,
      });
    } catch (e) {}
  }

  // Perturb ~3% of pixels by ±1 on RGB (alpha untouched). Sub-perceptual, stable.
  function perturbPixels(data) {
    for (var i = 0; i < data.length; i += 4) {
      if (fpRand(i) < 0.03) {
        var s = fpSign(i + 1);
        data[i]     = clamp8(data[i]     + s);
        data[i + 1] = clamp8(data[i + 1] + s);
        data[i + 2] = clamp8(data[i + 2] + s);
      }
    }
  }

  // ---- Canvas 2D ----
  var Ctx2D = typeof CanvasRenderingContext2D !== 'undefined' ? CanvasRenderingContext2D : null;
  var OffCtx2D = typeof OffscreenCanvasRenderingContext2D !== 'undefined' ? OffscreenCanvasRenderingContext2D : null;
  // Capture the un-hooked reader so noisyClone() noises exactly once.
  var origGetImageData = Ctx2D ? Ctx2D.prototype.getImageData : null;

  function hookGetImageData(proto) {
    if (!proto || !proto.getImageData) return;
    var orig = proto.getImageData;
    define(proto, 'getImageData', function getImageData() {
      var img = orig.apply(this, arguments);
      try { perturbPixels(img.data); } catch (e) {}
      return img;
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
    perturbPixels(img.data);
    tctx.putImageData(img, 0, 0);
    return tmp;
  }

  if (typeof HTMLCanvasElement !== 'undefined' && origGetImageData) {
    var origToDataURL = HTMLCanvasElement.prototype.toDataURL;
    define(HTMLCanvasElement.prototype, 'toDataURL', function toDataURL() {
      try { return origToDataURL.apply(noisyClone(this), arguments); }
      catch (e) { return origToDataURL.apply(this, arguments); }
    });
    var origToBlob = HTMLCanvasElement.prototype.toBlob;
    define(HTMLCanvasElement.prototype, 'toBlob', function toBlob() {
      try { return origToBlob.apply(noisyClone(this), arguments); }
      catch (e) { return origToBlob.apply(this, arguments); }
    });
  }

  // ---- WebGL render output (readPixels) ----
  function hookReadPixels(target) {
    if (typeof target === 'undefined' || !target) return;
    var proto = target.prototype;
    var orig = proto.readPixels;
    define(proto, 'readPixels', function readPixels(x, y, width, height, format, type, pixels) {
      orig.apply(this, arguments);
      try {
        if (pixels && (pixels instanceof Uint8Array || pixels instanceof Uint8ClampedArray)) {
          for (var i = 0; i < pixels.length; i += 4) {
            if (fpRand(i) < 0.03) {
              var s = fpSign(i + 1);
              pixels[i]     = clamp8(pixels[i]     + s);
              pixels[i + 1] = clamp8(pixels[i + 1] + s);
              pixels[i + 2] = clamp8(pixels[i + 2] + s);
            }
          }
        }
      } catch (e) {}
    });
  }
  hookReadPixels(typeof WebGLRenderingContext !== 'undefined' ? WebGLRenderingContext : null);
  hookReadPixels(typeof WebGL2RenderingContext !== 'undefined' ? WebGL2RenderingContext : null);

  // ---- AudioContext ----
  if (typeof AudioBuffer !== 'undefined') {
    var noisedBuffers = new WeakSet();
    var origGetChannelData = AudioBuffer.prototype.getChannelData;
    define(AudioBuffer.prototype, 'getChannelData', function getChannelData() {
      var data = origGetChannelData.apply(this, arguments);
      try {
        // getChannelData hands back the live array; noise once so repeat calls
        // stay consistent and noise never compounds.
        if (!noisedBuffers.has(data)) {
          for (var i = 0; i < data.length; i++) {
            data[i] = data[i] + (fpRand(i) - 0.5) * 1e-7;
          }
          noisedBuffers.add(data);
        }
      } catch (e) {}
      return data;
    });
  }
  if (typeof AnalyserNode !== 'undefined') {
    var origGFFD = AnalyserNode.prototype.getFloatFrequencyData;
    define(AnalyserNode.prototype, 'getFloatFrequencyData', function getFloatFrequencyData(array) {
      origGFFD.apply(this, arguments);
      try {
        for (var i = 0; i < array.length; i++) { array[i] = array[i] + (fpRand(i) - 0.5) * 1e-4; }
      } catch (e) {}
    });
  }

  // ---- Text metrics (font fingerprint) ----
  // Perturbs absolute text metrics so metric-hash fingerprints (CreepJS text/emoji,
  // FingerprintJS canvas-font) differ from the host. NOTE: this does not hide the
  // installed-font *set* — equal-width fallbacks stay equal — which is not solvable
  // from JS without breaking real rendering (needs OS/profile-level font control).
  if (Ctx2D) {
    var origMeasureText = Ctx2D.prototype.measureText;
    define(Ctx2D.prototype, 'measureText', function measureText(text) {
      var m = origMeasureText.apply(this, arguments);
      try {
        var key = strHash('' + text + '|' + this.font);
        var noise = (fpRand(key) - 0.5) * 0.0004 * (m.width || 1);
        Object.defineProperty(m, 'width', { value: m.width + noise, configurable: true, enumerable: true });
      } catch (e) {}
      return m;
    });
  }
  if (typeof Element !== 'undefined' && typeof DOMRect !== 'undefined') {
    var origGBCR = Element.prototype.getBoundingClientRect;
    define(Element.prototype, 'getBoundingClientRect', function getBoundingClientRect() {
      var r = origGBCR.apply(this, arguments);
      try {
        var key = strHash(r.width + 'x' + r.height);
        var nw = (fpRand(key) - 0.5) * 0.0004 * (r.width || 1);
        var nh = (fpRand(key + 1) - 0.5) * 0.0004 * (r.height || 1);
        if (nw || nh) { return new DOMRect(r.x, r.y, r.width + nw, r.height + nh); }
      } catch (e) {}
      return r;
    });
  }
})();
