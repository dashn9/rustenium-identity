const fakePlugins = [
  { name: 'Chrome PDF Plugin', filename: 'internal-pdf-viewer' },
  { name: 'Chrome PDF Viewer', filename: 'mhjfbmdgcfjbbpaeojofohoefgiehjai' },
  { name: 'Native Client', filename: 'internal-nacl-plugin' },
];
PropertyModifier.spoofProperty(Navigator.prototype, 'plugins', fakePlugins);
