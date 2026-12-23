//! `retail.sales_match_ledger`: «Роздрібні продажі» (`retail.sales`) of a Z-report equal its
//! entries, both the revenue with VAT and the VAT per item.
//!
//! **Basis.** Інструкція № 291, рах. 70 (за кредитом — дохід від реалізації; субрах. 704 —
//! вирахування з доходу: повернення) **(unverified:** абзац**)**; Закон № 996-XIV ст. 9 ч. 3 абз. 2
//! (the analytical register agrees with the synthetic entries).
//!
//! **What is checked.** For a document with movements of `retail.sales`, per item: Σ (sign ×
//! `gross`) = the revenue it credits to 70x from the money (Дт 30x / 333 / … Кт 70x, including a
//! red storno of a return of the same day) less the refunds of the returns of earlier days (Дт 704
//! Кт 30x / 333); Σ (sign × `vat`) = Дт 70x Кт 641 (Кт 643 in the earlier scheme) less Дт 643 Кт
//! 704. A store that is not a VAT payer has no VAT entries, and its register has no VAT.

use std::collections::{BTreeMap, BTreeSet};

use engine::prelude::*;
use engine::{
    Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RecorderData,
    RuleMeta,
};

use engine::acc;
use engine::kinds::Item;
use engine::typed::{Kind, RegisterRecord};

use crate::documents::codes::RETAIL_SALES_REPORT;
use crate::registers::{RETAIL_SALES, RetailSalesRecord};

/// Code of the rule.
pub const CODE: &str = "retail.sales_match_ledger";

/// The account for the VAT of a return awaiting its adjustment (Інструкція № 291, субрах. 643).
const VAT: &str = acc::TAX_LIABILITIES.code();
/// The account of the VAT liabilities of a sale (641, `engine::vat::liability`).
const TAXES: &str = acc::TAXES.code();
/// Deductions from revenue: returns (Інструкція № 291, субрах. 704).
const DEDUCTIONS: &str = acc::REVENUE_DEDUCTIONS.code();
/// The revenue (Інструкція № 291, рах. 70).
const REVENUE: &str = acc::SALES_REVENUE.code();

/// See the module documentation.
pub struct SalesMatchLedger;

impl Invariant for SalesMatchLedger {
    fn code(&self) -> &str {
        CODE
    }

    fn label(&self) -> &str {
        "Роздрібні продажі в регістрі відповідають проводкам виручки і ПДВ Z-звіту"
    }

    fn norm(&self) -> &str {
        "Інструкція № 291, рах. 70, субрах. 704 (норму ще звіряємо); Закон № 996-XIV ст. 9 ч. 3 абз. 2"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    /// L2 of the module (`Cm·Bug`).
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("Інструкція № 291", "рах. 70, субрах. 704"))
            .also(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 3 абз. 2", 2026, 4, 1))
            .area("retail")
            .level(Level::L2)
            .gate(Gate::Commit)
            .outcome(Outcome::Bug)
            .since("0.5.0")
            .cost(Cost::PerRecorder)
            .registers(&[RETAIL_SALES])
            .legal_paths(&[RETAIL_SALES_REPORT])
            .violation_test(
                "modules/retail/backend/tests/it/rules.rs::sales_without_their_revenue_are_rolled_back",
            )
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        // item → (gross, VAT)
        let mut register: BTreeMap<String, (Amount, Amount)> = BTreeMap::new();
        for m in doc.movements.iter().filter(|m| m.register == RETAIL_SALES) {
            let r = RetailSalesRecord::from_reg_row(&m.row)?;
            let e = register
                // saturate: a movement without an item (a store without item accounting) is keyed
                // under blank
                .entry(r.item.map(|i| i.to_string()).unwrap_or_default())
                .or_insert((Amount::ZERO, Amount::ZERO));
            let (g, v) = (r.gross, r.vat);
            if m.sign < 0 {
                e.0 -= g;
                e.1 -= v;
            } else {
                e.0 += g;
                e.1 += v;
            }
        }
        if register.is_empty() {
            return Ok(());
        }
        let chart = &ctx.chart;
        let revenue = |a: &str| chart.is_under(a, REVENUE) && !chart.is_under(a, DEDUCTIONS);
        let item_of = |account: &str, sub: &[Option<String>; 3]| -> String {
            chart
                .get(account)
                .and_then(|a| a.subconto_index(Item::CODE))
                .and_then(|i| sub[i].clone())
                // saturate: an entry of 702 without the item subconto is keyed under blank (a store
                // without item accounting)
                .unwrap_or_default()
        };
        let mut ledger: BTreeMap<String, (Amount, Amount)> = BTreeMap::new();
        for e in doc.entries.iter().filter(|e| e.source == "primary") {
            let g = &e.entry;
            let liability = chart.is_under(&g.cr, VAT) || chart.is_under(&g.cr, TAXES);
            if revenue(&g.cr) && !chart.is_under(&g.dr, VAT) {
                // Adds the revenue (a red storno of a return of the same day is negative).
                ledger.entry(item_of(&g.cr, &g.cr_sub)).or_default().0 += g.amount;
            } else if revenue(&g.dr) && liability {
                ledger.entry(item_of(&g.dr, &g.dr_sub)).or_default().1 += g.amount;
            } else if chart.is_under(&g.dr, DEDUCTIONS) && !chart.is_under(&g.cr, VAT) {
                // Subtracts the refund of a return of an earlier day.
                ledger.entry(item_of(&g.dr, &g.dr_sub)).or_default().0 -= g.amount;
            } else if chart.is_under(&g.dr, VAT) && chart.is_under(&g.cr, DEDUCTIONS) {
                ledger.entry(item_of(&g.cr, &g.cr_sub)).or_default().1 -= g.amount;
            }
        }
        let keys: BTreeSet<String> = register.keys().chain(ledger.keys()).cloned().collect();
        for k in keys {
            // saturate: a key with no register movement: zero, compared with the ledger right below
            let (rg, rv) = register.get(&k).copied().unwrap_or_default();
            // saturate: a key with no ledger entry: zero, compared with the register right above
            let (lg, lv) = ledger.get(&k).copied().unwrap_or_default();
            if rg == lg && rv == lv {
                continue;
            }
            out.push(
                Finding::new(format!(
                    "«{}»: у регістрі «Роздрібні продажі» виручка {} і ПДВ {}, у проводках — {} і {}",
                    if k.is_empty() { "без номенклатури".to_string() } else { ctx.name(&k) },
                    kernel::format_amount_ua(rg),
                    kernel::format_amount_ua(rv),
                    kernel::format_amount_ua(lg),
                    kernel::format_amount_ua(lv),
                ))
                .key(json!({"item": k}))
                .magnitude((rg - lg).decimal().abs() + (rv - lv).decimal().abs())
                .details(json!({
                    "item": k,
                    "registerGross": rg,
                    "registerVat": rv,
                    "ledgerGross": lg,
                    "ledgerVat": lv,
                })),
            );
        }
        Ok(())
    }
}
