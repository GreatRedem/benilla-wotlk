//! What the page gives the program in place of an operating system: a clock, an environment, a
//! disk, sockets and a way to wait. `web/sys.js` is the other half, imported as `benilla_sys`.
//!
//! A call that can fail answers a count, or one of the negative codes [`error`] names.

use crate::io;

#[link(wasm_import_module = "benilla_sys")]
unsafe extern "C" {
    pub fn now_ms() -> f64;
    pub fn epoch_ms() -> f64;

    pub fn env_get(name: *const u8, name_len: usize, buf: *mut u8, cap: usize) -> i32;
    pub fn env_at(index: usize, buf: *mut u8, cap: usize) -> i32;

    pub fn print(level: u32, text: *const u8, len: usize);

    pub fn file_open(path: *const u8, len: usize, flags: u32) -> i32;
    pub fn file_close(file: i32);
    pub fn file_read(file: i32, at: f64, buf: *mut u8, len: usize) -> i32;
    pub fn file_write(file: i32, at: f64, buf: *const u8, len: usize) -> i32;
    pub fn file_size(file: i32) -> f64;
    pub fn file_truncate(file: i32, size: f64) -> i32;
    /// Writes the kind (0 a file, 1 a folder), the size and the time it was changed, as three `f64`.
    pub fn file_stat(path: *const u8, len: usize, out: *mut f64) -> i32;
    pub fn file_attr(file: i32, out: *mut f64) -> i32;
    pub fn dir_open(path: *const u8, len: usize) -> i32;
    /// The next name in a folder, or a negative number past the last one.
    pub fn dir_next(dir: i32, buf: *mut u8, cap: usize) -> i32;
    pub fn dir_close(dir: i32);
    pub fn dir_make(path: *const u8, len: usize) -> i32;
    pub fn dir_remove(path: *const u8, len: usize) -> i32;
    pub fn file_remove(path: *const u8, len: usize) -> i32;
    pub fn file_rename(from: *const u8, from_len: usize, to: *const u8, to_len: usize) -> i32;

    /// Runs `benilla_thread(start)` on a stack of its own once the page is idle.
    pub fn thread_start(start: *mut u8);
    /// Stops the calling thread, and no other, until [`wake`] names `what` or `ms` have passed
    /// (below zero: no limit). Only [`crate::sys::thread::wait`] may call it.
    pub fn wait(what: u32, ms: f64) -> i32;
    pub fn wake(what: u32);

    pub fn host_id(name: *const u8, len: usize) -> u32;
    pub fn sock_open(host: u32, port: u32) -> i32;
    /// 1 once open, 0 while it is being opened, or an error's code.
    pub fn sock_state(sock: i32) -> i32;
    /// Bytes that are here already, 0 at the end of the stream, or -8 when none have come yet.
    pub fn sock_read(sock: i32, buf: *mut u8, len: usize, keep: u32) -> i32;
    pub fn sock_write(sock: i32, buf: *const u8, len: usize) -> i32;
    pub fn sock_share(sock: i32);
    pub fn sock_shut(sock: i32);
    pub fn sock_close(sock: i32);
}

/// What a thread waiting on a socket waits for: odd, where every other wait is on an address.
pub fn sock_event(sock: i32) -> u32 {
    (sock as u32) * 2 + 1
}

pub const READ: u32 = 1;
pub const WRITE: u32 = 2;
pub const APPEND: u32 = 4;
pub const TRUNCATE: u32 = 8;
pub const CREATE: u32 = 16;
pub const CREATE_NEW: u32 = 32;

/// The longest path or value a call hands back in one piece.
pub const TEXT_MOST: usize = 4096;

pub fn error(code: i32) -> io::Error {
    match code {
        -1 => io::const_error!(io::ErrorKind::NotFound, "no such file or folder"),
        -2 => io::const_error!(io::ErrorKind::AlreadyExists, "it is there already"),
        -3 => io::const_error!(io::ErrorKind::NotADirectory, "not a folder"),
        -4 => io::const_error!(io::ErrorKind::IsADirectory, "a folder"),
        -5 => io::const_error!(io::ErrorKind::PermissionDenied, "the player's folder is only read"),
        -6 => io::const_error!(io::ErrorKind::DirectoryNotEmpty, "the folder is not empty"),
        -7 => io::const_error!(io::ErrorKind::InvalidInput, "not open for that"),
        -8 => io::const_error!(io::ErrorKind::WouldBlock, "nothing came in time"),
        -9 => io::const_error!(io::ErrorKind::ConnectionRefused, "the connection was refused"),
        -10 => io::const_error!(io::ErrorKind::ConnectionReset, "the connection was lost"),
        -11 => io::const_error!(io::ErrorKind::NotConnected, "not connected"),
        _ => io::const_error!(io::ErrorKind::Other, "the page could not do it"),
    }
}

/// A count as the caller's, or the error its code stands for.
pub fn count(answer: i32) -> io::Result<usize> {
    if answer < 0 { Err(error(answer)) } else { Ok(answer as usize) }
}
