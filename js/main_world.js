// Navigator overrides
// webdriver: the launch flag --disable-blink-features=AutomationControlled already
// yields the correct `false`. Only spoof when automation left it `true` (e.g. when
// attaching to a remote browser the flag couldn't reach).
if (navigator.webdriver === true) {
  PropertyModifier.spoofProperty(Navigator.prototype, 'webdriver', false);
}

PropertyModifier.spoofProperty(Navigator.prototype, 'platform', "{{NAVIGATOR_PLATFORM}}");
PropertyModifier.spoofProperty(Navigator.prototype, 'hardwareConcurrency', {{HARDWARE_CONCURRENCY}});
PropertyModifier.spoofProperty(Navigator.prototype, 'deviceMemory', {{MEMORY}});
PropertyModifier.spoofProperty(Navigator.prototype, 'languages', {{LANGUAGES_JSON}});
PropertyModifier.spoofProperty(Navigator.prototype, 'language', "{{LANGUAGE_0}}");

// WebGL parameter spoofing.
// UNMASKED_VENDOR_WEBGL (37445) / UNMASKED_RENDERER_WEBGL (37446) are only exposed
// once a context calls getExtension('WEBGL_debug_renderer_info'); querying them
// before that returns null on real Chrome. So we delegate to the original first
// and only substitute when it returns a real value — that way the classic probe
// ("read 37445 without enabling the extension") sees the same null a real browser
// would, instead of a GPU string that gives the spoof away.
(function() {
  var webglVendor = "{{WEBGL_VENDOR}}";
  var webglRenderer = "{{WEBGL_RENDERER}}";

  var webglParameterSpoof = function(target) {
    if (typeof target === 'undefined' || !target) return;
    var proto = target.prototype;
    var original = proto.getParameter;
    if (typeof original !== 'function') return;
    var getParameter = function getParameter(parameter) {
      if (parameter === 37445 || parameter === 37446) {
        var real = original.apply(this, arguments);
        // Mirror native behaviour exactly (incl. null + any GL error state) when
        // the debug extension isn't active; only mask a genuinely exposed value.
        if (real === null || real === undefined) return real;
        return parameter === 37445 ? webglVendor : webglRenderer;
      }
      return original.apply(this, arguments);
    };
    PropertyModifier.markNative(getParameter, 'getParameter');
    Object.defineProperty(proto, 'getParameter', {
      value: getParameter,
      writable: true,
      enumerable: true,
      configurable: true,
    });
  };
  webglParameterSpoof(typeof WebGLRenderingContext !== 'undefined' ? WebGLRenderingContext : undefined);
  webglParameterSpoof(typeof WebGL2RenderingContext !== 'undefined' ? WebGL2RenderingContext : undefined);
})();

// History count spoofing
{{HISTORY_BLOCK}}

// Battery status
(function() {
  var getBattery = function getBattery() {
    return Promise.resolve({
      charging: {{CHARGING}},
      chargingTime: {{CHARGING_TIME}},
      dischargingTime: {{DISCHARGING_TIME}},
      level: {{BATTERY_PERCENTAGE}} / 100,
      addEventListener: function () {},
      removeEventListener: function () {},
      dispatchEvent: function () { return true; },
    });
  };
  PropertyModifier.markNative(getBattery, 'getBattery');
  Object.defineProperty(Navigator.prototype, 'getBattery', {
    value: getBattery,
    writable: true,
    enumerable: true,
    configurable: true,
  });
})();

// Browser-specific overrides
{{BROWSER_BLOCK}}
