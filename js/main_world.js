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

// WebGL parameter spoofing
(function() {
  var webglParam37445 = "{{WEBGL_VENDOR}}";
  var webglParam37446 = "{{WEBGL_RENDERER}}";

  var webglParameterSpoof = function(target) {
    if (typeof target === 'undefined') return;
    var proto = target.prototype;
    var original = proto.getParameter;
    var getParameter = function getParameter(parameter) {
      if (parameter === 37445) return webglParam37445;
      if (parameter === 37446) return webglParam37446;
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
  webglParameterSpoof(WebGLRenderingContext);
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
