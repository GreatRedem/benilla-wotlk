//! The browser's launcher, in the place of `crates/benilla`: the page calls [`start`] where a system
//! would call `main`. Everything the client asks of a system it gets from the page, through Rust's
//! own library (`web/std`), so the client itself is upstream's as it is.

mod numbers;

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use benilla_app::AppExit;
use bevy::app::MainScheduleOrder;
use bevy::ecs::schedule::ScheduleLabel;
use bevy::prelude::{First, Last, MessageReader, MessageWriter};
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
extern "C" {
    /// The client has ended, and written what it had to. A process would be gone then; here the
    /// page has to let go of it (`page/worker.js`).
    #[wasm_bindgen(js_name = clientOver)]
    fn client_over();
}

/// Whether the player has left the page, until the client's next frame.
static LEFT: AtomicBool = AtomicBool::new(false);

/// The player leaves the page: the client closes with its next frame, as it does natively with its
/// window, and saves what it only saves then.
#[wasm_bindgen]
pub fn end() {
    LEFT.store(true, Relaxed);
}

fn close_when_left(mut exits: MessageWriter<AppExit>) {
    if LEFT.swap(false, Relaxed) {
        exits.write(AppExit::Success);
    }
}

/// After all else in a frame. What the client saves as it ends is saved in [`Last`].
#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
struct AfterLast;

fn tell_the_page(mut exits: MessageReader<AppExit>) {
    if exits.read().next().is_some() {
        client_over();
    }
}

/// Starts the client. It returns at once: the page's frames run it from here on.
#[wasm_bindgen]
pub fn start() {
    let build = benilla_app::BuildId {
        version: env!("CARGO_PKG_VERSION"),
        describe: env!("WEB_DESCRIBE"),
        sha: env!("WEB_SHA"),
        short: env!("WEB_SHORT"),
        date: env!("WEB_DATE"),
        profile: "web",
        project_dir: "",
        ..Default::default()
    };
    benilla_app::run_with(build, |app| {
        app.init_schedule(AfterLast)
            .add_systems(First, close_when_left)
            .add_systems(AfterLast, tell_the_page);
        app.world_mut()
            .resource_mut::<MainScheduleOrder>()
            .insert_after(Last, AfterLast);
    });
}
