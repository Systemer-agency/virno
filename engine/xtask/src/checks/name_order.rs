//! `name-order`: a list that the accountant reads by name is sorted in Ukrainian alphabetical
//! order, and one place owns the alphabet: `engine::catalog::uk_sort_key` (`Names::sort_key`). The
//! character codes of «і», «ї», «є», «ґ» come after «я», so comparing names as they are puts
//! «Іваненко» after «Яценко». The lint counts, in the production code of `engine` and of every
//! `mod-*`:
//!
//! * a `sort_by…` or `sort_unstable_by…` call whose arguments read a name (`name`, `…_name`,
//!   `title`, `label`) without the key;
//! * the name of an object in lower case used as a key: `names.get(…).to_lowercase()`.
//!
//! A list of names that nobody reads alphabetically (the columns and the triggers of the database)
//! says so where it is sorted, `// byte order: <why>` ([`BYTE_ORDER`]), and is not counted. Key:
//! file, count.

use crate::lexer::Token;
use crate::ratchet::{Findings, count};
use crate::workspace::Input;

/// The sorts that take the key (a plain `sort()` orders the values themselves).
const SORTS: &[&str] = &[
    "sort_by",
    "sort_by_key",
    "sort_by_cached_key",
    "sort_unstable_by",
    "sort_unstable_by_key",
];

/// The alphabetical sort key and its short form for a cache of names.
const KEYS: &[&str] = &["uk_sort_key", "sort_key"];

/// The declaration of a sort of names in the order of their bytes, on the line or in the comment
/// lines right above it.
pub const BYTE_ORDER: &str = "// byte order:";

/// Whether the sort on `line` of `text` is declared [`BYTE_ORDER`] with a reason.
fn declared(text: &str, line: u32) -> bool {
    crate::checks::silent_fallbacks::marked(text, line, |l| {
        l.split_once(BYTE_ORDER)
            .is_some_and(|(_, why)| !why.trim().is_empty())
    })
}

/// Whether an identifier names a text people read.
fn is_name(s: &str) -> bool {
    matches!(s, "name" | "title" | "label") || s.ends_with("_name")
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    for (krate, units) in &input.sources {
        if krate != "engine" && !krate.starts_with("mod-") {
            continue;
        }
        for u in units {
            let ident = |i: usize| u.code.get(i).and_then(Token::ident);
            let punct = |i: usize, c: char| u.code.get(i).is_some_and(|t| t.is_punct(c));
            // The index after the parenthesis that closes the one at `open`.
            let after = |open: usize| {
                let mut depth = 0_i32;
                (open..u.code.len())
                    .find(|&i| {
                        if punct(i, '(') {
                            depth += 1;
                        } else if punct(i, ')') {
                            depth -= 1;
                        }
                        depth == 0
                    })
                    .map_or(u.code.len(), |i| i + 1)
            };
            for (i, t) in u.code.iter().enumerate() {
                let sorts = ident(i).is_some_and(|s| SORTS.contains(&s)) && punct(i + 1, '(') && {
                    let args = i + 1..after(i + 1);
                    args.clone().any(|j| ident(j).is_some_and(is_name))
                        && !args
                            .clone()
                            .any(|j| ident(j).is_some_and(|s| KEYS.contains(&s)))
                };
                let lowered = ident(i) == Some("names")
                    && ident(i + 2) == Some("get")
                    && punct(i + 3, '(')
                    && ident(after(i + 3) + 1) == Some("to_lowercase");
                if (sorts || lowered) && !declared(&u.text, t.line) {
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

    fn found(src: &str) -> Option<u64> {
        let input = fake::input(vec![fake::krate("mod-a")], &[("mod-a", "list.rs", src)]);
        run(&input)
            .unwrap()
            .get("modules/a/backend/src/list.rs")
            .and_then(|f| f.count)
    }

    #[test]
    fn a_sort_by_a_name_without_the_key_of_the_alphabet_is_found() {
        assert_eq!(
            found("fn f() { v.sort_by(|a, b| a.name.cmp(&b.name)); }"),
            Some(1)
        );
        assert_eq!(
            found("fn f() { v.sort_by_key(|a| (a.day, a.last_name.to_lowercase())); }"),
            Some(1)
        );
        assert_eq!(
            found("fn f() { let k = names.get(&id.to_string()).to_lowercase(); }"),
            Some(1)
        );
    }

    #[test]
    fn a_sort_by_the_key_and_a_sort_by_no_name_are_not() {
        assert_eq!(
            found("fn f() { v.sort_by_cached_key(|a| engine::catalog::uk_sort_key(&a.name)); }"),
            None
        );
        assert_eq!(
            found("fn f() { v.sort_by_cached_key(|(i, _)| names.sort_key(i)); }"),
            None
        );
        assert_eq!(
            found("fn f() {\n// byte order: the columns of a table\nv.sort_by_key(|a| a.name);\n}"),
            None
        );
        // A declaration without a reason is none.
        assert_eq!(
            found("fn f() {\n// byte order:\nv.sort_by_key(|a| a.name);\n}"),
            Some(1)
        );
        assert_eq!(found("fn f() { v.sort_by_key(|a| a.day); }"), None);
        assert_eq!(found("fn f() { let t = names.get(id); }"), None);
        assert_eq!(
            found("#[cfg(test)]\nmod t { fn g() { v.sort_by_key(|a| a.name.clone()); } }"),
            None
        );
    }
}
