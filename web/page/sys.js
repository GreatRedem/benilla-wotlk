// The page as an operating system: the other half of `web/std/sys/page.rs`, which says what each call is.
//
// All of it runs in the client's worker. A thread of the client's is a call into it that may stop: where it waits, the
// call is put aside (`WebAssembly.Suspending`), and it goes on when what it waits for has come. The client's own frames
// never wait.

const GONE = -1;
const THERE = -2;
const NOT_A_FOLDER = -3;
const A_FOLDER = -4;
const READ_ONLY = -5;
const NOT_EMPTY = -6;
const NOT_OPEN = -7;
const NOT_YET = -8;
const REFUSED = -9;
const LOST = -10;

const WRITE = 2;
const APPEND = 4;
const TRUNCATE = 8;
const CREATE = 16;
const CREATE_NEW = 32;

/** How much of a file is read at once: the archives are read here and there, and each read costs the same few steps. */
const PIECE = 2 ** 18;
/** How many pieces are kept, the last ones read: 64 MB. */
const PIECES = 256;

const decoder = new TextDecoder();
const encoder = new TextEncoder();

/** `/a//b/./c/` as `['a', 'b', 'c']`. Both slashes part names, as the client's paths are Windows's at heart. */
function partsOf(path) {
    const parts = [];
    for (const part of path.split(/[\\/]/)) {
        if (part === '..') {
            parts.pop();
        } else if (part !== '' && part !== '.') {
            parts.push(part);
        }
    }
    return parts;
}

/** A folder: its names in small letters, as Windows does not tell them apart, each with the name as it is written. */
export class Folder {
    constructor() {
        this.entries = new Map();
        this.changed = Date.now();
    }

    get(name) {
        return this.entries.get(name.toLowerCase())?.node;
    }

    set(name, node) {
        const key = name.toLowerCase();
        this.entries.set(key, { name: this.entries.get(key)?.name ?? name, node });
    }

    /** The folder at `parts` below this one, made where it is not there. */
    within(parts) {
        return parts.reduce((folder, part) => {
            let next = folder.get(part);
            if (next === undefined) {
                next = new Folder();
                folder.set(part, next);
            }
            return next;
        }, this);
    }
}

/** A file of the player's own copy of the game: a `File`, read a piece at a time and never written. */
export class Given {
    constructor(file) {
        this.file = file;
        this.size = file.size;
        this.changed = file.lastModified;
        this.pieces = new Map();
    }
}

/** A file the client wrote, kept in memory whole and by the page for the next visit. */
export class Kept {
    constructor(bytes, changed) {
        this.bytes = bytes;
        this.size = bytes.length;
        this.changed = changed;
    }

    write(at, from) {
        const end = at + from.length;
        if (end > this.bytes.length) {
            const wider = new Uint8Array(Math.max(end, this.bytes.length * 2));
            wider.set(this.bytes.subarray(0, this.size));
            this.bytes = wider;
        }
        this.bytes.fill(0, this.size, Math.max(this.size, at));
        this.bytes.set(from, at);
        this.size = Math.max(this.size, end);
        this.changed = Date.now();
    }
}

/**
 * @param {object} page
 * @param {Folder} page.root the disk: `/game` is the player's own copy, and the client keeps its own under `/app`
 * @param {Record<string, string>} page.env the environment, `WOW_HOST` and the rest
 * @param {(file: Blob) => ArrayBuffer} page.read reads a piece of a file, at once
 * @param {(path: string, bytes: Uint8Array | null) => void} page.keep keeps a file the client wrote, or forgets it
 * @param {(host: string, port: number, line: object) => object} page.connect opens a connection
 * @param {(level: number, line: string) => void} page.print
 * @param {{ rate: number, play: (on: boolean) => void }} page.sound
 * @param {{ text: string, write: (text: string) => void }} page.clipboard
 */
export function createSystem({ root, env, read, keep, connect, print, sound, clipboard }) {
    let memory = null;
    let run = null;
    const bytesAt = (at, len) => new Uint8Array(memory.buffer, at >>> 0, len);
    const textAt = (at, len) => decoder.decode(bytesAt(at, len));
    /** Writes the text where there is room for it, and says how long it is. */
    const put = (text, at, room) => {
        const bytes = encoder.encode(text);
        if (bytes.length <= room) {
            bytesAt(at, room).set(bytes);
        }
        return bytes.length;
    };

    // ---- the disk

    const files = new Map();
    const folders = new Map();
    let handles = 0;
    /** The pieces of the player's files that are in memory, the one asked for longest ago first. */
    const pieces = new Map();

    const find = (path) => {
        const parts = partsOf(path);
        const name = parts.pop();
        if (name === undefined) {
            return { node: root, folder: null, name: '', path: '/' };
        }
        let folder = root;
        for (const part of parts) {
            folder = folder.get(part);
            if (!(folder instanceof Folder)) {
                return { node: undefined, folder: null, name, path };
            }
        }
        return { node: folder.get(name), folder, name, path: `/${[...parts, name].join('/')}` };
    };
    const isGiven = (path) => partsOf(path)[0]?.toLowerCase() === 'game';

    const piece = (file, number) => {
        const known = file.pieces.get(number);
        if (known !== undefined) {
            pieces.delete(known);
            pieces.set(known, file);
            return known.bytes;
        }
        const start = number * PIECE;
        const fresh = { number, bytes: new Uint8Array(read(file.file.slice(start, Math.min(start + PIECE, file.size)))) };
        file.pieces.set(number, fresh);
        pieces.set(fresh, file);
        if (pieces.size > PIECES) {
            const [oldest, owner] = pieces.entries().next().value;
            pieces.delete(oldest);
            owner.pieces.delete(oldest.number);
        }
        return fresh.bytes;
    };

    const fileRead = (handle, at, buf, len) => {
        const node = files.get(handle)?.node;
        if (node === undefined) {
            return NOT_OPEN;
        }
        const most = Math.min(len, Math.max(0, node.size - at));
        if (most === 0) {
            return 0;
        }
        if (node instanceof Kept) {
            bytesAt(buf, most).set(node.bytes.subarray(at, at + most));
            return most;
        }
        // A long read goes past the pieces: it is a whole file of the game, and it is not asked for twice.
        if (most >= PIECE * 2) {
            bytesAt(buf, most).set(new Uint8Array(read(node.file.slice(at, at + most))));
            return most;
        }
        let done = 0;
        while (done < most) {
            const from = at + done;
            const bytes = piece(node, Math.floor(from / PIECE));
            const start = from % PIECE;
            const part = bytes.subarray(start, Math.min(bytes.length, start + most - done));
            bytesAt(buf + done, part.length).set(part);
            done += part.length;
        }
        return done;
    };

    const attributes = (node, out) => {
        new Float64Array(memory.buffer, out >>> 0, 3).set([node instanceof Folder ? 1 : 0, node.size ?? 0, node.changed]);
        return 0;
    };

    // What was written is kept a moment later, so a file written in many small steps is kept once.
    const unkept = new Map();
    let keeping = 0;
    const keepAll = () => {
        clearTimeout(keeping);
        keeping = 0;
        for (const [path, node] of unkept) {
            keep(path, node === null ? null : node.bytes.slice(0, node.size));
        }
        unkept.clear();
    };
    let isClosed = false;
    const wrote = (path, node) => {
        if (isClosed) {
            return;
        }
        unkept.set(path, node);
        keeping ||= setTimeout(keepAll, 300);
    };
    const wroteUnder = (path, node) => {
        if (node instanceof Folder) {
            for (const { name, node: inner } of node.entries.values()) {
                wroteUnder(`${path}/${name}`, inner);
            }
        } else {
            wrote(path, node);
        }
    };
    const forgetUnder = (path, node) => {
        if (node instanceof Folder) {
            for (const { name, node: inner } of node.entries.values()) {
                forgetUnder(`${path}/${name}`, inner);
            }
        } else {
            wrote(path, null);
        }
    };

    // ---- threads and what they wait for

    const waiting = new Map();
    const wake = (what) => {
        const all = waiting.get(what);
        if (all !== undefined) {
            waiting.delete(what);
            all.forEach((go) => go(1));
        }
    };
    const wait = (what, ms) =>
        new Promise((resolve) => {
            let all = waiting.get(what);
            if (all === undefined) {
                all = new Set();
                waiting.set(what, all);
            }
            let timer = 0;
            const go = (woken) => {
                clearTimeout(timer);
                all.delete(go);
                if (all.size === 0 && waiting.get(what) === all) {
                    waiting.delete(what);
                }
                resolve(woken);
            };
            all.add(go);
            if (ms >= 0) {
                timer = setTimeout(() => go(0), ms);
            }
        });

    // ---- connections

    const hosts = [];
    const lines = new Map();
    const event = (handle) => handle * 2 + 1;

    const system = {
        now_ms: () => performance.now(),
        epoch_ms: () => Date.now(),

        env_get: (name, len, buf, room) => {
            const value = env[textAt(name, len)];
            return value === undefined ? GONE : put(value, buf, room);
        },
        env_at: (index, buf, room) => {
            const row = Object.entries(env)[index];
            return row === undefined ? GONE : put(row.join('='), buf, room);
        },

        print: (level, text, len) => print(level, textAt(text, len)),

        file_open: (at, len, flags) => {
            const found = find(textAt(at, len));
            let { node } = found;
            const writes = (flags & (WRITE | APPEND)) !== 0;
            if (node instanceof Folder) {
                return A_FOLDER;
            }
            if (writes && isGiven(found.path)) {
                return READ_ONLY;
            }
            if (node !== undefined && flags & CREATE_NEW) {
                return THERE;
            }
            if (node === undefined) {
                if (!(flags & (CREATE | CREATE_NEW)) || !writes || found.folder === null) {
                    return GONE;
                }
                node = new Kept(new Uint8Array(0), Date.now());
                found.folder.set(found.name, node);
                wrote(found.path, node);
            } else if (flags & TRUNCATE && writes) {
                node.size = 0;
                node.changed = Date.now();
                wrote(found.path, node);
            }
            files.set(++handles, { node, path: found.path, writes });
            return handles;
        },
        file_close: (handle) => void files.delete(handle),
        file_read: fileRead,
        file_write: (handle, at, buf, len) => {
            const file = files.get(handle);
            if (file === undefined || !file.writes) {
                return NOT_OPEN;
            }
            file.node.write(at, bytesAt(buf, len));
            wrote(file.path, file.node);
            return len;
        },
        file_size: (handle) => files.get(handle)?.node.size ?? 0,
        file_truncate: (handle, size) => {
            const file = files.get(handle);
            if (file === undefined || !file.writes) {
                return NOT_OPEN;
            }
            if (size > file.node.size) {
                file.node.write(size, new Uint8Array(0));
            }
            file.node.size = size;
            wrote(file.path, file.node);
            return 0;
        },
        file_stat: (at, len, out) => {
            const { node } = find(textAt(at, len));
            return node === undefined ? GONE : attributes(node, out);
        },
        file_attr: (handle, out) => {
            const file = files.get(handle);
            return file === undefined ? NOT_OPEN : attributes(file.node, out);
        },
        dir_open: (at, len) => {
            const { node } = find(textAt(at, len));
            if (!(node instanceof Folder)) {
                return node === undefined ? GONE : NOT_A_FOLDER;
            }
            folders.set(++handles, [...node.entries.values()].map(({ name }) => name));
            return handles;
        },
        dir_next: (handle, buf, room) => {
            const name = folders.get(handle)?.shift();
            return name === undefined ? GONE : put(name, buf, room);
        },
        dir_close: (handle) => void folders.delete(handle),
        dir_make: (at, len) => {
            const { node, folder, name, path } = find(textAt(at, len));
            if (node !== undefined) {
                return THERE;
            }
            if (folder === null) {
                return GONE;
            }
            if (isGiven(path)) {
                return READ_ONLY;
            }
            folder.set(name, new Folder());
            return 0;
        },
        dir_remove: (at, len) => {
            const { node, folder, name, path } = find(textAt(at, len));
            if (!(node instanceof Folder)) {
                return node === undefined ? GONE : NOT_A_FOLDER;
            }
            if (folder === null || isGiven(path)) {
                return READ_ONLY;
            }
            if (node.entries.size > 0) {
                return NOT_EMPTY;
            }
            folder.entries.delete(name.toLowerCase());
            return 0;
        },
        file_remove: (at, len) => {
            const { node, folder, name, path } = find(textAt(at, len));
            if (node === undefined || node instanceof Folder) {
                return node === undefined ? GONE : A_FOLDER;
            }
            if (isGiven(path)) {
                return READ_ONLY;
            }
            folder.entries.delete(name.toLowerCase());
            wrote(path, null);
            return 0;
        },
        file_rename: (from, fromLen, to, toLen) => {
            const old = find(textAt(from, fromLen));
            const next = find(textAt(to, toLen));
            if (old.node === undefined || next.folder === null) {
                return GONE;
            }
            if (isGiven(old.path) || isGiven(next.path)) {
                return READ_ONLY;
            }
            forgetUnder(old.path, old.node);
            old.folder.entries.delete(old.name.toLowerCase());
            next.folder.entries.delete(next.name.toLowerCase());
            next.folder.set(next.name, old.node);
            wroteUnder(next.path, old.node);
            return 0;
        },

        thread_start: (start) => void setTimeout(() => run(start).catch((error) => queueMicrotask(() => { throw error; }))),
        wait: new WebAssembly.Suspending(wait),
        wake,

        host_id: (at, len) => {
            const name = textAt(at, len);
            const known = hosts.indexOf(name);
            // An address of the kind nobody has (`127.128.0.0` and on), which `sock_open` hands back.
            return 0x7f800001 + (known === -1 ? hosts.push(name) - 1 : known);
        },
        sock_open: (host, port) => {
            const name = hosts[(host >>> 0) - 0x7f800001] ?? [24, 16, 8, 0].map((by) => (host >>> by) & 255).join('.');
            const handle = ++handles;
            const line = { state: 0, shares: 1, came: [], start: 0, ended: false };
            lines.set(handle, line);
            line.wire = connect(name, port, {
                opened: () => {
                    line.state = 1;
                    wake(event(handle));
                },
                heard: (bytes) => {
                    line.came.push(bytes);
                    wake(event(handle));
                },
                /** Nothing more comes. One that never opened was refused. */
                closed: () => {
                    line.ended = true;
                    if (line.state === 0) {
                        line.state = REFUSED;
                    }
                    wake(event(handle));
                }
            });
            return handle;
        },
        sock_state: (handle) => lines.get(handle)?.state ?? LOST,
        sock_read: (handle, buf, len, stays) => {
            const line = lines.get(handle);
            if (line === undefined) {
                return LOST;
            }
            const first = line.came[0];
            if (first === undefined) {
                return line.ended ? 0 : NOT_YET;
            }
            const part = first.subarray(line.start, line.start + len);
            bytesAt(buf, part.length).set(part);
            if (!stays) {
                line.start += part.length;
                if (line.start === first.length) {
                    line.came.shift();
                    line.start = 0;
                }
            }
            return part.length;
        },
        sock_write: (handle, buf, len) => {
            const line = lines.get(handle);
            if (line === undefined || line.ended) {
                return LOST;
            }
            line.wire.send(bytesAt(buf, len).slice());
            return len;
        },
        sock_share: (handle) => {
            const line = lines.get(handle);
            if (line !== undefined) {
                line.shares += 1;
            }
        },
        sock_shut: (handle) => {
            const line = lines.get(handle);
            if (line !== undefined && !line.ended) {
                line.ended = true;
                line.wire.close();
                wake(event(handle));
            }
        },
        sock_close: (handle) => {
            const line = lines.get(handle);
            if (line !== undefined && --line.shares === 0) {
                lines.delete(handle);
                if (!line.ended) {
                    line.wire.close();
                }
            }
        },

        sound_rate: () => sound.rate,
        sound_play: (on) => sound.play(on !== 0),

        clip_read: (buf, room) => put(clipboard.text, buf, room),
        clip_write: (at, len) => clipboard.write(textAt(at, len))
    };

    return {
        /** What the client's module is given as `benilla_sys`. */
        system,
        /** Called with the client's exports before anything of it runs. */
        attach(exports) {
            memory = exports.memory;
            run = WebAssembly.promising(exports.benilla_thread);
        },
        /** The client has ended: what it wrote is kept, and what is still written as it is taken apart is not. */
        close() {
            keepAll();
            isClosed = true;
        }
    };
}
