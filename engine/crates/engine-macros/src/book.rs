//! `BookColumns`: a structure whose fields are the stored columns of a table of the books
//! (`led_core_gl_entries`, `led_core_reg_movements`, `pri_core_info_records`). It is one
//! declaration of the columns, each with its class and its logical type, from which every list of
//! columns of the core is generated.
//!
//! ```ignore
//! #[derive(BookColumns)]
//! #[book(table = tables::GL_ENTRIES, tag = "gl", rowid = "id")]
//! pub struct GlEntryRow<'a> {
//!     #[col(closing_input, uuid)]
//!     pub recorder_id: Id,
//!     #[col(technical, int)]
//!     pub line_no: i64,
//!     #[col(protected, text)]
//!     pub content: &'a str,
//!     …
//! }
//! ```
//!
//! * `#[book(table = <the declaration>, tag = "…")]` sets the table: its `table!` declaration in
//!   the catalog of the tables (a constant of `engine::platform::storage::tables`; the SQL name is
//!   taken from it at compile time, `engine::typed::book_sql_name`), and the tag of its canonical
//!   line (`engine::platform::ledger::canonical`); `rowid = "…"` names an `INTEGER PRIMARY KEY`
//!   that the database assigns: a technical column, not a field.
//! * every field has `#[col(<class>, <logical type>)]`: **one** class and **one** logical type; a
//!   field without either is a compile error. The name of the column is the name of the field.
//!   * the classes: `closing_input`: what the closing reads and decides by (both fingerprints of
//!     the closing, the period lock, the journal, the digest of a document); `analytic`: what the
//!     closing only carries over (the full fingerprint only, the period lock, the journal, the
//!     digest); `protected`: a fact of the books that the closing does not read, such as the text
//!     of an entry (the period lock, the journal, the digest); `technical`: the numbering and the
//!     links of the program (`line_no`, `explain_subject`), covered by none of them;
//!   * the logical types of the columns: `int`, `money`, `quantity`, `resource`, `text`, `code`,
//!     `uuid`, `hash`, `date`, `json`; the canonical line encodes a value by its logical type, not
//!     by the storage class a driver returned.
//! * `f32`, `f64` and `Vec<u8>` / `[u8]` are rejected: `REAL` and `BLOB` have no canonical form in
//!   the books.
//!
//! Generated: the trait `BookColumns` (the table, the columns with their classes and logical types,
//! the `SELECT` list of every stored column, `INSERT`, the list of the guarded columns), the
//! inherent `insert_params` and `guarded_params` (the values of a row in the order of `INSERT` and
//! of the guarded columns) and `canonical_line`, the line of the row about to be written, built by
//! the one definition (`engine::platform::ledger::canonical`).

use proc_macro2::TokenStream;
use quote::quote;
use syn::spanned::Spanned;
use syn::{Data, DeriveInput, Fields, Ident};

use crate::attr::{self, Item, err};

/// The class of a column: [`engine::platform::ledger::columns::DataClass`].
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    ClosingInput,
    Analytic,
    Protected,
    Technical,
}

impl Class {
    fn of(name: &str) -> Option<Class> {
        match name {
            "closing_input" => Some(Class::ClosingInput),
            "analytic" => Some(Class::Analytic),
            "protected" => Some(Class::Protected),
            "technical" => Some(Class::Technical),
            _ => None,
        }
    }

    fn path(self) -> TokenStream {
        match self {
            Class::ClosingInput => quote! { ::engine::typed::DataClass::ClosingInput },
            Class::Analytic => quote! { ::engine::typed::DataClass::Analytic },
            Class::Protected => quote! { ::engine::typed::DataClass::Protected },
            Class::Technical => quote! { ::engine::typed::DataClass::Technical },
        }
    }

    /// Whether the period lock, the journal and the digest compare it.
    fn guarded(self) -> bool {
        match self {
            Class::ClosingInput | Class::Analytic | Class::Protected => true,
            Class::Technical => false,
        }
    }
}

/// The logical types of the columns of the books ([`engine::platform::ledger::columns::Logical`]).
const LOGICAL: &[(&str, &str)] = &[
    ("int", "Int"),
    ("money", "Money"),
    ("quantity", "Quantity"),
    ("resource", "Resource"),
    ("text", "Text"),
    ("code", "Code"),
    ("uuid", "Uuid"),
    ("hash", "Hash"),
    ("date", "Date"),
    ("json", "Json"),
];

/// The `Logical` variant for a `#[col(…)]` flag.
fn logical_of(name: &str) -> Option<&'static str> {
    LOGICAL.iter().find(|(c, _)| *c == name).map(|(_, v)| *v)
}

/// The class of an item list of `#[col(…)]` or `#[field(…)]`, such as `closing_input`, `protected`
/// or `technical`: at most one flag. `None` if there is none.
pub fn class_of(items: &[Item], attr_name: &str) -> syn::Result<Option<(Ident, &'static str)>> {
    let mut found: Option<(Ident, &'static str)> = None;
    for item in items {
        let name = item.name().to_string();
        let code = match name.as_str() {
            "closing_input" => "closing_input",
            "protected" => "protected",
            "technical" => "technical",
            // The class `posting_input` applies only to the fields of a card: postings read the
            // card, and the books are what they wrote.
            "posting_input" if attr_name != "col" => "posting_input",
            "posting_input" => {
                return Err(err(
                    item.name().span(),
                    "`posting_input` is a class of a field of a card: a column of the books is closing_input | analytic | protected | technical",
                ));
            }
            // The class `analytic` applies only to the columns of the books: a card has no field
            // that the closing carries over (the derived dimensions are a dated record).
            "analytic" if attr_name == "col" => "analytic",
            "analytic" => {
                return Err(err(
                    item.name().span(),
                    "`analytic` is a class of a column of the books: a field of a card is closing_input | posting_input | protected | technical",
                ));
            }
            _ => continue,
        };
        let Item::Flag(i) = item else {
            return Err(err(item.name().span(), format!("`{name}` is a flag")));
        };
        if let Some((other, _)) = &found {
            return Err(err(
                i.span(),
                format!(
                    "`#[{attr_name}(…)]`: one class — `{other}` is already given (closing_input | posting_input | analytic | protected | technical)"
                ),
            ));
        }
        found = Some((i.clone(), code));
    }
    Ok(found)
}

struct Column {
    ident: Ident,
    class: Class,
    logical: &'static str,
    /// The field is an `Option<_>`: the column may be `NULL`.
    nullable: bool,
}

/// Whether the type is a float or a blob (refused in the books).
fn real_or_blob(ty: &syn::Type) -> bool {
    let text = quote!(#ty).to_string().replace(' ', "");
    ["f64", "f32", "Vec<u8>", "[u8]"]
        .iter()
        .any(|t| text.contains(t))
}

pub fn derive(input: &DeriveInput) -> syn::Result<TokenStream> {
    let Data::Struct(data) = &input.data else {
        return Err(err(
            input.ident.span(),
            "the columns of a table of the books are a struct with named fields",
        ));
    };
    let Fields::Named(named) = &data.fields else {
        return Err(err(
            input.ident.span(),
            "the columns of a table of the books are a struct with named fields",
        ));
    };
    let mut table: Option<syn::Expr> = None;
    let mut tag = None;
    let mut rowid = None;
    for item in attr::items(&input.attrs, "book")? {
        match (item.name().to_string().as_str(), &item) {
            ("table", Item::Value(_, e)) => table = Some(e.clone()),
            ("tag", _) => tag = Some(attr::lit_str(&item)?),
            ("rowid", _) => rowid = Some(attr::lit_str(&item)?),
            (other, _) => {
                return Err(err(
                    item.name().span(),
                    format!(
                        "`#[book({other})]`: `table = <declaration>`, `tag = \"…\"`, `rowid = \"…\"`"
                    ),
                ));
            }
        }
    }
    let table = table.ok_or_else(|| {
        err(
            input.ident.span(),
            "`#[book(table = <the declaration of the table>, tag = \"…\")]` names the table",
        )
    })?;
    let tag = tag.ok_or_else(|| {
        err(
            input.ident.span(),
            "`#[book(tag = \"…\")]` — the tag of the canonical line",
        )
    })?;
    let mut columns = Vec::new();
    for f in &named.named {
        let ident = f
            .ident
            .clone()
            .ok_or_else(|| err(f.span(), "named fields expected"))?;
        let items = attr::items(&f.attrs, "col")?;
        if let Some(i) = items.iter().find(|i| {
            let n = i.name().to_string();
            Class::of(&n).is_none() && logical_of(&n).is_none()
        }) {
            return Err(err(
                i.name().span(),
                "`#[col(…)]` takes the class (closing_input | analytic | protected | technical) and the logical type (int | money | quantity | resource | text | code | uuid | hash | date | json)",
            ));
        }
        let Some((_, code)) = class_of(&items, "col")? else {
            return Err(err(
                ident.span(),
                format!(
                    "the column `{ident}` has no class: `#[col(closing_input | analytic | protected | technical, …)]` (the closing reads it / carries it over / a fact of the books / a link of the program)"
                ),
            ));
        };
        let class = Class::of(code).ok_or_else(|| err(ident.span(), "unknown class"))?;
        let logicals: Vec<&'static str> = items
            .iter()
            .filter_map(|i| logical_of(&i.name().to_string()))
            .collect();
        let logical = match logicals.as_slice() {
            [one] => *one,
            [] => {
                return Err(err(
                    ident.span(),
                    format!(
                        "the column `{ident}` has no logical type: `#[col(…, int | money | quantity | resource | text | code | uuid | hash | date | json)]` (types.tsv; the canonical line encodes by it)"
                    ),
                ));
            }
            _ => return Err(err(ident.span(), "one logical type per column")),
        };
        if real_or_blob(&f.ty) {
            return Err(err(
                f.ty.span(),
                "a column of the books is not REAL or BLOB: `f32`, `f64` and bytes have no canonical form",
            ));
        }
        if Some(ident.to_string()) == rowid {
            return Err(err(
                ident.span(),
                "the rowid is assigned by the base: it is not a field",
            ));
        }
        let ty = &f.ty;
        let nullable = quote!(#ty)
            .to_string()
            .replace(' ', "")
            .starts_with("Option<");
        columns.push(Column {
            ident,
            class,
            logical,
            nullable,
        });
    }

    let name = &input.ident;
    let (impl_g, ty_g, where_g) = input.generics.split_for_impl();
    let col_name = |c: &Column| c.ident.to_string();
    let t = quote! { ::engine::typed::book_sql_name(#table) };

    let mut metas = Vec::new();
    if let Some(r) = &rowid {
        let class = Class::Technical.path();
        metas.push(quote! { ::engine::typed::BookColumn { name: #r, class: #class, logical: ::engine::typed::Logical::RowId, nullable: false, rowid: true } });
    }
    for c in &columns {
        let n = col_name(c);
        let class = c.class.path();
        let logical = Ident::new(c.logical, proc_macro2::Span::call_site());
        let nullable = c.nullable;
        metas.push(quote! { ::engine::typed::BookColumn { name: #n, class: #class, logical: ::engine::typed::Logical::#logical, nullable: #nullable, rowid: false } });
    }

    let all: Vec<String> = columns.iter().map(col_name).collect();
    // Every stored column, with the rowid first, in the order of `COLUMNS`.
    let select = rowid
        .iter()
        .cloned()
        .chain(all.iter().cloned())
        .collect::<Vec<_>>()
        .join(", ");
    let placeholders: Vec<String> = (1..=all.len()).map(|i| format!("?{i}")).collect();
    let insert_tail = format!("({}) VALUES ({})", all.join(", "), placeholders.join(", "));
    // The guarded columns are sorted by the byte order of their names, the order of the pairs in
    // the canonical line, so it never sorts them per row.
    let mut guarded: Vec<&Column> = columns.iter().filter(|c| c.class.guarded()).collect();
    guarded.sort_by_key(|c| c.ident.to_string());
    let guarded_list = guarded
        .iter()
        .map(|c| col_name(c))
        .collect::<Vec<_>>()
        .join(", ");
    let guarded_metas: Vec<TokenStream> = guarded
        .iter()
        .map(|c| {
            let n = col_name(c);
            let class = c.class.path();
            let logical = Ident::new(c.logical, proc_macro2::Span::call_site());
            let nullable = c.nullable;
            quote! { ::engine::typed::BookColumn { name: #n, class: #class, logical: ::engine::typed::Logical::#logical, nullable: #nullable, rowid: false } }
        })
        .collect();
    let n_all = all.len();
    let n_line = guarded.len();
    let all_idents: Vec<&Ident> = columns.iter().map(|c| &c.ident).collect();
    let line_idents: Vec<&Ident> = guarded.iter().map(|c| &c.ident).collect();
    let rowid_tokens = match &rowid {
        Some(r) => quote! { ::core::option::Option::Some(#r) },
        None => quote! { ::core::option::Option::None },
    };
    Ok(quote! {
        impl #impl_g ::engine::typed::BookColumns for #name #ty_g #where_g {
            const DECLARATION: ::engine::platform::storage::Table = #table;
            const TABLE: &'static str = #t;
            const TAG: &'static str = #tag;
            const ROWID: ::core::option::Option<&'static str> = #rowid_tokens;
            const COLUMNS: &'static [::engine::typed::BookColumn] = &[#(#metas),*];
            const SELECT: &'static str = #select;
            const INSERT: &'static str = ::engine::__const_concat!("INSERT INTO ", #t, #insert_tail);
            const GUARDED_COLUMNS: &'static str = #guarded_list;
            const GUARDED: &'static [::engine::typed::BookColumn] = &[#(#guarded_metas),*];
        }

        #[allow(dead_code)]
        impl #impl_g #name #ty_g #where_g {
            /// The values of the row in the order of `INSERT` (every column but the rowid).
            pub fn insert_params(&self) -> [&dyn ::rusqlite::ToSql; #n_all] {
                [#(&self.#all_idents as &dyn ::rusqlite::ToSql),*]
            }

            /// The values of the guarded columns (`closing_input`, `analytic`, `protected`), in
            /// the order of `GUARDED_COLUMNS` (the byte order of the names).
            pub fn guarded_params(&self) -> [&dyn ::rusqlite::ToSql; #n_line] {
                [#(&self.#line_idents as &dyn ::rusqlite::ToSql),*]
            }

            /// The canonical line of the row about to be written: the one definition
            /// (`engine::platform::ledger::canonical`) applied to the values as they are bound, so
            /// the bytes match the line of the stored row.
            pub fn canonical_line(&self) -> ::engine::error::Result<::std::vec::Vec<u8>> {
                ::engine::platform::ledger::canonical::line_of_params::<Self>(&self.guarded_params())
            }
        }
    })
}
