//! Derive macros for the domain model: one Rust struct defines the fields of a document, a catalog
//! card, a register record or a report. The derives generate the metadata (`FieldMeta`,
//! `RegisterDef`, `Column`, …), byte for byte as the `engine::meta` builders would write it, typed
//! reading (`read` / `read_draft`, with the lenient rules and error texts of
//! `engine::fields::Fields`), writing, and the field identifiers (`T::F.<field>`). The traits they
//! implement and their rules are in `engine::typed`. The `#[field(…)]` items that the macro rejects
//! (the required flag, `multiple`, conditions on a field of an operation, the names reserved for
//! the parties of a document) are in `rules.rs`.
//!
//! | derive | for | implements |
//! |---|---|---|
//! | `DocFields` | a header, a table row, a field of another module (`ext`) | `FieldSet` |
//! | `DocTotals` | the totals of a document | `FieldSet`, `Totals` |
//! | `DocOperation` | the operation: an enum with the fields of each variant | `Operation` (+ `<Op>Kind`: `FieldEnum`) |
//! | `FieldEnum` | an enum of codes: the value of an enumeration field | `FieldEnum`, `FieldValue`, `DimValue`, `ColumnValue` |
//! | `DocTables` | the table parts of a document | `TableSet` |
//! | `CatalogFields` | the `data` of a catalog item | `FieldSet`, `CatalogData` |
//! | `ReportParams` | the parameters of a report or a processing | `FieldSet`, `ReportParams` |
//! | `ReportRow` | a row of a report | `ReportRowValues` |
//! | `ReportTotals` | the totals of a report (`#[totals(of = Row)]`) | `ReportTotalsValues` |
//! | `RegisterRecord` | a record of an accumulation or information register | `RegisterRecord` / `InfoRecordValue` |
//! | `BookColumns` | the stored columns of a ledger table, each with its class | `BookColumns` |
//! | `PolicySection` | a section of the accounting policy: every field is a form option or is marked internal with a reason | `engine::policy::PolicySection` |
//!
//! There is also one attribute, `#[scoped]`, for a trait of the objects a module registers. It
//! generates a delegating impl that runs every method on behalf of the object's module (the guard
//! of the module tables, `engine::platform::acting`).
//!
//! The generated code refers to the engine as `::engine` (inside the engine this works through
//! `extern crate self as engine`).
#![allow(
    clippy::wildcard_enum_match_arm,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::as_conversions,
    clippy::string_slice,
    clippy::panic,
    clippy::let_underscore_must_use,
    reason = "a compile-time tool, not the product: a wrong input stops the build with a compile error, `_ =>` matches the open `syn` enums (`#[non_exhaustive]`)"
)]

mod aggregate;
mod attr;
mod book;
mod code_enum;
mod enum_value;
mod fields;
mod input_schema;
mod op;
mod party;
mod policy;
mod register;
mod report_row;
mod rules;
mod scoped;
mod tables;
mod util;

use proc_macro::TokenStream;
use syn::{DeriveInput, parse_macro_input};

fn expand(r: syn::Result<proc_macro2::TokenStream>) -> TokenStream {
    match r {
        Ok(t) => t.into(),
        Err(e) => e.to_compile_error().into(),
    }
}

/// The fields of a document header or a table row (`FieldSet`).
#[proc_macro_derive(DocFields, attributes(field, fields))]
pub fn derive_doc_fields(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand(fields::derive(&input, fields::Mode::Doc))
}

/// The totals of a document (`FieldSet` and `Totals`: the labels of `meta.documentTypes[].totals`).
#[proc_macro_derive(DocTotals, attributes(field))]
pub fn derive_doc_totals(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand(fields::derive(&input, fields::Mode::Totals))
}

/// The `data` of a catalog item (`FieldSet` and `CatalogData`).
#[proc_macro_derive(CatalogFields, attributes(field, fields))]
pub fn derive_catalog_fields(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand(fields::derive(&input, fields::Mode::Catalog))
}

/// The parameters of a report or a processing (`FieldSet` and `ReportParams`).
#[proc_macro_derive(ReportParams, attributes(field))]
pub fn derive_report_params(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand(fields::derive(&input, fields::Mode::Params))
}

/// The operation of a document: an enum whose variants hold their fields (`Operation`).
#[proc_macro_derive(DocOperation, attributes(op, op_fields, field))]
pub fn derive_doc_operation(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand(op::derive(&input))
}

/// The step of `engine::input!` before `livr::schema!`: `{"one_of": Enum}` takes the codes of the
/// enum ([`input_schema`]). Use it through `engine::input!`.
#[doc(hidden)]
#[proc_macro]
pub fn input_schema(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as input_schema::SchemaInput);
    expand(input_schema::expand(input))
}

/// A list of codes: `ALL`, `code`, `label`, `parse` and `store::codes::CodeEnum`
/// (`#[code_enum(closed)]` marks a closed list, whose column carries a `CHECK`).
#[proc_macro_derive(CodeEnum, attributes(value, code_enum))]
pub fn derive_code_enum(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand(code_enum::derive(&input))
}

/// An enum of codes: the value of an enumeration field (`FieldEnum`, `FieldValue`, …) and a list
/// of codes (`CodeEnum`, `#[code_enum(closed)]`).
#[proc_macro_derive(FieldEnum, attributes(value, code_enum))]
pub fn derive_field_enum(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand(enum_value::derive(&input))
}

/// The table parts of a document (`TableSet`).
#[proc_macro_derive(DocTables, attributes(table))]
pub fn derive_doc_tables(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand(tables::derive(&input))
}

/// A fold of the books: the structure is the one declaration of its table and of the member of its
/// family, with `#[key]` columns and `#[fold(sum)]` values (`aggregate.rs`).
#[proc_macro_derive(Aggregate, attributes(aggregate, key, fold))]
pub fn derive_aggregate(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand(aggregate::derive(input))
}

/// The stored columns of a table of the books (`led_core_gl_entries`, `led_core_reg_movements`,
/// `pri_core_info_records`), each with its class `#[col(closing_input | protected | technical)]`:
/// the lists of columns of the core are generated from it.
#[proc_macro_derive(BookColumns, attributes(book, col))]
pub fn derive_book_columns(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand(book::derive(&input))
}

/// A record of an accumulation register or an information register.
#[proc_macro_derive(RegisterRecord, attributes(register, dim, resource, value, attr))]
pub fn derive_register_record(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand(register::derive(&input))
}

/// A row of a report: its fields are the columns (`ReportRowValues`).
#[proc_macro_derive(ReportRow, attributes(column))]
pub fn derive_report_row(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand(report_row::derive(&input))
}

/// The totals of a report: the columns of a row structure (`ReportTotalsValues`).
#[proc_macro_derive(ReportTotals, attributes(totals))]
pub fn derive_report_totals(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand(report_row::derive_totals(&input))
}

/// A section of the accounting policy: together with `DocFields`, every field is an option of the
/// policy form of its class (`#[option(element | tax_choice | org_setting)]`) or is
/// `#[option(internal, reason = "…")]`; `#[policy(section = "<key>")]` names the section.
#[proc_macro_derive(PolicySection, attributes(policy, option))]
pub fn derive_policy_section(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand(policy::derive(&input))
}

/// For a trait whose objects a module registers (a document type, a port, a step): implements the
/// trait for `engine::platform::acting::Scoped<T>`, running every method of the wrapped object as
/// the module that registered it.
#[proc_macro_attribute]
pub fn scoped(attr: TokenStream, item: TokenStream) -> TokenStream {
    if !attr.is_empty() {
        return syn::Error::new(
            proc_macro2::Span::call_site(),
            "#[scoped] takes no arguments",
        )
        .to_compile_error()
        .into();
    }
    let item = parse_macro_input!(item as syn::ItemTrait);
    expand(scoped::expand(item))
}
