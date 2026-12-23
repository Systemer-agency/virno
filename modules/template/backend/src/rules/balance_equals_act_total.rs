//! `template.balance_equals_act_total` (template Т12 `DocTotalsMirror`): the `template.balance`
//! movements an act writes add up to its «Сума за актом» (the act total), because the primary
//! document is the basis of the record (Закон № 996-XIV ст. 9 ч. 1). A receipt moves the register
//! up and a return moves it down, while the total is positive, so the magnitudes are compared.
//! Posting writes one movement for each line that makes up the total, so a difference is a defect
//! of the program (1008). Only the module's documents are judged (the total of the opening balances
//! is not a sum of an act).

use engine::invariants::{CheckCtx, Compare, DocTotalsMirror, Total, TotalsBreach};
use engine::{Basis, Cost, Gate, Level, Outcome, RecorderData, RuleMeta};

use super::SINCE;
use crate::documents::template_operation::{OperationTotals, TEMPLATE_OPERATION};
use crate::model::MODULE;
use crate::registers::TEMPLATE_BALANCE;
use crate::registers::template_balance::F;

/// Code of the rule.
pub const CODE: &str = "template.balance_equals_act_total";

/// The Rust test of the violation.
pub const VIOLATION_TEST: &str = "modules/template/backend/tests/it/rules.rs::movements_off_the_total_of_the_act_are_rolled_back";

/// The acts of the module: the total of another document (the opening balances) is not a sum
/// of an act.
fn an_act(ctx: &CheckCtx<'_>, doc: &RecorderData) -> engine::Result<bool> {
    Ok(ctx
        .read
        .app()
        .document_meta(&doc.doc_type)
        .is_some_and(|m| m.module() == MODULE))
}

fn message(b: &TotalsBreach<'_>) -> String {
    format!(
        "Рухи регістру «Цінності на відповідальному зберіганні» — {}, а сума за актом — {} (різниця {})",
        b.register_value.abs(),
        b.total.abs(),
        b.difference
    )
}

fn meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 1", 2026, 4, 1))
        .area(MODULE)
        .level(Level::L2)
        .gate(Gate::Commit)
        .outcome(Outcome::Bug)
        .since(SINCE)
        .cost(Cost::PerRecorder)
        .legal_paths(&[TEMPLATE_OPERATION])
        .violation_test(VIOLATION_TEST)
}

/// The rule declaration (see the module documentation).
pub const RULE: DocTotalsMirror = DocTotalsMirror::on(
    CODE,
    "Рухи цінностей на зберіганні дорівнюють сумі за актом",
    "Закон № 996-XIV ст. 9 ч. 1 (первинний документ — підстава бухгалтерського обліку)",
    TEMPLATE_BALANCE,
    F.amount.name(),
    Total::Totals(OperationTotals::F.total.name()),
)
.source("primary")
.compare(Compare::Magnitude)
.applies(an_act)
.names("registerAmount", "actTotal")
.message(message)
.cause("Рухи регістру не відповідають рядкам акта")
.fix("Повідомте про помилку програми (Ctrl+Shift+B)")
.meta(meta);
