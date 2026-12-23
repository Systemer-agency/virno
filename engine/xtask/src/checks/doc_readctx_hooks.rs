//! `doc-readctx-hooks`: the document types whose invariants still have the old method `check`. The
//! core calls `DocInvariants::check_reads` with `&dyn PostingReads`, which cannot write. Until
//! every module has moved, its default method calls the old `check` with the read context, so a
//! type with the old method behaves as before. Each module is brought to zero in turn; the last
//! move removes the old method (and this counter) and renames the new one to `check`. The factories
//! «на підставі» have a single method already, `FromBasis::from_basis` with
//! `&dyn InteractiveReads`, so a type with the old signature does not compile.
//!
//! The code of every `mod-*` crate and of `engine`, compiled outside tests, is searched: inside an
//! `impl … DocInvariants for T { … }`, a method of its body named `check` is counted (a function
//! nested in a method body is not a method of the impl).
//!
//! Key: `<file> <T>`, count of the old methods. It is by file and type, so that work on one module
//! lowers its lines without touching those of another.

use crate::lexer::Token;
use crate::ratchet::{Findings, count};
use crate::workspace::{Input, is_module_crate};

/// The environment variable that lets `--write-allowlists` add a key or raise a count (its value
/// says why); otherwise the rewrite only lowers the list.
pub const GROWTH_ENV: &str = "DOC_READCTX_HOOKS_ALLOW_GROWTH";

/// The traits, the old method of each and the new one it becomes.
pub const OLD: &[(&str, &str, &str)] = &[("DocInvariants", "check", "check_reads")];

/// One old method of a type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub krate: String,
    pub path: String,
    /// The implementing type (`Sale` of `impl DocInvariants for Sale`).
    pub ty: String,
    pub line: u32,
    /// The old method (`check`).
    pub method: &'static str,
    /// The new method it becomes.
    pub new: &'static str,
}

/// The type of `impl … for <path>`, from the tokens after `for` at `toks[i]`: the last segment
/// of the path before its generic arguments or the body.
fn impl_type(toks: &[Token], i: usize) -> Option<String> {
    let mut name = None;
    for t in &toks[i..] {
        if t.is_punct('<') || t.is_punct('{') || t.is_ident("where") {
            break;
        }
        if let Some(w) = t.ident() {
            name = Some(w.to_string());
        }
    }
    name
}

/// Whether `toks[k]` (the name of the trait) is the trait of an `impl` header: an `impl`, the
/// end of the generics `>` or a path `a::b::Trait` before it.
fn is_impl_header(toks: &[Token], k: usize) -> bool {
    let mut s = k;
    while s >= 2 && toks[s - 1].is_punct(':') && toks[s - 2].is_punct(':') {
        s -= 2;
        if s >= 1 && toks[s - 1].ident().is_some() {
            s -= 1;
        }
    }
    s.checked_sub(1)
        .map(|b| &toks[b])
        .is_some_and(|t| t.is_ident("impl") || t.is_punct('>'))
}

/// The index of `for` after the trait at `toks[k]` and its generic arguments, if it follows.
fn for_after(toks: &[Token], k: usize) -> Option<usize> {
    let mut j = k + 1;
    if toks.get(j).is_some_and(|t| t.is_punct('<')) {
        let mut depth = 0usize;
        while j < toks.len() {
            if toks[j].is_punct('<') {
                depth += 1;
            } else if toks[j].is_punct('>') {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    break;
                }
            }
            j += 1;
        }
        j += 1;
    }
    toks.get(j).is_some_and(|t| t.is_ident("for")).then_some(j)
}

/// The old methods of the impls of one file: `(type, line, old, new)`.
fn in_unit(toks: &[Token]) -> Vec<(String, u32, &'static str, &'static str)> {
    let mut out = Vec::new();
    for k in 0..toks.len() {
        let Some((_, old, new)) = OLD.iter().find(|(t, _, _)| toks[k].is_ident(t)) else {
            continue;
        };
        if !is_impl_header(toks, k) {
            continue;
        }
        let Some(at_for) = for_after(toks, k) else {
            continue;
        };
        let Some(ty) = impl_type(toks, at_for + 1) else {
            continue;
        };
        let Some(open) = (at_for + 1..toks.len()).find(|&j| toks[j].is_punct('{')) else {
            continue;
        };
        let end = crate::lexer::skip_group(toks, open);
        // The items right inside the body: depth 0 relative to its brace.
        let mut depth = 0usize;
        let mut j = open + 1;
        while j < end.saturating_sub(1) {
            let t = &toks[j];
            if t.is_punct('(') || t.is_punct('[') || t.is_punct('{') {
                depth += 1;
            } else if t.is_punct(')') || t.is_punct(']') || t.is_punct('}') {
                depth = depth.saturating_sub(1);
            } else if depth == 0
                && t.is_ident("fn")
                && toks.get(j + 1).is_some_and(|n| n.is_ident(old))
            {
                out.push((ty.clone(), toks[j + 1].line, *old, *new));
            }
            j += 1;
        }
    }
    out
}

/// The old methods of the `mod-*` crates and of `engine`, compiled outside tests.
pub fn places(input: &Input) -> Vec<Place> {
    let mut out = Vec::new();
    for c in input
        .crates
        .iter()
        .filter(|c| is_module_crate(&c.name) || c.name == "engine")
    {
        for u in input.units(&c.name) {
            if u.in_src(c).is_none() {
                continue;
            }
            for (ty, line, method, new) in in_unit(&u.code) {
                out.push(Place {
                    krate: c.name.clone(),
                    path: u.path.clone(),
                    ty,
                    line,
                    method,
                    new,
                });
            }
        }
    }
    out
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    for p in places(input) {
        count(
            &mut out,
            format!("{} {}", p.path, p.ty),
            format!("{}:{} fn {} → {}", p.path, p.line, p.method, p.new),
        );
    }
    Ok(out)
}

/// The old methods by crate: `(crate, count)`, in name order, only the crates that have any.
pub fn by_crate(input: &Input) -> Vec<(String, u64)> {
    let mut out: Vec<(String, u64)> = Vec::new();
    for p in places(input) {
        match out.iter_mut().find(|r| r.0 == p.krate) {
            Some(row) => row.1 += 1,
            None => out.push((p.krate.clone(), 1)),
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fake::{input, krate};

    #[test]
    fn the_old_signatures_are_counted_by_file_and_type() {
        let input = input(
            vec![
                krate("mod-shop"),
                krate("engine"),
                krate("print"),
                krate("server"),
            ],
            &[
                (
                    "mod-shop",
                    "documents/sale.rs",
                    "impl DocInvariants for Sale {\n\
                         type Reading = DocDraft<Sale>;\n\
                         fn check(doc: &Self::Reading, ctx: &ReadCtx<'_>, e: &mut Vec<FieldError>) -> Result<()> {\n\
                             fn check() {}\n\
                             Ok(())\n\
                         }\n\
                     }\n\
                     // a factory has one method, not counted\n\
                     impl FromBasis<ByCap<SupplySupplierDeal>> for Sale {\n\
                         fn from_basis(b: &CapSource<DealView>, r: &dyn InteractiveReads, d: &mut Document) -> Result<()> { Ok(()) }\n\
                     }\n\
                     impl DocInvariants for Return {\n\
                         type Reading = Doc<Return>;\n\
                         fn check_reads(doc: &Self::Reading, r: &dyn PostingReads, e: &mut Vec<FieldError>) -> Result<()> { Ok(()) }\n\
                     }\n\
                     // other traits keep their own `check`\n\
                     impl CatalogInvariants for Card { fn check() {} }\n\
                     impl DocumentType for Sale { fn check(&self) {} }\n\
                     fn check() {}\n\
                     fn from_basis() {}\n\
                     #[cfg(test)] mod tests { impl DocInvariants for Fake { fn check() {} } }\n",
                ),
                (
                    "engine",
                    "accounting/docs/manual.rs",
                    "impl DocInvariants for Manual { fn check() {} }\n",
                ),
                // The platform crates and the server are not scanned.
                (
                    "print",
                    "lib.rs",
                    "impl DocInvariants for P { fn check() {} }",
                ),
                (
                    "server",
                    "lib.rs",
                    "impl FromBasis<A> for S { fn from_basis() {} }",
                ),
            ],
        );
        let found = run(&input).unwrap();
        let seen: Vec<(String, Option<u64>)> =
            found.iter().map(|(k, f)| (k.clone(), f.count)).collect();
        assert_eq!(
            seen,
            vec![
                (
                    "engine/crates/engine/src/accounting/docs/manual.rs Manual".to_string(),
                    Some(1)
                ),
                (
                    "modules/shop/backend/src/documents/sale.rs Sale".to_string(),
                    Some(1)
                ),
            ]
        );
        let at = &found["modules/shop/backend/src/documents/sale.rs Sale"].at;
        assert_eq!(
            at,
            &vec![
                "modules/shop/backend/src/documents/sale.rs:3 fn check → check_reads".to_string(),
            ]
        );
        assert_eq!(
            by_crate(&input),
            vec![("engine".to_string(), 1), ("mod-shop".to_string(), 1)]
        );
    }

    #[test]
    fn a_type_on_the_new_signatures_only_is_no_finding() {
        let input = input(
            vec![krate("mod-shop")],
            &[(
                "mod-shop",
                "documents/x.rs",
                "impl DocInvariants for X {\n\
                     type Reading = DocDraft<X>;\n\
                     fn check_reads(doc: &Self::Reading, r: &dyn PostingReads, e: &mut Vec<FieldError>) -> Result<()> {\n\
                         rules::check(r, doc)\n\
                     }\n\
                 }\n\
                 impl<B: Basis> FromBasis<B> for Wrap<X> where B: Clone {\n\
                     fn from_basis(b: &B::Read, r: &dyn InteractiveReads, d: &mut Document) -> Result<()> { Ok(()) }\n\
                 }\n\
                 impl X { fn check(&self) {} fn from_basis(&self) {} }\n\
                 fn f<T: DocInvariants + FromBasis<X>>(t: T) {}\n",
            )],
        );
        assert!(run(&input).unwrap().is_empty());
    }
}
