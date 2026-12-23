//! `engine::setup`: the framework of the «Нове підприємство» wizard (platform) and the draft,
//! the core steps and the runner of `org.create` (accounting core).

pub use crate::accounting::setup::{
    PROFILE_FLAGS, SetupResult, parse_draft, register_gl_mismatches, run_setup,
};
pub use crate::platform::setup::*;
