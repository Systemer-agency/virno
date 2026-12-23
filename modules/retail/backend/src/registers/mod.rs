//! The registers of the module, one file per register: its code, its definition, the movements it
//! is written with and its rule over the books.
//!
//! * [`retail.stock`] (balance): goods of a store at sale prices, reconciled with 282;
//! * [`retail.sales`] (turnover): the sales of the Z-reports;
//! * [`retail.prices`] (periodic information register): the retail prices set by documents.
//!
//! The register reads that several places share are in [`crate::queries`].

pub mod retail_prices;
pub mod retail_sales;
pub mod retail_stock;

pub use retail_prices::{RETAIL_PRICES, RetailPriceRecord, price_write};
pub use retail_sales::{RETAIL_SALES, RetailSalesRecord};
pub use retail_stock::{RETAIL_STOCK, RetailStockRecord, stock_movement};

use engine::ModuleBuilder;

/// Registers the accumulation registers, the information register and the mirror of
/// `retail.stock` on the ledger (with its rule of the books).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.register(retail_stock::def())
        // The mirror on 282 and its rule `retail.stock_matches_ledger`.
        .mirror(retail_stock::mirror())
        // A purchase received straight into a store moves the goods of the store at sale prices
        // (the port `RetailPricing`, `crate::ports`). It is a legal operation of the rule besides
        // the documents of the module, named by what it does, not by the code of its module.
        .legal_path_of(retail_stock::SALE_RULE.code, engine::Cap::StoreReceipt);
    m.register(retail_sales::def());
    m.register(retail_prices::def());
}
