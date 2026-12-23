//! `RegisterRecord`: a structure is the record of a register, either of an accumulation register
//! (`#[register(code = …, label = …, balance | turnover)]`: dimensions `#[dim(…)]` and resources
//! `#[resource(…)]`) or of an information register (`#[register(code = …, label = …, info)]`:
//! dimensions `#[dim(…)]` and the keys of the value `#[value(…)]`). The definition of the register
//! (`RegisterDef` / `InfoRegisterDef`) is generated from it: the dimensions are `d1…` in the order
//! of the structure.
//!
//! Options of a dimension: `label = …`, `rename = "…"`, `ctor = code(DimFormat::Currency)` /
//! `ctor = enumeration(VALUES)` (a constructor of `DimDef`; the default comes from the type: a
//! reference to `T` for `Ref<T>`, a code otherwise). Options of a resource: `label = …`, `rename`,
//! and the builders of `RegisterDef` that refine the last resource (`currency_of("contract")`,
//! `basis_points`). Every other item of `#[register(…)]` is a builder of the definition
//! (`control_negative(&[…], &[…])`, `unless_policy("…")`, `org_scoped`, `slice_key(&[…])`).
//!
//! A value of an information record may also be:
//! * `#[value(flatten)] x: H`: the fields of the structure `H` (`DocFields`: a header of a document
//!   whose fields the record keeps) at the top level of the value, in their order; their metadata
//!   are the values of the register, and `H` reads and writes them;
//! * `#[value(rows, label = "…")] x: Vec<L>`: an array of objects under the key, each a row `L`
//!   (`DocFields`: the table of the document that the record keeps); a missing key means no rows,
//!   and the key is always written (an empty array). A table is not a column of the register: it
//!   has no metadata of a value.
//!
//! An attribute of a movement `#[attr(always)] x: T` is written even when blank (an empty text,
//! `false`): a key that its reader expects in every movement; a missing key reads as the default.

use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::spanned::Spanned;
use syn::{Data, DeriveInput, Expr, Fields, Ident, Type};

use crate::attr::{self, Item, err};
use crate::fields::{Presence, ValueOpts, read_expr, value_opts, write_stmt};
use crate::rules::Place;
use crate::util::{camel, option_inner};

#[derive(PartialEq, Eq, Clone, Copy)]
enum Kind {
    Balance,
    Turnover,
    Info,
}

enum Role {
    Dim {
        ctor: Option<Expr>,
    },
    /// `currency`: the `currency_of = Self::F.<dim>` of a resource `CurAmount`.
    Resource {
        builders: Vec<Item>,
        currency: Option<Expr>,
    },
    Value {
        opts: ValueOpts,
        presence: Presence,
    },
    /// `#[value(flatten)]` — the fields of a structure at the top level of the value.
    Flatten,
    /// `#[value(rows, label = …)]` — an array of rows of a structure under the key.
    Rows {
        label: Expr,
    },
    /// `#[attr(…)]`: a key of the JSON `attrs` of a movement, not a dimension or a resource and not
    /// in the rows of a balance; an `Option<T>` or `#[attr(default)]`.
    Attr {
        opts: ValueOpts,
        presence: Presence,
    },
}

struct Member {
    ident: Ident,
    key: String,
    label: Option<Expr>,
    inner: Type,
    optional: bool,
    role: Role,
}

fn member(f: &syn::Field, kind: Kind) -> syn::Result<Member> {
    let ident = f
        .ident
        .clone()
        .ok_or_else(|| err(f.span(), "named fields expected"))?;
    let (inner, optional) = match option_inner(&f.ty) {
        Some(t) => (t.clone(), true),
        None => (f.ty.clone(), false),
    };
    let dim = attr::has(&f.attrs, "dim");
    let res = attr::has(&f.attrs, "resource");
    let val = attr::has(&f.attrs, "value");
    let at = attr::has(&f.attrs, "attr");
    if usize::from(dim) + usize::from(res) + usize::from(val) + usize::from(at) != 1 {
        return Err(err(
            ident.span(),
            "a field of a register record is one of `#[dim(…)]`, `#[resource(…)]`, `#[value(…)]`, `#[attr(…)]`",
        ));
    }
    if at {
        if kind == Kind::Info {
            return Err(err(
                ident.span(),
                "an information register has `#[value(…)]`, not the attributes of a movement",
            ));
        }
        let mut rest = Vec::new();
        // `always` writes the key even when blank (an empty text, `false`, the default): for
        // attributes that a reader expects to find (`explicit` of a field).
        let (always, items): (Vec<Item>, Vec<Item>) = attr::items(&f.attrs, "attr")?
            .into_iter()
            .partition(|i| matches!(i, Item::Flag(n) if n == "always"));
        let mut opts = value_opts(&ident, items, &mut rest, Place::Struct)?;
        if let Some(i) = rest.first() {
            return Err(err(i.name().span(), "not an option of an attribute"));
        }
        if let Some((i, _)) = &opts.class {
            return Err(err(
                i.span(),
                "a class is an option of a field of a card (`#[field]`) or of a column of the books (`#[col]`)",
            ));
        }
        if !opts.builders.is_empty()
            || opts.ctor.is_some()
            || opts.meta_fn.is_some()
            || opts.explicit
        {
            return Err(err(
                ident.span(),
                "an attribute of a movement takes `label`, `rename`, `default`, `always`",
            ));
        }
        if !always.is_empty() {
            if optional {
                return Err(err(
                    f.ty.span(),
                    "`always` writes the blank value of the type: `#[attr(always)] T`, not an `Option`",
                ));
            }
            opts.explicit = true;
            opts.default = true;
        }
        let presence = if optional {
            Presence::Optional
        } else if opts.default {
            Presence::Default
        } else {
            return Err(err(
                f.ty.span(),
                "an attribute of a movement is not in the rows of a balance: an `Option<T>` or `#[attr(default)]`",
            ));
        };
        return Ok(Member {
            key: opts.key.clone(),
            label: opts.label.clone(),
            ident,
            inner,
            optional,
            role: Role::Attr { opts, presence },
        });
    }
    if res && kind == Kind::Info {
        return Err(err(
            ident.span(),
            "an information register has `#[value(…)]`, not resources",
        ));
    }
    if val && kind != Kind::Info {
        return Err(err(
            ident.span(),
            "an accumulation register has `#[resource(…)]`, not values",
        ));
    }
    if res && optional {
        return Err(err(
            f.ty.span(),
            "a resource is not an `Option`: missing is zero",
        ));
    }
    if val {
        let mut rest = Vec::new();
        let mut opts = value_opts(
            &ident,
            attr::items(&f.attrs, "value")?,
            &mut rest,
            Place::Struct,
        )?;
        if let Some((i, _)) = &opts.class {
            return Err(err(
                i.span(),
                "a class is an option of a field of a card (`#[field]`) or of a column of the books (`#[col]`)",
            ));
        }
        let flatten = rest.iter().any(|i| i.name() == "flatten");
        let rows = opts.builders.iter().position(|i| i.name() == "rows");
        if flatten || rows.is_some() {
            return special_value(
                Parsed {
                    f,
                    ident,
                    inner,
                    optional,
                    opts,
                },
                &rest,
                rows,
            );
        }
        opts.settle_currency(&inner, f.ty.span(), "value")?;
        if let Some(i) = rest.first() {
            return Err(err(i.name().span(), "not an option of a value"));
        }
        let presence = if optional {
            Presence::Optional
        } else if opts.default {
            Presence::Default
        } else {
            Presence::Required
        };
        return Ok(Member {
            key: opts.key.clone(),
            label: opts.label.clone(),
            ident,
            inner,
            optional,
            role: Role::Value { opts, presence },
        });
    }
    let items = attr::items(&f.attrs, if dim { "dim" } else { "resource" })?;
    let mut key = camel(&ident.to_string());
    let mut label = None;
    let mut ctor = None;
    let mut builders = Vec::new();
    for item in items {
        match (item.name().to_string().as_str(), &item) {
            ("label", Item::Value(_, e)) => label = Some(e.clone()),
            ("rename", _) => key = attr::lit_str(&item)?,
            ("ctor", Item::Value(_, e)) if dim => ctor = Some(e.clone()),
            _ if res => builders.push(item),
            (other, _) => {
                return Err(err(
                    item.name().span(),
                    format!("unknown option `{other}` of a dimension: `label`, `rename`, `ctor`"),
                ));
            }
        }
    }
    if label.is_none() {
        return Err(err(ident.span(), "`label = \"…\"` expected"));
    }
    // A resource in a currency: its currency is a dimension of the record.
    let mut currency = None;
    if res && crate::fields::is_cur_amount(&inner) {
        let mut probe = crate::fields::ValueOpts::bare(&ident, std::mem::take(&mut builders));
        probe.settle_currency(&inner, f.ty.span(), "resource")?;
        currency = probe.currency;
        builders = probe.builders;
    }
    Ok(Member {
        ident,
        key,
        label,
        inner,
        optional,
        role: if dim {
            Role::Dim { ctor }
        } else {
            Role::Resource { builders, currency }
        },
    })
}

/// A field of a record as parsed by `member`.
struct Parsed<'a> {
    f: &'a syn::Field,
    ident: Ident,
    inner: Type,
    optional: bool,
    opts: ValueOpts,
}

/// A `#[value(flatten)]` value (an item of `rest`) or a `#[value(rows, label = …)]` one (`rows` is
/// the position of the item among the builders).
fn special_value(p: Parsed<'_>, rest: &[Item], rows: Option<usize>) -> syn::Result<Member> {
    let Parsed {
        f,
        ident,
        inner,
        optional,
        mut opts,
    } = p;
    let flatten = rest.iter().any(|i| i.name() == "flatten");
    if optional {
        return Err(err(
            f.ty.span(),
            "a `flatten` or `rows` value is not an `Option`: the structure reads its own blank fields, missing rows are none",
        ));
    }
    if let Some(i) = rest.iter().find(|i| i.name() != "flatten") {
        return Err(err(i.name().span(), "not an option of a value"));
    }
    if flatten {
        if rows.is_some()
            || opts.label.is_some()
            || !opts.builders.is_empty()
            || opts.renamed
            || opts.ctor.is_some()
            || opts.meta_fn.is_some()
            || opts.default
            || opts.no_meta
            || opts.explicit
        {
            return Err(err(
                ident.span(),
                "a `flatten` value takes no other options",
            ));
        }
        return Ok(Member {
            key: opts.key.clone(),
            label: None,
            ident,
            inner,
            optional,
            role: Role::Flatten,
        });
    }
    if let Some(pos) = rows {
        let _rows = opts.builders.remove(pos);
    }
    if !opts.builders.is_empty()
        || opts.ctor.is_some()
        || opts.meta_fn.is_some()
        || opts.default
        || opts.no_meta
        || opts.explicit
    {
        return Err(err(
            ident.span(),
            "a `rows` value takes `label` and `rename` only",
        ));
    }
    let Some(label) = opts.label.clone() else {
        return Err(err(ident.span(), "a `rows` value needs `label = \"…\"`"));
    };
    let Some(row) = vec_inner(&inner) else {
        return Err(err(
            f.ty.span(),
            "a `rows` value is a `Vec<L>` of rows `L` (`DocFields`)",
        ));
    };
    Ok(Member {
        key: opts.key.clone(),
        label: Some(label.clone()),
        ident,
        inner: row,
        optional,
        role: Role::Rows { label },
    })
}

/// `T` of `Vec<T>`.
fn vec_inner(ty: &Type) -> Option<Type> {
    let Type::Path(p) = ty else { return None };
    let seg = p.path.segments.last()?;
    if seg.ident != "Vec" {
        return None;
    }
    let syn::PathArguments::AngleBracketed(a) = &seg.arguments else {
        return None;
    };
    match a.args.first()? {
        syn::GenericArgument::Type(t) => Some(t.clone()),
        _ => None,
    }
}

fn dim_def(m: &Member, ctor: &Option<Expr>) -> TokenStream {
    let key = &m.key;
    let label = match &m.label {
        Some(l) => quote! { #l },
        None => quote! { #key },
    };
    let inner = &m.inner;
    match ctor {
        None => quote! { <#inner as ::engine::typed::DimValue>::dim_def(#key, #label) },
        Some(Expr::Call(c)) => {
            let func = &c.func;
            let args = &c.args;
            match &**func {
                Expr::Path(p) if p.path.get_ident().is_some() => {
                    let i = p.path.get_ident();
                    quote! { ::engine::registers::DimDef::#i(#key, #label, #args) }
                }
                _ => quote! { #func(#key, #label, #args) },
            }
        }
        Some(other) => syn::Error::new_spanned(
            other,
            "`ctor` expects a constructor of DimDef: `code(DimFormat::Currency)`, `enumeration(VALUES)`",
        )
        .to_compile_error(),
    }
}

pub fn derive(input: &DeriveInput) -> syn::Result<TokenStream> {
    if !input.generics.params.is_empty() {
        return Err(err(
            input.generics.span(),
            "a register record has no generic parameters",
        ));
    }
    let Data::Struct(data) = &input.data else {
        return Err(err(
            input.ident.span(),
            "a register record is a struct with named fields",
        ));
    };
    let Fields::Named(named) = &data.fields else {
        return Err(err(
            input.ident.span(),
            "a register record is a struct with named fields",
        ));
    };
    let mut code = None;
    let mut label = None;
    let mut kind = None;
    let mut builders = Vec::new();
    let mut overlap = None;
    let mut class = None;
    for item in attr::items(&input.attrs, "register")? {
        match (item.name().to_string().as_str(), &item) {
            ("overlap", Item::Value(_, e)) => overlap = Some(overlap_of(e)?),
            ("class", Item::Value(_, e)) => class = Some(info_class_of(e)?),
            ("code", Item::Value(_, e)) => code = Some(e.clone()),
            ("label", Item::Value(_, e)) => label = Some(e.clone()),
            ("balance", Item::Flag(_)) => kind = Some(Kind::Balance),
            ("turnover", Item::Flag(_)) => kind = Some(Kind::Turnover),
            ("info", Item::Flag(_)) => kind = Some(Kind::Info),
            _ => builders.push(item),
        }
    }
    let name = &input.ident;
    let code = code.ok_or_else(|| err(name.span(), "`#[register(code = …)]` expected"))?;
    let label = label.ok_or_else(|| err(name.span(), "`#[register(label = …)]` expected"))?;
    let kind = kind.ok_or_else(|| {
        err(
            name.span(),
            "the kind of the register: `#[register(balance)]`, `turnover` or `info`",
        )
    })?;
    let overlap = match (kind, overlap) {
        (Kind::Info, Some(o)) => o,
        (Kind::Info, None) => {
            return Err(err(
                name.span(),
                "an information register declares what a document does to the record of another document under the same key: `#[register(…, overlap = exclusive)]` — refused (1006), or `overlap = superseded_by_later` — the later document supersedes, both kept",
            ));
        }
        (_, Some(_)) => {
            return Err(err(
                name.span(),
                "`overlap` is an option of an information register (`info`)",
            ));
        }
        (_, None) => quote! {},
    };
    let class = match (kind, class) {
        (Kind::Info, Some(c)) => c,
        (Kind::Info, None) => {
            return Err(err(
                name.span(),
                "an information register declares what the closing reads its records as: `#[register(…, class = closing_input)]` — an input of the closing (both fingerprints), or `class = analytic` — carried over only (the full fingerprint)",
            ));
        }
        (_, Some(_)) => {
            return Err(err(
                name.span(),
                "`class` is an option of an information register (`info`)",
            ));
        }
        (_, None) => quote! {},
    };
    let members: Vec<Member> = named
        .named
        .iter()
        .map(|f| member(f, kind))
        .collect::<syn::Result<_>>()?;
    let dims = members
        .iter()
        .filter(|m| matches!(m.role, Role::Dim { .. }))
        .count();
    let max = if kind == Kind::Info { 3 } else { 6 };
    if dims > max {
        return Err(err(
            name.span(),
            format!("a register has at most {max} dimensions"),
        ));
    }

    let resources = members
        .iter()
        .filter(|m| matches!(m.role, Role::Resource { .. }))
        .count();
    if resources > 4 {
        return Err(err(
            name.span(),
            "a register has at most 4 resources (`r1…r4`)",
        ));
    }

    let vis = &input.vis;
    let ids = format_ident!("{}Fields", name);
    let id_fields = members.iter().map(|m| {
        let (i, t) = (&m.ident, &m.inner);
        match m.role {
            Role::Flatten => quote! { pub #i: <#t as ::engine::typed::FieldSet>::Ids },
            Role::Rows { .. } => quote! { pub #i: ::engine::typed::TableId<#t> },
            Role::Dim { .. } | Role::Resource { .. } | Role::Value { .. } | Role::Attr { .. } => {
                quote! { pub #i: ::engine::typed::FieldId<#t> }
            }
        }
    });
    let id_inits = members.iter().map(|m| {
        let (i, k, t) = (&m.ident, &m.key, &m.inner);
        let label = match &m.label {
            Some(l) => quote! { #l },
            None => quote! { #k },
        };
        match m.role {
            Role::Flatten => quote! { #i: <#t as ::engine::typed::FieldSet>::F },
            Role::Rows { .. } => quote! {
                #i: ::engine::typed::TableId::<#t>::new(#k, || -> &'static str { #label })
            },
            Role::Dim { .. } | Role::Resource { .. } | Role::Value { .. } | Role::Attr { .. } => {
                let id = crate::fields::field_id(k, &label, t);
                quote! { #i: #id }
            }
        }
    });
    let calls = builders.iter().map(Item::builder_call);

    let mut def_parts = Vec::new();
    let mut moves = Vec::new();
    let mut reads = Vec::new();
    let mut idx = 0usize;
    let mut dim_values = Vec::new();
    let mut dim_reads = Vec::new();
    let mut value_writes = Vec::new();
    let mut value_reads = Vec::new();
    let mut attr_writes = Vec::new();
    let mut attr_reads = Vec::new();
    for m in &members {
        let (ident, key, inner) = (&m.ident, &m.key, &m.inner);
        match &m.role {
            Role::Dim { ctor } => {
                let d = dim_def(m, ctor);
                def_parts.push(quote! { def.dims.push(#d); });
                if m.optional {
                    moves.push(quote! {
                        let mv = match &self.#ident {
                            ::core::option::Option::Some(v) => mv.dim(#key, ::engine::typed::DimValue::dim_text(v)),
                            ::core::option::Option::None => mv,
                        };
                    });
                    reads.push(quote! {
                        #ident: <#inner as ::engine::typed::DimValue>::from_dim(#key, row.dim(#key))?,
                    });
                } else {
                    moves.push(quote! { let mv = mv.dim(#key, ::engine::typed::DimValue::dim_text(&self.#ident)); });
                    reads.push(quote! {
                        #ident: ::engine::typed::__private::dim_req::<#inner>(#key, row.dim(#key))?,
                    });
                }
                let i = idx;
                idx += 1;
                if m.optional {
                    dim_values.push(quote! {
                        out[#i] = self.#ident.as_ref().map(::engine::typed::DimValue::dim_text);
                    });
                    dim_reads.push(quote! {
                        let #ident = <#inner as ::engine::typed::DimValue>::from_dim(#key, r.dims[#i].as_deref())?;
                    });
                } else {
                    dim_values.push(quote! {
                        out[#i] = ::core::option::Option::Some(::engine::typed::DimValue::dim_text(&self.#ident));
                    });
                    dim_reads.push(quote! {
                        let #ident = ::engine::typed::__private::dim_req::<#inner>(#key, r.dims[#i].as_deref())?;
                    });
                }
            }
            Role::Resource {
                builders,
                currency: Some(c),
            } => {
                let label = &m.label;
                let rc = builders.iter().map(Item::builder_call);
                let src = quote! { ::engine::typed::__private::currency_source(#c) };
                def_parts.push(quote! {
                    def = def.resource(#key, #label, ::engine::registers::ResourceKind::Amount) #(#rc)*
                        .currency_of(#src.key);
                });
                // The number only: the currency is the dimension.
                moves.push(quote! { let mv = mv.amount(#key, self.#ident.amount()); });
                reads.push(quote! {
                    #ident: ::engine::typed::__private::res_cur(row, #key, #src, currencies)?,
                });
            }
            Role::Resource {
                builders,
                currency: None,
            } => {
                let label = &m.label;
                let rc = builders.iter().map(Item::builder_call);
                def_parts.push(quote! {
                    def = def.resource(#key, #label, <#inner as ::engine::typed::ResourceValue>::KIND) #(#rc)*;
                });
                moves.push(quote! { let mv = ::engine::typed::ResourceValue::put(&self.#ident, mv, #key); });
                reads.push(quote! {
                    #ident: <#inner as ::engine::typed::ResourceValue>::get(row, #key)?,
                });
            }
            Role::Attr { opts, presence } => {
                let l = opts.label_expr();
                attr_writes.push(write_stmt(
                    *presence,
                    &quote! { &mut attrs },
                    inner,
                    key,
                    &quote! { &self.#ident },
                    false,
                    opts.explicit,
                ));
                reads.push(match presence {
                    Presence::Optional => quote! { #ident: ::core::option::Option::None, },
                    _ => quote! { #ident: ::core::default::Default::default(), },
                });
                let read = read_expr(*presence, &quote! { &attrs }, inner, key, &l, None);
                attr_reads.push(quote! { rec.#ident = #read; });
            }
            Role::Flatten => {
                def_parts.push(quote! {
                    for f in <#inner as ::engine::typed::FieldSet>::field_metas() {
                        def = def.value(f);
                    }
                });
                value_writes.push(quote! {
                    ::engine::typed::FieldSet::write(&self.#ident, &mut row);
                });
                value_reads.push(quote! {
                    let #ident = <#inner as ::engine::typed::FieldSet>::read_from(&row, &mut errors);
                });
            }
            Role::Rows { label } => {
                value_writes.push(quote! {
                    ::engine::typed::__private::write_value_rows::<#inner>(&mut row, #key, &self.#ident);
                });
                value_reads.push(quote! {
                    let #ident = ::engine::typed::__private::read_value_rows::<#inner>(&row, #key, #label, &mut errors);
                });
            }
            Role::Value { opts, presence } => {
                let base = opts.base_meta(inner);
                let meta_fn = opts.meta_fn_call(inner);
                def_parts.push(quote! {
                    { let f = #base; #meta_fn def = def.value(f); }
                });
                let l = opts.label_expr();
                let row = quote! { &mut row };
                let cur = opts.currency.as_ref();
                value_writes.push(write_stmt(
                    *presence,
                    &row,
                    inner,
                    key,
                    &quote! { &self.#ident },
                    cur.is_some(),
                    opts.explicit,
                ));
                let read = read_expr(*presence, &quote! { &row }, inner, key, &l, cur);
                value_reads.push(quote! {
                    let #ident = {
                        let errors = &mut errors;
                        #read
                    };
                });
            }
        }
    }

    let common = quote! {
        #[doc = "The identifiers of the dimensions, resources and values of the record."]
        #[derive(Clone, Copy, Debug)]
        #[allow(dead_code)]
        #vis struct #ids { #(#id_fields,)* }

        #[allow(dead_code)]
        impl #name {
            /// The identifiers of the dimensions and resources: `Self::F.<field>`.
            pub const F: #ids = #ids { #(#id_inits,)* };
            /// Register code.
            pub const CODE: &'static str = #code;
        }
    };

    if kind == Kind::Info {
        let value_builds: Vec<TokenStream> = members
            .iter()
            .filter_map(|m| {
                let i = &m.ident;
                match &m.role {
                    Role::Value {
                        presence: Presence::Required,
                        ..
                    }
                    | Role::Flatten
                    | Role::Rows { .. } => Some(quote! { #i: #i? }),
                    Role::Value { .. } | Role::Dim { .. } => Some(quote! { #i }),
                    Role::Resource { .. } | Role::Attr { .. } => None,
                }
            })
            .collect();
        return Ok(quote! {
            #common

            impl ::engine::typed::InfoRecordValue for #name {
                const CODE: &'static str = #code;

                fn info_def() -> ::engine::info_meta::InfoRegisterDef {
                    let mut def = ::engine::info_meta::InfoRegisterDef::new(#code, #label, #overlap, #class) #(#calls)*;
                    #(#def_parts)*
                    def
                }

                fn dims(&self) -> [::core::option::Option<::std::string::String>; 3] {
                    let mut out: [::core::option::Option<::std::string::String>; 3] = ::core::default::Default::default();
                    #(#dim_values)*
                    out
                }

                fn value(&self) -> ::engine::typed::__private::serde_json::Value {
                    let mut row = ::engine::fields::Row::new();
                    #(#value_writes)*
                    ::engine::typed::__private::serde_json::Value::Object(row)
                }

                #[allow(unused_mut)]
                fn from_parts(
                    r: &::engine::typed::InfoParts<'_>,
                ) -> ::engine::error::Result<Self> {
                    #(#dim_reads)*
                    let row = ::engine::typed::__private::value_row(r.value);
                    let currencies = &::engine::typed::Currencies::none();
                    let mut errors = ::std::vec::Vec::new();
                    #(#value_reads)*
                    let built = (|| ::core::option::Option::Some(#name {
                        #(#value_builds,)*
                    }))();
                    ::engine::typed::__private::finish(built, errors)
                }
            }
        });
    }

    // The attributes of a movement are an object of the keys that are filled.
    let attrs_move = if attr_writes.is_empty() {
        quote! {}
    } else {
        quote! {
            let mut attrs = ::engine::fields::Row::new();
            #(#attr_writes)*
            let mv = if attrs.is_empty() {
                mv
            } else {
                mv.attrs(::engine::typed::__private::serde_json::Value::Object(attrs))
            };
        }
    };
    let from_movement = if attr_reads.is_empty() {
        quote! {}
    } else {
        quote! {
            fn from_movement_in(
                m: &::engine::registers::StoredMovement,
                currencies: &::engine::typed::Currencies<'_>,
            ) -> ::engine::error::Result<Self> {
                let mut rec = <Self as ::engine::typed::RegisterRecord>::from_reg_row_in(&m.row, currencies)?;
                let attrs = ::engine::typed::__private::value_row(
                    m.attrs.as_ref().unwrap_or(&::engine::typed::__private::serde_json::Value::Null),
                );
                let mut errors = ::std::vec::Vec::new();
                {
                    let errors = &mut errors;
                    #(#attr_reads)*
                }
                ::engine::typed::__private::finish(::core::option::Option::Some(rec), errors)
            }
        }
    };
    let def_ctor = match kind {
        Kind::Balance => quote! { balance },
        Kind::Turnover | Kind::Info => quote! { turnover },
    };
    Ok(quote! {
        #common

        impl ::engine::typed::RegisterRecord for #name {
            const CODE: &'static str = #code;

            #[allow(unused_mut)]
            fn register_def() -> ::engine::registers::RegisterDef {
                let mut def = ::engine::registers::RegisterDef::#def_ctor(#code, #label);
                #(#def_parts)*
                def #(#calls)*
            }

            fn movement(&self, sign: i8) -> ::engine::registers::RegMovement {
                let mv = ::engine::registers::RegMovement::new(#code, sign);
                #(#moves)*
                #attrs_move
                mv
            }

            fn from_reg_row(row: &::engine::registers::RegRow) -> ::engine::error::Result<Self> {
                <Self as ::engine::typed::RegisterRecord>::from_reg_row_in(row, &::engine::typed::Currencies::none())
            }

            #[allow(unused_variables)]
            fn from_reg_row_in(
                row: &::engine::registers::RegRow,
                currencies: &::engine::typed::Currencies<'_>,
            ) -> ::engine::error::Result<Self> {
                ::core::result::Result::Ok(#name { #(#reads)* })
            }

            #from_movement
        }
    })
}

/// `class = closing_input | analytic` of an information register.
fn info_class_of(e: &syn::Expr) -> syn::Result<TokenStream> {
    let syn::Expr::Path(p) = e else {
        return Err(syn::Error::new_spanned(
            e,
            "`class = closing_input` or `class = analytic`",
        ));
    };
    match p.path.get_ident().map(ToString::to_string).as_deref() {
        Some("closing_input") => Ok(quote! { ::engine::typed::DataClass::ClosingInput }),
        Some("analytic") => Ok(quote! { ::engine::typed::DataClass::Analytic }),
        _ => Err(syn::Error::new_spanned(
            e,
            "`class = closing_input` or `class = analytic`",
        )),
    }
}

/// `overlap = exclusive | superseded_by_later` of an information register.
fn overlap_of(e: &syn::Expr) -> syn::Result<TokenStream> {
    let syn::Expr::Path(p) = e else {
        return Err(syn::Error::new_spanned(
            e,
            "`overlap = exclusive` or `overlap = superseded_by_later`",
        ));
    };
    match p.path.get_ident().map(ToString::to_string).as_deref() {
        Some("exclusive") => Ok(quote! { ::engine::info_meta::Overlap::Exclusive }),
        Some("superseded_by_later") => {
            Ok(quote! { ::engine::info_meta::Overlap::SupersededByLater })
        }
        _ => Err(syn::Error::new_spanned(
            e,
            "`overlap = exclusive` or `overlap = superseded_by_later`",
        )),
    }
}
