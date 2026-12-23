//! `PolicySection`: a section of the accounting policy as one structure, in which the options its
//! owner reads are the options of the policy form. The structure derives `DocFields` as well (the
//! metadata and the reading of its fields); this derive adds the key of the section and the use of
//! every field:
//!
//! ```ignore
//! #[derive(DocFields, PolicySection, Debug, Clone, PartialEq)]
//! #[policy(section = "closing", check = Self::problems_of)]
//! pub struct ClosingPolicy {
//!     #[field(label = "…")]
//!     #[option(element)]                    // an element of the accounting policy
//!     pub deferred_tax: Option<bool>,
//!     #[option(tax_choice, setup)]          // a decision of the taxpayer the wizard asks
//!     pub apply_tax_differences: bool,
//!     #[option(element, group)]             // a group of options under one key
//!     pub doubtful_debts: DoubtfulDebts,
//!     #[option(internal, reason = "…")]     // kept off the form, with the reason
//!     pub test_key: Option<String>,
//! }
//! ```
//!
//! Every field has `#[option(…)]` with exactly one class, or `internal` with its `reason`. The
//! classes are `element` (the order prints it), `tax_choice` (the block of the taxpayer's
//! decisions) and `org_setting` (a program control or a detail: numbered, not printed). Anything
//! else is a compile error, so an option the calculation reads (the method of the reserve for
//! doubtful debts) cannot be silently left off the form. `setup` marks an option that the new
//! organization wizard asks (there is no safe default for every profile); `group` marks a structure
//! of options kept under one key (`closing.doubtfulDebts.method`), each of them an option of the
//! form at its nested path. `retired = CONST` names the values that are no longer legal variants of
//! the options (`&[RetiredValue]`): a stored record reads them as their legal code, and
//! `policy.set` writes it with a warning. `amounts` / `no_amounts` (only with `org_setting`) say
//! whether the setting changes the amounts of a tax, a contribution or an entry: a finite setting
//! that does is justified variant by variant, like an element.

use proc_macro2::TokenStream;
use quote::quote;
use syn::spanned::Spanned;
use syn::{Data, DeriveInput, Expr, Fields};

use crate::attr::{self, Item, err};

/// The class of a field.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Element,
    TaxChoice,
    OrgSetting,
}

pub fn derive(input: &DeriveInput) -> syn::Result<TokenStream> {
    let name = &input.ident;
    let Data::Struct(data) = &input.data else {
        return Err(err(
            input.span(),
            "PolicySection: a structure of named fields",
        ));
    };
    let Fields::Named(fields) = &data.fields else {
        return Err(err(
            input.span(),
            "PolicySection: a structure of named fields",
        ));
    };
    // The section: `#[policy(section = "closing")]`, `#[policy(flat, section = "core")]`.
    let mut key: Option<String> = None;
    let mut flat = false;
    let mut check: Option<Expr> = None;
    let mut label: Option<String> = None;
    let mut retired: Option<Expr> = None;
    for item in attr::items(&input.attrs, "policy")? {
        match (item.name().to_string().as_str(), &item) {
            ("section", Item::Value(..)) => key = Some(attr::lit_str(&item)?),
            ("flat", Item::Flag(_)) => flat = true,
            ("check", Item::Value(_, e)) => check = Some(e.clone()),
            ("label", Item::Value(..)) => label = Some(attr::lit_str(&item)?),
            ("retired", Item::Value(_, e)) => retired = Some(e.clone()),
            (other, _) => {
                return Err(err(
                    item.name().span(),
                    format!(
                        "#[policy(…)]: unknown item `{other}` (section = \"…\", label = \"…\", flat, check = path, retired = CONST)"
                    ),
                ));
            }
        }
    }
    let Some(key) = key else {
        return Err(err(
            input.span(),
            "PolicySection: `#[policy(section = \"<key>\")]` names the section of the policy",
        ));
    };
    let mut uses = Vec::new();
    for f in &fields.named {
        let Some(ident) = f.ident.as_ref() else {
            continue;
        };
        let items = attr::items(&f.attrs, "option")?;
        if items.is_empty() {
            return Err(err(
                ident.span(),
                format!(
                    "PolicySection: the field `{ident}` has no `#[option(…)]` — an option of the policy form (`element`, `tax_choice`, `org_setting`) or `#[option(internal, reason = \"…\")]` kept off the form with its reason"
                ),
            ));
        }
        let mut class: Option<Class> = None;
        let mut internal = false;
        let mut reason: Option<String> = None;
        let mut setup = false;
        let mut group = false;
        let mut amounts: Option<bool> = None;
        for item in &items {
            let n = item.name().to_string();
            let set = |c: Class, class: &mut Option<Class>| -> syn::Result<()> {
                if class.replace(c).is_some() {
                    return Err(err(item.name().span(), "#[option(…)]: one class only"));
                }
                Ok(())
            };
            match (n.as_str(), item) {
                ("element", Item::Flag(_)) => set(Class::Element, &mut class)?,
                ("tax_choice", Item::Flag(_)) => set(Class::TaxChoice, &mut class)?,
                ("org_setting", Item::Flag(_)) => set(Class::OrgSetting, &mut class)?,
                ("internal", Item::Flag(_)) => internal = true,
                ("reason", Item::Value(..)) => reason = Some(attr::lit_str(item)?),
                ("setup", Item::Flag(_)) => setup = true,
                ("group", Item::Flag(_)) => group = true,
                ("amounts" | "no_amounts", Item::Flag(_)) => {
                    if amounts.replace(n == "amounts").is_some() {
                        return Err(err(
                            item.name().span(),
                            "#[option(…)]: `amounts` or `no_amounts`, one of them",
                        ));
                    }
                }
                _ => {
                    return Err(err(
                        item.name().span(),
                        format!(
                            "#[option(…)]: unknown item `{n}` (element, tax_choice, org_setting, internal, reason = \"…\", setup, group, amounts, no_amounts)"
                        ),
                    ));
                }
            }
        }
        let use_ = match (internal, class, reason) {
            (true, None, Some(reason)) if !reason.trim().is_empty() => {
                if setup || group || amounts.is_some() {
                    return Err(err(
                        ident.span(),
                        "#[option(internal, …)]: an internal field is not on the form — no `setup`, no `group`, no `amounts`",
                    ));
                }
                quote! { ::engine::policy::OptionUse::Internal { reason: #reason } }
            }
            (true, None, _) => {
                return Err(err(
                    ident.span(),
                    format!(
                        "#[option(internal)] of `{ident}`: `reason = \"…\"` says why the option is not on the policy form"
                    ),
                ));
            }
            (true, Some(_), _) => {
                return Err(err(
                    ident.span(),
                    "#[option(…)]: `internal` and a class of the form exclude each other",
                ));
            }
            (false, Some(c), None) => {
                if amounts.is_some() && c != Class::OrgSetting {
                    return Err(err(
                        ident.span(),
                        format!(
                            "#[option(…)] of `{ident}`: `amounts` / `no_amounts` belong to `org_setting` — an element and a decision of the taxpayer are a choice of the method, justified always"
                        ),
                    ));
                }
                let amounts = match amounts {
                    Some(a) => quote! { ::std::option::Option::Some(#a) },
                    None => quote! { ::std::option::Option::None },
                };
                let c = match c {
                    Class::Element => quote! { ::engine::policy::OptionClass::Element },
                    Class::TaxChoice => quote! { ::engine::policy::OptionClass::TaxChoice },
                    Class::OrgSetting => quote! { ::engine::policy::OptionClass::OrgSetting },
                };
                quote! { ::engine::policy::OptionUse::Form { class: #c, setup: #setup, group: #group, amounts: #amounts } }
            }
            (false, Some(_), Some(_)) => {
                return Err(err(
                    ident.span(),
                    "#[option(…)]: `reason` belongs to `internal`",
                ));
            }
            (false, None, _) => {
                return Err(err(
                    ident.span(),
                    format!(
                        "#[option(…)] of `{ident}`: the class of the option — `element`, `tax_choice` or `org_setting` — or `internal, reason = \"…\"`"
                    ),
                ));
            }
        };
        uses.push(quote! { (Self::F.#ident.name(), #use_) });
    }
    let check = match check {
        Some(path) => quote! {
            fn problems(&self) -> ::std::vec::Vec<::engine::error::FieldError> {
                #path(self)
            }
        },
        None => quote! {},
    };
    let retired = match retired {
        Some(e) => quote! { const RETIRED: &'static [::engine::policy::RetiredValue] = #e; },
        None => quote! {},
    };
    let label = match label {
        Some(l) => quote! { ::core::option::Option::Some(#l) },
        None => quote! { ::core::option::Option::None },
    };
    let (impl_g, ty_g, where_g) = input.generics.split_for_impl();
    Ok(quote! {
        impl #impl_g ::engine::policy::PolicySection for #name #ty_g #where_g {
            const KEY: &'static str = #key;
            const FLAT: bool = #flat;
            const LABEL: ::core::option::Option<&'static str> = #label;
            const USES: &'static [(&'static str, ::engine::policy::OptionUse)] = &[#(#uses),*];
            #retired
            #check
        }
    })
}
