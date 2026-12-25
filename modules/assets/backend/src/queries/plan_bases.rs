//! The reads of the ledger behind the depreciation plans of an asset (see
//! [`crate::domain::estimates`]): the last month depreciated, and the base points of the plans of a
//! month: a change of the estimates, an improvement (from the month after it) or a revaluation
//! (П(С)БО 7 п. 14, 16–19, 24, 26; НП(С)БО 6 п. 6–8).

use engine::acc;
use engine::assets::FixedAsset;
use engine::prelude::*;
use engine::typed::Ref;

use crate::closing::depreciation::STEP_CODE;
use crate::domain::accrual::{Balances, months_used, opening_months};
use crate::domain::estimates::{
    Base, Opening, PlanBases, TaxCorrection, YearStart, revision_bases,
};
use crate::model::AssetCard;
use crate::model::catalogs::fixed_asset::estimate_history::correction_of;
use crate::queries::special_conditions::special_side;
use crate::queries::state;
use crate::registers::{TaxOp, TaxRecord};

/// The entries of the account `account` (its sub-accounts included) with the asset `asset` as the
/// first subconto of a side, from `from` through `to`. This is a bounded read of one key
/// (`BoundedReads::key_entries`, the index of the subconto `led_core_gl_entries__ix_dr_sub`,
/// `_cr_sub`), not of every entry of the organization's account: reading them all for every asset
/// made «Зауваження до амортизації» take 3,1 s on `demo_it_diia`. The callers still check the side
/// and the correspondence they need; the read only leaves out the entries of other assets.
fn on_asset(
    ctx: &dyn BoundedReads,
    org: &Id,
    account: &str,
    asset: Ref<FixedAsset>,
    (from, to): (Option<Date>, Option<Date>),
) -> Result<Vec<StoredGlEntry>> {
    ctx.key_entries(org, &SubcontoKey::new(account, asset.id()), from, to)
}

/// Whether `code` is the account `account` or one of its sub-accounts (the codes of Наказ № 291
/// extend the code of their account). This is the correspondence check that an [`on_asset`] read
/// leaves to its caller.
fn under(code: &str, account: &str) -> bool {
    code.starts_with(account)
}

/// The movements of an asset's tax register through `at` (after `after`, when given), of the
/// operation `op` (any, when `None`). A bounded read of the asset's key (the first dimension of
/// `assets.tax_depreciation`); the operation is picked here.
fn tax_moves(
    ctx: &dyn BoundedReads,
    org: &Id,
    asset: Ref<FixedAsset>,
    op: Option<TaxOp>,
    (after, through): (Option<MomentBound>, Option<MomentBound>),
) -> Result<Vec<StoredMovement>> {
    let mut out = Vec::new();
    for m in ctx.key_movements(
        TaxRecord::CODE,
        org,
        &RegKey::of(asset.id()),
        after,
        through,
    )? {
        let wanted = match op {
            None => true,
            Some(op) => TaxRecord::of(&m)?.operation == op,
        };
        if wanted {
            out.push(m);
        }
    }
    Ok(out)
}

/// The latest moment when depreciation was accrued. In accounting it is a credit of 131/132/133 on
/// the asset, including the accumulated depreciation of opening balances, but not against a
/// revaluation account ([`is_revaluation_corr`]): a дооцінка of the accumulated depreciation (Дт
/// 411 Кт 131) accrues nothing and does not make its month depreciated (П(С)БО 7 п. 16–18). In tax
/// it is an accrual or opening movement of `assets.tax_depreciation`. The reads are bounded by the
/// key of the asset, because the rules of the card call this function too
/// (`estimate_history::check_change`; the dated cost address `expense_history`).
pub(crate) fn last_accrual(
    ctx: &dyn BoundedReads,
    org: &Id,
    card: &AssetCard,
) -> Result<Option<Date>> {
    let asset = card.id.to_string();
    let mut last: Option<Date> = None;
    let depreciation = card.class.depreciation_account.code();
    for e in on_asset(ctx, org, depreciation, card.id, (None, None))? {
        if under(&e.entry.cr, depreciation)
            && e.entry.cr_sub[0].as_deref() == Some(asset.as_str())
            && e.entry.amount.is_positive()
            && !is_revaluation_corr(&e.entry.dr)
        {
            last = last.max(Some(e.moment.date));
        }
    }
    for m in tax_moves(ctx, org, card.id, None, (None, None))? {
        let r = TaxRecord::of(&m)?;
        let accrued = match r.operation {
            TaxOp::Accrual | TaxOp::Opening => true,
            TaxOp::Commissioning
            | TaxOp::Disposal
            | TaxOp::HeldForSale
            | TaxOp::Improvement
            | TaxOp::AcquisitionTax => false,
        };
        if m.sign > 0 && accrued && r.amount.is_positive() {
            last = last.max(Some(m.moment.date));
        }
    }
    Ok(last)
}

/// The first month whose depreciation is not accrued yet: a change of the estimates applies from
/// it. `None` if the asset has no accrued depreciation (the card can then be corrected freely) or
/// is not on the balance sheet.
pub fn first_unaccrued_period(
    ctx: &dyn BoundedReads,
    org: &Id,
    card: &AssetCard,
) -> Result<Option<(Period, Date)>> {
    let usage = state::usage(ctx, org, card.id, state::far_future())?;
    let Some(commissioned_on) = usage.commissioned_on.filter(|_| usage.in_use) else {
        return Ok(None);
    };
    let Some(last) = last_accrual(ctx, org, card)? else {
        return Ok(None);
    };
    let first = Period::of(commissioned_on).next();
    let from = Period::of(last).next();
    Ok(Some((
        if from < first { first } else { from },
        commissioned_on,
    )))
}

/// The operations that increase the initial cost of an asset in use: an improvement and the
/// compensating VAT liabilities of its purchase (п. 199.1 ПКУ, НП(С)БО 7 п. 8).
fn increases_cost(op: TaxOp) -> bool {
    matches!(op, TaxOp::Improvement | TaxOp::AcquisitionTax)
}

/// Dates of the increases of the initial cost of an asset ([`increases_cost`]).
fn improvements(
    ctx: &dyn BoundedReads,
    org: &Id,
    asset: Ref<FixedAsset>,
    at: MomentBound,
) -> Result<Vec<Date>> {
    let mut out = Vec::new();
    for m in tax_moves(ctx, org, asset, None, (None, Some(at)))? {
        if increases_cost(TaxRecord::of(&m)?.operation) {
            out.push(m.moment.date);
        }
    }
    Ok(out)
}

/// Increase of the initial cost and of the tax cost by improvements and by the compensating VAT
/// liabilities within `period` through `at`: the debit of the asset account against its capital
/// investments account or 641 after commissioning, and the tax movements [`increases_cost`].
fn improvements_in(
    ctx: &dyn BoundedReads,
    org: &Id,
    card: &AssetCard,
    (period, commissioning): (Period, Option<Id>),
    at: MomentBound,
) -> Result<(Amount, Amount)> {
    let asset = card.id.to_string();
    let mut accounting = Amount::ZERO;
    let (account, capital) = (card.account.code(), card.class.capital_account.code());
    let month = (Some(period.first_day()), Some(period.last_day()));
    for e in on_asset(ctx, org, account, card.id, month)? {
        // Only debits of the asset account against its capital investments or the VAT of its
        // purchase count.
        if !under(&e.entry.dr, account)
            || !(under(&e.entry.cr, capital) || under(&e.entry.cr, acc::TAXES.code()))
        {
            continue;
        }
        // The commissioning itself is not an improvement: the production method depreciates its
        // month from the initial cost (НП(С)БО 7 п. 29 абз. 3).
        if Some(e.recorder_id) == commissioning
            || (commissioning.is_some() && under(&e.entry.cr, acc::TAXES.code()))
        {
            continue;
        }
        if e.entry.dr_sub[0].as_deref() == Some(asset.as_str()) && at.includes(e.moment) {
            accounting += e.entry.amount;
        }
    }
    let mut tax = Amount::ZERO;
    let within = (
        Some(MomentBound::start_of_day(period.first_day())),
        Some(at),
    );
    for m in tax_moves(ctx, org, card.id, None, within)? {
        let r = TaxRecord::of(&m)?;
        if !increases_cost(r.operation)
            || (commissioning.is_some() && r.operation == TaxOp::AcquisitionTax)
        {
            continue;
        }
        let c = r.cost;
        tax += if m.sign < 0 { -c } else { c };
    }
    Ok((accounting, tax))
}

/// Whether the other account of an entry on the asset makes it a revaluation (П(С)БО 7 п. 16–19;
/// Наказ № 291): дооцінка or уцінка against equity (41x), уцінка to expenses (975), or дооцінка to
/// income (746) within an earlier уцінка.
fn is_revaluation_corr(account: &str) -> bool {
    account.starts_with(acc::REVALUATION_CAPITAL.code())
        || account.starts_with(acc::NONCURRENT_ASSET_MARKDOWN.code())
        || account.starts_with(acc::OTHER_INCOME_ITEMS.code())
}

/// Revaluations of an asset through `at`, by month: how the revaluation documents changed its
/// initial cost and accumulated depreciation. A revaluation document has an entry on the asset
/// against a revaluation account ([`is_revaluation_corr`]). All its entries on the asset count, so
/// the Dt 131 Ct 10x leg of a уцінка is included too.
fn revaluations(
    ctx: &dyn BoundedReads,
    org: &Id,
    card: &AssetCard,
    at: MomentBound,
) -> Result<std::collections::BTreeMap<Period, (Amount, Amount)>> {
    use std::collections::{BTreeMap, BTreeSet};
    let asset = card.id.to_string();
    let depreciation = card.class.depreciation_account.code();
    let mut entries = Vec::new();
    for account in [card.account.code(), depreciation] {
        // `on_asset` reads only the entries on the asset, so every entry below is one.
        for e in on_asset(ctx, org, account, card.id, (None, None))? {
            if at.includes(e.moment) {
                entries.push(e);
            }
        }
    }
    let on_side = |e: &StoredGlEntry, account: &str, debit: bool| {
        let (acc, sub) = if debit {
            (&e.entry.dr, &e.entry.dr_sub[0])
        } else {
            (&e.entry.cr, &e.entry.cr_sub[0])
        };
        acc == account && sub.as_deref() == Some(asset.as_str())
    };
    let mut recorders: BTreeSet<Id> = BTreeSet::new();
    for e in &entries {
        let account = card.account.code();
        let corr = if on_side(e, account, true) || on_side(e, depreciation, true) {
            Some(&e.entry.cr)
        } else if on_side(e, account, false) || on_side(e, depreciation, false) {
            Some(&e.entry.dr)
        } else {
            None
        };
        if corr.is_some_and(|c| is_revaluation_corr(c)) {
            recorders.insert(e.recorder_id);
        }
    }
    let mut out: BTreeMap<Period, (Amount, Amount)> = BTreeMap::new();
    let mut seen: BTreeSet<i64> = BTreeSet::new();
    for e in entries
        .iter()
        .filter(|e| recorders.contains(&e.recorder_id))
    {
        if !seen.insert(e.id) {
            continue;
        }
        let d = out.entry(Period::of(e.moment.date)).or_default();
        let a = e.entry.amount;
        if on_side(e, card.account.code(), true) {
            d.0 += a;
        }
        if on_side(e, card.account.code(), false) {
            d.0 -= a;
        }
        if on_side(e, depreciation, false) {
            d.1 += a;
        }
        if on_side(e, depreciation, true) {
            d.1 -= a;
        }
    }
    Ok(out)
}

/// The tax side of the opening balances (months, accumulated tax depreciation), the accounting
/// one and their date.
type Openings = (Option<(u32, Amount)>, Option<Opening>, Option<Date>);

/// The opening balances of an asset through `at` (the latest «Введення залишків»): for the tax
/// side, the months of depreciation they contain and the accumulated tax depreciation entered; for
/// the accounting side, the same months, the accumulated depreciation and output entered, and the
/// corrections made after them.
fn openings(
    ctx: &dyn BoundedReads,
    org: &Id,
    card: &AssetCard,
    commissioned_on: Date,
    at: MomentBound,
) -> Result<Openings> {
    let moves = tax_moves(ctx, org, card.id, Some(TaxOp::Opening), (None, Some(at)))?;
    let Some(m) = moves
        .into_iter()
        .filter(|m| m.sign > 0)
        .max_by_key(|m| m.moment)
    else {
        return Ok((None, None, None));
    };
    let months = opening_months(commissioned_on, m.moment.date);
    let tax = (months, m.row.amount(TaxRecord::F.amount.name())?);
    let through = MomentBound::Through(m.moment);
    let accumulated = state::balances(ctx, org, card, through)?.accumulated;
    let output = state::cumulative_output(ctx, org, card.id, through)?;
    Ok((
        Some(tax),
        Some(Opening {
            months,
            accumulated,
            output,
            corrections: corrections(ctx, org, card, m.moment, at)?,
        }),
        Some(m.moment.date),
    ))
}

/// The sum, credit − debit, of the entries on the accumulated depreciation of an asset after
/// `after` through `at`, except the depreciation of the closing step: these are the accountant's
/// corrections of past errors (НП(С)БО 6 п. 4).
fn corrections(
    ctx: &dyn BoundedReads,
    org: &Id,
    card: &AssetCard,
    after: Moment,
    at: MomentBound,
) -> Result<Amount> {
    let asset = card.id.to_string();
    let depreciation = card.class.depreciation_account.code();
    let mut out = Amount::ZERO;
    for e in on_asset(ctx, org, depreciation, card.id, (Some(after.date), None))? {
        if e.moment <= after || !at.includes(e.moment) || e.source == STEP_CODE {
            continue;
        }
        if e.entry.cr == depreciation && e.entry.cr_sub[0].as_deref() == Some(asset.as_str()) {
            out += e.entry.amount;
        }
        if e.entry.dr == depreciation && e.entry.dr_sub[0].as_deref() == Some(asset.as_str()) {
            out -= e.entry.amount;
        }
    }
    Ok(out)
}

/// Base points of the plans for `period` of an asset commissioned on `commissioned_on`, as seen
/// at `at` (the end of the period, or the moment of a disposal within it).
pub fn plan_bases(
    ctx: &dyn BoundedReads,
    org: &Id,
    card: &AssetCard,
    commissioned_on: Date,
    period: Period,
    at: MomentBound,
) -> Result<PlanBases> {
    let first = Period::of(commissioned_on).next();
    let improved: Vec<Period> = improvements(ctx, org, card.id, at)?
        .into_iter()
        .map(|d| Period::of(d).next())
        .collect();
    let revalued = revaluations(ctx, org, card, at)?;
    let (tax_opening, opening, opened_on) = openings(ctx, org, card, commissioned_on, at)?;
    // A provisional decision: the tax side of an asset put into use on the special conditions of
    // Дія Сіті follows the accounting one through them, and starts again from its carrying amount
    // in the first month of the general conditions.
    let special = special_side(ctx, org, card, commissioned_on, period)?;
    let latest = |tax: bool| -> Option<Period> {
        let revaluation_months = revalued.keys().copied().filter(|_| !tax);
        let return_months = special.returns.iter().copied().filter(|_| tax);
        revision_bases(card, tax)
            .into_iter()
            .chain(improved.iter().copied())
            .chain(revaluation_months)
            .chain(return_months)
            .filter(|p| *p > first && *p <= period)
            .max()
    };
    // НП(С)БО 7 п. 29 абз. 4, п. 4: the paused months are not depreciated and are not months of use
    let paused = state::paused_months(ctx, org, card.id, period, at)?;
    // saturate: a count of months of one asset never exceeds u32
    let paused_before = |p: Period| u32::try_from(paused.range(..p).count()).unwrap_or(u32::MAX);
    let used_before =
        |p: Period| months_used(commissioned_on, p.prev()).saturating_sub(paused_before(p));
    // In the month of the commissioning, its document sets the initial cost and improves nothing.
    let commissioning = if period == Period::of(commissioned_on) {
        state::usage(ctx, org, card.id, at)?.commissioned_by
    } else {
        None
    };
    let mut out = PlanBases {
        improvements: improvements_in(ctx, org, card, (period, commissioning), at)?,
        tax_opening,
        opening,
        tax_follows_accounting: special.follows_accounting,
        paused: paused.contains(&period),
        paused_before: paused_before(period),
        ..PlanBases::default()
    };
    // НП(С)БО 7 п. 26 пп. 2, 3: for an asset of the opening balances, the reducing-balance methods
    // take the actual carrying amount on 1 January of a reporting year that began after them
    // ([`crate::domain::accrual::monthly_amounts`]).
    // saturate: January of the year of a period that exists: the fallback is unreachable
    let january = Period::new(period.year(), 1).unwrap_or(period);
    if let Some(date) = opened_on
        && january.first_day() > date
        && january >= first
    {
        let b = state::balances(
            ctx,
            org,
            card,
            MomentBound::start_of_day(january.first_day()),
        )?;
        out.year_start = Some(YearStart {
            months_before: used_before(january),
            accumulated: b.accumulated,
            tax_accumulated: b.tax_accumulated,
        });
    }
    let (acc_base, tax_base) = (latest(false), latest(true));
    let measure = |p: Period| -> Result<(Balances, Qty, u32)> {
        let start = MomentBound::start_of_day(p.first_day());
        let b = state::balances(ctx, org, card, start)?;
        let output = state::cumulative_output(ctx, org, card.id, start)?;
        Ok((b, output, used_before(p)))
    };
    if let Some(p) = acc_base {
        let (b, output, months_before) = measure(p)?;
        // A revaluation in the base month counts as made at its start, so the month is depreciated
        // from the revalued carrying amount (П(С)БО 7 п. 16, 26).
        // saturate: a key without movements has a zero balance
        let (cost, accumulated) = revalued.get(&p).copied().unwrap_or_default();
        out.accounting = Some(Base {
            period: p,
            months_before,
            book_value: b.book_value() + cost - accumulated,
            accumulated: b.accumulated + accumulated,
            output,
        });
    }
    if let Some(p) = tax_base
        && correction_of(ctx, card, commissioned_on, p)?.is_some()
    {
        // Provisional: after a correction of the tax estimates of an old card, the plan's monthly
        // amount follows the lawful estimates from the month of the correction. Months closed
        // before it are not recalculated (as with the opening balances).
        let (b, output, months_before) = measure(p)?;
        out.tax_correction = Some(TaxCorrection {
            months: months_before,
            accumulated: b.tax_accumulated,
            output,
        });
    } else if let Some(p) = tax_base {
        let (b, output, months_before) = measure(p)?;
        out.tax = Some(Base {
            period: p,
            months_before,
            book_value: b.tax_book_value(),
            accumulated: b.tax_accumulated,
            // The tax production method takes the same output (ПКУ пп. 138.3.1 абз. 1).
            output,
        });
    }
    Ok(out)
}
