# The client in a page

`web/` builds the client for a browser (Chrome or Edge, on a computer) out of upstream's own files. The game's data is the
player's own copy, a folder they choose; it is read where it lies and goes nowhere. Nothing here is needed for the native
client, and the native client is not changed by it.

```sh
node web/build.mjs                # into web/dist: worker.js and client.pack, which is all of it
node web/build.mjs <folder>       # into the folder that serves them
node web/build.mjs quick          # without the last optimization, and with the functions' names, to try something out
node web/build.mjs check          # only looks for what does not compile
```

It needs Rust as `rust-toolchain.toml` names it with `rust-src`, `wasm-bindgen` of the version in `Cargo.lock` (or a copy
named by `WASM_BINDGEN`), and a clang that knows WebAssembly: the one in Android's NDK does, or `CLANG` names another. The
first build takes half an hour on six cores, one after an update some twenty minutes.

## Taking an update from upstream

```sh
git fetch upstream
git merge upstream/main
node web/build.mjs
```

What is ours lies in `web/`, which upstream does not have. Five of upstream's files carry a few lines of ours, each marked
with `wasm32`, but for the sound library's, where a line is taken out. They stand where upstream seldom changes anything: a
line of ours that is wanted elsewhere goes to such a place too (`git log -L` says how often one is touched).

| File                                           | What for                                                             |
| ---------------------------------------------- | -------------------------------------------------------------------- |
| `crates/benilla-mpq/src/lib.rs`                | reading an archive at a place, which each system does its own way    |
| `crates/benilla-app/src/ui_chat/logging.rs`    | the time of day where the player is                                  |
| `crates/benilla-app/src/ui_script/glue_mgr.rs` | the way in opens on the characters, never on the list of realms      |
| `third_party/mlua-sys/src/lua51/lua.rs`        | Lua's whole numbers have 64 bits, as natively                        |
| `third_party/kira/src/sound.rs`                | music that is read as it plays, which needs the threads of `web/std` |

A build stops with the name of a file wherever something it leans on has changed.

## How it works

The client asks a system for files, threads, sockets, a clock and an environment, by way of Rust's standard library. So it
is that library which is given a page's answers, and not the client:

- `std/`: the files of Rust's library that are empty for a browser, filled. `std/apply.mjs` puts them into a copy of the
  library, and cargo builds the client with that. A thread has a stack of its own and runs until it waits; then the call is
  put aside (`WebAssembly.Suspending`) and goes on when what it waited for has come. The client's own frames never wait.
- `stand-ins/`: packages in place of a few that cannot be in a page: the clipboard, the sound device, the allocator, the
  log, a clock of the browser's, and the building of Lua, whose C is upstream's as it is.
- `jobs/`: the queue the client's background jobs wait in. It goes into a copy of `bevy_tasks`.
- `page/`: the JavaScript, one worker. `sys.js` is the other half of `std/`; `dom.js` is a page for the window layer,
  which finds none in a worker; `shelf.js` keeps what the client writes; `worker.js` starts it all, and its first lines say
  what it and the page tell each other.

The page itself, with the canvas, the player's hands, the loudspeaker and the way to the server, is whoever's site it is.
