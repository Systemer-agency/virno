//! The JSON-RPC methods of the VAT module (`vat.*`) as use cases.

mod complaint_fill;
mod correction_fill;
mod correction_plan_get;
mod data_table_get;
mod data_table_set;
mod deadline_list;
mod deadline_totals_get;
mod declaration_get;
mod declaration_settings_get;
mod declaration_settings_set;
mod erpn_explain;
mod erpn_receipt_list;
mod erpn_record;
mod erpn_register_by_buyer;
mod erpn_status_list;
mod erpn_status_totals_get;
mod erpn_submit;
mod filed_declaration_list;
mod incoming_invoice_check;
mod incoming_invoice_fill;
mod incoming_invoice_import;
mod registration_limit_get;
mod share_recalculation_fill;
mod tax_invoice_generate;

pub use complaint_fill::ComplaintFill;
pub use correction_fill::CorrectionFill;
pub use correction_plan_get::{CorrectionPlanGet, CorrectionPlanInput};
pub use data_table_get::{DataTableGet, DataTableGetInput};
pub use data_table_set::{DataTableSet, DataTableSetInput};
pub use deadline_list::{DeadlineList, DeadlinesInput};
pub use deadline_totals_get::DeadlineTotalsGet;
pub use declaration_get::{DeclarationGet, VatDeclarationInput};
pub use declaration_settings_get::{DeclarationSettingsGet, ReturnSettingsGetInput};
pub use declaration_settings_set::{DeclarationSettingsSet, ReturnSettingsSetInput};
pub use erpn_explain::{ErpnExplain, ErpnExplainInput};
pub use erpn_receipt_list::{ErpnHistoryInput, ErpnReceiptList};
pub use erpn_record::{ErpnRecord, ErpnRecordInput};
pub use erpn_register_by_buyer::ErpnRegisterByBuyer;
pub use erpn_status_list::{ErpnStatusInput, ErpnStatusList};
pub use erpn_status_totals_get::ErpnStatusTotalsGet;
pub use erpn_submit::{ErpnSubmit, ErpnSubmitInput};
pub use filed_declaration_list::{FiledDeclarationList, FiledReturn, FiledReturnsInput};
pub use incoming_invoice_check::IncomingInvoiceCheck;
pub use incoming_invoice_fill::IncomingInvoiceFill;
pub use incoming_invoice_import::{IncomingImportInput, IncomingInvoiceImport};
pub use registration_limit_get::{RegistrationLimitGet, SeaBalanceInput};
pub use share_recalculation_fill::ShareRecalculationFill;
pub use tax_invoice_generate::{GenerateTaxInvoicesInput, TaxInvoiceGenerate};

use engine::ModuleBuilder;
use engine::prelude::*;

/// `vat.incomingInvoice.fill {doc}`: the «Заповнити за надходженням» command of the incoming tax
/// invoice registration form.
pub const INCOMING_INVOICE_FILL: &str = "vat.incomingInvoice.fill";

/// `vat.complaint.fill {doc}`: the «Заповнити» command of the «Заява зі скаргою (Д6)» form; the
/// form runs it on a new draft (`onNew`).
pub const COMPLAINT_FILL: &str = "vat.complaint.fill";

/// `vat.shareRecalculation.fill {doc}`: «Заповнити» of the annual share recalculation; the form
/// runs it on a new draft (`onNew`).
pub const SHARE_RECALC_FILL: &str = "vat.shareRecalculation.fill";

/// `vat.correction.fill {doc}`: «Заповнити» of the clarifying calculation (needs its period).
pub const CORRECTION_FILL: &str = "vat.correction.fill";

/// The result of a document form's fill command: the document recalculated but not saved, exactly
/// as `doc.get` returns it. The metadata of its type describes the body of a document, so this type
/// keeps the JSON as it is.
#[derive(Debug, Clone, PartialEq, serde::Serialize, schemars::JsonSchema)]
#[serde(transparent)]
pub struct FilledDocument(pub Value);

/// Labels of the params of the ЄРПН methods.
pub(crate) const ERPN_LABELS: &[(&str, &str)] = &[
    ("id", "Податкова накладна / розрахунок коригування"),
    ("date", "Дата подання"),
    ("text", "Текст пояснення"),
];

/// 1004 unless `org` is an organization.
pub(crate) fn require_org(ctx: &dyn engine::BoundedReads, org: &Id) -> Result<()> {
    ctx.catalog_item_of("organization", org).map(|_| ())
}

pub fn register(m: &mut ModuleBuilder<'_>) {
    // The registration deadline lines are read ready-made (M3 Memo).
    m.memo(crate::invoices::registers::erpn::deadline_lines::memo_kind());
    m.usecase(TaxInvoiceGenerate)
        .usecase(IncomingInvoiceFill)
        .usecase(ComplaintFill)
        .usecase(ShareRecalculationFill)
        .usecase(CorrectionFill)
        .usecase(IncomingInvoiceCheck)
        .usecase(IncomingInvoiceImport)
        .usecase(ErpnSubmit)
        .usecase(ErpnExplain)
        .usecase(ErpnRegisterByBuyer)
        .usecase(ErpnRecord)
        .usecase(ErpnReceiptList)
        .usecase(ErpnStatusList)
        .usecase(ErpnStatusTotalsGet)
        .usecase(DeadlineList)
        .usecase(DeadlineTotalsGet)
        .usecase(DataTableGet)
        .usecase(DataTableSet)
        .usecase(RegistrationLimitGet)
        .usecase(DeclarationGet)
        .usecase(CorrectionPlanGet)
        .usecase(FiledDeclarationList)
        .usecase(DeclarationSettingsGet)
        .usecase(DeclarationSettingsSet);
}
