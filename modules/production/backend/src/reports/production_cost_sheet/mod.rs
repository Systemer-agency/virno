//! «Калькуляція фактичної собівартості продукції» (`production.cost_sheet`): for every division and
//! product of a month, the cost articles with the WIP at the start, the costs of the month, the
//! reductions (defects, waste, by-products), the WIP at the end and the actual cost of the output.
//! The product line shows the quantity, the actual and the planned unit cost and the deviation
//! (НП(С)БО 9 п. 21: the normative cost is corrected to the actual one; МР 373 п. 305: the costing
//! articles).
//!
//! Everything comes from the ledger: `actual = planned credits + corrections of the closing`,
//! `reductions = credits − planned − corrections`, `WIP end = start + costs − credits`. Before the
//! month is closed, the actual cost equals the planned one.
//!
//! The closing moves a division's direct costs without a product (wages of workers who work on
//! several products) to the products (Дт 23 «продукт» Кт 23 «без продукту», НП(С)БО 16 п. 11: a
//! direct cost that cannot be attributed directly is allocated on an allocation base). That
//! transfer has its own column «Розподілено на продукти» (`−` on the line without a product, `+` on
//! the products). It is neither a cost of the products nor a reduction of the line without a
//! product: a division's costs are the costs it bore, counted once.

/// Print forms of the report.
pub mod print {
    pub mod cost_calculation;
}

use std::collections::{BTreeMap, BTreeSet};

use ::print::format;
use engine::prelude::*;
use engine::report::ColumnKey;
use engine::typed::{FieldSet, ReportParams};
use kernel::Exact;
use serde::Serialize;

use super::{DivisionProductFilter, MonthParams, card, matches, name_of, read_params};
use crate::domain::calc::Sub;
use crate::model::SECTION;
use crate::queries::month_data::MonthData;
use crate::registers::CalcRecord;
use engine::acc;

pub const COST_SHEET: &str = "production.cost_sheet";

pub(crate) static NAME: ColumnKey<String> = ColumnKey::flow("name");
pub(crate) static OPEN_WIP: ColumnKey<Amount> = ColumnKey::flow("openWip");
pub(crate) static COSTS: ColumnKey<Amount> = ColumnKey::flow("costs");
pub(crate) static ALLOCATED: ColumnKey<Amount> = ColumnKey::flow("allocated");
pub(crate) static REDUCTIONS: ColumnKey<Amount> = ColumnKey::flow("reductions");
pub(crate) static CLOSE_WIP: ColumnKey<Amount> = ColumnKey::flow("closeWip");
pub(crate) static ACTUAL: ColumnKey<Amount> = ColumnKey::flow("actual");
pub(crate) static QTY: ColumnKey<Qty> = ColumnKey::flow("qty");
pub(crate) static UNIT_COST: ColumnKey<Price> = ColumnKey::flow("unitCost");
pub(crate) static PLANNED_UNIT: ColumnKey<Price> = ColumnKey::flow("plannedUnit");
pub(crate) static DEVIATION: ColumnKey<Amount> = ColumnKey::flow("deviation");
pub(crate) static DEVIATION_PCT: ColumnKey<String> = ColumnKey::flow("deviationPct");

/// The parameters: the month, the division and the product.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub(crate) struct CostSheetParams {
    #[field(flatten)]
    pub month: MonthParams,
    #[field(flatten)]
    pub filter: DivisionProductFilter,
}

/// The parameters of the drill-down to «Випуск продукції» for a division's product.
#[derive(Serialize)]
struct OutputDrill<'a> {
    org: &'a Id,
    from: Date,
    to: Date,
    division: &'a Sub,
    product: &'a str,
}

pub struct CostSheet;

#[derive(Default, Clone, Copy)]
struct Line {
    open: Amount,
    costs: Amount,
    allocated: Amount,
    reductions: Amount,
    close: Amount,
    actual: Amount,
    planned: Amount,
}

impl Line {
    fn add(&mut self, o: &Line) {
        self.open += o.open;
        self.costs += o.costs;
        self.allocated += o.allocated;
        self.reductions += o.reductions;
        self.close += o.close;
        self.actual += o.actual;
        self.planned += o.planned;
    }
}

/// «12,50 %» of a deviation against the planned amount.
pub(crate) fn percent(deviation: Amount, base: Amount) -> String {
    if base.is_zero() {
        return String::new();
    }
    let p = (Exact::from(deviation) * Exact::from(Qty::from_int(100)))
        .checked_div(Exact::from(base))
        // saturate: a zero planned cost has no percent of deviation
        .unwrap_or(Exact::ZERO);
    format!(
        "{} %",
        format::decimal(
            p.decimal().round_dp_with_strategy(2, kernel::ROUNDING),
            2,
            2
        )
    )
}

impl Report for CostSheet {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(COST_SHEET, "Калькуляція фактичної собівартості продукції")
            .params(CostSheetParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: CostSheetParams = read_params(params)?;
        let (org, period) = (p.month.org.id(), p.month.period);
        let (division, product) = (p.filter.division, p.filter.product);
        let data = MonthData::load(ctx, &org, period, &[])?;
        let names = ctx.names();
        let (from, to) = (period.first_day(), period.last_day());
        let l = &data.ledger;
        let mut keys: BTreeSet<(Sub, Sub, Sub)> = BTreeSet::new();
        keys.extend(l.open23.keys().cloned());
        keys.extend(l.debit23.keys().cloned());
        keys.extend(l.credit23.keys().cloned());
        let mut tree: BTreeMap<Sub, BTreeMap<Sub, BTreeMap<Sub, Line>>> = BTreeMap::new();
        let get = |m: &BTreeMap<(Sub, Sub, Sub), Amount>, k: &(Sub, Sub, Sub)| {
            // saturate: a key without movements has a zero balance
            m.get(k).copied().unwrap_or(Amount::ZERO)
        };
        for k in keys {
            if !matches(&division, &k.0) || !matches(&product, &k.1) {
                continue;
            }
            let planned: Amount = l
                .output_credits
                .get(&k)
                .map(|m| m.values().copied().sum())
                // saturate: a line without a planned cost has none
                .unwrap_or(Amount::ZERO)
                + l.aux_credits
                    .get(&k)
                    .map(|m| m.values().copied().sum())
                    // saturate: a line without auxiliary credits has none
                    .unwrap_or(Amount::ZERO);
            let open = get(&l.open23, &k);
            let allocated = get(&l.transfer23, &k);
            let debit = get(&l.debit23, &k);
            let credit = get(&l.credit23, &k);
            let closing = get(&l.closing_credit23, &k);
            // The allocation of step A is neither a cost of the product nor a reduction of the line
            // without a product.
            let (costs, reductions, actual) = if k.1.is_none() {
                (debit, credit + allocated, Amount::ZERO)
            } else {
                (
                    debit - allocated,
                    credit - planned - closing,
                    planned + closing,
                )
            };
            let line = Line {
                open,
                costs,
                allocated,
                reductions,
                close: open + debit - credit,
                actual,
                planned,
            };
            tree.entry(k.0.clone())
                .or_default()
                .entry(k.1.clone())
                .or_default()
                .insert(k.2.clone(), line);
        }
        let closed = !ctx
            .movements(
                &MovementQuery::new(CalcRecord::CODE, org)
                    .after(MomentBound::start_of_day(from))
                    .through(MomentBound::end_of_day(to)),
            )?
            .is_empty();
        let subtitle = if closed {
            period.label_ua()
        } else {
            format!(
                "{} (місяць не закрито: собівартість — за плановою оцінкою)",
                period.label_ua()
            )
        };
        let mut r = ReportResult::new(
            "Калькуляція фактичної собівартості продукції",
            subtitle,
            vec![
                NAME.column("Підрозділ / продукт / стаття калькуляції"),
                OPEN_WIP.column("НЗВ на початок"),
                COSTS.column("Витрати за місяць"),
                ALLOCATED.column("Розподілено на продукти"),
                REDUCTIONS.column("Зменшення (брак, відходи, супутня)"),
                CLOSE_WIP.column("НЗВ на кінець"),
                ACTUAL.column("Фактична собівартість випуску"),
                QTY.column("Кількість"),
                UNIT_COST.column("Собівартість одиниці"),
                PLANNED_UNIT.column("Планова одиниці"),
                DEVIATION.column("Відхилення, грн"),
                DEVIATION_PCT.column("Відхилення, %"),
            ],
        );
        let mut grand = Line::default();
        for (d, products) in &tree {
            let mut drow = ReportRow::new(0).style(RowStyle::Group).put(
                &NAME,
                &name_of(&names, d, crate::model::divisions::NO_DIVISION),
            );
            let mut dsum = Line::default();
            for (prod, articles) in products {
                let mut psum = Line::default();
                let mut prow = ReportRow::new(1).style(RowStyle::Group).put(
                    &NAME,
                    &name_of(
                        &names,
                        prod,
                        "Витрати без продукту (розподіляються на продукцію)",
                    ),
                );
                for (article, line) in articles {
                    psum.add(line);
                    let row = ReportRow::new(2)
                        .put(&NAME, &name_of(&names, article, "Без статті"))
                        .put(&OPEN_WIP, &line.open)
                        .put(&COSTS, &line.costs)
                        .put(&ALLOCATED, &line.allocated)
                        .put(&REDUCTIONS, &line.reductions)
                        .put(&CLOSE_WIP, &line.close)
                        .put(&ACTUAL, &line.actual)
                        .put(&DEVIATION, &(line.actual - line.planned))
                        .drill_cells(
                            &[
                                OPEN_WIP.key(),
                                COSTS.key(),
                                ALLOCATED.key(),
                                REDUCTIONS.key(),
                                CLOSE_WIP.key(),
                                ACTUAL.key(),
                            ],
                            &card(&org, from, to, acc::PRODUCTION.code(), &[article, d, prod]),
                        );
                    prow = prow.child(row);
                }
                let qty = match prod {
                    Some(x) => data.output_qty(d, x),
                    None => Qty::ZERO,
                };
                prow = fill(prow, &psum, qty).drill_cells(
                    &[OPEN_WIP.key(), COSTS.key(), CLOSE_WIP.key()],
                    &card(&org, from, to, acc::PRODUCTION.code(), &[&None, d, prod]),
                );
                if let Some(x) = prod {
                    let params = OutputDrill {
                        org: &org,
                        from,
                        to,
                        division: d,
                        product: x,
                    };
                    let output = Drill::report(
                        super::production_output_report::OUTPUT_REPORT,
                        // saturate: a structure of ids, dates and texts always serializes
                        serde_json::to_value(params).unwrap_or(Value::Null),
                    );
                    prow = prow.drill(&QTY, output);
                }
                dsum.add(&psum);
                drow = drow.child(prow);
            }
            drow = fill(drow, &dsum, Qty::ZERO);
            grand.add(&dsum);
            r.rows.push(drow);
        }
        r.totals.put(OPEN_WIP.key(), grand.open);
        r.totals.put(COSTS.key(), grand.costs);
        r.totals.put(ALLOCATED.key(), grand.allocated);
        r.totals.put(REDUCTIONS.key(), grand.reductions);
        r.totals.put(CLOSE_WIP.key(), grand.close);
        r.totals.put(ACTUAL.key(), grand.actual);
        r.totals.put(DEVIATION.key(), grand.actual - grand.planned);
        Ok(r)
    }
}

fn fill(row: ReportRow, s: &Line, qty: Qty) -> ReportRow {
    let mut row = row
        .put(&OPEN_WIP, &s.open)
        .put(&COSTS, &s.costs)
        .put(&ALLOCATED, &s.allocated)
        .put(&REDUCTIONS, &s.reductions)
        .put(&CLOSE_WIP, &s.close)
        .put(&ACTUAL, &s.actual)
        .put(&DEVIATION, &(s.actual - s.planned))
        .put(&DEVIATION_PCT, &percent(s.actual - s.planned, s.planned));
    if qty.is_positive() {
        row = row
            .put(&QTY, &qty)
            .put_opt(&UNIT_COST, s.actual.unit_price(qty).as_ref())
            .put_opt(&PLANNED_UNIT, s.planned.unit_price(qty).as_ref());
    }
    row
}

/// Registers the report and its print forms.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.report(CostSheet)
        .place(SECTION, 10)
        .print(print::cost_calculation::CostCalculation);
}
