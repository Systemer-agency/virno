//! `#[field(party(role = …, settles | extra))]`: the field is a party of the document.
//!
//! * `role = BUYER`: a role of the kernel (`engine::meta::PartyRole::BUYER`); `role = path::X`: a
//!   role a module declares (`pub const X: PartyRole = PartyRole::new(…)`);
//! * `settles`: the deal party (the one the settlements are with); `extra`: an additional party;
//!   neither: the main person of the document (`employee`);
//! * on a field of a structure the role holds for the document; on a field of an operation it is
//!   the role in that operation (`roleByOperation`), and each declaration of a field shared by
//!   several operations may give its own (an option of a variant, `rules::VARIANT_OPTIONS`); the
//!   flags are the same in every declaration;
//! * `by = Self::F.<field>, roles = path::to::fn`: on a field of a structure, the role follows the
//!   value of an enumeration field of the header (`engine::meta::PartyMeta::by_value`: `fn` is
//!   `fn(Option<E>) -> Option<PartyRole>`, an exhaustive `match` of the module; for example, the
//!   role of a tax invoice's recipient by its `reasonType`); there is no `role` then, and the field
//!   gives its `label`;
//! * `via = Self::F.<reference>` with `by = Other::F.<field>`: the value comes from a header field
//!   of the document that the header reference names (`engine::meta::PartyMeta::via`: the recipient
//!   of «Розрахунок коригування» by the `reasonType` of the tax invoice it adjusts);
//! * a field with a role may omit `label`: it takes the role's label. An existing label is kept
//!   (metadata labels do not change with the roles).

use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::{Expr, ExprAssign};

use crate::attr::{Item, err};

/// A parsed `party(…)`.
#[derive(Clone)]
pub struct PartyOpt {
    /// The expression of the role (`::engine::meta::PartyRole::BUYER`, `crate::roles::X`).
    pub role: Option<TokenStream>,
    /// `by = Self::F.<field>, roles = fn`: the role by the value of a field of the header.
    pub by: Option<(Expr, Expr)>,
    /// `via = Self::F.<reference>`: the field of `by` is of the document the reference names.
    pub via: Option<Expr>,
    pub settles: bool,
    pub extra: bool,
    pub span: Span,
}

impl PartyOpt {
    /// Parses the item `party(…)`.
    pub fn parse(item: &Item) -> syn::Result<PartyOpt> {
        let span = item.name().span();
        let args = match item {
            Item::Call(_, args) => args,
            _ => {
                return Err(err(span, "`party(role = …, settles | extra)` expected"));
            }
        };
        let mut out = PartyOpt {
            role: None,
            by: None,
            via: None,
            settles: false,
            extra: false,
            span,
        };
        let (mut by, mut roles): (Option<Expr>, Option<Expr>) = (None, None);
        for a in args {
            match a {
                Expr::Assign(ExprAssign { left, right, .. }) if matches!(&**left, Expr::Path(p) if p.path.is_ident("by")) =>
                {
                    if matches!(&**right, Expr::Lit(_)) {
                        return Err(syn::Error::new_spanned(
                            right,
                            "`by` names the field by its identifier: `Self::F.<field>`, not by a string",
                        ));
                    }
                    by = Some((**right).clone());
                }
                Expr::Assign(ExprAssign { left, right, .. }) if matches!(&**left, Expr::Path(p) if p.path.is_ident("via")) =>
                {
                    if matches!(&**right, Expr::Lit(_)) {
                        return Err(syn::Error::new_spanned(
                            right,
                            "`via` names the reference by its identifier: `Self::F.<field>`, not by a string",
                        ));
                    }
                    out.via = Some((**right).clone());
                }
                Expr::Assign(ExprAssign { left, right, .. }) if matches!(&**left, Expr::Path(p) if p.path.is_ident("roles")) =>
                {
                    roles = Some((**right).clone());
                }
                Expr::Assign(ExprAssign { left, right, .. }) if matches!(&**left, Expr::Path(p) if p.path.is_ident("role")) =>
                {
                    if out.role.is_some() {
                        return Err(syn::Error::new_spanned(a, "`role` is given twice"));
                    }
                    out.role = Some(role_expr(right)?);
                }
                Expr::Path(p) if p.path.is_ident("settles") => out.settles = true,
                Expr::Path(p) if p.path.is_ident("extra") => out.extra = true,
                other => {
                    return Err(syn::Error::new_spanned(
                        other,
                        "`party` takes `role = …` (or `by = Self::F.<field>, roles = fn`, with `via = Self::F.<reference>`), `settles`, `extra`",
                    ));
                }
            }
        }
        match (by, roles) {
            (None, None) => {}
            (Some(b), Some(r)) if out.role.is_none() => out.by = Some((b, r)),
            (Some(_), Some(_)) => {
                return Err(err(
                    span,
                    "a party has one `role` or a role by a value (`by = …, roles = …`), not both",
                ));
            }
            _ => {
                return Err(err(
                    span,
                    "a role by a value needs both `by = Self::F.<field>` and `roles = fn(Option<E>) -> Option<PartyRole>`",
                ));
            }
        }
        if out.via.is_some() && out.by.is_none() {
            return Err(err(
                span,
                "`via = Self::F.<reference>` names the document of a role by a value: it needs `by = Other::F.<field>, roles = fn`",
            ));
        }
        if out.settles && out.extra {
            return Err(err(
                span,
                "a party is the deal party (`settles`) or an additional one (`extra`), not both",
            ));
        }
        Ok(out)
    }

    /// The flags as builder calls of `PartyMeta`.
    pub fn flags(&self) -> TokenStream {
        let s = self.settles.then(|| quote! { .settles() });
        let e = self.extra.then(|| quote! { .extra() });
        quote! { #s #e }
    }

    /// `PartyMeta` of a field of a structure.
    pub fn meta(&self) -> TokenStream {
        let flags = self.flags();
        if let Some((by, roles)) = &self.by {
            let via = self.via.as_ref().map(|v| quote! { .via((#v).name()) });
            return quote! { ::engine::meta::PartyMeta::by_value(#by, #roles) #via #flags };
        }
        match &self.role {
            Some(r) => quote! { ::engine::meta::PartyMeta::of(#r) #flags },
            None => {
                quote! { <::engine::meta::PartyMeta as ::core::default::Default>::default() #flags }
            }
        }
    }

    /// The label of the role (a field with a role may omit `label`).
    pub fn label(&self) -> Option<Expr> {
        let r = self.role.as_ref()?;
        syn::parse2(quote! { (#r).label }).ok()
    }
}

/// A bare identifier is a role of the kernel; a path is a role of a module.
fn role_expr(e: &Expr) -> syn::Result<TokenStream> {
    match e {
        Expr::Path(p) if p.qself.is_none() && p.path.get_ident().is_some() => {
            let i = p.path.get_ident();
            Ok(quote! { ::engine::meta::PartyRole::#i })
        }
        Expr::Path(_) => Ok(quote! { #e }),
        other => Err(syn::Error::new_spanned(
            other,
            "`role` is a constant: `BUYER` (a role of the kernel) or `path::to::ROLE` (a role of a module)",
        )),
    }
}

/// The `party(…)` among the options of a variant (`None` if not given).
pub fn of(items: &[Item]) -> syn::Result<Option<PartyOpt>> {
    let mut found: Option<PartyOpt> = None;
    for i in items.iter().filter(|i| i.name() == "party") {
        if found.is_some() {
            return Err(err(i.name().span(), "`party` is given twice"));
        }
        found = Some(PartyOpt::parse(i)?);
    }
    Ok(found)
}
