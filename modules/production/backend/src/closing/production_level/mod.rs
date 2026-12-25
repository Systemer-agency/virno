//! Steps `production.level_1` … `production.level_5` (orders 34–38). For every division of the
//! level:
//!
//! * **A**: direct costs on 23 without a product are allocated to the month's products by the
//!   direct base of the division (Дт 23 [article, division, product] Кт 23 [article, division, —]),
//!   keeping the article;
//! * **B**: the division's overhead (91) is allocated: variable in full, fixed within the normal
//!   capacity, the rest to the cost of sales (НП(С)БО 16 п. 16; Дт 23
//!   [ЗВВ змінні / постійні, division, product] Кт 91, Дт 901 (903) Кт 91);
//! * **C**: the WIP is valued by the method of the division (МР 373 п. 578), the actual cost of the
//!   output is `Pool − WIP` by articles, and the output received at the planned cost is corrected
//!   to it: Дт 26 / 25 Кт 23 (a negative correction is a red storno). The batches of the output
//!   documents are corrected in `stock` at their moments, so that the costing recalculates the cost
//!   of sales (Дт 901 Кт 26) and the issues of semi-finished products to the next stage (НП(С)БО 9
//!   п. 21; МР 2 п. 2.20). Services go to Дт 903; the services of an auxiliary division go to their
//!   consumers at the actual cost (step C-aux).
//!
//! Every level is a separate step. The calculators run after each step, so the corrected cost of
//! the semi-finished products of level L reaches the divisions of level L + 1 before they are
//! closed.

mod actual_cost;
mod defects;
mod division;
mod overhead;
mod rows23;

use engine::acc;
use std::collections::{BTreeMap, BTreeSet};

use engine::prelude::*;
use engine::typed::RegisterRecord;

use self::division::Division;
use super::{Articles, level_code, level_codes_from};
use crate::domain::calc::Sub;
use crate::model::articles::Attrs;
use crate::queries::month_data::MonthData;
use crate::registers::{self, IssueRecord, ReleaseKind};

/// The step of one closing level.
pub struct LevelStep {
    pub level: u8,
}

impl ClosingStep for LevelStep {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        level_code(self.level)
    }

    fn label(&self) -> &str {
        match self.level {
            1 => "Виробництво: закриття підрозділів рівня 1",
            2 => "Виробництво: закриття підрозділів рівня 2",
            3 => "Виробництво: закриття підрозділів рівня 3",
            4 => "Виробництво: закриття підрозділів рівня 4",
            _ => "Виробництво: закриття підрозділів рівня 5",
        }
    }

    fn order(&self) -> u32 {
        33 + u32::from(self.level)
    }

    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }

    fn posts_to(&self) -> &[&str] {
        const {
            &[
                acc::PRODUCTION.code(),
                acc::PRODUCTION_DEFECTS.code(),
                acc::SEMI_FINISHED_PRODUCTS.code(),
                acc::FINISHED_GOODS.code(),
                acc::AGRICULTURAL_PRODUCTS.code(),
                acc::OVERHEADS.code(),
                acc::ADMINISTRATIVE_EXPENSES.code(),
                acc::SELLING_EXPENSES.code(),
                acc::COST_OF_FINISHED_GOODS_SOLD.code(),
                acc::COST_OF_SERVICES.code(),
            ]
        }
    }

    /// The output at the actual cost, the calculation of the cost, the overhead and the capacity
    /// of the divisions (the closing document declares them, `ClosingStep::registers`).
    fn registers(&self) -> &[&str] {
        &[
            engine::stock::STOCK,
            registers::CALC,
            registers::OVERHEAD_CALC,
            registers::CAPACITY,
        ]
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        // The month's data as the step finds it, read once for the checks below and every first
        // pass (each read sums 23, 91 and 24 from the start of the books). Only the second pass of
        // a trial reads the data again, inside the trial, with the provisional movements and the
        // revalued issues. Outside a trial no provisional row exists, so excluding their source
        // changes nothing here.
        let data = self.month_data(&cx.read(), org, period)?;
        // A defect of finished goods found in the warehouse (Дт 24 Кт 26 at the cost of the stock)
        // whose batch this step corrects is revalued by the costing only after the step, so 24
        // cannot be written off from the current balance (step 33 leaves such pairs to the level
        // step).
        let warehouse_defect = warehouse_defect_act(&data, self.level)?;
        // A division that consumes its own semi-finished product (`self_consumption`): the
        // corrections of the semi-finished batches written by this step make the costing revalue
        // the issues of the semi-finished product into the same division only after the step, when
        // the consumer products are already closed (23 ≠ WIP at step 39). So the step makes a trial
        // pass (`StepCtx::provisional`): it writes its first result as a provisional source, lets
        // the costing revalue the issues, closes the level again with the revalued issues, and
        // rolls the trial back, so that nothing of it stays. The orchestrator writes the outcome of
        // the second pass (`engine.step_writes_outcome`). The corrections of the semi-finished
        // product do not depend on its consumers, so the second pass is final.
        let self_consuming = self_consuming_output(&cx.read(), &data, self.level)?;
        let Some(rec) = self_consuming.or(warehouse_defect) else {
            return Ok(self
                .pass(&cx.read(), &data, org, period, &Within::new(), None)?
                .0);
        };
        // The same provisional pass revalues a defect taken from the warehouse, and the second pass
        // writes its 24 off. Above the norms it goes to the cost of sales. Within the norms it is a
        // loss of production of the month (Інструкція № 291, рахунок 24; НП(С)БО 16 п. 11, 14): Дт
        // 23 [Втрати від браку] joins the pool of the product before step C, and so the actual cost
        // of the month's output. When the defect was taken from a batch this step corrects, its
        // valuation depends on that correction. With the loss `N` in the pool, the batch costs
        // `A = Pool + N` and the defect is `N = c + s × A` (`s` is the share of the batch in the
        // defect), so the fixed point is `A = (Pool + c) / (1 − s)`
        // (`Pool × q_out / (q_out − q_def)` for a defect wholly from the batch). The step finds it
        // by the secant method on the cents: it assumes `N`, closes the level with it, lets the
        // costing revalue the act and reads the balance of 24, repeating until the assumed loss
        // equals the written-off one. A defect from a batch of an earlier month settles in the
        // second round.
        let mut assumed = Within::new();
        let mut previous: Option<(Within, Within)> = None;
        for round in 0..=WITHIN_ROUNDS {
            let last = round == WITHIN_ROUNDS;
            // Every round starts from the state before the trial, because the trial is rolled back.
            let (first, _) = self.pass(&cx.read(), &data, org, period, &assumed, None)?;
            if first.has_errors() {
                return Ok(first);
            }
            let (second, computed) = cx.provisional(|c| {
                c.replace_movements(&rec, PROVISIONAL, first.movements)?;
                let read = c.read();
                let revalued = self.month_data(&read, org, period)?;
                self.pass(&read, &revalued, org, period, &assumed, Some(last))
            })?;
            if second.has_errors() || warehouse_defect.is_none() || computed == assumed || last {
                return Ok(second);
            }
            let tried = (assumed, computed);
            assumed = next_within(&tried, previous.as_ref());
            previous = Some(tried);
        }
        unreachable!("the last round returns")
    }
}

/// Losses from the defects found in the warehouse within the norms, by (division, product),
/// written off to 23 of the product (see [`LevelStep::run`]).
type Within = BTreeMap<(Sub, Sub), Amount>;

/// The number of rounds of the search for the within-norm loss of a defect taken from a batch of
/// the month. The secant method settles in two or three; the rest guard against an oscillation on a
/// cent.
const WITHIN_ROUNDS: usize = 8;

/// Returns the next assumed within-norm losses: a secant step on `g(N) = f(N) − N` for every pair,
/// where `f` gives the loss written off with `N` in the pool; the first step is `f(0)`.
fn next_within(last: &(Within, Within), previous: Option<&(Within, Within)>) -> Within {
    let (a1, f1) = last;
    let mut keys: BTreeSet<(Sub, Sub)> = a1.keys().cloned().collect();
    keys.extend(f1.keys().cloned());
    // saturate: a key without movements has a zero balance
    let get = |m: &Within, k: &(Sub, Sub)| m.get(k).copied().unwrap_or(Amount::ZERO);
    let mut next = Within::new();
    for k in keys {
        let (x1, y1) = (get(a1, &k), get(f1, &k));
        let mut guess = y1;
        if let Some((a0, f0)) = previous {
            let (x0, y0) = (get(a0, &k), get(f0, &k));
            let (g0, g1) = ((y0 - x0).decimal(), (y1 - x1).decimal());
            if g1 != g0 && x1 != x0 {
                let step = g1 * (x1 - x0).decimal() / (g1 - g0);
                // An intermediate guess of the search, to the kopeck (the loss written off is f(N),
                // computed from it).
                guess = kernel::Rounding::Kopeck.round(kernel::Exact::new(x1.decimal() - step));
            }
        }
        if !guess.is_zero() {
            next.insert(k, guess);
        }
    }
    next
}

/// Finds a defect act of the month that took finished goods from the warehouse and whose balance of
/// 24 this level writes off ([`MonthData::defect_level`]), to serve as a recorder for the
/// provisional movements of the trial pass.
fn warehouse_defect_act(data: &MonthData, level: u8) -> Result<Option<Recorder>> {
    for (key, acts) in &data.defect_acts {
        if !data.defects_from_warehouse(key) || data.defect_level(key)? != level {
            continue;
        }
        if let Some(a) = acts.iter().find(|a| a.from_warehouse) {
            return Ok(Some(a.recorder));
        }
    }
    Ok(None)
}

/// Source of the provisional movements of the trial pass of a level step (see
/// [`LevelStep::run`]): they live only inside `StepCtx::provisional`.
const PROVISIONAL: &str = "production_level_provisional";

/// Finds the output document of a semi-finished product of the month that its producing division
/// also consumes, for a division of `level`, to serve as a recorder for the provisional movements
/// of the trial pass.
fn self_consuming_output(
    read: &ReadCtx<'_>,
    data: &MonthData,
    level: u8,
) -> Result<Option<Recorder>> {
    let (org, period) = (data.org, data.period);
    let divisions = data.divisions_of_level(level);
    let semis: Vec<&crate::queries::month_data::OutputRec> = data
        .outputs
        .iter()
        .filter(|o| o.kind == ReleaseKind::Semi && divisions.contains(&o.division))
        .collect();
    if semis.is_empty() {
        return Ok(None);
    }
    for m in read.movements(
        &MovementQuery::new(IssueRecord::CODE, org)
            .after(MomentBound::start_of_day(period.first_day()))
            .through(MomentBound::end_of_day(period.last_day())),
    )? {
        let i = IssueRecord::from_reg_row(&m.row)?;
        let consumer = data.division(&i.division.map(|d| d.to_string()));
        let item = i.item.map(|x| x.to_string());
        if let Some(o) = semis
            .iter()
            .find(|o| Some(&o.item) == item.as_ref() && o.division == consumer)
        {
            return Ok(Some(o.recorder));
        }
    }
    Ok(None)
}

impl LevelStep {
    /// The month's data for this level, excluding the movements of this level and the later ones
    /// and the provisional movements of a trial pass.
    fn month_data(&self, read: &ReadCtx<'_>, org: &Id, period: Period) -> Result<MonthData> {
        let mut exclude = level_codes_from(self.level);
        exclude.push(PROVISIONAL);
        MonthData::load(read, org, period, &exclude)
    }

    /// Runs one pass of the step over `data` ([`LevelStep::month_data`] of the state it reads):
    /// steps A, B, C for every division of the level, with the `assumed` within-norm losses of the
    /// warehouse defects in the pools of their products. With `warehouse_defects` (`Some(force)`)
    /// it also writes off 24 for those defects. Returns the outcome and the within-norm losses
    /// written off to 23 of a division of the level; with `force`, the assumed losses are written
    /// off and the cents of the difference go to the cost of sales.
    fn pass(
        &self,
        read: &ReadCtx<'_>,
        data: &MonthData,
        org: &Id,
        period: Period,
        assumed: &Within,
        warehouse_defects: Option<bool>,
    ) -> Result<(StepOutcome, Within)> {
        if !engine::closing::applicability::module_runs(read, crate::model::MODULE, org, period)? {
            return Ok((StepOutcome::skipped(), Within::new()));
        }
        let divisions = data.divisions_of_level(self.level);
        if divisions.is_empty() {
            return Ok((StepOutcome::skipped(), Within::new()));
        }
        let articles = Articles::load(read)?;
        let mut out = StepOutcome::default();
        let mut attrs = Attrs::new(read);
        for d in &divisions {
            let s = data.settings(d)?;
            let mut div = Division::new(data, d, &s);
            for ((dd, p), n) in assumed {
                if dd == d {
                    div.move23(p, &Some(articles.defects.to_string()), *n, true);
                }
            }
            div.above_norm_to_sales(read, &mut out)?;
            div.run(read, &articles, &mut attrs, &mut out)?;
        }
        let mut written = Within::new();
        if let Some(force) = warehouse_defects {
            written =
                self.close_warehouse_defects(read, data, &articles, assumed, force, &mut out)?;
        }
        // Кт 23 by the balance rows as read: the default division stood in only for the key
        out.movements.gl = rows23::credit23_by_rows(data, std::mem::take(&mut out.movements.gl))?;
        if out.movements.gl.is_empty()
            && out.movements.regs.is_empty()
            && out.diagnostics.is_empty()
        {
            out.skipped = true;
        }
        Ok((out, written))
    }
}
