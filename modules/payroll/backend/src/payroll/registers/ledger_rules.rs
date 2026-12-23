//! Compares the payroll turnover registers with the entries of the same document (with a document
//! filter and a mapping of register code ↔ subconto item). These are the shared parts of the rules
//! `payroll.accruals_match_ledger` ([`super::payroll_accruals`]), `payroll.taxes_match_ledger`
//! ([`super::payroll_taxes`]) and `payroll.deductions_match_ledger`
//! ([`super::payroll_deductions`]).
//!
//! Only the module's documents write the registers, so the rules judge those documents: a manual
//! entry on 661 is not a payroll accrual (the mirror `payroll.settlements_match_ledger` keeps its
//! debt). Norms: Закон № 996-XIV ст. 9 ч. 3 абз. 2 (the analytics equal the synthetic accounts),
//! Інструкція № 291 рах. 64, 65, 66 (the settlement analytics by employee and by kinds of payments
//! and deductions, the taxes by kind).

use engine::prelude::*;
use engine::{Basis, CheckCtx, Cost, Finding, Gate, Level, Outcome, RecorderData, RuleMeta};
use serde_json::json;

use crate::hr::doc_types;
use crate::payroll::calc::ACCRUAL_DOC;
use crate::payroll::documents::gph_act::GPH_ACT;
use crate::payroll::documents::interim::ADVANCE_DOC;

/// The documents that accrue the income of an employee with entries (the monthly payroll, the
/// separate accrual documents of a month, the act of a civil-law contract).
pub(crate) const ACCRUING: &[&str] = &[
    ACCRUAL_DOC,
    ADVANCE_DOC,
    doc_types::VACATION,
    doc_types::DISMISSAL,
    doc_types::VACATION_COMPENSATION,
    GPH_ACT,
];

/// The settlement accounts of the accruals.
pub(crate) const SETTLEMENT: &[&str] = &[
    engine::acc::WAGES.code(),
    engine::acc::OTHER_EMPLOYEE_PAYMENTS.code(),
];

/// The account of a civil-law fee by the policy (`gphSettlementAccount`) when it is not 663.
pub(crate) const GPH_OTHER: &str = engine::acc::OTHER_CREDITORS.code();

/// The date of the redaction of Інструкція № 291 that the rules cite.
pub(crate) const I291: kernel::trace::Redaction = (2025, 12, 23);

pub(crate) fn signed_value(m: &StoredMovement, resource: &str) -> Result<Decimal> {
    let v = m.row.amount(resource)?.decimal();
    Ok(if m.sign < 0 { -v } else { v })
}

pub(crate) fn employee_of(
    chart: &Chart,
    account: &str,
    subs: &[Option<String>; 3],
) -> Option<String> {
    chart
        .get(account)
        .and_then(|a| a.subconto_index("employee"))
        .and_then(|i| subs[i].clone())
        .filter(|v| !v.is_empty())
}

pub(crate) fn under_any(chart: &Chart, account: &str, list: &[&str]) -> bool {
    list.iter().any(|a| chart.is_under(account, a))
}

/// One finding of a comparison per key.
#[expect(
    clippy::too_many_arguments,
    reason = "the separate inputs of one step, kept from before X1; grouping them is a separate refactor"
)]
pub(crate) fn mismatch(
    ctx: &CheckCtx<'_>,
    doc: &RecorderData,
    register_label: &str,
    what: &str,
    key: serde_json::Value,
    shown_key: String,
    register: Decimal,
    ledger: Decimal,
) -> Finding {
    let difference = register - ledger;
    let _ = ctx;
    Finding::new(format!(
        "Рухи регістру «{register_label}» не відповідають проводкам документа ({shown_key}): регістр {}, {what} {}, різниця {}",
        kernel::format_amount_ua(Amount::new(register)),
        kernel::format_amount_ua(Amount::new(ledger)),
        kernel::format_amount_ua(Amount::new(difference)),
    ))
    .document(doc.id)
    .key(key.clone())
    .magnitude(difference.abs())
    .details(json!({
        "key": key,
        "registerAmount": Amount::new(register),
        "ledgerAmount": Amount::new(ledger),
        "difference": Amount::new(difference),
    }))
}

pub(crate) fn base_meta(m: RuleMeta) -> RuleMeta {
    let (y, mo, d) = I291;
    m.norm(Basis::verified(
        "Закон № 996-XIV",
        "ст. 9 ч. 3 абз. 2",
        2026,
        4,
        1,
    ))
    .also(Basis::verified(
        "Інструкція № 291",
        "рах. 64, 65, 66",
        y,
        mo,
        d,
    ))
    .area("payroll")
    .level(Level::L2)
    .gate(Gate::Commit)
    // No accounting scenario and none of the 5 demo templates breaks this rule (checked as Warn: 0
    // findings).
    .outcome(Outcome::Bug)
    .since("0.5.0")
    .cost(Cost::PerRecorder)
}
