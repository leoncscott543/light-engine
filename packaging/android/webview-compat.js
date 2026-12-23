// Android 7 shipped Chromium 52, which lacks these DOM and JavaScript APIs.
if (!Element.prototype.replaceChildren) {
    Object.defineProperty(Element.prototype, 'replaceChildren', {
        configurable: true,
        writable: true,
        value: function (...children) {
            const contents = this.ownerDocument.createDocumentFragment();
            for (const child of children) {
                contents.appendChild(child instanceof Node ? child : this.ownerDocument.createTextNode(String(child)));
            }
            while (this.firstChild) this.removeChild(this.firstChild);
            this.appendChild(contents);
        },
    });
}

if (!Array.prototype.values) {
    Object.defineProperty(Array.prototype, 'values', {
        configurable: true,
        writable: true,
        value: Array.prototype[Symbol.iterator],
    });
}

if (!window.queueMicrotask) {
    window.queueMicrotask = callback => {
        Promise.resolve().then(callback).catch(error => {
            setTimeout(() => { throw error; }, 0);
        });
    };
}

if (!Event.prototype.composedPath) {
    Object.defineProperty(Event.prototype, 'composedPath', {
        configurable: true,
        writable: true,
        value: function () {
            const path = [];
            let node = this.target;
            while (node) {
                path.push(node);
                node = node.parentNode;
            }
            if (path[path.length - 1] === document) path.push(window);
            return path;
        },
    });
}
