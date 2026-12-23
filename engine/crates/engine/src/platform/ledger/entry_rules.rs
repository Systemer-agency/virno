//! Entry rules that the accounting core checks when an entry is written. What an account of the
//! chart allows (the ceilings of the cost object and of the dimension sets, the kinds of entry) is
//! knowledge of the chart of accounts (Інструкція № 291). So the accounting core registers the
//! rules ([`EntryRuleExt`]), and the platform's write API applies them to every entry as its writer
//! built it, then reports their findings under the code that each rule names
//! ([`WriteCtx::write_rule_violation`]): 1001 for a document, an internal error for a derived
//! writer (a calculator, a closing step) and for a defect in the core.
//!
//! The mechanism is internal to the engine (`pub(crate)`, like [`super::transform`]): a rule judges
//! the entries of every module, so only the accounting core registers one.

use std::sync::Arc;

use crate::app::AppBuilder;
use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::platform::ledger::accounts::Chart;
use crate::platform::ledger::gl::GlEntry;
use crate::platform::ledger::registers::Recorder;

/// What a rule knows about the write.
#[derive(Debug, Clone, Copy)]
pub(crate) struct EntryCheck<'a> {
    pub(crate) recorder: &'a Recorder,
    /// The chart the entry was checked against.
    pub(crate) chart: &'a Chart,
}

/// Who answers for a problem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Blame {
    /// The writer: 1001 for a document, an internal error for a derived writer.
    Writer,
    /// The core itself (what only the core builds, the sets of dimensions): an internal error.
    Core,
}

/// A problem with an entry: the rule, what is wrong (without the entry's title) and the sides it
/// affects (empty: the entry as a whole).
#[derive(Debug, Clone)]
pub(crate) struct EntryProblem {
    pub(crate) rule: &'static str,
    pub(crate) text: String,
    pub(crate) sides: Vec<String>,
    pub(crate) blame: Blame,
}

/// An entry rule: returns the problems of `e` (empty if there are none).
pub(crate) type EntryRuleFn =
    Arc<dyn Fn(&ReadCtx<'_>, &EntryCheck<'_>, &GlEntry) -> Result<Vec<EntryProblem>> + Send + Sync>;

/// The registered rules (an extension slot of the application).
#[derive(Default)]
pub(crate) struct EntryRules(pub(crate) Vec<EntryRuleFn>);

/// Registration of a rule of an entry (`app.entry_rule(…)`).
pub(crate) trait EntryRuleExt {
    fn entry_rule<F>(&mut self, rule: F) -> &mut Self
    where
        F: Fn(&ReadCtx<'_>, &EntryCheck<'_>, &GlEntry) -> Result<Vec<EntryProblem>>
            + Send
            + Sync
            + 'static;
}

impl EntryRuleExt for AppBuilder {
    fn entry_rule<F>(&mut self, rule: F) -> &mut Self
    where
        F: Fn(&ReadCtx<'_>, &EntryCheck<'_>, &GlEntry) -> Result<Vec<EntryProblem>>
            + Send
            + Sync
            + 'static,
    {
        self.slot_mut::<EntryRules>().0.push(Arc::new(rule));
        self
    }
}
