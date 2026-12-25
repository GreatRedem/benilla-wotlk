// The page as the client's window layer (winit) sees it, for the worker the client runs in, which has none: a window, a
// document and one canvas that say what the real ones said last, and pass on what is asked of them. Only what is called is here.

const NOTHING = { matches: false };

/** How often the client goes on while nobody sees the page, in milliseconds. */
const UNSEEN_MS = 100;

/**
 * @param {object} page
 * @param {OffscreenCanvas} page.canvas what is drawn on
 * @param {View} page.view how large it is seen
 * @param {(message: object) => void} page.tell tells the page what is asked of it
 * @typedef {{ width: number, height: number, cssWidth: number, cssHeight: number, scale: number }} View
 */
export function furnish({ canvas: surface, view: first, tell }) {
    const scope = globalThis;
    let view = first;

    class Node extends EventTarget {}
    class Element extends Node {}
    class HTMLElement extends Element {}

    const computed = (name) => {
        switch (name) {
            case 'width':
                return `${view.cssWidth}px`;
            case 'height':
                return `${view.cssHeight}px`;
            case 'display':
                return 'block';
            case 'box-sizing':
                return 'content-box';
            case 'writing-mode':
                return 'horizontal-tb';
            default:
                return '0px';
        }
    };

    /** The page sizes and places its canvas; of all that is set here only the pointer's look is told on. */
    const style = {
        setProperty(name, value) {
            if (name === 'cursor') {
                tell({ t: 'cursor', css: value });
            }
        },
        removeProperty(name) {
            if (name === 'cursor') {
                tell({ t: 'cursor', css: '' });
            }
            return '';
        },
        getPropertyValue: computed
    };

    class HTMLCanvasElement extends HTMLElement {
        style = style;

        get width() {
            return surface.width;
        }
        set width(width) {
            surface.width = width;
        }
        get height() {
            return surface.height;
        }
        set height(height) {
            surface.height = height;
        }
        get clientWidth() {
            return view.cssWidth;
        }
        get clientHeight() {
            return view.cssHeight;
        }
        getContext(...asked) {
            return surface.getContext(...asked);
        }
        getBoundingClientRect() {
            return new DOMRect(0, 0, view.cssWidth, view.cssHeight);
        }
        setAttribute() {}
        focus() {}
        setPointerCapture() {}
        requestPointerLock() {
            tell({ t: 'lock', on: true });
        }
        async requestFullscreen() {
            tell({ t: 'whole', on: true });
        }
        animate() {
            return { play() {}, cancel() {} };
        }
    }

    const canvas = new HTMLCanvasElement();
    let isGiven = false;

    /** The first canvas asked for is the window; any other is one to draw a pointer on, and is never seen. */
    const createCanvas = () => {
        if (!isGiven) {
            isGiven = true;
            return canvas;
        }
        const other = new OffscreenCanvas(1, 1);
        other.toBlob = (told) => void other.convertToBlob().then(told, () => told(null));
        return other;
    };

    class Document extends Node {
        body = { appendChild: (node) => node };
        visibilityState = 'visible';
        fullscreenElement = null;

        createElement(tag) {
            if (tag !== 'canvas') {
                throw new Error(`the client asked for a <${tag}>`);
            }
            return createCanvas();
        }
        contains(node) {
            return node === canvas;
        }
        querySelector() {
            return null;
        }
        exitPointerLock() {
            tell({ t: 'lock', on: false });
        }
        async exitFullscreen() {
            tell({ t: 'whole', on: false });
        }
    }

    const document = new Document();

    // ---- frames

    /**
     * Behind another tab the client goes on by a timer, and slower. How many frames a page is given that nobody sees is each
     * browser's own affair: all of them would be drawn for nobody, and with none its server lets go of a player it hears
     * nothing of, while to look at another tab for a minute is not to leave.
     */
    const [give, take] = [scope.requestAnimationFrame.bind(scope), scope.cancelAnimationFrame.bind(scope)];
    const frames = new Map();
    let frameIds = 0;
    const askFrame = (id, told) => {
        const run = (now) => {
            frames.delete(id);
            told(now);
        };
        if (document.visibilityState === 'visible') {
            const real = give(run);
            frames.set(id, { told, stop: () => take(real) });
        } else {
            const timer = setTimeout(() => run(performance.now()), UNSEEN_MS);
            frames.set(id, { told, stop: () => clearTimeout(timer) });
        }
    };
    const requestAnimationFrame = (told) => {
        askFrame(++frameIds, told);
        return frameIds;
    };
    const cancelAnimationFrame = (id) => {
        frames.get(id)?.stop();
        frames.delete(id);
    };

    // ---- sizes, which the page tells

    const observers = new Set();
    const scales = new Set();

    class ResizeObserverEntry {
        contentRect = new DOMRect(0, 0, view.cssWidth, view.cssHeight);

        get devicePixelContentBoxSize() {
            return [{ inlineSize: view.width, blockSize: view.height }];
        }
    }

    class ResizeObserver {
        #told;
        #on = false;

        constructor(told) {
            this.#told = told;
        }
        observe() {
            this.#on = true;
            observers.add(this);
            queueMicrotask(() => this.tell());
        }
        unobserve() {
            this.#on = false;
            observers.delete(this);
        }
        disconnect() {
            this.unobserve();
        }
        tell() {
            if (this.#on) {
                this.#told([new ResizeObserverEntry()], this);
            }
        }
    }

    class IntersectionObserver {
        #told;

        constructor(told) {
            this.#told = told;
        }
        observe() {
            queueMicrotask(() => this.#told([{ isIntersecting: true }], this));
        }
        disconnect() {}
    }

    /** One query matters: whether the screen's scale is still what it was. Any other matches nothing. */
    const matchMedia = (media) => {
        const scale = /resolution: ([\d.]+)dppx/.exec(media)?.[1];
        if (scale === undefined) {
            return { ...NOTHING, media, addListener() {}, removeListener() {} };
        }
        const listeners = new Set();
        const query = {
            media,
            get matches() {
                return Number(scale) === view.scale;
            },
            addListener: (listener) => void listeners.add(listener),
            removeListener: (listener) => {
                listeners.delete(listener);
                scales.delete(query);
            },
            tell: () => [...listeners].forEach((listener) => listener({ matches: query.matches, media }))
        };
        scales.add(query);
        return query;
    };

    // ---- what a page calls itself

    const kinds = { Node, Element, HTMLElement, HTMLCanvasElement, Document, ResizeObserver, ResizeObserverEntry, IntersectionObserver };
    for (const name of ['UIEvent', 'MouseEvent', 'PointerEvent', 'WheelEvent', 'KeyboardEvent', 'FocusEvent', 'PageTransitionEvent']) {
        // `offsetX`, `key` and the rest are the page's own event's, copied.
        kinds[name] = class extends Event {
            constructor(type, of = {}) {
                super(type, { cancelable: true });
                Object.assign(this, of);
            }
        };
    }
    kinds.Window = class {
        static [Symbol.hasInstance](it) {
            return it === scope;
        }
    };
    kinds.Image = class {
        src = '';
        async decode() {}
    };
    kinds.HTMLImageElement = kinds.Image;
    for (const [name, value] of Object.entries({
        ...kinds,
        window: scope,
        document,
        matchMedia,
        getComputedStyle: () => style,
        requestAnimationFrame,
        cancelAnimationFrame
    })) {
        Object.defineProperty(scope, name, { value, configurable: true, writable: true });
    }
    Object.defineProperty(scope, 'devicePixelRatio', { get: () => view.scale, configurable: true });
    scope.navigator.getGamepads ??= () => [];

    const kindOf = (type) =>
        type.startsWith('pointer') || type === 'contextmenu'
            ? kinds.PointerEvent
            : type.startsWith('key')
              ? kinds.KeyboardEvent
              : type === 'wheel'
                ? kinds.WheelEvent
                : type === 'focus' || type === 'blur'
                  ? kinds.FocusEvent
                  : Event;

    return {
        /** Something happened on the page's canvas. The window hears it too, as it would in a page. */
        event(type, of) {
            const Kind = kindOf(type);
            canvas.dispatchEvent(new Kind(type, of));
            if (Kind !== kinds.FocusEvent) {
                scope.dispatchEvent(new Kind(type, of));
            }
        },
        resize(next) {
            const isScaled = next.scale !== view.scale;
            view = next;
            if (isScaled) {
                [...scales].forEach((query) => query.tell());
            }
            [...observers].forEach((observer) => observer.tell());
        },
        see(isSeen) {
            document.visibilityState = isSeen ? 'visible' : 'hidden';
            // What was asked for the other way would never come, or come too soon.
            for (const [id, { told, stop }] of [...frames]) {
                stop();
                askFrame(id, told);
            }
            document.dispatchEvent(new Event('visibilitychange'));
        },
        whole(isWhole) {
            document.fullscreenElement = isWhole ? canvas : null;
        }
    };
}
