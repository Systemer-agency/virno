//! `cash.bankPayments.export {org, bankAccount, from, to, format?, documents?, encoding?}`: the
//! file of the payment instructions of a bank account for the client-bank, «1С — Клієнт банку»
//! (`ONE_C`, windows-1251) by default or CSV by the template of the bank account card (`CSV`). A
//! document marked exported before (`cash.bankPayments.setExported`) gets a warning
//! ([`crate::queries::client_bank`]). It is a read: the client marks the documents with its next
//! call, once the file has been handed over.

use engine::access::DocAction;
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::Kind;
use engine::usecase::{Access, ErrorCode};

use crate::documents::bank_payment::model::BankPayment;
use crate::queries::client_bank::{ExportParams, ExportedPayments, FileEncoding, export};
use crate::registers::bank_payment_export::ExportFormat;

engine::input! {
    #[derive(Debug)]
    pub struct BankPaymentsExportInput {
        org: ["required", "uuid"],
        bankAccount: ["required", "uuid"],
        from: ["required", "date"],
        to: ["required", "date"],
        format: ["trim", {"one_of": ExportFormat}],
        documents: {"list_of": "uuid"},
        encoding: ["trim", {"one_of": FileEncoding}],
    }
}

pub struct BankPaymentsExport;

impl Query for BankPaymentsExport {
    const NAME: &'static str = "cash.bankPayments.export";
    const DESCRIPTION: &'static str = "Вивантаження платіжних інструкцій рахунку у файл клієнт-банку: «1С — Клієнт банку» або CSV за шаблоном";
    /// The file carries the details that the «Платіжна інструкція» form prints, so it requires the
    /// same access as that print.
    const ACCESS: Access = Access::doc::<BankPayment>(DocAction::Print);
    /// No payment instruction of the account in the period, or a CSV without a template on the
    /// card of the bank account.
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::Business];
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("bankAccount", "Банківський рахунок"),
        ("format", "Формат файла"),
        ("documents", "Документи"),
        ("encoding", "Кодування CSV"),
    ];
    /// A computation over the payment instructions of the account in a period and their earlier
    /// exports. There is no receipt for an export of personal data: the module declares none
    /// (`Manifest::personal_data`), so a `Receipt::File` would record nothing.
    type Speed = SlowOnLargeData;
    type Input = BankPaymentsExportInput;
    type Output = ExportedPayments;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: BankPaymentsExportInput,
        ctx: &ReadCtx<'_>,
    ) -> Result<ExportedPayments> {
        ctx.catalog_item_of(Organization::CODE, &input.org)?;
        // saturate: without a format the method uses «1С — Клієнт банку», its default (`format?`)
        let format = input.format.map_or(ExportFormat::OneC, |f| f.get());
        let encoding = input.encoding.map(|e| e.get());
        // saturate: without an encoding the file is windows-1251, the default of the Ukrainian
        // banks (`encoding?`)
        let encoding = encoding.unwrap_or(FileEncoding::Windows1251);
        let documents = input
            .documents
            .map(|list| list.into_iter().flatten().map(Valid::into_inner).collect());
        export(
            *ctx,
            &ExportParams {
                org: *input.org,
                bank_account: *input.bank_account,
                from: *input.from,
                to: *input.to,
                format,
                documents,
                encoding,
            },
        )
    }
}
