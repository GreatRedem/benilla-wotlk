//! The environment the page hands the program: `WOW_USER` and the rest read as they do natively.

use crate::ffi::{OsStr, OsString};
use crate::sys::pal::page;
use crate::{fmt, io};

pub struct Env(usize);

impl fmt::Debug for Env {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Env")
    }
}

fn text(mut call: impl FnMut(*mut u8, usize) -> i32) -> Option<String> {
    let mut buf = vec![0u8; page::TEXT_MOST];
    let len = usize::try_from(call(buf.as_mut_ptr(), buf.len())).ok()?;
    buf.truncate(len);
    String::from_utf8(buf).ok()
}

impl Iterator for Env {
    type Item = (OsString, OsString);
    fn next(&mut self) -> Option<(OsString, OsString)> {
        let at = self.0;
        let line = text(|buf, cap| unsafe { page::env_at(at, buf, cap) })?;
        self.0 += 1;
        let (name, value) = line.split_once('=')?;
        Some((name.into(), value.into()))
    }
}

pub fn env() -> Env {
    Env(0)
}

pub fn getenv(name: &OsStr) -> Option<OsString> {
    let name = name.as_encoded_bytes();
    text(|buf, cap| unsafe { page::env_get(name.as_ptr(), name.len(), buf, cap) }).map(Into::into)
}

pub unsafe fn setenv(_: &OsStr, _: &OsStr) -> io::Result<()> {
    Err(io::const_error!(io::ErrorKind::Unsupported, "cannot set env vars on this platform"))
}

pub unsafe fn unsetenv(_: &OsStr) -> io::Result<()> {
    Err(io::const_error!(io::ErrorKind::Unsupported, "cannot unset env vars on this platform"))
}
