//! `cash.bankPayments.setExported {org, format, documents}`: marks the payment instructions of a
//! client-bank file (`cash.bankPayments.export`) as exported today in the format of the file. The
//! client calls it once the file has been handed over, and the next export warns «вже вивантажено»
//! ([`crate::queries::client_bank::mark_exported`]).

use engine::access::DocAction;
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::Kind;
use engine::usecase::{Access, ErrorCode};

use crate::documents::bank_payment::model::BankPayment;
use crate::queries::client_bank::mark_exported;
use crate::registers::bank_payment_export::ExportFormat;

engine::input! {
    #[derive(Debug)]
    pub struct BankPaymentsSetExportedInput {
        org: ["required", "uuid"],
        format: ["required", {"one_of": ExportFormat}],
        documents: ["required", {"list_of": "uuid"}],
    }
}

pub struct BankPaymentsSetExported;

impl Command for BankPaymentsSetExported {
    const NAME: &'static str = "cash.bankPayments.setExported";
    const DESCRIPTION: &'static str =
        "Позначити платіжні інструкції вивантаженими у файл клієнт-банку";
    /// The mark changes the state of the documents (the next export's «вже вивантажено»), so it
    /// needs the right to edit the payment instruction. The file itself is a print
    /// (`cash.bankPayments.export`).
    const ACCESS: Access = Access::doc::<BankPayment>(DocAction::Edit);
    /// No such organization (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("format", "Формат файла"), ("documents", "Документи")];
    /// Writes a record to the register of exports to the bank.
    const EFFECT: WriteEffect = WriteEffect::Reporting;
    /// The audit journal group of an export to the bank: «Звітність».
    const AUDIT_KIND: Option<engine::audit::AuditKind> = Some(engine::audit::AuditKind::Reporting);
    /// The receipt is the answer: the documents marked.
    type Input = BankPaymentsSetExportedInput;
    type Output = Vec<Id>;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: BankPaymentsSetExportedInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<Vec<Id>> {
        ctx.read().catalog_item_of(Organization::CODE, &input.org)?;
        let format = input.format.get();
        let documents: Vec<Id> = input
            .documents
            .into_iter()
            .flatten()
            .map(Valid::into_inner)
            .collect();
        mark_exported(ctx, &input.org, format, &documents)
    }
}
