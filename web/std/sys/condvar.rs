use crate::cell::Cell;
use crate::sys::pal::page;
use crate::sys::sync::Mutex;
use crate::sys::thread::{event, stop, wait};
use crate::time::Duration;

pub struct Condvar {
    told: Cell<u32>,
}

unsafe impl Send for Condvar {}
unsafe impl Sync for Condvar {}

impl Condvar {
    #[inline]
    pub const fn new() -> Condvar {
        Condvar { told: Cell::new(0) }
    }

    /// Wakes them all: a waiter always looks again at what it waits for.
    #[inline]
    pub fn notify_one(&self) {
        self.notify_all();
    }

    #[inline]
    pub fn notify_all(&self) {
        self.told.set(self.told.get().wrapping_add(1));
        unsafe { page::wake(event(self)) };
    }

    pub unsafe fn wait(&self, mutex: &Mutex) {
        let told = self.told.get();
        unsafe { mutex.unlock() };
        while self.told.get() == told {
            stop(event(self), None);
        }
        mutex.lock();
    }

    pub unsafe fn wait_timeout(&self, mutex: &Mutex, dur: Duration) -> bool {
        let told = self.told.get();
        unsafe { mutex.unlock() };
        wait(event(self), Some(dur));
        mutex.lock();
        self.told.get() != told
    }
}
