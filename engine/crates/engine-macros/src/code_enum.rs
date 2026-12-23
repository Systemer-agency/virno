//! `CodeEnum`: one declaration of a list of codes, such as the status of a document, the kind of an
//! account or the action of a version. The `CHECK` of a column of a closed list (`table!`
//! `codes(T)`), the `one_of` of livr and the condition of a guard `NoDeleteWhen` read the codes
//! from the enum; nothing writes them a second time.
//!
//! ```ignore
//! #[derive(CodeEnum, Clone, Copy, Debug, PartialEq, Eq)]
//! #[code_enum(closed)]
//! pub enum DocStatus {
//!     #[value(code = "DRAFT", label = "Чернетка")]
//!     Draft,
//!     #[value(code = "POSTED", label = "Проведений")]
//!     Posted,
//! }
//! ```
//!
//! * `#[value(code = …)]`: a constant expression (`&'static str`); two values with one code are a
//!   compile error; `label = …` is optional (the code is used when it is absent);
//! * `#[code_enum(closed)]`: the list is closed, fixed by the law or the model, so its column
//!   carries a `CHECK` (an open list, which grows with the modules, has none; see `store::codes`).
//!
//! The enum gets `ALL`, `const fn code`, `const fn label`, `parse` and the trait
//! `store::codes::CodeEnum` (re-exported as `engine::codes::CodeEnum`). `FieldEnum` implements the
//! trait as well ([`code_enum_impl`]), so a value of a field is a list of codes of the same kind.

use proc_macro2::TokenStream;
use quote::quote;
use syn::spanned::Spanned;
use syn::{Attribute, Data, DeriveInput, Expr, Fields, Ident};

use crate::attr::{self, Item, err};

/// Whether `#[code_enum(closed)]` is among `attrs`; any other option of it is an error.
pub fn closed(attrs: &[Attribute]) -> syn::Result<bool> {
    let mut closed = false;
    for item in attr::items(attrs, "code_enum")? {
        match &item {
            Item::Flag(i) if i == "closed" => closed = true,
            _ => {
                return Err(err(
                    item.name().span(),
                    format!(
                        "unknown option `{}` of `#[code_enum]`: `closed`",
                        item.name()
                    ),
                ));
            }
        }
    }
    Ok(closed)
}

/// The trait `CodeEnum` for an enum whose codes are the constant expressions `codes` (in the order
/// of `idents`).
pub fn code_enum_impl(ty: &Ident, idents: &[&Ident], codes: &[&Expr], closed: bool) -> TokenStream {
    let msg = format!("two values of `{ty}` have one code");
    quote! {
        impl ::engine::codes::CodeEnum for #ty {
            const CODES: &'static [&'static str] = &[#(#codes),*];
            const CLOSED: bool = #closed;
            fn code(self) -> &'static str {
                match self { #(#ty::#idents => #codes,)* }
            }
            fn parse(code: &str) -> ::core::option::Option<Self> {
                const ALL: &[#ty] = &[#(#ty::#idents,)*];
                ALL.iter().copied().find(|v| ::engine::codes::CodeEnum::code(*v) == code)
            }
        }

        const _: () = ::core::assert!(
            ::engine::codes::unique_codes(<#ty as ::engine::codes::CodeEnum>::CODES),
            #msg
        );
    }
}

/// `#[derive(CodeEnum)]`.
pub fn derive(input: &DeriveInput) -> syn::Result<TokenStream> {
    if !input.generics.params.is_empty() {
        return Err(err(
            input.generics.span(),
            "a list of codes has no generic parameters",
        ));
    }
    let Data::Enum(data) = &input.data else {
        return Err(err(
            input.ident.span(),
            "`CodeEnum` is derived for an enum of unit variants",
        ));
    };
    let ty = &input.ident;
    let closed = closed(&input.attrs)?;
    let mut idents = Vec::new();
    let mut codes = Vec::new();
    let mut labels = Vec::new();
    for v in &data.variants {
        if !matches!(v.fields, Fields::Unit) {
            return Err(err(
                v.ident.span(),
                "a value of a list of codes has no fields",
            ));
        }
        let mut code = None;
        let mut label = None;
        for item in attr::items(&v.attrs, "value")? {
            match (item.name().to_string().as_str(), &item) {
                ("code", Item::Value(_, e)) => code = Some(e.clone()),
                ("label", Item::Value(_, e)) => label = Some(e.clone()),
                (other, _) => {
                    return Err(err(
                        item.name().span(),
                        format!("unknown option `{other}` of `#[value]`: `code = …`, `label = …`"),
                    ));
                }
            }
        }
        let code = code.ok_or_else(|| err(v.ident.span(), "`#[value(code = \"…\")]` expected"))?;
        labels.push(label.unwrap_or_else(|| code.clone()));
        codes.push(code);
        idents.push(&v.ident);
    }
    if idents.is_empty() {
        return Err(err(ty.span(), "a list of codes has values"));
    }
    let codes_ref: Vec<&Expr> = codes.iter().collect();
    let trait_impl = code_enum_impl(ty, &idents, &codes_ref, closed);
    Ok(quote! {
        #[allow(dead_code)]
        impl #ty {
            /// Every value, in the order of the enum.
            pub const ALL: &'static [#ty] = &[#(#ty::#idents,)*];

            /// The code the value is stored as.
            pub const fn code(self) -> &'static str {
                match self { #(#ty::#idents => #codes,)* }
            }

            /// The label shown to the accountant (the code when none is declared).
            pub const fn label(self) -> &'static str {
                match self { #(#ty::#idents => #labels,)* }
            }

            /// The value for a code; `None` for a code that is not in the list.
            pub fn parse(code: &str) -> ::core::option::Option<#ty> {
                Self::ALL.iter().copied().find(|k| k.code() == code)
            }
        }

        #trait_impl
    })
}
