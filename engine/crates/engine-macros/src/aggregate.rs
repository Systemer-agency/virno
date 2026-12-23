//! `Aggregate`: a structure whose fields are the columns of a fold of the books. It is **the one
//! declaration** of the fold: the table (`table!` with the columns and the primary key of the
//! fields) and the member of its family (`GlTotalsBy` / `RegTotalsBy` of
//! `engine::platform::ledger::totals`), from which the generic code of the family derives both the
//! deltas of the seal and the SQL of the rebuild. No SQL and no `fold()` is written by hand next to
//! it.
//!
//! ```ignore
//! #[derive(Aggregate)]
//! #[aggregate(const GL_TOTALS = table! { tier: Derived, owner: core, entity: gl_totals, writer: Derived }, books = gl)]
//! pub struct GlTotalsRow {
//!     #[key] pub org_id: String,
//!     #[key] pub account: String,
//!     #[key] pub period: String,
//!     #[fold(sum)] pub dr_amount: i64,
//!     #[fold(sum)] pub cr_amount: i64,
//!     #[fold(sum)] pub dr_qty: i64,
//!     #[fold(sum)] pub cr_qty: i64,
//! }
//! ```
//!
//! * `const NAME = table! { tier: Derived, owner: …, entity: …, writer: … }`: the table constant
//!   that the derive generates (the static checks read the table declaration here, as for any
//!   `table!`); the tier is `Derived`.
//! * `books = gl`: a fold of the general ledger entries. The key is `org_id`, `account`, the
//!   analytics parts `sub1`, `sub2`, `sub3`, `currency`, `corr`, `carrier` (the cost object),
//!   `dims` (the set of dimensions; a member keyed by `carrier` or `dims` keeps only the sides of
//!   the analytics R), then `period` (the month: the turnovers by month) and the parts read by a
//!   range of months; without `period`, it is the balance. The values are the family's: by month
//!   `dr_amount, cr_amount, dr_qty, cr_qty` (and `alloc_dr, alloc_cr`, the internal turnovers of an
//!   allocation, kept apart), for the balance `net_amount, net_qty` (and `net_cur` when the
//!   currency is in the key).
//! * `books = reg`: a fold of the register movements. The key is `register` (for every register;
//!   otherwise `register = <the code>` names one), `org_id`, the dimensions `d<N>`, `sign` (the
//!   sign of the movement), `period`; the values are the resources `r<N>`.
//! * `#[key]`: a key column, a `String` (`i64` for `sign`); `#[fold(sum)]`: a folded value, `i64`
//!   only, a sum of rows of the books, so **a norm, a policy or «today» has no column to go into**
//!   (minimum and maximum are not folded: a delta cannot take them back).

use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::parse::{Parse, ParseStream};
use syn::spanned::Spanned as _;
use syn::{Data, DeriveInput, Expr, Fields, Ident, Token, Type};

/// The books a fold reads.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Books {
    Gl,
    Reg,
}

/// `#[aggregate(const NAME = table! { … }, books = gl|reg [, register = <expr>])]`.
struct Header {
    konst: Ident,
    tier: Ident,
    owner: Ident,
    entity: Ident,
    writer: Option<Ident>,
    books: Books,
    register: Option<Expr>,
}

impl Parse for Header {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        input.parse::<Token![const]>()?;
        let konst: Ident = input.parse()?;
        input.parse::<Token![=]>()?;
        let kw: Ident = input.parse()?;
        if kw != "table" {
            return Err(syn::Error::new(kw.span(), "очікується `table! { … }`"));
        }
        input.parse::<Token![!]>()?;
        let body;
        syn::braced!(body in input);
        let (mut tier, mut owner, mut entity, mut writer) = (None, None, None, None);
        while !body.is_empty() {
            let key: Ident = body.parse()?;
            body.parse::<Token![:]>()?;
            let value: Ident = body.call(syn::ext::IdentExt::parse_any)?;
            match key.to_string().as_str() {
                "tier" => tier = Some(value),
                "owner" => owner = Some(value),
                "entity" => entity = Some(value),
                "writer" => writer = Some(value),
                other => {
                    return Err(syn::Error::new(
                        key.span(),
                        format!(
                            "`{other}`: таблицю згортки оголошують tier, owner, entity, writer — \
                             стовпці й ключ дають поля"
                        ),
                    ));
                }
            }
            if body.peek(Token![,]) {
                body.parse::<Token![,]>()?;
            }
        }
        let span = konst.span();
        let need = |v: Option<Ident>, what: &str| {
            v.ok_or_else(|| syn::Error::new(span, format!("у table! немає `{what}`")))
        };
        let (tier, owner, entity) = (
            need(tier, "tier")?,
            need(owner, "owner")?,
            need(entity, "entity")?,
        );
        if tier != "Derived" {
            return Err(syn::Error::new(
                tier.span(),
                "згортка — похідні дані: tier: Derived",
            ));
        }
        let (mut books, mut register) = (None, None);
        while input.peek(Token![,]) {
            input.parse::<Token![,]>()?;
            if input.is_empty() {
                break;
            }
            let key: Ident = input.parse()?;
            input.parse::<Token![=]>()?;
            match key.to_string().as_str() {
                "books" => {
                    let b: Ident = input.parse()?;
                    books = Some(match b.to_string().as_str() {
                        "gl" => Books::Gl,
                        "reg" => Books::Reg,
                        _ => return Err(syn::Error::new(b.span(), "books = gl | reg")),
                    });
                }
                "register" => register = Some(input.parse::<Expr>()?),
                other => {
                    return Err(syn::Error::new(
                        key.span(),
                        format!("невідомий параметр згортки `{other}`"),
                    ));
                }
            }
        }
        let books = books.ok_or_else(|| syn::Error::new(span, "немає `books = gl | reg`"))?;
        if books == Books::Gl && register.is_some() {
            return Err(syn::Error::new(span, "`register` — лише для books = reg"));
        }
        Ok(Header {
            konst,
            tier,
            owner,
            entity,
            writer,
            books,
            register,
        })
    }
}

/// Whether `ty` is the path `name` (`String`, `i64`).
fn is_type(ty: &Type, name: &str) -> bool {
    matches!(ty, Type::Path(p) if p.qself.is_none() && p.path.is_ident(name))
}

/// A column of the structure.
struct Col {
    name: Ident,
    key: bool,
}

pub fn derive(input: DeriveInput) -> syn::Result<TokenStream> {
    let attr = input
        .attrs
        .iter()
        .find(|a| a.path().is_ident("aggregate"))
        .ok_or_else(|| {
            syn::Error::new_spanned(
                &input.ident,
                "немає #[aggregate(const … = table! { … }, books = …)]",
            )
        })?;
    let header: Header = attr.parse_args()?;
    let Data::Struct(s) = &input.data else {
        return Err(syn::Error::new_spanned(
            &input.ident,
            "Aggregate — лише для структури",
        ));
    };
    let Fields::Named(fields) = &s.fields else {
        return Err(syn::Error::new_spanned(
            &input.ident,
            "Aggregate — поля з іменами",
        ));
    };
    let mut cols: Vec<Col> = Vec::new();
    for f in &fields.named {
        let Some(name) = f.ident.clone() else {
            continue;
        };
        let key = f.attrs.iter().any(|a| a.path().is_ident("key"));
        let fold = f.attrs.iter().find(|a| a.path().is_ident("fold"));
        match (key, fold) {
            (true, None) => {
                let want = if name == "sign" { "i64" } else { "String" };
                if !is_type(&f.ty, want) {
                    return Err(syn::Error::new_spanned(
                        &f.ty,
                        format!("стовпець ключа `{name}` має тип {want}"),
                    ));
                }
            }
            (false, Some(a)) => {
                let how: Ident = a.parse_args()?;
                if how != "sum" {
                    return Err(syn::Error::new_spanned(
                        &how,
                        "згортка лише сумує (#[fold(sum)]): мінімум і максимум дельтою не відкотити",
                    ));
                }
                if !is_type(&f.ty, "i64") {
                    return Err(syn::Error::new_spanned(
                        &f.ty,
                        format!("значення згортки `{name}` — сума рядків книги: i64"),
                    ));
                }
            }
            (true, Some(_)) => {
                return Err(syn::Error::new_spanned(
                    &name,
                    "поле — або #[key], або #[fold(sum)]",
                ));
            }
            (false, None) => {
                return Err(syn::Error::new_spanned(
                    &name,
                    "поле без #[key] чи #[fold(sum)]",
                ));
            }
        }
        if key && cols.iter().any(|c| !c.key) {
            return Err(syn::Error::new_spanned(
                &name,
                "стовпці ключа йдуть перед значеннями",
            ));
        }
        cols.push(Col { name, key });
    }
    let keys: Vec<String> = cols
        .iter()
        .filter(|c| c.key)
        .map(|c| c.name.to_string())
        .collect();
    let values: Vec<String> = cols
        .iter()
        .filter(|c| !c.key)
        .map(|c| c.name.to_string())
        .collect();
    let span = input.ident.span();
    let member = match header.books {
        Books::Gl => gl_member(&keys, &values, span)?,
        Books::Reg => reg_member(&keys, &values, header.register.as_ref(), span)?,
    };

    let columns = cols.iter().map(|c| {
        let n = &c.name;
        if !c.key {
            quote! { #n: BigInt [default(0)] }
        } else if n == "sign" {
            quote! { #n: Integer }
        } else {
            quote! { #n: Text }
        }
    });
    let pk = cols.iter().filter(|c| c.key).map(|c| &c.name);
    let Header {
        konst,
        tier,
        owner,
        entity,
        writer,
        ..
    } = header;
    let writer = writer.map(|w| quote! { writer: #w, });
    let ident = &input.ident;
    let vis = &input.vis;
    let docs = input.attrs.iter().filter(|a| a.path().is_ident("doc"));
    let fold_doc = format!(
        "The fold of [`{konst}`]: the member of its family the derive `Aggregate` generated."
    );
    Ok(quote! {
        #(#docs)*
        #vis const #konst: ::engine::storage::Table = ::engine::storage::table! {
            tier: #tier, owner: #owner, entity: #entity,
            columns: { #(#columns,)* },
            primary_key: [#(#pk),*],
            without_rowid: true,
            #writer
        };

        impl #ident {
            #[doc = #fold_doc]
            pub const FOLD: ::engine::storage::Fold = #member;
        }
    })
}

/// The `GlTotalsBy` member that the columns declare.
fn gl_member(
    keys: &[String],
    values: &[String],
    span: proc_macro2::Span,
) -> syn::Result<TokenStream> {
    let part = |k: &str| match k {
        "sub1" => Some(format_ident!("Sub1")),
        "sub2" => Some(format_ident!("Sub2")),
        "sub3" => Some(format_ident!("Sub3")),
        "currency" => Some(format_ident!("Currency")),
        "corr" => Some(format_ident!("Corr")),
        "carrier" => Some(format_ident!("CostObject")),
        "dims" => Some(format_ident!("Dims")),
        _ => None,
    };
    if keys.len() < 2 || keys[0] != "org_id" || keys[1] != "account" {
        return Err(syn::Error::new(
            span,
            "ключ згортки книги починається з поля організації, далі — поле рахунку",
        ));
    }
    let (mut key, mut tail, mut by_month) = (Vec::new(), Vec::new(), false);
    for k in &keys[2..] {
        if k == "period" {
            if by_month {
                return Err(syn::Error::new(span, "period — один раз"));
            }
            by_month = true;
            continue;
        }
        let Some(p) = part(k) else {
            return Err(syn::Error::new(
                span,
                format!(
                    "`{k}`: частини ключа книги — sub1, sub2, sub3, currency, corr, carrier, dims, period"
                ),
            ));
        };
        if by_month { &mut tail } else { &mut key }.push(p);
    }
    let currency = keys.iter().any(|k| k == "currency");
    // A member by month may fold the internal turnovers of an allocation apart, after the
    // turnovers.
    let allocation = by_month && values.len() == 6;
    let want: Vec<&str> = if allocation {
        vec![
            "dr_amount",
            "cr_amount",
            "dr_qty",
            "cr_qty",
            "alloc_dr",
            "alloc_cr",
        ]
    } else if by_month {
        vec!["dr_amount", "cr_amount", "dr_qty", "cr_qty"]
    } else if currency {
        vec!["net_amount", "net_qty", "net_cur"]
    } else {
        vec!["net_amount", "net_qty"]
    };
    if values != want.as_slice() {
        return Err(syn::Error::new(
            span,
            format!("значення цієї згортки книги — {want:?}, а оголошено {values:?}"),
        ));
    }
    Ok(quote! {
        ::engine::storage::Fold::Gl(::engine::storage::tiers::GlTotalsBy {
            key: &[#(::engine::storage::tiers::KeyPart::#key),*],
            by_month: #by_month,
            tail: &[#(::engine::storage::tiers::KeyPart::#tail),*],
            allocation: #allocation,
        })
    })
}

/// `<letter><N>` → `N` (from 1).
fn numbered(name: &str, letter: char) -> Option<usize> {
    let n: usize = name.strip_prefix(letter)?.parse().ok()?;
    (n >= 1).then_some(n)
}

/// The `RegTotalsBy` member that the columns declare.
fn reg_member(
    keys: &[String],
    values: &[String],
    register: Option<&Expr>,
    span: proc_macro2::Span,
) -> syn::Result<TokenStream> {
    let mut rest = keys;
    let every = rest.first().is_some_and(|k| k == "register");
    if every {
        rest = &rest[1..];
    }
    let register = match (every, register) {
        (true, None) => quote! { None },
        (false, Some(r)) => quote! { Some(#r) },
        (true, Some(r)) => {
            return Err(syn::Error::new(
                r.span(),
                "стовпець register — згортка всіх регістрів, без `register = …`",
            ));
        }
        (false, None) => {
            return Err(syn::Error::new(
                span,
                "згортка одного регістру — `register = <код>`, усіх — стовпець ключа register",
            ));
        }
    };
    if rest.first().map(String::as_str) != Some("org_id") {
        return Err(syn::Error::new(
            span,
            "ключ згортки регістрів — [register,] org_id, d<N>…, [sign], [period]",
        ));
    }
    let mut dims = Vec::new();
    let (mut by_sign, mut by_month) = (false, false);
    for k in &rest[1..] {
        match (k.as_str(), numbered(k, 'd')) {
            (_, Some(n)) if !by_sign && !by_month => dims.push(n),
            ("sign", None) if !by_sign && !by_month => by_sign = true,
            ("period", None) if !by_month => by_month = true,
            _ => {
                return Err(syn::Error::new(
                    span,
                    format!(
                        "`{k}`: ключ згортки регістрів — [register,] org_id, d<N>…, [sign], [period]"
                    ),
                ));
            }
        }
    }
    let mut resources = Vec::new();
    for v in values {
        let Some(n) = numbered(v, 'r') else {
            return Err(syn::Error::new(
                span,
                format!("`{v}`: значення згортки регістрів — ресурси r<N>"),
            ));
        };
        resources.push(n);
    }
    if resources.is_empty() {
        return Err(syn::Error::new(span, "згортка без жодного ресурсу"));
    }
    Ok(quote! {
        ::engine::storage::Fold::Reg(::engine::storage::tiers::RegTotalsBy {
            register: #register,
            dims: &[#(#dims),*],
            by_sign: #by_sign,
            resources: &[#(#resources),*],
            by_month: #by_month,
        })
    })
}
