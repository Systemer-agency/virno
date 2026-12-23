//! Trade module: sales and purchases, returns, sale price adjustments, debt offsets, import customs
//! declarations and settlements with counterparties.
//!
//! Standard module layout (`README.md` of the crate): `lib.rs` only registers; every folder
//! registers its own contents.
//!
//! * [`model`]: the module code, the accounts of trade postings (policy key `trade_accounts`; the
//!   settlement accounts are the core section `settlement_accounts` of `engine::settlements`), the
//!   accounts of a line by item kind, the policy section `trade` (the limitation period; the
//!   minimum VAT base has no switch, п. 188.1 ПКУ) and the choice predicates.
//! * [`extensions`]: the section «Звітність» of the core catalog `contract` (the form of Держстат
//!   № 9-ЗЕЗ).
//! * [`documents`]: `trade.customer_invoice`, `trade.sales_invoice`, `trade.customer_return`,
//!   `trade.sales_adjustment`, `trade.purchase_receipt`, `trade.supplier_return`,
//!   `trade.purchase_adjustment`, `trade.debt_offset`, `trade.refund_demand` (a buyer's
//!   foreign-currency overpayment returned in money), `trade.customs_declaration`,
//!   `trade.transport_note`, and the documents that replace a party to an obligation:
//!   `trade.debt_transfer`, `trade.claim_assignment`, `trade.succession`
//!   (`documents::common::party_change`). Each folder holds the metadata, checks, posting and print
//!   forms; `print/` registers the forms in menu order.
//! * [`registers`]: `trade.customs_vat` (VAT paid at customs, read by `mod-vat`) and
//!   `trade.services` (services bought and resold, the minimum VAT base).
//! * [`calculators`]: `trade.return_diff` (the price difference on returns to suppliers) and
//!   `trade.min_base` (Dt 949 Ct 643 and the reason-15 tax invoice for a sale below the purchase
//!   price, п. 188.1 ПКУ). [`domain`] holds their pure rules, the customs payments of a row and the
//!   aging of debts.
//! * [`rules`]: `trade.mutual_debts_offset`, `trade.offset_within_limitation`,
//!   `trade.reconciliation_act_equals_ledger`.
//! * [`closing`]: the step `trade.settlements_check` (order 45).
//! * [`reports`]: `trade.settlements` (with aging), `trade.reconciliation_act` (with its print
//!   form), `trade.sales_gross_profit`, `trade.customs_declarations`, `trade.fx_settlement_terms`
//!   (deadlines for settling export and import contracts, by the norms of [`model::norms`]),
//!   `trade.min_base`, `trade.unpaid_invoices` (unpaid invoices to customers).
//! * [`review`]: the «Потребує уваги» signals of «Продаж» and «Закупівля» (unpaid invoices, overdue
//!   debts, foreign trade settlement deadlines), built on the same reads as their reports.
//! * [`usecases`]: `settlements.balance.list`, `trade.debtOffset.calculate`,
//!   `trade.returnableQty.get` over the reads of [`queries`].
//! * [`ports`]: shops at sale prices, through the optional port `engine::stock::RetailPricing` of
//!   `mod-retail`: a receipt to such a shop goes to 282 with the markup on 285; sales, customer
//!   returns and supplier returns are rejected there.
//! * [`setup`]: the seeders and the print samples; the menu (`sections`).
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
pub mod model;
pub mod ports;
pub mod print;
pub mod queries;
pub mod registers;
pub mod reports;
pub mod review;
pub mod rules;
mod sections;
pub mod setup;
pub mod usecases;

use engine::prelude::*;

/// The `trade` module.
pub struct TradeModule;

impl Module for TradeModule {
    /// Owns the methods `trade.*` and the policy section `trade`; uses the retail prices of a shop
    /// at sale prices if the application has a provider of `RetailPricing`.
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new(model::MODULE, "Продаж і закупівля")
            .applies_to_all("купівля й продаж — у кожної організації")
            .version(env!("CARGO_PKG_VERSION"))
            .summary("Закупівля, продаж, повернення, розрахунки")
            .report_group("Торгівля")
            // The accounts of trade postings: the section `trade_accounts` of the policy record
            // (D03).
            .owns_policy_section(model::accounts::POLICY_KEY)
            .uses::<dyn engine::stock::RetailPricing>()
            // The supplier's tax invoices that a return to the supplier adjusts: the warnings on
            // their term and the buyer's supply on an old one (`documents::supplier_return`);
            // without the VAT module the concept is absent and the return posts without it. Also
            // the goods whose input VAT was compensated at the purchase, for an exempt sale
            // (`engine::vat::compensated`).
            .uses::<dyn engine::ports::PurchaseTaxInvoices>()
            // For the warning on a purchase of a nonresident's services: the refusal that the menu
            // «На підставі» gives for a tax invoice of type 14.
            .uses::<dyn engine::ports::ReverseChargeStatus>()
            // What was paid by money receipts referring to a customer invoice, for the signal and
            // the report «Рахунки покупцям без оплати»; without the money module there are no
            // payments, so nothing is paid.
            .uses::<dyn engine::ports::InvoicePayments>()
            // No `requires::<dyn CostingProvider>()`: trade only writes costing requests, which the
            // core values when a module provides the costing («Одне правило»); it neither reads the
            // estimate nor needs the provider to build.
            .guide(include_str!("../guides/post_sale.yaml"))
            .guide(include_str!("../guides/purchase_goods.yaml"))
            .guide(include_str!("../guides/receivables_payables.yaml"))
            .guide(include_str!("../guides/sales_overview.yaml"))
    }

    fn register(&self, m: &mut ModuleBuilder<'_>) {
        // ПКВ for form 9-ЗЕЗ: the `trade.pkv` set of the reference data pack.
        m.reference_sets(&[reports::stat_9zez::pkv::PKV_SET]);
        // The title of its forms in the print sample catalog.
        m.contribute::<::print::samples::SampleGroups>(::print::samples::group(
            "Продаж і закупівля",
        ));
        m.contribute::<::print::samples::Samples>(setup::samples_customs::sample());
        m.contribute::<::print::samples::Samples>(setup::samples_additional_costs::sample());
        m.contribute::<::print::samples::Samples>(setup::samples_fg7::sample());
        m.contribute::<::print::samples::Samples>(setup::samples_party_change::sample());
        m.contribute::<::print::samples::Samples>(setup::samples_split::sample());
        model::register(m);
        extensions::register(m);
        registers::register(m);
        rules::register(m);
        m.notices::<rules::TradeNotice>();
        ports::register(m);
        documents::register(m);
        calculators::register(m);
        closing::register(m);
        reports::register(m);
        review::register(m);
        print::register(m);
        usecases::register(m);
        setup::register(m);
        sections::register(m);
    }
}
