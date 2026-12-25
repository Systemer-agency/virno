//! Import of the tax invoices and adjustments of suppliers from the electronic documents of the
//! DPS: the check of the files (`vat.incomingInvoice.check`, a read — [`check`]) and the import that
//! creates what the check showed (`vat.incomingInvoice.import` — [`import`]): the XML of J1201016 / F1201016 «Податкова накладна» and
//! J1201216 / F1201216 «Розрахунок коригування» (форма й Порядок заповнення — наказ Мінфіну від
//! 31.12.2015 № 1307; формат — наказ № 729), as M.E.Doc gives the received documents out in the
//! format «Для подачі в контролюючий орган» or the Електронний кабінет in its ZIP — one file, several
//! files or a ZIP of them.
//!
//! For every file: the encoding and the XSD of its form (`regforms`), the buyer is the organization
//! (its ІПН), the seller is found by its ІПН among the counterparties (or proposed from the data of
//! the file, created on request), the document — `vat.incoming_tax_invoice` or
//! `vat.incoming_tax_adjustment` — is created with the number, the date of drawing up, the rows and the
//! sums of the file. The file of a tax invoice holds no registration number or date in ЄРПН (the
//! schema has no such element), so the date of the registration comes with the request (from the
//! receipt in M.E.Doc). A purchase of the supplier with the same sum is linked to the tax invoice as
//! its basis — a purchase of goods and services in the field «Документ надходження», a receipt of
//! non-current assets as the base «на підставі»; the others are offered. A document already
//! registered (the same number of ЄРПН, date and seller's ІПН; «ВН-00807» typed by hand is the
//! number 807 of the file — [`InvoiceNumber`]) is not created twice; one with another number but
//! the same supplier, date and sum is named in a warning.
//!
//! The analysis of a file ([`analyse_one`]) is one read for both: the check shows its rows with
//! the outcome the import would have (`READY` — «Буде створено»), the import runs it again under
//! the writer and creates the counterparty and the document it planned.

use crate::model::settings::IMPORT_MATCH_WINDOW_DAYS;
use crate::registers::vat_invoices::InvoiceKind;
use chrono::NaiveDate;
use engine::prelude::*;
use regforms::PreviousForm;
use schemars::JsonSchema;
use serde::Serialize;

use engine::access::{CatAction, DocAction, Perm};
use engine::core_catalogs::{ContractData, CounterpartyData, CounterpartyKind, OrganizationData};
use engine::kinds::{Contract, Counterparty, Organization};
use engine::typed::{Kind, Ref, TypedRow};

use crate::domain::invoice_number::{InvoiceNumber, SameNumber};
use crate::invoices::documents::common::Registered;
use crate::invoices::documents::incoming_tax_adjustment::IncomingTaxAdjustmentHeader;
use crate::invoices::documents::incoming_tax_invoice::{
    IncomingTaxInvoiceHeader, awaits, credit_state, drawing_month_open,
};
use crate::invoices::documents::rows::{self as doc_rows, InvoiceTotals, ROWS};
use crate::invoices::documents::{
    INCOMING, INCOMING_ADJUSTMENT, IncomingTaxAdjustment, IncomingTaxInvoice,
};
use crate::model::codes::AdjustmentKind;
use crate::model::rates::{money, ua_date};
use crate::model::sources::{GOODS_RECEIPT, PURCHASE};
use crate::rules::VatRunNotice;
use engine::notice::{Notice, Notices};

mod form;
use form::*;

/// A file to import.
#[derive(Debug, Clone)]
pub struct ImportFile {
    pub name: String,
    pub bytes: Vec<u8>,
    /// The ЄРПН registration date of the document(s) in this file.
    pub registration_date: Option<NaiveDate>,
}

/// The options of an import.
#[derive(Debug, Clone, Copy)]
pub struct ImportOptions {
    /// The ЄРПН registration date for the files that do not give their own.
    pub registration_date: Option<NaiveDate>,
    /// Post the documents (a document that cannot be posted is left as a draft).
    pub post: bool,
    /// Create the counterparty of a seller not found by its ІПН from the data of the file.
    pub create_counterparties: bool,
}

/// What the import does with a file (the check of `vat.incomingInvoice.check`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "VatImportOutcome")]
pub enum ImportOutcome {
    /// The import creates the document (and the counterparty of `proposal` with
    /// `createCounterparties`).
    Ready,
    /// The document is registered already: nothing is created.
    Exists,
    /// The seller is not among the counterparties: create it (`proposal`) or import with
    /// `createCounterparties`.
    NeedsCounterparty,
    /// No ЄРПН registration date: enter it and import the file again.
    NeedsDate,
    /// The file is not a tax invoice or an adjustment of the organization, or does not pass the
    /// XSD.
    Error,
}

impl ImportOutcome {
    pub fn label(self) -> &'static str {
        match self {
            ImportOutcome::Ready => "Буде створено",
            ImportOutcome::Exists => "Уже є",
            ImportOutcome::NeedsCounterparty => "Немає контрагента",
            ImportOutcome::NeedsDate => "Немає дати реєстрації",
            ImportOutcome::Error => "Помилка",
        }
    }
}

/// The counterparty proposed from the data of the file.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "VatImportCounterparty")]
pub struct CounterpartyProposal {
    pub name: String,
    pub full_name: String,
    pub ipn: String,
    pub edrpou: String,
    /// `LEGAL` for an ЄДРПОУ, `FOP` for a РНОКПП (`HKS` of the file).
    pub kind: String,
}

/// A purchase that may be the basis of the imported tax invoice.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "VatImportPurchase")]
pub struct PurchaseCandidate {
    pub id: Id,
    #[serde(rename = "id$")]
    pub repr: String,
    pub date: NaiveDate,
    pub total: Amount,
}

/// One document of the import (a ZIP gives one row per file inside it).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "VatImportRow")]
pub struct ImportRow {
    /// The file (`archive.zip/inner.xml` for a file of a ZIP).
    pub file: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub form: Option<String>,
    /// A tax invoice or an adjustment.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<InvoiceKind>,
    /// The seller's document number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    /// The date the seller drew it up.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<NaiveDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seller: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seller_ipn: Option<String>,
    /// The sum with VAT; for an adjustment, with the sign of the change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<Amount>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vat: Option<Amount>,
    pub outcome: ImportOutcome,
    pub outcome_label: String,
    /// The document found registered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc_id: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc_number: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counterparty: Option<Id>,
    #[serde(rename = "counterparty$", skip_serializing_if = "Option::is_none")]
    pub counterparty_repr: Option<String>,
    /// The purchase linked as the basis of the tax invoice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purchase: Option<Id>,
    #[serde(rename = "purchase$", skip_serializing_if = "Option::is_none")]
    pub purchase_repr: Option<String>,
    /// Purchases of the supplier that may be the basis when none is linked.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub purchase_candidates: Vec<PurchaseCandidate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proposal: Option<CounterpartyProposal>,
    /// The credit state of the created tax invoice («Не підтверджена обліковими даними»).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<engine::BusinessState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Differences between the file and the document, the warnings of the document.
    #[serde(skip_serializing_if = "Notices::is_empty")]
    pub warnings: Notices,
}

impl ImportRow {
    pub(super) fn new(file: &str) -> ImportRow {
        ImportRow {
            file: file.to_string(),
            form: None,
            kind: None,
            number: None,
            date: None,
            seller: None,
            seller_ipn: None,
            total: None,
            vat: None,
            outcome: ImportOutcome::Error,
            outcome_label: String::new(),
            doc_id: None,
            doc_number: None,
            counterparty: None,
            counterparty_repr: None,
            purchase: None,
            purchase_repr: None,
            purchase_candidates: Vec::new(),
            proposal: None,
            state: None,
            message: None,
            warnings: Notices::default(),
        }
    }

    pub(super) fn done(mut self, outcome: ImportOutcome, message: Option<String>) -> ImportRow {
        self.outcome = outcome;
        self.outcome_label = outcome.label().to_string();
        if message.is_some() {
            self.message = message;
        }
        self
    }
}

/// The result of checking the files: a row per document and counters of what the import would do.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "VatImportCheck")]
pub struct CheckResult {
    pub rows: Vec<ImportRow>,
    /// Documents the import creates.
    pub ready: usize,
    /// Documents registered before.
    pub existing: usize,
    /// Files waiting for a counterparty or a date.
    pub pending: usize,
    pub errors: usize,
    pub message: String,
}

engine::receipt! {
    /// What the import created: the documents (in the order of the files), the counterparties made
    /// from the data of the files and counters of the files it skipped. It also holds what the
    /// import found under the writer: the warnings of each created document, in the order of
    /// `documents` (a document not posted, its sums against the file, the warnings of the
    /// document), and the notices of the files it could not create (`fileNotices`).
    pub struct Imported {
        pub documents: Vec<Id>,
        pub counterparties: Vec<Id>,
        pub existing: usize,
        pub pending: usize,
        pub errors: usize,
        pub document_notices: Vec<engine::usecase::Notices>,
        pub file_notices: engine::usecase::Notices,
    }
}

/// A document the import created ([`ImportAnswer`]).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "VatImportedDocument")]
pub struct ImportedDocument {
    pub id: Id,
    #[serde(rename = "type")]
    pub doc_type: String,
    /// A tax invoice or an adjustment.
    pub kind: InvoiceKind,
    pub number: String,
    /// The date of the document ([`document_date`]).
    pub date: NaiveDate,
    pub posted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supplier_number: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supplier_date: Option<NaiveDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counterparty: Option<Id>,
    #[serde(rename = "counterparty$", skip_serializing_if = "Option::is_none")]
    pub counterparty_repr: Option<String>,
    /// The purchase linked as the basis of the tax invoice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purchase: Option<Id>,
    /// The sums of the document; for an adjustment, absolute values, as the document keeps them.
    pub total: Amount,
    pub vat: Amount,
    /// The credit state of the tax invoice («Не підтверджена обліковими даними»).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<engine::BusinessState>,
    /// What the import found: the document not posted, its sums against the file, and the warnings
    /// of the document (with their own codes).
    #[serde(skip_serializing_if = "Notices::is_empty")]
    pub warnings: Notices,
}

/// A counterparty the import created from the data of a file.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "VatImportedCounterparty")]
pub struct ImportedCounterparty {
    pub id: Id,
    pub name: String,
}

/// The answer of `vat.incomingInvoice.import`: what it created, read after the commit.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "VatImportResult")]
pub struct ImportAnswer {
    pub documents: Vec<ImportedDocument>,
    pub counterparties: Vec<ImportedCounterparty>,
    /// Documents created (posted or drafts).
    pub created: usize,
    /// Files whose documents were registered before.
    pub existing: usize,
    /// Files waiting for a counterparty or a date.
    pub pending: usize,
    pub errors: usize,
    /// The errors of the files the import could not create.
    #[serde(skip_serializing_if = "Notices::is_empty")]
    pub problems: Notices,
    pub message: String,
}

/// The forms of the import: the tax invoice and the adjustment of a legal entity and of an
/// individual (наказ № 729: J… / F…, the kind of the seller).
const INVOICE_FORMS: &[&str] = &["J1201016", "F1201016"];
pub(super) const ADJUSTMENT_FORMS: &[&str] = &["J1201216", "F1201216"];

/// The counterparties with the seller's ІПН (not marked for deletion), the one with the same ЄДРПОУ
/// / РНОКПП first.
fn sellers(ctx: &ReadCtx<'_>, ipn: &str, tin: &str) -> Result<Vec<CatalogItem>> {
    if ipn.is_empty() {
        return Ok(Vec::new());
    }
    let mut found: Vec<(bool, CatalogItem)> = Vec::new();
    for c in ctx.catalog_items("counterparty", None)? {
        if !c.deletion_mark && text_of(&c.data, CounterpartyData::F.ipn)? == ipn {
            found.push((text_of(&c.data, CounterpartyData::F.edrpou)? != tin, c));
        }
    }
    found.sort_by_key(|(other_tin, _)| *other_tin);
    Ok(found.into_iter().map(|(_, c)| c).collect())
}

/// The registered documents of the seller drawn up on `date`.
fn registered_on(
    ctx: &ReadCtx<'_>,
    org: &Id,
    doc_type: &str,
    counterparties: &[CatalogItem],
    date: NaiveDate,
) -> Result<Vec<Document>> {
    if counterparties.is_empty() {
        return Ok(Vec::new());
    }
    ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![doc_type.to_string()]),
        include_deleted: Some(false),
        where_: {
            let k = IncomingTaxInvoiceHeader::K;
            vec![
                k.counterparty
                    .is_one_of(counterparties.iter().map(|c| c.id)),
                k.supplier_date.eq(&date),
            ]
        },
        ascending: true,
        ..Default::default()
    })
}

/// A document of the seller registered under another number with the date and the sum of the
/// file: most likely the same one entered by hand with a mistake of the number.
fn similar_warning(
    docs: &[Document],
    what: &str,
    total: Amount,
    date: NaiveDate,
) -> Result<Option<Notice>> {
    for d in docs {
        // A decrease is negative in the row of a file and positive in the document.
        if d.totals.read(InvoiceTotals::F.total)? != Some(total.abs()) {
            continue;
        }
        let number = d
            .header
            .read(IncomingTaxInvoiceHeader::F.supplier_number)?
            // saturate: a draft without the number of the supplier names none
            .unwrap_or_default();
        return Ok(Some(Notice::new(
            VatRunNotice::ImportSimilarDocument,
            format!(
                "{}: {} — {what} № {number} від {} цього постачальника на ту саму суму {}. Якщо це той самий документ постачальника з помилкою в номері, виправте номер у ньому й не імпортуйте файл: інакше його суму буде враховано двічі",
                if what == "ПН" {
                    "Схожа накладна вже є"
                } else {
                    "Схожий розрахунок коригування вже є"
                },
                d.number,
                ua_date(date),
                money(total),
            ),
        )));
    }
    Ok(None)
}

/// Purchases from the supplier that may be the basis of the tax invoice: posted, dated from the
/// window of the setting [`IMPORT_MATCH_WINDOW_DAYS`] (90 days by default) before the date of the
/// invoice to the date of the registration, and not the basis of another registration. Those with
/// the same sum come first, then by the nearest date.
fn purchases(
    ctx: &ReadCtx<'_>,
    org: &Id,
    counterparty: &Ref<Counterparty>,
    gross: Amount,
    date: NaiveDate,
    until: NaiveDate,
) -> Result<Vec<PurchaseCandidate>> {
    let types = ctx.app().documents_with(PURCHASE);
    if types.is_empty() {
        return Ok(Vec::new());
    }
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(types),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        from: Some(kernel::dates::add_days(
            date,
            -IMPORT_MATCH_WINDOW_DAYS.get(ctx)?.get(),
        )),
        to: Some(until.max(date)),
        // Filters by the supplier of the purchase, which is its deal party (the index of the
        // parties).
        counterparty: Some(counterparty.id()),
        ascending: true,
        ..Default::default()
    })?;
    let linked: std::collections::HashSet<String> = ctx
        .all_documents(&DocFilter {
            org: Some(*org),
            types: Some(vec![INCOMING.to_string()]),
            include_deleted: Some(false),
            ..Default::default()
        })?
        .into_iter()
        .map(|d| d.header.read(IncomingTaxInvoiceHeader::F.purchase))
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .flatten()
        .map(|p| p.id().to_string())
        .collect();
    let mut out = Vec::new();
    for d in docs {
        if linked.contains(&d.id.to_string()) {
            continue;
        }
        let total = d.totals.get_amount("total")?;
        out.push(PurchaseCandidate {
            id: d.id,
            repr: ctx.repr(&d.id.to_string())?,
            date: d.date,
            total,
        });
    }
    out.sort_by_key(|c| (c.total != gross, (c.date - date).num_days().abs(), c.date));
    out.truncate(5);
    Ok(out)
}

/// The supplier's contract on the purchase side, if there is exactly one.
fn only_contract(
    ctx: &ReadCtx<'_>,
    org: &Id,
    counterparty: &Ref<Counterparty>,
) -> Result<Option<Id>> {
    let contracts: Vec<CatalogItem> = crate::invoices::documents::generator::kept(
        ctx.catalog_items(Contract::CODE, Some(org))?,
        |c| {
            let f = ContractData::F;
            Ok(!c.deletion_mark
                && c.data.read(f.counterparty)? == Some(*counterparty)
                && engine::settlements::PURCHASE_CONTRACTS.contains(
                    // saturate: a contract card without a kind is no purchase contract
                    &c.data.read(f.kind)?.unwrap_or_default().as_str(),
                ))
        },
    )?;
    Ok(match contracts.as_slice() {
        [one] => Some(one.id),
        _ => None,
    })
}

/// The registered incoming tax invoice an adjustment refers to.
fn adjusted_invoice(
    ctx: &ReadCtx<'_>,
    org: &Id,
    counterparties: &[CatalogItem],
    number: &str,
    date: NaiveDate,
) -> Result<Option<Document>> {
    let docs = registered_on(ctx, org, INCOMING, counterparties, date)?;
    Ok(Registered::of_number(docs, number, None)?
        .into_iter()
        .map(|r| r.doc)
        .find(|d| d.is_posted()))
}

/// A counterparty the import creates from the data of a file (`createCounterparties`).
struct NewSeller {
    proposal: CounterpartyProposal,
    kind: CounterpartyKind,
    /// «ПН» / «РК» of the warning.
    what: &'static str,
}

/// The document the import creates from a file.
struct Plan {
    parsed: Parsed,
    doc_type: &'static str,
    /// The name of the file, used as the comment of the document.
    file: String,
    /// The date of the registration in ЄРПН.
    reg: NaiveDate,
    /// The counterparty; `None` if it is the one [`Analysed::seller`] creates.
    counterparty: Option<Id>,
    /// The purchase of the same sum linked as the basis of a tax invoice.
    purchase: Option<Document>,
    /// The supplier's only purchase contract, when no purchase is linked.
    contract: Option<Id>,
    /// The registered tax invoice of an adjustment.
    adjusted: Option<Document>,
}

/// A tax invoice that the import creates from a file of the request, identified the way an
/// adjustment names it: by the seller's ІПН, its number and date.
struct BatchInvoice {
    seller_ipn: String,
    number: String,
    date: NaiveDate,
}

/// What the import does with one file ([`analyse_one`]): the row of the check, the counterparty to
/// create first and the document to create.
pub(crate) struct Analysed {
    row: ImportRow,
    seller: Option<NewSeller>,
    plan: Option<Box<Plan>>,
}

impl Analysed {
    fn done(row: ImportRow, outcome: ImportOutcome, message: Option<String>) -> Analysed {
        Analysed {
            row: row.done(outcome, message),
            seller: None,
            plan: None,
        }
    }
}

/// Analyses one XML file on reads: its form, the buyer, the seller, the registered document, the
/// date of the registration and the purchase. Gives the row of the check with the outcome the
/// import has, and what the import creates.
///
/// `batch` holds the tax invoices that the import creates from the earlier files of the same
/// request ([`BatchInvoice`]; the check passes them, the import passes none because it has created
/// them by then). An adjustment of one of them is created after it and linked to it.
fn analyse_one(
    ctx: &ReadCtx<'_>,
    org: &Id,
    org_ipn: &str,
    file: &ImportFile,
    opts: &ImportOptions,
    batch: &[BatchInvoice],
) -> Result<Analysed> {
    let mut row = ImportRow::new(&file.name);
    let check = regforms::usecases::validate::check_bytes(&file.bytes, None, None);
    let Some(code) = check.form.clone() else {
        let why: Vec<String> = check.format.iter().map(|p| p.message.clone()).collect();
        return Ok(Analysed::done(
            row,
            ImportOutcome::Error,
            Some(format!(
                "Файл не є документом ДПС у форматі XML: {}",
                why.join("; ")
            )),
        ));
    };
    row.form = Some(code.clone());
    if !INVOICE_FORMS.contains(&code.as_str()) && !ADJUSTMENT_FORMS.contains(&code.as_str()) {
        return Ok(Analysed::done(
            row,
            ImportOutcome::Error,
            Some(format!(
                "Файл містить форму {code}{}: імпортуються лише податкові накладні (J1201016, F1201016) і розрахунки коригування (J1201216, F1201216)",
                check
                    .title
                    .as_deref()
                    .map(|t| format!(" «{t}»"))
                    // saturate: no title: the text names none
                    .unwrap_or_default()
            )),
        ));
    }
    if !check.violations.is_empty() {
        let first: Vec<String> = check
            .violations
            .iter()
            .take(3)
            .map(|v| format!("{}: {}", v.path, v.message))
            .collect();
        return Ok(Analysed::done(
            row,
            ImportOutcome::Error,
            Some(format!(
                "Файл не відповідає схемі {code} (порушень: {}): {}",
                check.violations.len(),
                first.join("; ")
            )),
        ));
    }
    // The format of наказ № 729 (encoding, whitespace) does not stop the import of a document that
    // passes the XSD.
    row.warnings.extend(
        check
            .format
            .iter()
            .map(|p| Notice::new(VatRunNotice::ImportFileFormat, p.message.clone())),
    );
    let Some(values) = PreviousForm::read(&code, &file.bytes) else {
        return Ok(Analysed::done(
            row,
            ImportOutcome::Error,
            Some("Файл не прочитано".to_string()),
        ));
    };
    let p = match parse(&code, &values) {
        Ok(p) => p,
        Err(m) => return Ok(Analysed::done(row, ImportOutcome::Error, Some(m))),
    };
    row.kind = Some(if p.adjustment {
        InvoiceKind::Adjustment
    } else {
        InvoiceKind::Invoice
    });
    row.number = Some(p.number.clone());
    row.date = Some(p.date);
    row.seller = Some(p.seller.clone());
    row.seller_ipn = Some(p.seller_ipn.clone());
    row.total = Some(p.total);
    row.vat = Some(p.vat);
    let what = if p.adjustment { "РК" } else { "ПН" };
    // The document of the buyer: its ІПН (графа «Покупець», п. 7 Порядку № 1307).
    if p.buyer_ipn != org_ipn {
        return Ok(Analysed::done(
            row,
            ImportOutcome::Error,
            Some(format!(
                "{what} № {} від {} складено на покупця «{}» з ІПН {}, а ІПН організації — {}: це не вхідний документ організації",
                p.number,
                ua_date(p.date),
                p.buyer,
                p.buyer_ipn,
                if org_ipn.is_empty() {
                    "не заповнено"
                } else {
                    org_ipn
                }
            )),
        ));
    }
    let found = sellers(ctx, &p.seller_ipn, &p.seller_tin)?;
    let doc_type = if p.adjustment {
        INCOMING_ADJUSTMENT
    } else {
        INCOMING
    };
    let registered = registered_on(ctx, org, doc_type, &found, p.date)?;
    let similar = similar_warning(&registered, what, p.total, p.date)?;
    if let Some(r) = Registered::of_number(registered, &p.number, Some(p.total.abs()))?
        .into_iter()
        .next()
    {
        let d = r.doc;
        row.doc_id = Some(d.id);
        row.doc_number = Some(d.number.clone());
        // The supplier of a registration and of its adjustment (one name in both headers).
        let cp = d
            .header
            .read(IncomingTaxInvoiceHeader::F.counterparty)?
            .map(|r| r.id());
        row.counterparty = cp;
        row.counterparty_repr = match cp {
            Some(c) => Some(ctx.repr(&c.to_string())?),
            None => None,
        };
        let mut message = if awaits(&d)? {
            format!(
                "{what} № {} від {} цього постачальника вже внесено документом {} від {}, він чекає реєстрації в ЄРПН: відкрийте його і вкажіть «Дату реєстрації в ЄРПН»",
                p.number,
                ua_date(p.date),
                d.number,
                ua_date(d.date)
            )
        } else {
            format!(
                "{what} № {} від {} цього постачальника вже зареєстровано документом {} від {}: повторно не створюється",
                p.number,
                ua_date(p.date),
                d.number,
                ua_date(d.date)
            )
        };
        // The number typed by hand is not the one of the register: what tells they are one.
        if r.same == SameNumber::Alike {
            message.push_str(&format!(
                ". Номер у документі — «{}»: виправте його на {}",
                r.number, p.number
            ));
        }
        // saturate: a draft without a total has none: it differs from the sum of the file
        let own = d.totals.read(InvoiceTotals::F.total)?.unwrap_or_default();
        if own != p.total.abs() {
            message.push_str(&format!(
                ". Сума документа {}, а файлу {}: звірте їх",
                money(own),
                money(p.total)
            ));
        }
        return Ok(Analysed::done(row, ImportOutcome::Exists, Some(message)));
    }
    if let Some(w) = similar {
        row.warnings.put(w);
    }
    let proposal = CounterpartyProposal {
        name: p.seller.clone(),
        full_name: p.seller.clone(),
        ipn: p.seller_ipn.clone(),
        edrpou: p.seller_tin.clone(),
        kind: p.seller_kind.code().to_string(),
    };
    let mut seller = None;
    let counterparty = match found.first() {
        None if !opts.create_counterparties => {
            row.proposal = Some(proposal);
            return Ok(Analysed::done(
                row,
                ImportOutcome::NeedsCounterparty,
                Some(format!(
                    "Контрагента з ІПН {} не знайдено: створіть його з даних {what} («{}», ЄДРПОУ / РНОКПП {}) і імпортуйте файл ще раз",
                    p.seller_ipn,
                    p.seller,
                    if p.seller_tin.is_empty() {
                        "—"
                    } else {
                        p.seller_tin.as_str()
                    }
                )),
            ));
        }
        None => {
            // Created by the import first (the check shows it in `proposal`).
            row.proposal = Some(proposal.clone());
            seller = Some(NewSeller {
                proposal,
                kind: p.seller_kind,
                what,
            });
            None
        }
        Some(cp) => {
            if found.len() > 1 {
                row.warnings.put(Notice::new(
                    VatRunNotice::ImportSellerAmbiguous,
                    format!(
                        "З ІПН {} у довіднику {} контрагенти: обрано «{}»",
                        p.seller_ipn,
                        found.len(),
                        cp.name
                    ),
                ));
            }
            row.counterparty = Some(cp.id);
            row.counterparty_repr = Some(cp.name.clone());
            Some(cp.id)
        }
    };
    let rest = |row: ImportRow, seller: Option<NewSeller>, outcome, message| Analysed {
        row: row.done(outcome, Some(message)),
        seller,
        plan: None,
    };
    let Some(reg) = file.registration_date.or(opts.registration_date) else {
        return Ok(rest(
            row,
            seller,
            ImportOutcome::NeedsDate,
            format!(
                "У файлі {what} немає дати реєстрації в ЄРПН (схема її не містить): введіть дату з квитанції M.E.Doc і імпортуйте файл ще раз"
            ),
        ));
    };
    if reg < p.date {
        return Ok(rest(
            row,
            seller,
            ImportOutcome::Error,
            format!(
                "Дата реєстрації в ЄРПН {} раніша за дату складання {what} {}",
                ua_date(reg),
                ua_date(p.date)
            ),
        ));
    }
    let mut plan = Plan {
        parsed: p,
        doc_type,
        file: file.name.clone(),
        reg,
        counterparty,
        purchase: None,
        contract: None,
        adjusted: None,
    };
    let gross = plan.parsed.total;
    if plan.parsed.adjustment {
        // saturate: the parse refuses an adjustment without the number and date of its invoice (HPODNUM, HPODFILL)
        let (n, d) = plan.parsed.adjusted.clone().unwrap_or_default();
        let Some(invoice) = adjusted_invoice(ctx, org, &found, &n, d)? else {
            // The tax invoice may come from an earlier file of the request: the import creates (and
            // posts) it first, and the adjustment then finds it.
            let of_batch = opts.post
                && batch.iter().any(|b| {
                    b.seller_ipn == plan.parsed.seller_ipn
                        && InvoiceNumber::compare(&b.number, &n).is_some()
                        && b.date == d
                });
            if of_batch {
                row.warnings.put(Notice::new(
                    VatRunNotice::ImportAdjustmentOfBatch,
                    format!(
                        "До ПН № {n} від {}, яку створить цей самий імпорт",
                        ua_date(d)
                    ),
                ));
                return Ok(Analysed {
                    row: row.done(ImportOutcome::Ready, None),
                    seller,
                    plan: None,
                });
            }
            return Ok(rest(
                row,
                seller,
                ImportOutcome::Error,
                format!(
                    "ПН № {n} від {}, до якої складено РК, не зареєстровано (немає проведеної реєстрації вхідної ПН цього постачальника): спершу імпортуйте чи внесіть її",
                    ua_date(d)
                ),
            ));
        };
        plan.adjusted = Some(invoice);
    } else if let Some(cp) = counterparty {
        let candidates = purchases(ctx, org, &Ref::new(cp), gross, plan.parsed.date, reg)?;
        let exact: Vec<&PurchaseCandidate> =
            candidates.iter().filter(|c| c.total == gross).collect();
        if let [one] = exact.as_slice() {
            row.purchase = Some(one.id);
            row.purchase_repr = Some(one.repr.clone());
            plan.purchase = Some(ctx.document(&one.id)?);
        } else {
            plan.contract = only_contract(ctx, org, &Ref::new(cp))?;
            row.purchase_candidates = candidates;
        }
    }
    Ok(Analysed {
        row: row.done(ImportOutcome::Ready, None),
        seller,
        plan: Some(Box::new(plan)),
    })
}

/// The files of the request ([`expand_all`]) within the bounds of one archive of tax invoices.
fn files_of(files: &[ImportFile]) -> Result<Vec<std::result::Result<ImportFile, Box<ImportRow>>>> {
    expand_all(files, engine::platform::zip::Limits::TAX_INVOICES)
}

/// Checks the rights to what the import creates by `plan`, in addition to the method's own right
/// (`CREATE` of the incoming tax invoice): `CREATE` of the incoming adjustment, and `POST` of the
/// type when the documents are posted.
fn require_rights(ctx: &WriteCtx<'_>, plan: &Plan, post: bool) -> Result<()> {
    let access = ctx.access();
    if plan.parsed.adjustment {
        access.require(Perm::document::<IncomingTaxAdjustment>(DocAction::Create))?;
        if post {
            access.require(Perm::document::<IncomingTaxAdjustment>(DocAction::Post))?;
        }
    }
    Ok(())
}

/// The ІПН of the organization (the buyer of the files).
fn org_ipn(ctx: &ReadCtx<'_>, org: &Id) -> Result<String> {
    let item = ctx.catalog_item_of(Organization::CODE, org)?;
    text_of(&item.data, OrganizationData::F.ipn)
}

/// Checks the files (`vat.incomingInvoice.check`): returns a row per document that says what the
/// import does with it, and writes nothing.
pub fn check(
    ctx: &ReadCtx<'_>,
    org: &Id,
    files: &[ImportFile],
    opts: &ImportOptions,
) -> Result<CheckResult> {
    let org_ipn = org_ipn(ctx, org)?;
    let mut rows = Vec::new();
    let mut batch: Vec<BatchInvoice> = Vec::new();
    for one in files_of(files)? {
        match one {
            Ok(f) => {
                let a = analyse_one(ctx, org, &org_ipn, &f, opts, &batch)?;
                let mut row = a.row;
                if let (
                    ImportOutcome::Ready,
                    Some(InvoiceKind::Invoice),
                    Some(ipn),
                    Some(number),
                    Some(date),
                ) = (
                    row.outcome,
                    row.kind,
                    &row.seller_ipn,
                    &row.number,
                    row.date,
                ) {
                    batch.push(BatchInvoice {
                        seller_ipn: ipn.clone(),
                        number: number.clone(),
                        date,
                    });
                }
                if let Some(s) = a.seller {
                    row.warnings.put(Notice::new(
                        VatRunNotice::ImportSellerCreated,
                        format!(
                            "Буде створено контрагента «{}» (ІПН {}) з даних {}",
                            s.proposal.name, s.proposal.ipn, s.what
                        ),
                    ));
                }
                rows.push(row);
            }
            Err(r) => rows.push(*r),
        }
    }
    let count = |o: &[ImportOutcome]| rows.iter().filter(|r| o.contains(&r.outcome)).count();
    let ready = count(&[ImportOutcome::Ready]);
    let existing = count(&[ImportOutcome::Exists]);
    let pending = count(&[ImportOutcome::NeedsCounterparty, ImportOutcome::NeedsDate]);
    let errors = count(&[ImportOutcome::Error]);
    let mut parts = vec![format!("Буде створено: {ready}")];
    parts.push(format!("уже є: {existing}"));
    if pending > 0 {
        parts.push(format!("чекають контрагента чи дати: {pending}"));
    }
    parts.push(format!("помилки: {errors}"));
    Ok(CheckResult {
        message: parts.join(", "),
        rows,
        ready,
        existing,
        pending,
        errors,
    })
}

/// Creates the counterparty of a seller from the data of its file.
fn create_seller(ctx: &mut WriteCtx<'_>, s: &NewSeller) -> Result<CatalogItem> {
    let c = CounterpartyData::F;
    let mut data = Row::new();
    doc_rows::set(&mut data, c.kind, s.kind);
    doc_rows::set(&mut data, c.full_name, s.proposal.full_name.clone());
    if !s.proposal.edrpou.is_empty() {
        doc_rows::set(&mut data, c.edrpou, s.proposal.edrpou.clone());
    }
    doc_rows::set(&mut data, c.ipn, s.proposal.ipn.clone());
    doc_rows::set(&mut data, c.vat_payer, true);
    ctx.save_catalog_item(
        Counterparty::CODE,
        CatalogItemInput {
            name: Some(s.proposal.name.clone()),
            data: Some(data),
            ..Default::default()
        },
    )
}

/// What the import of one planned document gave: the saved document and its warnings, or the
/// error of its save.
enum Made {
    Saved(Box<Document>, engine::notice::Notices),
    Failed(String),
}

/// The date of the document of `plan`, which names the month of its credit. A tax invoice
/// registered in time in a later month takes the date it is drawn up on while that month can still
/// take the credit (п. 198.2, 198.6 ПКУ, [`drawing_month_open`]); otherwise the date of the
/// registration.
fn document_date(ctx: &ReadCtx<'_>, org: &Id, plan: &Plan) -> Result<NaiveDate> {
    let drawn = plan.parsed.date;
    let earlier = !plan.parsed.adjustment
        && Period::of(plan.reg) > Period::of(drawn)
        && drawing_month_open(ctx, org, drawn, plan.reg)?;
    Ok(if earlier { drawn } else { plan.reg })
}

/// Creates the document of `plan` with the counterparty `cp`, posted when `post` (left a draft
/// when it cannot be posted).
fn create(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    plan: &Plan,
    cp: Ref<Counterparty>,
    post: bool,
) -> Result<Made> {
    let p = &plan.parsed;
    let what = if p.adjustment { "РК" } else { "ПН" };
    let mut warnings = engine::notice::Notices::default();
    let date = document_date(ctx, org, plan)?;
    let mut doc = ctx.new_document_on(plan.doc_type, org, None, Some(date))?;
    // The supplier, its number and dates: one name in both headers.
    let h = IncomingTaxInvoiceHeader::F;
    doc_rows::set(&mut doc.header, h.counterparty, cp);
    doc_rows::set(&mut doc.header, h.supplier_number, p.number.clone());
    doc_rows::set(&mut doc.header, h.supplier_date, p.date);
    doc_rows::set(&mut doc.header, h.registration_date, plan.reg);
    if let Some(invoice) = &plan.adjusted {
        let a = IncomingTaxAdjustmentHeader::F;
        doc_rows::set(
            &mut doc.header,
            a.tax_invoice,
            engine::typed::Link::new(invoice.id),
        );
        if let Some(c) = invoice.header.read(h.contract)? {
            doc_rows::set(&mut doc.header, a.contract, c);
        }
        doc_rows::set(
            &mut doc.header,
            a.kind,
            if p.nomenclature {
                AdjustmentKind::Nomenclature
            } else if p.increase {
                AdjustmentKind::Increase
            } else {
                AdjustmentKind::Decrease
            },
        );
        doc_rows::set(&mut doc.header, a.reason, p.reason);
    } else if let Some(purchase) = &plan.purchase {
        // The field can name any purchase. A purchase other than of goods and services (a receipt
        // of non-current assets) is also the base «на підставі» of the registration, as «Ввести на
        // підставі» makes it.
        doc_rows::set(
            &mut doc.header,
            h.purchase,
            engine::typed::Link::new(purchase.id),
        );
        if !ctx.app().document_has(&purchase.doc_type, GOODS_RECEIPT) {
            doc.based_on = Some(purchase.id);
        }
        // Takes the contract of the purchase (the shared key of the documents of supply).
        if let Some(c) = purchase.header.read(h.contract)? {
            doc_rows::set(&mut doc.header, h.contract, c);
        }
    } else if let Some(c) = plan.contract {
        doc_rows::set(&mut doc.header, h.contract, Ref::new(c));
    }
    *doc.rows_mut(ROWS) = p.rows.clone();
    doc.comment = format!(
        "Імпорт з файлу {} ({what} № {} від {})",
        // saturate: rsplit yields at least one part
        plan.file.rsplit('/').next().unwrap_or(&plan.file),
        p.number,
        ua_date(p.date)
    );
    let saved = if post {
        match ctx.try_savepoint(|tx| tx.save_document(doc.clone(), true))? {
            Ok(d) => Ok(d),
            Err(e) => match ctx.try_savepoint(|tx| tx.save_document(doc.clone(), false))? {
                Ok(d) => {
                    warnings.put(Notice::new(
                        VatRunNotice::ImportNotPosted,
                        format!("Документ не проведено: {e}"),
                    ));
                    Ok(d)
                }
                Err(e2) => Err(e2),
            },
        }
    } else {
        ctx.try_savepoint(|tx| tx.save_document(doc.clone(), false))?
    };
    let saved = match saved {
        Ok(d) => d,
        Err(e) => return Ok(Made::Failed(e.to_string())),
    };
    // Compares the sums of the document with the file (розділ А).
    let t = InvoiceTotals::F;
    // saturate: a blank total of the saved document is zero, as the form shows it
    let doc_vat = saved.totals.read(t.vat)?.unwrap_or(Amount::ZERO);
    // saturate: a blank total of the saved document is zero, as the form shows it
    let doc_total = saved.totals.read(t.total)?.unwrap_or(Amount::ZERO);
    let (file_vat, file_total) = (p.vat.abs(), p.total.abs());
    if doc_vat != file_vat || doc_total != file_total {
        warnings.put(Notice::new(
                VatRunNotice::ImportSumsDiffer,
                format!(
                    "Суми документа ({} з ПДВ, ПДВ {}) відрізняються від сум файлу ({} з ПДВ, ПДВ {}): перевірте рядки",
                    money(doc_total),
                    money(doc_vat),
                    money(file_total),
                    money(file_vat)
                ),
        ));
    }
    let json = ctx.document_json(&saved)?;
    // Reads the form warnings of the document back as notices with their own codes; a message
    // without a code is rejected.
    if let Some(ws) = json.get("warnings") {
        warnings.append(serde_json::from_value(ws.clone())?);
    }
    Ok(Made::Saved(Box::new(saved), warnings))
}

/// Imports the files (`vat.incomingInvoice.import`): analyses each file again under the writer and
/// creates what it plans (the counterparty from the data of the file, and the document). Nothing is
/// created twice.
pub fn import(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    files: &[ImportFile],
    opts: &ImportOptions,
) -> Result<Imported> {
    // The rights that the request needs are checked before anything is read from its files.
    if opts.post {
        ctx.access()
            .require(Perm::document::<IncomingTaxInvoice>(DocAction::Post))?;
    }
    if opts.create_counterparties {
        ctx.access()
            .require(Perm::catalog::<Counterparty>(CatAction::Create))?;
    }
    let org_ipn = org_ipn(&ctx.read(), org)?;
    let mut done = Imported {
        documents: Vec::new(),
        counterparties: Vec::new(),
        existing: 0,
        pending: 0,
        errors: 0,
        document_notices: Vec::new(),
        file_notices: engine::usecase::Notices::default(),
    };
    let mut file_notices = Notices::default();
    for one in files_of(files)? {
        let a = match one {
            Ok(f) => analyse_one(&ctx.read(), org, &org_ipn, &f, opts, &[])?,
            Err(r) => Analysed {
                row: *r,
                seller: None,
                plan: None,
            },
        };
        let mut cp = a.plan.as_ref().and_then(|p| p.counterparty);
        if let Some(s) = &a.seller {
            let item = create_seller(ctx, s)?;
            done.counterparties.push(item.id);
            cp = Some(item.id);
        }
        let Some(plan) = a.plan else {
            match a.row.outcome {
                ImportOutcome::Exists => done.existing += 1,
                ImportOutcome::NeedsCounterparty | ImportOutcome::NeedsDate => done.pending += 1,
                ImportOutcome::Error => done.errors += 1,
                ImportOutcome::Ready => {}
            }
            continue;
        };
        let Some(cp) = cp else {
            return Err(Error::internal(
                "імпорт ПН: немає контрагента документа, який перевірка дозволила створити",
            ));
        };
        require_rights(ctx, &plan, opts.post)?;
        match create(ctx, org, &plan, Ref::new(cp), opts.post)? {
            Made::Saved(doc, warnings) => {
                done.document_notices.push(warnings.into());
                done.documents.push(doc.id);
            }
            Made::Failed(e) => {
                done.errors += 1;
                file_notices.put(Notice::new(
                    VatRunNotice::ImportFileFailed,
                    format!("{}: {e}", a.row.file),
                ));
            }
        }
    }
    done.file_notices = file_notices.into();
    Ok(done)
}

/// A total of a saved document: a document without rows keeps no total, its sum is zero.
fn sum_or_zero(total: Option<Amount>) -> Amount {
    match total {
        Some(sum) => sum,
        None => Amount::ZERO,
    }
}

/// Builds the response of `vat.incomingInvoice.import` from its receipt: the created documents and
/// counterparties as the database holds them, the counters and the messages of the import.
pub fn answer(ctx: &dyn engine::InteractiveReads, done: &Imported) -> Result<ImportAnswer> {
    let mut documents = Vec::new();
    for (k, id) in done.documents.iter().enumerate() {
        let doc = ctx.document(id)?;
        let h = IncomingTaxInvoiceHeader::F;
        let counterparty = doc.header.read(h.counterparty)?.map(|r| r.id());
        let t = InvoiceTotals::F;
        documents.push(ImportedDocument {
            id: doc.id,
            doc_type: doc.doc_type.clone(),
            kind: if doc.doc_type == INCOMING_ADJUSTMENT {
                InvoiceKind::Adjustment
            } else {
                InvoiceKind::Invoice
            },
            number: doc.number.clone(),
            date: doc.date,
            posted: doc.is_posted(),
            supplier_number: doc.header.read(h.supplier_number)?,
            supplier_date: doc.header.read(h.supplier_date)?,
            counterparty,
            counterparty_repr: match counterparty {
                Some(c) => Some(ctx.repr(&c.to_string())?),
                None => None,
            },
            // An adjustment has no basis purchase: the key is absent, `None`.
            purchase: doc.header.read(h.purchase)?.map(|l| l.id()),
            total: sum_or_zero(doc.totals.read(t.total)?),
            vat: sum_or_zero(doc.totals.read(t.vat)?),
            state: if doc.doc_type == INCOMING {
                credit_state(ctx, &doc)?
            } else {
                None
            },
            warnings: done
                .document_notices
                .get(k)
                .map(|n| n.notices().clone())
                .ok_or_else(|| {
                    Error::internal(format!(
                        "квитанція імпорту ПН без попереджень документа {k}"
                    ))
                })?,
        });
    }
    let mut counterparties = Vec::new();
    for id in &done.counterparties {
        let item = ctx.catalog_item(id)?;
        counterparties.push(ImportedCounterparty {
            id: item.id,
            name: item.name.clone(),
        });
    }
    let created = documents.len();
    let mut parts = vec![format!("Створено: {created}")];
    parts.push(format!("уже є: {}", done.existing));
    if done.pending > 0 {
        parts.push(format!("чекають контрагента чи дати: {}", done.pending));
    }
    parts.push(format!("помилки: {}", done.errors));
    if !counterparties.is_empty() {
        parts.push(format!("створено контрагентів: {}", counterparties.len()));
    }
    Ok(ImportAnswer {
        documents,
        counterparties,
        created,
        existing: done.existing,
        pending: done.pending,
        errors: done.errors,
        problems: done.file_notices.notices().clone(),
        message: parts.join(", "),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::vat::VatRate;

    #[test]
    fn dates_and_rates_of_the_dps_files() {
        assert_eq!(
            dps_date(Some("05032026")),
            NaiveDate::from_ymd_opt(2026, 3, 5)
        );
        assert_eq!(dps_date(Some("2026-03-05")), None);
        assert_eq!(rate_of("20"), Some(VatRate::Twenty));
        assert_eq!(rate_of("901"), Some(VatRate::ZeroExport));
        assert_eq!(rate_of("903"), Some(VatRate::Exempt));
        assert_eq!(rate_of("5"), None);
    }
}
