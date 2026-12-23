//! Reports of the module with drill-down to documents and the general ledger:
//!
//! * `retail.goods_report` «Товарний звіт» — opening balance at sale prices, receipts and issues
//!   by document, closing balance (a primary document of the store's own form, ст. 9 Закону
//!   № 996-XIV; Положення № 88);
//! * `retail.markup_calc` «Розрахунок середнього відсотка торгової націнки» (П(С)БО 9 п. 22);
//! * `retail.z_journal` «Журнал Z-звітів» — the internal analogue of the book of settlement
//!   operations;
//! * `retail.sales_analysis` «Роздрібні продажі за товарами»;
//! * `retail.stock_balance` «Залишки в магазинах».
//!
//! One report per file; a report with a print form is a folder with the form in `print/`.

pub mod retail_goods_report;
pub mod retail_markup_calc;
pub mod retail_sales_analysis;
pub mod retail_stock_balance;
pub mod retail_z_journal;

pub use retail_goods_report::{GOODS_REPORT, GoodsReport};
pub use retail_markup_calc::{MARKUP_CALC, MarkupCalc};
pub use retail_sales_analysis::{SALES_ANALYSIS, SalesAnalysis};
pub use retail_stock_balance::{STOCK_BALANCE, StockBalance};
pub use retail_z_journal::{Z_JOURNAL, ZJournal};

use engine::accounting::reports::PeriodParams;
use engine::kinds::Organization;
use engine::prelude::*;
use engine::report::std_params;
use engine::typed::{Ref, ReportParams};

use crate::model::catalogs::{RetailStore, Store};

/// Registers the reports with their print forms, in the order of the section page.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    retail_goods_report::register(m);
    retail_markup_calc::register(m);
    m.report(ZJournal).place("retail", 30);
    m.report(SalesAnalysis).place("retail", 40);
    m.report(StockBalance).place("retail", 50);
}

/// The organization, the period and a store of a report (all stores if blank).
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct StorePeriodParams {
    #[field(flatten)]
    pub period: PeriodParams,
    #[field(label = "Магазин", auto_fill)]
    pub store: Option<Ref<RetailStore>>,
}

/// The organization, the period and the store of a report of one store.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct OneStorePeriodParams {
    #[field(flatten)]
    pub period: PeriodParams,
    #[field(label = "Магазин", auto_fill)]
    pub store: Ref<RetailStore>,
}

/// The organization and a month of a report, and a store (all stores if blank).
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct StoreMonthParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "Місяць")]
    pub period: Period,
    #[field(label = "Магазин", auto_fill)]
    pub store: Option<Ref<RetailStore>>,
}

/// The organization and a date of a report, and a store (all stores if blank).
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct StoreDateParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "На дату")]
    pub date: Date,
    #[field(label = "Магазин", auto_fill)]
    pub store: Option<Ref<RetailStore>>,
    #[field(
        label = "Лише від'ємні залишки",
        hint = "Товари з від'ємною кількістю чи продажною вартістю — ті самі, що показник «Від'ємні залишки в магазинах»"
    )]
    pub negative_only: bool,
}

/// The stores a report covers: the one in the params or every store of the organization.
fn stores_of(ctx: &ReadCtx<'_>, org: &Id, store: Option<Ref<RetailStore>>) -> Result<Vec<Store>> {
    match store {
        Some(r) => Ok(vec![Store::load(
            ctx,
            org,
            &r,
            <StorePeriodParams as engine::typed::FieldSet>::F
                .store
                .name(),
        )?]),
        None => Store::of_org(ctx, org),
    }
}

/// The parameters of a report of one store for a period (a drill to «Товарний звіт», «Роздрібні
/// продажі за товарами»).
fn store_params(org: &Id, from: Date, to: Date, store: &Store) -> Value {
    let mut extra = serde_json::Map::new();
    extra.insert(
        <StorePeriodParams as engine::typed::FieldSet>::F
            .store
            .name()
            .into(),
        Value::String(store.id.to_string()),
    );
    std_params(org, from, to, Value::Object(extra))
}

/// The subconto `n` (1–3) of an account card: `{"subN": value}`.
fn sub(n: usize, value: &impl ToString) -> Value {
    let mut extra = serde_json::Map::new();
    extra.insert(format!("sub{n}"), Value::String(value.to_string()));
    Value::Object(extra)
}

/// The card of an account of the general ledger for a period, with its subconto (`extra`).
fn account_card(org: &Id, from: Date, to: Date, account: &str, extra: Value) -> Drill {
    let mut params = std_params(org, from, to, extra);
    params["account"] = json!(account);
    Drill::report("account_card", params)
}
