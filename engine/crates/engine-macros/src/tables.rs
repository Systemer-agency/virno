//! `DocTables`: the table parts of a document as one structure, with each field a `Vec<Row>` of a
//! `DocFields` row with `#[table(label = …)]`:
//!
//! ```ignore
//! #[derive(DocTables, Debug, Clone, PartialEq)]
//! pub struct SalesInvoiceTables {
//!     #[table(label = "Товари")]
//!     pub goods: Vec<GoodsLine>,
//!     #[table(label = "Послуги", rename = "works")]
//!     pub services: Vec<ServiceLine>,
//! }
//! ```
//!
//! Options of a table: `label = …` (required), `rename = "…"` (the name of the table part; by
//! default the Rust name in camelCase); every other item is a builder of `TableMeta`
//! (`matrix(MatrixShape::new(…))`). The derive gives `T::F.<table>` (a `TableId` of the rows),
//! `TableSet` (the metadata of the tables, the reading of every row with the error paths of the
//! save `goods[0].qty` and «Товари, рядок 1: …», the writing) and `<T>Draft`.

use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::spanned::Spanned;
use syn::{Data, DeriveInput, Fields, GenericArgument, PathArguments, Type};

use crate::attr::{self, Item, err};
use crate::util::camel;

/// `T` of `Vec<T>`.
fn vec_inner(ty: &Type) -> Option<&Type> {
    let Type::Path(p) = ty else { return None };
    let last = p.path.segments.last()?;
    if last.ident != "Vec" {
        return None;
    }
    let PathArguments::AngleBracketed(args) = &last.arguments else {
        return None;
    };
    match args.args.first() {
        Some(GenericArgument::Type(t)) if args.args.len() == 1 => Some(t),
        _ => None,
    }
}

pub fn derive(input: &DeriveInput) -> syn::Result<TokenStream> {
    if !input.generics.params.is_empty() {
        return Err(err(
            input.generics.span(),
            "the tables of a document have no generic parameters",
        ));
    }
    let Data::Struct(data) = &input.data else {
        return Err(err(
            input.ident.span(),
            "`DocTables` is derived for a struct with named fields",
        ));
    };
    let Fields::Named(named) = &data.fields else {
        return Err(err(
            input.ident.span(),
            "`DocTables` is derived for a struct with named fields",
        ));
    };
    let name = &input.ident;
    let vis = &input.vis;
    let ids = format_ident!("{}Ids", name);
    let draft = format_ident!("{}Draft", name);

    let mut id_fields = Vec::new();
    let mut id_inits = Vec::new();
    let mut draft_fields = Vec::new();
    let mut metas = Vec::new();
    let mut names = Vec::new();
    let mut reads = Vec::new();
    let mut builds = Vec::new();
    let mut draft_reads = Vec::new();
    let mut writes = Vec::new();
    let mut links = Vec::new();
    let mut bare = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for f in &named.named {
        let ident = f
            .ident
            .clone()
            .ok_or_else(|| err(f.span(), "named fields expected"))?;
        let row = vec_inner(&f.ty).ok_or_else(|| {
            err(
                f.ty.span(),
                "a table part is a `Vec<Row>` of a `#[derive(DocFields)]` row",
            )
        })?;
        let mut key = camel(&ident.to_string());
        let mut label = None;
        let mut builders = Vec::new();
        for item in attr::items(&f.attrs, "table")? {
            match (item.name().to_string().as_str(), &item) {
                ("label", Item::Value(_, e)) => label = Some(e.clone()),
                ("rename", _) => key = attr::lit_str(&item)?,
                ("label", _) => return Err(err(item.name().span(), "`label = …` expected")),
                _ => builders.push(item),
            }
        }
        let label = label.ok_or_else(|| err(ident.span(), "`#[table(label = \"…\")]` expected"))?;
        if seen.contains(&key) {
            return Err(err(
                ident.span(),
                format!("the table «{key}» is declared twice"),
            ));
        }
        seen.push(key.clone());
        let calls = builders.iter().map(Item::builder_call);
        id_fields.push(quote! { pub #ident: ::engine::typed::TableId<#row, #name> });
        id_inits.push(quote! {
            #ident: ::engine::typed::TableId::<#row, #name>::of_derive(#key, || -> &'static str { #label })
        });
        draft_fields.push(quote! {
            pub #ident: ::std::vec::Vec<<#row as ::engine::typed::FieldSet>::Draft>
        });
        metas.push(quote! {
            ::engine::meta::TableMeta::new(#key, #label, <#row as ::engine::typed::FieldSet>::field_metas())
                .service_keys_of::<#row>() #(#calls)*
        });
        names.push(quote! { out.push(#key); });
        // Collects the links of the rows, with the name of the table.
        links.push(quote! {
            {
                let mut rows = ::std::vec::Vec::new();
                <#row as ::engine::typed::FieldSet>::links(&mut rows);
                out.extend(rows.into_iter().map(|l| l.in_table(#key)));
            }
        });
        bare.push(quote! { <#row as ::engine::typed::FieldSet>::BARE_DOC_REFS });

        reads.push(quote! {
            let #ident = ::engine::typed::__private::read_rows_in::<#row>(tables, #key, #label, currencies, errors);
        });
        builds.push(quote! { #ident: #ident? });
        draft_reads.push(quote! {
            #ident: ::engine::typed::__private::read_rows_draft_in::<#row>(tables, #key, #label, currencies, errors)
        });
        writes.push(quote! {
            ::engine::typed::__private::write_rows::<#row>(tables, #key, &self.#ident);
        });
    }
    let doc_ids = format!("The table parts of [`{name}`] (`{name}::F.<table>`).");
    let doc_draft = format!("[`{name}`] of a draft: every field of every row may be blank.");
    Ok(quote! {
        #[doc = #doc_ids]
        #[derive(Clone, Copy, Debug)]
        #[allow(dead_code)]
        #vis struct #ids { #(#id_fields,)* }

        #[doc = #doc_draft]
        #[derive(Clone, Debug, Default, PartialEq)]
        #[allow(dead_code)]
        #vis struct #draft { #(#draft_fields,)* }

        #[allow(dead_code)]
        impl #name {
            /// The table parts: `Self::F.<table>` names the table and the structure of its rows.
            pub const F: #ids = #ids { #(#id_inits,)* };
        }

        impl ::engine::typed::TableSet for #name {
            type Ids = #ids;
            type Draft = #draft;
            const F: #ids = #name::F;

            fn table_metas() -> ::std::vec::Vec<::engine::meta::TableMeta> {
                ::std::vec![#(#metas),*]
            }

            fn names(out: &mut ::std::vec::Vec<&'static str>) {
                #(#names)*
            }

            const BARE_DOC_REFS: usize = 0 #(+ #bare)*;

            #[allow(unused_variables)]
            fn links(out: &mut ::std::vec::Vec<::engine::links::LinkDecl>) {
                #(#links)*
            }

            fn read_from(
                tables: &::engine::typed::__private::Tables,
                errors: &mut ::std::vec::Vec<::engine::error::FieldError>,
            ) -> ::core::option::Option<Self> {
                <Self as ::engine::typed::TableSet>::read_from_in(tables, &::engine::typed::Currencies::none(), errors)
            }

            fn read_draft_from(
                tables: &::engine::typed::__private::Tables,
                errors: &mut ::std::vec::Vec<::engine::error::FieldError>,
            ) -> #draft {
                <Self as ::engine::typed::TableSet>::read_draft_from_in(tables, &::engine::typed::Currencies::none(), errors)
            }

            #[allow(unused_variables)]
            fn read_from_in(
                tables: &::engine::typed::__private::Tables,
                currencies: &::engine::typed::Currencies<'_>,
                errors: &mut ::std::vec::Vec<::engine::error::FieldError>,
            ) -> ::core::option::Option<Self> {
                #(#reads)*
                ::core::option::Option::Some(#name { #(#builds,)* })
            }

            #[allow(unused_variables)]
            fn read_draft_from_in(
                tables: &::engine::typed::__private::Tables,
                currencies: &::engine::typed::Currencies<'_>,
                errors: &mut ::std::vec::Vec<::engine::error::FieldError>,
            ) -> #draft {
                #draft { #(#draft_reads,)* }
            }

            #[allow(unused_variables)]
            fn write(&self, tables: &mut ::engine::typed::__private::Tables) {
                #(#writes)*
            }
        }
    })
}
