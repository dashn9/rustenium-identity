(function() {
  var webglParam37445 = "{{WEBGL_VENDOR}}";
  var webglParam37446 = "{{WEBGL_RENDERER}}";
  var webglParameterSpoof = function(target) {
    var proto = target.prototype;
    var getParameter = proto.getParameter;
    Object.defineProperty(proto, 'getParameter', {
      value: function() {
        switch (arguments[0]) {
          case 37445: return webglParam37445;
          case 37446: return webglParam37446;
          default: return getParameter.apply(this, arguments);
        }
      }
    });
  };
  webglParameterSpoof(WebGLRenderingContext);
  if (typeof WebGL2RenderingContext !== 'undefined') {
    webglParameterSpoof(WebGL2RenderingContext);
  }
})()
