//! The step of `engine::input!` before `livr::schema!`: a field `{"one_of": Enum}` takes the codes
//! of the enum instead of a list written out again.
//!
//! `livr::schema!` knows the values of `one_of` only as literals, so every object
//! `{"one_of": <path>}` of the schema becomes the rule `"code_of_<list>"`, declared for the macro
//! as `#[rule(code_of_<list> = ::engine::usecase::code_of::<path>, output =
//! ::engine::usecase::OneOf<path>)]`: the built-in `one_of` of `<path as CodeEnum>::CODES`, whose
//! output is the value of the enum. The schema type gets `__LIVR_CODES` (the rule and the codes of
//! each list), which `input!` passes to `Objects::CODES`, so the published schema says
//! `{"one_of": [<codes>]}` again (`rpc_kit::with_codes`).
//!
//! The name of the rule is `code_of_` and the last segment of the path in snake_case (`DocStatus` →
//! `code_of_doc_status`); two paths with the same last segment get a number.

use proc_macro2::{Delimiter, Group, Literal, TokenStream, TokenTree};
use quote::{format_ident, quote};
use syn::parse::{Parse, ParseStream};
use syn::{Attribute, Ident, Token, Visibility};

/// The input of `__input_schema!`: what `livr::schema!` takes.
pub struct SchemaInput {
    attrs: Vec<Attribute>,
    vis: Visibility,
    name: Ident,
    body: Group,
}

impl Parse for SchemaInput {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let attrs = input.call(Attribute::parse_outer)?;
        let vis: Visibility = input.parse()?;
        input.parse::<Token![struct]>()?;
        let name: Ident = input.parse()?;
        let body: Group = input.parse()?;
        if body.delimiter() != Delimiter::Brace {
            return Err(syn::Error::new(
                body.span(),
                "the fields of the schema in `{ … }`",
            ));
        }
        if !input.is_empty() {
            return Err(input.error("unexpected tokens after the schema"));
        }
        Ok(SchemaInput {
            attrs,
            vis,
            name,
            body,
        })
    }
}

/// A list of codes the schema names: its path and the name of its rule.
struct List {
    path: syn::Path,
    key: String,
    rule: String,
}

pub fn expand(input: SchemaInput) -> syn::Result<TokenStream> {
    let SchemaInput {
        attrs,
        vis,
        name,
        body,
    } = input;
    let mut lists: Vec<List> = Vec::new();
    let fields = rewrite(body.stream(), &mut lists)?;
    let rules = lists.iter().map(|l| {
        let rule = format_ident!("{}", l.rule);
        let path = &l.path;
        quote! {
            #[rule(#rule = ::engine::usecase::code_of::<#path>, output = ::engine::usecase::OneOf<#path>)]
        }
    });
    let codes = lists.iter().map(|l| {
        let rule = &l.rule;
        let path = &l.path;
        quote! {
            ::engine::usecase::CodeRule::new(#rule, <#path as ::engine::codes::CodeEnum>::CODES)
        }
    });
    Ok(quote! {
        ::livr::schema! {
            #(#rules)*
            #(#attrs)*
            #vis struct #name { #fields }
        }

        impl #name {
            /// The rules for the code lists of the schema, with their codes.
            #[doc(hidden)]
            pub const __LIVR_CODES: &'static [::engine::usecase::CodeRule] = &[#(#codes),*];
        }
    })
}

/// The tokens with every `{"one_of": <path>}` replaced by the string of its rule.
fn rewrite(tokens: TokenStream, lists: &mut Vec<List>) -> syn::Result<TokenStream> {
    let mut out = TokenStream::new();
    for tt in tokens {
        match tt {
            TokenTree::Group(g) if g.delimiter() == Delimiter::Brace => {
                if let Some(path) = list_path(&g)? {
                    let rule = rule_of(path, lists);
                    let mut lit = Literal::string(&rule);
                    lit.set_span(g.span());
                    out.extend([TokenTree::Literal(lit)]);
                } else {
                    let mut inner = Group::new(g.delimiter(), rewrite(g.stream(), lists)?);
                    inner.set_span(g.span());
                    out.extend([TokenTree::Group(inner)]);
                }
            }
            TokenTree::Group(g) => {
                let mut inner = Group::new(g.delimiter(), rewrite(g.stream(), lists)?);
                inner.set_span(g.span());
                out.extend([TokenTree::Group(inner)]);
            }
            other => out.extend([other]),
        }
    }
    Ok(out)
}

/// The path of `{"one_of": <path>}` (the key a string or an identifier); `None` for any other
/// object, `one_of` of a literal list included (the lint `literal-codes` judges that one).
fn list_path(g: &Group) -> syn::Result<Option<syn::Path>> {
    let toks: Vec<TokenTree> = g.stream().into_iter().collect();
    let is_key = match toks.first() {
        Some(TokenTree::Literal(l)) => l.to_string() == "\"one_of\"",
        Some(TokenTree::Ident(i)) => i == "one_of",
        _ => false,
    };
    let colon = matches!(toks.get(1), Some(TokenTree::Punct(p)) if p.as_char() == ':');
    if !is_key || !colon {
        return Ok(None);
    }
    let rest: TokenStream = toks[2..].iter().cloned().collect();
    // A path starts with an identifier or `::`; a list, a string, a number is a literal value.
    match toks.get(2) {
        Some(TokenTree::Ident(_)) => {}
        Some(TokenTree::Punct(p)) if p.as_char() == ':' => {}
        _ => return Ok(None),
    }
    syn::parse2::<syn::Path>(rest).map(Some).map_err(|e| {
        syn::Error::new(
            e.span(),
            "`{\"one_of\": Enum}`: the path of a list of codes",
        )
    })
}

/// The rule for the list `path`: the same rule for the same path, a new one for another.
fn rule_of(path: syn::Path, lists: &mut Vec<List>) -> String {
    let key = quote!(#path).to_string();
    if let Some(l) = lists.iter().find(|l| l.key == key) {
        return l.rule.clone();
    }
    let last = path
        .segments
        .last()
        .map(|s| s.ident.to_string())
        .unwrap_or_default();
    let base = format!("code_of_{}", snake(&last));
    let mut rule = base.clone();
    let mut n = 2;
    while lists.iter().any(|l| l.rule == rule) {
        rule = format!("{base}_{n}");
        n += 1;
    }
    lists.push(List {
        path,
        key,
        rule: rule.clone(),
    });
    rule
}

/// `DocStatus` → `doc_status`, `VatRate20` → `vat_rate20`.
fn snake(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}
