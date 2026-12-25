//! The page as a platform: `common` is what every platform without a system has.
#![deny(unsafe_op_in_unsafe_fn)]

pub mod page;

#[path = "../unsupported/common.rs"]
#[deny(unsafe_op_in_unsafe_fn)]
mod common;
pub use common::*;
