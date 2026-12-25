//! The client's background jobs in a page, which has no threads to give them (`web/build.mjs` puts
//! this file into its copy of `bevy_tasks`). They wait in one queue, and the page runs them between
//! the client's frames, a few milliseconds at a time (`web/page/worker.js`): left to the browser
//! they would all run at once, and nothing would be drawn meanwhile. A job that is waited for is
//! run there and then, as nobody else would.
#![allow(unsafe_code)]

use alloc::{sync::Arc, task::Wake};
use core::{
    future::Future,
    pin::pin,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    task::{Context, Poll},
};
use std::time::{Duration, Instant};

use crate::executor::LocalExecutor;

struct Jobs(LocalExecutor<'static>);

// SAFETY: the page has one real thread, and none of the client's own stops in here.
unsafe impl Sync for Jobs {}

static JOBS: Jobs = Jobs(LocalExecutor::new());

pub(crate) fn add(job: impl Future<Output = ()> + 'static) {
    JOBS.0.spawn(job).detach();
}

/// Runs jobs for about `ms` milliseconds, by the page. Whether any may be left.
#[unsafe(no_mangle)]
extern "C" fn benilla_jobs(ms: f64) -> u32 {
    let end = Instant::now() + Duration::from_secs_f64(ms / 1000.0);
    while JOBS.0.try_tick() {
        if Instant::now() >= end {
            return 1;
        }
    }
    0
}

struct Woken(AtomicBool);

impl Wake for Woken {
    fn wake(self: Arc<Self>) {
        self.0.store(true, Relaxed);
    }
}

/// Runs `future` to its end, with the jobs it waits for.
pub fn block_on<T>(future: impl Future<Output = T>) -> T {
    let woken = Arc::new(Woken(AtomicBool::new(true)));
    let waker = woken.clone().into();
    let cx = &mut Context::from_waker(&waker);
    let mut future = pin!(future);
    loop {
        if woken.0.swap(false, Relaxed) {
            if let Poll::Ready(output) = future.as_mut().poll(cx) {
                return output;
            }
        } else if !JOBS.0.try_tick() {
            panic!("waiting for what only the page can bring, while the page waits for this");
        }
    }
}
