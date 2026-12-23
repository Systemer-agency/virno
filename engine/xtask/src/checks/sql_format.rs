//! `sql-format`: SQL text is not composed from data. A query is a constant text with `?N`
//! parameters; whatever `format!`, `write!` or `push_str` substitutes into it must be a piece of
//! SQL that the code itself owns, never a value that came from a request. The only place that turns
//! a value into a piece of SQL text is `engine::platform::sql` (`engine/src/platform/sql.rs`): an
//! identifier checked against the metadata, a JSON path as a parameter, a column of a dimension or
//! a resource by number, a sort direction from an enum, a list of placeholders.
//!
//! **What is a site.** In the production code (outside `#[cfg(test)]`) of `engine`, `mod-*`,
//! `print`, `regforms`, `report-builder`, `server` and `store`, a string literal shaped like SQL
//! ([`is_sql_shaped`]: an upper-case SQL keyword as a whole word (`SELECT`, `FROM`, `WHERE`,
//! `JOIN`, `ORDER BY`, `AND`, `IS NULL`, `CASE WHEN`, …), a JSON function of SQLite, a placeholder
//! `?{…}` or a numbered register column `d{…}` / `r{…}`) that is the template of `format!` /
//! `format_args!` / `write!` / `writeln!`; a template that writes into a SQL buffer (a variable
//! given SQL text in the same function), and an argument of `push_str` / `+=` into such a buffer.
//!
//! **What may be substituted** (each `{…}` of the template, positional, named or captured):
//! - a constant: an identifier in `SCREAMING_CASE` (also at the end of a path), a literal;
//! - a call of a `sql::…` helper (`sql::dim(n)`, `crate::platform::sql::field(…)`), or of the
//!   parameter list: `p.push(v)` (`SqlParams::push` gives `?N`);
//! - a number: `….len()`, `i64::from(…)` and the other integer types;
//! - a variable of the same function whose every binding (`let`, `=`, `+=`, `.push(…)`,
//!   `.push_str(…)`, `write!`, `for … in`) is such an expression, or a `format!`, `if`/`match` or
//!   block of them, a `.join(…)` of such a list, `[…]`/`vec![…]` of them, or a `.map(|…| …)` whose
//!   body is one; or a parameter of the function with the type `&'static str` (text written in the
//!   code, which a request cannot supply).
//!
//! Anything else is a finding: a field (`layout.qty`), a call of another function, a parameter of
//! type `&str`, a closure parameter. Key: file, count of templates (or pushes) with an unsafe
//! substitution. The rewrite only lowers the counts; growth needs `SQL_FORMAT_ALLOW_GROWTH='why'`.
//!
//! **Pieces**: a function that builds part of a query for another function returns `sql::Sql`. The
//! template of the macro `sql!` is a site whatever its shape; the text of a piece (`x.sql_text()`)
//! and its constructors (`Sql::lit`, `Sql::join`) are safe to substitute, because nothing else
//! makes a piece: a call of `from_checked` (reserved for the macro) or a method `sql_text` of
//! another type, outside the helpers, is a finding.
//!
//! A site whose substitutions the check cannot follow but which takes no value of a request (a name
//! from the schema catalog, the DDL that the generator composes from the declarations) is declared
//! at its place, `// sql-text: <why>` ([`SQL_TEXT`]), and is not counted.
//!
//! The check is lexical (no types): a variable is one name per function, shadowing included, and a
//! value that passes through a call of another function is not followed. When in doubt, it reports
//! a finding.

use std::collections::{BTreeMap, BTreeSet};

use crate::lexer::{self, Tok, Token, skip_group};
use crate::ratchet::{Findings, count};
use crate::workspace::{Input, is_module_crate};

/// The environment variable that lets `--write-allowlists` raise a count (its value says why).
pub const GROWTH_ENV: &str = "SQL_FORMAT_ALLOW_GROWTH";

/// Whether the crate's production code is scanned.
pub fn is_scanned(krate: &str) -> bool {
    is_module_crate(krate)
        || matches!(
            krate,
            "engine" | "print" | "regforms" | "report-builder" | "server" | "store"
        )
}

// ---------------------------------------------------------------------------------------------
// The shape of SQL

/// Upper-case words of SQL that mark a text as a query or a piece of one.
const KEYWORDS: &[&str] = &[
    "SELECT", "FROM", "WHERE", "JOIN", "INSERT", "UPDATE", "DELETE", "VALUES", "SET", "AND", "OR",
    "NOT", "IN", "IS", "NULL", "EXISTS", "LIKE", "ESCAPE", "CASE", "WHEN", "THEN", "ELSE", "END",
    "COALESCE", "IFNULL", "CAST", "SUM", "COUNT", "MIN", "MAX", "DISTINCT", "UNION", "LIMIT",
    "OFFSET", "ASC", "DESC", "GROUP", "ORDER", "HAVING", "AS", "ON", "WITH",
];

/// Two-keyword phrases that are SQL whatever surrounds them.
const PHRASES: &[&str] = &[
    "ORDER BY",
    "GROUP BY",
    "INSERT INTO",
    "DELETE FROM",
    "IS NULL",
    "IS NOT NULL",
    "NOT IN",
    "CASE WHEN",
    "LEFT JOIN",
    "SELECT DISTINCT",
    "UNION ALL",
];

/// Functions of SQLite that make a text SQL in any case.
const FUNCTIONS: &[&str] = &[
    "json_extract(",
    "json_each(",
    "json_array_length(",
    "json_type(",
];

/// The upper-case words of a text (ASCII letters, digits, `_`).
fn upper_words(text: &str) -> Vec<&str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty() && w.chars().any(|c| c.is_ascii_uppercase()))
        .filter(|w| !w.chars().any(|c| c.is_ascii_lowercase()))
        .collect()
}

/// Whether a template builds a placeholder (`?{n}`) or a numbered column of the registers
/// (`d{i}`, `r{i}` as a whole word): the pieces `sql::ph`, `sql::dim`, `sql::res` give.
fn numbered(text: &str) -> bool {
    let c: Vec<char> = text.chars().collect();
    (0..c.len()).any(|i| {
        c.get(i + 1) == Some(&'{')
            && c.get(i + 2) != Some(&'{')
            && (c[i] == '?'
                || (matches!(c[i], 'd' | 'r')
                    && (i == 0 || !(c[i - 1].is_alphanumeric() || matches!(c[i - 1], '_' | '}')))))
    })
}

/// Words of [`KEYWORDS`] that make a text SQL alone (`({a} AND {b})`); the others (`IN`, `AS`,
/// `SET`, `ASC`, `END`, …) are too often English or a code by themselves.
const STRONG: &[&str] = &[
    "SELECT", "FROM", "WHERE", "JOIN", "AND", "OR", "EXISTS", "LIKE", "COALESCE", "IFNULL", "NULL",
    "CASE", "UPDATE", "DELETE", "INSERT",
];

/// Whether a text has the shape of SQL: a JSON function of SQLite, a placeholder or a numbered
/// column ([`numbered`]), a phrase of [`PHRASES`], a word of [`STRONG`], or two different words
/// of [`KEYWORDS`].
pub fn is_sql_shaped(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if FUNCTIONS.iter().any(|f| lower.contains(f)) || numbered(text) {
        return true;
    }
    let words = upper_words(text);
    let joined = words.join(" ");
    if PHRASES.iter().any(|p| {
        joined == *p
            || joined.starts_with(&format!("{p} "))
            || joined.ends_with(&format!(" {p}"))
            || joined.contains(&format!(" {p} "))
    }) {
        return true;
    }
    let found: BTreeSet<&str> = words
        .iter()
        .copied()
        .filter(|w| KEYWORDS.contains(w))
        .collect();
    found.len() >= 2 || found.iter().any(|w| STRONG.contains(w))
}

// ---------------------------------------------------------------------------------------------
// Templates

/// One substitution of a template: `{}`, `{0}`, `{name}` (`:…` dropped).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hole {
    Next,
    Index(usize),
    Name(String),
}

/// The substitutions of a format template, in order (`{{` and `}}` are not substitutions).
pub fn holes(template: &str) -> Vec<Hole> {
    let c: Vec<char> = template.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '{' if c.get(i + 1) == Some(&'{') => i += 2,
            '}' if c.get(i + 1) == Some(&'}') => i += 2,
            '{' => {
                let mut j = i + 1;
                while j < c.len() && c[j] != '}' {
                    j += 1;
                }
                let spec: String = c[i + 1..j.min(c.len())].iter().collect();
                let arg = spec.split(':').next().unwrap_or("").trim().to_string();
                out.push(if arg.is_empty() {
                    Hole::Next
                } else if let Ok(n) = arg.parse::<usize>() {
                    Hole::Index(n)
                } else {
                    Hole::Name(arg)
                });
                i = j + 1;
            }
            _ => i += 1,
        }
    }
    out
}

/// The top-level comma-separated parts of `toks` (a group's inside).
fn split_commas(toks: &[Token]) -> Vec<&[Token]> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut j = 0;
    while j < toks.len() {
        match toks[j].tok {
            Tok::Punct('(' | '[' | '{') => {
                j = skip_group(toks, j);
                continue;
            }
            Tok::Punct(',') => {
                out.push(&toks[start..j]);
                start = j + 1;
            }
            _ => {}
        }
        j += 1;
    }
    if start < toks.len() {
        out.push(&toks[start..]);
    }
    out
}

/// The arguments of a call, without a trailing comma.
fn args(toks: &[Token]) -> &[Token] {
    match toks {
        [rest @ .., last] if last.is_punct(',') => rest,
        all => all,
    }
}

/// A format macro call: the template and the expression of each of its substitutions.
#[derive(Debug)]
struct Template<'a> {
    line: u32,
    text: String,
    /// `(name shown, expression tokens)` of every substitution.
    values: Vec<(String, Vec<Token>)>,
    /// `write!(buf, …)`: the buffer.
    target: Option<&'a str>,
    /// Whether this is the template of [`PIECE_MACRO`], which is a site whatever its shape.
    piece: bool,
}

/// The format macro whose `!` is at `toks[i]` (`toks[i - 1]` is its name): `None` unless its
/// template is a string literal.
fn template_at(toks: &[Token], i: usize) -> Option<(Template<'_>, usize)> {
    let name = toks.get(i.checked_sub(1)?)?.ident()?;
    let writes = matches!(name, "write" | "writeln");
    if !(writes || matches!(name, "format" | "format_args" | PIECE_MACRO)) {
        return None;
    }
    if !(toks[i].is_punct('!') && toks.get(i + 1)?.is_punct('(')) {
        return None;
    }
    let end = skip_group(toks, i + 1);
    let inside = &toks[i + 2..end.saturating_sub(1)];
    let parts = split_commas(inside);
    let (target, rest) = if writes {
        let first = parts.first()?;
        let target = match first {
            [t] => t.ident(),
            [amp, t] if amp.is_punct('&') => t.ident(),
            [amp, m, t] if amp.is_punct('&') && m.is_ident("mut") => t.ident(),
            _ => None,
        };
        (target, &parts[1..])
    } else {
        (None, &parts[..])
    };
    let [lit, args @ ..] = rest else {
        return None;
    };
    let [
        Token {
            tok: Tok::Str(text),
            line,
        },
    ] = lit
    else {
        return None;
    };
    let text = lexer::unescape(text);
    let mut positional: Vec<&[Token]> = Vec::new();
    let mut named: BTreeMap<String, &[Token]> = BTreeMap::new();
    for a in args {
        match a {
            [n, eq, value @ ..]
                if eq.is_punct('=') && !value.first().is_some_and(|t| t.is_punct('=')) =>
            {
                if let Some(n) = n.ident() {
                    named.insert(n.to_string(), value);
                }
            }
            _ => positional.push(a),
        }
    }
    let mut next = 0;
    let mut values = Vec::new();
    for h in holes(&text) {
        let (shown, expr): (String, Vec<Token>) = match h {
            Hole::Next => {
                let e = positional.get(next).map(|e| e.to_vec()).unwrap_or_default();
                next += 1;
                (render(&e), e)
            }
            Hole::Index(n) => {
                let e = positional.get(n).map(|e| e.to_vec()).unwrap_or_default();
                (render(&e), e)
            }
            Hole::Name(n) => match named.get(&n) {
                Some(e) => (n.clone(), e.to_vec()),
                None => (
                    n.clone(),
                    vec![Token {
                        tok: Tok::Ident(n.clone()),
                        line: *line,
                    }],
                ),
            },
        };
        values.push((shown, expr));
    }
    Some((
        Template {
            line: *line,
            text,
            values,
            target,
            piece: name == PIECE_MACRO,
        },
        end,
    ))
}

/// The tokens as short source text, for the report.
fn render(toks: &[Token]) -> String {
    let mut out = String::new();
    for t in toks {
        match &t.tok {
            Tok::Ident(s) => {
                if out.ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                    out.push(' ');
                }
                out.push_str(s);
            }
            Tok::Str(s) => {
                out.push('"');
                out.push_str(s);
                out.push('"');
            }
            Tok::Punct(c) => out.push(*c),
            Tok::Num(_) | Tok::Other => out.push('…'),
        }
        if out.len() > 40 {
            out.push('…');
            break;
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Bindings of a function

/// What the function binds a variable with.
#[derive(Debug, Default)]
struct Bindings {
    /// Name → right-hand sides.
    of: BTreeMap<String, Vec<Vec<Token>>>,
    /// Names bound by a pattern the check does not read (a tuple, a closure parameter): never
    /// safe.
    opaque: BTreeSet<String>,
    /// The function's parameters of type `&'static str`.
    statics: BTreeSet<String>,
    /// The closures of the function: their parameters are bound inside their bodies only.
    closures: Vec<Closure>,
}

/// The arguments of a closure's calls, by parameter: `(name, argument ranges)`, `None` for a
/// parameter with a pattern.
type CallArgs = Vec<Option<(String, Vec<std::ops::Range<usize>>)>>;

/// A closure: its parameters, the receiver whose items they are (`recv.map(|x| …)`; `None` if the
/// values are unknown) and its body, as token ranges of the function.
#[derive(Debug)]
struct Closure {
    names: Vec<String>,
    receiver: Option<std::ops::Range<usize>>,
    body: std::ops::Range<usize>,
    /// `name` of `let name = |…| …`.
    name: Option<String>,
    /// A closure bound by `let name = |a, b| …`: the arguments of its calls `name(x, y)` in the
    /// function, by parameter (`None` for a parameter with a pattern, which is never safe).
    calls: Option<CallArgs>,
}

fn is_screaming(name: &str) -> bool {
    name.chars().any(|c| c.is_ascii_uppercase())
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// Integer and float types: a call of their path gives a number.
const NUMBERS: &[&str] = &[
    "i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32", "u64", "u128", "usize", "f32",
    "f64",
];

/// Pairs the names of a tuple pattern (`a, mut b` inside the brackets) with the elements of a tuple
/// expression of the same length; `None` for another pattern or expression.
fn tuple_pairs<'t>(pat: &[Token], rhs: &'t [Token]) -> Option<Vec<(String, &'t [Token])>> {
    if !(rhs.first()?.is_punct('(') && skip_group(rhs, 0) == rhs.len()) {
        return None;
    }
    let names = split_commas(pat);
    let values = split_commas(args(&rhs[1..rhs.len() - 1]));
    if names.len() != values.len() || names.len() < 2 {
        return None;
    }
    names
        .into_iter()
        .zip(values)
        .map(|(n, v)| match n {
            [m, n] if m.is_ident("mut") => Some((n.ident()?.to_string(), v)),
            [n] => Some((n.ident()?.to_string(), v)),
            _ => None,
        })
        .collect()
}

/// `[…]` of literals only (tuples of them, `true`, `false`).
fn literal_array(toks: &[Token]) -> bool {
    toks.first().is_some_and(|t| t.is_punct('['))
        && skip_group(toks, 0) == toks.len()
        && toks.iter().all(|t| match &t.tok {
            Tok::Str(_) | Tok::Num(_) | Tok::Other | Tok::Punct(_) => true,
            Tok::Ident(w) => w == "true" || w == "false",
        })
}

/// Whether `toks[i]` starts a statement (after `;`, `{`, `}` or at the start).
fn statement_start(toks: &[Token], i: usize) -> bool {
    i == 0
        || toks
            .get(i - 1)
            .is_some_and(|t| t.is_punct(';') || t.is_punct('{') || t.is_punct('}'))
}

/// The index of the `;` (or the end) that ends the expression starting at `toks[from]`.
fn expr_end(toks: &[Token], from: usize) -> usize {
    let mut j = from;
    while j < toks.len() {
        match toks[j].tok {
            Tok::Punct('(' | '[' | '{') => j = skip_group(toks, j),
            Tok::Punct(';') => return j,
            Tok::Punct(')' | ']' | '}') => return j,
            _ => j += 1,
        }
    }
    toks.len()
}

/// The idents of a pattern (a tuple, a struct pattern, closure parameters): all names but
/// paths (`Some(…)`, `a::B`), `mut`, `ref`, `_` and type annotations (`c: &str`).
fn pattern_names(toks: &[Token]) -> Vec<String> {
    let mut out = Vec::new();
    let mut k = 0;
    while k < toks.len() {
        let t = &toks[k];
        let colon = |i: usize| toks.get(i).is_some_and(|x| x.is_punct(':'));
        if t.is_punct(':') && !colon(k + 1) && !(k > 0 && colon(k - 1)) {
            // A type annotation: to the next `,` at the top level.
            let mut j = k + 1;
            while j < toks.len() && !toks[j].is_punct(',') {
                if toks[j].is_punct('(') || toks[j].is_punct('[') {
                    j = skip_group(toks, j);
                } else if toks[j].is_punct('<') {
                    j = skip_angle(toks, j);
                } else {
                    j += 1;
                }
            }
            k = j;
            continue;
        }
        k += 1;
        let Some(name) = t.ident() else { continue };
        let path = (colon(k) && colon(k + 1))
            || toks
                .get(k)
                .is_some_and(|n| n.is_punct('(') || n.is_punct('{'))
            || (k >= 2 && colon(k - 2));
        if path || matches!(name, "mut" | "ref" | "_") || name.starts_with(char::is_uppercase) {
            continue;
        }
        out.push(name.to_string());
    }
    out
}

/// Records the parameters of `fn name(…)`: those of type `&'static str`, and the other names. The
/// lexer does not keep lifetime names, so `'static` is read from the source line of the parameter.
fn fn_params(params: &[Token], lines: &[&str], b: &mut Bindings) {
    for p in split_commas(params) {
        let Some(colon) = p.iter().position(|t| t.is_punct(':')) else {
            continue;
        };
        let names = pattern_names(&p[..colon]);
        let ty = &p[colon + 1..];
        let shape = matches!(ty, [amp, Token { tok: Tok::Other, .. }, s] if amp.is_punct('&') && s.is_ident("str"));
        for n in names {
            let line = usize::try_from(p[0].line)
                .ok()
                .and_then(|l| lines.get(l.saturating_sub(1)))
                .copied()
                .unwrap_or("");
            let is_static_str = shape
                && line
                    .split_whitespace()
                    .collect::<String>()
                    .contains(&format!("{n}:&'staticstr"));
            if is_static_str {
                b.statics.insert(n);
            } else {
                b.opaque.insert(n);
            }
        }
    }
}

/// Iterator adapters whose closure takes an item of the receiver.
const ITEM_ADAPTERS: &[&str] = &[
    "map",
    "for_each",
    "filter_map",
    "flat_map",
    "filter",
    "any",
    "all",
    "find",
    "inspect",
    "take_while",
    "skip_while",
    "position",
];

/// For a closure at `toks[i]` (`|`) that is the argument of `recv.map(…)` and the like: the
/// tokens of `recv` (a collection is safe exactly when its items are).
fn item_receiver(toks: &[Token], i: usize) -> Option<std::ops::Range<usize>> {
    let open = i.checked_sub(1)?;
    let name = toks.get(open.checked_sub(1)?)?.ident()?;
    let dot = open.checked_sub(2)?;
    if !(toks[open].is_punct('(') && ITEM_ADAPTERS.contains(&name) && toks[dot].is_punct('.')) {
        return None;
    }
    // Back over the chain: idents, `.`, `::`, `?`, `&`, groups.
    let mut k = dot;
    while k > 0 {
        let prev = &toks[k - 1];
        match &prev.tok {
            Tok::Punct(')' | ']') => k = group_start(toks, k - 1)?,
            Tok::Ident(w)
                if matches!(
                    w.as_str(),
                    "in" | "let" | "return" | "for" | "if" | "match" | "while" | "else" | "mut"
                ) =>
            {
                break;
            }
            Tok::Punct('.' | ':' | '?')
            | Tok::Ident(_)
            | Tok::Str(_)
            | Tok::Num(_)
            | Tok::Other => k -= 1,
            Tok::Punct(_) => break,
        }
    }
    Some(k..dot)
}

/// The name of the closure at `toks[i]` (`|`) bound by `let [mut] name = |…|`.
fn closure_name(toks: &[Token], i: usize) -> Option<&str> {
    let eq = toks.get(i.checked_sub(1)?)?;
    let name = toks.get(i.checked_sub(2)?)?.ident()?;
    let before = toks.get(i.checked_sub(3)?)?;
    (eq.is_punct('=') && (before.is_ident("let") || before.is_ident("mut"))).then_some(name)
}

/// The arguments of the calls `name(…)` in the function, by the parameters of the closure.
fn closure_calls(toks: &[Token], name: &str, params: &[Token]) -> CallArgs {
    let mut out: CallArgs = split_commas(args(params))
        .into_iter()
        .map(|p| {
            let names = pattern_names(p);
            let simple = !p.iter().any(|t| t.is_punct('('));
            match names.as_slice() {
                [one] if simple => Some((one.clone(), Vec::new())),
                _ => None,
            }
        })
        .collect();
    for k in 0..toks.len() {
        let call = toks[k].is_ident(name)
            && toks.get(k + 1).is_some_and(|t| t.is_punct('('))
            && !(k > 0 && (toks[k - 1].is_punct('.') || toks[k - 1].is_ident("let")));
        if !call {
            continue;
        }
        let end = skip_group(toks, k + 1);
        let mut start = k + 2;
        let mut n = 0;
        let mut j = start;
        while j < end - 1 {
            match toks[j].tok {
                Tok::Punct('(' | '[' | '{') => {
                    j = skip_group(toks, j);
                    continue;
                }
                Tok::Punct(',') => {
                    if let Some(Some((_, a))) = out.get_mut(n) {
                        a.push(start..j);
                    }
                    n += 1;
                    start = j + 1;
                }
                _ => {}
            }
            j += 1;
        }
        if start < end - 1
            && let Some(Some((_, a))) = out.get_mut(n)
        {
            a.push(start..end - 1);
        }
    }
    out
}

/// The body of a closure whose parameters end at `toks[after]` (the token after the closing
/// `|`): a block, or an expression to the `,` / `)` / `;` that ends it.
fn closure_body_range(toks: &[Token], after: usize) -> std::ops::Range<usize> {
    let mut j = after;
    // `-> T`
    if toks.get(j).is_some_and(|t| t.is_punct('-'))
        && toks.get(j + 1).is_some_and(|t| t.is_punct('>'))
    {
        while j < toks.len() && !toks[j].is_punct('{') {
            j += 1;
        }
    }
    if toks.get(j).is_some_and(|t| t.is_punct('{')) {
        return j..skip_group(toks, j);
    }
    while j < toks.len() {
        match toks[j].tok {
            Tok::Punct('(' | '[' | '{') => j = skip_group(toks, j),
            Tok::Punct(',' | ')' | ']' | '}' | ';') => break,
            _ => j += 1,
        }
    }
    after..j
}

/// The index of the bracket that opens the group closing at `toks[close]`.
fn group_start(toks: &[Token], close: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut k = close;
    loop {
        match toks[k].tok {
            Tok::Punct(')' | ']' | '}') => depth += 1,
            Tok::Punct('(' | '[' | '{') => {
                depth -= 1;
                if depth == 0 {
                    return Some(k);
                }
            }
            _ => {}
        }
        k = k.checked_sub(1)?;
    }
}

/// Whether the `|` at `toks[i]` opens the parameters of a closure (not an `|` / `||` operator).
fn closure_start(toks: &[Token], i: usize) -> bool {
    let Some(prev) = i.checked_sub(1).and_then(|k| toks.get(k)) else {
        return true;
    };
    match &prev.tok {
        Tok::Punct(c) => matches!(c, '(' | ',' | '=' | '&' | '{' | ';' | '>' | '['),
        Tok::Ident(w) => matches!(w.as_str(), "move" | "return"),
        Tok::Str(_) | Tok::Num(_) | Tok::Other => false,
    }
}

fn bindings(f: &[Token], lines: &[&str]) -> Bindings {
    let mut b = Bindings::default();
    // the parameters: `fn name<…>(params)`
    if let Some(open) = f.iter().position(|t| t.is_punct('(')) {
        let close = skip_group(f, open);
        fn_params(&f[open + 1..close.saturating_sub(1)], lines, &mut b);
    }
    let add = |b: &mut Bindings, name: &str, rhs: &[Token]| {
        b.of.entry(name.to_string()).or_default().push(rhs.to_vec());
    };
    let mut i = 0;
    while i < f.len() {
        let t = &f[i];
        // Closure parameters: of `.map(|x| …)` and the like, the item of the receiver.
        if t.is_punct('|')
            && closure_start(f, i)
            && let Some(close) = f[i + 1..].iter().position(|x| x.is_punct('|'))
        {
            let params = &f[i + 1..i + 1 + close];
            let names = pattern_names(params);
            let receiver = item_receiver(f, i)
                .filter(|_| names.len() == 1 && !params.iter().any(|t| t.is_punct('(')));
            let name = closure_name(f, i);
            let calls = name.map(|n| closure_calls(f, n, params));
            b.closures.push(Closure {
                names,
                receiver,
                body: closure_body_range(f, i + close + 2),
                name: name.map(str::to_string),
                calls,
            });
            i += close + 2;
            continue;
        }
        if t.is_ident("let") {
            let Some(eq) = (i + 1..f.len()).find(|&k| {
                f[k].is_punct('=')
                    && !f
                        .get(k + 1)
                        .is_some_and(|x| x.is_punct('=') || x.is_punct('>'))
                    || f[k].is_punct(';')
            }) else {
                break;
            };
            let mut pat = &f[i + 1..eq];
            if let Some(colon) = pat.iter().position(|x| x.is_punct(':')) {
                pat = &pat[..colon];
            }
            let pat = match pat {
                [m, rest @ ..] if m.is_ident("mut") => rest,
                rest => rest,
            };
            let conditional = i > 0
                && (f[i - 1].is_ident("if")
                    || f[i - 1].is_ident("while")
                    || f[i - 1].is_punct('&'));
            match pat {
                [n] if !conditional && f[eq].is_punct('=') => {
                    if let Some(n) = n.ident() {
                        let end = expr_end(f, eq + 1);
                        add(&mut b, n, &f[eq + 1..end]);
                    }
                }
                [open, .., close]
                    if !conditional
                        && f[eq].is_punct('=')
                        && open.is_punct('(')
                        && close.is_punct(')')
                        && let Some(pairs) = tuple_pairs(&pat[1..pat.len() - 1], {
                            let end = expr_end(f, eq + 1);
                            &f[eq + 1..end]
                        }) =>
                {
                    // `let (a, b) = (x, y);`
                    for (n, rhs) in pairs {
                        add(&mut b, &n, rhs);
                    }
                }
                _ => {
                    for n in pattern_names(pat) {
                        b.opaque.insert(n);
                    }
                }
            }
            i = eq + 1;
            continue;
        }
        if t.is_ident("for")
            && let Some(inn) = (i + 1..f.len()).find(|&k| f[k].is_ident("in"))
        {
            let pat = &f[i + 1..inn];
            let mut end = inn + 1;
            while end < f.len() && !f[end].is_punct('{') {
                if f[end].is_punct('(') || f[end].is_punct('[') {
                    end = skip_group(f, end);
                } else {
                    end += 1;
                }
            }
            let iterable = &f[inn + 1..end];
            match pat {
                [n] if n.ident().is_some() => add(&mut b, n.ident().unwrap_or(""), iterable),
                _ if literal_array(iterable) => {
                    // `for (own, other) in [("dr", "cr"), ("cr", "dr")]` binds constants.
                    let constant = [Token {
                        tok: Tok::Str(String::new()),
                        line: t.line,
                    }];
                    for n in pattern_names(pat) {
                        add(&mut b, &n, &constant);
                    }
                }
                _ => {
                    for n in pattern_names(pat) {
                        b.opaque.insert(n);
                    }
                }
            }
            i = inn + 1;
            continue;
        }
        if statement_start(f, i)
            && let Some(name) = t.ident()
        {
            // `name = rhs;`, `name += rhs;`
            let assign = f.get(i + 1).is_some_and(|x| x.is_punct('='))
                && !f
                    .get(i + 2)
                    .is_some_and(|x| x.is_punct('=') || x.is_punct('>'));
            let add_assign = f.get(i + 1).is_some_and(|x| x.is_punct('+'))
                && f.get(i + 2).is_some_and(|x| x.is_punct('='));
            if assign || add_assign {
                let from = if assign { i + 2 } else { i + 3 };
                let end = expr_end(f, from);
                add(&mut b, name, &f[from..end]);
                i = end;
                continue;
            }
            // `name.push(arg);`, `name.push_str(arg);`, `name.extend(arg);`
            if f.get(i + 1).is_some_and(|x| x.is_punct('.'))
                && f.get(i + 2).is_some_and(|x| {
                    x.is_ident("push") || x.is_ident("push_str") || x.is_ident("extend")
                })
                && f.get(i + 3).is_some_and(|x| x.is_punct('('))
            {
                let close = skip_group(f, i + 3);
                add(&mut b, name, args(&f[i + 4..close.saturating_sub(1)]));
                i = close;
                continue;
            }
        }
        // `write!(name, …)`: a binding with the whole macro call
        if (t.is_ident("write") || t.is_ident("writeln"))
            && f.get(i + 1).is_some_and(|x| x.is_punct('!'))
            && let Some((tpl, end)) = template_at(f, i + 1)
            && let Some(target) = tpl.target
        {
            add(&mut b, target, &f[i..end]);
            i = end;
            continue;
        }
        i += 1;
    }
    b
}

// ---------------------------------------------------------------------------------------------
// Safe expressions

struct Judge<'a> {
    /// The tokens of the function.
    f: &'a [Token],
    /// How deep the calls of closures of the function go (a guard against `g(g(x))`).
    depth: usize,
    b: &'a Bindings,
    /// The methods of `SqlParams` ([`params_methods`]).
    params: &'a BTreeSet<String>,
    /// Variables currently held safe (the greatest fixed point).
    safe: BTreeSet<String>,
    /// Inside closures: their parameters, safe (`true`) or not, which the bindings of the
    /// function do not decide.
    scope: BTreeMap<String, bool>,
}

/// Methods that keep a value as it is (or turn a list of pieces into one piece).
const TRANSPARENT: &[&str] = &[
    "as_str",
    "as_ref",
    "clone",
    "to_string",
    "to_owned",
    "into",
    "iter",
    "into_iter",
    "cloned",
    "copied",
    "collect",
    "join",
    "concat",
    "trim",
    "rev",
    "as_slice",
    "as_deref",
    "borrow",
    "unwrap_or_default",
];

impl<'a> Judge<'a> {
    /// The judge inside the bodies of the closures that hold the token `at` of the function `f`:
    /// the parameters of each are safe exactly when its receiver is.
    fn at(&self, f: &[Token], at: usize) -> Judge<'a> {
        let mut scope: Vec<&Closure> = self
            .b
            .closures
            .iter()
            .filter(|c| c.body.contains(&at))
            .collect();
        scope.sort_by_key(|c| c.body.start);
        let mut judge = self.clone_with(self.safe.clone());
        for c in scope {
            judge = judge.with_params(f, c);
        }
        judge
    }

    /// The judge inside the body of the closure `c`: a parameter is safe when the items of the
    /// receiver are safe or, for a closure bound by `let`, when the argument of every call is. The
    /// function's variables that are bound in the closure body are judged again with its
    /// parameters.
    fn with_params(&self, f: &[Token], c: &Closure) -> Judge<'a> {
        let items = c.receiver.clone().is_some_and(|r| self.expr(&f[r]));
        let mut scope = self.scope.clone();
        for n in &c.names {
            let by_calls = c.calls.as_ref().is_some_and(|calls| {
                calls.iter().flatten().any(|(p, args)| {
                    p == n && !args.is_empty() && args.iter().all(|a| self.expr(&f[a.clone()]))
                })
            });
            scope.insert(n.clone(), items || by_calls);
        }
        let depth = self.depth + 1;
        Judge {
            f: self.f,
            depth,
            b: self.b,
            params: self.params,
            safe: safe_vars(self.f, self.b, self.params, &scope, depth),
            scope,
        }
    }

    fn clone_with(&self, safe: BTreeSet<String>) -> Judge<'a> {
        Judge {
            f: self.f,
            depth: self.depth,
            b: self.b,
            params: self.params,
            safe,
            scope: self.scope.clone(),
        }
    }

    fn var(&self, name: &str) -> bool {
        if let Some(safe) = self.scope.get(name) {
            return *safe;
        }
        self.b.statics.contains(name) || self.safe.contains(name)
    }

    /// Whether an expression gives SQL the code owns.
    fn expr(&self, toks: &[Token]) -> bool {
        let mut toks = toks;
        // Leading `&`, `*`, `mut`, trailing `?`.
        while let [first, rest @ ..] = toks
            && (first.is_punct('&') || first.is_punct('*') || first.is_ident("mut"))
        {
            toks = rest;
        }
        while let [rest @ .., last] = toks
            && last.is_punct('?')
        {
            toks = rest;
        }
        match toks {
            [] => false,
            [t] => match &t.tok {
                Tok::Str(_) | Tok::Num(_) | Tok::Other => true,
                Tok::Ident(n) => is_screaming(n) || self.var(n) || n == "true" || n == "false",
                Tok::Punct(_) => false,
            },
            _ => self.compound(toks),
        }
    }

    fn compound(&self, toks: &[Token]) -> bool {
        let first = &toks[0];
        // a block, `if`, `match`
        if first.is_punct('{') && skip_group(toks, 0) == toks.len() {
            return self.block(&toks[1..toks.len() - 1]);
        }
        if first.is_ident("if") {
            return self.if_expr(toks);
        }
        if first.is_ident("match") {
            return self.match_expr(toks);
        }
        if first.is_ident("return") || first.is_ident("continue") || first.is_ident("break") {
            return true;
        }
        // `[a, b]`, `vec![a, b]`, a tuple
        if (first.is_punct('[') || first.is_punct('(')) && skip_group(toks, 0) == toks.len() {
            return self.elements(&toks[1..toks.len() - 1]);
        }
        if first.is_ident("vec") && toks.get(1).is_some_and(|t| t.is_punct('!')) && toks.len() > 2 {
            let open = 2;
            if skip_group(toks, open) == toks.len() {
                return self.elements(&toks[open + 1..toks.len() - 1]);
            }
        }
        // A format macro: every substitution must be safe.
        if (first.is_ident("format") || first.is_ident("write") || first.is_ident("writeln"))
            && toks.get(1).is_some_and(|t| t.is_punct('!'))
        {
            return match template_at(toks, 1) {
                Some((tpl, end)) if end == toks.len() => {
                    tpl.values.iter().all(|(_, e)| self.expr(e))
                }
                Some(_) | None => false,
            };
        }
        // A path: `X::Y::Z`, `X::f(…)`; a method chain.
        self.chain(toks)
    }

    /// Whether the elements of `[a, b]` / `(a, b)` / `[x; n]` are safe.
    fn elements(&self, inner: &[Token]) -> bool {
        let mut j = 0;
        while j < inner.len() {
            if inner[j].is_punct('(') || inner[j].is_punct('[') || inner[j].is_punct('{') {
                j = skip_group(inner, j);
                continue;
            }
            if inner[j].is_punct(';') {
                return self.expr(&inner[..j]);
            }
            j += 1;
        }
        split_commas(args(inner)).into_iter().all(|e| self.expr(e))
    }

    fn block(&self, inner: &[Token]) -> bool {
        // The tail: after the last `;` at the top level.
        let mut start = 0;
        let mut j = 0;
        while j < inner.len() {
            match inner[j].tok {
                Tok::Punct('{') => {
                    j = skip_group(inner, j);
                    // A statement ending in a block (`for … { … }`, `if … { … }` without `;`) is
                    // not the tail unless it is the last.
                    let goes_on = inner.get(j).is_some_and(|t| {
                        t.is_punct('.')
                            || t.is_punct('?')
                            || t.is_punct(',')
                            || t.is_ident("else")
                            || t.is_ident("as")
                    });
                    if j < inner.len() && !goes_on {
                        start = j;
                    }
                    continue;
                }
                Tok::Punct('(' | '[') => {
                    j = skip_group(inner, j);
                    continue;
                }
                Tok::Punct(';') => start = j + 1,
                _ => {}
            }
            j += 1;
        }
        let tail = &inner[start..];
        if tail.is_empty() {
            // `{ …; return x; }`, `{ continue; }`
            return inner
                .iter()
                .any(|t| t.is_ident("return") || t.is_ident("continue") || t.is_ident("break"));
        }
        self.expr(tail)
    }

    fn if_expr(&self, toks: &[Token]) -> bool {
        // `if cond { a } else if … { b } else { c }`: the blocks after the conditions
        let mut j = 1;
        let mut blocks = Vec::new();
        while j < toks.len() {
            if toks[j].is_punct('{') {
                let end = skip_group(toks, j);
                blocks.push(&toks[j..end]);
                j = end;
                if toks.get(j).is_some_and(|t| t.is_ident("else")) {
                    j += 1;
                    if toks.get(j).is_some_and(|t| t.is_ident("if")) {
                        j += 1;
                    }
                    continue;
                }
                break;
            }
            if toks[j].is_punct('(') || toks[j].is_punct('[') {
                j = skip_group(toks, j);
            } else {
                j += 1;
            }
        }
        // `if … { "1" } else { "0" }.to_string()`
        let safe = blocks.len() >= 2 && blocks.iter().all(|b| self.expr(b));
        self.methods(toks, safe, j)
    }

    fn match_expr(&self, toks: &[Token]) -> bool {
        let Some(open) = (1..toks.len()).find(|&k| toks[k].is_punct('{')) else {
            return false;
        };
        if skip_group(toks, open) != toks.len() {
            return false;
        }
        let body = &toks[open + 1..toks.len() - 1];
        // arms: `pat => value,` or `pat => { … }`
        let mut j = 0;
        let mut ok = true;
        while j < body.len() {
            // to `=>`
            let mut k = j;
            while k + 1 < body.len() && !(body[k].is_punct('=') && body[k + 1].is_punct('>')) {
                if body[k].is_punct('(') || body[k].is_punct('[') || body[k].is_punct('{') {
                    k = skip_group(body, k);
                } else {
                    k += 1;
                }
            }
            if k + 1 >= body.len() {
                break;
            }
            let from = k + 2;
            let mut end = from;
            if body.get(from).is_some_and(|t| t.is_punct('{')) {
                end = skip_group(body, from);
            } else {
                while end < body.len() && !body[end].is_punct(',') {
                    if body[end].is_punct('(') || body[end].is_punct('[') || body[end].is_punct('{')
                    {
                        end = skip_group(body, end);
                    } else {
                        end += 1;
                    }
                }
            }
            ok &= self.expr(&body[from..end]);
            j = end;
            if body.get(j).is_some_and(|t| t.is_punct(',')) {
                j += 1;
            }
        }
        ok
    }

    /// A path or a method chain: `a::B`, `sql::dim(n)`, `p.push(x)`, `x.join(", ")`,
    /// `xs.iter().map(|x| …).collect::<Vec<_>>()`.
    fn chain(&self, toks: &[Token]) -> bool {
        // The head: a literal, a group, or a path `a::b::c` with an optional call.
        let head = match toks.first().map(|t| &t.tok) {
            Some(Tok::Str(_) | Tok::Num(_) | Tok::Other) => Some((true, 1)),
            // `vec![…]`
            Some(Tok::Ident(v))
                if v == "vec"
                    && toks.get(1).is_some_and(|t| t.is_punct('!'))
                    && toks.get(2).is_some_and(|t| t.is_punct('[')) =>
            {
                let end = skip_group(toks, 2);
                Some((self.elements(&toks[3..end - 1]), end))
            }
            Some(Tok::Punct('(' | '[')) => {
                let end = skip_group(toks, 0);
                Some((self.expr(&toks[..end]), end))
            }
            Some(Tok::Ident(_) | Tok::Punct(_)) | None => None,
        };
        let (head_safe, j) = match head {
            Some(h) => h,
            None => match self.path_head(toks) {
                Some(h) => h,
                None => return false,
            },
        };
        self.methods(toks, head_safe, j)
    }

    /// A path `a::b::c` with an optional call: whether it gives a safe value, and the index after.
    fn path_head(&self, toks: &[Token]) -> Option<(bool, usize)> {
        let mut segs: Vec<&str> = Vec::new();
        let mut j = 0;
        loop {
            segs.push(toks.get(j).and_then(Token::ident)?);
            j += 1;
            // `::`, with a turbofish
            if toks.get(j).is_some_and(|t| t.is_punct(':'))
                && toks.get(j + 1).is_some_and(|t| t.is_punct(':'))
            {
                j += 2;
                if toks.get(j).is_some_and(|t| t.is_punct('<')) {
                    j = skip_angle(toks, j);
                    if toks.get(j).is_some_and(|t| t.is_punct(':')) {
                        j += 2;
                    }
                }
                continue;
            }
            break;
        }
        if !toks.get(j).is_some_and(|t| t.is_punct('(')) {
            let safe = match segs.as_slice() {
                [one] => is_screaming(one) || self.var(one),
                [.., last] => is_screaming(last),
                [] => false,
            };
            return Some((safe, j));
        }
        let open = j;
        j = skip_group(toks, j);
        let inner = args(&toks[open + 1..j - 1]);
        let safe = match segs.as_slice() {
            // `sql::…(…)` is a helper of the only module of SQL pieces; `Sql::…(…)` is a piece.
            [.., "sql" | PIECE_TYPE, _] => true,
            [ty, ..] if NUMBERS.contains(ty) => true,
            ["String" | "Vec", "new" | "with_capacity"] => true,
            ["Ok" | "Some"] => self.expr(inner),
            // A closure of the function: its body is judged with the arguments of its calls.
            [one] => {
                let mut of = self
                    .b
                    .closures
                    .iter()
                    .filter(|c| c.name.as_deref() == Some(*one));
                self.depth < 4
                    && of.clone().next().is_some()
                    && of.all(|c| self.with_params(self.f, c).expr(&self.f[c.body.clone()]))
            }
            _ => false,
        };
        Some((safe, j))
    }

    /// The methods after the head of a chain.
    fn methods(&self, toks: &[Token], head_safe: bool, from: usize) -> bool {
        let mut safe = head_safe;
        let mut j = from;
        while j < toks.len() {
            if toks[j].is_punct('?') {
                j += 1;
                continue;
            }
            if !toks[j].is_punct('.') {
                return false;
            }
            let Some(m) = toks.get(j + 1).and_then(Token::ident) else {
                return false;
            };
            j += 2;
            if toks.get(j).is_some_and(|t| t.is_punct(':')) {
                j += 2;
                if toks.get(j).is_some_and(|t| t.is_punct('<')) {
                    j = skip_angle(toks, j);
                }
            }
            if !toks.get(j).is_some_and(|t| t.is_punct('(')) {
                // A field: not a piece of SQL the code owns.
                safe = false;
                continue;
            }
            let end = skip_group(toks, j);
            let call_args = args(&toks[j + 1..end - 1]);
            j = end;
            safe = match m {
                // A method of `SqlParams` (`push` gives `?N`) or the text of a piece.
                m if self.params.contains(m) || m == PIECE_TEXT => true,
                "len" | "count" => true,
                "map" | "flat_map" | "filter_map" => self.closure_body(call_args, safe),
                "chain" => safe && self.expr(call_args),
                "join" => safe && (call_args.is_empty() || self.expr(call_args)),
                m if TRANSPARENT.contains(&m) => safe,
                "filter" | "take" | "skip" | "enumerate" | "rev" => safe,
                _ => false,
            };
        }
        safe
    }

    /// Whether the result of `|params| body` (or a function path) of a `map` is safe; `items_safe`
    /// says whether the items it goes over are. The parameters are safe if the items are.
    fn closure_body(&self, args: &[Token], items_safe: bool) -> bool {
        let Some(first) = args.first() else {
            return false;
        };
        let start = usize::from(first.is_ident("move"));
        if !args.get(start).is_some_and(|t| t.is_punct('|')) {
            // A function path: `map(sql::dim)`, `map(str::to_string)`.
            let path: Vec<&str> = args.iter().filter_map(Token::ident).collect();
            return match path.as_slice() {
                [.., "sql", _] => true,
                [
                    "str" | "String" | "ToString" | "ToOwned",
                    "to_string" | "from" | "to_owned",
                ] => items_safe,
                _ => false,
            };
        }
        let Some(k) = args[start + 1..].iter().position(|t| t.is_punct('|')) else {
            return false;
        };
        let params = &args[start + 1..start + 1 + k];
        let body = &args[start + k + 2..];
        // `|…| -> T { … }`: the block
        let body = match body {
            [a, b, ..] if a.is_punct('-') && b.is_punct('>') => {
                match body.iter().position(|t| t.is_punct('{')) {
                    Some(k) => &body[k..],
                    None => return false,
                }
            }
            all => all,
        };
        let mut judge = self.clone_with(self.safe.clone());
        for n in pattern_names(params) {
            judge.scope.insert(n, items_safe);
        }
        judge.expr(body)
    }
}

/// The index after `<…>` that opens at `toks[i]`.
fn skip_angle(toks: &[Token], i: usize) -> usize {
    let mut depth = 0usize;
    let mut j = i;
    while j < toks.len() {
        if toks[j].is_punct('<') {
            depth += 1;
        } else if toks[j].is_punct('>') {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return j + 1;
            }
        }
        j += 1;
    }
    toks.len()
}

/// The variables held safe: the greatest set where every binding of each is a safe expression.
fn safe_vars(
    f: &[Token],
    b: &Bindings,
    params: &BTreeSet<String>,
    scope: &BTreeMap<String, bool>,
    depth: usize,
) -> BTreeSet<String> {
    let mut safe: BTreeSet<String> =
        b.of.keys()
            .filter(|n| !b.opaque.contains(*n) && !scope.contains_key(*n))
            .cloned()
            .collect();
    loop {
        let judge = Judge {
            f,
            depth,
            b,
            params,
            safe: safe.clone(),
            scope: scope.clone(),
        };
        let next: BTreeSet<String> = safe
            .iter()
            .filter(|n| b.of[*n].iter().all(|rhs| judge.expr(rhs)))
            .cloned()
            .collect();
        if next == safe {
            return safe;
        }
        safe = next;
    }
}

/// Whether a binding of the variable writes SQL text into it (the variable is a buffer of SQL).
fn is_sql_buffer(b: &Bindings, name: &str) -> bool {
    b.of.get(name).is_some_and(|rhss| {
        rhss.iter().any(|rhs| {
            rhs.iter().any(|t| match &t.tok {
                Tok::Str(s) => is_sql_shaped(&lexer::unescape(s)),
                Tok::Ident(_) | Tok::Punct(_) | Tok::Num(_) | Tok::Other => false,
            })
        })
    })
}

// ---------------------------------------------------------------------------------------------
// The check

/// One template (or push) with a substitution that is not a piece of SQL the code owns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Site {
    pub line: u32,
    /// The substitutions that are not safe, as written.
    pub unsafe_values: Vec<String>,
}

/// The functions of a token list: the tokens from `fn` to the end of the body (a nested
/// function is part of the one that holds it).
fn functions(toks: &[Token]) -> Vec<&[Token]> {
    let mut out = Vec::new();
    let mut k = 0;
    while k < toks.len() {
        if !(toks[k].is_ident("fn") && toks.get(k + 1).is_some_and(|t| t.ident().is_some())) {
            k += 1;
            continue;
        }
        let mut j = k + 2;
        let mut body = None;
        while j < toks.len() {
            match toks[j].tok {
                Tok::Punct('(' | '[') => j = skip_group(toks, j),
                Tok::Punct('{') => {
                    body = Some(j);
                    break;
                }
                Tok::Punct(';') => break,
                _ => j += 1,
            }
        }
        match body {
            Some(open) => {
                let end = skip_group(toks, open);
                out.push(&toks[k..end]);
                k = end;
            }
            None => k = j + 1,
        }
    }
    out
}

/// The sites of one function.
fn function_sites(f: &[Token], lines: &[&str], params: &BTreeSet<String>) -> Vec<Site> {
    let b = bindings(f, lines);
    let judge = Judge {
        f,
        depth: 0,
        b: &b,
        params,
        safe: safe_vars(f, &b, params, &BTreeMap::new(), 0),
        scope: BTreeMap::new(),
    };
    let mut out = Vec::new();
    for i in 1..f.len() {
        // templates
        if f[i].is_punct('!')
            && let Some((tpl, _)) = template_at(f, i)
        {
            let into_buffer = tpl.target.is_some_and(|t| is_sql_buffer(&b, t));
            if !(tpl.piece || is_sql_shaped(&tpl.text) || into_buffer) {
                continue;
            }
            let judge = judge.at(f, i);
            let bad: Vec<String> = tpl
                .values
                .iter()
                .filter(|(_, e)| !judge.expr(e))
                .map(|(shown, _)| shown.clone())
                .collect();
            if !bad.is_empty() {
                out.push(Site {
                    line: tpl.line,
                    unsafe_values: bad,
                });
            }
            continue;
        }
        // `buf.push_str(arg)`, `buf += arg` into a buffer of SQL
        let Some(name) = f[i - 1].ident() else {
            continue;
        };
        let arg: &[Token] = if f[i].is_punct('.')
            && f.get(i + 1).is_some_and(|t| t.is_ident("push_str"))
            && f.get(i + 2).is_some_and(|t| t.is_punct('('))
        {
            let end = skip_group(f, i + 2);
            args(&f[i + 3..end - 1])
        } else if f[i].is_punct('+') && f.get(i + 1).is_some_and(|t| t.is_punct('=')) {
            let end = expr_end(f, i + 2);
            &f[i + 2..end]
        } else {
            continue;
        };
        if !is_sql_buffer(&b, name) || judge.at(f, i).expr(arg) {
            continue;
        }
        // A template pushed is judged as a template (when it has the shape of SQL).
        let template = match arg {
            [amp, fm, bang, ..] if amp.is_punct('&') => fm.is_ident("format") && bang.is_punct('!'),
            [fm, bang, ..] => fm.is_ident("format") && bang.is_punct('!'),
            _ => false,
        };
        if template
            && let Some(k) = arg.iter().position(|t| t.is_punct('!'))
            && let Some((tpl, _)) = template_at(arg, k)
            && is_sql_shaped(&tpl.text)
        {
            continue;
        }
        out.push(Site {
            line: f[i].line,
            unsafe_values: vec![render(arg)],
        });
    }
    out
}

/// The sites of a file, given its tokens (production code) and its text; `params` holds the methods
/// of `SqlParams`.
pub fn sites(toks: &[Token], text: &str, params: &BTreeSet<String>) -> Vec<Site> {
    let lines: Vec<&str> = text.lines().collect();
    functions(toks)
        .into_iter()
        .flat_map(|f| function_sites(f, &lines, params))
        .collect()
}

/// The macro that makes a piece of SQL ([`PIECE_TYPE`]) from a template: its template is a site
/// whatever its shape (`engine/src/platform/sql.rs`).
pub const PIECE_MACRO: &str = "sql";

/// The type of a piece of SQL: only [`HELPERS`] and [`PIECE_MACRO`] make one, so its text
/// ([`PIECE_TEXT`]) and its constructors `Sql::…` are safe to substitute.
pub const PIECE_TYPE: &str = "Sql";

/// The method that gives the text of a piece.
pub const PIECE_TEXT: &str = "sql_text";

/// The constructor of a piece from a checked template: the macro calls it, nothing else may.
pub const PIECE_RAW: &str = "from_checked";

/// What would make a piece of SQL from any text outside the helpers: a call of [`PIECE_RAW`]
/// or a method [`PIECE_TEXT`] of another type. Each is a finding at its line.
fn forged_pieces(toks: &[Token]) -> Vec<Site> {
    let mut out = Vec::new();
    for (k, t) in toks.iter().enumerate() {
        let forged = t.is_ident(PIECE_RAW)
            || (t.is_ident(PIECE_TEXT) && k > 0 && toks[k - 1].is_ident("fn"));
        if forged {
            out.push(Site {
                line: t.line,
                unsafe_values: vec![t.ident().unwrap_or_default().to_string()],
            });
        }
    }
    out
}

/// The module of the helpers. It is not scanned (it is the one place that turns values into SQL
/// text, and its tests check what each helper writes); it is also the source of the methods of
/// `SqlParams`.
pub const HELPERS: &str = "engine/crates/engine/src/platform/sql.rs";

/// The public methods of `impl SqlParams` in [`HELPERS`], except `new` and `refs` (each gives a
/// piece of SQL with its values as parameters); only `push` if the tree has no such file.
pub fn params_methods(input: &Input) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = ["push".to_string()].into();
    let Some(unit) = input.units("engine").iter().find(|u| u.path == HELPERS) else {
        return out;
    };
    let toks = &unit.code;
    for i in 0..toks.len() {
        if !(toks[i].is_ident("impl") && toks.get(i + 1).is_some_and(|t| t.is_ident("SqlParams"))) {
            continue;
        }
        let Some(open) = (i..toks.len()).find(|&k| toks[k].is_punct('{')) else {
            continue;
        };
        let body = &toks[open..skip_group(toks, open)];
        for k in 2..body.len() {
            if body[k - 2].is_ident("pub")
                && body[k - 1].is_ident("fn")
                && let Some(name) = body[k].ident()
                && !matches!(name, "new" | "refs")
            {
                out.insert(name.to_string());
            }
        }
    }
    out
}

/// The marker that declares a site whose substitutions the lexical check cannot follow but which
/// takes no value of a request (a name from the schema catalog, a text that the DDL generator
/// composes from the declarations of the code): `// sql-text: <why>` on the line of the site or in
/// the comment lines right above it (declared at its owner, not as a line of an allowlist).
pub const SQL_TEXT: &str = "// sql-text:";

/// Whether the site on `line` of `text` is declared [`SQL_TEXT`] with a reason.
pub fn declared(text: &str, line: u32) -> bool {
    crate::checks::silent_fallbacks::marked(text, line, |l| {
        l.split_once(SQL_TEXT)
            .is_some_and(|(_, why)| !why.trim().is_empty())
    })
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let params = params_methods(input);
    let mut out = Findings::new();
    for (krate, units) in &input.sources {
        if !is_scanned(krate) {
            continue;
        }
        for u in units.iter().filter(|u| u.path != HELPERS) {
            let mut found = sites(&u.code, &u.text, &params);
            found.extend(forged_pieces(&u.code));
            for s in found.into_iter().filter(|s| !declared(&u.text, s.line)) {
                count(
                    &mut out,
                    u.path.clone(),
                    format!("{}:{} {}", u.path, s.line, s.unsafe_values.join(", ")),
                );
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_site_declared_at_its_place_with_a_reason() {
        let text = "// sql-text: a name of the catalog of the schema\nlet a = 1;\n\
                    let b = 2; // sql-text: a trigger of the declarations\n// sql-text:\nlet c = 3;\n";
        assert!(super::declared(text, 2));
        assert!(super::declared(text, 3));
        assert!(!super::declared(text, 5), "no reason");
    }

    use super::*;
    use crate::checks::fake::{input, krate};

    fn found(code: &str) -> Vec<String> {
        let toks = lexer::strip_cfg_test(lexer::tokenize(code));
        let params: BTreeSet<String> = ["push", "push_list", "json_field"]
            .into_iter()
            .map(String::from)
            .collect();
        sites(&toks, code, &params)
            .into_iter()
            .map(|s| format!("{} {}", s.line, s.unsafe_values.join(", ")))
            .collect()
    }

    #[test]
    fn the_shape_of_sql() {
        assert!(is_sql_shaped("SELECT {c} FROM t"));
        assert!(is_sql_shaped("{e} IS NULL"));
        assert!(is_sql_shaped("json_extract(body, '$.header.{f}')"));
        assert!(is_sql_shaped("({e} AND {v})"));
        assert!(is_sql_shaped("d{col} = ?{}"));
        assert!(is_sql_shaped("SUM(sign * r{i})"));
        assert!(!is_sql_shaped("Документ «{n}» від {d}"));
        assert!(!is_sql_shaped("{a}d{b}"));
        assert!(!is_sql_shaped("рядок {n}: IN"));
        assert!(!is_sql_shaped("{n} ASC"));
        assert!(!is_sql_shaped("{{d}} {x}"));
    }

    #[test]
    fn substitutions_of_a_template() {
        assert_eq!(
            holes("a {} {0} {name:>5} {{x}} {}"),
            [
                Hole::Next,
                Hole::Index(0),
                Hole::Name("name".into()),
                Hole::Next
            ]
        );
    }

    /// The forms the rule names: a field of a value, a parameter `&str` and a call of another
    /// function are findings; a constant, a helper `sql::…`, a placeholder of `SqlParams` and a
    /// variable bound to them are not.
    #[test]
    fn what_may_be_substituted() {
        let code = r#"
fn q(layout: &Layout, name: &str, table: &'static str, p: &mut SqlParams) -> String {
    let a = format!("SELECT {COLS} FROM {table} WHERE {} = ?1", sql::dim(layout.item));
    let b = format!("SELECT r{} FROM reg_movements", layout.qty);
    let c = format!("SELECT * FROM t WHERE json_extract(data, '$.{name}') = 1");
    let ph = p.push(name.to_string());
    let dir = if asc { "ASC" } else { "DESC" };
    let mut conds = vec![format!("x = {ph}")];
    conds.push(format!("y IN {}", p.push_list(ids)));
    let d = format!("SELECT 1 FROM t WHERE {} ORDER BY x {dir}", conds.join(" AND "));
    conds.push(other_sql(name));
    let e = format!("SELECT 1 FROM t WHERE {} LIMIT {}", conds.join(" AND "), list.len());
    e
}
"#;
        assert_eq!(
            found(code),
            [
                "4 layout.qty",
                "5 name",
                "10 conds.join(\" AND \")",
                "12 conds.join(\" AND \")"
            ]
        );
    }

    #[test]
    fn bindings_follow_branches_closures_and_loops() {
        let code = r#"
fn q(p: &mut SqlParams, rows: &[Row]) -> String {
    let key = match order {
        Order::Name => format!("ukey(name) {}", sql::dir(true)),
        Order::Code => "code".to_string(),
        Order::Bad => return Err(x),
    };
    let cols: Vec<String> = rows.iter().map(|r| sql::dim(r.n).to_string()).collect();
    let bad: Vec<String> = rows.iter().map(|r| format!("d{}", r.n)).collect();
    for (side, sign) in [("dr", 1), ("cr", -1)] {
        let s = format!("SELECT {side}_account FROM led_core_gl_entries ORDER BY {key}, {}", cols.join(", "));
    }
    let (lo, hi) = (p.push(1), p.push(2));
    let cond = |c: &str| -> String { format!("{c} > {lo}") };
    let w = format!("SELECT 1 FROM t WHERE x BETWEEN {lo} AND {hi} AND {}", cond("a"));
    let marks: Vec<String> = ["a", "b"].iter().map(|x| format!("{x} IS NULL")).collect();
    let m = format!("SELECT 1 FROM t WHERE {} AND {}", marks.join(" OR "), bad.join(", "));
    let mut sql = String::from("SELECT * FROM t WHERE 1");
    sql.push_str(" AND x = 1");
    sql.push_str(&rows[0].cond);
    let null = |c: &str| format!("{c} IS NULL");
    let n = format!("SELECT 1 FROM t WHERE {} OR {}", null("a"), null(&rows[0].x));
    sql
}
"#;
        assert_eq!(
            found(code),
            [
                "9 r.n",
                "17 bad.join(\", \")",
                "20 &rows[…].cond",
                "21 c",
                "22 null(\"a\"), null(&rows[…].x)"
            ]
        );
    }

    /// A closure parameter is bound only inside its body: the same name stands for the text of a
    /// request in one closure and for pieces of SQL in another.
    #[test]
    fn closure_parameters_are_scoped() {
        let code = r#"
fn q(name: &str, p: &mut SqlParams) -> String {
    let ok = name.chars().all(|c| c.is_ascii_alphanumeric());
    let cols = vec!["code".to_string()];
    let ph = p.push(1);
    let any: Vec<String> = cols.iter().map(|c| format!("{c} LIKE {ph}")).collect();
    let bad: Vec<String> = name.split(',').map(|c| format!("{c} IS NULL")).collect();
    let flag = if ok { "1" } else { "0" }.to_string();
    format!("SELECT 1 FROM t WHERE {} AND {flag}", any.join(" OR "))
}
"#;
        assert_eq!(found(code), ["7 c"]);
    }

    #[test]
    fn writes_and_pushes_into_a_buffer_of_sql() {
        let code = r#"
fn q(name: &str) -> String {
    let mut sql = String::new();
    write!(sql, "SELECT {name} FROM t").unwrap_or(());
    write!(sql, " {name}").unwrap_or(());
    sql += name;
    let mut msg = String::from("Документ");
    msg.push_str(name);
    write!(msg, " {name}").unwrap_or(());
    sql
}
"#;
        assert_eq!(found(code), ["4 name", "5 name", "6 name"]);
    }

    #[test]
    fn the_methods_of_sql_params_are_read_from_the_helpers() {
        let mut fake = input(
            vec![krate("engine"), krate("mod-a"), krate("kernel")],
            &[
                (
                    "engine",
                    "platform/sql.rs",
                    "pub struct SqlParams;\nimpl SqlParams {\n pub fn new() -> Self { SqlParams }\n                      pub fn push(&mut self) -> String { String::new() }\n                      pub fn json_in(&mut self, e: &str) -> String { format!(\"{e} IN (SELECT 1)\") }\n}\n",
                ),
                (
                    "mod-a",
                    "q.rs",
                    "fn f(p: &mut SqlParams, x: &str) -> String {\n let a = p.json_in(x);\n                      let b = p.other(x);\n format!(\"SELECT 1 FROM t WHERE {a} AND {b}\")\n}\n",
                ),
                (
                    "kernel",
                    "x.rs",
                    "fn f(x: &str) -> String { format!(\"SELECT {x} FROM t\") }",
                ),
            ],
        );
        let params = params_methods(&fake);
        assert_eq!(
            params.iter().map(String::as_str).collect::<Vec<_>>(),
            ["json_in", "push"]
        );
        fake.ownership = Err("not needed".into());
        let f = run(&fake).unwrap();
        // The helpers and the crates outside the scan are not counted.
        assert_eq!(f.keys().collect::<Vec<_>>(), ["modules/a/backend/src/q.rs"]);
        assert_eq!(
            f["modules/a/backend/src/q.rs"].at,
            ["modules/a/backend/src/q.rs:4 b"]
        );
    }

    /// A piece of SQL (`Sql`): the template of `sql!` is a site whatever its shape, the text of a
    /// piece and its constructors are safe, and a piece made any other way is a finding.
    #[test]
    fn pieces_of_sql() {
        let code = r#"
fn q(name: &str, p: &mut SqlParams) -> Sql {
    let ph = p.push(1);
    let a = crate::sql!("{name} = {ph}");
    let b = sql!("x = {ph}");
    let c = Sql::join(vec![a, b], " AND ");
    let d = format!("SELECT 1 FROM t WHERE {}", c.sql_text());
    let e = format!("SELECT 1 FROM t WHERE {}", other(name).sql_text());
    let f = Sql::from_checked(name.to_string());
    sql!("{}", Sql::lit("1").sql_text())
}
impl Fake {
    fn sql_text(&self) -> &str { &self.0 }
}
"#;
        let toks = lexer::strip_cfg_test(lexer::tokenize(code));
        let mut all = found(code);
        all.extend(
            forged_pieces(&toks)
                .into_iter()
                .map(|s| format!("{} {}", s.line, s.unsafe_values.join(", "))),
        );
        assert_eq!(all, ["4 name", "9 from_checked", "13 sql_text"]);
    }

    /// On the tree: the methods of `SqlParams` are where the rule reads them.
    #[test]
    fn the_helpers_of_the_tree() {
        let path = crate::workspace::backend_root().join(HELPERS);
        let text = std::fs::read_to_string(&path).unwrap();
        let fake = input(
            vec![krate("engine")],
            &[("engine", "platform/sql.rs", &text)],
        );
        let params = params_methods(&fake);
        for m in [
            "push",
            "push_list",
            "json_in",
            "ids_in",
            "included",
            "excluded",
        ] {
            assert!(params.contains(m), "{m}: {params:?}");
        }
        assert!(!params.contains("new") && !params.contains("refs"));
    }
}
