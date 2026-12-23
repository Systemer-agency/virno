//! `ReportRow`: a structure is a report row; its fields are the columns. The column type comes from
//! the type of the field (`Amount` gives `amount`, `NaiveDate` gives `date`, …;
//! `kind = ColumnKind::Text` overrides it, and so does the old `kind = "text"`); an `Option` is a
//! blank cell. Options of `#[column(…)]`: `label = …`, `rename = "…"`, `kind = …` and the builders
//! of `Column` (`state`, `currency_of(Self::F.currency)`, `group("…")`, `hint("…")`). An amount in
//! a currency (`CurAmount`) is an `amount` column whose cell is the number; it needs
//! `currency_of = Self::F.<the column of the code of the currency>`.
//!
//! `ReportTotals`: `#[totals(of = Row)]` marks a report's totals, whose fields are columns of the
//! row structure `Row`, of the same types (a compile error otherwise); their cells are written as
//! the row writes them (`result.set_totals(&t)`).

use proc_macro2::TokenStream;
use quote::{format_ident, quote, quote_spanned};
use syn::spanned::Spanned;
use syn::{Data, DeriveInput, Fields};

use crate::attr::{self, Item, err};
use crate::util::{camel, option_inner};

pub fn derive(input: &DeriveInput) -> syn::Result<TokenStream> {
    if !input.generics.params.is_empty() {
        return Err(err(
            input.generics.span(),
            "a report row has no generic parameters",
        ));
    }
    let Data::Struct(data) = &input.data else {
        return Err(err(
            input.ident.span(),
            "a report row is a struct with named fields",
        ));
    };
    let Fields::Named(named) = &data.fields else {
        return Err(err(
            input.ident.span(),
            "a report row is a struct with named fields",
        ));
    };
    let name = &input.ident;
    let vis = &input.vis;
    let ids = format_ident!("{}Fields", name);
    let mut columns = Vec::new();
    let mut cells = Vec::new();
    let mut id_fields = Vec::new();
    let mut id_inits = Vec::new();
    for f in &named.named {
        let ident = f
            .ident
            .clone()
            .ok_or_else(|| err(f.span(), "named fields expected"))?;
        let (inner, optional) = match option_inner(&f.ty) {
            Some(t) => (t.clone(), true),
            None => (f.ty.clone(), false),
        };
        let mut key = camel(&ident.to_string());
        let mut label = None;
        let mut kind = None;
        let mut builders = Vec::new();
        for item in attr::items(&f.attrs, "column")? {
            match (item.name().to_string().as_str(), &item) {
                ("label", Item::Value(_, e)) => label = Some(e.clone()),
                ("rename", _) => key = attr::lit_str(&item)?,
                ("kind", Item::Value(_, e)) => kind = Some(e.clone()),
                _ => builders.push(item),
            }
        }
        let label =
            label.ok_or_else(|| err(ident.span(), "`#[column(label = \"…\")]` expected"))?;
        let cur = crate::fields::is_cur_amount(&inner);
        if cur && !builders.iter().any(|i| i.name() == "currency_of") {
            return Err(err(
                f.ty.span(),
                "an amount in a currency needs the column of its currency: `#[column(currency_of = Self::F.<column>)]`",
            ));
        }
        let col_type = match (kind, cur) {
            (Some(syn::Expr::Lit(l)), _) => quote! { #l },
            (Some(k), _) => quote! { (#k).code() },
            (None, true) => quote! { "amount" },
            (None, false) => quote! { <#inner as ::engine::typed::ColumnValue>::COL_TYPE },
        };
        let calls = builders.iter().map(Item::builder_call);
        columns.push(quote! {
            ::engine::report::Column::new(#key, #label, #col_type) #(#calls)*
        });
        cells.push(cell_stmt(
            &inner,
            optional,
            cur,
            &quote! { #key },
            &quote! { self.#ident },
        ));
        id_fields.push(quote! { pub #ident: ::engine::typed::FieldId<#inner> });
        let id = crate::fields::field_id(&key, &quote! { #label }, &inner);
        id_inits.push(quote! { #ident: #id });
    }
    Ok(quote! {
        #[doc = "The identifiers of the columns of the row."]
        #[derive(Clone, Copy, Debug)]
        #[allow(dead_code)]
        #vis struct #ids { #(#id_fields,)* }

        #[allow(dead_code)]
        impl #name {
            /// The identifiers of the columns: `Self::F.<column>`.
            pub const F: #ids = #ids { #(#id_inits,)* };
        }

        impl ::engine::typed::ReportRowValues for #name {
            fn columns() -> ::std::vec::Vec<::engine::report::Column> {
                ::std::vec![#(#columns),*]
            }

            fn cells(&self) -> ::engine::fields::Row {
                let mut row = ::engine::fields::Row::new();
                #(#cells)*
                row
            }
        }
    })
}

/// The statement writing the cell of a value `v` (an expression of the field) into `row`.
fn cell_stmt(
    inner: &syn::Type,
    optional: bool,
    cur: bool,
    key: &TokenStream,
    v: &TokenStream,
) -> TokenStream {
    match (cur, optional) {
        (true, true) => quote! { ::engine::typed::__private::cell_cur_opt(&mut row, #key, &#v); },
        (true, false) => quote! { ::engine::typed::__private::cell_cur(&mut row, #key, &#v); },
        (false, true) => {
            quote! { ::engine::typed::__private::cell_opt::<#inner>(&mut row, #key, &#v); }
        }
        (false, false) => {
            quote! { ::engine::typed::__private::cell::<#inner>(&mut row, #key, &#v); }
        }
    }
}

/// `ReportTotals`: see the module.
pub fn derive_totals(input: &DeriveInput) -> syn::Result<TokenStream> {
    if !input.generics.params.is_empty() {
        return Err(err(
            input.generics.span(),
            "the totals of a report have no generic parameters",
        ));
    }
    let Data::Struct(data) = &input.data else {
        return Err(err(
            input.ident.span(),
            "the totals of a report are a struct with named fields",
        ));
    };
    let Fields::Named(named) = &data.fields else {
        return Err(err(
            input.ident.span(),
            "the totals of a report are a struct with named fields",
        ));
    };
    let mut of = None;
    for item in attr::items(&input.attrs, "totals")? {
        match (item.name().to_string().as_str(), &item) {
            ("of", Item::Value(_, e)) => of = Some(e.clone()),
            _ => {
                return Err(err(
                    item.name().span(),
                    "`#[totals(of = Row)]`: the structure of the row of the report",
                ));
            }
        }
    }
    let name = &input.ident;
    let of = of.ok_or_else(|| {
        err(
            name.span(),
            "`#[totals(of = Row)]` expected: the totals are of the columns of the row structure",
        )
    })?;
    let mut checks = Vec::new();
    let mut cells = Vec::new();
    for f in &named.named {
        let ident = f
            .ident
            .clone()
            .ok_or_else(|| err(f.span(), "named fields expected"))?;
        if let Some(a) = f.attrs.iter().find(|a| a.path().is_ident("column")) {
            return Err(err(
                a.span(),
                "a total is the column of the row with the same name: its options are on the row",
            ));
        }
        let (inner, optional) = match option_inner(&f.ty) {
            Some(t) => (t.clone(), true),
            None => (f.ty.clone(), false),
        };
        // Checks that the row has a column with the same Rust name and type, and takes its key.
        checks.push(quote_spanned! {f.ty.span()=>
            let _: ::engine::typed::FieldId<#inner, _> = <#of>::F.#ident;
        });
        let key = quote! { <#of>::F.#ident.name() };
        let cur = crate::fields::is_cur_amount(&inner);
        cells.push(cell_stmt(
            &inner,
            optional,
            cur,
            &key,
            &quote! { self.#ident },
        ));
    }
    Ok(quote! {
        const _: () = {
            #[allow(dead_code)]
            fn columns_of_the_row() {
                #(#checks)*
            }
        };

        impl ::engine::typed::ReportTotalsValues for #name {
            fn cells(&self) -> ::engine::fields::Row {
                let mut row = ::engine::fields::Row::new();
                #(#cells)*
                row
            }
        }
    })
}
