//! Print forms rendered to PDF.
//!
//! * [`render()`]: turns a [`PrintSource`] (Typst template + JSON data) into a PDF, with Typst used
//!   as a library: embedded fonts (Liberation Sans, SIL OFL 1.1, `fonts/`), the shared blocks
//!   [`LIB_TYP`] (`/lib.typ`), deterministic output;
//! * [`lang`]: forms printed in Ukrainian, English or both;
//! * [`words`]: amounts in words, in the currency of the amount (`words(CurAmount)`,
//!   `words_uah(Amount)`); [`format`]: amounts, quantities, dates and names as printed;
//! * [`totals`]: form totals by currency, with a total line and a line in words for each currency;
//! * [`correspondence`]: the account correspondence taken from the document's entries; forms print
//!   «Дт …» / «Кт …» only through it;
//! * [`commission`]: parses the members of a commission from the free text of an act, the same way
//!   for every form (ст. 9 Закону № 996-XIV);
//! * [`data`]: building blocks of form data: the frame with a watermark for the document state,
//!   signatures, tables with fitted column widths;
//! * [`generic`]: the forms that are always present: `generic_document`, `generic_report`,
//!   `accounting_note`;
//! * [`policy_order`]: «Наказ про облікову політику» of the report `accounting_policy`;
//! * [`split`]: «Розподіл рядків», the appendix of a document whose rows were split with
//!   «Розподілити рядок» (offered for every type whose rows can be split);
//! * [`PrintModule`]: registers these forms and the RPC methods `print.form.list`,
//!   `print.document`, `print.report`, `print.reportXlsx`, `print.catalogItem`;
//! * [`xlsx`]: any report result as an XLSX workbook with grouped rows;
//! * [`samples`]: builders of sample documents for the print samples of modules;
//! * [`testing`]: PDF text extraction and page count in pure Rust, render helpers for tests.
#![forbid(unsafe_code)]
#![deny(clippy::fn_params_excessive_bools, clippy::struct_excessive_bools)]
#![deny(clippy::float_arithmetic)]
#![cfg_attr(
    test,
    allow(
        clippy::as_conversions,
        clippy::wildcard_enum_match_arm,
        clippy::string_slice,
        clippy::let_underscore_must_use,
        reason = "the `#[cfg(test)]` modules: the rules guard the production code, which \
                  the build without `test` checks; clippy.toml exempts unwrap/expect/panic there"
    )
)]

pub mod commission;
pub mod correspondence;
pub mod data;
pub mod format;
pub mod generic;
pub mod lang;
pub mod marks;
pub mod policy_order;
pub mod registers;
mod render;
pub mod samples;
pub mod split;
pub mod templates;
pub mod testing;
pub mod totals;
pub mod usecases;
pub mod words;
pub mod xlsx;

pub use engine::{PrintCtx, PrintForm, PrintFormMeta, PrintInput, PrintSource, PrintTarget};
pub use render::{FONT_FAMILY, LIB_TYP, Rendered, render};
pub use totals::CurrencyTotals;

use engine::app::CoreBuilder;
use engine::{Module, ModuleBuilder, PlatformModule, ReadCtx, Result};
use kernel::Id;
use serde_json::{Value, json};

/// MIME type of rendered forms.
pub const CONTENT_TYPE: &str = "application/pdf";

/// The print module: generic forms and the `print.*` RPC methods. Registered by the server
/// right after the engine; tests of module forms add it to their `TestApp`.
pub struct PrintModule;

impl Module for PrintModule {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("print", "Друковані форми")
            .applies_to_all("друк документів і звітів потрібен кожній організації")
            .version(env!("CARGO_PKG_VERSION"))
    }

    /// Registers the `print.*` methods, the platform's sample group and the standard «Друк» command
    /// (the core's `PrintMethods` extension point).
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        // Platform forms come first in the sample catalog.
        m.contribute::<samples::SampleGroups>(samples::group("Ядро"));
        usecases::register(m);
        // The standard «Друк» command for every printable document and catalog type.
        {
            use engine::usecase::Query;
            m.contribute::<engine::app::PrintMethods>(engine::app::MethodPair(
                usecases::PrintDocument::NAME.to_string(),
                usecases::PrintCatalogItem::NAME.to_string(),
            ));
        }
    }
}

impl PlatformModule for PrintModule {
    /// Declares the sample extension points and registers all the print forms of the crate, in
    /// order: the generic forms for every document or report (`Any*`) and the forms for core
    /// objects.
    fn register_core(&self, c: &mut CoreBuilder<'_>) {
        c.point::<samples::Samples>()
            .point::<samples::SampleGroups>()
            .print_form(generic::GenericDocument)
            .print_form(generic::GenericReport)
            .print_form(generic::AccountingNote)
            .print_form(split::SplitAppendix)
            .print_form(registers::AccountingRegister356)
            .print_form(registers::GeneralLedgerBook)
            .print_form(policy_order::PolicyOrderForm);
    }
}

/// A printed form: the PDF and the file name offered to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Printed {
    pub file_name: String,
    pub pdf: Vec<u8>,
    pub pages: usize,
}

/// A file of a print form for the client to save or show: `print.document`, `print.report`,
/// `print.catalogItem` (PDF, with `pages`) and `print.reportXlsx` (XLSX, with `rows`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PrintFile {
    pub file_name: String,
    /// `application/pdf` or the type of an XLSX workbook.
    pub content_type: String,
    /// Number of pages of a PDF.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pages: Option<usize>,
    #[schemars(with = "engine::usecase::refs::File")]
    pub base64: String,
    /// Number of report rows in an XLSX workbook.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<usize>,
}

impl Printed {
    /// The `print.document` / `print.report` result:
    /// `{fileName, contentType: "application/pdf", pages, base64}`.
    pub fn to_file(&self) -> PrintFile {
        use base64::Engine as _;
        PrintFile {
            file_name: self.file_name.clone(),
            content_type: CONTENT_TYPE.to_string(),
            pages: Some(self.pages),
            base64: base64::engine::general_purpose::STANDARD.encode(&self.pdf),
            rows: None,
        }
    }

    /// [`Printed::to_file`] as JSON.
    pub fn to_json(&self) -> Value {
        json!(self.to_file())
    }
}

/// Renders a prepared source.
pub fn render_source(source: &PrintSource) -> Result<Printed> {
    let r = render(source)?;
    Ok(Printed {
        file_name: source.file_name.clone(),
        pdf: r.pdf,
        pages: r.pages,
    })
}

/// Prints a document with the form `form` (its default form when `None`).
pub fn print_document(ctx: &ReadCtx<'_>, id: &Id, form: Option<&str>) -> Result<Printed> {
    render_source(&ctx.print_document_source(id, form)?)
}

/// [`print_document`] in `language` (`UK`, `EN`, `UK_EN`); `None` means the form's default for the
/// document.
pub fn print_document_in(
    ctx: &ReadCtx<'_>,
    id: &Id,
    form: Option<&str>,
    language: Option<engine::PrintLanguage>,
) -> Result<Printed> {
    render_source(&ctx.print_document_source_in(id, form, language)?)
}

/// Prints an item of a catalog with the form `form` (the default form of its type when `None`).
pub fn print_catalog_item(
    ctx: &ReadCtx<'_>,
    catalog_type: &str,
    id: &Id,
    form: Option<&str>,
) -> Result<Printed> {
    render_source(&ctx.print_catalog_source(catalog_type, id, form)?)
}

/// Runs a report and prints its result with the form `form` (default when `None`).
pub fn print_report(
    ctx: &ReadCtx<'_>,
    code: &str,
    params: &Value,
    form: Option<&str>,
) -> Result<Printed> {
    render_source(&ctx.print_report_source(code, params, form)?)
}

/// [`print_report`] in `language`.
pub fn print_report_in(
    ctx: &ReadCtx<'_>,
    code: &str,
    params: &Value,
    form: Option<&str>,
    language: Option<engine::PrintLanguage>,
) -> Result<Printed> {
    render_source(&ctx.print_report_source_in(code, params, form, language)?)
}
