//! `assets.depreciationSchedule.get`: the planned monthly depreciation of an asset over its useful
//! life, in accounting and tax terms. For an asset of the opening balances, the plan goes on after
//! the useful life while it still has an amount. The months already depreciated show what was
//! accrued (what the ledger and `assets.tax_depreciation` hold). The rest is projected from the
//! carrying amount reached, by the estimates in effect, so a change of the estimates applies
//! prospectively (НП(С)БО 6 п. 6–8). An asset not commissioned yet gets a plan on its capital
//! investments, starting from the next month.

use engine::prelude::*;
use schemars::JsonSchema;
use serde::Serialize;

use super::plan_bases::{first_unaccrued_period, plan_bases};
use super::{card_org, load_card, state};
use crate::documents::OPENING;
use crate::domain::accrual::monthly_amounts;
use crate::domain::method::Method;
use crate::model::AssetCard;
use crate::model::policy::AssetsPolicy;
use crate::registers::{TaxOp, TaxRecord};

/// The schedule of an asset (`assets.depreciationSchedule.get`).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "AssetsSchedule")]
pub struct Schedule {
    pub asset: Id,
    #[serde(rename = "asset$")]
    pub asset_name: String,
    /// `true` if this is the plan of an asset not commissioned yet (on its capital investments).
    pub planned: bool,
    /// Accounting depreciation method (the codes of the field `method` of the card).
    #[schemars(extend("enum" = <Method as engine::codes::CodeEnum>::CODES))]
    pub method: &'static str,
    #[serde(rename = "method$")]
    pub method_label: &'static str,
    /// Tax depreciation method (ПКУ пп. 138.3.1: the production method applies to depreciation that
    /// starts on 23.05.2020 or later).
    #[schemars(extend("enum" = <Method as engine::codes::CodeEnum>::CODES))]
    pub tax_method: &'static str,
    #[serde(rename = "taxMethod$")]
    pub tax_method_label: &'static str,
    /// Initial cost the schedule starts from (capital investments for a plan).
    pub cost: Amount,
    pub tax_cost: Amount,
    /// Why the accounting columns are absent (the production method, a low-value asset).
    pub note: Option<&'static str>,
    pub rows: Vec<ScheduleRow>,
}

/// One month of the schedule. The accounting columns are absent for the production method and
/// a low-value asset (no time schedule in accounting).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "AssetsScheduleRow")]
pub struct ScheduleRow {
    pub period: Period,
    /// Month of the useful life (1-based).
    pub month: u32,
    /// Whether the month is already depreciated (absent in a plan of an asset not commissioned).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accrued: Option<bool>,
    pub tax: Amount,
    pub tax_accumulated: Amount,
    pub tax_book_value: Amount,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accounting: Option<Amount>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accounting_accumulated: Option<Amount>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub book_value: Option<Amount>,
}

/// The planned monthly depreciation over the useful life (`assets.depreciationSchedule.get`). It is
/// an interactive read of the history of one asset, not of the books: the card, the movements of
/// the asset by its key, the balances of its accounts by the first subconto and the entries of the
/// asset by the subconto index.
pub fn schedule(
    read: &dyn engine::InteractiveReads,
    asset: &Id,
    date: Option<Date>,
) -> Result<Schedule> {
    let card = load_card(read, asset)?;
    let org = card_org(&card)?;
    if card.fully_one_off() {
        return Err(Error::business(format!(
            "Для {} графік амортизації не складається: вартість амортизується при введенні в експлуатацію (100 % або 50 %) і при вибутті",
            card.title()
        )));
    }
    // The cost of natural resources is not an object of depreciation (НП(С)БО 7 п. 22).
    if crate::model::groups::not_depreciated(card.account.code()) {
        return Err(Error::business(format!(
            "Для {} графік амортизації не складається: вартість природних ресурсів (субрахунок 114) не амортизується (НП(С)БО 7 «Основні засоби», п. 22)",
            card.title()
        )));
    }
    let date = date.unwrap_or_else(|| read.today());
    let at = MomentBound::end_of_day(date);
    let usage = state::usage(read, &org, card.id, at)?;
    let b = state::balances(read, &org, &card, at)?;
    if let Some((on, _)) = usage.held_for_sale {
        return Err(Error::business(format!(
            "{} з {} утримується для продажу; амортизація таких об'єктів не нараховується (НП(С)БО 27)",
            card.title(),
            kernel::format_date_ua(on)
        )));
    }
    if let (false, Some((on, _))) = (usage.in_use, usage.disposed) {
        return Err(Error::business(format!(
            "{} вибув {}; графік амортизації складається лише для об'єктів в експлуатації",
            card.title(),
            kernel::format_date_ua(on)
        )));
    }
    let basis = AssetsPolicy::for_org(read, &org, date)?.year_basis;
    // The production method and a low-value asset have no time schedule in accounting.
    let production = card.method == Method::Production || card.accounting_one_off();
    let commissioned = usage.commissioned_on.filter(|_| usage.in_use);
    let Some(commissioned_on) = commissioned else {
        // Not commissioned yet: a plan from the next month on the capital investments.
        let start = Period::of(date).next();
        let cost = b.capital;
        if !cost.is_positive() {
            return Err(Error::business(format!(
                "Для {} немає вартості, з якої можна скласти графік амортизації",
                card.title()
            )));
        }
        let acc_plan = card.accounting_plan(cost).with_year_basis(basis, start);
        let tax_plan = card.tax_plan(cost).with_year_basis(basis, start);
        let months = card.life.max(card.tax_life).get();
        let mut rows = Vec::new();
        let (mut acc_prev, mut tax_prev) = (Amount::ZERO, Amount::ZERO);
        for k in 1..=months {
            let tax_c = if card.tax_one_off() {
                Amount::ZERO
            } else {
                tax_plan.planned_after_months(k)
            };
            let mut row = ScheduleRow {
                // saturate: a schedule of a useful life beyond i32 months does not exist: the bound is unreachable
                period: start.add_months(i32::try_from(k).unwrap_or(i32::MAX) - 1),
                month: k,
                accrued: None,
                tax: tax_c - tax_prev,
                tax_accumulated: tax_c,
                tax_book_value: cost - tax_c,
                accounting: None,
                accounting_accumulated: None,
                book_value: None,
            };
            if !production {
                let acc_c = acc_plan.planned_after_months(k);
                row.accounting = Some(acc_c - acc_prev);
                row.accounting_accumulated = Some(acc_c);
                row.book_value = Some(cost - acc_c);
                acc_prev = acc_c;
            }
            tax_prev = tax_c;
            rows.push(row);
        }
        return Ok(schedule_of(
            &card,
            Made::Planned,
            cost,
            cost,
            production,
            rows,
        ));
    };
    if !b.cost.is_positive() {
        return Err(Error::business(format!(
            "Для {} немає вартості, з якої можна скласти графік амортизації",
            card.title()
        )));
    }
    let start = Period::of(commissioned_on).next();
    // The months already depreciated (before the first month without accruals) show what was
    // accrued. The rest is projected by the estimates in effect from the carrying amount reached (a
    // change of the estimates applies prospectively, НП(С)БО 6 п. 6–8).
    let accrued = first_unaccrued_period(read, &org, &card)?.map(|(p, _)| p);
    // saturate: nothing accrued yet: the schedule starts at the start of the use
    let accrued_until = accrued.unwrap_or(start);
    let actual = actual_accruals(read, &org, &card)?;
    let latest = card.for_period(Period::of(date).max(accrued_until));
    let months = latest
        .life
        .max(latest.tax_life)
        .get()
        // saturate: a count before the start of the use is no months of use
        .max(u32::try_from(start.months_until(accrued_until)).unwrap_or(0));
    let mut rows = Vec::new();
    let now = state::far_future();
    let mut before = match accrued {
        Some(p) => state::balances(read, &org, &card, MomentBound::start_of_day(p.first_day()))?,
        None => b,
    };
    let output = state::cumulative_output(read, &org, card.id, now)?;
    // If the opening balances entered less than planned, the plan goes on after the useful life
    // with the same monthly amount until the asset is depreciated; the schedule shows those months
    // too, as long as they have an amount.
    let limit = months.saturating_add(latest.life.max(latest.tax_life).get());
    // This holds the projected accumulated depreciation on 1 January of a projected year, the base
    // of the reducing-balance methods for an asset of the opening balances (НП(С)БО 7 п. 26 пп. 2,
    // 3), because the ledger does not have the projected months yet.
    let mut january: Option<(Period, Amount, Amount)> = None;
    for k in 1..=limit {
        // saturate: a schedule of a useful life beyond i32 months does not exist: the bound is unreachable
        let period = start.add_months(i32::try_from(k).unwrap_or(i32::MAX) - 1);
        let (accounting, tax, acc_total, tax_total, cost, tax_cost, accrued) =
            if period < accrued_until {
                let a = actual.at(period);
                (
                    a.accounting,
                    a.tax,
                    a.accumulated,
                    a.tax_accumulated,
                    a.cost,
                    a.tax_cost,
                    true,
                )
            } else {
                if period.month() == 1 {
                    january = Some((period, before.accumulated, before.tax_accumulated));
                }
                let mut bases = plan_bases(read, &org, &card, commissioned_on, period, now)?;
                if let (Some(y), Some((jan, acc, tax))) = (bases.year_start.as_mut(), january)
                    && jan.year() == period.year()
                {
                    y.accumulated = acc;
                    y.tax_accumulated = tax;
                }
                let (_, acc, tax) = monthly_amounts(
                    &card,
                    commissioned_on,
                    period,
                    &before,
                    output,
                    basis,
                    &bases,
                );
                if k > months && acc.is_zero() && tax.is_zero() {
                    break;
                }
                before.accumulated += acc;
                before.tax_accumulated += tax;
                (
                    acc,
                    tax,
                    before.accumulated,
                    before.tax_accumulated,
                    before.cost,
                    before.tax_cost,
                    false,
                )
            };
        let mut row = ScheduleRow {
            period,
            month: k,
            accrued: Some(accrued),
            tax,
            tax_accumulated: tax_total,
            tax_book_value: tax_cost - tax_total,
            accounting: None,
            accounting_accumulated: None,
            book_value: None,
        };
        if !production {
            row.accounting = Some(accounting);
            row.accounting_accumulated = Some(acc_total);
            row.book_value = Some(cost - acc_total);
        }
        rows.push(row);
    }
    Ok(schedule_of(
        &latest,
        Made::Actual,
        b.cost,
        b.tax_cost,
        production,
        rows,
    ))
}

/// Whether the schedule is planned from the card or built from the accruals made.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Made {
    Planned,
    Actual,
}

fn schedule_of(
    card: &AssetCard,
    made: Made,
    cost: Amount,
    tax_cost: Amount,
    production: bool,
    rows: Vec<ScheduleRow>,
) -> Schedule {
    Schedule {
        asset: card.id.id(),
        asset_name: card.name.clone(),
        planned: made == Made::Planned,
        method: card.method.code(),
        method_label: card.method.label(),
        tax_method: card.tax_method.code(),
        tax_method_label: card.tax_method.label(),
        cost,
        tax_cost,
        note: match (production, card.tax_method == Method::Production) {
            (true, true) => Some(
                "Амортизація виробничим методом (бухгалтерська й податкова) залежить від фактичного виробітку і в графік не включається",
            ),
            (true, false) => Some(
                "Бухгалтерська амортизація виробничим методом залежить від фактичного виробітку і в графік не включається",
            ),
            (false, true) => Some(
                "Податкова амортизація виробничим методом залежить від фактичного виробітку і в графік не включається",
            ),
            (false, false) => None,
        },
        rows,
    }
}

/// Accrued depreciation of an asset by months: what the ledger and the tax register hold.
#[derive(Debug, Default)]
struct Actual {
    /// (period, accrual of the month, change of the accumulated amount) — accounting.
    accounting: Vec<(Period, Amount, Amount)>,
    tax: Vec<(Period, Amount, Amount)>,
    /// (period, change of the initial cost) — accounting and tax.
    cost: Vec<(Period, Amount)>,
    tax_cost: Vec<(Period, Amount)>,
}

/// Values of one month of [`Actual`].
struct ActualMonth {
    accounting: Amount,
    tax: Amount,
    accumulated: Amount,
    tax_accumulated: Amount,
    cost: Amount,
    tax_cost: Amount,
}

impl Actual {
    fn at(&self, p: Period) -> ActualMonth {
        let month = |v: &[(Period, Amount, Amount)]| -> (Amount, Amount) {
            let accrual = v.iter().filter(|e| e.0 == p).map(|e| e.1).sum();
            let total = v.iter().filter(|e| e.0 <= p).map(|e| e.2).sum();
            (accrual, total)
        };
        let upto = |v: &[(Period, Amount)]| v.iter().filter(|e| e.0 <= p).map(|e| e.1).sum();
        let (accounting, accumulated) = month(&self.accounting);
        let (tax, tax_accumulated) = month(&self.tax);
        ActualMonth {
            accounting,
            tax,
            accumulated,
            tax_accumulated,
            cost: upto(&self.cost),
            tax_cost: upto(&self.tax_cost),
        }
    }
}

fn actual_accruals(ctx: &dyn BoundedReads, org: &Id, card: &AssetCard) -> Result<Actual> {
    let asset = card.id.to_string();
    let mut out = Actual::default();
    // The entries of this object only: the first subconto of both accounts is the object, a bounded
    // read of its key (the index of the subconto).
    let side =
        |account: &str| ctx.key_entries(org, &SubcontoKey::new(account, card.id.id()), None, None);
    let depreciation = card.class.depreciation_account.code().to_string();
    for e in side(&depreciation)? {
        let p = Period::of(e.moment.date);
        let a = e.entry.amount;
        if e.entry.cr == depreciation && e.entry.cr_sub[0].as_deref() == Some(asset.as_str()) {
            let opening = ctx
                .document_opt(&e.recorder_id)?
                .is_some_and(|d| d.doc_type == OPENING);
            out.accounting
                .push((p, if opening { Amount::ZERO } else { a }, a));
        } else if e.entry.dr == depreciation && e.entry.dr_sub[0].as_deref() == Some(asset.as_str())
        {
            out.accounting.push((p, Amount::ZERO, -a));
        }
    }
    for e in side(card.account.code())? {
        let p = Period::of(e.moment.date);
        let account = card.account.code();
        if e.entry.dr == account && e.entry.dr_sub[0].as_deref() == Some(asset.as_str()) {
            out.cost.push((p, e.entry.amount));
        } else if e.entry.cr == account && e.entry.cr_sub[0].as_deref() == Some(asset.as_str()) {
            out.cost.push((p, -e.entry.amount));
        }
    }
    let f = TaxRecord::F;
    for m in ctx.key_movements(TaxRecord::CODE, org, &RegKey::of(card.id.id()), None, None)? {
        let p = Period::of(m.moment.date);
        let sign = |a: Amount| if m.sign < 0 { -a } else { a };
        let amount = sign(m.row.amount(f.amount.name())?);
        let accrual = match TaxRecord::of(&m)?.operation {
            TaxOp::Accrual | TaxOp::Commissioning => true,
            TaxOp::Opening
            | TaxOp::Disposal
            | TaxOp::HeldForSale
            | TaxOp::Improvement
            | TaxOp::AcquisitionTax => false,
        };
        out.tax
            .push((p, if accrual { amount } else { Amount::ZERO }, amount));
        out.tax_cost.push((p, sign(m.row.amount(f.cost.name())?)));
    }
    Ok(out)
}
