//! `engine.period_lock_movements`: the rule registry entry for the period lock of the write API
//! (`platform::integrity::period_lock` does the check at every write).

use super::{REDACTION_996, SINCE};
use crate::platform::integrity::{
    Basis, Cost, Gate, Invariant, InvariantKind, Level, Outcome, PERIOD_LOCK_MOVEMENTS, RuleMeta,
};

/// No GL entry, register movement, costing request or information record of an organization dated
/// on or before its lock date is written or deleted, except within the explicit operation of the
/// month closing run.
pub struct PeriodLockMovements;

impl Invariant for PeriodLockMovements {
    fn code(&self) -> &str {
        PERIOD_LOCK_MOVEMENTS
    }

    fn label(&self) -> &str {
        "Проводки й рухи закритого періоду не змінюються"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 5 (операції відображаються в тому звітному періоді, в якому їх здійснено), ч. 7 (запобігання непомітному виправленню записів); Положення № 88 п. 4.11"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn write_time(&self) -> bool {
        true
    }

    /// L0 of the write API: a commit gate with the outcome `BUSINESS`. It is error 1002 for a
    /// closed period, the same one the accountant sees for a document in the closed period.
    fn meta(&self) -> RuleMeta {
        let (y, m, d) = REDACTION_996;
        RuleMeta::of(self)
            .norm(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 5, 7", y, m, d))
            .also(Basis::verified("Положення № 88", "п. 4.11", 2023, 3, 9))
            .area("document")
            .level(Level::L0)
            .gate(Gate::Commit)
            .outcome(Outcome::Business)
            .since(SINCE)
            .cost(Cost::PerRecorder)
            // A correction of a closed period goes into the open one (Положення № 88 п. 4.11) as a
            // «Ручна операція»; the month closing run (`month_closing`) is the explicit operation
            // for the locked period.
            .legal_paths(&["manual_operation", "opening_balance"])
            .violation_test(
                "engine/crates/engine/tests/it/integrity_core_rules.rs::the_write_api_does_not_change_a_locked_period_outside_the_closing_run",
            )
    }
}
