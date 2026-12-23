//! Exports the payment instructions of a bank account into a file for the client-bank
//! (`cash.bankPayments.export`). The file holds the account's «Списання з банківського рахунку»
//! documents of the period (or the chosen ones), each with the details its «Платіжна інструкція»
//! form prints (п. 37 розд. II Інструкції НБУ № 163:
//! [`crate::documents::bank_payment::print::payment_instruction::instruction`]). The formatters of
//! [`crate::domain::client_bank`] write it in the «1С — Клієнт банку» format (windows-1251) by
//! default, or as CSV by the template of the bank account card
//! ([`crate::extensions::bank_account`]). Producing the file only reads ([`export`]). Marking its
//! documents «вивантажено» in the register `cash.bank_payment_export` is a separate write
//! ([`mark_exported`], `cash.bankPayments.setExported`) that the client makes after the file has
//! been handed over; a document already marked is exported again with a warning.

use crate::rules::notices::CashNotice;
use base64::Engine as _;
use engine::notice::{Notice, Notices};
use engine::prelude::*;
use engine::typed::{AnyDocRef, InfoRecordValue};
use schemars::JsonSchema;
use serde::Serialize;

use crate::documents::BANK_PAYMENT;
use crate::documents::bank_payment::model::BankPaymentHeader;
use crate::documents::bank_payment::print::payment_instruction::{Instruction, Side, instruction};
use crate::domain::client_bank::{
    self, FileHeader, Party, PaymentOrder, SECTION, parse_template, windows_1251,
};
use crate::extensions::bank_account::csv_template;
use crate::registers::bank_payment_export::{
    EXPORT_REGISTER, ExportFormat, ExportRecord, last_export,
};

/// The program that writes the file (`Отправитель` of `1CClientBankExchange`).
const SENDER: &str = "chekchek";

pub use engine::platform::encoding::FileEncoding;

/// What to export.
#[derive(Debug, Clone)]
pub struct ExportParams {
    pub org: Id,
    pub bank_account: Id,
    pub from: Date,
    pub to: Date,
    pub format: ExportFormat,
    /// The documents to export; `None` means every payment instruction of the account in the
    /// period.
    pub documents: Option<Vec<Id>>,
    /// The encoding of a CSV file (the file «1С — Клієнт банку» is always windows-1251).
    pub encoding: FileEncoding,
}

/// A payment instruction of the file.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExportedPayment {
    /// The document «Списання з банківського рахунку».
    pub document: Id,
    /// The kind of the section of the file (`Платежное поручение`).
    pub section: String,
    pub number: String,
    pub date: Date,
    pub amount: Amount,
    pub payer_name: String,
    /// ЄДРПОУ / РНОКПП of the payer.
    pub payer_edrpou: String,
    pub payer_iban: String,
    pub payer_bank: String,
    pub payee_name: String,
    /// ЄДРПОУ / РНОКПП of the payee.
    pub payee_edrpou: String,
    pub payee_iban: String,
    pub payee_bank: String,
    pub purpose: String,
    /// The day of the previous export of the document, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exported_before: Option<Date>,
}

/// The file for the client-bank.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExportedPayments {
    /// `ONE_C` or `CSV`.
    pub format: String,
    /// `windows-1251` or `UTF-8`.
    pub encoding: String,
    /// The name to save the file under.
    pub file_name: String,
    /// The bytes of the file in its encoding, base64.
    pub content: String,
    /// The text of the file.
    pub text: String,
    pub documents: Vec<ExportedPayment>,
    /// Notices of the `cash` catalogue (`crate::rules::notices`): a document exported before, a
    /// payee without an account, a document without an amount. Each names its document in its text.
    /// A response's field of warnings is `Notices`.
    pub warnings: Notices,
}

fn party(s: &Side) -> Party {
    Party {
        name: s.name.clone(),
        code: s.code.clone(),
        iban: s.iban.clone(),
        bank: s.bank.clone(),
    }
}

/// The documents to export: the chosen ones of the account, otherwise the account's payment
/// instructions in the period (not marked for deletion), ordered by date and number.
fn documents(ctx: &ReadCtx<'_>, p: &ExportParams) -> Result<Vec<Document>> {
    let mut f = DocFilter {
        org: Some(p.org),
        types: Some(vec![BANK_PAYMENT.code.to_string()]),
        from: Some(p.from),
        to: Some(p.to),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    };
    f.where_
        .push(BankPaymentHeader::K.bank_account.is(p.bank_account));
    let mut docs = ctx.all_documents(&f)?;
    if let Some(chosen) = &p.documents {
        docs.retain(|d| chosen.contains(&d.id));
    }
    Ok(docs)
}

/// The title of a document in the warnings («Списання з банківського рахунку СР-000001 від …»).
fn title(ctx: &ReadCtx<'_>, doc: &Document) -> Result<String> {
    Ok(match ctx.document_title(&doc.id)? {
        Some(t) => t,
        None => format!(
            "{} № {} від {}",
            BANK_PAYMENT.label,
            doc.number,
            kernel::format_date_ua(doc.date)
        ),
    })
}

/// Exports the payment instructions (see the module docs); records nothing.
pub fn export(read: ReadCtx<'_>, p: &ExportParams) -> Result<ExportedPayments> {
    let today = read.today();
    let account = read
        .catalog_item_opt(&p.bank_account)?
        .ok_or_else(|| Error::field("bankAccount", "Банківський рахунок не знайдено"))?;
    if p.to < p.from {
        return Err(Error::field("to", "Кінець періоду раніший за початок"));
    }
    let print = PrintCtx::new(read);
    let mut orders = Vec::new();
    let mut out = Vec::new();
    let mut warnings = Notices::default();
    for doc in documents(&read, p)? {
        let Instruction {
            number,
            currency,
            payer,
            payee,
            amount,
            purpose,
            ..
        } = instruction(&print, &doc)?;
        if currency != engine::info::UAH {
            return Err(Error::business(format!(
                "Рахунок «{}» у валюті {currency}: у клієнт-банк вивантажуються платіжні інструкції в гривні (платіжні інструкції у валюті — за Положенням НБУ № 216, друкованою формою)",
                account.name
            )));
        }
        let name = title(&read, &doc)?;
        if !amount.amount().is_positive() {
            warnings.put(Notice::new(
                CashNotice::ExportAmountBlank,
                format!("{name}: сума не заповнена — документ не вивантажено"),
            ));
            continue;
        }
        if payee.iban.trim().is_empty() {
            warnings.put(
                Notice::new(
                    CashNotice::ExportPayeeIbanBlank,
                    format!(
                        "{name}: не заповнено рахунок отримувача (IBAN) — банк не прийме платіжну інструкцію"
                    ),
                ),
            );
        }
        let before = last_export(&read, &p.org, AnyDocRef(doc.id))?;
        if let Some((day, format)) = before {
            let how = match format {
                Some(f) => format!(" ({})", f.label()),
                None => String::new(),
            };
            warnings.put(Notice::new(
                CashNotice::ExportAlreadyExported,
                format!(
                    "{name}: вже вивантажено {}{how}",
                    kernel::format_date_ua(day)
                ),
            ));
        }
        let order = PaymentOrder {
            number,
            date: doc.date,
            amount: amount.amount(),
            payer: party(&payer),
            payee: party(&payee),
            purpose,
        };
        out.push(ExportedPayment {
            document: doc.id,
            section: SECTION.to_string(),
            number: order.number.clone(),
            date: order.date,
            amount: order.amount,
            payer_name: order.payer.name.clone(),
            payer_edrpou: order.payer.code.clone(),
            payer_iban: order.payer.iban.clone(),
            payer_bank: order.payer.bank.clone(),
            payee_name: order.payee.name.clone(),
            payee_edrpou: order.payee.code.clone(),
            payee_iban: order.payee.iban.clone(),
            payee_bank: order.payee.bank.clone(),
            purpose: order.purpose.clone(),
            exported_before: before.map(|(day, _)| day),
        });
        orders.push(order);
    }
    let Some(first) = orders.first() else {
        return Err(Error::business(format!(
            "З рахунку «{}» за {} – {} немає платіжних інструкцій для вивантаження",
            account.name,
            kernel::format_date_ua(p.from),
            kernel::format_date_ua(p.to)
        )));
    };
    let account_iban = first.payer.iban.clone();
    let (text, encoding, file_name) = match p.format {
        ExportFormat::OneC => {
            let header = FileHeader {
                sender: SENDER.to_string(),
                created: today,
                from: p.from,
                to: p.to,
                account: account_iban,
            };
            (
                client_bank::one_c(&header, &orders),
                FileEncoding::Windows1251,
                "1c_to_kl.txt".to_string(),
            )
        }
        ExportFormat::Csv => {
            let columns = parse_template(&csv_template(&account)?)
                .map_err(|e| Error::business(format!("Картка рахунку «{}»: {e}", account.name)))?;
            (
                client_bank::csv(&columns, &orders),
                p.encoding,
                format!("payments_{}_{}.csv", p.from, p.to),
            )
        }
    };
    let bytes = match encoding {
        FileEncoding::Windows1251 => windows_1251(&text).map_err(|c| {
            Error::business(format!(
                "Символ «{c}» не можна записати в кодуванні windows-1251: виправте призначення платежу чи назви в документах{}",
                if p.format == ExportFormat::Csv { " або оберіть для CSV кодування UTF-8" } else { "" }
            ))
        })?,
        FileEncoding::Utf8 => text.as_bytes().to_vec(),
    };
    Ok(ExportedPayments {
        format: p.format.code().to_string(),
        encoding: encoding.code().to_string(),
        file_name,
        content: base64::engine::general_purpose::STANDARD.encode(&bytes),
        text,
        documents: out,
        warnings,
    })
}

/// Marks the organization's payment instructions `documents` as exported in `format` today
/// (`cash.bankPayments.setExported`). This writes the record of the register
/// `cash.bank_payment_export` that the next export reads for its warning «вже вивантажено». Every
/// document must be a payment instruction of the organization. Returns the marked documents.
pub fn mark_exported(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    format: ExportFormat,
    documents: &[Id],
) -> Result<Vec<Id>> {
    let today = ctx.app().today();
    let mut errors = Vec::new();
    for (i, id) in documents.iter().enumerate() {
        let ok = ctx
            .read()
            .document_opt(id)?
            .is_some_and(|d| d.org == *org && d.doc_type == BANK_PAYMENT.code);
        if !ok {
            errors.push(FieldError::new(
                format!("documents[{i}]"),
                "Документ не є платіжною інструкцією цієї організації",
            ));
        }
    }
    Error::check(errors)?;
    let mut marked = Vec::with_capacity(documents.len());
    for id in documents {
        if marked.contains(id) {
            continue;
        }
        let record = ExportRecord {
            doc: AnyDocRef(*id),
            format: Some(format),
        };
        let dims: Vec<String> = record.dims().into_iter().flatten().collect();
        let dims: Vec<&str> = dims.iter().map(String::as_str).collect();
        ctx.set_info(
            EXPORT_REGISTER,
            Some(org),
            today,
            &dims,
            record.value(),
            None,
        )?;
        marked.push(*id);
    }
    Ok(marked)
}
