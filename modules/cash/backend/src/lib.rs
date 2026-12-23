//! Cash module «Банк і каса»: bank accounts and cash desks on top of the core service «Гроші»
//! ([`engine::cash`]: the catalogs `bank_account` and `cash_desk`, the register `cash`, the
//! numbering of cash orders), together with the core's settlements, currency and accountable
//! persons (`engine::{settlements, fx, accountable}`).
//!
//! Standard module layout (`README.md` of the crate): `lib.rs` only registers; every folder
//! registers its own contents.
//!
//! * [`model`]: the operations of the money documents with their cash-flow items, the policy
//!   section `cash` (the controls of Положення НБУ № 148, Закон № 2473-VIII).
//! * [`documents`], each with its print forms (Art. 9 of Law 996-XIV): «Надходження на банківський
//!   рахунок» `cash.bank_receipt`, «Списання з банківського рахунку» `cash.bank_payment`,
//!   «Прибутковий / Видатковий касовий ордер» `cash.receipt` / `cash.expense` (these share the
//!   implementation `money_common`; each type has a folder with its spec and print form),
//!   «Авансовий звіт» `cash.advance_report`, «Купівля / Продаж валюти» `cash.currency_purchase` /
//!   `cash.currency_sale`.
//! * [`rules`]: rules over the books from Положення НБУ № 148 and ПКУ пп. 170.9.2, built on the
//!   core templates (`cash.desk_limit`, `cash.settlement_limit`,
//!   `cash.accountable_report_before_next`, `cash.accountable_overdue_is_income`).
//! * [`closing`]: the step «Контроль банку і каси» `cash.control` (order 5, diagnostics only).
//!   [`domain`] holds the daily limit on cash settlements, [`queries`] the reads shared by the
//!   documents, the step, the reports and the use cases.
//! * [`review`]: the «Потребує уваги» indicators of the workplace «Банк і каса» (the cash limit,
//!   advances without a report, missing exchange rates), counted by the same functions as the rules
//!   and queries they represent.
//! * [`reports`] (`cash.book`, `cash.bank_statement`, `cash.settlements_limit`,
//!   `cash.accountable_unreported`); the bank statement import ([`statement`]:
//!   `cash.bankStatement.preview`, `cash.bankStatement.import`); the RPC methods `cash.*`
//!   ([`usecases`]), including the export of payment instructions to the client-bank
//!   `cash.bankPayments.export` with its register [`registers`] and the CSV template on the bank
//!   account card [`extensions`]; the menu (`sections`); the seeders ([`setup`]).
//! * [`ports`]: the module consumes `DebtSettlement` (the finance module) and `BudgetPayee` (the
//!   payee of a local tax), both optional. Whatever another module adds to a payment (fields,
//!   checks, movements) is that module's extension.
//!
//! When the trade module is in the build, these documents can be created «на підставі» its
//! documents (`trade.customer_invoice`, `trade.sales_invoice`, `trade.purchase_receipt`); the
//! sources are optional.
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

pub mod closing;
pub mod documents;
pub mod domain;
pub mod extensions;
pub mod model;
pub mod ports;
mod print;
pub mod queries;
pub mod registers;
pub mod reports;
mod review;
pub mod rules;
mod sections;
pub mod setup;
pub mod statement;
pub mod usecases;

use engine::prelude::*;

pub use model::ops::{Direction, Op};

/// The `cash` module.
pub struct CashModule;

/// The kinds of bank and cash objects in the change journal and the change feed: the manifest
/// declares them (`engine::Manifest::audit_entities`), the writer takes them (`WriteCtx::notify`),
/// and the journal filter and `audit.kind.list` list them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum CashEntity {
    /// A bank statement imported into an account.
    #[value(code = "CASH_BANK_STATEMENT", label = "Банківська виписка")]
    BankStatement,
}
engine::audit_entities!(CashEntity);

impl Module for CashModule {
    /// Uses these ports when another module provides them: financial contracts, the payee of a
    /// local tax, incoming tax invoices (the control of the supplier's invoice) and wages paid (the
    /// purpose of a payment). See README «Порти».
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new(model::MODULE, "Банк і каса")
            .audit_entities::<CashEntity>()
            .applies_to_all("банк і каса є в кожної організації")
            .version(env!("CARGO_PKG_VERSION"))
            .unprinted("cash.bank_receipt", model::UNPRINTED)
            .summary("Банк, каса, виписки, підзвітні особи")
            .report_group("Грошові кошти")
            .uses::<dyn engine::ports::DebtSettlement>()
            .uses::<dyn engine::ports::BudgetPayee>()
            .uses::<dyn engine::ports::PurchaseTaxInvoices>()
            .uses::<dyn engine::ports::WagePayments>()
            .guide(include_str!("../guides/receive_payment.yaml"))
            .guide(include_str!("../guides/import_bank_statement.yaml"))
            .guide(include_str!("../guides/cash_position.yaml"))
            .guide(include_str!("../guides/counterparty_payments.yaml"))
    }

    fn register(&self, m: &mut ModuleBuilder<'_>) {
        // The title of its forms in the print sample catalog.
        m.contribute::<::print::samples::SampleGroups>(::print::samples::group("Банк і каса"));
        m.contribute::<::print::samples::Samples>(setup::samples::sample());
        model::register(m);
        documents::register(m);
        registers::register(m);
        extensions::register(m);
        reports::register(m);
        ports::register(m);
        closing::register(m);
        rules::register(m);
        review::register(m);
        print::register(m);
        statement::usecases::register(m);
        usecases::register(m);
        sections::register(m);
        setup::register(m);
    }
}
