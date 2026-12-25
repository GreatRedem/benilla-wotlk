//! In place of web-time, which gives a browser the clocks Rust's library lacks there. Ours has them
//! (`web/std/sys/time.rs`), so a time of bevy's and one of the client's are the same type, as they
//! are natively.

pub use std::time::{
    Duration, Instant, SystemTime, SystemTimeError, TryFromFloatSecsError, UNIX_EPOCH,
};
