//! `FieldEnum`: an enum without fields is the value of an enumeration field, such as the rate of
//! VAT, the kind of a counterparty or the status of a filing. One generator serves it and the
//! `<Op>Kind` of `DocOperation` (the operations without their fields):
//!
//! ```ignore
//! #[derive(FieldEnum, Clone, Copy, Debug, PartialEq, Eq)]
//! pub enum VatRate {
//!     #[value(code = "20", label = "20%")]
//!     Twenty,
//!     #[value(code = "7", label = "7%")]
//!     Seven,
//! }
//! ```
//!
//! * `code = …`, `label = …`: constant expressions (`&'static str`), a literal or a `const`; two
//!   values with one code are a compile error;
//! * `hint = …`: the explanation of the value (`EnumValue::hint`).
//!
//! The enum gets `ALL`, `OPTIONS` (the `(code, label)` of every value, a constant: the values of
//! the hand-written metadata), `const fn code` / `label`, `parse`, `hint` and the traits
//! `FieldEnum`, `FieldValue` (the metadata `FieldMeta::enumeration`, the lenient reading of a code
//! with the text of the generic check «Поле «…»: недопустиме значення «…»», the code written as a
//! string), `DimValue` (a code dimension with labels) and `ColumnValue` (the label in a report).
//! The enum itself derives `Clone, Copy, Debug, PartialEq, Eq`.

use proc_macro2::TokenStream;
use quote::quote;
use syn::spanned::Spanned;
use syn::{Data, DeriveInput, Expr, Fields, Ident};

use crate::attr::{self, Item, err};

/// One value of an enum: its code, label, hint.
pub struct EnumVariant {
    pub ident: Ident,
    pub code: Expr,
    pub label: Expr,
    pub hint: Option<Expr>,
}

/// The options of `#[<attr>(…)]` on a variant (`value` of `FieldEnum`, `op` of `DocOperation`).
pub fn parse_variant(v: &syn::Variant, attr_name: &str) -> syn::Result<EnumVariant> {
    let mut code = None;
    let mut label = None;
    let mut hint = None;
    let with_hint = attr_name == "value";
    for item in attr::items(&v.attrs, attr_name)? {
        match (item.name().to_string().as_str(), &item) {
            ("code", Item::Value(_, e)) => code = Some(e.clone()),
            ("label", Item::Value(_, e)) => label = Some(e.clone()),
            ("hint", Item::Value(_, e)) if with_hint => hint = Some(e.clone()),
            (other, _) => {
                let known = if with_hint {
                    "`code = …`, `label = …`, `hint = …`"
                } else {
                    "`code = …`, `label = …`"
                };
                return Err(err(
                    item.name().span(),
                    format!("unknown option `{other}` of `#[{attr_name}]`: {known}"),
                ));
            }
        }
    }
    let code = code.ok_or_else(|| {
        err(
            v.ident.span(),
            format!("`#[{attr_name}(code = \"…\")]` expected"),
        )
    })?;
    let label = label.ok_or_else(|| {
        err(
            v.ident.span(),
            format!("`#[{attr_name}(label = \"…\")]` expected"),
        )
    })?;
    Ok(EnumVariant {
        ident: v.ident.clone(),
        code,
        label,
        hint,
    })
}

/// Two identical literal codes are a compile error at the second one (codes given by expressions
/// are checked when the metadata is built, in `App::build`).
pub fn check_literal_codes(variants: &[EnumVariant]) -> syn::Result<()> {
    let mut seen: Vec<(String, &Ident)> = Vec::new();
    for v in variants {
        if let Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(s),
            ..
        }) = &v.code
        {
            if let Some((_, other)) = seen.iter().find(|(c, _)| *c == s.value()) {
                return Err(err(
                    v.code.span(),
                    format!("the code «{}» is also the code of `{other}`", s.value()),
                ));
            }
            seen.push((s.value(), &v.ident));
        }
    }
    Ok(())
}

/// The inherent items and the traits of an enum of codes. `constant` means that the codes and
/// labels are constant expressions: `code` / `label` are `const fn`, `OPTIONS` is a constant and
/// duplicate codes are checked at compile time (`FieldEnum`; the codes of `DocOperation` may be
/// calls of a shared enum).
pub fn enum_impl(ty: &Ident, variants: &[EnumVariant], constant: bool) -> syn::Result<TokenStream> {
    let idents: Vec<&Ident> = variants.iter().map(|v| &v.ident).collect();
    let codes: Vec<&Expr> = variants.iter().map(|v| &v.code).collect();
    let labels: Vec<&Expr> = variants.iter().map(|v| &v.label).collect();
    let hints: Vec<TokenStream> = variants
        .iter()
        .map(|v| match &v.hint {
            Some(h) => quote! { ::core::option::Option::Some(#h) },
            None => quote! { ::core::option::Option::None },
        })
        .collect();
    let offered: Vec<TokenStream> = variants
        .iter()
        .map(|v| {
            let (c, l) = (&v.code, &v.label);
            quote! { (#c, #l) }
        })
        .collect();
    let konst = if constant {
        quote! { const }
    } else {
        quote! {}
    };
    let options_const = if constant {
        quote! {
            /// The values (`(code, label)`, in the order of the enum), used in the metadata of a
            /// field of this type.
            pub const OPTIONS: &'static [(&'static str, &'static str)] = &[#(#offered),*];
        }
    } else {
        quote! {}
    };
    let unique = if constant {
        let msg = format!("two values of `{ty}` have one code");
        quote! {
            const _: () = ::core::assert!(
                ::engine::typed::__private::unique_codes(&[#(#codes),*]),
                #msg
            );
        }
    } else {
        quote! {}
    };
    Ok(quote! {
        #[allow(dead_code)]
        impl #ty {
            /// Every value, in the order of the enum.
            pub const ALL: &'static [#ty] = &[#(#ty::#idents,)*];

            #options_const

            /// The code stored in the document.
            pub #konst fn code(self) -> &'static str {
                match self { #(#ty::#idents => #codes,)* }
            }

            /// The label shown to the accountant.
            pub #konst fn label(self) -> &'static str {
                match self { #(#ty::#idents => #labels,)* }
            }

            /// The explanation of the value for the accountant.
            pub fn hint(self) -> ::core::option::Option<&'static str> {
                match self { #(#ty::#idents => #hints,)* }
            }

            /// The value of a code.
            pub fn parse(code: &str) -> ::core::option::Option<#ty> {
                Self::ALL.iter().copied().find(|k| k.code() == code)
            }
        }

        #unique

        impl ::engine::typed::FieldEnum for #ty {
            const ALL: &'static [Self] = #ty::ALL;
            fn code(self) -> &'static str { #ty::code(self) }
            fn label(self) -> &'static str { #ty::label(self) }
            fn hint(self) -> ::core::option::Option<&'static str> { #ty::hint(self) }
        }

        impl ::engine::typed::FieldValue for #ty {
            const KINDS: &'static [::engine::meta::FieldKind] = &[::engine::meta::FieldKind::Enum];
            fn field_meta(name: &str, label: &str) -> ::engine::meta::FieldMeta {
                ::engine::typed::__private::enum_meta::<#ty>(name, label)
            }
            fn read_value(
                key: &str,
                v: ::core::option::Option<&::engine::typed::__private::serde_json::Value>,
            ) -> ::engine::error::Result<::core::option::Option<Self>> {
                ::engine::typed::__private::read_enum::<#ty>(key, key, v)
            }
            fn read_labeled(
                key: &str,
                label: &str,
                v: ::core::option::Option<&::engine::typed::__private::serde_json::Value>,
            ) -> ::engine::error::Result<::core::option::Option<Self>> {
                ::engine::typed::__private::read_enum::<#ty>(key, label, v)
            }
            fn write_value(&self) -> ::engine::typed::__private::serde_json::Value {
                ::engine::typed::__private::serde_json::Value::String(#ty::code(*self).to_string())
            }
        }

        impl ::engine::typed::DimValue for #ty {
            fn dim_def(name: &str, label: &str) -> ::engine::registers::DimDef {
                ::engine::typed::__private::enum_dim_def::<#ty>(name, label)
            }
            fn dim_text(&self) -> ::std::string::String {
                #ty::code(*self).to_string()
            }
            fn from_dim(
                key: &str,
                text: ::core::option::Option<&str>,
            ) -> ::engine::error::Result<::core::option::Option<Self>> {
                ::engine::typed::__private::enum_from_dim::<#ty>(key, text)
            }
        }

        impl ::engine::typed::ColumnValue for #ty {
            const COL_TYPE: &'static str = "string";
            fn cell(&self) -> ::engine::typed::__private::serde_json::Value {
                ::engine::typed::__private::serde_json::Value::String(#ty::label(*self).to_string())
            }
        }
    })
}

/// `#[derive(FieldEnum)]`.
pub fn derive(input: &DeriveInput) -> syn::Result<TokenStream> {
    if !input.generics.params.is_empty() {
        return Err(err(
            input.generics.span(),
            "a field enum has no generic parameters",
        ));
    }
    let Data::Enum(data) = &input.data else {
        return Err(err(
            input.ident.span(),
            "`FieldEnum` is derived for an enum of unit variants",
        ));
    };
    let mut variants = Vec::new();
    for v in &data.variants {
        if !matches!(v.fields, Fields::Unit) {
            return Err(err(
                v.ident.span(),
                "a value of a field enum has no fields (an operation with fields is `DocOperation`)",
            ));
        }
        variants.push(parse_variant(v, "value")?);
    }
    if variants.is_empty() {
        return Err(err(input.ident.span(), "a field enum has values"));
    }
    check_literal_codes(&variants)?;
    let closed = crate::code_enum::closed(&input.attrs)?;
    let inherent = enum_impl(&input.ident, &variants, true)?;
    let idents: Vec<&Ident> = variants.iter().map(|v| &v.ident).collect();
    let codes: Vec<&Expr> = variants.iter().map(|v| &v.code).collect();
    let codes_trait = crate::code_enum::code_enum_impl(&input.ident, &idents, &codes, closed);
    Ok(quote! { #inherent #codes_trait })
}
