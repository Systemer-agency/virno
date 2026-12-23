//! The two phases of a read of the class `ReadClass::Escalating`: «Закриття» (`closing.month.list`,
//! `closing.month.get`) and the document form (`doc.get`) read remembered verdicts. In the steady
//! state that is one counter comparison, an interactive read. The call becomes a computation over
//! the books only when a verdict must be computed again (an input changed).
//!
//! The server first runs such a call under an interactive lease **in the first phase**
//! ([`interactive`]): a point that would compute a verdict ([`computing`]) refuses instead and
//! marks the call as escalated. The server then returns the interactive read connection and runs
//! the same message again under a computation lease (one of the `readers − 1` computation permits
//! of the database). The first click after a change takes two phases and a repeated click takes
//! one, and the interactive connections stay free of computations. Outside the first phase (in a
//! single process, a test, the second phase) [`computing`] lets the computation run.

use std::cell::Cell;

use crate::ctx::ReadCtx;
use crate::error::{BusyKind, Error, Result};
use crate::usecase::{FastOrComputesAnswer, Phase};

thread_local! {
    /// `None`: not in the first phase; `Some(escalated)`: in it.
    static PHASE: Cell<Option<bool>> = const { Cell::new(None) };
}

thread_local! {
    /// Whether the thread runs the second phase of the server ([`second`]).
    static SECOND: Cell<bool> = const { Cell::new(false) };
}

/// Restores the phase of the thread when the first phase ends, also by a panic.
struct Restore(Option<bool>);

impl Drop for Restore {
    fn drop(&mut self) {
        PHASE.with(|p| p.set(self.0));
    }
}

/// Runs `f` as the first phase of an escalating read and returns the result and whether a verdict
/// had to be computed (if so, the result is not an answer: the call must run again as a
/// computation).
pub fn interactive<R>(f: impl FnOnce() -> R) -> (R, bool) {
    let restore = Restore(PHASE.with(|p| p.replace(Some(false))));
    let out = f();
    let escalated = PHASE.with(|p| p.get()) == Some(true);
    drop(restore);
    (out, escalated)
}

/// Runs `f` as the server's second phase: the message escalated in its first phase and now runs
/// under a computation lease. A `FAST_OR_COMPUTES` query starts at its computation ([`in_second`]),
/// not at the bounded reads that already returned `NeedsComputation`.
pub fn second<R>(f: impl FnOnce() -> R) -> R {
    #[repr(transparent)]
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            SECOND.with(|s| s.set(self.0));
        }
    }
    let _back = Back(SECOND.with(|s| s.replace(true)));
    f()
}

/// Whether the thread runs the second phase of the server ([`second`]).
pub(crate) fn in_second() -> bool {
    SECOND.with(|s| s.get())
}

/// Whether the first phase running on this thread has already asked for a computation (its
/// rejections are not failures: the call runs again as a computation).
pub(crate) fn escalated() -> bool {
    PHASE.with(|p| p.get()) == Some(true)
}

/// Called right before a remembered verdict is computed. In the first phase it returns an error
/// (1009 `BUSY`, never sent to the client: the server runs the call again) and marks the call as
/// escalated; otherwise it does nothing.
pub fn computing() -> Result<()> {
    PHASE.with(|p| match p.get() {
        Some(_) => {
            p.set(Some(true));
            Err(Error::busy(BusyKind::Busy))
        }
        None => Ok(()),
    })
}

/// The answer of a `FAST_OR_COMPUTES` query that reads remembered verdicts (`closing.month.list`,
/// `closing.month.get`, `doc.get`). In the bounded phase `f` runs as the first phase
/// ([`interactive`]): a verdict it would compute makes the answer `NeedsComputation`, and the query
/// runs again as a computation (on the server under a computation lease; elsewhere at once,
/// `IntoMethod` of a query). In the second phase it runs as a computation. In both phases `f` reads
/// through the context of a computation: while the verdicts hold, it reads them and nothing that
/// grows with the database (`read_budget`).
pub fn fast_or_computes<'c, T>(
    phase: &'c Phase<'c>,
    f: impl FnOnce(&'c ReadCtx<'c>) -> Result<T>,
) -> Result<FastOrComputesAnswer<T>> {
    match *phase {
        Phase::Scan(read) => f(read).map(FastOrComputesAnswer::Done),
        Phase::Bounded(bounded) => {
            let read = crate::platform::api::interactive::platform_reads(bounded);
            match interactive(|| f(read)) {
                (_, true) => Ok(FastOrComputesAnswer::NeedsComputation),
                (out, false) => out.map(FastOrComputesAnswer::Done),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_phase_refuses_a_computation_and_says_so() {
        assert!(
            computing().is_ok(),
            "outside the first phase a verdict is computed"
        );
        let (r, escalated) = interactive(|| computing().is_err());
        assert!(r && escalated);
        let (r, escalated) = interactive(|| 1);
        assert_eq!((r, escalated), (1, false));
        assert!(computing().is_ok(), "the phase ends with the call");
        // A refusal swallowed by the call still escalates it.
        let (_, escalated) = interactive(|| {
            let _ = computing();
        });
        assert!(escalated);
    }
}
