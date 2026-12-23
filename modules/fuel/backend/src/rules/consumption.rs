//! `fuel.register_matches_ledger`: «Витрата палива транспортними засобами» (`fuel.vehicle_fuel`) of
//! a waybill — the litres actually consumed — equals the litres its entries write off the stock
//! accounts of fuel to the expenses.
//!
//! **Basis.** Інструкція № 291, субрах. 203 «Паливо» (за кредитом — списання палива на витрати);
//! Закон № 996-XIV ст. 9 ч. 3 абз. 2 (the analytical register agrees with the synthetic entries).
//!
//! **What is checked.** For a document with movements of `fuel.vehicle_fuel`, per fuel: Σ
//! `actualQty` = Σ credit quantity of its entries Кт <a stock account> of the fuel whose debit is
//! not a stock account (the consumption within and above the norm — Дт 23 / 91 / 92 / 93 / 947 /
//! 949); a refuelling (Дт 203 [бак] Кт 203 [джерело]) moves fuel between places and is not
//! consumption.

use std::collections::{BTreeMap, BTreeSet};

use engine::prelude::*;
use engine::{
    Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RecorderData,
    RuleMeta,
};

use engine::kinds::Item;
use engine::typed::{Kind, ResourceValue};

use crate::documents::waybill::DOC_TYPE;
use crate::registers::{FUEL, VehicleFuelRecord};

/// Code of the rule.
pub const CODE: &str = "fuel.register_matches_ledger";

/// See the module documentation.
pub struct RegisterMatchesLedger;

impl Invariant for RegisterMatchesLedger {
    fn code(&self) -> &str {
        CODE
    }

    fn label(&self) -> &str {
        "Фактична витрата палива в регістрі відповідає кількості, списаній з рахунку палива"
    }

    fn norm(&self) -> &str {
        "Інструкція № 291, субрах. 203; Закон № 996-XIV ст. 9 ч. 3 абз. 2"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    /// L2 of the module (`Cm·Bug`).
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("Інструкція № 291", "субрах. 203", 2025, 12, 23))
            .also(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 3 абз. 2", 2026, 4, 1))
            .area("fuel")
            .level(Level::L2)
            .gate(Gate::Commit)
            .outcome(Outcome::Bug)
            .since("0.5.0")
            .cost(Cost::PerRecorder)
            .registers(&[FUEL])
            .legal_paths(&[DOC_TYPE])
            .violation_test(
                "modules/fuel/backend/tests/it/rules.rs::a_consumption_without_its_write_off_is_rolled_back",
            )
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let mut register: BTreeMap<String, Qty> = BTreeMap::new();
        let r = VehicleFuelRecord::F;
        for m in doc.movements.iter().filter(|m| m.register == FUEL) {
            let q = <Qty as ResourceValue>::get(&m.row, r.actual_qty.name())?;
            *register
                // saturate: a blank dimension of the register is its own key
                .entry(m.row.dim(r.item.name()).unwrap_or_default().to_string())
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
            let item = chart
                .get(&g.cr)
                .and_then(|a| a.subconto_index(Item::CODE))
                .and_then(|i| g.cr_sub[i].clone())
                // saturate: an entry without a subconto item is its own key
                .unwrap_or_default();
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
                    "Пальне «{}»: фактична витрата в регістрі {} л, списано з рахунку палива {} л",
                    ctx.name(&k),
                    kernel::format_qty_ua(r),
                    kernel::format_qty_ua(l),
                ))
                .key(json!({"item": k}))
                .magnitude((r - l).decimal().abs())
                .details(json!({"item": k, "registerQty": r, "ledgerQty": l})),
            );
        }
        Ok(())
    }
}
