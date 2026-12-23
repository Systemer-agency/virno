//! The reports of the core by cost object. «Незавершене виробництво за об'єктами витрат» shows the
//! balance of 23 by cost object, the breakdown of row 1102 of form № 1 (row 1100 of form № 1-м:
//! НП(С)БО 25). «Обороти за об'єктами витрат» shows the debit and credit turnovers of 23, 70x and
//! 90x by cost object. Both read the member `BY_ANALYTICS` of the GL totals
//! (`ReadCtx::cost_object_figures`) and leave out the internal turnovers of an allocation unless
//! asked to show them.
//!
//! The norms: НП(С)БО 16 п. 4, 7, 11 (the costs of a cost object are recognized with its revenue);
//! НП(С)БО 9 п. 6 (the work in progress); Інструкція № 291, рах. 23 («за видами виробництв, за
//! статтями витрат і видами або групами продукції»), рах. 70, 90.

use std::collections::BTreeMap;

use kernel::{Amount, Id};
use serde_json::Value;

use super::base::INTERNAL_HINT;
use super::columns::{self as col, Cells};
use super::params::{PeriodParams, read};
use super::{Report, ReportResult, ReportRow, period_subtitle};
use crate::accounting::analytics::AnalyticObject;
use crate::accounting::chart::acc;
use crate::accounts::Chart;
use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::fields::Fields;
use crate::meta::ReportMeta;
use crate::platform::ledger::analytics_read::{CarrierFigures, PriorYearCorrections};
use crate::report::ColumnKey;
use crate::typed::{FieldSet, Ref, ReportParams};

/// The name of the row for the part without a cost object.
const NO_COST_OBJECT: &str = "Без об'єкта витрат";

/// The figures of the accounts of `group` (with their sub-accounts) by cost object for the period.
/// The rows with a cost object come from the fold; the part without one (`None`) is the totals of
/// the accounts less those rows. The turnovers include the internal turnovers of an allocation, and
/// `alloc_*` tell them apart ([`Shown`]).
fn by_cost_object(
    ctx: &ReadCtx<'_>,
    chart: &Chart,
    org: &Id,
    group: &str,
    (from, to): (kernel::Date, kernel::Date),
) -> Result<BTreeMap<Option<Id>, CarrierFigures>> {
    let accounts: Vec<String> = chart
        .subtree(group)
        .iter()
        .map(|a| a.code.clone())
        .collect();
    let mut out: BTreeMap<Option<Id>, CarrierFigures> = BTreeMap::new();
    let mut rest = CarrierFigures::default();
    for s in ctx.account_saldo(org, group, from, to, chart)?.values() {
        rest.open += (s.open_dr - s.open_cr).to_scaled();
        rest.turn_dr += s.turn_dr.to_scaled();
        rest.turn_cr += s.turn_cr.to_scaled();
    }
    for ((_, carrier), f) in ctx.cost_object_figures(org, &accounts, from, to)? {
        match carrier {
            Some(_) => {
                rest.open -= f.open;
                rest.turn_dr -= f.turn_dr;
                rest.turn_cr -= f.turn_cr;
            }
            None => {
                rest.alloc_dr += f.alloc_dr;
                rest.alloc_cr += f.alloc_cr;
            }
        }
        if let Some(c) = carrier {
            let e = out.entry(Some(c)).or_default();
            e.open += f.open;
            e.turn_dr += f.turn_dr;
            e.turn_cr += f.turn_cr;
            e.alloc_dr += f.alloc_dr;
            e.alloc_cr += f.alloc_cr;
        }
    }
    out.insert(None, rest);
    out.retain(|_, f| !f.is_zero());
    Ok(out)
}

/// The turnovers of a row as a report shows them. Without «Показати внутрішні обороти розподілу»,
/// the costs and the write-off of a cost object leave out the internal turnovers of an allocation
/// (the reports of the turnovers leave them out; they remain a separate kind of movement), and the
/// report shows them apart as «Розподілено на об'єкт» (Дт 23 from a pool or another object) and
/// «Розподілено з об'єкта» (Кт 23). The balance of an object at the end is then its balance at the
/// start, plus its costs and what was allocated to it, less its write-off and what was allocated
/// from it, and the total of the costs is the turnover of the account without the internal
/// turnovers. With the box ticked, the turnovers include them.
#[derive(Debug, Clone, Copy, Default)]
struct Shown {
    turn_dr: i64,
    turn_cr: i64,
    alloc_in: i64,
    alloc_out: i64,
}

impl Shown {
    fn of(f: &CarrierFigures, internal: bool) -> Shown {
        if internal {
            Shown {
                turn_dr: f.turn_dr,
                turn_cr: f.turn_cr,
                ..Shown::default()
            }
        } else {
            Shown {
                turn_dr: f.turn_dr - f.alloc_dr,
                turn_cr: f.turn_cr - f.alloc_cr,
                alloc_in: f.alloc_dr,
                alloc_out: f.alloc_cr,
            }
        }
    }

    fn add(&mut self, o: &Shown) {
        self.turn_dr += o.turn_dr;
        self.turn_cr += o.turn_cr;
        self.alloc_in += o.alloc_in;
        self.alloc_out += o.alloc_out;
    }
}

/// The columns of a row of 23 for the internal turnovers of an allocation.
static ALLOC_IN: ColumnKey<Amount> = ColumnKey::flow("allocIn");
static ALLOC_OUT: ColumnKey<Amount> = ColumnKey::flow("allocOut");

/// The name of the cost object of a row ([`NO_COST_OBJECT`] for the part without one).
fn name_of(ctx: &ReadCtx<'_>, carrier: Option<&Id>) -> Result<String> {
    match carrier {
        Some(id) => ctx.repr(&id.to_string()),
        None => Ok(NO_COST_OBJECT.to_string()),
    }
}

/// The rows of the cost objects in the order of their names, the part without one last.
fn ordered<T>(
    ctx: &ReadCtx<'_>,
    rows: BTreeMap<Option<Id>, T>,
) -> Result<Vec<(Option<Id>, String, T)>> {
    let mut named: Vec<(Option<Id>, String, T)> = Vec::new();
    for (carrier, f) in rows {
        let name = name_of(ctx, carrier.as_ref())?;
        named.push((carrier, name, f));
    }
    named.sort_by_cached_key(|r| (r.0.is_none(), crate::catalog::uk_sort_key(&r.1)));
    Ok(named)
}

/// The «у т. ч. виправлення помилки минулих років» rows under the row of a cost object (`carrier`):
/// the turnovers of 23 from the corrections of the errors of past years, by the replaced account
/// (`EntryKind::PriorYearCorrection`; НП(С)БО 6 п. 4). They are part of the costs and the write-off
/// of the row, shown apart from the costs of the period.
fn correction_rows(
    corrections: &PriorYearCorrections,
    carrier: Option<Id>,
    (dr, cr): (&ColumnKey<Amount>, &ColumnKey<Amount>),
) -> Vec<ReportRow> {
    corrections
        .range((carrier, String::new())..)
        .take_while(|((c, _), _)| *c == carrier)
        .map(|((_, origin), (d, c))| {
            let label = if origin.is_empty() {
                CORRECTION.to_string()
            } else {
                format!("{CORRECTION} (замість рахунку {origin})")
            };
            ReportRow::new(1)
                .text(&col::NAME, label)
                .sum(dr, amount(*d))
                .sum(cr, amount(*c))
        })
        .collect()
}

/// The name of a row of the corrections of the errors of past years.
const CORRECTION: &str = "у т. ч. виправлення помилки минулих років";

/// The name of a row that shows a correction of an error of a past year by its replaced account of
/// revenue or cost of sales. The correction is not a turnover of that account in the period (the
/// turnovers of the row do not include it) and is shown apart under the cost object.
const REPLACED: &str = "виправлення помилки минулих років";

/// The codes of 23 and its sub-accounts as they appear in the entries.
fn production_accounts(chart: &Chart) -> Vec<String> {
    chart
        .subtree(acc::PRODUCTION.code())
        .iter()
        .map(|a| a.code.clone())
        .collect()
}

fn amount(v: i64) -> Amount {
    Amount::from_scaled(v)
}

/// The parameters of the reports by cost object.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct CostObjectReportParams {
    #[field(flatten)]
    pub period: PeriodParams,
    /// One cost object (for the side panel of its card); every one if missing.
    #[field(label = "Об'єкт витрат", hint = "Порожньо — усі об'єкти витрат")]
    pub cost_object: Option<Ref<AnalyticObject>>,
    #[field(label = "Показати внутрішні обороти розподілу", hint = INTERNAL_HINT)]
    pub show_internal: Option<bool>,
}

/// «Незавершене виробництво за об'єктами витрат».
pub struct WipByCostObject;

impl WipByCostObject {
    /// Report code.
    pub const CODE: &'static str = "wip_by_cost_object";
}

impl Report for WipByCostObject {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            WipByCostObject::CODE,
            "Незавершене виробництво за об'єктами витрат",
        )
        .keywords(&["НЗВ", "рахунок 23", "об'єкт витрат", "рядок 1102"])
        .params(CostObjectReportParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: CostObjectReportParams = read(params)?;
        let org = p.period.org();
        let range = p.period.range()?;
        let chart = ctx.chart()?;
        // saturate: the option is not given, so the default report is built, without the internal
        // turnovers of an allocation
        let internal = p.show_internal.unwrap_or(false);
        let mut rows = by_cost_object(ctx, &chart, &org, acc::PRODUCTION.code(), range)?;
        if let Some(one) = &p.cost_object {
            rows.retain(|c, _| *c == Some(one.id()));
        }
        let org_name = ctx.repr(&org.to_string())?;
        let mut result = ReportResult::new(
            "Незавершене виробництво за об'єктами витрат".to_string(),
            format!(
                "{org_name}, {}; рахунок 23 — розшифровка рядка 1102 балансу",
                period_subtitle(range.0, range.1)
            ),
            wip_columns(internal),
        );
        let corrections =
            ctx.prior_year_corrections(&org, &production_accounts(&chart), range.0, range.1)?;
        let (mut open, mut close, mut total) = (0i64, 0i64, Shown::default());
        for (carrier, name, f) in ordered(ctx, rows)? {
            let t = Shown::of(&f, internal);
            let mut row = ReportRow::new(0)
                .text(&col::NAME, &name)
                .sum(&col::OPEN_DR, amount(f.open))
                .sum(&col::TURN_DR, amount(t.turn_dr))
                .sum(&col::TURN_CR, amount(t.turn_cr))
                .sum(&col::CLOSE_DR, amount(f.close()));
            if !internal {
                row = row
                    .sum(&ALLOC_IN, amount(t.alloc_in))
                    .sum(&ALLOC_OUT, amount(t.alloc_out));
            }
            row.children = correction_rows(&corrections, carrier, (&col::TURN_DR, &col::TURN_CR));
            result.rows.push(row);
            open += f.open;
            close += f.close();
            total.add(&t);
        }
        let mut cells = vec![
            (col::OPEN_DR.key(), open),
            (col::TURN_DR.key(), total.turn_dr),
            (col::TURN_CR.key(), total.turn_cr),
            (col::CLOSE_DR.key(), close),
        ];
        if !internal {
            cells.push((ALLOC_IN.key(), total.alloc_in));
            cells.push((ALLOC_OUT.key(), total.alloc_out));
        }
        result.totals = totals(&cells);
        Ok(result)
    }
}

/// The columns of «Незавершене виробництво за об'єктами витрат». When the costs leave out the
/// internal turnovers, separate columns show them ([`Shown`]).
fn wip_columns(internal: bool) -> Vec<crate::report::Column> {
    let mut out = vec![
        col::NAME.column("Об'єкт витрат"),
        col::OPEN_DR.column("Залишок на початок"),
        col::TURN_DR.column("Витрати (Дт 23)"),
    ];
    if !internal {
        out.push(ALLOC_IN.column("Розподілено на об'єкт"));
    }
    out.push(col::TURN_CR.column("Списано (Кт 23)"));
    if !internal {
        out.push(ALLOC_OUT.column("Розподілено з об'єкта"));
    }
    out.push(col::CLOSE_DR.column("Залишок на кінець"));
    out
}

/// The turnovers of a cost object of «Обороти за об'єктами витрат»: (debit, credit) of 23, 70,
/// 90 and the internal turnovers of 23 (to it, from it).
type GroupTurnovers = ([(i64, i64); 3], (i64, i64));

/// The turnovers of an account group of «Обороти за об'єктами витрат».
static DR_23: ColumnKey<Amount> = ColumnKey::flow("dr23");
static CR_23: ColumnKey<Amount> = ColumnKey::flow("cr23");
static DR_70: ColumnKey<Amount> = ColumnKey::flow("dr70");
static CR_70: ColumnKey<Amount> = ColumnKey::flow("cr70");
static DR_90: ColumnKey<Amount> = ColumnKey::flow("dr90");
static CR_90: ColumnKey<Amount> = ColumnKey::flow("cr90");

/// «Обороти за об'єктами витрат».
pub struct TurnoversByCostObject;

impl TurnoversByCostObject {
    /// Report code.
    pub const CODE: &'static str = "turnovers_by_cost_object";
}

impl Report for TurnoversByCostObject {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(TurnoversByCostObject::CODE, "Обороти за об'єктами витрат")
            .keywords(&["об'єкт витрат", "рахунок 23", "дохід за об'єктом"])
            .params(CostObjectReportParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: CostObjectReportParams = read(params)?;
        let org = p.period.org();
        let range = p.period.range()?;
        // saturate: the option is not given, so the default report is built, without the internal
        // turnovers of an allocation
        let internal = p.show_internal.unwrap_or(false);
        let chart = ctx.chart()?;
        let groups: [(&str, &ColumnKey<Amount>, &ColumnKey<Amount>); 3] = [
            (acc::PRODUCTION.code(), &DR_23, &CR_23),
            ("70", &DR_70, &CR_70),
            ("90", &DR_90, &CR_90),
        ];
        // Cost object → the turnovers of the groups and the internal turnovers of 23.
        let mut by: BTreeMap<Option<Id>, GroupTurnovers> = BTreeMap::new();
        for (i, (group, _, _)) in groups.iter().enumerate() {
            if chart.get(group).is_none() {
                continue;
            }
            for (carrier, f) in by_cost_object(ctx, &chart, &org, group, range)? {
                let other = p
                    .cost_object
                    .as_ref()
                    .is_some_and(|one| carrier != Some(one.id()));
                let t = Shown::of(&f, internal);
                if !other && [t.turn_dr, t.turn_cr, t.alloc_in, t.alloc_out] != [0; 4] {
                    let e = by.entry(carrier).or_default();
                    e.0[i] = (t.turn_dr, t.turn_cr);
                    e.1.0 += t.alloc_in;
                    e.1.1 += t.alloc_out;
                }
            }
        }
        let org_name = ctx.repr(&org.to_string())?;
        let mut columns = vec![col::NAME.column("Об'єкт витрат")];
        for (i, (group, dr, cr)) in groups.iter().enumerate() {
            columns.push(dr.column(&format!("Дт {group}")));
            columns.push(cr.column(&format!("Кт {group}")));
            if i == 0 && !internal {
                columns.push(ALLOC_IN.column("Розподіл Дт 23"));
                columns.push(ALLOC_OUT.column("Розподіл Кт 23"));
            }
        }
        let mut result = ReportResult::new(
            "Обороти за об'єктами витрат".to_string(),
            format!("{org_name}, {}", period_subtitle(range.0, range.1)),
            columns,
        );
        let mut total = [(0i64, 0i64); 3];
        let mut total_alloc = (0i64, 0i64);
        let corrections =
            ctx.prior_year_corrections(&org, &production_accounts(&chart), range.0, range.1)?;
        // The corrections of a revenue or a cost of sales of a past year: the side of 44 by the
        // replaced 70x / 90x and its cost object (7).
        let subtree = |code: &str| -> Vec<String> {
            chart.subtree(code).iter().map(|a| a.code.clone()).collect()
        };
        let mut replaced_codes: Vec<String> = Vec::new();
        for (group, _, _) in &groups[1..] {
            replaced_codes.extend(subtree(group));
        }
        let replaced = ctx.prior_year_replaced(
            &org,
            &replaced_codes,
            &subtree(acc::RETAINED_EARNINGS.code()),
            range.0,
            range.1,
        )?;
        for (carrier, _) in replaced.keys() {
            let other = p
                .cost_object
                .as_ref()
                .is_some_and(|one| *carrier != Some(one.id()));
            if !other {
                by.entry(*carrier).or_default();
            }
        }
        for (carrier, name, (t, a)) in ordered(ctx, by)? {
            let mut row = ReportRow::new(0).text(&col::NAME, &name);
            for (i, (_, dr, cr)) in groups.iter().enumerate() {
                row = row.sum(dr, amount(t[i].0)).sum(cr, amount(t[i].1));
                total[i].0 += t[i].0;
                total[i].1 += t[i].1;
            }
            if !internal {
                row = row.sum(&ALLOC_IN, amount(a.0)).sum(&ALLOC_OUT, amount(a.1));
                total_alloc.0 += a.0;
                total_alloc.1 += a.1;
            }
            row.children = correction_rows(&corrections, carrier, (&DR_23, &CR_23));
            for ((_, origin), (d, c)) in replaced
                .range((carrier, String::new())..)
                .take_while(|((c, _), _)| *c == carrier)
            {
                let Some((_, dr, cr)) = groups[1..]
                    .iter()
                    .find(|(g, _, _)| chart.is_under(origin, g))
                else {
                    continue;
                };
                row.children.push(
                    ReportRow::new(1)
                        .text(&col::NAME, format!("{REPLACED} (замість рахунку {origin})"))
                        .sum(dr, amount(*d))
                        .sum(cr, amount(*c)),
                );
            }
            result.rows.push(row);
        }
        let mut cells = Vec::new();
        for (i, (_, dr, cr)) in groups.iter().enumerate() {
            cells.push((dr.key(), total[i].0));
            cells.push((cr.key(), total[i].1));
        }
        if !internal {
            cells.push((ALLOC_IN.key(), total_alloc.0));
            cells.push((ALLOC_OUT.key(), total_alloc.1));
        }
        result.totals = totals(&cells);
        Ok(result)
    }
}

/// The totals of a report: the sums under their keys.
fn totals(cells: &[(&str, i64)]) -> serde_json::Map<String, Value> {
    let mut m = serde_json::Map::new();
    for (k, v) in cells {
        m.put(k, amount(*v));
    }
    m
}
