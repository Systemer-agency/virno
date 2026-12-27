//! `virno-pay`: the payment service and its commands ([`edition_billing::cli`]).
#![forbid(unsafe_code)]

fn main() -> std::process::ExitCode {
    edition_billing::cli::run()
}
