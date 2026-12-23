//! `fold-reads`: the fold tables of the books are read only through
//! `engine::platform::ledger::folds::Folds`, the only path that first writes the delta buffer of
//! the connection into them. A reader therefore sees every row its connection sees, and there is no
//! «the totals are current» flag and no reading of the books in their place inside a write
//! transaction.
//!
//! **Which tables**: those named by derived data declarations of the kind `DerivedKind::Fold`
//! (`kind: DerivedKind::Fold(…)` with `tables: &[tables::NAME]`), resolved through the table
//! declarations (`table!`, `rules::table_names`); nothing is listed by hand.
//!
//! **What counts**: a string literal in production code that reads such a table (`FROM t`,
//! `JOIN t`, `foreign_sql::table_refs`), or names it by its declaration (`tables::NAME`, the name
//! put into a `format!`), in a function that neither takes a `Folds` (its signature names the type)
//! nor calls `folds(` in its body; a literal outside any function counts too. Key: file, count. The
//! list is empty and stays so (a ban).

use crate::checks::foreign_sql::{Access, table_refs};
use crate::lexer::{Tok, Token, skip_group};
use crate::ratchet::{Findings, count};
use crate::workspace::Input;

/// The names of the fold tables declared in the scanned code (for the test of the check).
#[cfg(test)]
fn fold_tables(input: &Input) -> Vec<String> {
    let mut out: Vec<String> = fold_decls(input).into_iter().map(|(_, n)| n).collect();
    out.sort();
    out.dedup();
    out
}

/// The tables of the folds declared in the scanned code: `(the ident of the table!, its name)`.
fn fold_decls(input: &Input) -> Vec<(String, String)> {
    let declared: std::collections::BTreeMap<String, String> =
        crate::rules::table_names::declarations(input)
            .into_iter()
            .filter_map(|d| Some((d.ident?, d.name)))
            .collect();
    let mut out = Vec::new();
    for units in input.sources.values() {
        for u in units {
            let t = &u.code;
            for i in 0..t.len() {
                // `kind: DerivedKind::Fold(`
                let fold = t[i].is_ident("DerivedKind")
                    && t.get(i + 1).is_some_and(|x| x.is_punct(':'))
                    && t.get(i + 2).is_some_and(|x| x.is_punct(':'))
                    && t.get(i + 3).is_some_and(|x| x.is_ident("Fold"))
                    && t.get(i + 4).is_some_and(|x| x.is_punct('('))
                    && i >= 2
                    && t[i - 1].is_punct(':')
                    && t[i - 2].is_ident("kind");
                if !fold {
                    continue;
                }
                // The `tables: &[…]` of the same declaration is a few fields above.
                let from = i.saturating_sub(60);
                // The field `tables: &[`, not the path `tables::NAME` inside it.
                let Some(k) = (from..i).rev().find(|&k| {
                    t[k].is_ident("tables")
                        && t.get(k + 1).is_some_and(|x| x.is_punct(':'))
                        && t.get(k + 2).is_some_and(|x| x.is_punct('&'))
                }) else {
                    continue;
                };
                let Some(open) = (k..i).find(|&j| t[j].is_punct('[')) else {
                    continue;
                };
                let close = skip_group(t, open);
                if let Some((id, name)) = t[open..close]
                    .iter()
                    .filter_map(Token::ident)
                    .next_back()
                    .and_then(|id| declared.get(id).map(|n| (id, n)))
                {
                    out.push((id.to_string(), name.clone()));
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// A function of a unit: where its signature starts and the range of its body.
pub(crate) struct FnSpan {
    pub(crate) sig: std::ops::Range<usize>,
    pub(crate) body: std::ops::Range<usize>,
}

pub(crate) fn fn_spans(t: &[Token]) -> Vec<FnSpan> {
    let mut out = Vec::new();
    for i in 0..t.len() {
        if !(t[i].is_ident("fn") && t.get(i + 1).is_some_and(|x| x.ident().is_some())) {
            continue;
        }
        // The body starts at the first `{` after the signature (`;` means a declaration without
        // one).
        let mut j = i + 2;
        let mut depth = 0i32;
        while j < t.len() {
            match t[j].tok {
                Tok::Punct('(' | '[') => depth += 1,
                Tok::Punct(')' | ']') => depth -= 1,
                Tok::Punct('{' | ';') if depth <= 0 => break,
                _ => {}
            }
            j += 1;
        }
        if j >= t.len() || t[j].is_punct(';') {
            continue;
        }
        out.push(FnSpan {
            sig: i..j,
            body: j..skip_group(t, j),
        });
    }
    out
}

/// Whether the function holds a `Folds`: takes one or makes one.
fn holds_folds(t: &[Token], f: &FnSpan) -> bool {
    t[f.sig.clone()].iter().any(|x| x.is_ident("Folds"))
        || f.body
            .clone()
            .any(|k| t[k].is_ident("folds") && t.get(k + 1).is_some_and(|x| x.is_punct('(')))
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let decls = fold_decls(input);
    let tables: Vec<String> = decls.iter().map(|(_, n)| n.clone()).collect();
    let idents: Vec<&str> = decls.iter().map(|(i, _)| i.as_str()).collect();
    if tables.is_empty() && input.krate("engine").is_some() {
        return Err(
            "no table of a fold found: the declarations `kind: DerivedKind::Fold(…)` with \
             `tables: &[tables::NAME]` moved — update ce/engine/xtask/src/checks/fold_reads.rs"
                .to_string(),
        );
    }
    let mut out = Findings::new();
    for units in input.sources.values() {
        for u in units {
            let t = &u.code;
            let spans = fn_spans(t);
            for (i, tok) in t.iter().enumerate() {
                // The innermost function around the token.
                let inner = || {
                    spans
                        .iter()
                        .filter(|f| f.body.contains(&i))
                        .min_by_key(|f| f.body.len())
                };
                match &tok.tok {
                    Tok::Str(s) => {
                        let reads = table_refs(&crate::lexer::unescape(s))
                            .into_iter()
                            .any(|(a, name)| matches!(a, Access::Read) && tables.contains(&name));
                        if !reads || inner().is_some_and(|f| holds_folds(t, f)) {
                            continue;
                        }
                    }
                    // The table named by its declaration inside a function
                    // (`sql::table(tables::GL_TOTALS.name())` in a `format!`: the literal then
                    // names no table); the lists of the tables outside functions are declarations.
                    Tok::Ident(name) if idents.contains(&name.as_str()) => {
                        let path = i >= 3
                            && t[i - 1].is_punct(':')
                            && t[i - 2].is_punct(':')
                            && t[i - 3].is_ident("tables");
                        match inner() {
                            Some(f) if path && !holds_folds(t, f) => {}
                            _ => continue,
                        }
                    }
                    _ => continue,
                }
                count(&mut out, &u.path, format!("{}:{}", u.path, tok.line));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fake;

    #[test]
    fn a_read_of_a_fold_without_its_token_is_found() {
        let decl = "pub const GL_TOTALS: Table = table! { tier: Derived, owner: core, entity: gl_totals, columns: { a: Text [pk], }, writer: Derived, };\n\
                    pub static D: Derived = Derived { tables: &[tables::GL_TOTALS], version: 1, title: \"x\", kind: DerivedKind::Fold(Fold::Gl(BY_ACCOUNT)), };";
        let code = "fn good(&self) { let f = self.folds()?; f.conn().prepare(\"SELECT a FROM drv_core_gl_totals\"); }\n\
                    fn sql(_: &Folds<'_>) -> &'static str { \"SELECT a FROM drv_core_gl_totals\" }\n\
                    fn bad(&self) { self.conn().prepare(\"SELECT a FROM drv_core_gl_totals\"); }\n\
                    fn write(&self) { self.conn().execute(\"DELETE FROM drv_core_gl_totals\"); }\n\
                    fn named(&self) { let q = format!(\"SELECT a FROM {}\", sql::table(tables::GL_TOTALS.name())); self.conn().prepare(&q); }\n\
                    fn named_good(&self) { let f = self.folds()?; f.conn().prepare(&format!(\"SELECT a FROM {}\", tables::GL_TOTALS.name())); }\n\
                    const LIST: &[&str] = &[tables::GL_TOTALS.name()];\n\
                    #[cfg(test)]\nmod t { fn g(&self) { self.conn().prepare(\"SELECT a FROM drv_core_gl_totals\"); } }";
        let input = fake::input(
            vec![fake::krate("engine")],
            &[("engine", "tables.rs", decl), ("engine", "saldo.rs", code)],
        );
        assert_eq!(fold_tables(&input), ["drv_core_gl_totals"]);
        let found = run(&input).unwrap();
        assert_eq!(
            found.keys().collect::<Vec<_>>(),
            ["engine/crates/engine/src/saldo.rs"]
        );
        assert_eq!(found["engine/crates/engine/src/saldo.rs"].count, Some(2));
    }
}
