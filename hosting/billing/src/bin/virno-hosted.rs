//! `virno-hosted`: `ledgerd` of the server image. It is the program of the Community edition with
//! one extension more ([`edition_billing::access`]), which is off until `VIRNO_ACCESS_FILE` is set.
#![forbid(unsafe_code)]

use std::process::ExitCode;

/// As in `edition/src/main.rs`: modules left out of this build.
const MODULES_OFF: &str = match option_env!("OBLIK_MODULES_OFF") {
    Some(codes) => codes,
    // No variable of the build: no module taken off (the whole edition).
    None => "",
};

fn main() -> ExitCode {
    server::cli::run(edition_billing::access::composition().without_listed(MODULES_OFF))
}
