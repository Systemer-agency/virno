//! `production.issues_match_ledger`: a document's «Витрати матеріалів у виробництво»
//! (`production.issues`) equal its Кт entries of the stock accounts, by quantity per material.
//!
//! **Basis.** Інструкція № 291, рах. 20, 22 (за кредитом — вартість запасів, відпущених у
//! виробництво, у кореспонденції з рахунком 23), рах. 23; Закон № 996-XIV ст. 9 ч. 3 абз. 2.
//!
//! **What is checked.** For a document with movements of `production.issues`: per material, Σ `qty`
//! of the register = Σ credit quantity of the document's entries Кт of a stock account at cost for
//! that material (the issue that the costing protocol valued: Дт 23 / 91 … Кт 20 / 22 / 25 / 26).

use std::collections::{BTreeMap, BTreeSet};

use engine::prelude::*;
use engine::{
    Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RecorderData,
    RuleMeta,
};

use engine::kinds::Item;
use engine::typed::{Kind, RegisterRecord};
use serde::Serialize;

use super::json_of;
use crate::registers::{self, IssueRecord};

/// The key of a finding: the material.
#[derive(Serialize)]
struct IssueKey<'a> {
    item: &'a str,
}

/// The details of a finding.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct IssueDetails<'a> {
    item: &'a str,
    register_qty: Qty,
    ledger_qty: Qty,
}

/// Code of the rule.
pub const ISSUES_MATCH_LEDGER: &str = "production.issues_match_ledger";

/// See the module documentation.
pub struct IssuesMatchLedger;

impl Invariant for IssuesMatchLedger {
    fn code(&self) -> &str {
        ISSUES_MATCH_LEDGER
    }

    fn label(&self) -> &str {
        "Витрати матеріалів у регістрі відповідають кількості в проводках Кт рахунків запасів"
    }

    fn norm(&self) -> &str {
        "Інструкція № 291, рах. 20, 22, 23 (відпуск запасів у виробництво: Дт 23 Кт 20, 22); Закон № 996-XIV ст. 9 ч. 3 абз. 2"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    /// L2 of the module (`Cm·Bug`).
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("Інструкція № 291", "рах. 20, 22, 23", 2025, 12, 23))
            .also(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 3 абз. 2", 2026, 4, 1))
            .area("production")
            .level(Level::L2)
            .gate(Gate::Commit)
            .outcome(Outcome::Bug)
            .since("0.5.0")
            .cost(Cost::PerRecorder)
            .registers(&[registers::ISSUES])
            .legal_paths(&[crate::documents::MATERIAL_ISSUE, crate::documents::PRODUCTION_OUTPUT])
            .violation_test(
                "modules/production/backend/tests/it/rules.rs::an_issue_of_materials_without_its_register_is_rolled_back",
            )
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let mut register: BTreeMap<String, Qty> = BTreeMap::new();
        for m in doc
            .movements
            .iter()
            .filter(|m| m.register == registers::ISSUES)
        {
            let i = IssueRecord::from_reg_row(&m.row)?;
            let q = i.qty;
            *register
                // saturate: a row without an item forms its own key
                .entry(i.item.map(|x| x.to_string()).unwrap_or_default())
                .or_insert(Qty::ZERO) += if m.sign < 0 { -q } else { q };
        }
        if register.is_empty() {
            return Ok(());
        }
        let chart = &ctx.chart;
        let mut ledger: BTreeMap<String, Qty> = BTreeMap::new();
        for e in &doc.entries {
            let g = &e.entry;
            if !engine::invariants::is_stock_account(chart, &g.cr)
                || engine::invariants::is_stock_account(chart, &g.dr)
            {
                continue;
            }
            let Some(item) = chart
                .get(&g.cr)
                .and_then(|a| a.subconto_index(Item::CODE))
                .and_then(|i| g.cr_sub[i].clone())
                .filter(|v| !v.is_empty())
            else {
                continue;
            };
            // saturate: an entry without a quantity moves none
            *ledger.entry(item).or_insert(Qty::ZERO) += g.cr_qty.unwrap_or(Qty::ZERO);
        }
        let keys: BTreeSet<String> = register.keys().chain(ledger.keys()).cloned().collect();
        for k in keys {
            // saturate: a key without movements has a zero balance
            let r = register.get(&k).copied().unwrap_or(Qty::ZERO);
            // saturate: a key without movements has a zero balance
            let l = ledger.get(&k).copied().unwrap_or(Qty::ZERO);
            if r == l {
                continue;
            }
            out.push(
                Finding::new(format!(
                    "Матеріал «{}»: у регістрі «Витрати матеріалів у виробництво» {}, у проводках Кт рахунку запасів — {}",
                    ctx.name(&k),
                    kernel::format_qty_ua(r),
                    kernel::format_qty_ua(l),
                ))
                .key(json_of(&IssueKey { item: &k }))
                .magnitude((r - l).decimal().abs())
                .details(json_of(&IssueDetails {
                    item: &k,
                    register_qty: r,
                    ledger_qty: l,
                })),
            );
        }
        Ok(())
    }
}
