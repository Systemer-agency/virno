//! Natural loss norms for grain and petroleum products: the formulas of their acts applied to the
//! daily flows of the group's goods at the warehouse between the counts.
//!
//! **Grain** (наказ Мінагрополітики від 12.06.2019 № 316, Порядок розрахунку норм природних втрат
//! зерна, z0743-19, розд. II п. 3–4): for a term of storage up to three months the norm is X = (б −
//! m) × 0,011 × в + m, where б is the norm for three months of дод. 1 (by the crop and the place),
//! m is the norm of the mechanical losses and в is the days of storage of the batch. The norm is
//! rounded to 0,001 % («можлива різниця в 0,001 %») and applies to the quantity of the expense and
//! of the actual balance of the act of the cleaning (the count). The days of storage are the sum of
//! the daily balances of the days of the batch (the day of the receipt counts, the day of the count
//! does not) divided by the quantity received (with the balance before the period). The coefficient
//! and the longest term are norms ([`norms::GRAIN_DAILY`], [`norms::GRAIN_FORMULA_DAYS`]). A longer
//! term is not computed (the formulas for 3–12 months are not checked against the source
//! (unverified)): the norm then gives nothing and the row warns.
//!
//! **Petroleum products** (постанова КМУ від 05.08.2020 № 686, р. I п. 4, 7–8, р. II): the loss is
//! a percentage of the quantity of each receipt and issue operation, plus a percentage per day of
//! the actual daily balance for storage (every day of the period, the day of the count included),
//! each by the season of its day (autumn-winter from the month [`norms::PETROLEUM_WINTER_FROM`],
//! spring-summer from [`norms::PETROLEUM_SUMMER_FROM`]); the sum is taken to 0,001 of the unit. The
//! norms are limits applied only to an actual shortage (п. 7–8), which is exactly what the
//! write-off of a count does.
//!
//! The operations are those of [`super::is_issue`]: no transfers between the warehouses of the
//! enterprise, no surplus of a count and no write-offs of losses. The daily balances are the actual
//! ones (every movement of the warehouse, leaving out the document itself).

use std::collections::BTreeMap;

use chrono::Datelike;
use engine::ports::{LossBase, LossNorm};
use engine::prelude::*;
use engine::stock::register::StockRecord;
use engine::typed::{Kind, Ref, RegisterRecord};
use kernel::Exact;
use kernel::Percent;
use rust_decimal::prelude::ToPrimitive;

use super::NormCalc;
use crate::documents::inventory_count::InventoryCountTables;
use crate::model::catalogs::natural_loss_norm::{NaturalLossNormData, NaturalLossNormDataDraft};
use crate::model::norms::{self, GrainAct, PetroleumAct};

/// Explains why the norm gives nothing on a date without the parameters of its act: norms of
/// natural loss for grain and petroleum products did not exist then.
const NO_NORM: &str = "На дату інвентаризації норм природних втрат за цим актом не було (Порядок № 316 — з 06.08.2019, постанова КМУ № 686 — з 07.08.2020): уся нестача понад норму (ПЗ з ПДВ і рахунок 072)";

/// Figures of a grain or petroleum product norm for the table «Розрахунок природного убутку» (all
/// `None` for the other bases).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Figures {
    /// Petroleum products: the quantity received between the counts.
    pub receipt: Option<Qty>,
    /// Grain: the expense and the actual balance of the count.
    pub base: Option<Qty>,
    /// Grain: the days of storage «в».
    pub storage_days: Option<i64>,
    /// Petroleum products: the sum of the daily balances.
    pub storage_qty_days: Option<Qty>,
    /// Grain: the norm X, %.
    pub percent: Option<Percent>,
    /// Why the norm gives nothing (the row warns).
    pub note: Option<String>,
}

/// Whether the act with the norms of a base is in force on `date`. For the shop and warehouse bases
/// it always is, since наказ № 88 is in force. The program does not compute the acts of the USSR,
/// and between them and the new acts there were no norms.
pub fn act_in_force(ctx: &dyn engine::BoundedReads, base: LossBase, date: Date) -> Result<bool> {
    Ok(match base {
        LossBase::RetailTurnover | LossBase::WarehouseIssued => true,
        LossBase::Grain316 => match norms::GRAIN_ACT.on(ctx, date)? {
            GrainAct::Order316 => true,
            GrainAct::UssrMkhp23 | GrainAct::None => false,
        },
        LossBase::Petroleum686 => match norms::PETROLEUM_ACT.on(ctx, date)? {
            PetroleumAct::Kmu686 => true,
            PetroleumAct::UssrGossnab40 | PetroleumAct::None => false,
        },
    })
}

/// Flows of one norm's goods at the warehouse.
#[derive(Debug, Default)]
struct Flow {
    /// The balance before the period.
    opening: Qty,
    /// Per day of the period: the net change of the balance, the received and the issued by the
    /// operations of the warehouse.
    days: BTreeMap<Date, (Qty, Qty, Qty)>,
    /// The first day with a movement (it starts the period of a warehouse without an earlier
    /// count).
    first: Option<Date>,
}

/// Computes the grain and petroleum product norms in `calcs`: their figures and the allowed loss.
pub fn apply(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    count: &Document,
    warehouse: Ref<engine::kinds::Warehouse>,
    previous: Option<Date>,
    norms_in_effect: &[LossNorm],
    calcs: &mut [NormCalc],
) -> Result<()> {
    let wanted: Vec<usize> = calcs
        .iter()
        .enumerate()
        .filter(|(_, c)| matches!(c.norm.base, LossBase::Grain316 | LossBase::Petroleum686))
        .map(|(i, _)| i)
        .collect();
    if wanted.is_empty() {
        return Ok(());
    }
    // Collects the flows of every item of these norms, from the first movement through the day of
    // the count (the warehouse is the first dimension of `stock`, so these are the movements of its
    // key).
    let moves = ctx.movements_of_period(
        StockRecord::CODE,
        &doc.org,
        kernel::dates::OPEN_START,
        count.date,
        &DimFilter::new().dim(StockRecord::F.warehouse, &warehouse),
    )?;
    let period_start = previous.and_then(|p| p.succ_opt());
    let mut flows: BTreeMap<usize, Flow> = BTreeMap::new();
    let mut item_pos: BTreeMap<Ref<engine::kinds::Item>, Option<usize>> = BTreeMap::new();
    let mut operation: BTreeMap<Id, bool> = BTreeMap::new();
    for m in moves {
        if m.recorder_id == doc.id {
            continue;
        }
        let rec = StockRecord::from_reg_row(&m.row)?;
        let Some(item) = rec.item else { continue };
        let pos = match item_pos.get(&item) {
            Some(p) => *p,
            None => {
                let p = super::item_norm(ctx, norms_in_effect, &item.id())?;
                item_pos.insert(item, p);
                p
            }
        };
        let Some(p) = pos.filter(|p| wanted.contains(p)) else {
            continue;
        };
        let qty = rec.qty.abs();
        let signed = if m.sign < 0 { -qty } else { qty };
        let day = m.moment.date;
        let flow = flows.entry(p).or_default();
        if period_start.is_some_and(|s| day < s) {
            flow.opening += signed;
            continue;
        }
        // saturate: the first day of a flow is its first movement
        flow.first = Some(flow.first.map_or(day, |f| f.min(day)));
        let op = match operation.get(&m.recorder_id) {
            Some(o) => *o,
            None => {
                let o = match ctx.document_opt(&m.recorder_id)? {
                    Some(d) => super::is_issue(&d)?,
                    None => true,
                };
                operation.insert(m.recorder_id, o);
                o
            }
        };
        let e = flow
            .days
            .entry(day)
            .or_insert((Qty::ZERO, Qty::ZERO, Qty::ZERO));
        e.0 += signed;
        if op {
            if m.sign < 0 {
                e.2 += qty;
            } else {
                e.1 += qty;
            }
        }
    }
    let actual = actual_balances(ctx, count, norms_in_effect)?;
    for p in wanted {
        let Some(c) = calcs.get_mut(p) else { continue };
        // saturate: a norm without movements of its goods has an empty flow
        let flow = flows.remove(&p).unwrap_or_default();
        // saturate: without an earlier count and movements the period is the day of the count
        let start = period_start.or(flow.first).unwrap_or(count.date);
        let card = ctx
            .catalog_item_of(crate::model::catalogs::NaturalLossNorm::CODE, &c.norm.id)?
            .data_draft::<NaturalLossNormData>()
            .strict()?;
        match c.norm.base {
            LossBase::Grain316 => {
                // saturate: a group without goods in the count has no actual balance
                let base = c.issued + actual.get(&p).copied().unwrap_or(Qty::ZERO);
                grain(ctx, count.date, &card, &flow, start, base, c)?;
            }
            LossBase::Petroleum686 => petroleum(ctx, count.date, &card, &flow, start, c)?,
            LossBase::RetailTurnover | LossBase::WarehouseIssued => {}
        }
    }
    Ok(())
}

/// The actual balance of the count per norm (the goods of its group).
fn actual_balances(
    ctx: &dyn engine::BoundedReads,
    count: &Document,
    norms_in_effect: &[LossNorm],
) -> Result<BTreeMap<usize, Qty>> {
    let mut out = BTreeMap::new();
    for row in count.table_draft(InventoryCountTables::F.goods).strict()? {
        let (Some(item), Some(actual)) = (row.item, row.actual_qty) else {
            continue;
        };
        if let Some(p) = super::item_norm(ctx, norms_in_effect, &item.id())? {
            *out.entry(p).or_insert(Qty::ZERO) += actual;
        }
    }
    Ok(out)
}

/// The balance at the end of every day of `start..=last` (`opening` before `start`).
fn daily_balances(flow: &Flow, start: Date, last: Date) -> Vec<(Date, Qty)> {
    let mut out = Vec::new();
    let mut balance = flow.opening;
    let mut day = start;
    while day <= last {
        if let Some((net, _, _)) = flow.days.get(&day) {
            balance += *net;
        }
        out.push((day, balance));
        let Some(next) = day.succ_opt() else { break };
        day = next;
    }
    out
}

/// A percentage from a card (zero if blank).
fn pct(p: Option<Percent>) -> Percent {
    // saturate: a field required by the base kind; a blank one gives no loss
    p.unwrap_or_default()
}

/// The norm of grain (Порядок № 316, розд. II п. 3–4).
fn grain(
    ctx: &dyn engine::BoundedReads,
    on: Date,
    card: &NaturalLossNormDataDraft,
    flow: &Flow,
    start: Date,
    base: Qty,
    c: &mut NormCalc,
) -> Result<()> {
    // The days of the batch: the day of the receipt counts, the day of the count does not.
    let balances = match on.pred_opt() {
        Some(last) => daily_balances(flow, start, last),
        None => Vec::new(),
    };
    let sum: Exact = balances.iter().map(|(_, b)| Exact::from(*b)).sum();
    let received: Exact = Exact::from(flow.opening)
        + flow
            .days
            .values()
            .map(|(_, r, _)| Exact::from(*r))
            .sum::<Exact>();
    let days = sum
        .checked_div(received)
        // saturate: nothing received and no balance — no days of storage
        .unwrap_or(Exact::ZERO)
        .decimal()
        .round_dp_with_strategy(0, kernel::ROUNDING);
    let days_i = days
        .to_i64()
        .ok_or_else(|| Error::internal("термін зберігання партії не вміщується в число діб"))?;
    c.figures.base = Some(base);
    c.figures.storage_days = Some(days_i);
    // The formula is a parameter of Порядок № 316 (from 06.08.2019). Before that date the norm
    // gives nothing and the whole shortage is above the norm, as for the acts of the USSR (the act
    // itself is checked first, `act_in_force`).
    let (Some(limit), Some(k)) = (
        norms::GRAIN_FORMULA_DAYS.on(ctx, on)?,
        norms::GRAIN_DAILY.on(ctx, on)?,
    ) else {
        c.figures.note = Some(NO_NORM.to_string());
        c.allowed = Qty::ZERO;
        return Ok(());
    };
    if days_i > i64::from(limit) {
        c.figures.note = Some(format!(
            "Термін зберігання партії — {days_i} діб, понад {limit}: норму природних втрат зерна за Порядком № 316 для такого терміну програма не розраховує — нестача понад норму (ПЗ з ПДВ і рахунок 072); природний убуток за нормою, розрахованою комісією, спишіть окремим документом"
        ));
        c.allowed = Qty::ZERO;
        return Ok(());
    }
    let b = pct(card.base_percent_3m).value();
    let m = pct(card.mechanical_percent).value();
    let k = k.exact().decimal();
    // X = (б − m) × 0,011 × в + m, to 0,001 %
    let x = Percent::new(((b - m) * k * days + m).round_dp_with_strategy(3, kernel::ROUNDING));
    c.figures.percent = Some(x);
    // Base × X / 100, to 0,001 of the unit.
    c.allowed = (Exact::from(base) * x).to_qty().max_of(Qty::ZERO);
    Ok(())
}

/// The norm of petroleum products (постанова КМУ № 686).
fn petroleum(
    ctx: &dyn engine::BoundedReads,
    on: Date,
    card: &NaturalLossNormDataDraft,
    flow: &Flow,
    start: Date,
    c: &mut NormCalc,
) -> Result<()> {
    // The seasons are parameters of постанова КМУ № 686 (from 07.08.2020): before that date the
    // norm gives nothing (the act itself is checked first, `act_in_force`).
    let (Some(winter_from), Some(summer_from)) = (
        norms::PETROLEUM_WINTER_FROM.on(ctx, on)?,
        norms::PETROLEUM_SUMMER_FROM.on(ctx, on)?,
    ) else {
        c.figures.note = Some(NO_NORM.to_string());
        c.allowed = Qty::ZERO;
        return Ok(());
    };
    let winter = |d: Date| d.month() >= winter_from || d.month() < summer_from;
    let mut loss = Exact::ZERO;
    let mut received = Qty::ZERO;
    for (day, (_, r, i)) in &flow.days {
        let (rp, ip) = if winter(*day) {
            (
                pct(card.receipt_percent_winter),
                pct(card.issue_percent_winter),
            )
        } else {
            (
                pct(card.receipt_percent_summer),
                pct(card.issue_percent_summer),
            )
        };
        received += *r;
        loss += Exact::from(*r) * rp + Exact::from(*i) * ip;
    }
    // Storage: every day of the period, including the day of the count.
    let mut qty_days = Qty::ZERO;
    for (day, balance) in daily_balances(flow, start, on) {
        let sp = if winter(day) {
            pct(card.storage_percent_winter)
        } else {
            pct(card.storage_percent_summer)
        };
        let b = balance.max_of(Qty::ZERO);
        qty_days += b;
        loss += Exact::from(b) * sp;
    }
    c.figures.receipt = Some(received);
    c.figures.storage_qty_days = Some(qty_days);
    c.allowed = loss.to_qty().max_of(Qty::ZERO);
    Ok(())
}
