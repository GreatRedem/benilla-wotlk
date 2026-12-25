// What the client wrote, kept in the browser for the next visit: its settings, key bindings and its interface's own.

const NAME = 'benilla';
const STORE = 'files';

const done = (request) =>
    new Promise((resolve, reject) => {
        request.onsuccess = () => resolve(request.result);
        request.onerror = () => reject(request.error);
    });

export async function createShelf() {
    let database = null;
    try {
        const opening = indexedDB.open(NAME, 1);
        opening.onupgradeneeded = () => opening.result.createObjectStore(STORE);
        database = await done(opening);
    } catch {
        // A browser that keeps nothing: the client begins anew each time.
    }
    let last = Promise.resolve();
    const store = (mode) => database.transaction(STORE, mode).objectStore(STORE);

    return {
        /** Every file with its path, as `[path, { bytes, changed }]`. */
        async all() {
            if (database === null) {
                return [];
            }
            const files = store('readonly');
            const [paths, values] = await Promise.all([done(files.getAllKeys()), done(files.getAll())]);
            return paths.map((path, at) => [path, values[at]]);
        },
        /** Keeps a file, or forgets it where there are no bytes. */
        keep(path, bytes) {
            if (database === null || !path.startsWith('/app/')) {
                return;
            }
            const files = store('readwrite');
            last = done(bytes === null ? files.delete(path) : files.put({ bytes, changed: Date.now() }, path)).catch(() => undefined);
        },
        /** Resolves once the last of them lies there. */
        settled: () => last
    };
}
