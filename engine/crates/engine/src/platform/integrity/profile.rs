//! Times every rule in one check, for a developer looking for expensive rules. Off unless the
//! environment variable `OBLIK_INTEGRITY_PROFILE` is set when the process first reads it. Its value
//! is the minimum time in milliseconds a check must spend in the rules for the table to be printed
//! (`0`: every check). The table goes to stderr when the check ends ([`super::CheckCtx`] is
//! dropped) and lists the rules by total time, with their calls and findings. The time is
//! wall-clock time of the calls, so the first rule that asks for a value shared by the rules of the
//! check ([`super::CheckCtx::shared`]) carries its cost; on a busy machine compare the rules of one
//! run only.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// The threshold of `OBLIK_INTEGRITY_PROFILE`, read once per process.
fn threshold() -> Option<Duration> {
    static T: OnceLock<Option<Duration>> = OnceLock::new();
    *T.get_or_init(|| {
        let v = std::env::var("OBLIK_INTEGRITY_PROFILE").ok()?;
        // saturate: a developer switch: a threshold that is not a number prints every check (like
        // the documented `0`), which is what setting the variable asks for
        Some(Duration::from_millis(v.trim().parse().unwrap_or(0)))
    })
}

/// The time spent by every rule of one check.
#[derive(Default)]
pub(crate) struct Profile {
    /// (code, total time, calls, findings), keyed by the index of the rule in the registry.
    rules: RefCell<HashMap<usize, (String, Duration, u64, usize)>>,
}

impl Profile {
    /// A profile when the variable is set, `None` otherwise (no clock is read then).
    pub(crate) fn new() -> Option<Self> {
        threshold().map(|_| Profile::default())
    }

    /// Runs `f` as one call of the rule `code` and adds its time; `f` returns its result and
    /// the number of its findings.
    pub(crate) fn time<T>(
        this: Option<&Self>,
        rule: usize,
        code: &str,
        f: impl FnOnce() -> (T, usize),
    ) -> T {
        let Some(p) = this else {
            return f().0;
        };
        let started = Instant::now();
        let (out, n) = f();
        let took = started.elapsed();
        let mut rules = p.rules.borrow_mut();
        let r = rules
            .entry(rule)
            .or_insert_with(|| (code.to_string(), Duration::ZERO, 0, 0));
        r.1 += took;
        r.2 += 1;
        r.3 += n;
        out
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        let Some(min) = threshold() else {
            return;
        };
        let mut rules: Vec<_> = std::mem::take(self.rules.get_mut()).into_values().collect();
        let total: Duration = rules.iter().map(|r| r.1).sum();
        if total < min || rules.is_empty() {
            return;
        }
        rules.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let mut text = format!(
            "integrity profile: {} rules, {total:.1?} in the rules\n",
            rules.len()
        );
        for (code, took, calls, found) in rules.iter().take(25) {
            text.push_str(&format!(
                "  {took:>10.1?} {calls:>6} calls {found:>4} found  {code}\n"
            ));
        }
        eprint!("{text}");
    }
}
