//! Reads for the cash settlement limit per day (the rules are in [`crate::domain::limits`]): the
//! cash payments of a period's posted cash orders and advance reports, grouped by day, counterparty
//! and direction, with the counterparty's limit; the excesses a document takes part in; and the day
//! totals of `cash.daySettlements.get`.

use engine::cash::{Holder, HolderKind};
use engine::kinds::Counterparty;
use engine::prelude::*;
use engine::typed::{Kind, Ref};

use crate::documents::advance_report::AdvanceReportKind;
use crate::documents::money_common::shared::{MoneyShared, amount_of, id_at};

use crate::documents::{CASH_EXPENSE, CASH_RECEIPT, money_spec};
use crate::domain::limits::{
    DayGroup, Excess, Payment, advance_report_payments, is_individual, totals,
};
use crate::model::ops::Direction;
use crate::model::settings::ADVANCE_REPORT_WINDOW_DAYS;
use crate::setup::norms::{CASH_LIMIT_BUSINESS, CASH_LIMIT_INDIVIDUAL};

/// The settlement operation of a cash order and its hryvnia amount, when it counts for the limit.
fn cash_order_payment(ctx: &dyn PostingReads, doc: &Document) -> Result<Option<Payment>> {
    let Some(spec) = money_spec(&doc.doc_type) else {
        return Ok(None);
    };
    if spec.holder != HolderKind::Cash {
        return Ok(None);
    }
    let Some(op) = spec.op_of(doc)? else {
        return Ok(None);
    };
    if op.side().is_none() {
        return Ok(None);
    }
    let Some(counterparty) = id_at(&doc.header, MoneyShared::F.counterparty)? else {
        return Ok(None);
    };
    let Some(desk) = spec.holder_of(doc)? else {
        return Ok(None);
    };
    let Some(holder) = engine::unless_refused(Holder::load(
        ctx,
        HolderKind::Cash,
        &doc.org,
        engine::cash::HolderRef::new(desk),
    ))?
    else {
        return Ok(None);
    };
    // Положення № 148 governs cash in the national currency.
    if holder.is_foreign() {
        return Ok(None);
    }
    // saturate: a blank field of a draft counts as zero, as in the form and in the recalculation
    let amount = amount_of(ctx, spec, doc)?.map_or(Amount::ZERO, |a| a.amount());
    if !amount.is_positive() {
        return Ok(None);
    }
    Ok(Some(Payment {
        date: doc.date,
        counterparty,
        direction: op.direction(),
        amount,
        doc: doc.id,
    }))
}

fn payments_of(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Payment>> {
    if doc.doc_type == AdvanceReportKind::CODE {
        advance_report_payments(doc)
    } else {
        Ok(cash_order_payment(ctx, doc)?.into_iter().collect())
    }
}

/// Posted documents of `from..=to` (cash orders) and of the advance report window.
fn posted_documents(
    ctx: &dyn PostingReads,
    org: &Id,
    types: &[&str],
    from: Date,
    to: Date,
) -> Result<Vec<Document>> {
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(types.iter().map(|s| s.to_string()).collect()),
        from: Some(from),
        to: Some(to),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    Ok(docs)
}

/// An organization's cash payments on `from..=to`, with documents in moment order (the date, then
/// the order of recording; a document not yet recorded is the last of its date), so the last
/// document of a day group is the one that completes it, whichever document is judged. `current` (a
/// document being saved or shown) replaces its stored version and counts whatever its status. A row
/// of an advance report counts for its day if the report is dated within the window of the setting
/// after that day (`ADVANCE_REPORT_WINDOW_DAYS`), the same for the cash order and for the report
/// itself.
fn payments(
    ctx: &dyn PostingReads,
    org: &Id,
    from: Date,
    to: Date,
    current: Option<&Document>,
) -> Result<Vec<Payment>> {
    let mut docs = posted_documents(ctx, org, &[CASH_RECEIPT.code, CASH_EXPENSE.code], from, to)?;
    // The setting of the window: the reads of a document check, of the rule and of the reports.
    let window = ADVANCE_REPORT_WINDOW_DAYS.get_in_check(ctx)?;
    let window_end = kernel::dates::add_days(to, window.get());
    docs.extend(posted_documents(
        ctx,
        org,
        &[AdvanceReportKind::CODE],
        from,
        window_end,
    )?);
    if let Some(cur) = current {
        docs.retain(|d| d.id != cur.id);
        if !cur.deletion_mark {
            docs.push(cur.clone());
        }
    }
    docs.sort_by_key(|d| (d.date, if d.seq == 0 { i64::MAX } else { d.seq }));
    let mut out = Vec::new();
    for d in &docs {
        let report = d.doc_type == AdvanceReportKind::CODE;
        out.extend(payments_of(ctx, d)?.into_iter().filter(|p| {
            p.date >= from
                && p.date <= to
                && (!report || d.date <= kernel::dates::add_days(p.date, window.get()))
        }));
    }
    Ok(out)
}

/// The limit for a counterparty on a date: 50 000 for individuals, 10 000 for businesses. `None`
/// means no limit: for an individual before 01.09.2013 the settlement is not checked (постанова НБУ
/// № 32 limited only the settlements «одного підприємства (підприємця) з іншим підприємством
/// (підприємцем)», and the limit of an individual came with постанова НБУ № 210 from 01.09.2013).
fn limit_for(
    ctx: &dyn PostingReads,
    counterparty: &CatalogItem,
    date: Date,
) -> Result<Option<Amount>> {
    if is_individual(counterparty)? {
        CASH_LIMIT_INDIVIDUAL.on(ctx, date)
    } else {
        Ok(CASH_LIMIT_BUSINESS
            .version(ctx, date)?
            .map(|(amount, _)| amount))
    }
}

/// Cash settlements of `from..=to` grouped by day, counterparty and direction (received
/// before paid), in date and counterparty order.
pub fn day_groups(
    ctx: &dyn PostingReads,
    org: &Id,
    from: Date,
    to: Date,
    current: Option<&Document>,
) -> Result<Vec<DayGroup>> {
    let mut out = Vec::new();
    for ((date, cp, dir), (total, payments)) in totals(payments(ctx, org, from, to, current)?) {
        let item = ctx.catalog_item_opt(&cp)?;
        let limit = match &item {
            Some(i) => limit_for(ctx, i, date)?,
            None => None,
        };
        out.push(DayGroup {
            date,
            counterparty: cp,
            // saturate: a counterparty that is not found shows blank
            counterparty_name: item.map(|i| i.name).unwrap_or_default(),
            direction: if dir == 0 {
                Direction::In
            } else {
                Direction::Out
            },
            total,
            limit,
            payments,
        });
    }
    Ok(out)
}

/// Day totals above the limit within `from..=to`, ordered by date and counterparty name.
pub fn excesses(
    ctx: &dyn PostingReads,
    org: &Id,
    from: Date,
    to: Date,
    current: Option<&Document>,
) -> Result<Vec<Excess>> {
    let mut out: Vec<Excess> = day_groups(ctx, org, from, to, current)?
        .into_iter()
        .filter(DayGroup::exceeded)
        .map(|g| Excess {
            date: g.date,
            counterparty: g.counterparty,
            counterparty_name: g.counterparty_name,
            direction: g.direction,
            total: g.total,
            // saturate: a group without a limit shows zero
            limit: g.limit.unwrap_or(Amount::ZERO),
            documents: g.payments.into_iter().map(|(d, _)| d).collect(),
        })
        .collect();
    out.sort_by_cached_key(|g| {
        (
            g.date,
            engine::catalog::uk_sort_key(&g.counterparty_name),
            g.direction == Direction::Out,
        )
    });
    Ok(out)
}

/// Returns the excesses a document takes part in (for its warnings or validation): the days and
/// counterparties of its own cash payments.
pub fn document_excesses(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Excess>> {
    let own = payments_of(ctx, doc)?;
    let Some(from) = own.iter().map(|p| p.date).min() else {
        return Ok(Vec::new());
    };
    // saturate: unreachable: the list is not empty (returned above)
    let to = own.iter().map(|p| p.date).max().unwrap_or(from);
    Ok(excesses(ctx, &doc.org, from, to, Some(doc))?
        .into_iter()
        .filter(|e| {
            own.iter().any(|p| {
                p.date == e.date && p.counterparty == e.counterparty && p.direction == e.direction
            })
        })
        .collect())
}

/// Cash settlements of one day with every counterparty, for the read model
/// `cash.daySettlements.get`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "CashDaySettlement")]
pub struct DayTotal {
    pub counterparty: Id,
    #[serde(rename = "counterparty$")]
    pub counterparty_name: String,
    /// Received (`IN`) or paid (`OUT`).
    pub direction: Direction,
    pub total: Amount,
    /// The counterparty's limit; empty if the parameter is not set on the date.
    pub limit: Option<Amount>,
    /// The rest up to the limit (0 when it is used up).
    pub available: Option<Amount>,
    pub exceeded: bool,
    pub documents: Vec<Id>,
}

/// Totals of cash settlements of a day per counterparty and direction.
pub fn day_totals(
    ctx: &ReadCtx<'_>,
    org: &Id,
    date: Date,
    counterparty: Option<Ref<Counterparty>>,
) -> Result<Vec<DayTotal>> {
    Ok(day_groups(ctx, org, date, date, None)?
        .into_iter()
        .filter(|g| counterparty.is_none_or(|c| c.id() == g.counterparty))
        .map(|g| DayTotal {
            exceeded: g.exceeded(),
            counterparty: g.counterparty,
            counterparty_name: g.counterparty_name,
            direction: g.direction,
            total: g.total,
            limit: g.limit,
            available: g.limit.map(|l| (l - g.total).max_of(Amount::ZERO)),
            documents: g.payments.into_iter().map(|(d, _)| d).collect(),
        })
        .collect())
}
