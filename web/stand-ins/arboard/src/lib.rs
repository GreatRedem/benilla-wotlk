//! In place of arboard: the browser's clipboard. A page may read it only once the player pastes, so
//! what `get_text` gives is the text of the last paste, which `web/page/sys.js` keeps.

use std::fmt;

#[link(wasm_import_module = "benilla_sys")]
extern "C" {
    /// Copies the text into `buf` if it fits, and says how long it is either way.
    fn clip_read(buf: *mut u8, cap: usize) -> usize;
    fn clip_write(text: *const u8, len: usize);
}

#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    ContentNotAvailable,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the clipboard holds no text")
    }
}

impl std::error::Error for Error {}

pub struct Clipboard(());

impl Clipboard {
    pub fn new() -> Result<Self, Error> {
        Ok(Self(()))
    }

    pub fn get_text(&mut self) -> Result<String, Error> {
        let mut text = vec![0u8; 4096];
        loop {
            // SAFETY: the page writes at most the length it is given.
            let len = unsafe { clip_read(text.as_mut_ptr(), text.len()) };
            let fits = len <= text.len();
            text.resize(len, 0);
            if fits {
                return String::from_utf8(text)
                    .ok()
                    .filter(|text| !text.is_empty())
                    .ok_or(Error::ContentNotAvailable);
            }
        }
    }

    pub fn set_text(&mut self, text: impl Into<String>) -> Result<(), Error> {
        let text = text.into();
        // SAFETY: the page copies the text before it returns.
        unsafe { clip_write(text.as_ptr(), text.len()) };
        Ok(())
    }
}
