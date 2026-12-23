//! The tax side of an asset put into use while the organization pays the profit tax on the special
//! conditions of Дія Сіті: its tax depreciation while those conditions last, and where its tax plan
//! starts again when the organization returns to the general conditions.
//!
//! **Basis.** On the special conditions the organization «не визначає окремо об'єкт оподаткування,
//! передбачений підпунктом 134.1.1» (пп. 137.10.1 ПКУ), so there are no differences of ст. 138 and
//! no tax depreciation is computed. From the first day of the general conditions (whether the
//! status was lost, пп. 137.10.8, or refused, пп. 141.10.4), the tax depreciation of п. 138.2 is
//! computed for these assets too. The useful life is not shorter than the minimum of the group
//! (пп. 138.3.3, no exception for the assets put into use on the special conditions), counted from
//! the date of commissioning (пп. 14.1.138; НП(С)БО 7 п. 23): the minimum less the months gone
//! (confidence high). The card always keeps such a term (`fixed_asset::min_term_shortfall`).
//!
//! **The value the plan starts from on the return** is an open reading: the law is silent (п. 60
//! підрозд. 4 розд. XX of the Code says nothing about fixed assets). For now the program takes
//! [`RETURN_VALUE`], the only place of the choice:
//! * (а) [`ReturnValue::BookValue`], recommended and in force **(a provisional decision)**: the
//!   accounting carrying amount on the date of the return, over the rest of the minimum term. While
//!   the special conditions last, the tax register of such an asset follows the accounting
//!   depreciation month by month (the payer has no other value of it, because no tax depreciation
//!   was computed). The first month on the general conditions is a base point of the tax plan
//!   (`plan_bases`): the tax carrying amount (then equal to the accounting one) over the tax useful
//!   life less the months gone. This follows, by analogy, the ДПС position on transitions without a
//!   transitional rule (ЗІР 102.05 № 35914, № 43531: the balance value by the accounting rules on
//!   the date of the transition). It never deducts more than (б);
//! * (б) [`ReturnValue::TaxPlan`]: the initial cost less the depreciation computed under ст. 138
//!   from the commissioning, as if the organization had been on the general conditions all the time
//!   (the transitional rule for the return from the single tax 2 %, пп. 9-1.3.4 підрозд. 8
//!   розд. XX, written for another regime). The tax register follows the tax plan of the card
//!   through the special months too.
//!
//! Not covered **(unverified)**: an asset put into use on the general conditions before the special
//! ones keeps its own tax plan through them (it had a tax value when they began); the accounting
//! depreciation that the tax side follows includes the effect of a revaluation entered by a manual
//! operation (ПКУ пп. 138.3.1: «без урахування їх переоцінки»); a low-value asset of 111, 112 with
//! a tax group of fixed assets keeps its tax plan.
//!
//! The dates come from the history of the status (`diia_city_history`). Whether a date is on the
//! special conditions comes from one source, `ctx.tax_regime(org, date)`, asked at every date on
//! which the answer can change: the date of a record, the date of the entry in the register and the
//! first day of the quarter after a record (the end of the quarter of the loss, пп. 137.10.8 «б»).

use std::collections::BTreeSet;

use engine::diia_city::after_quarter_of;
use engine::prelude::*;

use crate::model::AssetCard;

/// The value of the tax plan of an asset put into use on the special conditions on the return to
/// the general ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReturnValue {
    /// (а) The accounting carrying amount on the date of the return.
    BookValue,
    /// (б) The initial cost less the depreciation computed under ст. 138 from the commissioning.
    TaxPlan,
}

/// Variant (а), the recommended one, applies provisionally.
pub const RETURN_VALUE: ReturnValue = ReturnValue::BookValue;

/// The tax side of an asset in a month by the special conditions (see the module documentation).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpecialSide {
    /// The month is on the special conditions and the asset was put into use on them: its tax
    /// depreciation of the month is the accounting one.
    pub follows_accounting: bool,
    /// The first months on the general conditions after the special ones, from the time the asset
    /// was put into use through the given month: the base points of its tax plan.
    pub returns: Vec<Period>,
}

/// Whether the profit tax of the organization is on the special conditions, by date: the dates
/// the answer of `ctx.tax_regime` can change on, each with the answer from it on.
struct Spans(Vec<(Date, bool)>);

impl Spans {
    fn of(ctx: &dyn BoundedReads, org: &Id) -> Result<Spans> {
        let mut dates = BTreeSet::new();
        for (from, status) in ctx.diia_city_history(org)? {
            dates.insert(from);
            dates.insert(after_quarter_of(from));
            if let Some(d) = status.status_date {
                dates.insert(d);
            }
        }
        let mut out = Vec::with_capacity(dates.len());
        for d in dates {
            out.push((d, ctx.tax_regime(org, d)?.special_conditions()));
        }
        Ok(Spans(out))
    }

    /// Whether `date` is on the special conditions (before the first record, the general ones
    /// apply).
    fn on(&self, date: Date) -> bool {
        let i = self.0.partition_point(|(d, _)| *d <= date);
        i.checked_sub(1)
            .and_then(|i| self.0.get(i))
            .is_some_and(|(_, special)| *special)
    }
}

/// The tax side of `card`, put into use on `commissioned_on`, in `period`.
pub fn special_side(
    ctx: &dyn BoundedReads,
    org: &Id,
    card: &AssetCard,
    commissioned_on: Date,
    period: Period,
) -> Result<SpecialSide> {
    if RETURN_VALUE != ReturnValue::BookValue || card.tax_one_off() || card.accounting_one_off() {
        return Ok(SpecialSide::default());
    }
    let spans = Spans::of(ctx, org)?;
    if !spans.on(commissioned_on) {
        return Ok(SpecialSide::default());
    }
    // A month is on the conditions of its last day, the day its depreciation is accrued (the
    // special conditions begin and end on the first day of a month).
    let special = |p: Period| spans.on(p.last_day());
    let first = Period::of(commissioned_on).next();
    let mut returns = Vec::new();
    let mut p = first;
    while p <= period {
        if p > first && !special(p) && special(p.prev()) {
            returns.push(p);
        }
        p = p.next();
    }
    Ok(SpecialSide {
        follows_accounting: special(period),
        returns,
    })
}
