//! In place of mimalloc, which is C and maps memory of the system's: the allocator Rust itself has
//! for a page, but one that asks the page for much at a time. The page takes about as long to give
//! 64 KB, which is what Rust's asks for, as to give megabytes, and the client's worlds need 2 GB: it
//! spent more of its loading on asking than on all else together.

use std::alloc::{GlobalAlloc, Layout};
use std::arch::wasm32::memory_grow;
use std::cell::UnsafeCell;
use std::ptr::null_mut;

use dlmalloc::{Allocator, Dlmalloc};

const PAGE: usize = 64 << 10;
/// How much is asked for at a time.
const PIECE: usize = 32 << 20;

/// The page's memory, which only grows.
struct Page;

// SAFETY: what is handed out is the page's own new memory, and nobody else's.
unsafe impl Allocator for Page {
    fn alloc(&self, size: usize) -> (*mut u8, usize, u32) {
        // Near the end of what a page may have, just as much as is needed.
        for size in [size.next_multiple_of(PIECE), size.next_multiple_of(PAGE)] {
            let at = memory_grow::<0>(size / PAGE);
            if at != usize::MAX {
                let start = at * PAGE;
                // The very last bytes are left, as no address may come after them.
                let size = if start.wrapping_add(size) == 0 {
                    size - 16
                } else {
                    size
                };
                return (start as *mut u8, size, 0);
            }
        }
        (null_mut(), 0, 0)
    }

    fn remap(&self, _: *mut u8, _: usize, _: usize, _: bool) -> *mut u8 {
        null_mut()
    }

    fn free_part(&self, _: *mut u8, _: usize, _: usize) -> bool {
        false
    }

    fn free(&self, _: *mut u8, _: usize) -> bool {
        false
    }

    fn can_release_part(&self, _: u32) -> bool {
        false
    }

    fn allocates_zeros(&self) -> bool {
        true
    }

    fn page_size(&self) -> usize {
        PAGE
    }
}

struct Heap(UnsafeCell<Dlmalloc<Page>>);

// SAFETY: the page runs one of the client's threads at a time, and none of them stops in here.
unsafe impl Sync for Heap {}

static HEAP: Heap = Heap(UnsafeCell::new(Dlmalloc::new_with_allocator(Page)));

pub struct MiMalloc;

// SAFETY: as `HEAP` says, and the rest is dlmalloc's own word.
unsafe impl GlobalAlloc for MiMalloc {
    #[inline]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        (*HEAP.0.get()).malloc(layout.size(), layout.align())
    }

    #[inline]
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        (*HEAP.0.get()).calloc(layout.size(), layout.align())
    }

    #[inline]
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        (*HEAP.0.get()).free(ptr, layout.size(), layout.align())
    }

    #[inline]
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        (*HEAP.0.get()).realloc(ptr, layout.size(), layout.align(), size)
    }
}
