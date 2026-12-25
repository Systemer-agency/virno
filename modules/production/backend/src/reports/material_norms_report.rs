//! «Витрати матеріалів проти норм» (`production.material_norms_report`): for every product of a
//! division that had output in the period, the norm of each material for the actual output
//! (specification × output / qtyBase), the quantity actually issued (requisitions and backflush,
//! register `production.issues`), the deviation in quantity and per cent, and its value at the
//! actual cost of the issues.

use std::collections::{BTreeMap, BTreeSet};

use engine::prelude::*;
use engine::report::ColumnKey;
use engine::typed::{FieldSet, Ref, RegisterRecord, ReportParams};
use kernel::{Exact, Rounding};

use super::{DivisionProductFilter, RangeParams, matches, name_of, org_range, read_params};
use crate::domain::calc::Sub;
use crate::model::catalogs::prod_bom::{self, scale};
use crate::model::divisions;
use crate::registers::{IssueRecord, OutputRecord, ReleaseKind};
use engine::acc;

static NAME: ColumnKey<String> = ColumnKey::flow("name");
static OUTPUT: ColumnKey<Qty> = ColumnKey::flow("output");
static NORM: ColumnKey<Qty> = ColumnKey::flow("norm");
static ACTUAL: ColumnKey<Qty> = ColumnKey::flow("actual");
static DEVIATION: ColumnKey<Qty> = ColumnKey::flow("deviation");
static DEVIATION_PCT: ColumnKey<String> = ColumnKey::flow("deviationPct");
static DEVIATION_AMOUNT: ColumnKey<Amount> = ColumnKey::flow("deviationAmount");

/// The parameters: the period, the division and the product.
#[derive(ReportParams, Debug, Clone, PartialEq)]
struct NormsParams {
    #[field(flatten)]
    range: RangeParams,
    #[field(flatten)]
    filter: DivisionProductFilter,
}

pub struct MaterialNormsReport;

#[derive(Default, Clone, Copy)]
struct Issued {
    qty: Qty,
    cost: Amount,
    cost_qty: Qty,
}

impl Report for MaterialNormsReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            "production.material_norms_report",
            "Витрати матеріалів проти норм",
        )
        .params(NormsParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: NormsParams = read_params(params)?;
        let (org, from, to) = org_range(&p.range)?;
        let (division, product) = (p.filter.division, p.filter.product);
        let bounds = |register: &str| {
            MovementQuery::new(register, org)
                .after(MomentBound::start_of_day(from))
                .through(MomentBound::end_of_day(to))
        };
        let mut output: BTreeMap<(Sub, String), Qty> = BTreeMap::new();
        for m in ctx.movements(&bounds(OutputRecord::CODE))? {
            let o = OutputRecord::from_reg_row(&m.row)?;
            let d = o.division.map(|x| x.to_string());
            let Some(item) = o.item.map(|x| x.to_string()) else {
                continue;
            };
            if o.kind == Some(ReleaseKind::ByProduct)
                || !matches(&division, &d)
                || !matches(&product, &Some(item.clone()))
            {
                continue;
            }
            *output.entry((d, item)).or_default() += o.qty;
        }
        let mut issued: BTreeMap<(Sub, String, String), Issued> = BTreeMap::new();
        for m in ctx.movements(&bounds(IssueRecord::CODE))? {
            let i = IssueRecord::from_reg_row(&m.row)?;
            let d = i.division.map(|x| x.to_string());
            let (Some(prod), Some(mat)) = (i.product, i.item) else {
                continue;
            };
            issued
                .entry((d, prod.to_string(), mat.to_string()))
                .or_default()
                .qty += i.qty;
        }
        // The cost of an issue is the credit of the stock. By the scheme «Класи 8 і 9» its debit is
        // 801, and the position on 23 is the origin of the entry.
        let production = acc::PRODUCTION.code();
        let mut entries = Vec::new();
        for dr in [production, acc::MATERIAL_COSTS.code()] {
            entries.extend(ctx.gl_entries(&EntryQuery {
                org: Some(org),
                from: Some(from),
                to: Some(to),
                dr: Some(dr.to_string()),
                source: Some(engine::stock::COSTING.into()),
                ..Default::default()
            })?);
        }
        for e in &entries {
            let g = &e.entry;
            let to_23 = match &g.origin {
                Some(o) if o.account.code().starts_with(production) => &o.sub,
                Some(_) => continue,
                None if g.dr.starts_with(production) => &g.dr_sub,
                None => continue,
            };
            let (Some(prod), Some(mat)) = (to_23[2].clone(), g.cr_sub[0].clone()) else {
                continue;
            };
            let i = issued.entry((to_23[1].clone(), prod, mat)).or_default();
            i.cost += g.amount;
            // saturate: an entry without a quantity moves none
            i.cost_qty += g.cr_qty.unwrap_or(Qty::ZERO);
        }
        let names = ctx.names();
        let mut r = ReportResult::new(
            "Витрати матеріалів проти норм",
            engine::report::period_subtitle(from, to),
            vec![
                NAME.column("Підрозділ · продукт / матеріал"),
                OUTPUT.column("Випуск"),
                NORM.column("Норма на фактичний випуск"),
                ACTUAL.column("Фактично списано"),
                DEVIATION.column("Відхилення, кількість"),
                DEVIATION_PCT.column("Відхилення, %"),
                DEVIATION_AMOUNT.column("Відхилення за собівартістю"),
            ],
        );
        let mut total = Amount::ZERO;
        for ((d, prod), qty) in &output {
            let Some(pid) = engine::stored_id(Some(prod), "продукт випуску")? else {
                continue;
            };
            let spec = prod_bom::spec_for(ctx, &org, Ref::new(pid), to)?;
            let mut norms: BTreeMap<String, Qty> = BTreeMap::new();
            if let Some(s) = &spec {
                for m in &s.materials {
                    *norms.entry(m.item.to_string()).or_default() += scale(m.qty, *qty, s.qty_base);
                }
            }
            let mut materials: BTreeSet<String> = norms.keys().cloned().collect();
            for (dd, pp, mat) in issued.keys() {
                if dd == d && pp == prod {
                    materials.insert(mat.clone());
                }
            }
            let title = format!(
                "{} · {}{}",
                name_of(&names, d, divisions::NO_DIVISION),
                names.get(prod),
                if spec.is_none() {
                    " (немає специфікації)"
                } else {
                    ""
                }
            );
            let mut prow = ReportRow::new(0)
                .style(RowStyle::Group)
                .put(&NAME, &title)
                .put(&OUTPUT, qty);
            let mut psum = Amount::ZERO;
            for mat in materials {
                // saturate: a material without a norm has none
                let norm = norms.get(&mat).copied().unwrap_or(Qty::ZERO);
                let iss = issued
                    .get(&(d.clone(), prod.clone(), mat.clone()))
                    .copied()
                    // saturate: a key without movements has a zero balance
                    .unwrap_or_default();
                let dev = iss.qty - norm;
                // Values the deviation at the actual unit cost of the issues.
                let unit = if iss.cost_qty.is_positive() {
                    Exact::from(iss.cost)
                        .checked_div(Exact::from(iss.cost_qty))
                        // saturate: a zero quantity has no unit cost
                        .unwrap_or(Exact::ZERO)
                } else {
                    Exact::ZERO
                };
                let dev_amount = (Exact::from(dev) * unit).round(Rounding::Kopeck);
                psum += dev_amount;
                let pct = if norm.is_zero() {
                    String::new()
                } else {
                    let p = (Exact::from(dev) * Exact::from(Qty::from_int(100)))
                        .checked_div(Exact::from(norm))
                        // saturate: a zero norm has no percent of deviation
                        .unwrap_or(Exact::ZERO);
                    format!(
                        "{} %",
                        print::format::decimal(
                            p.decimal().round_dp_with_strategy(2, kernel::ROUNDING),
                            2,
                            2
                        )
                    )
                };
                prow = prow.child(
                    ReportRow::new(1)
                        .put(&NAME, &names.get(&mat))
                        .put(&NORM, &norm)
                        .put(&ACTUAL, &iss.qty)
                        .put(&DEVIATION, &dev)
                        .put(&DEVIATION_PCT, &pct)
                        .put(&DEVIATION_AMOUNT, &dev_amount),
                );
            }
            total += psum;
            r.rows.push(prow.put(&DEVIATION_AMOUNT, &psum));
        }
        r.totals.put(DEVIATION_AMOUNT.key(), total);
        Ok(r)
    }
}
