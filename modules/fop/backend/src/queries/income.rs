//! Reads of the income book and of the money movements it is built from: the facts of a record of
//! the core register `money_nature` (the nature of a money movement, declared by its module), the
//! classified movements of a period, the records of `fop.income`, their signed amounts and their
//! sums by declaration row.

use std::collections::HashMap;

use chrono::Datelike;

use engine::cash::NatureRecord;
use engine::prelude::*;
use engine::typed::RegisterRecord;
use kernel::OnDate;
use kernel::Year;

use crate::domain::classify::{CashFact, Class, classify};
use crate::domain::declaration::IncomeByRows;
use crate::model::overrides;
use crate::model::policy::FopPolicy;
use crate::model::status::Timeline;
use crate::registers::INCOME;
use crate::registers::fop_income::{IncomeKind, IncomeRecord};

/// A record of the income book: the calculator `fop.income` writes every row of the register,
/// so a row that does not read is an error, not a row to skip.
pub fn record(m: &StoredMovement) -> Result<IncomeRecord> {
    IncomeRecord::from_reg_row(&m.row)
}

/// The rows for which `keep` holds (a row that does not read is an error).
fn keep(
    rows: impl IntoIterator<Item = StoredMovement>,
    keep: impl Fn(&StoredMovement) -> Result<bool>,
) -> Result<Vec<StoredMovement>> {
    let mut out = Vec::new();
    for m in rows {
        if keep(&m)? {
            out.push(m);
        }
    }
    Ok(out)
}

/// The facts of a `money_nature` record: everything that the module that moved the money wrote,
/// without reading its document (`taxes` caches the codes of the taxes of the payments to the
/// budget).
pub(crate) fn fact(
    ctx: &ReadCtx<'_>,
    taxes: &mut HashMap<Id, String>,
    m: &StoredMovement,
) -> Result<CashFact> {
    let r = NatureRecord::from_reg_row(&m.row)?;
    let tax_code = match r.tax {
        Some(t) => match taxes.get(&t.id()) {
            Some(c) => c.clone(),
            None => {
                let code = ctx.catalog_item(&t.id())?.code;
                taxes.insert(t.id(), code.clone());
                code
            }
        },
        None => String::new(),
    };
    Ok(CashFact {
        recorder: m.recorder_id,
        moment: m.moment,
        sign: m.sign,
        // The whole sale an acquirer or an agent credits less its commission.
        amount: r.gross_sale,
        nature: r.nature,
        vat: r.vat,
        counterparty: r.counterparty,
        employee: r.employee,
        tax: r.tax,
        tax_code,
        kved: r.kved,
    })
}

/// The income records a period should have, from the classification of the money (the control of
/// the step `fop.income_check`): the facts and the class of every `money_nature` record of the
/// period.
pub fn classified_movements(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<Vec<(CashFact, Class)>> {
    let kind = crate::model::status::org_kind(ctx, org)?;
    let mut taxes = HashMap::new();
    let mut out = Vec::new();
    let q = MovementQuery::new(NatureRecord::CODE, *org)
        .after(MomentBound::start_of_day(from))
        .through(MomentBound::end_of_day(to));
    for m in ctx.movements(&q)? {
        let f = fact(ctx, &mut taxes, &m)?;
        let policy = FopPolicy::of(ctx, org, m.moment.date)?;
        let over = overrides::get(ctx, &m.recorder_id)?;
        let c = classify(&f, kind, &policy, over.as_ref().map(|o| o.kind.as_str()));
        out.push((f, c));
    }
    Ok(out)
}

/// The income of a range from commission agents that came by no money, VAT included: from
/// the settlements of their contracts, not from the rows the calculator `fop.commission_income`
/// wrote, so a book it did not recalculate differs. What was closed or declared before the update
/// that brought the rule is not in the book ([`commission_income::former_rule_through`]).
pub fn commission_income(
    ctx: &ReadCtx<'_>,
    org: &Id,
    t: &Timeline,
    from: Date,
    to: Date,
) -> Result<Amount> {
    use crate::calculators::commission_income;
    let kind = crate::model::status::org_kind(ctx, org)?;
    let kept = commission_income::former_rule_through(ctx, org)?;
    let mut sum = Amount::ZERO;
    for (agent, contract) in commission_income::deals(ctx, org, to)? {
        for row in commission_income::deal_income(ctx, org, agent, contract)? {
            let date = row.at.moment.date;
            if date >= from
                && date <= to
                && kept.is_none_or(|last| date > last)
                && t.on(date)
                    .is_some_and(|s| s.value().commission_income(kind))
            {
                // For one no longer a VAT payer the book takes the whole sum.
                sum += row.gross;
            }
        }
    }
    Ok(sum)
}

/// Rows of `fop.income` of a range (income book source).
pub fn income_rows(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<Vec<StoredMovement>> {
    // The movements in the date window.
    ctx.movements_of_period(INCOME, org, from, to, &DimFilter::new())
}

/// Rows of `fop.income` that `doc` itself recorded on its date: the day's [`income_rows`] with the
/// document as the recorder, read by the recorder alone (a bounded read, for the warnings of the
/// form).
pub fn own_income_rows(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Vec<StoredMovement>> {
    Ok(ctx
        .recorder_movements(&doc.id)?
        .into_iter()
        .filter(|m| m.register == INCOME && m.org == doc.org && m.moment.date == doc.date)
        .collect())
}

/// Signed amount of an income row (`refund` negative); passive rows give 0.
pub fn signed_income(m: &StoredMovement) -> Result<Amount> {
    Ok(signed(&record(m)?))
}

/// Signed amount of a record (`refund` negative); passive records give 0.
pub fn signed(r: &IncomeRecord) -> Amount {
    if r.kind == IncomeKind::Refund {
        -r.amount
    } else if r.kind.is_income() {
        r.amount
    } else {
        Amount::ZERO
    }
}

/// ЗІР 107.01.07 № 42109: the date of the receipt whose income a refund of an advance reduces, when
/// that receipt is in an earlier tax period than the refund (the calculator `fop.income` matches
/// the refund with the receipts of the buyer). The income book has the refund on its own date; the
/// declaration moves it to the period of the receipt, through a clarifying declaration of that
/// period.
pub fn income_date(m: &StoredMovement) -> Result<Option<Date>> {
    Ok(record(m)?.income_date)
}

/// The date that places an income book record in a period of the declaration: for a refunded
/// advance of an earlier tax period, the date of its receipt ([`income_date`]); otherwise the date
/// of the record.
pub fn effective_date(m: &StoredMovement) -> Result<Date> {
    // saturate: an income without its own date is dated by the movement
    Ok(income_date(m)?.unwrap_or(m.moment.date))
}

/// The signed income of a record as it counts toward the limit of a year ([`signed_income`]): a
/// refund of an advance received in another year reduces the income of that year, not of this one
/// («дохід періоду повернення на цю суму не зменшується»).
pub fn year_signed_income(m: &StoredMovement, year: Year) -> Result<Amount> {
    Ok(match income_date(m)? {
        Some(d) if !year.contains(d) => Amount::ZERO,
        Some(_) | None => signed_income(m)?,
    })
}

/// The refunds dated in a range (by the date of the refund) that reduce the income of an earlier
/// tax period ([`income_date`]).
pub fn prior_period_refunds(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<Vec<StoredMovement>> {
    keep(
        ctx.movements(
            &MovementQuery::new(INCOME, *org)
                .filter(DimFilter::new().dim(IncomeRecord::F.kind, &IncomeKind::Refund))
                .after(MomentBound::start_of_day(from))
                .through(MomentBound::end_of_day(to)),
        )?,
        |m| Ok(income_date(m)?.is_some()),
    )
}

/// The income book records that belong to a range of the declaration: the records of the range,
/// less the refunds that reduce an earlier period, plus the later refunds of the advances received
/// in the range ([`effective_date`]). With `known_through`, the later refunds are those recorded up
/// to that day (a closing step sees the data of its period, so a re-run gives the same result);
/// `None` takes all of them.
pub fn attributed_rows(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    from: Date,
    to: Date,
    known_through: Option<Date>,
) -> Result<Vec<StoredMovement>> {
    let in_range = |d: Date| from <= d && d <= to;
    let mut rows = keep(income_rows(ctx, org, from, to)?, |m| {
        Ok(in_range(effective_date(m)?))
    })?;
    if known_through.is_some_and(|k| k <= to) {
        return Ok(rows);
    }
    // The refunds recorded after the range up to `known_through`: the movements of that window of
    // dates.
    let refunds = ctx.movements_of_period(
        INCOME,
        org,
        kernel::dates::next_day(to),
        // saturate: no known end of the income, so refunds are taken through the open end
        known_through.unwrap_or(kernel::dates::OPEN_END),
        &DimFilter::new().dim(IncomeRecord::F.kind, &IncomeKind::Refund),
    )?;
    rows.extend(keep(
        refunds,
        |m| Ok(income_date(m)?.is_some_and(in_range)),
    )?);
    Ok(rows)
}

/// The income of a range by the rows 01–07 of the declaration: each income book record goes by the
/// group of the status on its date.
pub fn income_by_rows(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    timeline: &Timeline,
    from: Date,
    to: Date,
) -> Result<IncomeByRows> {
    income_by_rows_as_of(ctx, org, timeline, from, to, None)
}

/// [`income_by_rows`] with the refunds of the advances of the range recorded up to `known_through`
/// ([`attributed_rows`]). A refund that reduces an earlier period goes by the group of the status
/// on the date of the receipt.
pub fn income_by_rows_as_of(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    timeline: &Timeline,
    from: Date,
    to: Date,
    known_through: Option<Date>,
) -> Result<IncomeByRows> {
    let mut out = IncomeByRows::default();
    for m in attributed_rows(ctx, org, from, to, known_through)? {
        let r = record(&m)?;
        if r.kind == IncomeKind::Passive {
            out.passive += r.amount;
            continue;
        }
        let v = signed(&r);
        if v.is_zero() {
            continue;
        }
        let sign_vat = if r.kind == IncomeKind::Refund {
            -r.vat
        } else {
            r.vat
        };
        out.vat += sign_vat;
        let group = timeline
            .on(effective_date(&m)?)
            .map(OnDate::into_value)
            .and_then(|s| s.group);
        out.add(r.kind, r.rate_class, group, v);
        if v.is_positive() && !out.kveds.contains(&r.kved) {
            out.kveds.push(r.kved);
        }
    }
    // The income of the year before the start of accounting (document «Вступні дані єдиного
    // податку»): the limit and the cumulative declaration count from 1 January (п. 291.4, 296.7
    // ПКУ).
    let legal = crate::model::status::org_kind(ctx, org)? == engine::core_catalogs::OrgKind::Legal;
    for year in from.year()..=to.year() {
        // The years of the dates in the books are calendar years (`parse_date`).
        let year = Year::new(year).map_err(|e| Error::internal(e.to_string()))?;
        if let Some(o) = crate::queries::opening::of_year(ctx, org, year)? {
            o.add_to(&mut out, timeline, legal, from, to);
        }
    }
    Ok(out)
}
