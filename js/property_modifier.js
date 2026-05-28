const PropertyModifier = {
    deletedProperties: new Map(),
    nativeFunctions: new WeakMap(),
    originalGetOwnPropertyDescriptor: Object.getOwnPropertyDescriptor,
    originalGetOwnPropertyDescriptors: Object.getOwnPropertyDescriptors,
    originalReflectGetOwnPropertyDescriptor: Reflect.getOwnPropertyDescriptor,
    originalHasOwn: Object.hasOwn,
    originalHasOwnProperty: Object.prototype.hasOwnProperty,
    originalFunctionToString: Function.prototype.toString,

    init() {
        const self = this;

        const isDeleted = (obj, prop) => {
            const d = self.deletedProperties.get(obj);
            return d ? d.has(prop) : false;
        };

        // Make every spoofed getter and patched method report native source.
        // Without this, fn.toString() returns the injected JS and is trivially detectable.
        const toStringProxy = new Proxy(this.originalFunctionToString, {
            apply(target, thisArg, args) {
                const name = self.nativeFunctions.get(thisArg);
                if (name !== undefined) {
                    return "function " + name + "() { [native code] }";
                }
                return Reflect.apply(target, thisArg, args);
            },
        });
        Function.prototype.toString = toStringProxy;
        self.markNative(toStringProxy, "toString");

        const getOwnPropertyDescriptor = function getOwnPropertyDescriptor(obj, prop) {
            if (isDeleted(obj, prop)) return undefined;
            return self.originalGetOwnPropertyDescriptor.call(Object, obj, prop);
        };
        Object.getOwnPropertyDescriptor = getOwnPropertyDescriptor;
        self.markNative(getOwnPropertyDescriptor, "getOwnPropertyDescriptor");

        const reflectGetOwnPropertyDescriptor = function getOwnPropertyDescriptor(obj, prop) {
            if (isDeleted(obj, prop)) return undefined;
            return self.originalReflectGetOwnPropertyDescriptor.call(Reflect, obj, prop);
        };
        Reflect.getOwnPropertyDescriptor = reflectGetOwnPropertyDescriptor;
        self.markNative(reflectGetOwnPropertyDescriptor, "getOwnPropertyDescriptor");

        const getOwnPropertyDescriptors = function getOwnPropertyDescriptors(obj) {
            const result = self.originalGetOwnPropertyDescriptors.call(Object, obj);
            const d = self.deletedProperties.get(obj);
            if (d) {
                d.forEach((prop) => { delete result[prop]; });
            }
            return result;
        };
        Object.getOwnPropertyDescriptors = getOwnPropertyDescriptors;
        self.markNative(getOwnPropertyDescriptors, "getOwnPropertyDescriptors");

        const hasOwn = function hasOwn(obj, prop) {
            if (isDeleted(obj, prop)) return false;
            return self.originalHasOwn.call(Object, obj, prop);
        };
        Object.hasOwn = hasOwn;
        self.markNative(hasOwn, "hasOwn");

        const hasOwnProperty = function hasOwnProperty(prop) {
            if (isDeleted(this, prop)) return false;
            return self.originalHasOwnProperty.call(this, prop);
        };
        Object.prototype.hasOwnProperty = hasOwnProperty;
        self.markNative(hasOwnProperty, "hasOwnProperty");
    },

    /// Register a function so Function.prototype.toString reports it as native.
    markNative(fn, name) {
        this.nativeFunctions.set(fn, name);
        return fn;
    },

    spoofProperty(obj, propertyName, value) {
        if (value === undefined) {
            this.removeProperty(obj, propertyName);
            return;
        }
        const original = this.originalGetOwnPropertyDescriptor.call(Object, obj, propertyName);
        const getter = function () { return value; };
        Object.defineProperty(getter, "name", { value: "get " + propertyName, configurable: true });
        this.markNative(getter, "get " + propertyName);
        Object.defineProperty(obj, propertyName, {
            get: getter,
            set: undefined,
            enumerable: original ? original.enumerable : true,
            configurable: true,
        });
    },

    addProperty(obj, propertyName, value) {
        obj[propertyName] = value;
    },

    removeProperty(obj, propertyName) {
        obj[propertyName] = undefined;
        if (!this.deletedProperties.has(obj)) {
            this.deletedProperties.set(obj, new Set());
        }
        this.deletedProperties.get(obj).add(propertyName);
    },

    deleteProperty(obj, propertyName) {
        delete Object.getPrototypeOf(obj)[propertyName];
    }
};
PropertyModifier.init();
