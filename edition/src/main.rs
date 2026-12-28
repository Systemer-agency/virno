//! The `ledgerd` binary of the Community edition. It calls the server's only entry point
//! ([`server::cli::run`]) with the composition of this build, that is, the edition
//! ([`edition_community::EDITION`]) without the modules listed in the build variable
//! `OBLIK_MODULES_OFF`, and two extensions of the server: the support desk ([`edition_support`]),
//! off until the variables of a server switch it on, and the helper of the program
//! (`hosting/helper`), which stays off until the server is given a provider of a language model. An
//! extension added here is added to the `ledgerd` of the server image too
//! (`hosting/billing/src/access.rs`). Another edition's binary is these same lines with its own
//! composition.
#![forbid(unsafe_code)]

use std::process::ExitCode;

/// The static Linux release (`x86_64-unknown-linux-musl`) allocates through mimalloc. Its
/// `override` feature gives the C code (SQLite) the same allocator instead of musl's malloc, which
/// made seeding up to a third slower than in the glibc build. glibc, Windows and macOS keep the
/// system allocator.
#[cfg(target_env = "musl")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Modules to leave out of this build, as comma-separated codes (`fuel,retail`). The modules that
/// require them are left out too. The value is read at compile time (`option_env!`; Cargo rebuilds
/// when it changes): like its snapshots and its `BUILD`, the composition is a property of the
/// binary, not of a particular start, so one `ledgerd` never serves two sets of methods to the same
/// clients. An unknown code, or the core, stops the start with a message («Склад програми: …»).
///
/// ```sh
/// OBLIK_MODULES_OFF=fuel,retail cargo build -p edition-community --release
/// ```
const MODULES_OFF: &str = match option_env!("OBLIK_MODULES_OFF") {
    Some(codes) => codes,
    // No variable of the build: no module taken off (the whole edition).
    None => "",
};

fn main() -> ExitCode {
    server::cli::run(
        server::Composition::of(&edition_community::EDITION)
            .without_listed(MODULES_OFF)
            .with_extension(&edition_support::Extension)
            .with_extension(&helper::Extension),
    )
}
