//! `analytics-decomposition`: a single core mechanism, `engine::platform::analytics`
//! (`resolve_side`, `slots_of`), decides where an analytics value goes on a side of an entry (a
//! subconto slot of the account, the cost object or a pair of the set), and only it writes and
//! reads the sets. The check counts, in the production code of every scanned crate outside
//! `engine/crates/engine/src/platform/analytics/`:
//!
//! * a slot placed by its kind: a `subconto_index(…)` followed, within the same statement, by an
//!   assignment to an indexed place (`out[pos] = …`), the shape of `subs_by_kind` and of three
//!   local copies of it (`SubValues::for_account`, two `subconto_for`);
//! * a function named `subs_by_kind` or `subconto_for`;
//! * an SQL string literal that names `led_core_dim_set` (the tables of the dimension sets: the key
//!   belongs to the core, so a module that reads the pairs breaks the abstraction).
//!
//! Reading the value of a kind from its slot (`sub[i]` of `subconto_index`) is not counted. The
//! list is empty and stays so (a ban). Key: file, count.

use crate::lexer::{Tok, Token};
use crate::ratchet::{Findings, count};
use crate::workspace::Input;

/// The module of the core that owns the decomposition and the sets.
const OWNER: &str = "engine/crates/engine/src/platform/analytics/";

/// The names of the old decompositions.
const OLD_NAMES: &[&str] = &["subs_by_kind", "subconto_for"];

/// How far after `subconto_index` an assignment still belongs to its statement.
const WINDOW: usize = 60;

fn ident(t: &Token, name: &str) -> bool {
    matches!(&t.tok, Tok::Ident(s) if s == name)
}

/// Whether the tokens from `at` contain `<x> [ … ] =` (not `==`) before the statement ends, at a
/// `;` at its own depth or at the `}` that closes the enclosing block (so a function tail,
/// `… .and_then(|i| side.subs[i]) }`, followed by `const X: &[&str] = …`, is not an assignment). A
/// block the statement opens (`if let Some(pos) = a.subconto_index(k) { …; out[pos] = v; }`) is
/// part of it.
fn indexed_assignment(code: &[Token], at: usize) -> bool {
    let end = (at + WINDOW).min(code.len());
    let mut depth = 0usize;
    let mut i = at;
    while i < end {
        if code[i].is_punct('{') {
            depth += 1;
        } else if code[i].is_punct('}') {
            let Some(d) = depth.checked_sub(1) else {
                return false;
            };
            depth = d;
            if depth == 0 {
                return false;
            }
        } else if code[i].is_punct(';') && depth == 0 {
            return false;
        }
        if code[i].is_punct(']')
            && i + 2 < code.len()
            && code[i + 1].is_punct('=')
            && !code[i + 2].is_punct('=')
            && !code[i + 2].is_punct('>')
            && !(i >= 1 && code[i - 1].is_punct('='))
        {
            return true;
        }
        i += 1;
    }
    false
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    for units in input.sources.values() {
        for u in units {
            if u.path.starts_with(OWNER) {
                continue;
            }
            let code = &u.code;
            for (i, t) in code.iter().enumerate() {
                let found = match &t.tok {
                    Tok::Ident(s) if s == "subconto_index" => indexed_assignment(code, i),
                    Tok::Ident(s) if OLD_NAMES.contains(&s.as_str()) => {
                        i >= 1 && ident(&code[i - 1], "fn")
                    }
                    Tok::Str(s) => s.contains("led_core_dim_set"),
                    _ => false,
                };
                if found {
                    count(&mut out, &u.path, format!("{}:{}", u.path, t.line));
                }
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
    fn a_decomposition_outside_the_core_is_found() {
        let input = fake::input(
            vec![fake::krate("engine"), fake::krate("mod-x")],
            &[
                (
                    "mod-x",
                    "copy.rs",
                    "fn f(chart: &Chart) { if let Some(pos) = acc.subconto_index(kind) { out[pos] = Some(v); } }",
                ),
                (
                    "mod-x",
                    "tail.rs",
                    "fn t(a: &Account) -> Option<Id> { a.subconto_index(k).and_then(|i| side.subs[i].as_deref()) }\nconst L: &[&str] = &[\"714\"];",
                ),
                (
                    "mod-x",
                    "nested.rs",
                    "fn n() { if let Some(pos) = acc.subconto_index(kind) { let v = 1; out[pos] = Some(v); } }",
                ),
                (
                    "mod-x",
                    "read.rs",
                    "fn g(chart: &Chart) -> Option<String> { let i = acc.subconto_index(kind)?; sub[i].clone() }",
                ),
                ("mod-x", "named.rs", "pub fn subconto_for(a: &str) {}"),
                (
                    "mod-x",
                    "sql.rs",
                    "fn h() { c.execute(\"SELECT type FROM led_core_dim_set_items\"); }",
                ),
                (
                    "engine",
                    "platform/analytics/resolve.rs",
                    "fn slots(chart: &Chart) { if let Some(pos) = a.subconto_index(k) { out[pos] = v; } c.execute(\"SELECT 1 FROM led_core_dim_sets\"); }",
                ),
            ],
        );
        let found = run(&input).unwrap();
        assert_eq!(
            found.keys().collect::<Vec<_>>(),
            [
                "modules/x/backend/src/copy.rs",
                "modules/x/backend/src/named.rs",
                "modules/x/backend/src/nested.rs",
                "modules/x/backend/src/sql.rs"
            ]
        );
    }
}
