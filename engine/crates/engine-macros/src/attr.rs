//! The attribute syntax shared by every derive: a comma-separated list of items, each a flag
//! (`read_only`), a value (`label = "Сума"`, `meta = my_fn`) or a call (`fill_from(F.x, "a")`). The
//! items a derive knows are its own options; every other item of `#[field(…)]` is a `FieldMeta`
//! builder method, called on the generated metadata with the same arguments (`hint = "…"` →
//! `.hint("…")`, `read_only` → `.read_only()`), so every builder of the metadata is an attribute
//! and the compiler checks its name and arguments.

use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::parse::{Parse, ParseStream, Parser};
use syn::punctuated::Punctuated;
use syn::{Attribute, Expr, Ident, Token};

/// One item of an attribute list.
#[derive(Clone)]
pub enum Item {
    /// `read_only`
    Flag(Ident),
    /// `label = "Сума"`
    Value(Ident, Expr),
    /// `visible_when(Condition::field_in(F.x, &["A"]))`
    Call(Ident, Punctuated<Expr, Token![,]>),
}

impl Item {
    pub fn name(&self) -> &Ident {
        match self {
            Item::Flag(i) | Item::Value(i, _) | Item::Call(i, _) => i,
        }
    }

    /// The builder call `.name(args)` of the item.
    pub fn builder_call(&self) -> TokenStream {
        match self {
            Item::Flag(i) => quote! { .#i() },
            Item::Value(i, e) => quote! { .#i(#e) },
            Item::Call(i, args) => quote! { .#i(#args) },
        }
    }
}

impl Parse for Item {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let name: Ident = input.call(syn::ext::IdentExt::parse_any)?;
        if input.peek(Token![=]) {
            input.parse::<Token![=]>()?;
            let e: Expr = input.parse()?;
            Ok(Item::Value(name, e))
        } else if input.peek(syn::token::Paren) {
            let content;
            syn::parenthesized!(content in input);
            let args = Punctuated::<Expr, Token![,]>::parse_terminated(&content)?;
            Ok(Item::Call(name, args))
        } else {
            Ok(Item::Flag(name))
        }
    }
}

/// The items of every attribute `#[<name>(…)]` among `attrs`, in their order.
pub fn items(attrs: &[Attribute], name: &str) -> syn::Result<Vec<Item>> {
    let mut out = Vec::new();
    for a in attrs.iter().filter(|a| a.path().is_ident(name)) {
        let parser = Punctuated::<Item, Token![,]>::parse_terminated;
        let list = a.parse_args_with(parser)?;
        out.extend(list);
    }
    Ok(out)
}

/// Whether any attribute `#[<name>…]` is present.
pub fn has(attrs: &[Attribute], name: &str) -> bool {
    attrs.iter().any(|a| a.path().is_ident(name))
}

/// The string literal of a value item (`rename = "x"`).
pub fn lit_str(item: &Item) -> syn::Result<String> {
    match item {
        Item::Value(
            _,
            Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(s),
                ..
            }),
        ) => Ok(s.value()),
        other => Err(syn::Error::new(
            other.name().span(),
            format!("`{}` expects a string literal", other.name()),
        )),
    }
}

/// The identifiers of a call item (`order(a, b, c)`) or of a value item (`fields_after = a`).
pub fn idents(item: &Item) -> syn::Result<Vec<Ident>> {
    let exprs: Vec<&Expr> = match item {
        Item::Call(_, args) => args.iter().collect(),
        Item::Value(_, e) => vec![e],
        Item::Flag(i) => {
            return Err(syn::Error::new(
                i.span(),
                format!("`{i}` expects identifiers"),
            ));
        }
    };
    exprs
        .into_iter()
        .map(|e| match e {
            Expr::Path(p) => p
                .path
                .get_ident()
                .cloned()
                .ok_or_else(|| syn::Error::new_spanned(p, "expected an identifier")),
            other => Err(syn::Error::new_spanned(other, "expected an identifier")),
        })
        .collect()
}

/// An error at the call site.
pub fn err(span: Span, msg: impl std::fmt::Display) -> syn::Error {
    syn::Error::new(span, msg)
}

/// Parses `#[name(…)]` items from raw tokens (tests of the parser).
#[expect(
    dead_code,
    reason = "a parser entry point kept for the tests of the parser"
)]
pub fn parse_items(tokens: TokenStream) -> syn::Result<Vec<Item>> {
    let parser = Punctuated::<Item, Token![,]>::parse_terminated;
    Ok(parser.parse2(tokens)?.into_iter().collect())
}
