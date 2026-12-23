//! `retail.zero_qty_zero_sale`: goods without quantity in a store that is kept per item at sale
//! prices (282) have no sale value. This is the «quantity 0 ⇒ amount 0» of the register
//! `retail.stock`, like `engine.stock_zero_qty_zero_amount` of `stock`.
//!
//! **Basis.** НП(С)БО 9 «Запаси» п. 22 (the goods of retail trade at sale prices: the sale value of
//! the goods on hand) and п. 7 (the unit of accounting is the item); МР № 2 п. 5.3 (in money and in
//! natural measures). No direct norm says «quantity 0 ⇒ sale value 0»; the rule is its logical
//! consequence, as for `stock`.
//!
//! **Exceptions.** A store without item accounting (НТТ, the item empty: the register keeps only
//! the sale value); a policy that allows negative stock on the date.

use chrono::NaiveDate;
use engine::prelude::*;
use engine::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};

use engine::typed::RegisterRecord;

use crate::registers::{RETAIL_STOCK, RetailStockRecord};

/// Code of the rule.
pub const CODE: &str = "retail.zero_qty_zero_sale";

/// See the module documentation.
pub struct ZeroQtyZeroSale;

impl Invariant for ZeroQtyZeroSale {
    fn code(&self) -> &str {
        CODE
    }

    fn label(&self) -> &str {
        "Товари магазину без кількості не мають продажної вартості"
    }

    fn norm(&self) -> &str {
        "НП(С)БО 9 «Запаси» п. 7, 22 (облік товарів у цінах продажу — вартість наявних одиниць); МР № 2 п. 5.3"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    /// L3 of the register (`In·Bug`).
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("НП(С)БО 9 «Запаси»", "п. 7, 22", 2023, 1, 1))
            .also(Basis::verified(
                "Методичні рекомендації з бухгалтерського обліку запасів, наказ Мінфіну від 10.01.2007 № 2",
                "п. 5.3",
                2022,
                10,
                18,
            ))
            .area("retail")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since("0.5.0")
            .cost(Cost::PerOrgPeriod)
            .registers(&[RETAIL_STOCK])
            .violation_test(
                "modules/retail/backend/tests/it/rules.rs::a_store_balance_without_quantity_is_reported",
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
        let at = match area.to {
            Some(d) => MomentBound::end_of_day(d),
            None => MomentBound::end_of_day(
                // saturate: the end of all data is the last day of the last year the program
                // supports
                kernel::dates::year_last_day(kernel::MAX_YEAR).unwrap_or(NaiveDate::MAX),
            ),
        };
        let policy_date = area.to.unwrap_or_else(|| ctx.read.today());
        if ctx.read.policy(org, policy_date)?.allow_negative_stock {
            return Ok(());
        }
        let f = RetailStockRecord::F;
        for r in ctx.read.balance(
            RETAIL_STOCK,
            org,
            at,
            &DimFilter::new(),
            &[f.warehouse.name(), f.item.name()],
        )? {
            let r = RetailStockRecord::from_reg_row(&r)?;
            let (qty, sale) = (r.qty, r.sale);
            let Some(item) = r.item.filter(|_| qty.is_zero() && !sale.is_zero()) else {
                continue;
            };
            let (wh, item) = (
                // saturate: a movement without a warehouse is keyed under blank
                r.warehouse.map(|w| w.to_string()).unwrap_or_default(),
                item.to_string(),
            );
            out.push(
                Finding::new(format!(
                    "Магазин «{}», товар «{}»: кількість 0, а продажна вартість {}",
                    ctx.name(&wh),
                    ctx.name(&item),
                    kernel::format_amount_ua(sale),
                ))
                .cause("Товар продано чи списано за іншою обліковою ціною, ніж та, за якою він надійшов у магазин, без переоцінки")
                .fix("Перевірте акти переоцінки (встановлення цін) і Z-звіти товару: залишок без кількості має бути нульовим")
                .details(json!({
                    "register": RETAIL_STOCK,
                    "key": {"warehouse": wh, "item": item},
                    "qty": qty,
                    "sale": sale,
                    "at": at.moment().date,
                })),
            );
        }
        Ok(())
    }
}
