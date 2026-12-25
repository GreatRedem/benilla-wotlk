//! Thread-local storage that belongs to a thread, though all of them share the page's one real
//! thread: each has a table, and [`swap`] puts another's in place as it is switched to.

use crate::cell::UnsafeCell;
use crate::ptr;

pub type Key = usize;
type Dtor = unsafe extern "C" fn(*mut u8);

pub(crate) struct Table(Vec<*mut u8>);

struct State {
    dtors: Vec<Option<Dtor>>,
    main: Table,
    /// The running thread's table; null while it is the page's own.
    current: *mut Table,
}

struct Shared(UnsafeCell<State>);
// The page runs one thread at a time, and none is switched to in here.
unsafe impl Sync for Shared {}

static STATE: Shared = Shared(UnsafeCell::new(State {
    dtors: Vec::new(),
    main: Table(Vec::new()),
    current: ptr::null_mut(),
}));

unsafe fn table() -> *mut Table {
    let state = STATE.0.get();
    unsafe {
        if (*state).current.is_null() { &raw mut (*state).main } else { (*state).current }
    }
}

/// Keys count from 1: 0 is how `LazyKey` says it has none.
pub fn create(dtor: Option<Dtor>) -> Key {
    unsafe {
        let dtors = &mut (*STATE.0.get()).dtors;
        dtors.push(dtor);
        dtors.len()
    }
}

#[inline]
pub unsafe fn get(key: Key) -> *mut u8 {
    unsafe { (&(*table()).0).get(key).copied().unwrap_or(ptr::null_mut()) }
}

#[inline]
pub unsafe fn set(key: Key, value: *mut u8) {
    unsafe {
        let values = &mut (*table()).0;
        if values.len() <= key {
            values.resize(key + 1, ptr::null_mut());
        }
        values[key] = value;
    }
}

pub unsafe fn destroy(_key: Key) {}

pub(crate) fn new_table() -> *mut Table {
    Box::into_raw(Box::new(Table(Vec::new())))
}

/// Makes `next` the running thread's table, null for the page's own, and gives back the last one.
pub(crate) fn swap(next: *mut Table) -> *mut Table {
    unsafe { crate::mem::replace(&mut (*STATE.0.get()).current, next) }
}

/// Whether a thread of ours is running, and not the page itself.
pub(crate) fn in_thread() -> bool {
    unsafe { !(*STATE.0.get()).current.is_null() }
}

/// Drops what the running thread kept, as a system does when a thread ends.
pub(crate) unsafe fn run_dtors() {
    for _ in 0..5 {
        let mut any = false;
        let mut key = 1;
        while key <= unsafe { (&(*STATE.0.get()).dtors).len() } {
            let value = unsafe { get(key) };
            let dtor = unsafe { (&(*STATE.0.get()).dtors)[key - 1] };
            if !value.is_null() {
                unsafe { set(key, ptr::null_mut()) };
                if let Some(dtor) = dtor {
                    any = true;
                    unsafe { dtor(value) };
                }
            }
            key += 1;
        }
        if !any {
            break;
        }
    }
}

pub(crate) unsafe fn free_table(table: *mut Table) {
    drop(unsafe { Box::from_raw(table) });
}
