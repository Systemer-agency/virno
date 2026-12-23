//! Retail module (`mod-retail`): retail outlets at sale prices (accounts 282/285), Z-reports of
//! PRRO, card acquiring through 333, the average trade markup percentage of П(С)БО 9 п. 22.
//!
//! Capability page: `engine/docs/help/07-retail.md`.
//!
//! Standard module layout (`README.md` of the crate): `lib.rs` only registers; every folder
//! registers its own contents.
//!
//! * [`model`]: the catalog `retail.store` (АТТ / НТТ, at sale prices or at cost), the policy
//!   section `retail`, the choice predicates, the scope of the average percentage, «Неплатник» and
//!   the module's items (the norms of natural loss are a catalog of «Склад»);
//! * [`registers`]: `retail.stock`, `retail.sales`, `retail.prices` and the rule
//!   `retail.stock_matches_ledger`;
//! * [`documents`], each with its print forms: opening balances, price setting, transfer into a
//!   store, return from a store, Z-report, count, write-off with natural loss, surplus;
//! * [`calculators`]: the markup of goods transferred into a store;
//! * [`rules`]: `retail.zero_qty_zero_sale`, `retail.markup_within_sale_value`,
//!   `retail.sales_match_ledger`;
//! * [`closing`]: `retail.checks` (26), `retail.markup` (42), `retail.transit_check` (62);
//! * [`reports`] (two with print forms), [`import`] (Z-reports of a PRRO service), [`usecases`]
//!   (`retail.*`), the menu (`sections`), the seeder and the wizard step ([`setup`]);
//! * [`domain`] holds the pure arithmetic, [`queries`] the shared reads;
//! * [`ports`]: provides `engine::stock::RetailPricing` (shops at sale prices, for trade and
//!   inventory). Requires `engine::stock::CostingProvider` (the cost of goods transferred into a
//!   store; the markup is calculated after the calculator `inventory.costing`) and
//!   `engine::ports::NaturalLossNorms` (the norms of natural loss for a count, from the catalog of
//!   «Склад»). It also defines the group of the daily tax invoice of a Z-report
//!   (`engine::vat::DailyInvoiceGroups`);
//! * [`extensions`]: a purchase received straight into a store writes the store's registers
//!   (`retail.stock`, `retail.prices`).
#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]
#![cfg_attr(
    test,
    allow(
        clippy::as_conversions,
        clippy::wildcard_enum_match_arm,
        clippy::string_slice,
        clippy::let_underscore_must_use,
        reason = "the `#[cfg(test)]` modules (X1-c): the rules guard the production code, which \
                  the build without `test` checks; clippy.toml exempts unwrap/expect/panic there"
    )
)]

pub mod calculators;
pub mod closing;
pub mod documents;
pub mod domain;
pub mod extensions;
pub mod import;
pub mod model;
pub mod ports;
mod print;
pub mod queries;
pub mod registers;
pub mod reports;
pub mod review;
pub mod rules;
mod sections;
pub mod setup;
pub mod usecases;

use engine::prelude::*;

/// The `retail` module.
pub struct RetailModule;

impl Module for RetailModule {
    /// Owns the methods `retail.*` and the policy section `retail`; provides the port of shops at
    /// sale prices (`ports`) and requires the costing port of the core (README «Порти»).
    fn manifest(&self) -> Manifest {
        Manifest::new(model::MODULE, "Роздрібна торгівля").version(env!("CARGO_PKG_VERSION"))
        .summary("Z-звіти, торгова націнка")
        // The text explains why the module has no api.guide recipe and where an agent should
        // look instead (D13).
        .without_guide("рецепта ще немає; шлях — api.module retail: звіти retail.goods_report, retail.stock_balance, retail.z_journal")
        .requires::<dyn engine::stock::CostingProvider>()
        // The norms of natural loss of a count (`documents::retail_writeoff::natural_loss`): the
        // catalog of «Склад».
        .requires::<dyn engine::ports::NaturalLossNorms>()
        // The tax invoices of «Неплатник» with their ЄРПН status in the journal of the Z-reports
        // (`reports::retail_z_journal`), when the VAT module is in the application.
        .uses::<dyn engine::ports::IssuedTaxInvoices>()
        // The numbering of the cash orders of a Z-report, when the module of the cash desk is in
        // the application (`engine::cash::OrderKind::doc_type`).
        .uses::<engine::cash::CashOrderSeries>()
        // an organization with shops
        .applies(engine::Visibility::flag(engine::ProfileFlag::HasRetail), "роздрібна торгівля")
    }

    fn register(&self, m: &mut ModuleBuilder<'_>) {
        // The title of its forms in the print sample catalog.
        m.contribute::<::print::samples::SampleGroups>(::print::samples::group(
            "Роздрібна торгівля",
        ));
        model::register(m);
        // «Точка продажу»: an analytic type over the warehouses of the kind «Роздрібний», which
        // marks the turnovers of a shop (93, 702, 902 of a café with several points). There is no
        // list of points alongside the warehouses.
        m.analytic_type(
            engine::analytics::AnalyticTypeDecl::catalog::<engine::kinds::Warehouse>(
                model::POINT_TYPE,
            )
            .label("Точка продажу", "Точки продажу")
            .choice(
                ChoiceParam::values(
                    engine::core_catalogs::WarehouseData::F.kind.name(),
                    &[engine::core_catalogs::WarehouseKind::Retail.code()],
                )
                .message("«{value}» — не роздрібний склад: точка продажу — склад магазину"),
            ),
        );
        // «Місце торгівлі» is the second analytics of 641: the retail excise is accrued and paid by
        // place of trade, the shop (ПКУ пп. 213.1.9, 214.1.4, ст. 213–216 (unverified: the
        // points)). Its value is the shop's warehouse (the same items as «Точка продажу» above),
        // and the КАТОТТГ of the place is the address on the warehouse card. An account with
        // entries keeps its subconto kinds (`engine.chart_attributes_frozen`), so the kind is in
        // the e9 chart before the launch; the Z-report with the excise and the declaration fill it
        // later. A side built from `acc::TAXES` leaves the position empty.
        m.contribute::<engine::app::ChartPatches>(engine::accounts::ChartPatch::add_subconto(
            engine::acc::TAXES.code(),
            <engine::kinds::Warehouse as engine::typed::Kind>::CODE,
        ));
        registers::register(m);
        // The document types, then their print forms (before the forms of the reports).
        documents::register(m);
        calculators::register(m);
        closing::register(m);
        reports::register(m);
        rules::register(m);
        usecases::register(m);
        sections::register(m);
        review::register(m);
        setup::register(m);
        ports::register(m);
        extensions::register(m);
    }
}
