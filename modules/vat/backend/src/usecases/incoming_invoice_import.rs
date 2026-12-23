//! `vat.incomingInvoice.import {org, files: [{fileName, base64, registrationDate?}],
//! registrationDate?, post?, createCounterparties?}`: creates the registrations
//! `vat.incoming_tax_invoice` / `vat.incoming_tax_adjustment` of suppliers' tax invoices (J1201016
//! / F1201016) and adjustments (J1201216 / F1201216) from the DPS XML, in the form M.E.Doc or the
//! Електронний кабінет exports received documents (one file, several files, a ZIP), with the
//! number, date, rows and sums of each file. It creates what `vat.incomingInvoice.check` of the
//! same files shows as «Буде створено», and, with `createCounterparties`, the sellers'
//! counterparties from the files' data. A document that is already registered is not created twice.
//! The files of a request share the bounds of one archive (`Limits::TAX_INVOICES`), and a request
//! over them is rejected as a whole (1001). Besides `CREATE` of the incoming tax invoice, the
//! import requires `POST` when it posts, `CREATE` of the counterparties when it makes them, and the
//! rights of the incoming adjustment for an adjustment file. The response holds the created
//! documents and counterparties, read after the commit, and the counts of the remaining files
//! ([`crate::invoices::import`]).

use crate::invoices::documents::IncomingTaxInvoice;
use base64::Engine as _;
use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::{DryRun, ErrorCode};

use crate::invoices::import::{self, ImportAnswer, ImportFile, ImportOptions, Imported};

engine::input! {
    #[derive(Debug)]
    pub struct IncomingImportInput {
        org: ["required", "uuid"],
        files: ["required", {"list_of_objects": {
            fileName: ["required", "trim", "string", {"max_length": 255}],
            // At most 16 MiB a file: 4 · ⌈16 777 216 / 3⌉ = 22 369 624 characters of Base64; an
            // archive in it is read within `Limits::TAX_INVOICES`.
            base64: ["required", "string", {"max_length": 22_369_624}],
            registrationDate: "date",
        }}],
        registrationDate: "date",
        post: "boolean",
        createCounterparties: "boolean",
    }
}

impl IncomingImportInput {
    /// Decodes the files from Base64 (reporting all field errors together) and returns them with
    /// the import options.
    pub(crate) fn parts(&self) -> Result<(Vec<ImportFile>, ImportOptions)> {
        let mut files = Vec::new();
        let mut errors = Vec::new();
        for (i, f) in self.files.iter().enumerate() {
            match base64::engine::general_purpose::STANDARD.decode(f.base64.trim()) {
                Ok(bytes) => files.push(ImportFile {
                    // saturate: a file without a name gets a blank name
                    name: f.file_name.clone().unwrap_or_default(),
                    bytes,
                    registration_date: f.registration_date.as_ref().map(|d| **d),
                }),
                Err(_) => errors.push(FieldError::new(
                    format!("files[{i}].base64"),
                    "Вміст файлу має бути закодовано в Base64",
                )),
            }
        }
        Error::check(errors)?;
        Ok((
            files,
            ImportOptions {
                registration_date: self.registration_date.as_ref().map(|d| **d),
                // saturate: the default of the method: the imported documents are posted
                post: self.post.unwrap_or(true),
                // saturate: the default of the method: unknown counterparties are not created
                create_counterparties: self.create_counterparties.unwrap_or(false),
            },
        ))
    }
}

/// The labels of the fields of the import and of its check.
pub(crate) const LABELS: &[(&str, &str)] = &[
    ("org", "Організація"),
    ("files", "Файли"),
    ("files.fileName", "Ім'я файлу"),
    ("files.base64", "Вміст файлу (Base64)"),
    ("files.registrationDate", "Дата реєстрації в ЄРПН"),
    ("registrationDate", "Дата реєстрації в ЄРПН"),
    ("post", "Провести документи"),
    ("createCounterparties", "Створити контрагентів з даних ПН"),
];

pub struct IncomingInvoiceImport;

impl Command for IncomingInvoiceImport {
    const NAME: &'static str = "vat.incomingInvoice.import";
    /// Creates the registrations of the incoming tax invoices: requires `CREATE` of the type, and
    /// further rights depending on what the request asks for ([`import::import`]).
    const ACCESS: Access = Access::doc::<IncomingTaxInvoice>(DocAction::Create);
    const DESCRIPTION: &'static str = "Імпорт вхідних ПН і РК з XML ДПС (M.E.Doc, Е-кабінет): реєстрації з номером, датою, рядками й сумами, без повторів";
    const LABELS: &'static [(&'static str, &'static str)] = LABELS;
    /// No such organization (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        requires: &["vat.incomingInvoice.check"],
        next: &["doc.list"],
        ..engine::usecase::Workflow::NONE
    };
    /// The created registrations book the tax credit.
    const EFFECT: WriteEffect = WriteEffect::Ledger;
    const DRY_RUN: DryRun = DryRun::Person;
    type Input = IncomingImportInput;
    /// The created documents and counterparties; [`import::answer`] builds the response.
    type Output = Imported;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<ImportAnswer>()
    }

    fn respond(&self, done: &Imported, ctx: &dyn InteractiveReads) -> Result<Value> {
        Ok(serde_json::to_value(import::answer(ctx, done)?)?)
    }

    fn execute(&self, input: IncomingImportInput, ctx: &mut WriteCtx<'_>) -> Result<Imported> {
        let (files, opts) = input.parts()?;
        import::import(ctx, &input.org, &files, &opts)
    }
}
