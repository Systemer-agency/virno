//! `production.output_matches_ledger`: a document's «Випуск продукції» (`production.output`) equals
//! its entries Дт 20 / 25 / 26 Кт 23, by quantity and amount at the planned cost per product and
//! warehouse.
//!
//! **Basis.** Інструкція № 291, рах. 23 (за кредитом — фактична собівартість виготовленої
//! продукції, у кореспонденції з рахунками 20, 25, 26), рах. 25, 26; Закон № 996-XIV ст. 9 ч. 3
//! абз. 2 (the analytical register agrees with the synthetic entries).
//!
//! **What is checked.** For a document with movements of `production.output` of the kinds that go
//! to a warehouse (products, semi-finished products, by-products): per (product, warehouse), Σ
//! `qty` and Σ `plannedAmount` of the register = Σ quantity and amount of the document's own
//! entries Дт <stock account> Кт 23 for that product. These are the entries whose debit item is
//! either the product that the credit of 23 is kept for (the output at the planned cost) or a
//! product of the register (a by-product credited to the main product). The document's returnable
//! waste (Дт 20 Кт 23 of a material that is not an output) is not output. The closing's batch
//! corrections are written by the closing document and are not compared.

use std::collections::{BTreeMap, BTreeSet};

use engine::prelude::*;
use engine::{
    Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RecorderData,
    RuleMeta,
};

use engine::acc;
use engine::kinds::{Item, Warehouse};
use engine::typed::{Kind, RegisterRecord};
use serde::Serialize;

use super::json_of;
use crate::registers::{self, OutputRecord, ReleaseKind};

/// The key of a finding: the product and the warehouse.
#[derive(Serialize)]
struct OutputKey<'a> {
    item: &'a str,
    warehouse: &'a str,
}

/// The details of a finding.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OutputDetails<'a> {
    item: &'a str,
    warehouse: &'a str,
    register_qty: Qty,
    register_amount: Amount,
    ledger_qty: Qty,
    ledger_amount: Amount,
}

/// Code of the rule.
pub const OUTPUT_MATCHES_LEDGER: &str = "production.output_matches_ledger";

/// See the module documentation.
pub struct OutputMatchesLedger;

impl Invariant for OutputMatchesLedger {
    fn code(&self) -> &str {
        OUTPUT_MATCHES_LEDGER
    }

    fn label(&self) -> &str {
        "Випуск продукції в регістрі відповідає проводкам Дт 20 / 25 / 26 Кт 23"
    }

    fn norm(&self) -> &str {
        "Інструкція № 291, рах. 23, 25, 26 (кореспонденції випуску); Закон № 996-XIV ст. 9 ч. 3 абз. 2"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    /// L2 of the module (`Cm·Bug`).
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("Інструкція № 291", "рах. 23, 25, 26", 2025, 12, 23))
            .also(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 3 абз. 2", 2026, 4, 1))
            .area("production")
            .level(Level::L2)
            .gate(Gate::Commit)
            .outcome(Outcome::Bug)
            .since("0.5.0")
            .cost(Cost::PerRecorder)
            .registers(&[registers::OUTPUT])
            .legal_paths(&[crate::documents::PRODUCTION_OUTPUT])
            .violation_test(
                "modules/production/backend/tests/it/rules.rs::an_output_without_its_entry_is_rolled_back",
            )
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        // (product, warehouse) → (qty, planned amount)
        let mut register: BTreeMap<(String, String), (Qty, Amount)> = BTreeMap::new();
        for m in doc
            .movements
            .iter()
            .filter(|m| m.register == registers::OUTPUT)
        {
            let o = OutputRecord::from_reg_row(&m.row)?;
            // The kinds that go to a warehouse: products, semis, by-products.
            let to_stock = match o.kind {
                Some(ReleaseKind::Product | ReleaseKind::Semi | ReleaseKind::ByProduct) => true,
                Some(ReleaseKind::Service) | None => false,
            };
            if !to_stock {
                continue;
            }
            let k = (
                // saturate: a row without an item forms its own key
                o.item.map(|x| x.to_string()).unwrap_or_default(),
                // saturate: a row without a warehouse forms its own key
                o.warehouse.map(|x| x.to_string()).unwrap_or_default(),
            );
            let e = register.entry(k).or_insert((Qty::ZERO, Amount::ZERO));
            let negative = m.sign < 0;
            e.0 += if negative { -o.qty } else { o.qty };
            e.1 += if negative {
                -o.planned_amount
            } else {
                o.planned_amount
            };
        }
        let produced: BTreeSet<&str> = register.keys().map(|(i, _)| i.as_str()).collect();
        let chart = &ctx.chart;
        let at = |account: &str, kind: &str, sub: &[Option<String>; 3]| -> Option<String> {
            chart
                .get(account)
                .and_then(|a| a.subconto_index(kind))
                .and_then(|i| sub[i].clone())
                .filter(|v| !v.is_empty())
        };
        let mut ledger: BTreeMap<(String, String), (Qty, Amount)> = BTreeMap::new();
        for e in doc.entries.iter().filter(|e| e.source == "primary") {
            let g = &e.entry;
            if !chart.is_under(&g.cr, acc::PRODUCTION.code())
                || !engine::invariants::is_stock_account(chart, &g.dr)
            {
                continue;
            }
            let Some(item) = at(&g.dr, Item::CODE, &g.dr_sub) else {
                continue;
            };
            let credited = at(&g.cr, Item::CODE, &g.cr_sub);
            if credited.as_deref() != Some(item.as_str()) && !produced.contains(item.as_str()) {
                // The returnable waste of the product.
                continue;
            }
            // saturate: an entry without a warehouse subconto forms its own key
            let wh = at(&g.dr, Warehouse::CODE, &g.dr_sub).unwrap_or_default();
            let v = ledger
                .entry((item, wh))
                .or_insert((Qty::ZERO, Amount::ZERO));
            // saturate: an entry without a quantity moves none
            v.0 += g.dr_qty.unwrap_or(Qty::ZERO);
            v.1 += g.amount;
        }
        let keys: BTreeSet<(String, String)> =
            register.keys().chain(ledger.keys()).cloned().collect();
        for k in keys {
            let (rq, ra) = register
                .get(&k)
                .copied()
                // saturate: a key without movements has a zero balance
                .unwrap_or((Qty::ZERO, Amount::ZERO));
            // saturate: a key without movements has a zero balance
            let (lq, la) = ledger.get(&k).copied().unwrap_or((Qty::ZERO, Amount::ZERO));
            if rq == lq && ra == la {
                continue;
            }
            out.push(
                Finding::new(format!(
                    "Випуск «{}» на склад «{}»: у регістрі «Випуск продукції» {} на {}, у проводках Дт 20 / 25 / 26 Кт 23 — {} на {}",
                    ctx.name(&k.0),
                    ctx.name(&k.1),
                    kernel::format_qty_ua(rq),
                    kernel::format_amount_ua(ra),
                    kernel::format_qty_ua(lq),
                    kernel::format_amount_ua(la),
                ))
                .key(json_of(&OutputKey {
                    item: &k.0,
                    warehouse: &k.1,
                }))
                .magnitude((ra - la).decimal().abs() + (rq - lq).decimal().abs())
                .details(json_of(&OutputDetails {
                    item: &k.0,
                    warehouse: &k.1,
                    register_qty: rq,
                    register_amount: ra,
                    ledger_qty: lq,
                    ledger_amount: la,
                })),
            );
        }
        Ok(())
    }
}
