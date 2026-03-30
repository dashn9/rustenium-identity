PropertyModifier.removeProperty(window, "chrome");
PropertyModifier.spoofProperty(Navigator.prototype, 'vendor', "Apple Computer, Inc.");
class SafariRemoteNotification {};
const safari = { pushNotification: new SafariRemoteNotification() };
safari.pushNotification.toString = () => "[object SafariRemoteNotification]";
PropertyModifier.addProperty(window, "safari", safari);
PropertyModifier.deleteProperty(navigator, "userAgentData");
PropertyModifier.deleteProperty(navigator, "deviceMemory");
