//! Compiles upstream's Lua 5.1 (`third_party/lua-src/lua-5.1.5`) for the page, with the little of a
//! C library it calls (`libc/`). Run by `mlua-sys`'s build script; `web/build.mjs` names the clang.

use std::env;
use std::path::{Path, PathBuf};

pub enum Version {
    Lua51,
}
pub use self::Version::*;

#[derive(Default)]
pub struct Build(());

pub struct Artifacts {
    lib_dir: PathBuf,
}

/// Lua's files and system: the client takes both libraries out of its scripts' reach, and there is
/// no file here to open. `libc/libc.c` has the empty tables that stand for them.
const LEFT_OUT: [&str; 3] = ["liolib.c", "loslib.c", "linit.c"];

impl Build {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn build(&self, _: Version) -> Artifacts {
        let target = env::var("TARGET").expect("TARGET");
        assert_eq!(
            target, "wasm32-unknown-unknown",
            "this stand-in is the page's only"
        );
        let clang =
            PathBuf::from(env::var_os("WEB_CLANG").expect("WEB_CLANG: build with web/build.mjs"));
        println!("cargo:rerun-if-env-changed=WEB_CLANG");

        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let lua = here.join("../../../third_party/lua-src/lua-5.1.5");
        let libc = here.join("libc");
        let lib_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR")).join("lib");

        let mut config = cc::Build::new();
        config
            .cargo_metadata(false)
            .no_default_flags(true)
            .warnings(false)
            .compiler(&clang)
            .archiver(clang.with_file_name(if cfg!(windows) {
                "llvm-ar.exe"
            } else {
                "llvm-ar"
            }))
            .flag("--target=wasm32-unknown-unknown")
            .flag("-O3")
            .flag("-ffreestanding")
            .flag("-nostdlibinc")
            .flag("-fno-builtin-printf")
            .flag("-w")
            // `longjmp`, which is how Lua raises an error, as an exception of WebAssembly's.
            .flag("-mexception-handling")
            .flag("-mllvm")
            .flag("-wasm-enable-sjlj")
            // A number too big for an integer is clamped, where the plain instruction traps.
            .flag("-mnontrapping-fptoint")
            .flag("-mbulk-memory")
            .flag("-msign-ext")
            // `lua_Integer` is `ptrdiff_t`: 64 bits, as in the native client and in `mlua-sys`.
            .flag("-D__PTRDIFF_TYPE__=long long")
            .flag("-DLUA_USELONGLONG")
            .include(libc.join("include"))
            .include(&lua)
            .out_dir(&lib_dir);

        for folder in [&lua, &libc, &libc.join("include")] {
            for entry in std::fs::read_dir(folder).expect("the C sources").flatten() {
                let path = entry.path();
                println!("cargo:rerun-if-changed={}", path.display());
                let name = entry.file_name();
                if path.extension().is_some_and(|e| e == "c")
                    && !LEFT_OUT.iter().any(|left| name == *left)
                {
                    config.file(path);
                }
            }
        }
        config.compile("lua5.1");
        Artifacts { lib_dir }
    }
}

impl Artifacts {
    pub fn print_cargo_metadata(&self) {
        println!("cargo:rustc-link-search=native={}", self.lib_dir.display());
        println!("cargo:rustc-link-lib=static:-bundle=lua5.1");
    }
}
