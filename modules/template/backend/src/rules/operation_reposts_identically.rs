//! `template.operation_reposts_identically` (template Т10 `DocRecompute`): posting an act depends
//! on the act alone, so reposting it in a dry run on the current data writes the same entries and
//! movements it has recorded (the source `primary`). A posting that reads anything else (the day of
//! the call, a counter, the policy of another date) would give different rows on the next repost,
//! which is a defect of the program (НП(С)БО 1 розд. III п. 3, reliability of information; Закон
//! № 996-XIV ст. 9 ч. 7). A check without a period reposts the acts in the month of the latest act.

use engine::invariants::DocRecompute;
use engine::{Basis, Cost, Gate, Level, Outcome, RuleMeta};

use super::SINCE;
use crate::documents::template_operation::TEMPLATE_OPERATION;
use crate::model::MODULE;

/// Code of the rule.
pub const CODE: &str = "template.operation_reposts_identically";

/// The test of the template (posting an act reads nothing but the act).
pub const VIOLATION_TEST: &str = "engine/crates/engine/tests/it/integrity_templates.rs::doc_recompute_reports_a_posting_that_does_not_reproduce";

fn meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified("НП(С)БО 1", "розд. III п. 3", 2025, 12, 23))
        .also(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 7", 2026, 4, 1))
        .area(MODULE)
        .level(Level::L3)
        .gate(Gate::Integrity)
        .outcome(Outcome::Bug)
        .since(SINCE)
        .cost(Cost::PerRecorder)
        .legal_paths(&[TEMPLATE_OPERATION])
        .violation_test(VIOLATION_TEST)
}

/// The rule declaration (see the module documentation).
pub const RULE: DocRecompute = DocRecompute::of(
    CODE,
    "Перепроведення акта відповідального зберігання відтворює його проводки й рухи",
    "НП(С)БО 1 розд. III п. 3 (достовірність інформації); Закон № 996-XIV ст. 9 ч. 7",
    &[TEMPLATE_OPERATION],
)
.sources(&["primary"])
.cause("Проведення акта залежить не лише від даних акта (поточна дата, лічильник, дані іншого дня)")
.fix("Повідомте про помилку програми (Ctrl+Shift+B); до виправлення перепроведіть акт")
.meta(meta);
