//! Print forms registry.
//!
//! A print form turns a document or a report result into a [`PrintSource`]: a Typst template plus
//! JSON data. The engine only registers forms, resolves which form prints what and gives forms read
//! access to the data ([`PrintCtx`]); rendering to PDF lives in the `print` crate, so the engine
//! has no Typst dependency.
//!
//! * [`PrintForm`]: a form, registered with
//!   [`AppBuilder::print_form`](crate::AppBuilder::print_form).
//! * [`PrintTarget`]: what a form prints, which is a document type, a report, or any document or
//!   report (the generic forms of the `print` crate).
//! * `App::build` fills `DocumentTypeMeta.printForms` / `ReportMeta.printForms` from the registry;
//!   `DocumentTypeMeta.printable` is `true` when the list is not empty.

use std::ops::Deref;

use kernel::{Amount, Id, Qty};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::catalog::CatalogItem;
use crate::ctx::ReadCtx;
use crate::document::{DocStatus, Document};
use crate::error::{Error, Result};
use crate::fields::Row;
use crate::gl::GlEntry;
use crate::meta::{FieldKind, FieldMeta};
use crate::platform::report::ReportResult;
use crate::posting::PostingCtx;

/// What a print form prints.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PrintTarget {
    /// Documents of one type (`"trade.sales_invoice"`).
    Document(String),
    /// Results of one report (`"trade.reconciliation_act"`).
    Report(String),
    /// Any document (generic forms).
    AnyDocument,
    /// Any report (generic forms).
    AnyReport,
    /// Items of one catalog type (`"person"`: the personal card П-2).
    Catalog(String),
}

/// The language of a printed form: the `language` parameter of `print.document` / `print.report`
/// and the values of `PrintFormRef.languages`.
///
/// Положення № 88 (z0168-95) п. 1.4: primary documents are drawn up in Ukrainian; a document in a
/// foreign language needs a properly prepared authentic translation. A bilingual form (Ukrainian +
/// English in one document) meets this requirement; an English-only copy of a primary document is
/// only an additional copy for the counterparty.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Default,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
    crate::CodeEnum,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PrintLanguage {
    /// «Українська» — the default.
    #[default]
    #[value(code = "UK", label = "Українська")]
    Uk,
    /// «Українська + English» — one bilingual document.
    #[value(code = "UK_EN", label = "Українська + English")]
    UkEn,
    /// «English».
    #[value(code = "EN", label = "English")]
    En,
}

impl PrintLanguage {
    /// The form prints the Ukrainian text.
    pub fn has_uk(self) -> bool {
        self != PrintLanguage::En
    }

    /// The form prints the English text.
    pub fn has_en(self) -> bool {
        self != PrintLanguage::Uk
    }
}

/// Description of a print form.
#[derive(Debug, Clone, PartialEq)]
pub struct PrintFormMeta {
    /// Globally unique code (`"trade.sales_waybill"`), the `form` parameter of `print.*`.
    pub code: String,
    /// Ukrainian name shown in the print menu (`"Видаткова накладна"`).
    pub label: String,
    pub targets: Vec<PrintTarget>,
    /// The default form of its targets (printed by «Друк» without choosing a form). A specific
    /// default form wins over a default form for any document / report.
    pub default: bool,
    /// The form is laid out in landscape orientation (informational; the template sets the
    /// page).
    pub landscape: bool,
    /// Module that registered the form (filled by the registry).
    pub module: String,
    /// The languages the form prints in; if empty, Ukrainian only.
    pub languages: Vec<PrintLanguage>,
    /// The form is a primary document (Art. 9 of Law 996-XIV): its English-only copy is an
    /// additional copy (and marked as such), and if the counterparty's default language is
    /// «English», the form prints it bilingual (Положення № 88 п. 1.4).
    pub primary: bool,
    /// Targets that `App::build` derives from the type declarations (`None`: only those listed in
    /// `targets`).
    pub derived_targets: Option<DerivedTargets>,
}

/// The targets of a print form derived by `App::build` from the declarations of the types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DerivedTargets {
    /// Every document type with a table whose rows «Розподілити рядок» splits (the appendix
    /// «Розподіл рядків»), that is, a table with a split target (`analytics::split`).
    SplitDocuments,
}

impl PrintFormMeta {
    pub fn new(code: &str, label: &str) -> Self {
        PrintFormMeta {
            code: code.to_string(),
            label: label.to_string(),
            targets: Vec::new(),
            default: false,
            landscape: false,
            module: String::new(),
            derived_targets: None,
            languages: Vec::new(),
            primary: false,
        }
    }

    /// The form prints in Ukrainian, English and both (`print.document {language}`).
    pub fn multilingual(mut self) -> Self {
        self.languages = PrintLanguage::ALL.to_vec();
        self
    }

    /// The form is a primary document (see [`PrintFormMeta::primary`]).
    pub fn primary_document(mut self) -> Self {
        self.primary = true;
        self
    }

    /// Whether the form prints in `language` (Ukrainian always).
    pub fn prints_in(&self, language: PrintLanguage) -> bool {
        language == PrintLanguage::Uk || self.languages.contains(&language)
    }

    /// The menu entries for the form's languages (empty for a Ukrainian-only form). The entry for
    /// the English copy of a primary document says that it is an additional copy.
    pub fn language_refs(&self) -> Vec<PrintLanguageRef> {
        self.languages
            .iter()
            .map(|l| PrintLanguageRef {
                value: l.code().to_string(),
                label: if self.primary && *l == PrintLanguage::En {
                    format!("{} (додатковий примірник)", l.label())
                } else {
                    l.label().to_string()
                },
            })
            .collect()
    }

    /// The default language of a primary document cannot be English only: the accounting copy
    /// keeps the Ukrainian text (Положення № 88 п. 1.4), so it becomes bilingual.
    pub fn default_language_of(&self, wanted: PrintLanguage) -> PrintLanguage {
        let l = if self.primary && wanted == PrintLanguage::En {
            PrintLanguage::UkEn
        } else {
            wanted
        };
        if self.prints_in(l) {
            l
        } else {
            PrintLanguage::Uk
        }
    }

    /// Prints documents of the type `doc_type`.
    pub fn document(mut self, doc_type: &str) -> Self {
        self.targets
            .push(PrintTarget::Document(doc_type.to_string()));
        self
    }

    /// Prints the report `report`.
    pub fn report(mut self, report: &str) -> Self {
        self.targets.push(PrintTarget::Report(report.to_string()));
        self
    }

    /// Prints every document type whose rows are split ([`PrintFormMeta::split_documents`]).
    pub fn split_documents(mut self) -> Self {
        self.derived_targets = Some(DerivedTargets::SplitDocuments);
        self
    }

    /// Prints any document.
    pub fn any_document(mut self) -> Self {
        self.targets.push(PrintTarget::AnyDocument);
        self
    }

    /// Prints items of the catalog `catalog_type` (`print.catalogItem`).
    pub fn catalog(mut self, catalog_type: &str) -> Self {
        self.targets
            .push(PrintTarget::Catalog(catalog_type.to_string()));
        self
    }

    /// Whether the form prints items of `catalog_type`.
    pub fn prints_catalog(&self, catalog_type: &str) -> bool {
        self.targets
            .iter()
            .any(|t| matches!(t, PrintTarget::Catalog(c) if c == catalog_type))
    }

    /// Prints any report.
    pub fn any_report(mut self) -> Self {
        self.targets.push(PrintTarget::AnyReport);
        self
    }

    /// Marks the form as the default for its targets.
    pub fn default_form(mut self) -> Self {
        self.default = true;
        self
    }

    pub fn landscape(mut self) -> Self {
        self.landscape = true;
        self
    }

    /// Whether the form prints documents of `doc_type`.
    pub fn prints_document(&self, doc_type: &str) -> bool {
        self.targets.iter().any(|t| match t {
            PrintTarget::Document(c) => c == doc_type,
            PrintTarget::AnyDocument => true,
            PrintTarget::Report(_) | PrintTarget::AnyReport | PrintTarget::Catalog(_) => false,
        })
    }

    /// Whether the form prints the report `code`.
    pub fn prints_report(&self, code: &str) -> bool {
        self.targets.iter().any(|t| match t {
            PrintTarget::Report(c) => c == code,
            PrintTarget::AnyReport => true,
            PrintTarget::Document(_) | PrintTarget::AnyDocument | PrintTarget::Catalog(_) => false,
        })
    }
}

/// A form in the print menu of a document type or report (`printForms` of the metadata,
/// `print.form.list`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PrintFormRef {
    pub code: String,
    pub label: String,
    /// Exactly one form of a list is the default one.
    pub default: bool,
    /// The languages the form prints in (`UK`, `UK_EN`, `EN`); if absent, Ukrainian only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<PrintLanguageRef>,
    /// The language the form uses for this document when `language` is not given (from the contract
    /// or the counterparty, «Мова документів»). Absent in the menu of a type or a report: the
    /// server decides when printing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

/// A language of a print form in its menu: the value of the parameter `language` and its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PrintLanguageRef {
    /// `UK`, `EN`, `UK_EN`.
    pub value: String,
    /// «Українська», «English», «Українська + English».
    pub label: String,
}

/// What is being printed.
#[derive(Debug, Clone, Copy)]
pub enum PrintInput<'a> {
    Document(&'a Document),
    Report {
        code: &'a str,
        params: &'a Value,
        result: &'a ReportResult,
    },
    /// An item of a catalog (`print.catalogItem`).
    CatalogItem(&'a CatalogItem),
}

/// A form ready to render: the main Typst template and its JSON data.
///
/// The template reads the data with `json("/data.json")` and imports the shared blocks with
/// `#import "/lib.typ": *` (both provided by the `print` crate).
#[derive(Debug, Clone, PartialEq)]
pub struct PrintSource {
    /// Main `.typ` source (usually `include_str!("../templates/<form>.typ")`).
    pub template: &'static str,
    pub data: Value,
    /// File name offered to the user, with the `.pdf` extension
    /// (`"Видаткова накладна РН-000012 від 15.03.2026.pdf"`).
    pub file_name: String,
    /// Additional virtual files the template imports: `("/trade.typ", include_str!(…))`.
    pub files: Vec<(&'static str, &'static str)>,
}

impl PrintSource {
    /// Creates a source. Adds the `.pdf` extension to `file_name` if it is missing and replaces
    /// characters that are not allowed in file names.
    pub fn new(template: &'static str, data: Value, file_name: impl Into<String>) -> Self {
        PrintSource {
            template,
            data,
            file_name: pdf_file_name(&file_name.into()),
            files: Vec::new(),
        }
    }

    /// Adds a virtual file importable by the template (`path` starts with `/`).
    pub fn with_file(mut self, path: &'static str, source: &'static str) -> Self {
        self.files.push((path, source));
        self
    }
}

/// A file name safe for every OS: `/\:*?"<>|` and control characters become `_`, spaces are
/// collapsed, `.pdf` is appended when missing.
pub fn pdf_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let mut out = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if out.is_empty() {
        out = "Документ".to_string();
    }
    if !out.to_lowercase().ends_with(".pdf") {
        out.push_str(".pdf");
    }
    out
}

/// A print form.
#[engine_macros::scoped]
pub trait PrintForm: Send + Sync {
    fn meta(&self) -> PrintFormMeta;
    /// Whether the form prints this document (of a type it targets). A form that does not apply is
    /// left out of `print.form.list {document}`, is not chosen as the document's default form and
    /// is rejected if requested explicitly (1004). This lets one document type have different forms
    /// depending on its content, e.g. for a disposal by sale and by liquidation. By default every
    /// document applies.
    fn applies(&self, _ctx: &PrintCtx<'_>, _doc: &Document) -> Result<bool> {
        Ok(true)
    }
    /// Whether the form is the default for this document because of its content, overriding the
    /// type's default form: a sale of services only prints the act of services, not the waybill.
    /// This applies to `print.form.list {document}` and to printing without a form. The first
    /// applicable form that prefers the document wins. There is no preference by default.
    fn preferred_for(&self, _ctx: &PrintCtx<'_>, _doc: &Document) -> Result<bool> {
        Ok(false)
    }
    /// The language the form uses for `input` when the call names none (for a multilingual form,
    /// [`PrintFormMeta::multilingual`]): usually «Мова документів» of the contract or the
    /// counterparty (`engine::print_party::document_language`). Ukrainian by default. The engine
    /// never lets a primary document default to English only
    /// ([`PrintFormMeta::default_language_of`]).
    fn default_language(
        &self,
        _ctx: &PrintCtx<'_>,
        _input: PrintInput<'_>,
    ) -> Result<PrintLanguage> {
        Ok(PrintLanguage::Uk)
    }
    /// Prepares the template data. Reads only; called with a target the form declared (and,
    /// for a document, only when [`PrintForm::applies`] to it).
    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource>;
}

/// A GL entry with display texts, for the postings tables of forms.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintEntry {
    pub line_no: i64,
    pub dr: String,
    /// Account name.
    pub dr_name: String,
    /// Display names of the debit subconto values.
    pub dr_subs: Vec<String>,
    pub cr: String,
    pub cr_name: String,
    pub cr_subs: Vec<String>,
    pub amount: Amount,
    pub qty: Option<Qty>,
    /// The amount in the account's currency, for a currency account (`currency` is its code).
    pub cur_amount: Option<kernel::CurAmount>,
    pub currency: Option<String>,
    pub content: String,
    /// The kind of the entry and the replaced prior-year account, for the accountant (empty for an
    /// ordinary entry): the accounting note names what a correction stands for.
    pub note: String,
    /// Who wrote the entry: `primary` for the document's own posting, otherwise the code of the
    /// calculator or closing step (`inventory.costing`), that is, the `source` of the stored entry.
    /// A form selects the entries of a role by it (`print::correspondence`).
    pub writer: String,
}

/// The kind of an entry and its replaced account for printing (empty for an ordinary entry).
fn entry_note(
    e: &GlEntry,
    account_name: &dyn Fn(&str) -> String,
    subs: &dyn Fn(&[Option<String>; 3]) -> Vec<String>,
) -> String {
    use crate::platform::ledger::gl::EntryKind;
    let mut out = match e.kind {
        None => String::new(),
        Some(EntryKind::Allocation) => "Внутрішній оборот розподілу".to_string(),
        Some(EntryKind::PriorYearCorrection) => "Виправлення помилки минулих років".to_string(),
    };
    if e.kind == Some(EntryKind::PriorYearCorrection)
        && let Some(o) = &e.origin
    {
        let mut replaced = format!("{} {}", o.account.code(), account_name(o.account.code()));
        let analytics = subs(&o.sub);
        if !analytics.is_empty() {
            replaced.push_str(": ");
            replaced.push_str(&analytics.join("; "));
        }
        out.push_str(&format!(", замість рахунку {replaced}"));
    }
    out
}

/// The writer of a document's own entries ([`PrintEntry::writer`]).
const PRIMARY_SOURCE: &str = "primary";

/// Read access for print forms: everything a report sees ([`ReadCtx`], via `Deref`), plus the
/// details of parties (`organization`, `party`: [`crate::accounting::print_party`]), document
/// postings and the display texts of fields.
pub struct PrintCtx<'a> {
    read: ReadCtx<'a>,
    language: PrintLanguage,
}

impl<'a> Deref for PrintCtx<'a> {
    type Target = ReadCtx<'a>;
    fn deref(&self) -> &ReadCtx<'a> {
        &self.read
    }
}

impl<'a> PrintCtx<'a> {
    pub fn new(read: ReadCtx<'a>) -> Self {
        PrintCtx {
            read,
            language: PrintLanguage::Uk,
        }
    }

    /// The same context printing in `language`.
    pub fn with_language(mut self, language: PrintLanguage) -> Self {
        self.language = language;
        self
    }

    /// The language the form prints in: the requested one, otherwise the form's default for this
    /// document or report.
    pub fn language(&self) -> PrintLanguage {
        self.language
    }

    /// The stored trace of the value at `subject` in the printed version of `doc` (a form prints
    /// the calculation from the explanation instead of computing it again). `None` if that version
    /// has no explanation of the subject, or its filled value is «не відтворюється».
    pub fn explanation_of(
        &self,
        doc: &Document,
        subject: &crate::platform::explain::Subject,
    ) -> Result<Option<kernel::trace::Trace>> {
        Ok(
            match self
                .read
                .explanation(&doc.id, doc.version, &subject.to_string())?
            {
                crate::platform::explain::Lookup::Explained { trace, .. } => Some(*trace),
                crate::platform::explain::Lookup::NoSet
                | crate::platform::explain::Lookup::NotCalculated { .. }
                | crate::platform::explain::Lookup::NotReproduced { .. } => None,
            },
        )
    }

    /// The application registry, for the whole call ([`crate::PostingReads::app`] borrows the
    /// context).
    pub fn app(&self) -> &'a crate::App {
        self.read.app()
    }

    /// The underlying read context.
    pub fn read(&self) -> ReadCtx<'a> {
        self.read
    }

    /// A document's postings: the stored GL entries of a posted document; for a draft, the entries
    /// its `post` would make now (without costing, which calculators compute), or none if the draft
    /// cannot be posted yet.
    pub fn document_entries(&self, doc: &Document) -> Result<Vec<PrintEntry>> {
        let to_print = self.entry_printer()?;
        if doc.status == DocStatus::Posted {
            return Ok(self
                .recorder_entries(&doc.id)?
                .iter()
                .map(|s| to_print(s.line_no, &s.entry, &s.source))
                .collect());
        }
        let Ok(ty) = self.app().document_type(&doc.doc_type) else {
            return Ok(Vec::new());
        };
        if !self
            .app()
            .document_meta(&doc.doc_type)
            .is_some_and(|m| m.postable)
        {
            return Ok(Vec::new());
        }
        // A draft whose posting is rejected prints without planned entries (posting reports the
        // rejection).
        let set = crate::unless_refused(PostingCtx::new(self.read, doc).build(ty))?;
        let Some(planned) = set.map(|set| set.gl) else {
            return Ok(Vec::new());
        };
        Ok(planned
            .iter()
            .filter(|e| !(e.amount.is_zero() && e.dr_qty.is_none() && e.cr_qty.is_none()))
            .zip(1_i64..)
            .map(|(e, n)| {
                // saturate: a planned entry without its own source belongs to the document
                // (`primary`)
                let source = e.source.as_deref().unwrap_or(PRIMARY_SOURCE);
                to_print(n, e, source)
            })
            .collect())
    }

    /// The stored GL entries that match a query, with the display texts of [`PrintEntry`], for a
    /// report form that prints the correspondence of the entries behind it (the accrual of interest
    /// for a period, `print::correspondence`).
    pub fn entries(&self, q: &crate::gl::EntryQuery) -> Result<Vec<PrintEntry>> {
        let to_print = self.entry_printer()?;
        Ok(self
            .gl_entries(q)?
            .iter()
            .map(|s| to_print(s.line_no, &s.entry, &s.source))
            .collect())
    }

    /// A GL entry with the names of its accounts and subconto, as [`PrintEntry`].
    fn entry_printer(&self) -> Result<impl Fn(i64, &GlEntry, &str) -> PrintEntry> {
        let chart = self.chart()?;
        let names = self.names();
        let account_name = move |code: &str| {
            chart
                .get(code)
                .map(|a| a.name.clone())
                // saturate: an account missing from the chart shows no name (the code stays)
                .unwrap_or_default()
        };
        let subs = move |s: &[Option<String>; 3]| -> Vec<String> {
            s.iter().flatten().map(|v| names.get(v)).collect()
        };
        Ok(move |line_no: i64, e: &GlEntry, source: &str| PrintEntry {
            line_no,
            dr: e.dr.to_string(),
            dr_name: account_name(&e.dr),
            dr_subs: subs(&e.dr_sub),
            cr: e.cr.to_string(),
            cr_name: account_name(&e.cr),
            cr_subs: subs(&e.cr_sub),
            amount: e.amount,
            qty: e.dr_qty.or(e.cr_qty),
            cur_amount: e.dr_cur.or(e.cr_cur),
            currency: e.dr_cur.or(e.cr_cur).map(|c| c.currency().to_string()),
            content: e.content.clone(),
            note: entry_note(e, &account_name, &subs),
            writer: source.to_string(),
        })
    }

    /// The object with `field$` display values of references, accounts and enumerations (the
    /// same values as in `doc.get`).
    pub fn display_row(&self, fields: &[FieldMeta], row: &Row) -> Result<Row> {
        let mut out = row.clone();
        self.enrich_row(fields, &mut out)?;
        Ok(out)
    }

    /// Display text of a non-numeric field of an enriched row ([`PrintCtx::display_row`]):
    /// reference/account/enum names, `Так`/`Ні`, dates `DD.MM.YYYY`, months `MM.YYYY`, text.
    /// Numeric fields (amounts, quantities, prices, rates, decimals, ints) are returned as stored;
    /// forms format them (`print::format`).
    pub fn field_text(&self, field: &FieldMeta, row: &Row) -> String {
        let raw = match row.get(&field.name) {
            None | Some(Value::Null) => return String::new(),
            Some(Value::String(s)) => s.clone(),
            Some(v) => v.to_string(),
        };
        let display = row
            .get(&format!("{}$", field.name))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        match field.kind {
            // saturate: a reference or enumeration without its display shows the raw value
            FieldKind::Ref | FieldKind::Enum => display.map(str::to_string).unwrap_or(raw),
            FieldKind::Account => match display {
                Some(name) => format!("{raw} {name}"),
                None => raw,
            },
            FieldKind::Bool => match row.get(&field.name) {
                Some(Value::Bool(true)) => "Так".into(),
                Some(Value::Bool(false)) => "Ні".into(),
                _ => raw,
            },
            FieldKind::Date => match kernel::parse_date(&raw) {
                Ok(d) => kernel::format_date_ua(d),
                Err(_) => raw,
            },
            FieldKind::Period => match raw.split_once('-') {
                Some((y, m)) if y.len() == 4 && m.len() == 2 => format!("{m}.{y}"),
                _ => raw,
            },
            // A composite (an address, a person's name) is shown as its single line, not its JSON,
            // as in the change log (`typed::composite`).
            FieldKind::Composite => row
                .get(&field.name)
                .and_then(|v| v.get(crate::typed::composite::PRESENTATION))
                .and_then(Value::as_str)
                // saturate: a value without a display text shows the raw value
                .map_or(raw, str::to_string),
            // The names of the values come from the row's display (`meta::validation::enrich`); an
            // empty block has no display, so there is nothing to print.
            FieldKind::Analytics | FieldKind::CostAddress => match display {
                Some(text) => text.to_string(),
                None => String::new(),
            },
            // The parts are printed by the appendix «Розподіл» of the document.
            FieldKind::AnalyticsSplit => row
                .get(&field.name)
                .map_or_else(String::new, crate::analytics::split::text),
            // Text as written; numbers as stored, the forms format them.
            FieldKind::String
            | FieldKind::Text
            | FieldKind::Int
            | FieldKind::Decimal
            | FieldKind::Amount
            | FieldKind::Qty
            | FieldKind::Price
            | FieldKind::Rate => raw,
        }
    }
}

/// Picks the forms for a target in menu order (specific forms first, then the generic ones) and
/// marks exactly one default: the first specific default, else the first generic default, else
/// the first form.
pub(crate) fn forms_for<'m>(
    forms: impl Iterator<Item = &'m PrintFormMeta>,
    applies: impl Fn(&PrintFormMeta) -> Option<bool>,
) -> Vec<PrintFormRef> {
    let mut specific = Vec::new();
    let mut generic = Vec::new();
    for f in forms {
        match applies(f) {
            Some(true) => specific.push(f),
            Some(false) => generic.push(f),
            None => {}
        }
    }
    let default_code = specific
        .iter()
        .find(|f| f.default)
        .or_else(|| generic.iter().find(|f| f.default))
        .or_else(|| specific.first())
        .or_else(|| generic.first())
        .map(|f| f.code.clone());
    specific
        .into_iter()
        .chain(generic)
        .map(|f| PrintFormRef {
            code: f.code.clone(),
            label: f.label.clone(),
            default: Some(&f.code) == default_code.as_ref(),
            languages: f.language_refs(),
            language: None,
        })
        .collect()
}

/// `Some(true)` if the form targets the document type itself, `Some(false)` if it targets any
/// document, `None` if it does not apply.
pub(crate) fn document_applicability(f: &PrintFormMeta, doc_type: &str) -> Option<bool> {
    if f.targets
        .iter()
        .any(|t| matches!(t, PrintTarget::Document(c) if c == doc_type))
    {
        Some(true)
    } else if f.targets.contains(&PrintTarget::AnyDocument) {
        Some(false)
    } else {
        None
    }
}

/// Same as [`document_applicability`] for reports.
pub(crate) fn report_applicability(f: &PrintFormMeta, code: &str) -> Option<bool> {
    if f.targets
        .iter()
        .any(|t| matches!(t, PrintTarget::Report(c) if c == code))
    {
        Some(true)
    } else if f.targets.contains(&PrintTarget::AnyReport) {
        Some(false)
    } else {
        None
    }
}

/// `Some(true)` if the form prints items of the catalog type, `None` if it does not apply.
pub(crate) fn catalog_applicability(f: &PrintFormMeta, catalog_type: &str) -> Option<bool> {
    f.prints_catalog(catalog_type).then_some(true)
}

impl ReadCtx<'_> {
    /// The print forms for items of a catalog type (`print.form.list {catalogType}`); 1004 for an
    /// unknown type.
    pub fn print_forms_of_catalog(&self, catalog_type: &str) -> Result<Vec<PrintFormRef>> {
        self.app().catalog_type(catalog_type)?;
        Ok(forms_for(self.app().print_form_metas(), |f| {
            catalog_applicability(f, catalog_type)
        }))
    }

    /// Prepares a catalog item for printing with the form `form` (the type's default form if
    /// `None`). Returns 1004 for an unknown item, an item of another type, or a form that does not
    /// print the type.
    pub fn print_catalog_source(
        &self,
        catalog_type: &str,
        id: &Id,
        form: Option<&str>,
    ) -> Result<PrintSource> {
        let item = self.catalog_item_of(catalog_type, id)?;
        let label = self
            .app()
            .catalog_meta(catalog_type)
            .map(|m| m.label.clone())
            .unwrap_or_else(|| catalog_type.to_string());
        let forms = self.print_forms_of_catalog(catalog_type)?;
        let code = pick_form(&forms, form, || {
            format!("Для довідника «{label}» не зареєстровано друкованих форм")
        })?;
        let f = self.app().print_form_impl(&code)?;
        if !f.meta().prints_catalog(catalog_type) {
            return Err(form_not_for(&code, &format!("довідника «{label}»")));
        }
        f.build(&PrintCtx::new(*self), PrintInput::CatalogItem(&item))
    }

    /// Print forms of a document (`print.form.list {document}`): the forms of its type that
    /// [apply](PrintForm::applies) to it.
    pub fn print_forms_of_document(&self, id: &Id) -> Result<Vec<PrintFormRef>> {
        let doc = self.document(id)?;
        self.document_forms(&doc)
    }

    /// The type's menu without the forms that do not apply to `doc`. If the type's default form is
    /// left out, the first remaining form (a specific one, if any) becomes the default.
    fn document_forms(&self, doc: &Document) -> Result<Vec<PrintFormRef>> {
        let ctx = PrintCtx::new(*self);
        let mut out = Vec::new();
        let mut lost_default = false;
        let mut preferred = None;
        for f in self.app().document_print_forms(&doc.doc_type) {
            let form = self.app().print_form_impl(&f.code)?;
            if form.applies(&ctx, doc)? {
                if preferred.is_none() && form.preferred_for(&ctx, doc)? {
                    preferred = Some(out.len());
                }
                let mut f = f;
                if !f.languages.is_empty() {
                    let meta = form.meta();
                    let wanted = form.default_language(&ctx, PrintInput::Document(doc))?;
                    f.language = Some(meta.default_language_of(wanted).code().to_string());
                }
                out.push(f);
            } else {
                lost_default |= f.default;
            }
        }
        if let Some(i) = preferred {
            for (j, f) in out.iter_mut().enumerate() {
                f.default = i == j;
            }
        } else if lost_default && let Some(first) = out.first_mut() {
            first.default = true;
        }
        Ok(out)
    }

    /// Prepares a document for printing with the form `form` (the default form if `None`). Returns
    /// 1004 for an unknown document or form, or a form that does not print this document.
    pub fn print_document_source(&self, id: &Id, form: Option<&str>) -> Result<PrintSource> {
        self.print_document_source_in(id, form, None)
    }

    /// [`ReadCtx::print_document_source`] in `language` (`UK`, `EN`, `UK_EN`; `None` means the
    /// form's default for the document). A language the form does not print in gives 1001.
    pub fn print_document_source_in(
        &self,
        id: &Id,
        form: Option<&str>,
        language: Option<PrintLanguage>,
    ) -> Result<PrintSource> {
        let doc = self.document(id)?;
        // A damaged stored value is not printed as blank or as the hryvnia: printing is rejected,
        // naming the field.
        crate::document::damage::ensure_intact(self, &doc)?;
        let forms = self.document_forms(&doc)?;
        let label = self
            .app()
            .document_meta(&doc.doc_type)
            .map(|m| m.label.clone())
            .unwrap_or_else(|| doc.doc_type.clone());
        let code = pick_form(&forms, form, || {
            format!("Для документа «{label}» не зареєстровано друкованих форм")
        })?;
        let f = self.app().print_form_impl(&code)?;
        // The stored metadata: the targets `App::build` derived («Розподіл рядків» of the types
        // with split rows) are there, not in `PrintForm::meta`.
        if !self
            .app()
            .print_form_metas()
            .any(|m| m.code == code && m.prints_document(&doc.doc_type))
        {
            return Err(form_not_for(&code, &format!("документа «{label}»")));
        }
        let ctx = PrintCtx::new(*self);
        if !f.applies(&ctx, &doc)? {
            let meta = f.meta();
            let specific = |code: &str| {
                self.app().print_form_metas().any(|m| {
                    m.code == code && document_applicability(m, &doc.doc_type) == Some(true)
                })
            };
            let alternatives: Vec<String> = forms
                .iter()
                .filter(|r| specific(&r.code))
                .map(|r| format!("«{}»", r.label))
                .collect();
            let hint = if alternatives.is_empty() {
                String::new()
            } else {
                format!(". Для нього призначено: {}", alternatives.join(", "))
            };
            return Err(Error::not_found(
                "printForm",
                &code,
                format!(
                    "Друкована форма «{}» не застосовується до документа {}{hint}",
                    meta.label,
                    doc_title(&label, &doc)
                ),
            ));
        }
        let input = PrintInput::Document(&doc);
        let language = resolve_language(f, &ctx, input, language)?;
        f.build(&ctx.with_language(language), input)
    }

    /// Runs a report and prepares its result for printing with the form `form` (default form
    /// when `None`).
    pub fn print_report_source(
        &self,
        code: &str,
        params: &Value,
        form: Option<&str>,
    ) -> Result<PrintSource> {
        self.print_report_source_in(code, params, form, None)
    }

    /// [`ReadCtx::print_report_source`] in `language` (`None` means the form's default for these
    /// parameters).
    pub fn print_report_source_in(
        &self,
        code: &str,
        params: &Value,
        form: Option<&str>,
        language: Option<PrintLanguage>,
    ) -> Result<PrintSource> {
        let report = self.app().report(code)?;
        let forms = self.app().report_print_forms(code);
        let label = report.meta().label;
        let form_code = pick_form(&forms, form, || {
            format!("Для звіту «{label}» не зареєстровано друкованих форм")
        })?;
        let f = self.app().print_form_impl(&form_code)?;
        if !f.meta().prints_report(code) {
            return Err(form_not_for(&form_code, &format!("звіту «{label}»")));
        }
        let result = report.run(self, params)?;
        let input = PrintInput::Report {
            code,
            params,
            result: &result,
        };
        let ctx = PrintCtx::new(*self);
        let language = resolve_language(f, &ctx, input, language)?;
        f.build(&ctx.with_language(language), input)
    }
}

/// The language a form prints `input` in: the requested one (1001 when the form does not print
/// in it), else the default of the form ([`PrintForm::default_language`],
/// [`PrintFormMeta::default_language_of`]).
fn resolve_language(
    f: &dyn PrintForm,
    ctx: &PrintCtx<'_>,
    input: PrintInput<'_>,
    requested: Option<PrintLanguage>,
) -> Result<PrintLanguage> {
    let meta = f.meta();
    match requested {
        Some(language) => {
            if !meta.prints_in(language) {
                return Err(Error::field(
                    "language",
                    format!(
                        "Форма «{}» друкується лише українською: мовою «{}» її не надруковано",
                        meta.label,
                        language.label()
                    ),
                ));
            }
            Ok(language)
        }
        None if meta.languages.is_empty() => Ok(PrintLanguage::Uk),
        None => Ok(meta.default_language_of(f.default_language(ctx, input)?)),
    }
}

fn pick_form(
    forms: &[PrintFormRef],
    requested: Option<&str>,
    none_text: impl FnOnce() -> String,
) -> Result<String> {
    match requested.map(str::trim).filter(|s| !s.is_empty()) {
        Some(code) => Ok(code.to_string()),
        None => forms
            .iter()
            .find(|f| f.default)
            .map(|f| f.code.clone())
            .ok_or_else(|| Error::not_found("printForm", "", none_text())),
    }
}

/// «Вибуття необоротних активів» № ВНА-000001 від 15.03.2026.
fn doc_title(label: &str, doc: &Document) -> String {
    let date = kernel::format_date_ua(doc.date);
    if doc.number.trim().is_empty() {
        format!("«{label}» від {date}")
    } else {
        format!("«{label}» № {} від {date}", doc.number)
    }
}

fn form_not_for(code: &str, what: &str) -> Error {
    Error::not_found(
        "printForm",
        code,
        format!("Друкована форма «{code}» не призначена для {what}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Положення № 88 п. 1.4: a primary document is never English only by default.
    #[test]
    fn a_primary_document_defaults_to_bilingual_instead_of_english() {
        let act = PrintFormMeta::new("act", "Акт")
            .multilingual()
            .primary_document();
        let invoice = PrintFormMeta::new("invoice", "Рахунок").multilingual();
        let plain = PrintFormMeta::new("plain", "Форма");
        assert_eq!(
            act.default_language_of(PrintLanguage::En),
            PrintLanguage::UkEn
        );
        assert_eq!(
            act.default_language_of(PrintLanguage::UkEn),
            PrintLanguage::UkEn
        );
        assert_eq!(
            invoice.default_language_of(PrintLanguage::En),
            PrintLanguage::En
        );
        assert_eq!(
            plain.default_language_of(PrintLanguage::En),
            PrintLanguage::Uk
        );
        assert!(plain.prints_in(PrintLanguage::Uk) && !plain.prints_in(PrintLanguage::En));
        assert_eq!(
            act.language_refs()[2].label,
            "English (додатковий примірник)"
        );
        assert_eq!(invoice.language_refs()[2].label, "English");
        assert_eq!(PrintLanguage::parse("UK_EN"), Some(PrintLanguage::UkEn));
        assert_eq!(PrintLanguage::parse("uk_en"), None);
        assert_eq!(PrintLanguage::parse("DE"), None);
    }

    #[test]
    fn file_names_are_sanitized() {
        assert_eq!(
            pdf_file_name("Видаткова накладна РН-000012 від 15.03.2026"),
            "Видаткова накладна РН-000012 від 15.03.2026.pdf"
        );
        assert_eq!(pdf_file_name("a/b: c?  d.PDF"), "a_b_ c_ d.PDF");
        assert_eq!(pdf_file_name("  "), "Документ.pdf");
    }

    #[test]
    fn default_form_prefers_specific_targets() {
        let generic = PrintFormMeta::new("generic_document", "Документ")
            .any_document()
            .default_form();
        let waybill = PrintFormMeta::new("trade.sales_waybill", "Видаткова накладна")
            .document("trade.sales_invoice")
            .default_form();
        let invoice = PrintFormMeta::new("invoice", "Рахунок").document("trade.sales_invoice");
        let all = [generic.clone(), waybill.clone(), invoice.clone()];
        let forms = forms_for(all.iter(), |f| {
            document_applicability(f, "trade.sales_invoice")
        });
        let codes: Vec<(&str, bool)> = forms.iter().map(|f| (f.code.as_str(), f.default)).collect();
        assert_eq!(
            codes,
            vec![
                ("trade.sales_waybill", true),
                ("invoice", false),
                ("generic_document", false)
            ]
        );
        let other = forms_for(all.iter(), |f| {
            document_applicability(f, "cash.bank_receipt")
        });
        assert_eq!(other.len(), 1);
        assert!(other[0].default);
        let none = forms_for(all.iter(), |f| report_applicability(f, "trial_balance"));
        assert!(none.is_empty());
        // Without any default flag the first specific form is the default one.
        let plain = [invoice];
        let forms = forms_for(plain.iter(), |f| {
            document_applicability(f, "trade.sales_invoice")
        });
        assert!(forms[0].default);
    }
}
