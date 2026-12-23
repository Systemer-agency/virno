//! `retail.store_stock_matches_ledger`: at the end of a month, the goods of every store kept at
//! sale prices (the register «Товари в магазинах») equal 282 «Товари в торгівлі» of its warehouse:
//! the sale value always, and the quantity when the store keeps its goods per item. Also, 282 has
//! no balance without the warehouse of a store.
//!
//! **Basis.** Закон № 996-XIV ст. 9 ч. 3 абз. 2 (the data of the analytical accounts agree with the
//! synthetic accounts); Інструкція № 291, субрах. 282 (goods of retail trade at sale prices, per
//! store); МР № 2 п. 5.3 (stock is kept in money and in natural measures).
//!
//! **What is checked.** For each store at sale prices, Σ `retail_stock.sale` of its warehouse = the
//! balance of 282 with that warehouse (Дт − Кт), and, for a store with item accounting, Σ
//! `retail_stock.qty` = the quantity of that balance. A balance of 282 without a warehouse cannot
//! be reconciled with any store (it comes from an entry of an old database: today only the
//! documents of the module post to 282, and a side of «Ручна операція» or «Введення залишків» on
//! 282 is rejected). The step `retail.checks` calls the rule (one check, one rule). The sale value
//! per store and item is also the month-end rule of the mirror of `retail.stock`
//! (`engine.register_matches_ledger_month_end`, the step «Контрольні перевірки»); this rule stops
//! the closing earlier, at the retail checks, and also compares the quantity.

use chrono::NaiveDate;
use engine::prelude::*;
use engine::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};

use crate::model::catalogs::Store;
use crate::model::scope::Scope;
use crate::queries::stock::stock_total;
use crate::registers::RETAIL_STOCK;

/// Code of the rule.
pub const CODE: &str = "retail.store_stock_matches_ledger";

/// The account of the goods of a store at sale prices.
const GOODS: &str = engine::acc::GOODS_IN_RETAIL.code();

/// The documents of the module that move 282 and the register (the legal operations).
const LEGAL_PATHS: &[&str] = crate::documents::codes::ALL;

/// See the module documentation.
pub struct StoreStockMatchesLedger;

impl Invariant for StoreStockMatchesLedger {
    fn code(&self) -> &str {
        CODE
    }

    fn label(&self) -> &str {
        "Товари магазину в цінах продажу відповідають рахунку 282 на кінець місяця"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 3 абз. 2; Інструкція № 291, субрах. 282 (товари в торгівлі за цінами продажу); МР № 2 п. 5.3 (у грошовому і натуральних вимірниках)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    /// L3 of the module and a gate of the closing. It is `Cl·Bug` from the start, because the same
    /// check already blocked the closing as an error of the step `retail.checks`; only the code
    /// changed.
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(
                "Закон № 996-XIV",
                "ст. 9 ч. 3 абз. 2",
                2026,
                4,
                1,
            ))
            .also(Basis::verified(
                "Інструкція № 291",
                "субрах. 282",
                2025,
                12,
                23,
            ))
            .also(Basis::verified(
                "Методичні рекомендації з бухгалтерського обліку запасів, наказ Мінфіну від 10.01.2007 № 2",
                "п. 5.3",
                2022,
                10,
                18,
            ))
            .area("retail")
            .level(Level::L3)
            .gate(Gate::Close)
            .outcome(Outcome::Bug)
            .since("0.8.0")
            .cost(Cost::PerOrgPeriod)
            .registers(&[RETAIL_STOCK])
            .accounts(&[GOODS])
            .legal_paths(LEGAL_PATHS)
            .violation_scenario(
                "retail/checks-stop-on-a-draft-and-on-282-without-the-register",
            )
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if ctx.read.app().register_def(RETAIL_STOCK).is_err() {
            return Ok(());
        }
        let read = &ctx.read;
        let stores = Store::of_org(read, org)?;
        if stores.is_empty() {
            return Ok(());
        }
        // The end of the area: the month the closing checks, or the end of all data.
        let end = area.to.unwrap_or_else(|| {
            // saturate: the end of all data is the last day of the last year the program supports
            kernel::dates::year_last_day(kernel::MAX_YEAR).unwrap_or(NaiveDate::MAX)
        });
        let at = MomentBound::end_of_day(end);
        let period = Period::of(area.to.unwrap_or_else(|| read.today()));
        let card = |extra: Value| {
            let mut params = json!({"org": org, "from": period.first_day(), "to": period.last_day(),
                                    "account": GOODS});
            if let (Some(p), Some(e)) = (params.as_object_mut(), extra.as_object()) {
                p.extend(e.clone());
            }
            Link::Report {
                code: "account_card".into(),
                params,
            }
        };
        for store in stores.iter().filter(|s| s.at_sale_prices) {
            let reg = stock_total(read, org, store.warehouse, at)?;
            let gl = read.account_balance(org, &Scope::store(store.warehouse).stock_query(), at)?;
            let gl_sale: Amount = gl.iter().map(AccBalanceRow::net).sum();
            let gl_qty: Qty = gl.iter().map(|r| r.qty).sum();
            if reg.sale == gl_sale && (!store.item_accounting || reg.qty == gl_qty) {
                continue;
            }
            out.push(
                Finding::new(format!(
                    "Магазин «{}»: товари в цінах продажу за регістром {} (к-сть {}), за рахунком 282 — {} (к-сть {}); різниця {}",
                    store.name,
                    kernel::format_amount_ua(reg.sale),
                    reg.qty,
                    kernel::format_amount_ua(gl_sale),
                    gl_qty,
                    kernel::format_amount_ua(reg.sale - gl_sale)
                ))
                .org(*org)
                .at(end)
                .cause("Рахунок 282 змінено ручною операцією або документом іншого модуля без руху регістру «Товари в магазинах (у цінах продажу)»")
                .fix("Знайдіть проводку з рахунком 282 без документа модуля «Роздріб» і замініть її документом модуля")
                .link(card(json!({"sub2": store.warehouse})))
                .key(json!({"warehouse": store.warehouse}))
                .magnitude((reg.sale - gl_sale).abs().decimal())
                .details(json!({
                    "register": RETAIL_STOCK,
                    "key": {"warehouse": store.warehouse},
                    "registerSale": reg.sale,
                    "registerQty": reg.qty,
                    "ledger": gl_sale,
                    "ledgerQty": gl_qty,
                    "difference": reg.sale - gl_sale,
                    "date": end,
                })),
            );
        }
        // 282 without the warehouse of a store cannot be reconciled with any store
        let unplaced: Amount = read
            .account_balance(org, &AccountQuery::new(GOODS).by_subconto(2), at)?
            .iter()
            .filter(|r| r.sub[1].is_none())
            .map(AccBalanceRow::net)
            .sum();
        if !unplaced.is_zero() {
            out.push(
                Finding::new(format!(
                    "На рахунку 282 є сальдо {} без складу магазину: його не можна звірити з товарами магазинів",
                    kernel::format_amount_ua(unplaced)
                ))
                .org(*org)
                .at(end)
                .cause("Проводку на 282 зроблено ручною операцією без аналітики «Склад»")
                .fix("Виправте ручну операцію: вкажіть склад магазину або оформіть рух документом модуля «Роздріб»")
                .link(card(json!({})))
                .key(json!({"warehouse": Value::Null}))
                .magnitude(unplaced.abs().decimal())
                .details(json!({
                    "register": RETAIL_STOCK,
                    "key": {"warehouse": Value::Null},
                    "ledger": unplaced,
                    "difference": -unplaced,
                    "date": end,
                })),
            );
        }
        Ok(())
    }
}
