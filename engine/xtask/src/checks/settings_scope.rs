//! `settings-scope`: a setting of the program is not read where the books are made. A setting is a
//! habit of the program (a search window, a reminder horizon) and never changes an entry, a tax
//! amount or a report; the type of the posting context gives no settings (`engine-seal`,
//! `posting_reads_setting.rs`). This check covers what the type does not: the calculators, the
//! closing and the regulated reports run on contexts that can read settings (`DerivedTx`,
//! `StepCtx`), so a reading of a setting in their code is rejected here.
//!
//! - **A key** is a `const` of the type `Setting<…>` (also by a path, `engine::settings::Setting`)
//!   in the production code of `engine` and `mod-*`.
//! - **A reading** is any mention of the name of a key outside its declaration and `NAME.def()`
//!   (the list registered with `m.settings(..)`), and a call `.setting_value(` (the platform's
//!   reading by declaration).
//! - **Where it is rejected**: a file under a folder, or a file, named `posting`, `calc`,
//!   `calculators`, `closing`, `regforms`, and the whole crate `regforms`; production code only
//!   (`#[cfg(test)]` items are dropped).
//!
//! No allowlist accepts a finding: settings are new, so there is no old offender, and a setting
//! that should shape an entry is a norm of the law or the accounting policy, not a setting.

use std::collections::BTreeSet;

use crate::lexer::Token;
use crate::ratchet::Findings;
use crate::workspace::{Input, is_module_crate};

/// The names of the folders (or files) where the books are made.
const BOOKS: &[&str] = &["posting", "calc", "calculators", "closing", "regforms"];

/// Whether the crate's production code declares and reads settings.
fn is_scanned(krate: &str) -> bool {
    is_module_crate(krate) || matches!(krate, "engine" | "regforms")
}

/// Whether a file of the crate is where the books are made: a segment of its path (a folder, or
/// the file without `.rs`) is one of [`BOOKS`], or the crate is `regforms`.
fn in_books(krate: &str, path: &str) -> bool {
    if krate == "regforms" {
        return true;
    }
    let inner = match path.split_once("/src/") {
        Some((_, inner)) => inner,
        None => path,
    };
    inner.split('/').any(|segment| {
        let stem = match segment.strip_suffix(".rs") {
            Some(stem) => stem,
            None => segment,
        };
        BOOKS.contains(&stem)
    })
}

/// The type after `:` at `toks[colon]` is `Setting` (`Setting<`, `settings::Setting<`).
fn key_type_after(toks: &[Token], colon: usize) -> bool {
    let mut j = colon + 1;
    while toks.get(j).is_some_and(|t| t.ident().is_some())
        && toks.get(j + 1).is_some_and(|t| t.is_punct(':'))
        && toks.get(j + 2).is_some_and(|t| t.is_punct(':'))
    {
        j += 3;
    }
    toks.get(j).is_some_and(|t| t.is_ident("Setting"))
}

/// The keys a file declares: `(index of the name, name)` of every `const NAME: Setting<…>`.
fn declarations(toks: &[Token]) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    for i in 1..toks.len() {
        let Some(name) = toks[i].ident() else {
            continue;
        };
        let colon = toks.get(i + 1).is_some_and(|t| t.is_punct(':'))
            && !toks.get(i + 2).is_some_and(|t| t.is_punct(':'));
        if colon && toks[i - 1].is_ident("const") && key_type_after(toks, i + 1) {
            out.push((i, name));
        }
    }
    out
}

/// Whether the mention of a name at `toks[i]` is `NAME.def()`.
fn is_description(toks: &[Token], i: usize) -> bool {
    toks.get(i + 1).is_some_and(|t| t.is_punct('.'))
        && toks.get(i + 2).is_some_and(|t| t.is_ident("def"))
        && toks.get(i + 3).is_some_and(|t| t.is_punct('('))
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let scanned = || {
        input
            .sources
            .iter()
            .filter(|(k, _)| is_scanned(k))
            .flat_map(|(k, units)| units.iter().map(move |u| (k.as_str(), u)))
    };
    let mut keys: BTreeSet<String> = BTreeSet::new();
    for (_, u) in scanned() {
        for (_, name) in declarations(&u.code) {
            keys.insert(name.to_string());
        }
    }
    let mut refused = Vec::new();
    for (krate, u) in scanned() {
        if !in_books(krate, &u.path) {
            continue;
        }
        let declared: Vec<usize> = declarations(&u.code).iter().map(|(i, _)| *i).collect();
        for (i, t) in u.code.iter().enumerate() {
            let Some(name) = t.ident() else { continue };
            let platform_read = name == "setting_value"
                && i > 0
                && u.code[i - 1].is_punct('.')
                && u.code.get(i + 1).is_some_and(|t| t.is_punct('('));
            let key_read =
                keys.contains(name) && !declared.contains(&i) && !is_description(&u.code, i);
            if platform_read || key_read {
                refused.push(format!("  {}:{} {name}", u.path, t.line));
            }
        }
    }
    if !refused.is_empty() {
        return Err(format!(
            "a setting of the program is read where the books are made (a posting, a calculator, \
             the closing, a regulated report: the folders {}): a setting changes no entry, no tax and no report — what shapes \
             them is a norm of the law or the accounting policy; no allowlist accepts it\n{}",
            BOOKS.join(", "),
            refused.join("\n")
        ));
    }
    Ok(Findings::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fake;

    const MODEL: &str = r#"
pub const WINDOW: Setting<Days> = Setting::days(about("m.window_days", "В", "О"), 60, bounds(1, 9));
pub const AHEAD: engine::settings::Setting<Days, PerOrg> = Setting::days(about("m.a", "А", "О"), 7, bounds(0, 9)).per_org();
pub const DEFS: &[SettingDef] = &[WINDOW.def(), AHEAD.def()];
"#;

    #[test]
    fn a_reading_in_a_search_or_a_test_passes() {
        let search = "fn f(ctx: &ReadCtx<'_>) { let _ = WINDOW.get(ctx); }";
        let calc_test = "#[cfg(test)]\nmod tests { fn t() { let _ = WINDOW.get(ctx); } }";
        let input = fake::input(
            vec![fake::krate("mod-a")],
            &[
                ("mod-a", "model/settings.rs", MODEL),
                ("mod-a", "queries/search.rs", search),
                ("mod-a", "calculators/balance.rs", calc_test),
            ],
        );
        assert!(run(&input).unwrap().is_empty());
    }

    #[test]
    fn a_reading_where_the_books_are_made_fails_outright() {
        let calc = "fn f(tx: &DerivedTx) { let _ = AHEAD.get_for(tx, org); }";
        let closing = "fn s(ctx: &StepCtx) { let _ = crate::model::settings::WINDOW.get(ctx); }";
        let engine = "fn p(ctx: &ReadCtx<'_>) { let _ = ctx.setting_value(&def, None); }";
        let input = fake::input(
            vec![fake::krate("mod-a"), fake::krate("engine")],
            &[
                ("mod-a", "model/settings.rs", MODEL),
                ("mod-a", "calculators/balance.rs", calc),
                ("mod-a", "closing.rs", closing),
                ("engine", "platform/document/posting/ctx.rs", engine),
            ],
        );
        let e = run(&input).unwrap_err();
        assert!(
            e.contains("modules/a/backend/src/calculators/balance.rs:1 AHEAD"),
            "{e}"
        );
        assert!(
            e.contains("modules/a/backend/src/closing.rs:1 WINDOW"),
            "{e}"
        );
        assert!(
            e.contains("engine/crates/engine/src/platform/document/posting/ctx.rs:1 setting_value"),
            "{e}"
        );
    }
}
