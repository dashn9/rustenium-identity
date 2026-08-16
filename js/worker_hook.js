// Re-host same-origin classic workers from a blob: URL that runs worker_scope.js
// first, then importScripts() the original. Without this the worker realm reports
// the host machine's real values while the main thread reports the persona's — and
// the mismatch is a single equality check away.
(function () {
  var SRC = {{WORKER_SCOPE_SRC}};

  function wrap(source) {
    var abs = new URL(source, location.href);
    // Cross-origin workers can't be constructed anyway, and a blob: worker would
    // change the origin, so pass anything non-same-origin straight through.
    if (abs.origin !== location.origin) return null;
    var body = '(function(__url){' + SRC + '})(' + JSON.stringify(abs.href) + ');\n' +
      'importScripts(' + JSON.stringify(abs.href) + ');';
    return URL.createObjectURL(new Blob([body], { type: 'text/javascript' }));
  }

  function hookConstructor(name) {
    var Orig = self[name];
    if (typeof Orig !== 'function') return;
    // A Proxy rather than a native-shaped function: constructors need [[Construct]],
    // which method shorthand deliberately lacks. Forwarding everything keeps the
    // real .prototype, so `worker.__proto__.constructor.name === 'Worker'` still
    // holds and Function.prototype.toString still reports the target as native.
    // Function.prototype.toString on a Proxy yields the generic
    // "function () { [native code] }"; register it so it names the constructor
    // exactly as the real one does.
    self[name] = PropertyModifier.markNative(new Proxy(Orig, {
      construct: function (target, args, newTarget) {
        try {
          var src = args[0];
          var opts = args[1];
          var isUrl = typeof src === 'string' || (typeof URL !== 'undefined' && src instanceof URL);
          // Module workers have their own import graph; importScripts() is not
          // available to them, so leave those alone rather than break them.
          if (isUrl && (!opts || opts.type !== 'module')) {
            var blobUrl = wrap(src);
            if (blobUrl) {
              args = Array.prototype.slice.call(args);
              args[0] = blobUrl;
            }
          }
        } catch (e) {}
        return Reflect.construct(target, args, newTarget);
      },
    }), name);
  }

  hookConstructor('Worker');
  hookConstructor('SharedWorker');

  // ---- Service workers ----
  // A service worker script must be same-origin http(s); a blob: URL is rejected by
  // the platform, so the trick above cannot reach it. The durable fix is attaching
  // to the worker target over CDP and injecting before it resumes — that needs
  // session-scoped command routing this crate doesn't have yet.
  //
  // Until then, correct the values where they re-enter a realm we do control: the
  // message the worker posts back. Deleting navigator.serviceWorker would also force
  // a fallback to SharedWorker (which we instrument properly), but that breaks
  // offline caching and push for every real site, which is far too high a price.
  //
  // Scope is deliberately narrow — only messages arriving on ServiceWorkerContainer,
  // and only keys we actually spoof — so ordinary application messages pass through
  // untouched. This covers the postMessage channel only; a worker could still report
  // through fetch headers or IndexedDB.
  (function () {
    if (typeof MessageEvent === 'undefined' ||
        typeof ServiceWorkerContainer === 'undefined' ||
        !('serviceWorker' in navigator)) return;

    var FIELDS = {
      userAgent: "{{USER_AGENT}}",
      platform: "{{NAVIGATOR_PLATFORM}}",
      hardwareConcurrency: {{HARDWARE_CONCURRENCY}},
      deviceMemory: {{MEMORY}},
      language: "{{LANGUAGE_0}}",
      languages: {{LANGUAGES_JSON}}.join(','),
      webglVendor: "{{WEBGL_VENDOR}}",
      webglRenderer: "{{WEBGL_RENDERER}}",
    };

    PropertyModifier.spoofAccessor(MessageEvent.prototype, 'data', function (real, event) {
      try {
        if (!(event.target instanceof ServiceWorkerContainer)) return real;
        if (!real || typeof real !== 'object' || Array.isArray(real)) return real;
        var patched = null;
        for (var key in FIELDS) {
          if (key in real && real[key] !== FIELDS[key]) {
            if (!patched) patched = Object.assign({}, real);
            patched[key] = FIELDS[key];
          }
        }
        return patched || real;
      } catch (e) { return real; }
    });
  })();
})();
