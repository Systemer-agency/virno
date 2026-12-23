//! The rules of the module, besides the mirror of `retail.stock` on 282
//! (`retail.stock_matches_ledger`, `crate::registers`):
//!
//! * [`zero_qty`], `retail.zero_qty_zero_sale`: goods of a store without quantity have no sale
//!   value (the «quantity 0 ⇒ amount 0» of `retail.stock`);
//! * [`markup`], `retail.markup_within_sale_value`: the trade markup of a store at the end of a
//!   month is not negative and not more than the goods at sale prices (0 ≤ Кт 285 ≤ Дт 282);
//! * [`sales`], `retail.sales_match_ledger`: «Роздрібні продажі» of a Z-report equal its revenue
//!   and VAT entries;
//! * [`store_stock`], `retail.store_stock_matches_ledger`: at the end of a month the goods of a
//!   store at sale prices (and their quantity) equal 282 of its warehouse, and 282 has no balance
//!   without a store (the step `retail.checks` calls it);
//! * [`markup_formula`], `retail.markup_formula` (Т10 `StepRecompute`): a dry run of the closing of
//!   a closed month reproduces the markup written off by its step `retail.markup`;
//! * [`z_complete`], `retail.z_complete`: a Z-report for every working day of a store with a PRRO,
//!   and no gaps in the shift numbers of the Z-reports of a PRRO (the step `retail.checks` calls
//!   it).

pub mod markup;
pub mod markup_formula;
pub mod notices;
pub mod sales;
pub mod store_stock;
pub mod z_complete;
pub mod zero_qty;

use engine::ModuleBuilder;

/// Registers the rules of the module.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.rule(zero_qty::ZeroQtyZeroSale);
    m.rule(markup::MarkupWithinSaleValue);
    m.rule(sales::SalesMatchLedger);
    m.rule(store_stock::StoreStockMatchesLedger);
    m.rule(markup_formula::MARKUP_FORMULA);
    m.rule(z_complete::ZComplete);
    // Registers the catalog of notices of the module.
    m.notices::<notices::RetailNotice>();
}
