//! `blank-fills`: finds fields that code fills «when it is blank», in the production code (outside
//! `#[cfg(test)]`) of `mod-*` and `engine`:
//!
//! * an `if` whose condition checks, without negation, whether a field is blank (`<x>.blank_at(F)`,
//!   `<x>.is_blank(F)`, or a field getter followed by `.is_none()`: `read`, `address_account`,
//!   `address_value`, `get_id`, `get` on a `header` / `data` / `row`) and whose block writes the
//!   same field with a call named `write…`, `set…`, `put…`, `insert…`, `copy…`, `fill…` or `unset…`
//!   that names it by its identifier or its JSON key;
//! * a call of the fill-when-blank API of the extensions (`fill_blank`, `fill_blank_part`,
//!   `fill_blank_code`).
//!
//! Such a place decides a dependent, derived or default value outside the metadata: a row's rate
//! taken from the item, which a `default_value` of 20 hides; an employee's expense account from the
//! division; a contract's currency; the terms of the card in a hire. The only allowed mechanism is
//! a declaration: a derived field (`FieldMeta::derived`, the rule of its layer in
//! `engine::meta::derived`) or a default of the metadata (`default_value`). The list is empty and
//! stays so (a ban, no allowlist).

use crate::lexer::{Tok, Token, skip_group};
use crate::ratchet::{Findings, count};
use crate::workspace::{Input, is_module_crate};

/// Name prefixes of the calls that write a field.
const WRITES: &[&str] = &["write", "set", "put", "insert", "copy", "fill", "unset"];

/// Whether a call named `name` writes a field.
fn writes_call(name: &str) -> bool {
    WRITES.iter().any(|w| name.starts_with(w))
}

/// The fill-when-blank API of the extensions: every call to it counts as a place.
const FILL_BLANK: &[&str] = &["fill_blank", "fill_blank_part", "fill_blank_code"];

/// Field getters on which `.is_none()` asks whether the field is blank.
const GETTERS: &[&str] = &["read", "address_account", "address_value", "get_id"];

/// Receivers on which `get(…)` reads a field of a form.
const FORM_MAPS: &[&str] = &["header", "data", "row"];

/// `snake_case` → `camelCase` (the JSON key of a field).
fn camel(snake: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    for c in snake.chars() {
        if c == '_' {
            up = true;
        } else if up {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// Whether the call `.blank_at` is negated: the token before its receiver chain is `!`.
fn negated(toks: &[Token], dot: usize) -> bool {
    let mut j = dot;
    while j > 0 {
        let t = &toks[j - 1];
        let chain = matches!(t.tok, Tok::Ident(_)) || t.is_punct('.') || t.is_punct(':');
        if !chain {
            return t.is_punct('!');
        }
        j -= 1;
    }
    false
}

/// Whether the statement around `i` is the condition of an `if` (an `if` before it, after the
/// last `;`, `{` or `}`).
fn in_if(toks: &[Token], i: usize) -> bool {
    let mut j = i;
    while j > 0 {
        let t = &toks[j - 1];
        if t.is_punct(';') || t.is_punct('{') || t.is_punct('}') {
            return false;
        }
        if t.is_ident("if") {
            return true;
        }
        j -= 1;
    }
    false
}

/// The blank check at `i` (the name of the method after its `.`): returns the identifiers of its
/// arguments (the candidate fields) and the index of the token where the condition continues.
fn blank_check(toks: &[Token], i: usize) -> Option<(Vec<String>, usize)> {
    if !toks[i - 1].is_punct('.') || !toks.get(i + 1).is_some_and(|t| t.is_punct('(')) {
        return None;
    }
    let idents = |from: usize, to: usize| -> Vec<String> {
        toks[from..to]
            .iter()
            .filter_map(Token::ident)
            .map(str::to_string)
            .collect()
    };
    let name = toks[i].ident()?;
    if name == "blank_at" || name == "is_blank" {
        let end = skip_group(toks, i + 1);
        let last = toks[i + 2..end.saturating_sub(1)]
            .iter()
            .rev()
            .find_map(Token::ident)?;
        if negated(toks, i - 1) {
            return None;
        }
        return Some((vec![last.to_string()], end));
    }
    let getter = GETTERS.contains(&name)
        || (name == "get" && i >= 2 && toks[i - 2].ident().is_some_and(|r| FORM_MAPS.contains(&r)));
    if !getter {
        return None;
    }
    let end = skip_group(toks, i + 1);
    // `.read(F)` may go on through `?`, `.ok()`, `.flatten()` before `.is_none()`
    let mut j = end;
    loop {
        if toks.get(j).is_some_and(|t| t.is_punct('?')) {
            j += 1;
            continue;
        }
        let call = toks.get(j).is_some_and(|t| t.is_punct('.'))
            && toks.get(j + 2).is_some_and(|t| t.is_punct('('));
        if !call {
            return None;
        }
        let next = toks[j + 1].ident()?;
        if next == "is_none" {
            if negated(toks, i - 1) {
                return None;
            }
            return Some((
                idents(i + 2, end.saturating_sub(1)),
                skip_group(toks, j + 2),
            ));
        }
        if next == "ok" || next == "flatten" {
            j = skip_group(toks, j + 2);
            continue;
        }
        return None;
    }
}

/// The places of one file: `(line, field)`.
pub fn places(toks: &[Token]) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    for i in 1..toks.len() {
        // A call of the fill-when-blank API counts wherever it is.
        if toks[i - 1].is_punct('.')
            && toks[i].ident().is_some_and(|n| FILL_BLANK.contains(&n))
            && toks.get(i + 1).is_some_and(|t| t.is_punct('('))
        {
            let end = skip_group(toks, i + 1);
            // `fill_blank_code` fills the code; the others name the field first
            let field = match toks[i].ident() {
                Some("fill_blank_code") => "code",
                _ => toks[i + 2..end.saturating_sub(1)]
                    .iter()
                    .filter_map(Token::ident)
                    .find(|t| t.chars().next().is_some_and(char::is_lowercase))
                    .unwrap_or("code"),
            };
            out.push((toks[i].line, field.to_string()));
            continue;
        }
        let Some((fields, args_end)) = blank_check(toks, i) else {
            continue;
        };
        if !in_if(toks, i) {
            continue;
        }
        // The block of the `if` starts at the first `{` after the condition, with groups skipped.
        let mut j = args_end;
        while j < toks.len() && !toks[j].is_punct('{') {
            if toks[j].is_punct('(') || toks[j].is_punct('[') {
                j = skip_group(toks, j);
                continue;
            }
            if toks[j].is_punct(';') {
                break;
            }
            j += 1;
        }
        if j >= toks.len() || !toks[j].is_punct('{') {
            continue;
        }
        let end = skip_group(toks, j);
        let block = &toks[j..end];
        // The field is the last identifier of the argument (in `f.expense` it is `expense`, not
        // `f`).
        let written = fields.iter().rev().find(|field| {
            let key = camel(field);
            block.windows(2).enumerate().any(|(k, w)| {
                let call = w[0].ident().is_some_and(writes_call) && w[1].is_punct('(');
                if !call {
                    return false;
                }
                let start = j + k + 1;
                let stop = skip_group(toks, start);
                toks[start..stop].iter().any(|t| match &t.tok {
                    Tok::Ident(s) => s == *field,
                    Tok::Str(s) => *s == key || s == *field,
                    _ => false,
                })
            })
        });
        if let Some(field) = written {
            out.push((toks[i].line, field.clone()));
        }
    }
    out
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    for c in &input.crates {
        if !(is_module_crate(&c.name) || c.name == "engine") {
            continue;
        }
        for u in input.units(&c.name) {
            for (line, field) in places(&u.code) {
                count(
                    &mut out,
                    u.path.clone(),
                    format!("{}:{line} {field}", u.path),
                );
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::tokenize;

    fn found(src: &str) -> Vec<String> {
        places(&tokenize(src)).into_iter().map(|(_, f)| f).collect()
    }

    #[test]
    fn a_fill_when_blank_is_found() {
        assert_eq!(
            found(
                "fn f() { if row.blank_at(f.vat_rate) && let Some(r) = x(1) { set(row, f.vat_rate, r); } }"
            ),
            ["vat_rate"]
        );
        assert_eq!(
            found(
                "fn f() { if item.data.blank_at(f.currency) { item.data.put(\"currency\", v); } }"
            ),
            ["currency"]
        );
    }

    #[test]
    fn the_other_blank_checks_and_writes_are_found() {
        assert_eq!(
            found(
                "fn f() { for field in [a, b] { if doc.header.is_blank(field) && !x { doc.header.insert(field.to_string(), v); } } }"
            ),
            ["field"]
        );
        assert_eq!(
            found(
                "fn f() { if doc.header.address_account(f.expense).is_none() && let Some(a) = t { doc.header.set_address_account(f.expense, Some(a)); } }"
            ),
            ["expense"]
        );
        assert_eq!(
            found(
                "fn f() { if x { } else if card.data.blank_at(dep.tax_life) && y { copy_value(ext, d, dep.life, dep.tax_life)?; } }"
            ),
            ["tax_life"]
        );
        assert_eq!(
            found("fn f() { if row.read(f.qty)?.is_none() { row.write(f.qty, q); } }"),
            ["qty"]
        );
        assert_eq!(found("fn f() { ext.fill_blank_code(n)?; }"), ["code"]);
        assert_eq!(
            found("fn f() { ext.fill_blank_part(V::F.expense, E::CODE, id)?; }"),
            ["expense"]
        );
    }

    #[test]
    fn a_map_of_the_program_is_not() {
        assert!(found("fn f() { if cache.get(&k).is_none() { cache.insert(k, v); } }").is_empty());
        assert!(
            found("fn f() { if !row.read(f.qty)?.is_none() { row.write(f.qty, q); } }").is_empty()
        );
        assert!(found("fn fill_blank(&mut self) { }").is_empty());
    }

    #[test]
    fn a_check_or_a_negation_is_not() {
        assert!(found("fn f() { if !row.blank_at(f.qty) { set(row, f.qty, q); } }").is_empty());
        assert!(found("fn f() { if row.blank_at(f.qty) { return Err(e); } }").is_empty());
        assert!(found("fn f() { let b = row.blank_at(f.qty); set(row, f.qty, q); }").is_empty());
    }
}
