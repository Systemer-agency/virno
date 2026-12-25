//! `virno-demo`: the server of the website's try-out. It is `ledgerd` of the Community edition with
//! one extension more ([`edition_demo::Guests`]), and a program of its own, so the servers of the
//! clients have no way in without a password.
#![forbid(unsafe_code)]

use std::process::ExitCode;

/// As in `edition/src/main.rs`: modules left out of this build.
const MODULES_OFF: &str = match option_env!("OBLIK_MODULES_OFF") {
    Some(codes) => codes,
    // No variable of the build: no module taken off (the whole edition).
    None => "",
};

fn main() -> ExitCode {
    server::cli::run(edition_demo::composition().without_listed(MODULES_OFF))
}
