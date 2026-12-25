//! How the page's module is linked: what `web/page` calls in it, and as much stack as the native
//! client's main thread has (`benilla_app::MAIN_THREAD_STACK`). Here and not in the flags of every
//! crate, as some of the libraries are linked by themselves too.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-link-arg-cdylib=-zstack-size=8388608");
    for name in [
        "benilla_thread",
        "benilla_jobs",
        "benilla_sound",
        "benilla_sound_room",
    ] {
        println!("cargo:rustc-link-arg-cdylib=--export={name}");
    }
}
