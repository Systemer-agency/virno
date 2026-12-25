//! `threads`: **background work runs only as a job of the one queue of the process**
//! (`server::jobs`), never on a thread of its own, because work on its own thread (a daily copy on
//! one thread per database, a loop of the trial re-closing, the upgrade of the databases) would
//! have no priority, no bound and no share of the cores.
//!
//! A thread or a task is created only at the owner places, each with its reason:
//!
//! - `engine/crates/server/src/jobs/` — the workers of the queue (and the reaping of a helper
//!   process);
//! - `engine/crates/server/src/pool.rs` — the sweeper of the pool and the writes it queues after a
//!   call;
//! - the entry of the server: `lib.rs` (the call on a blocking thread, the parse of a body),
//!   `main.rs` of the edition (`edition-community`), `cli.rs` (the command line of `ledgerd`, a
//!   library), `app_mode.rs` (the runtime, the watch of stdin, the browser at the start),
//!   `serve.rs` (a task per open connection, bounded by their limit, as `axum::serve` makes them),
//!   `channels.rs` (a request of a channel on a blocking thread) — the work of a request that its
//!   caller waits for, not background work;
//! - `engine/crates/engine/src/platform/ledger/query/exec.rs` — the deadline of one query of the
//!   reading API inside its call (`sqlite3_interrupt` from another thread), not background work.
//!
//! What counts as a thread: `thread::spawn`, `thread::scope`, `Builder::spawn` and `spawn` of a
//! scope, `tokio::spawn`, `Handle::spawn`, `spawn_blocking`: a call `spawn(…)` with an argument (a
//! process is started by `Command::spawn()`, without one). The ban is total: database work is no
//! exception. Applies to the product crates, outside tests.

use super::{Gate, Pending, Rule, Violation, ident, is_path_sep};
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "threads",
    guarantee: "one queue of jobs",
    about: "A thread or a task of the runtime (thread::spawn, thread::scope, Builder::spawn, \
            tokio::spawn, Handle::spawn, spawn_blocking) outside server::jobs, the pool and the \
            entry of the server (lib.rs, main.rs, cli.rs, app_mode.rs, serve.rs, channels.rs) and the \
            deadline of a query of the reading API — background work is a job of the one queue. The product \
            crates.",
    run,
    gate: Gate::AllBut(PENDING),
};

/// Nothing is pending: the warm-up of the queue reads the compression rule, and a long answer is
/// compressed on a blocking thread at the server entry (`server::on_blocking`).
const PENDING: &[Pending] = &[];

/// The owner places (the module comment gives the reason for each).
const OWNERS: &[&str] = &[
    "engine/crates/server/src/jobs/",
    "engine/crates/server/src/pool.rs",
    "engine/crates/server/src/lib.rs",
    "edition/src/main.rs",
    "engine/crates/server/src/cli.rs",
    "engine/crates/server/src/app_mode.rs",
    "engine/crates/server/src/serve.rs",
    "engine/crates/server/src/channels.rs",
    "engine/crates/engine/src/platform/ledger/query/exec.rs",
];

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (_, u) in super::units(input, super::is_product) {
        if OWNERS.iter().any(|o| u.path.starts_with(o)) {
            continue;
        }
        let toks = &u.code;
        for (i, t) in toks.iter().enumerate() {
            let name = ident(Some(t));
            let open = toks.get(i + 1).is_some_and(|p| p.is_punct('('));
            let what = match name {
                "spawn_blocking" if open => Some("spawn_blocking(…)"),
                // `spawn(…)` with an argument: a thread or a task (a process is `spawn()`)
                "spawn" if open && !toks.get(i + 2).is_some_and(|p| p.is_punct(')')) => {
                    Some("spawn(…)")
                }
                // `thread::scope(…)`
                "scope"
                    if open
                        && i >= 2
                        && is_path_sep(toks, i - 2)
                        && ident(toks.get(i.wrapping_sub(3))) == "thread" =>
                {
                    Some("thread::scope(…)")
                }
                _ => None,
            };
            if let Some(what) = what {
                out.push(Violation::new(&u.path, t.line, what));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::fake::found;

    #[test]
    fn a_thread_outside_the_queue() {
        let src = r#"fn f() {
            std::thread::spawn(move || copy());
            let h = std::thread::Builder::new().name("x".into()).spawn(move || run());
            tokio::task::spawn_blocking(move || work());
            std::thread::scope(|s| { s.spawn(|| one()); });
            let child = cmd.spawn()?;
            jobs.submit(Copy);
        }
        #[cfg(test)]
        mod tests { fn t() { std::thread::spawn(|| ()); } }"#;
        assert_eq!(
            found(run, "server", "engine/crates/server/src/backups.rs", src),
            vec![
                "2 spawn(…)",
                "3 spawn(…)",
                "4 spawn_blocking(…)",
                "5 thread::scope(…)",
                "5 spawn(…)"
            ]
        );
        assert!(found(run, "server", "engine/crates/server/src/jobs/mod.rs", src).is_empty());
        assert!(found(run, "server", "engine/crates/server/src/pool.rs", src).is_empty());
    }
}
