// Makes the browser's copy of Rust's standard library: the pinned toolchain's own source, with the
// files the browser target leaves empty replaced by those in `sys/`. The toolchain is not touched.
//
//   node web/std/apply.mjs <toolchain folder> <folder to write>
//
// A replacement that no longer fits stops the build here, with the file's name, and not in the game.

import { cpSync, existsSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const [toolchain, out] = process.argv.slice(2);
const from = join(toolchain, 'lib/rustlib/src/rust/library');
const ours = join(import.meta.dirname, 'sys');
if (!existsSync(from)) {
    throw new Error(`no library source at ${from}: rustup component add rust-src`);
}
// The library is copied once for a toolchain; after that only what differs is written, so that nothing is compiled again
// for a file that is as it was.
const stamp = join(out, 'made-from.txt');
const version = readFileSync(join(toolchain, 'lib/rustlib/multirust-channel-manifest.toml'), 'utf8').match(/^date = .*$/m)?.[0] ?? toolchain;
if (!existsSync(stamp) || readFileSync(stamp, 'utf8') !== version) {
    rmSync(out, { recursive: true, force: true });
    cpSync(from, out, { recursive: true });
    writeFileSync(stamp, version);
}
const std = join(out, 'std/src');
const write = (place, text) => {
    const path = join(std, place);
    if (!existsSync(path) || readFileSync(path, 'utf8') !== text) {
        writeFileSync(path, text);
    }
};

const FILES = {
    'fs.rs': 'sys/fs/unsupported.rs',
    'time.rs': 'sys/time/unsupported.rs',
    'env.rs': 'sys/env/unsupported.rs',
    'paths.rs': 'sys/paths/unsupported.rs',
    'stdio.rs': 'sys/stdio/unsupported.rs',
    'net.rs': 'sys/net/connection/unsupported.rs',
    'thread.rs': 'sys/thread/unsupported.rs',
    'parking.rs': 'sys/sync/thread_parking/unsupported.rs',
    'mutex.rs': 'sys/sync/mutex/no_threads.rs',
    'condvar.rs': 'sys/sync/condvar/no_threads.rs',
    'pal.rs': 'sys/pal/wasm/mod.rs'
};
for (const [file, place] of Object.entries(FILES)) {
    if (!existsSync(join(from, 'std/src', place))) {
        throw new Error(`${place} is no longer in Rust's library: web/std/sys/${file} needs a new place`);
    }
    write(place, readFileSync(join(ours, file), 'utf8'));
}
write('sys/pal/wasm/page.rs', readFileSync(join(ours, 'page.rs'), 'utf8'));
write('sys/thread_local/key/page.rs', readFileSync(join(ours, 'tls_key.rs'), 'utf8'));

const edit = (place, changes) => {
    let text = readFileSync(join(from, 'std/src', place), 'utf8').replaceAll('\r\n', '\n');
    for (const [old, next] of changes) {
        if (text.split(old).length !== 2) {
            throw new Error(`${place} no longer has exactly one of:\n${old}`);
        }
        text = text.replace(old, () => next);
    }
    write(place, text);
};

// Storage of a thread's own, kept by key as on a system without native support for it.
edit('sys/thread_local/mod.rs', [
    [
        '    any(\n        all(target_family = "wasm", not(target_feature = "atomics")),\n        target_os = "uefi",\n        target_os = "zkvm",\n        target_os = "trusty",\n        target_os = "vexos",\n    ) => {\n        mod no_threads;',
        '    all(target_family = "wasm", target_os = "unknown") => {\n        mod os;\n        pub use os::{Storage, thread_local_inner, value_align};\n        pub(crate) use os::{LocalPointer, local_pointer};\n    }\n    any(\n        target_os = "uefi",\n        target_os = "zkvm",\n        target_os = "trusty",\n        target_os = "vexos",\n    ) => {\n        mod no_threads;'
    ],
    [
        '        target_os = "motor" => {\n            mod racy;',
        '        all(target_family = "wasm", target_os = "unknown") => {\n            mod page;\n            mod racy;\n            pub(super) use page::{Key, get, set};\n            pub(super) use racy::LazyKey;\n            use page::{create, destroy};\n            pub(crate) use page::{free_table, in_thread, new_table, run_dtors, swap};\n        }\n        target_os = "motor" => {\n            mod racy;'
    ]
]);
// What the locks and sockets wait with.
edit('sys/thread/mod.rs', [
    ['    _ => {\n        mod unsupported;\n', '    _ => {\n        mod unsupported;\n        pub(crate) use unsupported::{event, stop, wait};\n']
]);
edit('thread/current.rs', [
    ['        target_thread_local => {', '        all(target_thread_local, not(target_family = "wasm")) => {']
]);
if (!readFileSync(join(from, 'std/src/lib.rs'), 'utf8').includes('asm_experimental_arch')) {
    edit('lib.rs', [['#![feature(allocator_internals)]', '#![feature(allocator_internals)]\n#![feature(asm_experimental_arch)]']]);
}
console.log(`the browser's library is in ${out}`);
