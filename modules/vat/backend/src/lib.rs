//! VAT module (ПДВ): tax invoices and adjustments issued and received, the first event,
//! registration in ЄРПН (a deterministic simulator), the СЕА ПДВ limit, the VAT return with its
//! annexes and the clarifying calculation, and the control step of the closing.
//!
//! The standard module layout with areas (`README.md` of the crate): [`invoices`] (tax invoices and
//! adjustments, the first-event generator, ЄРПН), `return` (the VAT return, its annexes, the
//! clarifying calculation, the XML for the DPS), [`sea`] (the registration limit of п. 200¹.3 ПКУ)
//! and [`control`] (the closing step `vat.control` and the control reports), each with the same
//! inner layout. The shared parts are [`calculators`] (`vat.input_credit`), [`model`] (codes,
//! policy, parameters, rates, reason types, sources by capability), [`domain`] (pure rules),
//! [`registers`] (`vat.invoices`), [`queries`], [`ports`] (the VAT return for the closing),
//! [`usecases`] (the methods `vat.*`) and [`setup`] (the wizard step, the print sample, the
//! seeders). `lib.rs` only registers: every folder registers its own contents.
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
pub mod control;
pub mod domain;
pub mod extensions;
pub mod invoices;
pub mod model;
pub mod ports;
pub mod queries;
pub mod registers;
pub mod review;
pub mod rules;
pub mod sea;
mod sections;
pub mod setup;
pub mod usecases;
pub mod vat_return;

use engine::{Module, ModuleBuilder};

/// The `vat` module.
pub struct VatModule;

/// The VAT module's object kinds in the change journal and the change feed: the manifest names them
/// (`engine::Manifest::audit_entities`), the writer accepts them (`WriteCtx::notify`), and the
/// journal filter and `audit.kind.list` list them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum VatEntity {
    /// A VAT payer's data table (`vat.dataTable.set`).
    #[value(code = "VAT_DATA_TABLE", label = "Таблиця даних платника ПДВ")]
    DataTable,
    /// An organization's VAT return settings.
    #[value(code = "VAT_RETURN_SETTINGS", label = "Налаштування декларації з ПДВ")]
    ReturnSettings,
}
engine::audit_entities!(VatEntity);

impl Module for VatModule {
    /// The recipes of `api.guide`: tax invoices to the ЄРПН and the declaration.
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new(model::MODULE, "ПДВ")
            .audit_entities::<VatEntity>()
            .applies(
                engine::Visibility::flag(engine::ProfileFlag::VatPayer),
                "платник ПДВ",
            )
            .version(env!("CARGO_PKG_VERSION"))
            .unprinted("vat.incoming_tax_invoice", model::UNPRINTED)
            .unprinted("vat.incoming_tax_adjustment", model::UNPRINTED)
            .summary("Податкові накладні, ЄРПН, декларація")
            // These give the import VAT (trade, the customs declarations) and the explanation of
            // the liabilities in the control ratios (consignment): the sum of the contributions, or
            // none if no module in the build provides one.
            .gathers::<dyn engine::ports::ImportVat>()
            .gathers::<dyn engine::ports::VatLiabilityExplainer>()
            // These give the roles of the VAT entries: the module's tax documents provide them
            // (`ports::TaxDocumentRoles`), and the reconciliation of the return and the controls of
            // 643 / 644 read them through `engine::vat::role::RoleReader`.
            .gathers::<dyn engine::ports::VatPostingRoles>()
            // These are read through core helpers: the input VAT of a basis of an incoming tax
            // invoice (`engine::vat::input::input_rows`), the goods of a conditional supply
            // (`engine::vat::conditional::supply_rows`) and the group of a daily tax invoice
            // (`engine::vat::daily_invoice_group`).
            .gathers::<engine::vat::input::VatInputRows>()
            .gathers::<engine::vat::conditional::ConditionalSupplyRows>()
            .gathers::<engine::vat::DailyInvoiceGroups>()
            // These give the supply lines of another module's document, which become the rows of
            // its tax invoice (`engine::vat::supply::supply_lines`).
            .gathers::<engine::vat::supply::SupplyLinesOf>()
            // The declaration looks up whether its form is registered in the build
            // (`regforms::registry::find`).
            .gathers::<regforms::RegForms>()
            // The materials in the products supplied exempt, for the columns 6–9 of Д4 (a
            // provisional decision); without the production module no product contains any.
            .uses::<dyn engine::ports::ProductMaterials>()
            // This gives the assignments of the right to the goods of an advance: a registration
            // after one in the locked period charges its п. 198.5 ПКУ liabilities. Without the
            // trade module there are none.
            .uses::<dyn engine::ports::AssignedAdvances>()
            // The initial cost of an asset the liabilities of п. 199.1 ПКУ join (НП(С)БО 7 п. 8);
            // without the assets module they are an expense.
            .uses::<dyn engine::ports::AssetTaxCost>()
            .guide(include_str!("../guides/register_tax_invoices.yaml"))
            .guide(include_str!("../guides/vat_declaration.yaml"))
            .guide(include_str!("../guides/taxes_due.yaml"))
    }

    /// The folder order keeps the order of every registry: documents `vat.tax_invoice`,
    /// `vat.tax_adjustment`, `vat.incoming_tax_invoice`, `vat.incoming_tax_adjustment`,
    /// `vat.correction` (each followed by its print form); reports `vat.register_out`,
    /// `vat.register_in`, `vat.register_credit_documents` (with its print form), `vat.control`,
    /// `vat.first_event`, `vat.declaration_lines`; the DPS forms of the tax invoices, then those of
    /// the return (the order of `regforms.form.list`), before the `vat.*` methods.
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        // The title of its forms in the print sample catalog.
        m.contribute::<::print::samples::SampleGroups>(::print::samples::group("ПДВ"));
        model::register(m);
        registers::register(m);
        invoices::register(m);
        calculators::register(m);
        control::register(m);
        vat_return::register(m);
        m.notices::<rules::VatNotice>();
        m.notices::<rules::VatRunNotice>();
        m.notices::<rules::VatReturnNotice>();
        ports::register(m);
        setup::register(m);
        usecases::register(m);
        sections::register(m);
        // «Перевірка обліку»: registration deadlines for the «Потребує уваги» panel
        review::register(m);
    }
}
