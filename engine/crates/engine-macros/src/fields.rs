//! `DocFields`, `CatalogFields`, `ReportParams`, `DocTotals`: a structure of named fields is the
//! set of fields of a header, a table row, a catalog card, report parameters or document totals.
//!
//! Every field is one of:
//! * a **value**: `T` (required: `.required()` in the metadata, «Не заповнено поле «…»» on
//!   reading), `Option<T>` (optional) or `#[field(default)] T` (a missing value reads as
//!   `T::default()`), where `T: FieldValue`;
//! * `#[field(flatten)]`: a block of fields of another structure, inserted in its place;
//! * `#[field(op)]`: the operation, an enum with `#[derive(DocOperation)]`; the fields of its
//!   variants follow it (or follow the field `x` with `#[field(op, fields_after = x)]`).
//!
//! Two fields of one structure with one JSON key are a compile error; a key repeated through a
//! `flatten` block or an operation is an error of `App::build` (the macro does not know the keys of
//! another structure).

use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote};
use syn::spanned::Spanned;
use syn::{Data, DeriveInput, Expr, Fields, Ident, Type};

use crate::attr::{self, Item, err};
use crate::party::{self, PartyOpt};
use crate::rules::{self, Place};
use crate::util::{camel, option_inner};

/// What the structure is the field set of.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// A document header or a table row.
    Doc,
    /// The `data` of a catalog item.
    Catalog,
    /// The parameters of a report or a processing.
    Params,
    /// The totals of a document.
    Totals,
}

/// Whether a value field must be filled.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Presence {
    Required,
    Optional,
    Default,
}

/// The options of a value field shared with the fields of operation variants.
#[derive(Clone)]
pub struct ValueOpts {
    pub key: String,
    /// `rename = "…"` was given.
    pub renamed: bool,
    pub label: Option<Expr>,
    pub ctor: Option<Expr>,
    pub meta_fn: Option<Expr>,
    pub no_meta: bool,
    pub default: bool,
    pub builders: Vec<Item>,
    /// The options of a variant ([`rules::VARIANT_OPTIONS`]): they may differ by operation.
    pub variant_opts: Vec<Item>,
    /// The span of the first option that is not `rename` or an option of a variant (the
    /// options a second declaration of a field of an operation may not give).
    pub shared_span: Option<Span>,
    /// `party(…)` of a field of a structure ([`crate::party`]; of a field of an operation it is
    /// an option of the variant).
    pub party: Option<PartyOpt>,
    /// `currency_of = <the identifier of the currency field>` of an amount in a currency
    /// (`CurAmount`, [`ValueOpts::settle_currency`]); for any other type, `currency_of` is the
    /// builder `FieldMeta::currency_of`.
    pub currency: Option<Expr>,
    /// `explicit`: a value equal to the blank one (`false` of a `bool`, the default of
    /// `#[field(default)]`) is written even where the key is missing, as in the JSON of
    /// hand-written code that always wrote it (`Fields::put(…, false)`); an unchanged stored value
    /// is still kept.
    pub explicit: bool,
    /// The class of the field, `closing_input | posting_input | protected | technical`: required
    /// for every field of a structure with `#[fields(classified)]` (the card of an organization and
    /// the fields its extensions add), rejected elsewhere.
    pub class: Option<(Ident, &'static str)>,
    /// `xml_tag = "…"`: the tag of the ДПС XML that the value goes into. The type of the field must
    /// be a `kernel::XmlCode` (a code in the format of the tag's XSD type); otherwise the derive
    /// does not compile.
    pub xml_tag: Option<Expr>,
    /// `key`: the field is a search key, so a filter, a sort and «на документ посилаються» read it
    /// through an index (form A: a generated database index for a single value of a header or of a
    /// card; form B: the keys of the rows), and the derive gives its typed key `Self::K.<field>`
    /// (`engine::typed::Key`). A filter by a field without it does not compile (no `Key`) and is
    /// rejected by the API.
    pub indexed: bool,
}

/// Parses the items of `#[field(…)]` of a value field; `rest` gets the items that are not
/// value options (`flatten`, `op`, `fields_after`).
pub fn value_opts(
    ident: &Ident,
    items: Vec<Item>,
    rest: &mut Vec<Item>,
    place: Place,
) -> syn::Result<ValueOpts> {
    let mut o = ValueOpts {
        key: camel(&ident.to_string()),
        renamed: false,
        label: None,
        ctor: None,
        meta_fn: None,
        no_meta: false,
        default: false,
        builders: Vec::new(),
        variant_opts: Vec::new(),
        shared_span: None,
        party: None,
        currency: None,
        explicit: false,
        class: None,
        xml_tag: None,
        indexed: false,
    };
    o.class = crate::book::class_of(&items, "field")?;
    for item in items {
        let name = item.name().to_string();
        if name != "rename" && !rules::VARIANT_OPTIONS.contains(&name.as_str()) {
            o.shared_span.get_or_insert(item.name().span());
        }
        match (name.as_str(), &item) {
            ("label", Item::Value(_, e)) => o.label = Some(e.clone()),
            ("rename", _) => {
                o.key = attr::lit_str(&item)?;
                o.renamed = true;
            }
            ("ctor", Item::Value(_, e)) => o.ctor = Some(e.clone()),
            ("xml_tag", Item::Value(_, e)) => o.xml_tag = Some(e.clone()),
            ("xml_tag", _) => {
                return Err(err(item.name().span(), "`xml_tag = \"…\"` expected"));
            }
            ("meta", Item::Value(_, e)) => o.meta_fn = Some(e.clone()),
            ("no_meta", Item::Flag(_)) => o.no_meta = true,
            ("default", Item::Flag(_)) => o.default = true,
            ("explicit", Item::Flag(_)) => o.explicit = true,
            ("key", Item::Flag(_)) if place == Place::Struct => o.indexed = true,
            ("flatten" | "op" | "fields_after", _) => rest.push(item),
            // The class: parsed above (`crate::book::class_of`).
            ("closing_input" | "posting_input" | "protected" | "technical", _) => {}
            ("label" | "ctor" | "meta", _) => {
                return Err(err(item.name().span(), format!("`{name} = …` expected")));
            }
            ("no_meta" | "default" | "explicit", _) => {
                return Err(err(item.name().span(), format!("`{name}` is a flag")));
            }
            _ => {
                rules::check_builder(&item, place)?;
                if rules::VARIANT_OPTIONS.contains(&name.as_str()) {
                    o.variant_opts.push(item);
                } else {
                    o.builders.push(item);
                }
            }
        }
    }
    rules::check_derived(&o.builders)?;
    Ok(o)
}

impl ValueOpts {
    /// The options of a member that only has builders (a resource of a register).
    pub fn bare(ident: &Ident, builders: Vec<Item>) -> Self {
        ValueOpts {
            key: camel(&ident.to_string()),
            renamed: false,
            label: None,
            ctor: None,
            meta_fn: None,
            no_meta: false,
            default: false,
            builders,
            variant_opts: Vec::new(),
            shared_span: None,
            party: None,
            currency: None,
            explicit: false,
            class: None,
            xml_tag: None,
            indexed: false,
        }
    }
}

/// Whether the type is named `name` (the last segment of a plain path without arguments).
fn is_named(ty: &Type, name: &str) -> bool {
    match ty {
        Type::Path(p) if p.qself.is_none() => p
            .path
            .segments
            .last()
            .is_some_and(|s| s.ident == name && s.arguments.is_empty()),
        _ => false,
    }
}

/// Whether the type is an amount in a currency (`CurAmount`, `kernel::CurAmount`).
pub fn is_cur_amount(ty: &Type) -> bool {
    is_named(ty, "CurAmount")
}

/// Whether the type is a value in the currency of another field (`engine::typed::InCurrency`):
/// an amount in a currency or a rate of a currency (`FxRate`).
pub fn is_in_currency(ty: &Type) -> bool {
    is_cur_amount(ty) || is_named(ty, "FxRate")
}

impl ValueOpts {
    /// An amount in a currency (`CurAmount`) or a rate of a currency (`FxRate`) takes its currency
    /// from the field named by `currency_of = Self::F.<field>` or from the declaration
    /// (`currency_of = Currency::EUR`): the item is removed from the builders and becomes
    /// [`ValueOpts::currency`]. Without it, compilation fails; `currency_of` of another type
    /// remains a builder of the metadata.
    pub fn settle_currency(&mut self, inner: &Type, span: Span, attr: &str) -> syn::Result<()> {
        if !is_in_currency(inner) {
            return Ok(());
        }
        let pos = self.builders.iter().position(|i| i.name() == "currency_of");
        let Some(pos) = pos else {
            return Err(err(
                span,
                format!(
                    "a value in a currency needs the field of its currency: `#[{attr}(currency_of = Self::F.<field>)]` (a `Ref<Currency>`, a `Ref<K>` of a card with a currency — a contract, a bank account, a cash desk — or a `Currency` code) or the currency itself (`currency_of = Currency::EUR`)"
                ),
            ));
        };
        let item = self.builders.remove(pos);
        let expected = |span| err(span, "`currency_of = Self::F.<field>` expected");
        let e = match item {
            Item::Value(_, e) => e,
            Item::Call(name, args) => {
                let mut it = args.into_iter();
                match (it.next(), it.next()) {
                    (Some(e), None) => e,
                    _ => return Err(expected(name.span())),
                }
            }
            Item::Flag(name) => return Err(expected(name.span())),
        };
        if let Expr::Lit(_) = &e {
            return Err(syn::Error::new_spanned(
                &e,
                "`currency_of` of an amount in a currency names the field by its identifier: `Self::F.<field>` (`Header::F.<field>` for a field of the header), not by a string",
            ));
        }
        if self.ctor.is_some() {
            return Err(err(span, "an amount in a currency takes no `ctor`"));
        }
        self.currency = Some(e);
        Ok(())
    }

    /// The type's `<T as FieldValue>::NEVER_REQUIRED` (`false` for an amount in a currency).
    pub fn never_required(&self, inner: &Type) -> TokenStream {
        if self.currency.is_some() {
            quote! { false }
        } else {
            quote! { <#inner as ::engine::typed::FieldValue>::NEVER_REQUIRED }
        }
    }

    /// The label expression, or the key for a field without metadata.
    pub fn label_expr(&self) -> TokenStream {
        match &self.label {
            Some(l) => quote! { #l },
            None => {
                let k = &self.key;
                quote! { #k }
            }
        }
    }

    /// The identifier of the field: its key and its label.
    pub fn field_id(&self, inner: &Type) -> TokenStream {
        field_id(&self.key, &self.label_expr(), inner)
    }

    /// `FieldMeta` of the field with its builders (without the required flag and `meta`).
    pub fn base_meta(&self, inner: &Type) -> TokenStream {
        let key = &self.key;
        let label = self.label_expr();
        let base = match (&self.ctor, &self.currency) {
            (_, Some(c)) => quote! {
                ::engine::typed::__private::cur_meta::<#inner>(#key, #label, ::engine::typed::__private::currency_source(#c))
            },
            (None, None) => {
                quote! { <#inner as ::engine::typed::FieldValue>::field_meta(#key, #label) }
            }
            (Some(Expr::Path(p)), None) => match p.path.get_ident() {
                Some(i) => quote! { ::engine::meta::FieldMeta::#i(#key, #label) },
                None => quote! { #p(#key, #label) },
            },
            (Some(Expr::Call(c)), None) => {
                let args = &c.args;
                let func = &c.func;
                match &**func {
                    Expr::Path(p) if p.path.get_ident().is_some() => {
                        let i = p.path.get_ident();
                        quote! { ::engine::meta::FieldMeta::#i(#key, #label, #args) }
                    }
                    _ => quote! { #func(#key, #label, #args) },
                }
            }
            (Some(other), None) => {
                return syn::Error::new_spanned(
                    other,
                    "`ctor` expects a constructor of FieldMeta: `text`, `subconto(F.account, 1)`, `path::to::ctor(args)`",
                )
                .to_compile_error();
            }
        };
        // A `ctor` replaces the metadata of the type, not the kind of its link
        let base = if self.ctor.is_some() && self.currency.is_none() {
            quote! { ::engine::typed::__private::with_link::<#inner>(#base) }
        } else {
            base
        };
        let calls = self.builders.iter().map(Item::builder_call);
        let party = self.party.as_ref().map(|p| {
            let m = p.meta();
            quote! { .party(#m) }
        });
        quote! { #base #(#calls)* #party }
    }

    /// Applies `meta = …` to `f`, then checks that the kind of the metadata is a kind of the
    /// type (`ctor = account` on an `Amount` is an error of `App::build`).
    pub fn meta_fn_call(&self, inner: &Type) -> TokenStream {
        let m = match &self.meta_fn {
            Some(m) => quote! { let f = (#m)(f); },
            None => quote! {},
        };
        let checked = if self.currency.is_some() {
            quote! { ::engine::typed::__private::cur_kinds_checked::<#inner>(f) }
        } else {
            quote! { ::engine::typed::__private::kinds_checked::<#inner>(f) }
        };
        quote! {
            #m
            let f = #checked;
        }
    }
}

/// `FieldId::of_derive(key, || label)`: the label is read when an error names the field; the owner
/// is that of the identifier field it initializes (the structure of `FieldSet`, or `AnyOwner`).
/// Only a derive names an owner (`FieldId::new` has no owner, and the xtask `module-api` reports
/// `of_derive` in the source of a module).
pub fn field_id(key: &str, label: &TokenStream, inner: &Type) -> TokenStream {
    quote! {
        ::engine::typed::FieldId::<#inner, _>::of_derive(#key, || -> &'static str { #label })
    }
}

/// Reads a value field (an expression; `errors` is a `&mut Vec<FieldError>`; an amount in a
/// currency needs `currencies: &Currencies` in scope).
pub fn read_expr(
    presence: Presence,
    row: &TokenStream,
    inner: &Type,
    key: &str,
    label: &TokenStream,
    currency: Option<&Expr>,
) -> TokenStream {
    if let Some(c) = currency {
        let src = quote! { ::engine::typed::__private::currency_source(#c) };
        return match presence {
            Presence::Required => quote! {
                ::engine::typed::__private::read_cur_req::<#inner>(#row, currencies, #key, #label, #src, errors)
            },
            Presence::Optional => quote! {
                ::engine::typed::__private::read_cur_opt::<#inner>(#row, currencies, #key, #label, #src, errors)
            },
            Presence::Default => quote! {
                ::engine::typed::__private::read_cur_default::<#inner>(#row, currencies, #key, #label, #src, errors)
            },
        };
    }
    match presence {
        Presence::Required => quote! {
            ::engine::typed::__private::read_req::<#inner>(#row, #key, #label, errors)
        },
        Presence::Optional => quote! {
            ::engine::typed::__private::read_opt::<#inner>(#row, #key, #label, errors)
        },
        Presence::Default => quote! {
            ::engine::typed::__private::read_default::<#inner>(#row, #key, #label, errors)
        },
    }
}

/// Reads a value field of a draft: every field may be blank.
pub fn read_draft_expr(
    row: &TokenStream,
    inner: &Type,
    key: &str,
    label: &TokenStream,
    currency: Option<&Expr>,
) -> TokenStream {
    read_expr(Presence::Optional, row, inner, key, label, currency)
}

/// Writes a value field (a statement; `value` is a reference to the value).
pub fn write_stmt(
    presence: Presence,
    row: &TokenStream,
    inner: &Type,
    key: &str,
    value: &TokenStream,
    currency: bool,
    explicit: bool,
) -> TokenStream {
    if explicit && !currency {
        return match presence {
            Presence::Optional => quote! {
                ::engine::typed::__private::write_explicit_opt::<#inner>(#row, #key, #value);
            },
            Presence::Required | Presence::Default => quote! {
                ::engine::typed::__private::write_explicit::<#inner>(#row, #key, #value);
            },
        };
    }
    if currency {
        // The number only: the currency is another field.
        return match presence {
            Presence::Required => quote! {
                ::engine::typed::__private::write_cur_req::<#inner>(#row, #key, #value);
            },
            Presence::Optional => quote! {
                ::engine::typed::__private::write_cur_opt::<#inner>(#row, #key, #value);
            },
            Presence::Default => quote! {
                ::engine::typed::__private::write_cur_default::<#inner>(#row, #key, #value);
            },
        };
    }
    match presence {
        Presence::Required => quote! {
            ::engine::typed::__private::write_req::<#inner>(#row, #key, #value);
        },
        Presence::Optional => quote! {
            ::engine::typed::__private::write_opt::<#inner>(#row, #key, #value);
        },
        Presence::Default => quote! {
            ::engine::typed::__private::write_default::<#inner>(#row, #key, #value);
        },
    }
}

// Parsed once per field of a derive: the size does not matter.
#[expect(
    clippy::large_enum_variant,
    reason = "a parsed attribute lives for one expansion; boxing it buys nothing"
)]
enum Shape {
    Value {
        inner: Type,
        presence: Presence,
        opts: ValueOpts,
    },
    Flatten,
    Op {
        opts: ValueOpts,
        fields_after: Option<Ident>,
    },
}

struct Field {
    ident: Ident,
    ty: Type,
    shape: Shape,
}

fn parse_field(f: &syn::Field, mode: Mode) -> syn::Result<Field> {
    let ident = f
        .ident
        .clone()
        .ok_or_else(|| err(f.span(), "named fields expected"))?;
    let mut rest = Vec::new();
    let mut opts = value_opts(
        &ident,
        attr::items(&f.attrs, "field")?,
        &mut rest,
        Place::Struct,
    )?;
    // `party` of a field of a structure is its option; the other options of a variant are not
    opts.party = party::of(&opts.variant_opts)?;
    if let Some(i) = opts.variant_opts.iter().find(|i| i.name() != "party") {
        return Err(err(
            i.name().span(),
            format!("`{}` is an option of a field of an operation", i.name()),
        ));
    }
    opts.variant_opts.clear();
    if let Some(p) = &opts.party {
        if mode != Mode::Doc {
            return Err(err(
                p.span,
                "`party` is a field of a document: a header or a table row (`DocFields`)",
            ));
        }
        // A field with a role takes the role's label by default.
        if opts.label.is_none() {
            opts.label = p.label();
        }
    }
    let flatten = rest.iter().any(|i| i.name() == "flatten");
    let op = rest.iter().any(|i| i.name() == "op");
    let fields_after = match rest.iter().find(|i| i.name() == "fields_after") {
        Some(i) => attr::idents(i)?.into_iter().next(),
        None => None,
    };
    if fields_after.is_some() && !op {
        return Err(err(
            ident.span(),
            "`fields_after` is an option of `#[field(op)]`",
        ));
    }
    let shape = if flatten {
        if op
            || opts.party.is_some()
            || opts.label.is_some()
            || !opts.builders.is_empty()
            || opts.renamed
            || opts.ctor.is_some()
            || opts.meta_fn.is_some()
            || opts.default
            || opts.no_meta
            || opts.class.is_some()
        {
            return Err(err(
                ident.span(),
                "a `flatten` field takes no other options (its class is that of the fields of its structure)",
            ));
        }
        Shape::Flatten
    } else if op {
        if option_inner(&f.ty).is_some() {
            return Err(err(
                f.ty.span(),
                "the operation is required: use the enum, not `Option`",
            ));
        }
        if opts.label.is_none() {
            return Err(err(
                ident.span(),
                "the operation field needs `label = \"…\"`",
            ));
        }
        if opts.ctor.is_some() || opts.default || opts.no_meta || opts.party.is_some() {
            return Err(err(
                ident.span(),
                "the operation field takes `label`, `rename`, `meta` and the builders of `FieldMeta`",
            ));
        }
        Shape::Op { opts, fields_after }
    } else {
        let (inner, presence) = match option_inner(&f.ty) {
            Some(t) => (t.clone(), Presence::Optional),
            None if opts.default => (f.ty.clone(), Presence::Default),
            None => (f.ty.clone(), Presence::Required),
        };
        if opts.default && presence == Presence::Optional {
            return Err(err(
                ident.span(),
                "`default` is for a field that is not an `Option`",
            ));
        }
        if opts.label.is_none() && !opts.no_meta {
            return Err(err(
                ident.span(),
                "a field needs `label = \"…\"` (or `no_meta`, or `party(role = …)`: the label of the role)",
            ));
        }
        if opts.party.is_some() && opts.no_meta {
            return Err(err(
                ident.span(),
                "a party is a field of the form: no `no_meta`",
            ));
        }
        opts.settle_currency(&inner, f.ty.span(), "field")?;
        Shape::Value {
            inner,
            presence,
            opts,
        }
    };
    Ok(Field {
        ident,
        ty: f.ty.clone(),
        shape,
    })
}

/// Two fields of the structure with one JSON key.
fn check_keys(fields: &[Field]) -> syn::Result<()> {
    let mut seen: Vec<(String, &Ident)> = Vec::new();
    for f in fields {
        let key = match &f.shape {
            Shape::Value { opts, .. } | Shape::Op { opts, .. } => &opts.key,
            Shape::Flatten => continue,
        };
        for k in std::iter::once(key) {
            if let Some((_, other)) = seen.iter().find(|(s, _)| s == k) {
                return Err(err(
                    f.ident.span(),
                    format!(
                        "the key «{k}» is also the key (or an old name) of the field `{other}`: one key — one field"
                    ),
                ));
            }
            seen.push((k.clone(), &f.ident));
        }
    }
    Ok(())
}

pub fn derive(input: &DeriveInput, mode: Mode) -> syn::Result<TokenStream> {
    if !input.generics.params.is_empty() {
        return Err(err(
            input.generics.span(),
            "a field set has no generic parameters",
        ));
    }
    let Data::Struct(data) = &input.data else {
        return Err(err(
            input.ident.span(),
            "a field set is a struct with named fields",
        ));
    };
    let Fields::Named(named) = &data.fields else {
        return Err(err(
            input.ident.span(),
            "a field set is a struct with named fields",
        ));
    };
    let fields: Vec<Field> = named
        .named
        .iter()
        .map(|f| parse_field(f, mode))
        .collect::<syn::Result<_>>()?;
    check_keys(&fields)?;
    let classified = classified(input)?;
    let classes = classes(&fields, classified, &input.ident)?;

    // The field the variants of each operation follow.
    let mut after: Vec<(Ident, TokenStream)> = Vec::new();
    for f in &fields {
        if let Shape::Op {
            fields_after: Some(a),
            opts,
            ..
        } = &f.shape
        {
            let target = fields.iter().find(|g| &g.ident == a);
            match target.map(|g| &g.shape) {
                Some(Shape::Value { .. }) => {}
                _ => {
                    return Err(err(
                        a.span(),
                        format!("`fields_after`: `{a}` is not a value field of this structure"),
                    ));
                }
            }
            let ty = &f.ty;
            let key = &opts.key;
            after.push((
                a.clone(),
                quote! { out.extend(<#ty as ::engine::typed::Operation>::variant_metas(#key)); },
            ));
        }
    }

    let name = &input.ident;
    let vis = &input.vis;
    let ids = format_ident!("{}Fields", name);
    let draft = format_ident!("{}Draft", name);
    let row = quote! { row };

    let mut id_fields = Vec::new();
    let mut id_inits = Vec::new();
    // The typed keys of the fields `#[field(key)]` (`Self::K`)
    let mut key_fields = Vec::new();
    let mut key_inits = Vec::new();
    let mut draft_fields = Vec::new();
    let mut metas = Vec::new();
    let mut keys = Vec::new();
    let mut reads = Vec::new();
    let mut builds = Vec::new();
    let mut draft_reads = Vec::new();
    let mut writes = Vec::new();
    let mut totals = Vec::new();
    // Collects the links to documents of every field, `no_meta` ones too, and the bare references.
    let mut links = Vec::new();
    let mut bare = Vec::new();

    for f in &fields {
        let ident = &f.ident;
        let ty = &f.ty;
        match &f.shape {
            Shape::Value {
                inner,
                presence,
                opts,
            } => {
                let key = &opts.key;
                let label = opts.label_expr();
                // An amount in a currency is no `FieldValue` (`InCurrency`) and no link.
                if opts.currency.is_none() {
                    links.push(quote! {
                        if let ::core::option::Option::Some(s) = <#inner as ::engine::typed::FieldValue>::link() {
                            out.push(::engine::links::LinkDecl::header(#key, s));
                        }
                    });
                    bare.push(
                        quote! { (<#inner as ::engine::typed::FieldValue>::BARE_DOC_REF as usize) },
                    );
                }
                id_fields.push(quote! { pub #ident: ::engine::typed::FieldId<#inner, #name> });
                let id = opts.field_id(inner);
                if opts.indexed {
                    if !matches!(mode, Mode::Doc | Mode::Catalog) {
                        return Err(err(
                            ident.span(),
                            "a key of search is a field of a document or of a catalog card",
                        ));
                    }
                    if opts.no_meta {
                        return Err(err(
                            ident.span(),
                            "a key of search needs the metadata of its field: `key` and `no_meta` exclude each other",
                        ));
                    }
                    key_fields.push(quote! { pub #ident: ::engine::typed::Key<#inner, #name> });
                    key_inits.push(quote! { #ident: ::engine::typed::Key::of_derive(#id) });
                }
                id_inits.push(quote! { #ident: #id });
                draft_fields.push(quote! { pub #ident: ::core::option::Option<#inner> });
                if !opts.no_meta {
                    let base = opts.base_meta(inner);
                    let base = if opts.indexed {
                        quote! { #base.key() }
                    } else {
                        base
                    };
                    let never = opts.never_required(inner);
                    let required = if *presence == Presence::Required {
                        quote! {
                            let f = if #never { f } else { f.required() };
                        }
                    } else {
                        quote! {}
                    };
                    let meta_fn = opts.meta_fn_call(inner);
                    // The type of a field that goes into the XML must have the format of the tag.
                    let xml = match &opts.xml_tag {
                        Some(tag) => quote! {
                            let f = f.xml_tag(
                                #tag,
                                <#inner as ::engine::typed::XmlCode>::XSD_TYPE,
                                <#inner as ::engine::typed::XmlCode>::problem,
                            );
                        },
                        None => quote! {},
                    };
                    metas.push(quote! {
                        {
                            let f = #base;
                            #xml
                            #required
                            #meta_fn
                            out.push(f);
                        }
                    });
                    if mode == Mode::Totals {
                        totals.push(quote! {
                            out.push(::engine::meta::TotalMeta { key: #key.to_string(), label: (#label).to_string() });
                        });
                    }
                }
                for (a, extend) in &after {
                    if a == ident {
                        metas.push(extend.clone());
                    }
                }
                keys.push(quote! { out.push(#key); });
                let cur = opts.currency.as_ref();
                let read = read_expr(*presence, &row, inner, key, &label, cur);
                reads.push(quote! { let #ident = #read; });
                builds.push(match presence {
                    Presence::Required => quote! { #ident: #ident? },
                    _ => quote! { #ident },
                });
                let dread = read_draft_expr(&row, inner, key, &label, cur);
                draft_reads.push(quote! { #ident: #dread });
                writes.push(write_stmt(
                    *presence,
                    &row,
                    inner,
                    key,
                    &quote! { &self.#ident },
                    cur.is_some(),
                    opts.explicit,
                ));
            }
            Shape::Flatten => {
                links.push(quote! { <#ty as ::engine::typed::FieldSet>::links(out); });
                bare.push(quote! { <#ty as ::engine::typed::FieldSet>::BARE_DOC_REFS });
                id_fields.push(quote! { pub #ident: <#ty as ::engine::typed::FieldSet>::Ids });
                id_inits.push(quote! { #ident: <#ty as ::engine::typed::FieldSet>::F });
                draft_fields.push(quote! { pub #ident: <#ty as ::engine::typed::FieldSet>::Draft });
                metas.push(
                    quote! { out.extend(<#ty as ::engine::typed::FieldSet>::field_metas()); },
                );
                if mode == Mode::Totals {
                    totals.push(
                        quote! { out.extend(<#ty as ::engine::typed::Totals>::total_metas()); },
                    );
                }
                keys.push(quote! { <#ty as ::engine::typed::FieldSet>::keys(out); });
                reads.push(quote! {
                    let #ident = <#ty as ::engine::typed::FieldSet>::read_from_in(row, currencies, errors);
                });
                builds.push(quote! { #ident: #ident? });
                draft_reads.push(quote! {
                    #ident: <#ty as ::engine::typed::FieldSet>::read_draft_from_in(row, currencies, errors)
                });
                writes.push(quote! { ::engine::typed::FieldSet::write(&self.#ident, row); });
            }
            Shape::Op { opts, fields_after } => {
                let key = &opts.key;
                let label = opts.label_expr();
                links.push(quote! { <#ty as ::engine::typed::Operation>::variant_links(out); });
                bare.push(quote! { <#ty as ::engine::typed::Operation>::BARE_DOC_REFS });
                let kind_ty = quote! { <#ty as ::engine::typed::Operation>::Kind };
                id_fields.push(quote! { pub #ident: ::engine::typed::FieldId<#kind_ty, #name> });
                id_inits.push(quote! {
                    #ident: ::engine::typed::FieldId::<#kind_ty, #name>::of_derive(#key, || -> &'static str { #label })
                });
                // As a search key, the kind of the operation is its code.
                if opts.indexed {
                    key_fields.push(quote! { pub #ident: ::engine::typed::Key<#kind_ty, #name> });
                    key_inits.push(quote! {
                        #ident: ::engine::typed::Key::of_derive(::engine::typed::FieldId::<#kind_ty, #name>::of_derive(#key, || -> &'static str { #label }))
                    });
                }
                let indexed = if opts.indexed {
                    quote! { .key() }
                } else {
                    quote! {}
                };
                draft_fields.push(quote! {
                    pub #ident: ::core::option::Option<<#ty as ::engine::typed::Operation>::Draft>
                });
                let calls = opts.builders.iter().map(Item::builder_call);
                let meta_fn = match &opts.meta_fn {
                    Some(m) => quote! { let f = (#m)(f); },
                    None => quote! {},
                };
                metas.push(quote! {
                    {
                        let f = ::engine::typed::__private::operation_meta::<#ty>(#key, #label) #(#calls)* #indexed .required();
                        #meta_fn
                        out.push(f);
                    }
                });
                if fields_after.is_none() {
                    metas.push(
                        quote! { out.extend(<#ty as ::engine::typed::Operation>::variant_metas(#key)); },
                    );
                }
                keys.push(quote! {
                    out.push(#key);
                    <#ty as ::engine::typed::Operation>::variant_keys(out);
                });
                reads.push(quote! {
                    let #ident = <#ty as ::engine::typed::Operation>::read_op_in(row, #key, #label, currencies, errors);
                });
                builds.push(quote! { #ident: #ident? });
                draft_reads.push(quote! {
                    #ident: <#ty as ::engine::typed::Operation>::read_op_draft_in(row, #key, #label, currencies, errors)
                });
                writes.push(
                    quote! { ::engine::typed::Operation::write_op(&self.#ident, row, #key); },
                );
            }
        }
    }

    let mode_impl = match mode {
        Mode::Doc => quote! {},
        Mode::Catalog => quote! { impl ::engine::typed::CatalogData for #name {} },
        Mode::Params => quote! { impl ::engine::typed::ReportParams for #name {} },
        Mode::Totals => quote! {
            impl ::engine::typed::Totals for #name {
                fn total_metas() -> ::std::vec::Vec<::engine::meta::TotalMeta> {
                    let mut out = ::std::vec::Vec::new();
                    #(#totals)*
                    out
                }
            }
        },
    };
    let doc_ids = format!("The identifiers of the fields of [`{name}`] (`{name}::F.<field>`).");
    let keys_struct = if key_fields.is_empty() {
        quote! {}
    } else {
        let keys_ident = format_ident!("{}Keys", name);
        let doc_keys = format!(
            "The keys of search of [`{name}`] (`{name}::K.<field>`): only the fields `#[field(key)]`."
        );
        quote! {
            #[doc = #doc_keys]
            #[derive(Clone, Copy, Debug)]
            #[allow(dead_code)]
            #vis struct #keys_ident { #(#key_fields,)* }

            #[allow(dead_code)]
            impl #name {
                /// The search keys, `Self::K.<field>`: a filter by the field reads its index.
                pub const K: #keys_ident = #keys_ident { #(#key_inits,)* };
            }
        }
    };
    let doc_draft = format!(
        "[`{name}`] as a draft holds it: every field may be blank (the form, `fieldStates`, the recalculation, «на підставі»)."
    );

    Ok(quote! {
        #[doc = #doc_ids]
        #[derive(Clone, Copy, Debug)]
        #[allow(dead_code)]
        #vis struct #ids { #(#id_fields,)* }

        #keys_struct

        #[doc = #doc_draft]
        #[derive(Clone, Debug, Default, PartialEq)]
        #[allow(dead_code)]
        #vis struct #draft { #(#draft_fields,)* }

        #[allow(dead_code)]
        impl #name {
            /// The identifiers of the fields: `Self::F.<field>` names the JSON key.
            pub const F: #ids = #ids { #(#id_inits,)* };
        }

        impl ::engine::typed::FieldSet for #name {
            type Ids = #ids;
            type Draft = #draft;
            const F: #ids = #name::F;

            fn field_metas() -> ::std::vec::Vec<::engine::meta::FieldMeta> {
                let mut out: ::std::vec::Vec<::engine::meta::FieldMeta> = ::std::vec::Vec::new();
                #(#metas)*
                out
            }

            fn keys(out: &mut ::std::vec::Vec<&'static str>) {
                #(#keys)*
            }

            fn read_from(
                row: &::engine::fields::Row,
                errors: &mut ::std::vec::Vec<::engine::error::FieldError>,
            ) -> ::core::option::Option<Self> {
                <Self as ::engine::typed::FieldSet>::read_from_in(row, &::engine::typed::Currencies::none(), errors)
            }

            #[allow(unused_variables)]
            fn read_from_in(
                row: &::engine::fields::Row,
                currencies: &::engine::typed::Currencies<'_>,
                errors: &mut ::std::vec::Vec<::engine::error::FieldError>,
            ) -> ::core::option::Option<Self> {
                #(#reads)*
                ::core::option::Option::Some(#name { #(#builds,)* })
            }

            fn read_draft_from(
                row: &::engine::fields::Row,
                errors: &mut ::std::vec::Vec<::engine::error::FieldError>,
            ) -> #draft {
                <Self as ::engine::typed::FieldSet>::read_draft_from_in(row, &::engine::typed::Currencies::none(), errors)
            }

            #[allow(unused_variables)]
            fn read_draft_from_in(
                row: &::engine::fields::Row,
                currencies: &::engine::typed::Currencies<'_>,
                errors: &mut ::std::vec::Vec<::engine::error::FieldError>,
            ) -> #draft {
                #draft { #(#draft_reads,)* }
            }

            #[allow(unused_variables)]
            fn write(&self, row: &mut ::engine::fields::Row) {
                #(#writes)*
            }

            const BARE_DOC_REFS: usize = 0 #(+ #bare)*;

            #[allow(unused_variables)]
            fn links(out: &mut ::std::vec::Vec<::engine::links::LinkDecl>) {
                #(#links)*
            }

            #classes
        }

        #mode_impl
    })
}

/// Whether the structure has `#[fields(classified)]`: every field declares its class.
fn classified(input: &DeriveInput) -> syn::Result<bool> {
    let mut out = false;
    for item in attr::items(&input.attrs, "fields")? {
        match &item {
            Item::Flag(i) if i == "classified" => out = true,
            other => {
                return Err(err(
                    other.name().span(),
                    "`#[fields(classified)]`: every field declares its class (closing_input | posting_input | protected | technical)",
                ));
            }
        }
    }
    Ok(out)
}

/// `CLASSIFIED` and `field_classes` of a structure with `#[fields(classified)]`. A value field
/// without a class, an operation, or a `flatten` block whose structure is not classified is a
/// compile error, and so is a class on a structure without the attribute.
fn classes(fields: &[Field], classified: bool, name: &Ident) -> syn::Result<TokenStream> {
    if !classified {
        for f in fields {
            if let Shape::Value { opts, .. } | Shape::Op { opts, .. } = &f.shape
                && let Some((i, _)) = &opts.class
            {
                return Err(err(
                    i.span(),
                    format!(
                        "a class of a field needs `#[fields(classified)]` on `{name}`: then every field declares one"
                    ),
                ));
            }
        }
        return Ok(quote! {});
    }
    let mut pushes = Vec::new();
    for f in fields {
        match &f.shape {
            Shape::Value { opts, .. } => {
                let Some((_, code)) = &opts.class else {
                    return Err(err(
                        f.ident.span(),
                        format!(
                            "the field `{}` of `{name}` has no class: `#[field(…, closing_input | posting_input | protected | technical)]` — does the closing read it, or a posting?",
                            f.ident
                        ),
                    ));
                };
                let key = &opts.key;
                let class = match *code {
                    "closing_input" => quote! { ::engine::typed::DataClass::ClosingInput },
                    "posting_input" => quote! { ::engine::typed::DataClass::PostingInput },
                    "protected" => quote! { ::engine::typed::DataClass::Protected },
                    _ => quote! { ::engine::typed::DataClass::Technical },
                };
                pushes.push(quote! { out.push((#key, #class)); });
            }
            Shape::Flatten => {
                let ty = &f.ty;
                pushes.push(quote! {
                    const { ::core::assert!(<#ty as ::engine::typed::FieldSet>::CLASSIFIED, "a `flatten` block of a classified structure is classified: `#[fields(classified)]`") };
                    <#ty as ::engine::typed::FieldSet>::field_classes(out);
                });
            }
            Shape::Op { .. } => {
                return Err(err(
                    f.ident.span(),
                    "a classified structure has no operation",
                ));
            }
        }
    }
    Ok(quote! {
        const CLASSIFIED: bool = true;

        fn field_classes(out: &mut ::std::vec::Vec<(&'static str, ::engine::typed::DataClass)>) {
            #(#pushes)*
        }
    })
}
