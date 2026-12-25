use crate::cell::Cell;
use crate::pin::Pin;
use crate::sys::pal::page;
use crate::sys::thread::{event, stop, wait};
use crate::time::Duration;

pub struct Parker {
    token: Cell<bool>,
    /// Keeps its address, which is what a wait is known by, to itself and even.
    _even: Cell<u32>,
}

unsafe impl Send for Parker {}
unsafe impl Sync for Parker {}

impl Parker {
    pub unsafe fn new_in_place(parker: *mut Parker) {
        unsafe { parker.write(Parker { token: Cell::new(false), _even: Cell::new(0) }) };
    }

    pub unsafe fn park(self: Pin<&Self>) {
        while !self.token.replace(false) {
            stop(event(&*self), None);
        }
    }

    pub unsafe fn park_timeout(self: Pin<&Self>, dur: Duration) {
        if !self.token.replace(false) {
            wait(event(&*self), Some(dur));
            self.token.set(false);
        }
    }

    pub fn unpark(self: Pin<&Self>) {
        self.token.set(true);
        unsafe { page::wake(event(&*self)) };
    }
}
