//! `norm-fallback`: finds readings of a norm of the legislation that have a fallback value. A norm
//! itself states what a date without a version means: «не задано» (the reading is an error with the
//! name of the norm and the date) or «норма не діє» (`Norm<T, NotInForce>`: the reading is
//! `Option`, and both branches belong to the code). So a number that the code puts in place of a
//! missing version is a norm in the code. Counted per file of `mod-*`, `engine`, `print` and
//! `regforms`, outside `#[cfg(test)]`:
//!
//! - a reading of a norm, by its code (`.norm_str(`, `.norm_version(`, `.norm_month(`,
//!   `.norm_series(`, `.norm_versions(`, `<…ctx>.norm(code, date)`: the engine's own, which a
//!   module cannot call) or by its key (`KEY.on(`, `KEY.month(`, `FAMILY.on(` of a `SCREAMING_CASE`
//!   key, also by a path), followed in the same chain (through `?` and other calls) by
//!   `.unwrap_or(`, `.unwrap_or_else(`, `.unwrap_or_default(`, `.map_or(` or `.map_or_else(`.
//!
//! The compiler rejects the method `Norm::opt` («`None` without a version»), so the check does not
//! count it. The list is empty and stays so: the chains above are the only fallback the compiler
//! does not see, so the check is a ban, not an inventory.
//!
//! The list only shrinks: `--write-allowlists` lowers it, and growth needs
//! `NORM_FALLBACK_ALLOW_GROWTH='why'`. The rule is lexical: a fallback in a module's own type
//! (`Key<T>` / `Limit` of localtax, `HwLimit` of fuel) is left to that module's review.

use crate::lexer::{self, Tok, Token};
use crate::ratchet::{Findings, count};
use crate::workspace::{Input, is_module_crate};

/// The methods of a context that read a norm by its code (crate-private in the engine:
/// the check `norm-strings` that counted them in the modules is gone, the compiler seals).
const STRING_READS: &[&str] = &[
    "norm_str",
    "norm_version",
    "norm_month",
    "norm_series",
    "norm_versions",
];

/// `.name(` at `toks[i]`.
fn is_method_call(toks: &[Token], i: usize, name: &str) -> bool {
    toks[i].is_punct('.')
        && toks.get(i + 1).is_some_and(|t| t.is_ident(name))
        && toks.get(i + 2).is_some_and(|t| t.is_punct('('))
}

/// The tokens inside the bracket group that opens at `toks[open]`.
fn inside(toks: &[Token], open: usize) -> &[Token] {
    let end = lexer::skip_group(toks, open);
    toks.get(open + 1..end.saturating_sub(1)).unwrap_or(&[])
}

/// The top-level items of a bracket group's contents, separated by commas (a trailing comma
/// adds none).
fn top_level_items(inner: &[Token]) -> usize {
    let mut depth = 0usize;
    let mut items = 0;
    let mut pending = false;
    for t in inner {
        match t.tok {
            Tok::Punct('(' | '[' | '{') => {
                depth += 1;
                pending = true;
            }
            Tok::Punct(')' | ']' | '}') => depth = depth.saturating_sub(1),
            Tok::Punct(',') if depth == 0 => {
                items += 1;
                pending = false;
            }
            _ => pending = true,
        }
    }
    items + usize::from(pending)
}

/// Whether `toks[i]` (a `.`) starts a reading of a norm by its code: one of [`STRING_READS`], or
/// `<…ctx>.norm(code, date)`.
fn string_read_at(toks: &[Token], i: usize) -> bool {
    STRING_READS.iter().any(|m| is_method_call(toks, i, m))
        || (is_method_call(toks, i, "norm")
            && i > 0
            && toks[i - 1].ident().is_some_and(|r| r.ends_with("ctx"))
            && top_level_items(inside(toks, i + 2)) == 2)
}

/// The environment variable that lets `--write-allowlists` raise a count (its value says why).
pub const GROWTH_ENV: &str = "NORM_FALLBACK_ALLOW_GROWTH";

/// The methods that turn an absence into a value.
const FALLBACKS: &[&str] = &[
    "unwrap_or",
    "unwrap_or_else",
    "unwrap_or_default",
    "map_or",
    "map_or_else",
];

/// The read methods of a typed key.
const KEY_READS: &[&str] = &["on", "month"];

/// Whether the crate's production code is counted.
pub fn is_counted(krate: &str) -> bool {
    is_module_crate(krate) || matches!(krate, "engine" | "print" | "regforms")
}

/// A `SCREAMING_CASE` identifier: the name of a constant (a key).
fn is_constant_name(name: &str) -> bool {
    name.chars().any(|c| c.is_ascii_uppercase())
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// The reading of a key at `toks[i]` (a `.`): `KEY.on(` / `.opt(` / `.month(` with a constant
/// before the dot; the method name.
fn key_read_at(toks: &[Token], i: usize) -> Option<&'static str> {
    let receiver = toks.get(i.checked_sub(1)?)?.ident()?;
    if !is_constant_name(receiver) {
        return None;
    }
    KEY_READS
        .iter()
        .copied()
        .find(|m| is_method_call(toks, i, m))
}

/// Whether the chain after the call whose `(` is at `toks[open]` reaches a fallback through `?` and
/// `.name(…)` / `.name` steps.
fn falls_back(toks: &[Token], open: usize) -> bool {
    let mut j = lexer::skip_group(toks, open);
    loop {
        match toks.get(j) {
            Some(t) if t.is_punct('?') => j += 1,
            Some(t) if t.is_punct('.') => {
                let Some(name) = toks.get(j + 1).and_then(Token::ident) else {
                    return false;
                };
                if FALLBACKS.contains(&name) {
                    return true;
                }
                match toks.get(j + 2) {
                    Some(p) if p.is_punct('(') => j = lexer::skip_group(toks, j + 2),
                    _ => j += 2,
                }
            }
            _ => return false,
        }
    }
}

/// The readings with a fallback of one file: `(line, what)`.
pub fn places(toks: &[Token]) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    for i in 0..toks.len() {
        let read = if string_read_at(toks, i) {
            toks.get(i + 1).and_then(Token::ident).map(str::to_string)
        } else {
            key_read_at(toks, i).map(str::to_string)
        };
        let Some(name) = read else { continue };
        if falls_back(toks, i + 2) {
            out.push((toks[i].line, format!(".{name}(")));
        }
    }
    out
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    for (krate, units) in &input.sources {
        if !is_counted(krate) {
            continue;
        }
        for u in units {
            for (line, what) in places(&u.code) {
                count(
                    &mut out,
                    u.path.clone(),
                    format!("{}:{line} {what}", u.path),
                );
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::{strip_cfg_test, tokenize};

    fn found(src: &str) -> Vec<String> {
        places(&strip_cfg_test(tokenize(src)))
            .into_iter()
            .map(|(_, w)| w)
            .collect()
    }

    #[test]
    fn counts_the_readings_with_a_fallback() {
        let src = r#"
fn f(ctx: &C, d: Date) -> Result<()> {
    let a = ctx.norm_str("x", d).unwrap_or_default();
    let b = ctx.norm_version(CODE, d)?.map(|p| p.value).unwrap_or(0);
    let e = MIN_WAGE.on(ctx, d).unwrap_or(Amount::ZERO);
    let g = CPI.month(ctx, p)?.map_or(dec!(100), |x| x);
    let h = MIN_WAGE.on(ctx, d)?;
    let i = ctx.norm_str("x", d)?;
    let j = items.on(x).unwrap_or(0);
    let k = ctx.norm("x", d).ok().map(|x| x * 2).unwrap_or(1);
    Ok(())
}
#[cfg(test)]
mod tests { fn t() { let _ = K.on(ctx, d).unwrap_or(0); } }
"#;
        assert_eq!(
            found(src),
            vec![".norm_str(", ".norm_version(", ".on(", ".month(", ".norm("]
        );
    }
}
