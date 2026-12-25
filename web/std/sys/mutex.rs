use crate::cell::Cell;
use crate::sys::pal::page;
use crate::sys::thread::{event, stop};

pub struct Mutex {
    // One thread runs at a time, so a Cell will do.
    locked: Cell<u32>,
}

unsafe impl Send for Mutex {}
unsafe impl Sync for Mutex {}

impl Mutex {
    #[inline]
    pub const fn new() -> Mutex {
        Mutex { locked: Cell::new(0) }
    }

    /// 2 says somebody waits for it. Only a thread that waited while holding it can be in the way.
    #[inline]
    pub fn lock(&self) {
        while self.locked.get() != 0 {
            self.locked.set(2);
            stop(event(self), None);
        }
        self.locked.set(1);
    }

    #[inline]
    pub unsafe fn unlock(&self) {
        if self.locked.replace(0) == 2 {
            unsafe { page::wake(event(self)) };
        }
    }

    #[inline]
    pub fn try_lock(&self) -> bool {
        let free = self.locked.get() == 0;
        if free {
            self.locked.set(1);
        }
        free
    }
}
