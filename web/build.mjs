// Builds the client for the page, out of upstream's own files.
//
//   node web/build.mjs [folder]   into web/dist, or the folder named: `worker.js` and `client.pack`, which is all of it
//   node web/build.mjs quick      the same without the last optimization across all packages, and with the names of its
//                                 functions, to try something out
//   node web/build.mjs check      only looks for what does not compile
//
// It needs Rust as `rust-toolchain.toml` names it, with `rust-src`; wasm-bindgen's tool of the version in
// `Cargo.lock` (`cargo install wasm-bindgen-cli`, or a copy named by WASM_BINDGEN); and a clang that knows
// WebAssembly, for Lua: the one in Android's NDK does, or CLANG names another.
//
// Nothing of upstream's is changed by it, and all it makes is under `target/web` and `web/dist`.

import { spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { availableParallelism, homedir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { gzipSync } from 'node:zlib';

const web = import.meta.dirname;
const root = join(web, '..');
const made = join(root, 'target', 'web');
const words = process.argv.slice(2);
const checking = words.includes('check');
const quick = words.includes('quick');
const folder = words.find((word) => word !== 'check' && word !== 'quick');
const cargoDir = join(made, quick ? 'quick' : 'cargo');
const TARGET = 'wasm32-unknown-unknown';
const EXE = process.platform === 'win32' ? '.exe' : '';

const slashes = (path) => path.replaceAll('\\', '/');

function run(program, args, options = {}) {
    const { status, error } = spawnSync(program, args, { cwd: root, stdio: 'inherit', ...options });
    if (error || status !== 0) {
        throw new Error(`${program} ${args[0]} failed${error ? `: ${error.message}` : ''}`);
    }
}

function ask(program, args) {
    const { status, error, stdout, stderr } = spawnSync(program, args, { cwd: root, encoding: 'utf8' });
    if (error || status !== 0) {
        throw new Error(`${program} ${args.join(' ')}: ${error?.message ?? stderr}`);
    }
    return stdout.trim();
}

/** A file is written only when it changes, or all that reads it is compiled again. */
function write(path, text) {
    if (!existsSync(path) || readFileSync(path, 'utf8') !== text) {
        writeFileSync(path, text);
    }
}

function findClang() {
    const { CLANG, ANDROID_NDK_HOME, NDK_HOME, ANDROID_HOME, ANDROID_SDK_ROOT } = process.env;
    if (CLANG) {
        return CLANG;
    }
    const inside = (folder) => (folder && existsSync(folder) ? readdirSync(folder).map((name) => join(folder, name)) : []);
    const kits = [ANDROID_NDK_HOME, NDK_HOME, ...[ANDROID_HOME, ANDROID_SDK_ROOT].flatMap((sdk) => inside(sdk && join(sdk, 'ndk')).toReversed())];
    for (const kit of kits.filter(Boolean)) {
        for (const host of inside(join(kit, 'toolchains/llvm/prebuilt'))) {
            const clang = join(host, 'bin', `clang${EXE}`);
            if (existsSync(clang)) {
                return clang;
            }
        }
    }
    throw new Error("no clang for the client's Lua: install Android's NDK, or name one in CLANG");
}

/** Where cargo keeps a package as it was published, of the version in upstream's lock file. */
function published(name) {
    const version = new RegExp(`^name = "${name}"\\r?\\nversion = "([^"]+)"`, 'm').exec(readFileSync(join(root, 'Cargo.lock'), 'utf8'))?.[1];
    const sources = join(process.env.CARGO_HOME ?? join(homedir(), '.cargo'), 'registry', 'src');
    const find = () => (existsSync(sources) ? readdirSync(sources) : []).map((place) => join(sources, place, `${name}-${version}`)).find(existsSync);
    if (find() === undefined) {
        run('cargo', ['fetch', '--locked', '--target', TARGET]);
    }
    const found = find();
    if (found === undefined) {
        throw new Error(`cargo has no ${name} ${version}`);
    }
    return found;
}

/** A copy of `bevy_tasks` whose jobs wait in a queue of ours (`web/jobs/queue.rs`), where its own hands them to the browser. */
function withOurJobs(from) {
    const to = join(made, 'bevy_tasks');
    const changes = {
        'src/lib.rs': [
            ['mod executor;\n', 'mod executor;\nmod queue;\n'],
            ['pub use futures_lite::future::block_on;', 'pub use queue::block_on;']
        ],
        'src/task.rs': [
            ['                use bevy_platform::exports::wasm_bindgen_futures::spawn_local;\n', ''],
            ['                spawn_local(async move {', '                crate::queue::add(async move {']
        ]
    };
    for (const file of readdirSync(from, { recursive: true, withFileTypes: true })) {
        if (!file.isFile() || file.name === 'Cargo.lock') {
            continue;
        }
        const path = slashes(join(file.parentPath, file.name)).slice(slashes(from).length + 1);
        let text = readFileSync(join(from, path), 'utf8').replaceAll('\r\n', '\n');
        for (const [old, next] of changes[path] ?? []) {
            if (text.split(old).length !== 2) {
                throw new Error(`bevy_tasks has changed: ${path} no longer has exactly one of:\n${old}`);
            }
            text = text.replace(old, () => next);
        }
        mkdirSync(dirname(join(to, path)), { recursive: true });
        write(join(to, path), text);
    }
    write(join(to, 'src/queue.rs'), readFileSync(join(web, 'jobs', 'queue.rs'), 'utf8'));
    return to;
}

/** Upstream's own `[patch.crates-io]`, with whole paths, and over it the stand-ins for the page. */
function patches() {
    const manifest = readFileSync(join(root, 'Cargo.toml'), 'utf8').replaceAll('\r\n', '\n');
    const table = manifest.split('\n[patch.crates-io]\n')[1]?.split(/\n\[/)[0];
    if (!table) {
        throw new Error("upstream's Cargo.toml has no [patch.crates-io] any more");
    }
    const places = new Map([...table.matchAll(/^([\w-]+) = \{ path = "([^"]+)" \}/gm)].map(([, name, path]) => [name, join(root, path)]));
    for (const name of readdirSync(join(web, 'stand-ins'))) {
        places.set(name, join(web, 'stand-ins', name));
    }
    places.set('bevy_tasks', withOurJobs(places.get('bevy_tasks') ?? published('bevy_tasks')));
    return [...places].map(([name, path]) => `${name} = { path = ${JSON.stringify(slashes(path))} }`).join('\n');
}

const RUSTFLAGS = [
    '--cfg=getrandom_backend="wasm_js"',
    '-Ctarget-feature=+simd128,+bulk-memory,+nontrapping-fptoint,+sign-ext,+mutable-globals'
];

// The one line of the client's log that the page goes by (`ROSTER` in `page/worker.js`).
if (!readFileSync(join(root, 'crates/benilla-app/src/net/session.rs'), 'utf8').includes('"net: character select')) {
    throw new Error('crates/benilla-app/src/net/session.rs says in another way that the characters came: see `ROSTER` in web/page/worker.js');
}

mkdirSync(made, { recursive: true });
const toolchain = ask('rustc', ['--print', 'sysroot']);
run(process.execPath, [join(web, 'std', 'apply.mjs'), toolchain, join(made, 'std')]);

write(
    join(made, 'config.toml'),
    `[patch.crates-io]\n${patches()}\n\n[target.${TARGET}]\nrustflags = ${JSON.stringify(RUSTFLAGS)}\n`
);

// Upstream's lock file, so that every package is of the version it is natively. Cargo adds the few of ours.
const lock = join(web, 'Cargo.lock');
const theirs = join(root, 'Cargo.lock');
const seen = join(made, 'Cargo.lock.seen');
if (!existsSync(lock) || !existsSync(seen) || readFileSync(seen, 'utf8') !== readFileSync(theirs, 'utf8')) {
    copyFileSync(theirs, lock);
    copyFileSync(theirs, seen);
}

const commit = (format) => ask('git', ['log', '-1', `--format=${format}`, '--date=short']);
run(
    'cargo',
    [
        checking ? 'check' : 'build',
        '--manifest-path',
        join(web, 'Cargo.toml'),
        '--config',
        join(made, 'config.toml'),
        '--target',
        TARGET,
        '--release',
        '-Zbuild-std=std,panic_abort',
        ...(quick ? ['--config', 'profile.release.lto=false'] : []),
        // One core is left to whoever works at this computer, and one to what else runs on it.
        `-j${Math.max(1, availableParallelism() - 2)}`,
        ...(checking ? ['--message-format=short', '--keep-going'] : [])
    ],
    {
        env: {
            ...process.env,
            RUSTC_BOOTSTRAP: '1',
            __CARGO_TESTS_ONLY_SRC_ROOT: join(made, 'std'),
            CARGO_TARGET_DIR: cargoDir,
            WEB_CLANG: findClang(),
            WEB_DESCRIBE: ask('git', ['describe', '--always', '--tags']),
            WEB_SHA: commit('%H'),
            WEB_SHORT: commit('%h'),
            WEB_DATE: commit('%cd')
        }
    }
);
if (checking) {
    process.exit();
}

const bound = join(made, 'bound');
const wasm = join(cargoDir, TARGET, 'release', 'benilla_web.wasm');
rmSync(bound, { recursive: true, force: true });
run(process.env.WASM_BINDGEN ?? 'wasm-bindgen', [
    ...['--target', 'web', '--no-typescript', '--out-dir', bound, '--out-name', 'client'],
    // A third of all that is downloaded, and of use to nobody but who looks into the client.
    ...(quick ? [] : ['--remove-name-section']),
    wasm
]);

/**
 * Rust keeps the path of every file that can tell of a fault, and most of them lie in the home folder of whoever builds.
 * What that is called is nobody else's business: as many other letters stand in its place, so nothing in the file moves.
 */
function withoutHome(bytes) {
    for (const home of [homedir(), slashes(homedir())]) {
        for (let at = bytes.indexOf(home); at !== -1; at = bytes.indexOf(home, at + home.length)) {
            bytes.fill('~', at, at + home.length);
        }
    }
    return bytes;
}

const plain = withoutHome(readFileSync(join(bound, 'client_bg.wasm')));
const strange = WebAssembly.Module.imports(new WebAssembly.Module(plain)).filter(({ module }) => module === 'env');
if (strange.length > 0) {
    throw new Error(`the client asks for what nobody gives it: ${strange.map(({ name }) => name).join(', ')}`);
}

/** The glue wasm-bindgen writes is a module that brings its own system: it becomes a function that is given ours. */
function glue() {
    const text = readFileSync(join(bound, 'client.js'), 'utf8');
    const system = /^import \* as (\w+) from ["']benilla_sys["'];?$/gm;
    const names = [...text.matchAll(system)].map(([, name]) => name);
    if (names.length === 0) {
        throw new Error('wasm-bindgen names the system in another way than before: see `glue` in web/build.mjs');
    }
    const body = text
        .replace(system, '')
        .replace(/^export \{.*\};?$/gm, '')
        .replace(/^export /gm, '')
        .replaceAll('import.meta.url', "''");
    return `function client(system) {\n${names.map((name) => `const ${name} = system;`).join('\n')}\n${body}\nreturn { init: __wbg_init, run: start, end };\n}\n`;
}

/** The worker is one plain script, so that a page may start it from wherever it keeps it. */
const part = (name) =>
    readFileSync(join(web, 'page', name), 'utf8')
        .replace(/^import .*;$/gm, '')
        .replace(/^export /gm, '');

const out = resolve(folder ?? join(web, 'dist'));
mkdirSync(out, { recursive: true });
writeFileSync(join(out, 'worker.js'), `'use strict';\n${[part('sys.js'), part('dom.js'), part('shelf.js'), glue(), part('worker.js')].join('\n')}`);
const packed = gzipSync(plain, { level: 9 });
writeFileSync(join(out, 'client.pack'), packed);
console.log(`the client is in ${out}: ${(packed.length / 2 ** 20).toFixed(1)} MB, ${(plain.length / 2 ** 20).toFixed(1)} MB unpacked`);
