//! `cash.accountable_report_before_next` (template Т4 `Bounded`, a document rule): an advance to an
//! accountable person is issued only after the person has reported for the advances received
//! before, that is, when the person's accountable balance before the advance is not positive (key:
//! the person).
//!
//! **Basis.** Положення НБУ № 148 розд. II п. 19 абз. 6: «Видача підзвітній особі готівки під звіт
//! проводиться за умови звітування нею у встановленому порядку за раніше отримані під звіт суми»
//! (звірено з першоджерелом). A debt of the enterprise to the person (an overspending not
//! reimbursed yet) is no obstacle.
//!
//! **What is judged.** For every movement of the register `accountable` that a document adds to a
//! person by an issue of cash ([`issues_cash`]; an advance to a card by a bank payment is not one),
//! the person's balance before the moment of the document, without the document itself, is compared
//! with zero. It is a warning (`Cm·Warn`): the money has been handed over, so the fact is recorded.
//! The policy option `cash.accountableControl = ERROR` rejects the cash order itself (1001).

use std::collections::BTreeMap;

use engine::accountable::AccountableRecord;
use engine::invariants::templates::bounded::{Key, Scope};
use engine::invariants::{Aggregate, Bound, BoundBreach, Bounded, CheckCtx};
use engine::prelude::*;
use engine::typed::RegisterRecord;
use engine::{Basis, Cost, Finding, Gate, Level, Outcome, RuleMeta};

use super::{NBU148, SINCE};
use crate::documents::{BANK_PAYMENT, CASH_EXPENSE};

/// Code of the rule.
pub const CODE: &str = "cash.accountable_report_before_next";

/// The register of the accountable persons (the core, `engine::accountable`).
const ACCOUNTABLE: &str = engine::accountable::REGISTER;

/// Whether a document of type `doc_type` that advances money to an accountable person issues cash,
/// which is the scope of Положення НБУ № 148 розд. II п. 19 абз. 6 («Видача … готівки під звіт»):
/// every type does except a payment from a bank account, which advances to a card. The rule of the
/// registry and the warning of the document (`money_common::controls`) share this one answer.
/// Whether an advance to a card has a separate limit is (unverified), and none is invented.
pub(crate) fn issues_cash(doc_type: &str) -> bool {
    doc_type != BANK_PAYMENT.code
}

/// The unreported balance, before the document, of every person the document advances cash to.
fn open_before(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    let Scope::Document { doc } = scope else {
        return Ok(BTreeMap::new());
    };
    if !issues_cash(&doc.doc_type) {
        return Ok(BTreeMap::new());
    }
    let mut out = BTreeMap::new();
    for m in doc
        .movements
        .iter()
        .filter(|m| m.register == ACCOUNTABLE && m.sign > 0)
    {
        // This is the movement the document has just written, so a row that cannot be read is an
        // error.
        let employee = AccountableRecord::from_reg_row(&m.row)?.employee.id();
        let key = vec![employee.to_string()];
        if out.contains_key(&key) {
            continue;
        }
        let open = ctx
            .read
            .balance_total_excluding(
                ACCOUNTABLE,
                &doc.org,
                MomentBound::Before(m.moment),
                &engine::accountable::filter(employee),
                &Exclude::recorder(doc.id),
            )?
            .amount(engine::accountable::AccountableRecord::F.amount.name())?;
        if open.is_positive() {
            out.insert(key, open.decimal());
        }
    }
    Ok(out)
}

/// Nothing may stay unreported.
fn nothing(_ctx: &CheckCtx<'_>, _scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    Ok(BTreeMap::new())
}

fn message(b: &BoundBreach<'_>) -> String {
    // saturate: a part of the key that the breakdown does not have is blank
    let who = b.key.first().map(|k| k.name.clone()).unwrap_or_default();
    format!(
        "Видано під звіт особі {who}, яка не відзвітувала за попередній аванс (не повернено {})",
        engine::format::money(Amount::new(b.subject.decimal()))
    )
}

/// Adds the key (the person) and the figure under its name to the finding.
fn finish(f: Finding, b: &BoundBreach<'_>) -> Finding {
    // saturate: a part of the key that the breakdown does not have is blank
    let who = b.key.first().map(|k| k.value.clone()).unwrap_or_default();
    f.key(json!({"employee": who}))
        .details(json!({"key": {"employee": who}, "unreported": Amount::new(b.subject.decimal())}))
}

fn meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified(
        "Положення НБУ № 148",
        "розд. II п. 19 абз. 6",
        NBU148.0,
        NBU148.1,
        NBU148.2,
    ))
    .area("cash")
    .level(Level::L2)
    .gate(Gate::Commit)
    .outcome(Outcome::Warn)
    .since(SINCE)
    .cost(Cost::PerRecorder)
    .registers(&[ACCOUNTABLE])
    .legal_paths(&[CASH_EXPENSE.code, BANK_PAYMENT.code, "cash.advance_report"])
}

/// The rule declaration (see the module documentation).
pub const ACCOUNTABLE_REPORT_BEFORE_NEXT: Bounded = Bounded::per_document(
    CODE,
    "Під звіт видається лише після звіту за попередній аванс",
    "Положення НБУ № 148 розд. II п. 19 абз. 6 (видача готівки під звіт — за умови звітування за раніше отримані під звіт суми)",
)
.bounds(&[Bound::at_most(Aggregate::Custom(open_before), Aggregate::Custom(nothing))
    .named("неповернений аванс", "0")])
.message(message)
.cause("Положення НБУ № 148 (розд. II п. 19) дозволяє видавати готівку під звіт лише після звітування за раніше отриману суму")
.fix("Оформіть авансовий звіт або повернення залишку за попереднім авансом")
.finish(finish)
.meta(meta);
