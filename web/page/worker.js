// The client, in a worker of the page's. The page gives it a canvas, the player's own copy of the game, and connections;
// everything else it needs of a system is in `sys.js`, and of a page in `dom.js`.
//
// What the page says:
//   { t: 'start', canvas, view, module, game, env, config, sound }   once, first: what to draw on and how large it is seen, the
//       client itself (packed by gzip), the player's folder, the environment, the settings of a first visit, and where samples go
//   { t: 'event', type, of }                                  something happened on the canvas, with what the event says
//   { t: 'view', view }  { t: 'seen', on }  { t: 'whole', on }  { t: 'paste', text }
//   { t: 'opened', id }  { t: 'heard', id, bytes }  { t: 'closed', id }        of a connection
//   { t: 'leave' }                                            answered with `left` once the client has closed and all it wrote is kept
//
// What it says to the page:
//   { t: 'cursor', css }  { t: 'lock', on }  { t: 'whole', on }  { t: 'copy', text }
//   { t: 'dial', id, host, port }  { t: 'send', id, bytes }  { t: 'hang', id }
//   { t: 'characters' }                                       the player's characters are listed, the first time and after a world
//   { t: 'started' }  { t: 'over' }  { t: 'left' }            over: the client has ended, by the player's wish or the page's
//   { t: 'failed', why }                                      what went wrong, and the last lines of the client's log

import { client } from './client.js';
import { furnish } from './dom.js';
import { createShelf } from './shelf.js';
import { createSystem, Folder, Given, Kept } from './sys.js';

const tell = (message, transfer = []) => self.postMessage(message, transfer);
/** The last lines the client printed. */
const log = [];
const LOG_MOST = 60;
/** What the client prints as the player's characters come. */
const ROSTER = 'net: character select';
const fail = (error) =>
    tell({ t: 'failed', why: [error instanceof Error ? (error.stack ?? error.message) : String(error), ...log].join('\n') });

self.addEventListener('error', (event) => fail(event.error ?? event.message));
self.addEventListener('unhandledrejection', (event) => fail(event.reason));


const lines = new Map();
const clipboard = { text: '', write: (text) => { clipboard.text = text; tell({ t: 'copy', text }); } };
let page = null;
let leave = async () => {};

/**
 * What of the game's folder the client reads: its data, and the program itself, which some servers ask about. All else in it
 * (its own settings, screenshots, add-ons) stays unread.
 */
const isWanted = (path) => /^(?:data(?:\/|$)|wow\.exe$)/i.test(path);

/** Puts the player's own copy into the disk: what is in it by name, each file read only as the client asks for it. */
async function shelve(folder, node, path = '') {
    const inside = [];
    for await (const [name, entry] of folder) {
        const at = path === '' ? name : `${path}/${name}`;
        if (isWanted(at)) {
            inside.push(
                entry.kind === 'directory'
                    ? shelve(entry, node.within([name]), at)
                    : entry.getFile().then((file) => node.set(name, new Given(file)))
            );
        }
    }
    await Promise.all(inside);
}

/** The client as it was built, unpacked and compiled at once while it is unpacked. */
function compile(packed) {
    const plain = new Blob([packed]).stream().pipeThrough(new DecompressionStream('gzip'));
    return WebAssembly.compileStreaming(new Response(plain, { headers: { 'Content-Type': 'application/wasm' } }));
}

/** The page's sound: buffers are filled some way ahead of what is heard, and how far is told by what was played. */
function createSound(sound) {
    if (sound === null) {
        return { rate: 0, play() {}, attach() {} };
    }
    const FRAMES = 512;
    /** How many buffers are taken at a time. The client's mixer has a few more ready, and makes new ones while nothing else runs. */
    const READY = 8;
    /** How far ahead the page's own buffer is kept, in frames: a slow frame of the client's is not heard. */
    const AHEAD = Math.round(sound.rate * 0.12);
    /** How far at the most, for a while, where that was too little, as behind a loading screen. What is done is heard as much later. */
    const AHEAD_MOST = Math.round(sound.rate);
    /** How long it has to have been enough before it is less again, in frames. */
    const CALM = sound.rate * 2;
    let ahead = AHEAD;
    /** How much was played when that last changed. */
    let since = 0;
    let exports = null;
    let room = 0;
    let isOn = false;
    let sent = 0;
    let played = 0;
    let isFilling = false;

    const fill = async () => {
        if (isFilling || !isOn || exports === null) {
            return;
        }
        isFilling = true;
        while (isOn && sent - played < ahead) {
            for (let taken = 0; taken < READY && sent - played < ahead; taken++) {
                exports.benilla_sound(room, FRAMES, ((sent - played) / sound.rate) * 1000);
                const samples = new Float32Array(exports.memory.buffer, room, FRAMES * 2).slice();
                sound.port.postMessage(samples, [samples.buffer]);
                sent += FRAMES;
            }
            await new Promise((resolve) => setTimeout(resolve));
        }
        isFilling = false;
    };
    sound.port.onmessage = ({ data }) => {
        played = data;
        if (isOn && played === sent) {
            ahead = Math.min(AHEAD_MOST, ahead * 2);
            since = played;
        } else if (ahead > AHEAD && played - since > CALM) {
            ahead = Math.max(AHEAD, Math.round(ahead / 2));
            since = played;
        }
        void fill();
    };
    return {
        rate: sound.rate,
        play(on) {
            isOn = on;
            void fill();
        },
        attach(made) {
            exports = made;
            room = exports.benilla_sound_room(FRAMES);
        }
    };
}

/** How long the client's jobs run at a time, in milliseconds. A frame that is due waits no longer than that, and one job. */
const SLICE_MS = 4;

/** Has the client's jobs run between its frames, for as long as there are any (`web/jobs/queue.rs`). */
function runJobs(exports) {
    const { port1, port2 } = new MessageChannel();
    const next = () => port2.postMessage(null);
    port1.onmessage = () => (exports.benilla_jobs(SLICE_MS) === 1 ? next() : setTimeout(next, SLICE_MS));
    next();
}

async function start({ canvas, view, module: packed, env, game, config, sound: heard }) {
    const compiling = compile(packed);
    const root = new Folder();
    const shelf = await createShelf();
    const reader = new FileReaderSync();
    const sound = createSound(heard);

    root.within(['tmp']);
    for (const [path, { bytes, changed }] of await shelf.all()) {
        const parts = path.split('/').filter(Boolean);
        root.within(parts.slice(0, -1)).set(parts.at(-1), new Kept(bytes, changed));
    }
    // The settings a first visit begins with; from then on they are the player's.
    const settings = root.within(['app', 'benilla-config', 'WTF']);
    if (config && settings.get('Config.wtf') === undefined) {
        settings.set('Config.wtf', new Kept(new TextEncoder().encode(config), Date.now()));
    }
    await shelve(game, root.within(['game']));

    let ids = 0;
    let unended = '';
    const { system, attach, close } = createSystem({
        root,
        env: { WOW_INSTALL: '/game', ...env },
        read: (piece) => reader.readAsArrayBuffer(piece),
        keep: shelf.keep,
        connect(host, port, line) {
            const id = ++ids;
            lines.set(id, line);
            tell({ t: 'dial', id, host, port });
            return {
                send: (bytes) => tell({ t: 'send', id, bytes }, [bytes.buffer]),
                close: () => {
                    lines.delete(id);
                    tell({ t: 'hang', id });
                }
            };
        },
        // The client prints in pieces; a line is said once it is whole.
        print(level, text) {
            const said = (unended + text).split('\n');
            unended = said.pop();
            for (const line of said) {
                log.push(line);
                if (log.length > LOG_MOST) {
                    log.shift();
                }
                // Its own word for it, which `web/build.mjs` makes sure is still there.
                if (line.includes(ROSTER)) {
                    tell({ t: 'characters' });
                }
            }
        },
        sound,
        clipboard
    });
    page = furnish({ canvas, view, tell });
    /** Settled once the client has ended, which it says itself (`src/lib.rs`). */
    const over = new Promise((resolve) => {
        self.clientOver = () => {
            close();
            tell({ t: 'over' });
            resolve();
        };
    });
    const { init, run, end } = client(system);
    const exports = await init({ module_or_path: await compiling });
    attach(exports);
    sound.attach(exports);
    run();
    runJobs(exports);
    leave = async () => {
        end();
        await over;
        await shelf.settled();
    };
    tell({ t: 'started' });
}

self.addEventListener('message', ({ data }) => {
    switch (data.t) {
        case 'start':
            start(data).catch(fail);
            break;
        case 'event':
            page?.event(data.type, data.of);
            break;
        case 'view':
            page?.resize(data.view);
            break;
        case 'seen':
            page?.see(data.on);
            break;
        case 'whole':
            page?.whole(data.on);
            break;
        case 'paste':
            clipboard.text = data.text;
            break;
        case 'opened':
            lines.get(data.id)?.opened();
            break;
        case 'heard':
            lines.get(data.id)?.heard(new Uint8Array(data.bytes));
            break;
        case 'closed':
            lines.get(data.id)?.closed();
            lines.delete(data.id);
            break;
        case 'leave':
            leave().catch(() => undefined).then(() => tell({ t: 'left' }));
            break;
    }
});
