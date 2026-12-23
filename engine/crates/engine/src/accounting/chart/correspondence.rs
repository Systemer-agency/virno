//! Т14 `AllowedCorrespondence` (`engine.correspondence_allowed`): checks that the correspondence of
//! an entry is one of the typical ones of Інструкція № 291 ([`CORRESPONDENCE_291`], data). The
//! Instruction lists the typical correspondences of every synthetic account and leaves the rest to
//! the enterprise («кореспонденції рахунків, що не наведена в Інструкції, встановлюється
//! підприємством», розд. I), so an entry outside the table is only a diagnostic: `integrity.start`
//! shows it as a warning, and nothing is blocked.
//!
//! An entry is judged by the synthetic accounts of its sides (`Chart::top_level`: a sub-account of
//! the enterprise counts as its synthetic account). The pair (Дт X, Кт Y) is typical when X lists Y
//! by its debit or Y lists X by its credit (the Instruction is not fully symmetric). Not judged:
//! the auxiliary account 00, off-balance accounts (the simple system, class 0), a one-sided entry,
//! an account the table does not describe, and a transfer between the sub-accounts of the
//! settlements with domestic and foreign counterparties (Дт 631 Кт 632, Дт 362 Кт 361;
//! [`RESIDENCY_SETTLEMENTS`]).
//!
//! The check judges the documents whose correspondence the accountant chooses: «Ручна операція»
//! (the accounting certificate, Положення № 88 п. 4.6) and the documents the modules declare legal
//! operations of the rule (`app.legal_path`). The correspondences of the program's documents are
//! the methodology of their modules, fixed by their accounting scenarios with norms. Among them are
//! pairs that are common practice but missing from the tables of the Instruction (a customer return
//! Дт 28 Кт 90 and Дт 64 Кт 70, a return to a supplier Дт 63 Кт 28, Дт 37 Кт 63, a cash collection
//! Дт 30 Кт 33, the closing of 90 with a credit balance Дт 90 Кт 79).

use std::collections::BTreeMap;

use serde_json::json;

use super::correspondence291::CORRESPONDENCE_291;
use crate::error::Result;
use crate::platform::integrity::{
    ANY_ACCOUNT, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome,
    RecorderData, RuleMeta,
};

/// The code of `engine.correspondence_allowed`.
pub const CORRESPONDENCE_ALLOWED: &str = "engine.correspondence_allowed";

/// The redaction of Інструкція № 291 of the table (`correspondence291.rs`).
const R291: kernel::trace::Redaction = (2025, 10, 31);

/// The synthetic settlement accounts whose sub-accounts divide counterparties by residency: 361 /
/// 362 «з вітчизняними / іноземними покупцями», 631 / 632 «з вітчизняними / іноземними
/// постачальниками» (Інструкція № 291, рах. 36, 63). The counterparty decides the sub-account, and
/// a debt left on the other one is moved by an entry between the two sub-accounts (Дт 631 Кт 632,
/// Дт 362 Кт 361) that the program proposes itself (`engine.settlements_party_account`). The tables
/// of the Instruction describe correspondences between synthetic accounts, so such an entry is not
/// judged: a transfer within one synthetic account is not a correspondence the tables list or
/// exclude. This applies only to these two accounts: an entry between other sub-accounts of one
/// account is still judged.
const RESIDENCY_SETTLEMENTS: [&str; 2] = ["36", "63"];

/// Whether (Дт `dr`, Кт `cr`) moves a debt between the sub-accounts of one of the
/// [`RESIDENCY_SETTLEMENTS`] accounts; `x` and `y` are their synthetic accounts.
fn residency_transfer(dr: &str, cr: &str, x: &str, y: &str) -> bool {
    x == y && dr != cr && RESIDENCY_SETTLEMENTS.contains(&x)
}

/// Whether the table describes the synthetic account.
fn described(account: &str) -> bool {
    CORRESPONDENCE_291.iter().any(|r| r.0 == account)
}

/// Whether (Дт `dr`, Кт `cr`) of synthetic accounts is a typical correspondence.
pub fn typical(dr: &str, cr: &str) -> bool {
    CORRESPONDENCE_291.iter().any(|(a, debit, credit)| {
        (*a == dr && debit.contains(&cr)) || (*a == cr && credit.contains(&dr))
    })
}

/// Whether the correspondences of the document type are chosen by the accountant: the legal
/// operations of the rule (the core's «Ручна операція» and those declared by the modules).
fn judged(ctx: &CheckCtx<'_>, doc_type: &str) -> bool {
    let registry = ctx.read.app().rule_registry();
    registry
        .position(CORRESPONDENCE_ALLOWED)
        .is_some_and(|i| registry.meta(i).legal_paths.iter().any(|d| d == doc_type))
}

/// `engine.correspondence_allowed`.
pub struct CorrespondenceAllowed;

impl Invariant for CorrespondenceAllowed {
    fn code(&self) -> &str {
        CORRESPONDENCE_ALLOWED
    }

    fn label(&self) -> &str {
        "Кореспонденція рахунків — серед типових за Інструкцією № 291"
    }

    fn norm(&self) -> &str {
        "Інструкція № 291 (кореспонденція рахунків за кожним синтетичним рахунком; розд. I — кореспонденцію, не наведену в Інструкції, встановлює підприємство)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(
                "Інструкція № 291",
                "кореспонденція рахунків класів 1–9; розд. I",
                R291.0,
                R291.1,
                R291.2,
            ))
            .area("entry")
            .level(Level::L1)
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since(crate::accounting::invariants::SINCE_WAVE8)
            .cost(Cost::PerRecorder)
            .accounts(&[ANY_ACCOUNT])
            .legal_paths(&["manual_operation"])
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if !judged(ctx, &doc.doc_type) {
            return Ok(());
        }
        let chart = &ctx.chart;
        let mut pairs: BTreeMap<(String, String), (usize, kernel::Amount)> = BTreeMap::new();
        for e in &doc.entries {
            let (dr, cr) = (&e.entry.dr, &e.entry.cr);
            if dr.is_empty() || cr.is_empty() {
                continue;
            }
            let (Some(a), Some(b)) = (chart.get(dr), chart.get(cr)) else {
                continue;
            };
            if a.off_balance || b.off_balance {
                continue;
            }
            let (x, y) = (chart.top_level(dr), chart.top_level(cr));
            if x == super::super::invariants::OPENING_ACCOUNT
                || y == super::super::invariants::OPENING_ACCOUNT
                || !described(x)
                || !described(y)
                || typical(x, y)
                || residency_transfer(dr, cr, x, y)
            {
                continue;
            }
            let p = pairs.entry((x.to_string(), y.to_string())).or_default();
            p.0 += 1;
            p.1 += e.entry.amount;
        }
        for ((x, y), (rows, amount)) in pairs {
            out.push(
                Finding::new(format!(
                    "Кореспонденція Дт {x} Кт {y} не є типовою за Інструкцією № 291 ({rows} пров., {})",
                    kernel::format_amount_ua(amount)
                ))
                .key(json!({"dr": x, "cr": y}))
                .details(json!({"dr": x, "cr": y, "entries": rows, "amount": amount}))
                .cause("Інструкція № 291 наводить типові кореспонденції кожного рахунку; іншу кореспонденцію підприємство встановлює саме")
                .fix("Перевірте рахунки проводки; якщо кореспонденцію передбачено обліковою політикою, попередження можна не враховувати"),
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_typical_pairs_of_the_table() {
        // Дт 23 Кт 20: матеріали у виробництво (Кт 20 → Дт 23)
        assert!(typical("23", "20"));
        // Дт 361 Кт 701 → Дт 36 Кт 70: реалізація
        assert!(typical("36", "70"));
        // Дт 70 Кт 20 — не типова
        assert!(!typical("70", "20"));
    }

    #[test]
    fn a_transfer_between_the_residency_sub_accounts_is_not_judged() {
        assert!(residency_transfer("631", "632", "63", "63"));
        assert!(residency_transfer("362", "361", "36", "36"));
        // None of these is a transfer by residency: the same sub-account, another account with
        // sub-accounts, two accounts.
        assert!(!residency_transfer("631", "631", "63", "63"));
        assert!(!residency_transfer("371", "372", "37", "37"));
        assert!(!residency_transfer("631", "361", "63", "36"));
    }
}
