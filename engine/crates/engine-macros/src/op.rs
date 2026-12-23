//! `DocOperation`: the operation of a document is an enum whose variants hold the fields that only
//! that operation has. The fields of all variants become the flat fields of the form: one field per
//! JSON key, shown for the operations whose variant has it (`visibleWhen`) and required for those
//! where it is not an `Option` (`requiredWhen`).
//!
//! **A field of several operations:**
//! * the declarations are merged by the JSON key (after `rename`), not by the Rust name: two Rust
//!   names with `rename` to one key are one field of the form;
//! * the options (`label`, `hint`, `default`, `ctor`, `meta`, the builders) are given on the
//!   **first** declaration of the key in the order of the enum; a later declaration has only its
//!   type, plus `rename` to reach the key under another Rust name; options on a later declaration
//!   are a compile error (nothing is overwritten silently);
//! * the type is the same in every declaration (whether it is an `Option` depends on the variant);
//! * the `default` of the first declaration holds for every declaration that is not an `Option`;
//! * the options of a variant ([`crate::rules::VARIANT_OPTIONS`]) may differ between declarations
//!   and are kept per variant: the `party(role = …)` of a declaration is the role of the field in
//!   that operation (`roleByOperation`, [`crate::party`]); its flags (`settles`, `extra`) are the
//!   same in every declaration that gives `party`; a first declaration with a role may omit `label`
//!   (the label of the role is used);
//! * `visible_when` / `required_when` come from the variants and are not options.
//!
//! `#[op_fields(order(a, b, …))]` sets the order of the fields on the form (by default, the order
//! of the first declarations); the list names every field once, by any of its Rust names.
//! `#[op_fields(keys(a, …))]` makes fields of the form search keys: the key is declared on the
//! merged field of the header, not on a declaration of a variant (`key` there is rejected).
//!
//! Next to the enum the derive generates `<Op>Kind` (the operations without their fields, a
//! [`crate::enum_value`] enum: `code`, `label`, `ALL`, `parse`, also a field value), `<Op>Draft`
//! (the variants with every field an `Option`) and `<Op>Fields` (`<Op>::F`).

use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::spanned::Spanned;
use syn::{Data, DeriveInput, Expr, Fields, Ident, Type};

use crate::attr::{self, Item, err};
use crate::enum_value::{self, EnumVariant};
use crate::fields::{Presence, ValueOpts, read_draft_expr, read_expr, value_opts, write_stmt};
use crate::party::{self, PartyOpt};
use crate::rules::Place;
use crate::util::{camel, option_inner, type_key};

struct VariantField {
    ident: Ident,
    key: String,
    inner: Type,
    presence: Presence,
    /// `party(…)` of this declaration: the role of the field in this operation.
    party: Option<PartyOpt>,
}

struct Variant {
    ident: Ident,
    code: Expr,
    label: Expr,
    fields: Vec<VariantField>,
    unit: bool,
}

/// One field of the form: the union of the declarations of its key.
struct FormField {
    key: String,
    /// The Rust names of the declarations (the first one first).
    idents: Vec<Ident>,
    inner: Type,
    opts: ValueOpts,
    /// The variant of the first declaration (where the options are).
    first_variant: Ident,
}

pub fn derive(input: &DeriveInput) -> syn::Result<TokenStream> {
    if !input.generics.params.is_empty() {
        return Err(err(
            input.generics.span(),
            "an operation has no generic parameters",
        ));
    }
    let Data::Enum(data) = &input.data else {
        return Err(err(
            input.ident.span(),
            "`DocOperation` is derived for an enum",
        ));
    };
    let name = &input.ident;
    let vis = &input.vis;

    let mut variants: Vec<Variant> = Vec::new();
    let mut form: Vec<FormField> = Vec::new();
    let mut kinds: Vec<EnumVariant> = Vec::new();
    for v in &data.variants {
        let ev = enum_value::parse_variant(v, "op")?;
        let (fields, unit) = match &v.fields {
            Fields::Unit => (Vec::new(), true),
            Fields::Named(named) => {
                let mut out: Vec<VariantField> = Vec::new();
                for f in &named.named {
                    let ident = f
                        .ident
                        .clone()
                        .ok_or_else(|| err(f.span(), "named fields expected"))?;
                    let mut rest = Vec::new();
                    let items = attr::items(&f.attrs, "field")?;
                    let opts = value_opts(&ident, items, &mut rest, Place::Variant)?;
                    if let Some((i, _)) = &opts.class {
                        return Err(err(
                            i.span(),
                            "a field of an operation has no class: a classified structure has no operation",
                        ));
                    }
                    if let Some(i) = rest.first() {
                        return Err(err(
                            i.name().span(),
                            "a field of an operation is a value: no `flatten` or `op`",
                        ));
                    }
                    // The key is `rename`, else the key of an earlier declaration of the Rust name,
                    // else the Rust name in camelCase.
                    let key = if opts.renamed {
                        opts.key.clone()
                    } else {
                        form.iter()
                            .find(|g| g.idents.contains(&ident))
                            .map(|g| g.key.clone())
                            .unwrap_or_else(|| camel(&ident.to_string()))
                    };
                    if let Some(g) = form
                        .iter()
                        .find(|g| g.idents.contains(&ident) && g.key != key)
                    {
                        return Err(err(
                            ident.span(),
                            format!(
                                "the field `{ident}` has the key «{}» in an earlier variant: one Rust name — one key",
                                g.key
                            ),
                        ));
                    }
                    if let Some(o) = out.iter().find(|o| o.key == key) {
                        return Err(err(
                            ident.span(),
                            format!(
                                "the key «{key}» is also the key of the field `{}` of this variant",
                                o.ident
                            ),
                        ));
                    }
                    let decl_party = party::of(&opts.variant_opts)?;
                    if let Some(p) = decl_party.as_ref().filter(|p| p.by.is_some()) {
                        return Err(err(
                            p.span,
                            "a field of an operation takes its role by the operation (`party(role = …)` of each declaration), not `by = …`",
                        ));
                    }
                    let (inner, optional) = match option_inner(&f.ty) {
                        Some(t) => (t.clone(), true),
                        None => (f.ty.clone(), false),
                    };
                    let shared_default = match form.iter_mut().find(|g| g.key == key) {
                        Some(g) => {
                            if type_key(&g.inner) != type_key(&inner) {
                                return Err(err(
                                    f.ty.span(),
                                    format!(
                                        "the field «{key}» has another type in the variant `{}`: `{}`",
                                        g.first_variant,
                                        type_key(&g.inner)
                                    ),
                                ));
                            }
                            if let Some(span) = opts.shared_span {
                                return Err(err(
                                    span,
                                    format!(
                                        "the options of the field «{key}» are given on its first declaration (the variant `{}`): a later declaration has only its type (and `rename` to reach the key)",
                                        g.first_variant
                                    ),
                                ));
                            }
                            if !g.idents.contains(&ident) {
                                g.idents.push(ident.clone());
                            }
                            g.opts.default
                        }
                        None => {
                            let mut opts = opts.clone();
                            // A field with a role takes the role's label by default.
                            if opts.label.is_none() {
                                opts.label = decl_party.as_ref().and_then(PartyOpt::label);
                            }
                            if opts.label.is_none() {
                                return Err(err(
                                    ident.span(),
                                    format!(
                                        "the field «{key}» needs its options (`#[field(label = \"…\")]`) on its first declaration"
                                    ),
                                ));
                            }
                            if opts.no_meta {
                                return Err(err(
                                    ident.span(),
                                    "a field of an operation is a field of the form: no `no_meta`",
                                ));
                            }
                            if opts.default && optional {
                                return Err(err(
                                    ident.span(),
                                    "`default` is for a field that is not an `Option`",
                                ));
                            }
                            opts.settle_currency(&inner, f.ty.span(), "field")?;
                            let default = opts.default;
                            opts.key = key.clone();
                            opts.variant_opts.clear();
                            form.push(FormField {
                                key: key.clone(),
                                idents: vec![ident.clone()],
                                inner: inner.clone(),
                                opts,
                                first_variant: v.ident.clone(),
                            });
                            default
                        }
                    };
                    let presence = if optional {
                        Presence::Optional
                    } else if shared_default {
                        Presence::Default
                    } else {
                        Presence::Required
                    };
                    out.push(VariantField {
                        ident,
                        key,
                        inner,
                        presence,
                        party: decl_party,
                    });
                }
                (out, false)
            }
            Fields::Unnamed(_) => {
                return Err(err(
                    v.ident.span(),
                    "a variant of an operation is a unit or has named fields",
                ));
            }
        };
        variants.push(Variant {
            ident: v.ident.clone(),
            code: ev.code.clone(),
            label: ev.label.clone(),
            fields,
            unit,
        });
        kinds.push(ev);
    }
    if variants.is_empty() {
        return Err(err(name.span(), "an operation has variants"));
    }
    enum_value::check_literal_codes(&kinds)?;

    // Reads the order of the fields on the form.
    let order_items: Vec<Item> = attr::items(&input.attrs, "op_fields")?;
    let mut ordered: Vec<&FormField> = form.iter().collect();
    // Finds the search keys among the fields of the form: a merged field is one field of the
    // header, so the key is declared on it, not on a declaration of a variant.
    let mut indexed: Vec<String> = Vec::new();
    for item in order_items {
        if item.name() == "keys" {
            for n in attr::idents(&item)? {
                match form.iter().find(|g| g.idents.contains(&n)) {
                    Some(g) if indexed.contains(&g.key) => {
                        return Err(err(
                            n.span(),
                            format!("the key «{}» is listed twice", g.key),
                        ));
                    }
                    Some(g) => indexed.push(g.key.clone()),
                    None => {
                        return Err(err(
                            n.span(),
                            format!("`{n}` is not a field of any variant"),
                        ));
                    }
                }
            }
            continue;
        }
        if item.name() != "order" {
            return Err(err(
                item.name().span(),
                "`#[op_fields(order(a, b, …))]` or `#[op_fields(keys(a, …))]` expected",
            ));
        }
        let names = attr::idents(&item)?;
        let mut out: Vec<&FormField> = Vec::new();
        for n in &names {
            match form.iter().find(|g| g.idents.contains(n)) {
                Some(g) if out.iter().any(|o| o.key == g.key) => {
                    return Err(err(
                        n.span(),
                        format!("the field «{}» is listed twice", g.key),
                    ));
                }
                Some(g) => out.push(g),
                None => {
                    return Err(err(
                        n.span(),
                        format!("`{n}` is not a field of any variant"),
                    ));
                }
            }
        }
        if let Some(missing) = form.iter().find(|g| !out.iter().any(|o| o.key == g.key)) {
            return Err(err(
                item.name().span(),
                format!("`order` does not list the field `{}`", missing.idents[0]),
            ));
        }
        ordered = out;
    }

    let kind = format_ident!("{}Kind", name);
    let draft = format_ident!("{}Draft", name);
    let ids = format_ident!("{}Fields", name);

    let offered: Vec<TokenStream> = variants
        .iter()
        .map(|v| {
            let (c, l) = (&v.code, &v.label);
            quote! { (#c, #l) }
        })
        .collect();

    // the form fields
    let mut id_fields = Vec::new();
    let mut id_inits = Vec::new();
    let mut metas = Vec::new();
    let mut keys = Vec::new();
    let mut having = Vec::new();
    // Collects the document links of the variant fields, and the bare references.
    let mut links = Vec::new();
    let mut bare = Vec::new();
    for g in &ordered {
        let inner = &g.inner;
        let opts = &g.opts;
        let key = &g.key;
        // An amount in a currency is no `FieldValue` (`InCurrency`) and no link.
        if opts.currency.is_none() {
            links.push(quote! {
                if let ::core::option::Option::Some(s) = <#inner as ::engine::typed::FieldValue>::link() {
                    out.push(::engine::links::LinkDecl::header(#key, s));
                }
            });
            bare.push(quote! { (<#inner as ::engine::typed::FieldValue>::BARE_DOC_REF as usize) });
        }
        for ident in &g.idents {
            id_fields.push(quote! { pub #ident: ::engine::typed::FieldId<#inner> });
            let id = opts.field_id(inner);
            id_inits.push(quote! { #ident: #id });
        }
        keys.push(quote! { out.push(#key); });
        let shown: Vec<&Expr> = variants
            .iter()
            .filter(|v| v.fields.iter().any(|f| &f.key == key))
            .map(|v| &v.code)
            .collect();
        let required: Vec<&Expr> = variants
            .iter()
            .filter(|v| {
                v.fields
                    .iter()
                    .any(|f| &f.key == key && f.presence == Presence::Required)
            })
            .map(|v| &v.code)
            .collect();
        let base = opts.base_meta(inner);
        let meta_fn = opts.meta_fn_call(inner);
        let never = opts.never_required(inner);
        // The role of the field in each operation comes from the `party(…)` of each declaration.
        let decls: Vec<(&Expr, &PartyOpt)> = variants
            .iter()
            .flat_map(|v| {
                v.fields
                    .iter()
                    .filter(|f| &f.key == key)
                    .filter_map(move |f| f.party.as_ref().map(|p| (&v.code, p)))
            })
            .collect();
        let party_call = match decls.first() {
            None => quote! {},
            Some((_, first)) => {
                if let Some((_, other)) = decls
                    .iter()
                    .find(|(_, p)| (p.settles, p.extra) != (first.settles, first.extra))
                {
                    return Err(err(
                        other.span,
                        format!(
                            "the flags of `party` of the field «{key}» (`settles`, `extra`) are the same in every operation"
                        ),
                    ));
                }
                let ons = decls
                    .iter()
                    .filter_map(|(c, p)| p.role.as_ref().map(|r| quote! { .on(#c, #r) }));
                let flags = first.flags();
                quote! {
                    let f = f.party(::engine::meta::PartyMeta::by_operation(field) #(#ons)* #flags);
                }
            }
        };
        let key_call = if indexed.iter().any(|k| k == key) {
            quote! { .key() }
        } else {
            quote! {}
        };
        metas.push(quote! {
            {
                let shown: &[&str] = &[#(#shown),*];
                let required: &[&str] = if #never { &[] } else { &[#(#required),*] };
                let f = (#base) #key_call .visible_when(::engine::meta::Condition::field_in(field, shown));
                let f = if required.is_empty() {
                    f
                } else {
                    f.required_when(::engine::meta::Condition::field_in(field, required))
                };
                #party_call
                #meta_fn
                out.push(f);
            }
        });
        having.push(quote! { #key => ::std::vec![#(#shown),*], });
    }

    // The variants: reading, drafts, writing.
    let row = quote! { row };
    let mut draft_variants = Vec::new();
    let mut read_arms = Vec::new();
    let mut draft_arms = Vec::new();
    let mut write_arms = Vec::new();
    let mut kind_arms = Vec::new();
    let mut draft_kind_arms = Vec::new();
    for v in &variants {
        let vi = &v.ident;
        if v.unit {
            draft_variants.push(quote! { #vi });
            read_arms.push(quote! { #kind::#vi => ::core::option::Option::Some(#name::#vi), });
            draft_arms.push(quote! { #kind::#vi => #draft::#vi, });
            write_arms.push(quote! { #name::#vi => {} });
            kind_arms.push(quote! { #name::#vi => #kind::#vi, });
            draft_kind_arms.push(quote! { #draft::#vi => #kind::#vi, });
            continue;
        }
        let fis: Vec<&Ident> = v.fields.iter().map(|f| &f.ident).collect();
        let dtys: Vec<TokenStream> = v
            .fields
            .iter()
            .map(|f| {
                let t = &f.inner;
                quote! { ::core::option::Option<#t> }
            })
            .collect();
        draft_variants.push(quote! { #vi { #(#fis: #dtys,)* } });
        let mut reads = Vec::new();
        let mut builds = Vec::new();
        let mut dreads = Vec::new();
        let mut writes = Vec::new();
        for f in &v.fields {
            let g = form
                .iter()
                .find(|g| g.key == f.key)
                .ok_or_else(|| err(f.ident.span(), "a field without its declaration"))?;
            let (fi, inner, key) = (&f.ident, &f.inner, &f.key);
            let label = g.opts.label_expr();
            let cur = g.opts.currency.as_ref();
            let read = read_expr(f.presence, &row, inner, key, &label, cur);
            reads.push(quote! { let #fi = #read; });
            builds.push(match f.presence {
                Presence::Required => quote! { #fi: #fi? },
                _ => quote! { #fi },
            });
            let dread = read_draft_expr(&row, inner, key, &label, cur);
            dreads.push(quote! { #fi: #dread });
            writes.push(write_stmt(
                f.presence,
                &row,
                inner,
                key,
                &quote! { #fi },
                cur.is_some(),
                g.opts.explicit,
            ));
        }
        read_arms.push(quote! {
            #kind::#vi => {
                #(#reads)*
                ::core::option::Option::Some(#name::#vi { #(#builds,)* })
            }
        });
        draft_arms.push(quote! { #kind::#vi => #draft::#vi { #(#dreads,)* }, });
        write_arms.push(quote! { #name::#vi { #(#fis,)* } => { #(#writes)* } });
        kind_arms.push(quote! { #name::#vi { .. } => #kind::#vi, });
        draft_kind_arms.push(quote! { #draft::#vi { .. } => #kind::#vi, });
    }

    let doc_kind = format!(
        "The operations of [`{name}`] without their fields: the code and the label of each."
    );
    let doc_draft = format!("[`{name}`] of a draft: the fields of the variant may be blank.");
    let doc_ids = format!("The identifiers of the fields of the variants of [`{name}`].");
    let v_idents: Vec<&Ident> = variants.iter().map(|v| &v.ident).collect();
    let kind_impl = enum_value::enum_impl(&kind, &kinds, false)?;

    Ok(quote! {
        #[doc = #doc_kind]
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #vis enum #kind { #(#v_idents,)* }

        #kind_impl

        #[doc = #doc_draft]
        #[derive(Clone, Debug, PartialEq)]
        #vis enum #draft { #(#draft_variants,)* }

        #[allow(dead_code)]
        impl #draft {
            /// The operation.
            pub fn kind(&self) -> #kind {
                match self { #(#draft_kind_arms)* }
            }
        }

        #[doc = #doc_ids]
        #[derive(Clone, Copy, Debug)]
        #[allow(dead_code)]
        #vis struct #ids { #(#id_fields,)* }

        #[allow(dead_code)]
        impl #name {
            /// The identifiers of the variant fields: `Self::F.<field>`.
            pub const F: #ids = #ids { #(#id_inits,)* };

            /// The operation without its fields.
            pub fn kind(&self) -> #kind {
                match self { #(#kind_arms)* }
            }

            /// The code stored in the document.
            pub fn code(&self) -> &'static str {
                self.kind().code()
            }
        }

        impl ::engine::typed::Operation for #name {
            type Kind = #kind;
            type Draft = #draft;
            type Ids = #ids;
            const F: #ids = #name::F;

            fn kind(&self) -> #kind {
                #name::kind(self)
            }

            fn draft_kind(draft: &#draft) -> #kind {
                draft.kind()
            }

            fn options() -> ::std::vec::Vec<(&'static str, &'static str)> {
                ::std::vec![#(#offered),*]
            }

            fn variant_metas(field: &str) -> ::std::vec::Vec<::engine::meta::FieldMeta> {
                let mut out: ::std::vec::Vec<::engine::meta::FieldMeta> = ::std::vec::Vec::new();
                #(#metas)*
                out
            }

            fn variant_keys(out: &mut ::std::vec::Vec<&'static str>) {
                #(#keys)*
            }

            const BARE_DOC_REFS: usize = 0 #(+ #bare)*;

            #[allow(unused_variables)]
            fn variant_links(out: &mut ::std::vec::Vec<::engine::links::LinkDecl>) {
                #(#links)*
            }

            fn codes_having(field: &str) -> ::std::vec::Vec<&'static str> {
                match field {
                    #(#having)*
                    _ => ::std::vec::Vec::new(),
                }
            }

            fn read_op(
                row: &::engine::fields::Row,
                field: &str,
                label: &str,
                errors: &mut ::std::vec::Vec<::engine::error::FieldError>,
            ) -> ::core::option::Option<Self> {
                <Self as ::engine::typed::Operation>::read_op_in(row, field, label, &::engine::typed::Currencies::none(), errors)
            }

            fn read_op_draft(
                row: &::engine::fields::Row,
                field: &str,
                label: &str,
                errors: &mut ::std::vec::Vec<::engine::error::FieldError>,
            ) -> ::core::option::Option<#draft> {
                <Self as ::engine::typed::Operation>::read_op_draft_in(row, field, label, &::engine::typed::Currencies::none(), errors)
            }

            #[allow(unused_variables)]
            fn read_op_in(
                row: &::engine::fields::Row,
                field: &str,
                label: &str,
                currencies: &::engine::typed::Currencies<'_>,
                errors: &mut ::std::vec::Vec<::engine::error::FieldError>,
            ) -> ::core::option::Option<Self> {
                let kind = ::engine::typed::__private::read_kind::<#kind>(row, field, label, errors)?;
                match kind {
                    #(#read_arms)*
                }
            }

            #[allow(unused_variables)]
            fn read_op_draft_in(
                row: &::engine::fields::Row,
                field: &str,
                label: &str,
                currencies: &::engine::typed::Currencies<'_>,
                errors: &mut ::std::vec::Vec<::engine::error::FieldError>,
            ) -> ::core::option::Option<#draft> {
                let kind = ::engine::typed::__private::read_kind_draft::<#kind>(row, field, label, errors)?;
                ::core::option::Option::Some(match kind {
                    #(#draft_arms)*
                })
            }

            #[allow(unused_variables)]
            fn write_op(&self, row: &mut ::engine::fields::Row, field: &str) {
                ::engine::typed::__private::write_code(row, field, #name::code(self));
                match self {
                    #(#write_arms)*
                }
            }
        }
    })
}
