//! Integration tests of the demo module: one test binary.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code (X1-c): a failed step stops the test with its message; the rules guard \
              the production code"
)]

mod journal;
mod people;
