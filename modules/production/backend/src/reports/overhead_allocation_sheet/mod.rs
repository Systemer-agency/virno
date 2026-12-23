//! «Відомість розподілу загальновиробничих витрат» (`production.overhead_allocation_sheet`, the
//! accounting note «Бухгалтерська довідка-розрахунок розподілу ЗВВ»): by division, the items of 91
//! with their behaviour, the allocated and the unallocated amounts, the shares of the products with
//! their bases, the actual and the normal capacity and the ratio k (НП(С)БО 16 п. 16). The numbers
//! are the ones the closing posted (the month's registers `production.overhead` and
//! `production.capacity`).

/// Print forms of the report.
pub mod print {
    pub mod overhead_note;
}

use std::collections::BTreeMap;

use ::print::format;
use engine::prelude::*;
use engine::report::ColumnKey;
use engine::typed::{FieldSet, RegisterRecord, ReportParams};
use kernel::{Exact, Share};

use super::{DivisionFilter, MonthParams, card, matches, name_of, read_params};
use crate::domain::calc::Sub;
use crate::model::SECTION;
use crate::model::articles::Behavior;
use crate::model::divisions;
use crate::registers::{CapacityRecord, OverheadRecord};
use engine::acc;

pub const OVERHEAD_SHEET: &str = "production.overhead_allocation_sheet";

pub(crate) static NAME: ColumnKey<String> = ColumnKey::flow("name");
pub(crate) static BEHAVIOR: ColumnKey<String> = ColumnKey::flow("behavior");
pub(crate) static AMOUNT: ColumnKey<Amount> = ColumnKey::flow("amount");
pub(crate) static BASE: ColumnKey<Amount> = ColumnKey::flow("base");
pub(crate) static ALLOCATED: ColumnKey<Amount> = ColumnKey::flow("allocated");
pub(crate) static UNALLOCATED: ColumnKey<Amount> = ColumnKey::flow("unallocated");
pub(crate) static CAPACITY: ColumnKey<String> = ColumnKey::flow("capacity");

/// The parameters: the month and the division.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub(crate) struct OverheadSheetParams {
    #[field(flatten)]
    pub month: MonthParams,
    #[field(flatten)]
    pub filter: DivisionFilter,
}

/// The capacity ratio k shown in a division's text, in percent: `min(C_a, C_n) / C_n` (НП(С)БО 16
/// п. 16).
fn ratio_percent(actual: Amount, normal: Amount) -> Exact {
    let part = Exact::from(actual.min_of(normal));
    match Share::of(part, Exact::from(normal)) {
        Some(Ok(k)) => Exact::new(k.percent_value()),
        // A capacity out of 0…C_n (never written by the closing): the ratio as it is.
        Some(Err(_)) | None => {
            // saturate: a division without its normal capacity has no percent of it
            part.checked_div(Exact::from(normal)).unwrap_or(Exact::ZERO)
                * Exact::from(Qty::from_int(100))
        }
    }
}

pub struct OverheadSheet;

#[derive(Default)]
struct ArticleLine {
    behavior: String,
    amount: Amount,
    allocated: Amount,
    unallocated: Amount,
    shares: Vec<(Sub, Amount, Amount)>,
}

impl Report for OverheadSheet {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            OVERHEAD_SHEET,
            "Відомість розподілу загальновиробничих витрат",
        )
        .params(OverheadSheetParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: OverheadSheetParams = read_params(params)?;
        let (org, period) = (p.month.org.id(), p.month.period);
        let division = p.filter.division;
        let (from, to) = (period.first_day(), period.last_day());
        let q = |register: &str| {
            MovementQuery::new(register, org)
                .after(MomentBound::start_of_day(from))
                .through(MomentBound::end_of_day(to))
        };
        let mut tree: BTreeMap<Sub, BTreeMap<(Sub, String), ArticleLine>> = BTreeMap::new();
        for m in ctx.movements(&q(OverheadRecord::CODE))? {
            let o = OverheadRecord::from_reg_row(&m.row)?;
            let d = o.division.map(|x| x.to_string());
            if !matches(&division, &d) {
                continue;
            }
            let article = o.article.map(|x| x.to_string());
            // Orders the lines of an article by the behaviour code (`FIXED` before `VARIABLE`).
            // saturate: a blank behaviour shows blank
            let behavior = o.behavior.map(|b| b.code().to_string()).unwrap_or_default();
            let line = tree
                .entry(d)
                .or_default()
                .entry((article, behavior.clone()))
                .or_default();
            line.behavior = behavior;
            match o.product {
                Some(prod) => line
                    .shares
                    .push((Some(prod.to_string()), o.allocated, o.base)),
                None => {
                    line.amount += o.amount;
                    line.allocated += o.allocated;
                    line.unallocated += o.unallocated;
                }
            }
        }
        let mut capacity: BTreeMap<Sub, (Amount, Amount)> = BTreeMap::new();
        for m in ctx.movements(&q(CapacityRecord::CODE))? {
            let c = CapacityRecord::from_reg_row(&m.row)?;
            capacity.insert(c.division.map(|x| x.to_string()), (c.actual, c.normal));
        }
        let names = ctx.names();
        let mut r = ReportResult::new(
            "Відомість розподілу загальновиробничих витрат",
            period.label_ua(),
            vec![
                NAME.column("Підрозділ / стаття ЗВВ / продукт"),
                BEHAVIOR.column("Поведінка"),
                AMOUNT.column("Сума ЗВВ"),
                BASE.column("База розподілу"),
                ALLOCATED.column("Розподілено"),
                UNALLOCATED.column("Не розподілено (на собівартість реалізації)"),
                CAPACITY.column("Потужність: фактична / нормальна (k)"),
            ],
        );
        let (mut ta, mut tal, mut tun) = (Amount::ZERO, Amount::ZERO, Amount::ZERO);
        for (d, articles) in &tree {
            let settings = divisions::settings(ctx, &org, crate::domain::calc::sub_ref(d)?, to)?;
            let mut drow = ReportRow::new(0)
                .style(RowStyle::Group)
                .put(&NAME, &name_of(&names, d, divisions::NO_DIVISION))
                .put(
                    &BEHAVIOR,
                    &format!("база: {}", settings.overhead_base.label().to_lowercase()),
                );
            if let Some((actual, normal)) = capacity.get(d) {
                let text = if normal.is_zero() {
                    format!("{} / не задано", format::amount(*actual))
                } else {
                    let k = ratio_percent(*actual, *normal);
                    format!(
                        "{} / {} ({} %)",
                        format::amount(*actual),
                        format::amount(*normal),
                        format::decimal(
                            k.decimal().round_dp_with_strategy(2, kernel::ROUNDING),
                            2,
                            2
                        )
                    )
                };
                drow = drow.put(&CAPACITY, &text);
            }
            let (mut sa, mut sal, mut sun) = (Amount::ZERO, Amount::ZERO, Amount::ZERO);
            for ((article, _), line) in articles {
                let behavior = Behavior::parse(&line.behavior)
                    .map(|b| b.text())
                    // saturate: an unknown behaviour shows blank
                    .unwrap_or("");
                let mut arow = ReportRow::new(1)
                    .put(&NAME, &name_of(&names, article, "Без статті"))
                    .put(&BEHAVIOR, &behavior.to_string())
                    .put(&AMOUNT, &line.amount)
                    .put(&ALLOCATED, &line.allocated)
                    .put(&UNALLOCATED, &line.unallocated)
                    .drill_cells(
                        &[AMOUNT.key(), ALLOCATED.key(), UNALLOCATED.key()],
                        &card(&org, from, to, acc::OVERHEADS.code(), &[article, d]),
                    );
                for (prod, allocated, base) in &line.shares {
                    arow = arow.child(
                        ReportRow::new(2)
                            .put(&NAME, &name_of(&names, prod, ""))
                            .put(&BASE, base)
                            .put(&ALLOCATED, allocated)
                            .drill(
                                &ALLOCATED,
                                card(&org, from, to, acc::PRODUCTION.code(), &[&None, d, prod]),
                            ),
                    );
                }
                sa += line.amount;
                sal += line.allocated;
                sun += line.unallocated;
                drow = drow.child(arow);
            }
            drow = drow
                .put(&AMOUNT, &sa)
                .put(&ALLOCATED, &sal)
                .put(&UNALLOCATED, &sun);
            ta += sa;
            tal += sal;
            tun += sun;
            r.rows.push(drow);
        }
        r.totals.put(AMOUNT.key(), ta);
        r.totals.put(ALLOCATED.key(), tal);
        r.totals.put(UNALLOCATED.key(), tun);
        Ok(r)
    }
}

/// Registers the report and its print forms.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.report(OverheadSheet)
        .place(SECTION, 20)
        .print(print::overhead_note::OverheadNote);
}
