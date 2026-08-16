// Runs as the first code inside every same-origin classic worker we re-host.
// `__url` is the worker's original script URL, passed in by worker_hook.js.
//
// This exists because a fingerprint that differs between the main thread and a
// worker is a one-comparison giveaway — the standard check is literally
// `mainThreadRenderer !== workerRenderer`. Worker realms are not covered by
// document-level script injection, so they have to be reached explicitly.

// ---- WorkerNavigator ----
// Note these are WorkerNavigator.prototype, not Navigator.prototype: the two are
// separate interfaces and the worker realm only has the former.
if (typeof WorkerNavigator !== 'undefined') {
  PropertyModifier.spoofProperty(WorkerNavigator.prototype, 'hardwareConcurrency', {{HARDWARE_CONCURRENCY}});
  PropertyModifier.spoofProperty(WorkerNavigator.prototype, 'deviceMemory', {{MEMORY}});
  PropertyModifier.spoofProperty(WorkerNavigator.prototype, 'platform', "{{NAVIGATOR_PLATFORM}}");
  PropertyModifier.spoofProperty(WorkerNavigator.prototype, 'language', "{{LANGUAGE_0}}");
  PropertyModifier.spoofProperty(WorkerNavigator.prototype, 'languages', Object.freeze({{LANGUAGES_JSON}}));
  // The CDP user-agent override applies to the page target; whether it reaches a
  // dedicated worker is not guaranteed, and a worker still reporting HeadlessChrome
  // while the page reports the persona is checked for directly. Empty means the
  // caller could not build a UA, in which case leave the native one alone.
  var UA = "{{USER_AGENT}}";
  if (UA) PropertyModifier.spoofProperty(WorkerNavigator.prototype, 'userAgent', UA);
}

// ---- WebGL via OffscreenCanvas ----
// Identical substitution rule to the main thread so the two agree exactly.
(function () {
  var vendor = "{{WEBGL_VENDOR}}";
  var renderer = "{{WEBGL_RENDERER}}";
  function hook(target) {
    if (typeof target === 'undefined' || !target) return;
    PropertyModifier.spoofMethod(target.prototype, 'getParameter', function (orig) {
      return function getParameter(parameter) {
        var real = orig.apply(this, arguments);
        if (parameter !== 37445 && parameter !== 37446) return real;
        if (real === null || real === undefined) return real;
        return parameter === 37445 ? vendor : renderer;
      };
    });
  }
  hook(typeof WebGLRenderingContext !== 'undefined' ? WebGLRenderingContext : null);
  hook(typeof WebGL2RenderingContext !== 'undefined' ? WebGL2RenderingContext : null);
})();

// ---- WorkerLocation ----
// We boot the worker from a blob: URL so we can prepend this file, which would
// otherwise leave self.location pointing at the blob. Auditors check that
// location.pathname still looks like the script they asked for and that href ends
// with pathname, so report the original URL's components instead.
(function () {
  if (typeof WorkerLocation === 'undefined') return;
  var u;
  try { u = new URL(__url); } catch (e) { return; }
  var keys = ['href', 'origin', 'protocol', 'host', 'hostname', 'port', 'pathname', 'search', 'hash'];
  for (var i = 0; i < keys.length; i++) {
    PropertyModifier.spoofProperty(WorkerLocation.prototype, keys[i], u[keys[i]]);
  }
})();
