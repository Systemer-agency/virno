//! `#[scoped]` on a trait whose objects a module registers (a document type, a port, a step)
//! generates the delegating impl for `::engine::platform::acting::Scoped<T>`. Every method of the
//! trait (the defaulted ones too, so that a module's override is what runs) calls the same method
//! of the wrapped object as the module that registered it (`acting::Scoped::run`), so the module
//! table guard (`write_guard.rs`) knows whose code prepares a statement. A method
//! `where Self: Sized` keeps its default; a receiver other than `&self` is a compile error.

use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{FnArg, ItemTrait, Pat, ReceiverKind, ReturnType, TraitItem, WherePredicate};

/// Whether `pred` is `Self: Sized` (a method a trait object does not have).
fn self_sized(pred: &WherePredicate) -> bool {
    let WherePredicate::Type(t) = pred else {
        return false;
    };
    let ty = &t.bounded_ty;
    quote!(#ty).to_string() == "Self" && t.bounds.iter().any(|b| quote!(#b).to_string() == "Sized")
}

pub fn expand(item: ItemTrait) -> syn::Result<TokenStream> {
    if !item.generics.params.is_empty() {
        return Err(syn::Error::new_spanned(
            &item.generics,
            "#[scoped]: a trait with generic parameters is not supported",
        ));
    }
    let name = &item.ident;
    let mut methods = Vec::new();
    for it in &item.items {
        let m = match it {
            TraitItem::Fn(m) => m,
            TraitItem::Const(c) => {
                return Err(syn::Error::new_spanned(
                    c,
                    "#[scoped]: an associated const is not supported",
                ));
            }
            TraitItem::Type(t) => {
                return Err(syn::Error::new_spanned(
                    t,
                    "#[scoped]: an associated type is not supported",
                ));
            }
            _ => continue,
        };
        let sig = &m.sig;
        if sig
            .generics
            .where_clause
            .as_ref()
            .is_some_and(|w| w.predicates.iter().any(self_sized))
        {
            if m.default.is_none() {
                return Err(syn::Error::new_spanned(
                    sig,
                    "#[scoped]: a required method `where Self: Sized` is not supported",
                ));
            }
            continue;
        }
        let mut inputs = sig.inputs.iter();
        match inputs.next() {
            Some(FnArg::Receiver(r)) if matches!(r.kind, ReceiverKind::Reference(_, _, None)) => {}
            _ => {
                return Err(syn::Error::new_spanned(
                    sig,
                    "#[scoped]: every method takes `&self`",
                ));
            }
        }
        let mut params = Vec::new();
        let mut args = Vec::new();
        for (i, input) in inputs.enumerate() {
            let FnArg::Typed(t) = input else {
                return Err(syn::Error::new_spanned(
                    input,
                    "#[scoped]: a second receiver",
                ));
            };
            let arg = format_ident!("__a{}", i);
            let ty = &t.ty;
            let attrs = &t.attrs;
            // The pattern of the trait (`_ctx`, `(a, b)`) is not needed: the arguments pass on.
            let _: &Pat = &t.pat;
            params.push(quote!(#(#attrs)* #arg: #ty));
            args.push(arg);
        }
        let ident = &sig.ident;
        let generics = &sig.generics;
        let where_clause = &sig.generics.where_clause;
        let output = match &sig.output {
            ReturnType::Default => quote!(),
            ReturnType::Type(arrow, ty) => quote!(#arrow #ty),
        };
        let safety = &sig.safety;
        // The conditions of the method (`#[cfg(…)]` of a test method) and its lint attributes go
        // with it; its documentation stays on the trait.
        let attrs = m.attrs.iter().filter(|a| {
            ["cfg", "cfg_attr", "allow", "expect"]
                .iter()
                .any(|n| a.path().is_ident(n))
        });
        methods.push(quote! {
            #(#attrs)*
            #[inline]
            #safety fn #ident #generics (&self, #(#params),*) #output #where_clause {
                self.run(|__inner| <__T as #name>::#ident(__inner, #(#args),*))
            }
        });
    }
    Ok(quote! {
        #item

        impl<__T: ?::core::marker::Sized + #name> #name for ::engine::platform::acting::Scoped<__T> {
            #(#methods)*
        }
    })
}
