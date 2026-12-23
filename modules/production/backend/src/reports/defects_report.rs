//! «Втрати від браку» (`production.defects_report`): every defect act of the period with the
//! product, the quantity, the cost of the defect (Дт 24), the returnable materials, the amounts
//! recovered from the culpable person and claimed from the supplier, and the net loss. By division
//! and product, the closing shows where the net losses went: to the cost of the product within the
//! norms (Дт 23) or to the cost of sales above them (Дт 901 / 903, НП(С)БО 16 п. 11). An act posted
//! without a planned cost shows its share of the valuation at the actual cost that the level step
//! of the closing made, and that step's write-off of 24.

use std::collections::BTreeMap;

use engine::prelude::*;
use engine::report::ColumnKey;
use engine::typed::FieldSet;

use super::{RangeParams, name_of, org_range, read_params};
use crate::closing::step;
use crate::documents::DEFECT_ACT;
use crate::documents::defect_act::{DefectActHeader, DefectKind, DefectSource, closing_valuation};
use crate::domain::calc::Sub;
use crate::model::divisions;
use engine::acc;

static NAME: ColumnKey<String> = ColumnKey::flow("name");
static KIND: ColumnKey<String> = ColumnKey::flow("kind");
static QTY: ColumnKey<Qty> = ColumnKey::flow("qty");
static COST: ColumnKey<Amount> = ColumnKey::flow("cost");
static WASTE: ColumnKey<Amount> = ColumnKey::flow("waste");
static RECOVERED: ColumnKey<Amount> = ColumnKey::flow("recovered");
static NET: ColumnKey<Amount> = ColumnKey::flow("net");
static TO23: ColumnKey<Amount> = ColumnKey::flow("to23");
static TO90: ColumnKey<Amount> = ColumnKey::flow("to90");

pub struct DefectsReport;

#[derive(Default, Clone, Copy)]
struct Sums {
    cost: Amount,
    waste: Amount,
    recovered: Amount,
    to23: Amount,
    to90: Amount,
}

impl Report for DefectsReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("production.defects_report", "Втрати від браку")
            .params(RangeParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let (org, from, to) = org_range(&read_params(params)?)?;
        let names = ctx.names();
        let acts = ctx.all_documents(&DocFilter {
            org: Some(org),
            types: Some(vec![DEFECT_ACT.into()]),
            from: Some(from),
            to: Some(to),
            status: Some(DocStatus::Posted),
            ascending: true,
            ..Default::default()
        })?;
        let mut groups: BTreeMap<(Sub, Sub), (Sums, Vec<ReportRow>)> = BTreeMap::new();
        for act in acts.iter().filter(|d| !d.deletion_mark) {
            let mut s = Sums::default();
            for e in ctx.recorder_entries(&act.id)? {
                let g = &e.entry;
                if g.dr.starts_with(acc::PRODUCTION_DEFECTS.code()) {
                    s.cost += g.amount;
                } else if g.cr.starts_with(acc::PRODUCTION_DEFECTS.code()) {
                    if g.dr.starts_with(acc::DAMAGES_RECEIVABLE.code())
                        || g.dr.starts_with(acc::CLAIMS.code())
                    {
                        s.recovered += g.amount;
                    } else {
                        s.waste += g.amount;
                    }
                }
            }
            s.cost += closing_valuation(ctx, act)?
                .iter()
                .map(|(_, a)| *a)
                .sum::<Amount>();
            let h = DefectActHeader::read_draft(&act.header).strict()?;
            let d = h.division.map(|i| i.to_string());
            let p = h.product.map(|i| i.to_string());
            let kind = match h.defect_kind {
                Some(DefectKind::Final) => "невиправний",
                Some(DefectKind::Fixable) | None => "виправний",
            };
            let norm = if h.within_norm == Some(true) {
                "у межах норм"
            } else {
                "понад норми"
            };
            let title = ctx
                .document_title(&act.id)?
                .unwrap_or_else(|| act.number.clone());
            let row = ReportRow::new(1)
                .put(&NAME, &title)
                // The external defect the buyer found (Інструкція № 291, рахунок 24).
                .put(
                    &KIND,
                    &match h.source {
                        Some(DefectSource::Customer) => {
                            format!("{kind}, {norm}, зовнішній (виявлено покупцем)")
                        }
                        Some(DefectSource::Production | DefectSource::Warehouse) | None => {
                            format!("{kind}, {norm}")
                        }
                    },
                )
                // saturate: a blank quantity shows zero
                .put(&QTY, &h.qty.unwrap_or(Qty::ZERO))
                .put(&COST, &s.cost)
                .put(&WASTE, &s.waste)
                .put(&RECOVERED, &s.recovered)
                .put(&NET, &(s.cost - s.waste - s.recovered))
                .drill(&NAME, Drill::document(act.id));
            let g = groups.entry((d, p)).or_default();
            g.0.cost += s.cost;
            g.0.waste += s.waste;
            g.0.recovered += s.recovered;
            g.1.push(row);
        }
        for e in ctx.gl_entries(&EntryQuery {
            org: Some(org),
            from: Some(from),
            to: Some(to),
            cr: Some(acc::PRODUCTION_DEFECTS.to_string()),
            ..Default::default()
        })? {
            // Step 33, or a level step for the defects valued at the actual cost.
            if e.source != step::DEFECTS && !e.source.starts_with("production.level_") {
                continue;
            }
            let g = &e.entry;
            let k = (g.cr_sub[0].clone(), g.cr_sub[1].clone());
            let entry = groups.entry(k).or_default();
            if g.dr.starts_with(acc::PRODUCTION.code()) {
                entry.0.to23 += g.amount;
            } else {
                entry.0.to90 += g.amount;
            }
        }
        let mut r = ReportResult::new(
            "Втрати від браку",
            engine::report::period_subtitle(from, to),
            vec![
                NAME.column("Підрозділ · продукт / акт"),
                KIND.column("Вид браку"),
                QTY.column("Кількість"),
                COST.column("Вартість браку"),
                WASTE.column("Відходи"),
                RECOVERED.column("Утримання і претензії"),
                NET.column("Чисті втрати"),
                TO23.column("Віднесено на собівартість продукту (23)"),
                TO90.column("Віднесено на собівартість реалізації (901/903)"),
            ],
        );
        let mut t = Sums::default();
        for ((d, p), (s, rows)) in groups {
            let mut row = ReportRow::new(0)
                .style(RowStyle::Group)
                .put(
                    &NAME,
                    &format!(
                        "{} · {}",
                        name_of(&names, &d, divisions::NO_DIVISION),
                        name_of(&names, &p, "")
                    ),
                )
                .put(&COST, &s.cost)
                .put(&WASTE, &s.waste)
                .put(&RECOVERED, &s.recovered)
                .put(&NET, &(s.cost - s.waste - s.recovered))
                .put(&TO23, &s.to23)
                .put(&TO90, &s.to90);
            for c in rows {
                row = row.child(c);
            }
            t.cost += s.cost;
            t.waste += s.waste;
            t.recovered += s.recovered;
            t.to23 += s.to23;
            t.to90 += s.to90;
            r.rows.push(row);
        }
        r.totals.put(COST.key(), t.cost);
        r.totals.put(WASTE.key(), t.waste);
        r.totals.put(RECOVERED.key(), t.recovered);
        r.totals.put(NET.key(), t.cost - t.waste - t.recovered);
        r.totals.put(TO23.key(), t.to23);
        r.totals.put(TO90.key(), t.to90);
        Ok(r)
    }
}
