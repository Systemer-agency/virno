//! Tax invoice registers: `vat.register_out` (issued tax invoices and adjustments with their ЄРПН
//! states) and `vat.register_in` (registered incoming tax invoices and adjustments); plus
//! `vat.register_credit_documents`, the register of documents under п. 201.11-1 ПКУ (a tax credit
//! without a tax invoice), with its print form. The amounts drill down to the documents.

pub mod register_print;
pub mod vat_register_credit_documents;
pub mod vat_register_in;
pub mod vat_register_out;

use engine::ModuleBuilder;
use engine::accounting::reports::PeriodParams;
use engine::kinds::Counterparty;
use engine::prelude::*;
use engine::report::ColumnKey;
use engine::typed::{Ref, ReportParams};

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.report(vat_register_out::RegisterOut);
    m.report(vat_register_in::RegisterIn);
    m.report(vat_register_credit_documents::RegisterCreditDocuments)
        .print(register_print::CreditDocumentsRegisterForm);
}

/// A register's parameters: the organization, the period and a counterparty (blank means all
/// counterparties).
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub(crate) struct RegisterParams {
    #[field(flatten)]
    pub period: PeriodParams,
    #[field(label = "Контрагент")]
    pub counterparty: Option<Ref<Counterparty>>,
}

impl RegisterParams {
    /// The counterparty of the filter.
    pub fn counterparty(&self) -> Option<Id> {
        self.counterparty.map(|c| c.id())
    }
}

/// The columns both registers have.
pub(crate) const DATE: ColumnKey<Date> = ColumnKey::flow("date");
pub(crate) const NUMBER: ColumnKey<String> = ColumnKey::flow("number");
pub(crate) const KIND: ColumnKey<String> = ColumnKey::flow("kind");
pub(crate) const COUNTERPARTY: ColumnKey<String> = ColumnKey::flow("counterparty");
pub(crate) const BASE: ColumnKey<Amount> = ColumnKey::flow("base");
pub(crate) const VAT: ColumnKey<Amount> = ColumnKey::flow("vat");
pub(crate) const TOTAL: ColumnKey<Amount> = ColumnKey::flow("total");

/// The kind of a document in a tax invoice register.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RegisterDocKind {
    Invoice,
    DecreasingAdjustment,
    IncreasingAdjustment,
}

impl RegisterDocKind {
    /// An adjustment, decreasing or increasing.
    pub(crate) fn adjustment(decrease: bool) -> Self {
        if decrease {
            RegisterDocKind::DecreasingAdjustment
        } else {
            RegisterDocKind::IncreasingAdjustment
        }
    }

    /// «ПН», «РК (зменшення)», «РК (збільшення)».
    pub(crate) fn label(self) -> String {
        match self {
            RegisterDocKind::Invoice => "ПН",
            RegisterDocKind::DecreasingAdjustment => "РК (зменшення)",
            RegisterDocKind::IncreasingAdjustment => "РК (збільшення)",
        }
        .to_string()
    }
}
