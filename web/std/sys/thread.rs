//! Threads on the page's one real thread. Each has a stack of its own, runs until it waits, and is
//! resumed by the page when what it waits for has come: `WebAssembly.Suspending` in `web/sys.js`.
//! They take turns, so nothing runs at the same time as anything else. The page itself can never
//! wait: a sleep there returns at once.

use crate::alloc::{Layout, alloc, dealloc};
use crate::arch::asm;
use crate::cell::Cell;
use crate::ffi::CStr;
use crate::io;
use crate::num::NonZero;
use crate::sync::Arc;
use crate::sync::atomic::{AtomicU32, Ordering::Relaxed};
use crate::sys::pal::page;
use crate::sys::thread_local::key;
use crate::thread::ThreadInit;
use crate::time::Duration;

pub const DEFAULT_MIN_STACK_SIZE: usize = 1024 * 1024;

/// The page's own stack pointer with nothing on it, which is where a waiting thread leaves it.
static IDLE_STACK: AtomicU32 = AtomicU32::new(0);

struct Done(Cell<bool>);
unsafe impl Send for Done {}
unsafe impl Sync for Done {}

pub struct Thread {
    done: Arc<Done>,
}

struct Start {
    top: u32,
    init: Box<ThreadInit>,
    done: Arc<Done>,
    stack: *mut u8,
    layout: Layout,
}

#[inline(always)]
fn stack_pointer() -> u32 {
    let at: u32;
    unsafe {
        asm!(".globaltype __stack_pointer, i32", "global.get __stack_pointer", "local.set {}", out(local) at)
    };
    at
}

#[inline(always)]
unsafe fn set_stack_pointer(at: u32) {
    unsafe {
        asm!(".globaltype __stack_pointer, i32", "local.get {}", "global.set __stack_pointer", in(local) at)
    };
}

impl Thread {
    // unsafe: see thread::Builder::spawn_unchecked for safety requirements
    pub unsafe fn new(stack: usize, init: Box<ThreadInit>) -> io::Result<Thread> {
        let size = stack.max(DEFAULT_MIN_STACK_SIZE).next_multiple_of(16);
        let layout = Layout::from_size_align(size, 16).map_err(|_| io::Error::UNSUPPORTED_PLATFORM)?;
        let stack = unsafe { alloc(layout) };
        if stack.is_null() {
            return Err(io::ErrorKind::OutOfMemory.into());
        }
        let done = Arc::new(Done(Cell::new(false)));
        let start = Start {
            top: stack as u32 + size as u32,
            init,
            done: done.clone(),
            stack,
            layout,
        };
        unsafe { page::thread_start(Box::into_raw(Box::new(start)).cast()) };
        Ok(Thread { done })
    }

    pub fn join(self) {
        while !self.done.0.get() {
            stop(event(&*self.done), None);
        }
    }
}

/// Called by the page with nothing else on the stack. It keeps nothing in memory of its own: what
/// is below the page's stack pointer is the page's again as soon as the thread first waits.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn benilla_thread(start: *mut u8) {
    let idle = stack_pointer();
    IDLE_STACK.store(idle, Relaxed);
    unsafe {
        set_stack_pointer((*start.cast::<Start>()).top);
        run(start.cast());
        set_stack_pointer(IDLE_STACK.load(Relaxed));
    }
}

#[inline(never)]
unsafe fn run(start: *mut Start) {
    let Start { init, done, stack, layout, .. } = *unsafe { Box::from_raw(start) };
    let table = key::new_table();
    key::swap(table);
    init.init()();
    unsafe {
        key::run_dtors();
        crate::rt::thread_cleanup();
        key::swap(crate::ptr::null_mut());
        key::free_table(table);
    }
    done.0.set(true);
    unsafe {
        page::wake(event(&*done));
        // Still standing on it, and nothing else runs before the page has its own back.
        dealloc(stack, layout);
    }
}

/// What a wait on `of` is known by: its address, which is even.
pub(crate) fn event<T>(of: &T) -> u32 {
    of as *const T as u32
}

/// Stops the calling thread until `what` is woken or `limit` has passed; whether it was woken. The
/// page cannot stop, and is told `None`.
#[inline(never)]
pub(crate) fn wait(what: u32, limit: Option<Duration>) -> Option<bool> {
    if !key::in_thread() {
        return None;
    }
    let ms = limit.map_or(-1.0, |limit| limit.as_secs_f64() * 1000.0);
    let table = key::swap(crate::ptr::null_mut());
    let at = stack_pointer();
    let woken = unsafe {
        set_stack_pointer(IDLE_STACK.load(Relaxed));
        let woken = page::wait(what, ms);
        set_stack_pointer(at);
        woken
    };
    key::swap(table);
    Some(woken == 1)
}

/// [`wait`] where there is no going on without it.
pub(crate) fn stop(what: u32, limit: Option<Duration>) -> bool {
    wait(what, limit).unwrap_or_else(|| panic!("the page itself cannot wait for another thread"))
}

pub fn available_parallelism() -> io::Result<NonZero<usize>> {
    Ok(NonZero::<usize>::MIN)
}

pub fn current_os_id() -> Option<u64> {
    None
}

pub fn yield_now() {}

pub fn set_name(_name: &CStr) {}

pub fn sleep(dur: Duration) {
    let nobody = 0u32;
    wait(event(&nobody), Some(dur));
}
