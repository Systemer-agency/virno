//! `template.custody_returned_by_term` (template Т6 `CoverageByDeadline`): values accepted for
//! safekeeping for a term («Строк зберігання до» on the acceptance act) are returned to their owner
//! by the end of the term. ЦКУ ст. 938 ч. 1 (the custodian keeps the thing for the term of the
//! contract), ст. 948 ч. 1 (the owner takes the thing back after the term) **(unverified)**. After
//! the term, the full check warns: values held longer are an unsettled obligation under the
//! contract (to return them or to agree on a new term).
//!
//! The events are every line of a posted acceptance act with a term (owner, item, quantity). The
//! coverage is the quantity of the item returned to the owner by the term, with returns counted
//! against acceptances in order (first in, first out): a return covers the earliest acceptance
//! still held. The deadline is the term of the event ([`Deadline::Own`]), with no shift to a
//! working day (the norm names none).

use engine::invariants::{CheckCtx, CoverageByDeadline, Deadline, Event, ReportFrom, Uncovered};
use engine::prelude::*;
use engine::{Area, Basis, Cost, Gate, Level, Outcome, RuleMeta};

use super::{SINCE, posted_operations};
use engine::typed::FieldSet;

use crate::documents::template_operation::{
    GoodsLine, OperationHeader, OperationTables, TEMPLATE_OPERATION,
};
use crate::domain::Operation;
use crate::model::MODULE;

/// Code of the rule.
pub const CODE: &str = "template.custody_returned_by_term";

/// The owner and item parts of an event key, named after the fields of the act they come from.
const OWNER: &str = OperationHeader::F.counterparty.name();
const ITEM: &str = GoodsLine::F.item.name();

/// The lines of the acceptance acts that have a term.
fn acceptances(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Vec<Event>> {
    let mut out = Vec::new();
    for doc in posted_operations(&ctx.read, org, area.to)? {
        // A posted act: read strictly, its required fields are filled.
        let h = OperationHeader::read(&doc.header)?;
        let (Operation::Receipt, Some(term)) = (h.kind, h.term) else {
            continue;
        };
        let owner = h.counterparty.id();
        for (i, l) in doc.table(OperationTables::F.goods)?.iter().enumerate() {
            let item = l.item.id();
            out.push(Event {
                key: json!({"document": doc.id, "line": i + 1, OWNER: owner, ITEM: item}),
                date: doc.date,
                document: Some(doc.id),
                amount: kernel::Exact::new(l.qty.decimal()),
                label: format!(
                    "Акт {} від {}, {}",
                    doc.number,
                    kernel::format_date_ua(doc.date),
                    ctx.name(&item.to_string())
                ),
                deadline: Some(term),
            });
        }
    }
    Ok(out)
}

/// How much of the event's quantity was given back by the deadline: the returns of the item to its
/// owner up to the deadline, less the acceptances of the same item before the event (first in,
/// first out).
fn returned(ctx: &CheckCtx<'_>, org: &Id, e: &Event, deadline: Date) -> Result<Decimal> {
    // `acceptances` wrote this key, so a key without the owner or the item is a defect
    let (Some(owner), Some(item)) = (e.key[OWNER].as_str(), e.key[ITEM].as_str()) else {
        return Err(Error::internal(format!(
            "{CODE}: the key {} of an event",
            e.key
        )));
    };
    let (mut earlier, mut back) = (Decimal::ZERO, Decimal::ZERO);
    let mut before_event = true;
    for doc in posted_operations(&ctx.read, org, Some(deadline))? {
        if Some(doc.id) == e.document {
            before_event = false;
        }
        let h = OperationHeader::read(&doc.header)?;
        if h.counterparty.id().to_string() != owner {
            continue;
        }
        for (i, l) in doc.table(OperationTables::F.goods)?.iter().enumerate() {
            if l.item.id().to_string() != item {
                continue;
            }
            let qty = l.qty.decimal();
            let this = Some(doc.id) == e.document && e.key["line"] == json!(i + 1);
            match h.kind {
                Operation::Receipt if before_event && !this => earlier += qty,
                // An acceptance after the event (or the event itself) does not cover it.
                Operation::Receipt => {}
                Operation::Return => back += qty,
            }
        }
    }
    Ok((back - earlier).max(Decimal::ZERO).min(e.amount.decimal()))
}

fn message(u: &Uncovered<'_>) -> String {
    format!(
        "{}: строк зберігання закінчився {}, а поклажодавцю не повернуто {} з {} од.",
        u.event.label,
        kernel::format_date_ua(u.deadline),
        u.missing.decimal().normalize(),
        u.event.amount.decimal().normalize()
    )
}

fn meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::new("ЦКУ", "ст. 938 ч. 1"))
        .also(Basis::new("ЦКУ", "ст. 948 ч. 1"))
        .area(MODULE)
        .level(Level::L3)
        .gate(Gate::Integrity)
        .outcome(Outcome::Warn)
        .since(SINCE)
        .cost(Cost::PerOrgPeriod)
        .legal_paths(&[TEMPLATE_OPERATION])
}

/// The rule declaration (see the module documentation).
pub const RULE: CoverageByDeadline = CoverageByDeadline::new(
    CODE,
    "Цінності, прийняті на строк, повернуто поклажодавцю до кінця строку зберігання",
    "ЦКУ ст. 938 ч. 1 (строк зберігання), ст. 948 ч. 1 (поклажодавець забирає річ після закінчення строку) (норму ще звіряємо)",
    acceptances,
    returned,
    Deadline::Own,
)
.report(ReportFrom::AfterDeadline)
.cause("Строк зберігання за актом закінчився, а цінності поклажодавцю не повернуто")
.fix("Поверніть цінності поклажодавцю актом повернення або оформіть новий акт прийняття з новим строком")
.message(message)
.meta(meta);
