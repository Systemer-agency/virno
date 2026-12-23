//! `law-literals`: finds norms of Ukrainian law written in code as literals. A norm is versioned
//! data (a value with «діє з», a basis and an origin), so a date, a rate or a list taken from the
//! law in the production code of the books is a finding. A fixed list of constants would catch
//! nothing new, so the check looks for every such literal.
//!
//! **What it catches** ([`Form`]) in the tokens of the production code (outside `#[cfg(test)]`,
//! comments and attributes):
//! - a date: `date!(2021, …)`, `period!(2025, …)`, `from_ymd_opt(2024, …)` (also with a literal
//!   month or day other than 1: «the 20th of the month»), `Period` / `Year` / `TaxPeriod` with a
//!   year literal, the string `"2024-01-01"`, a tuple `(2024, 10, 1)`, a field `year: 2026`, a
//!   comparison of a year with a year literal;
//! - a number: a literal in the constructor of a quantity type ([`QUANTITIES`]: `Percent`, `Share`,
//!   `Days`, `Months`, `Hours`, `Amount`, `DayOfMonth`, …), `dec!(…)`, `Decimal::new(…)`, and a
//!   named constant whose name indicates a term, a rate or a limit
//!   (`const ADVANCE_REPORT_WINDOW_DAYS: u64 = 60;`, [`TERM_WORDS`]; not a guard `MAX_…`, `MIN_…`);
//! - a shift of a date by a literal: `add_days(d, 30)`, `add_months(-3)`, `with_day(20)`
//!   ([`SHIFTS`]), `Duration::days(10)`;
//! - an age compared with a literal: `age >= 18`, `employee.age_at(on) < 16`;
//! - a list: a constant array with two or more bare number literals at any depth
//!   (`const RATES: [i64; 3] = [2000, 1400, 700]`), an array literal with two or more items that
//!   are literals (also in tuples), a `match` with two or more arms whose value is a literal, one
//!   of them at least 10 (`A => 60, B => 40`; smaller ones are positions and codes).
//!
//! **What it does not count:** 0, 1 and 100 as identities (a zero sum, one day of a step, 100 %; a
//! shift by ±1, the next or the previous day or month), listed in [`IDENTITIES`]; calendar
//! arithmetic written with a named operation of `kernel` (`Period::quarter_end`,
//! `Period::prev_quarter`, `dates::add_years`, `dates::year_last_day`, …) instead of
//! `add_months(-3)`; the redaction date of a basis (`Basis::verified(act, article, 2025, 12, 23)`
//! and a constant of the type `kernel::trace::Redaction` that keeps such a date for several rules),
//! which is a citation, not a value; the default and the bounds in the declaration of a setting of
//! the program (`Setting::days(about(..), 60, bounds(1, 365))`: a habit of the program is a
//! setting, not an exception) and the default of an option of an accounting policy, the body of a
//! function that a field of `policy.rs` names as its serde default (the order of the enterprise
//! fixes it, the law names none). **Where:** `engine/src/accounting`, `mod-*` (not the demo data
//! and test helpers: `mod-demo`, `demo*.rs`, `demo/`, `samples*.rs`, `testing*.rs`), `regforms`,
//! `print` ([`in_scope`]). The platform and `kernel` hold types and technical constants, not norms.
//! **The limit:** the rule is lexical, so it does not see a bare literal in arithmetic (`* 2`) or a
//! default value passed to a reader (`days(ctx, KEY, on, 7)`); review and the rule `norm-fallback`
//! cover those.
//!
//! **The register** `engine/xtask/allow/law-literals.txt`: a line is
//! `<file or path pattern> | <fragment> | <kind> <count>  # <reason>`. The fragment is a piece of
//! code compared token by token (whitespace and comments do not matter; a group `(..)` of the
//! fragment matches any group of the same bracket, so one line with a path pattern covers a whole
//! mechanism: `**/regforms/*.rs | .valid_from(..) | form`); the count is the number of its
//! occurrences in the production code of the matching files. Every finding must overlap an
//! occurrence of a line's fragment in its file. The kinds ([`KINDS`]): `pending <package>`, a norm
//! not yet moved into data, with the code of the work that moves it; `form`, the structure of a
//! form of ДПС, versioned by the form itself; `algorithm`, a computation, not a value; `technical`,
//! a technical bound. An exception (not `pending`) needs a reason after `#`. A fragment that is
//! gone is `STALE` (remove the line), and a new finding is `NEW` with the hint «це норма: оголоси
//! її й додай версію у файл даних». The rewrite only lowers counts; growth needs
//! `LAW_LITERALS_ALLOW_GROWTH='why'` and writes the new line as `pending ?`, whose package you name
//! by hand. A path pattern: `*` matches any characters except `/`, `**` any characters.

#![allow(
    clippy::float_arithmetic,
    reason = "the values of number literals, compared with the identities 0, 1, 100 and with the \
              bounds of a year: nothing is computed with them"
)]

use std::collections::BTreeMap;

use crate::lexer::{self, Tok, Token, skip_group};
use crate::ratchet::{self, Findings};
use crate::workspace::{self, Input, Unit, is_module_crate};

/// Lets `--write-allowlists` raise a count or add a line (`pending ?`).
pub const GROWTH_ENV: &str = "LAW_LITERALS_ALLOW_GROWTH";

/// The register, relative to `ce/`.
pub const LIST: &str = "engine/xtask/allow/law-literals.txt";

/// The kinds of a line; `pending` is followed by a space and the package.
pub const KINDS: &[&str] = &["pending", "form", "algorithm", "technical"];

/// The package of a line that the rewrite adds; the author fills in the real one.
pub const UNNAMED: &str = "?";

/// The hint of a new finding.
pub const HINT: &str = "це норма: оголоси її й додай версію у файл даних (norms.md §8); \
                        звичка програми — налаштування (settings.md)";

/// Not norms: zero, one and a hundred (a zero sum, one day, 100 %).
pub const IDENTITIES: &[f64] = &[0.0, 1.0, 100.0];

/// Quantity types whose constructor, given a literal, holds a number taken from the law (kernel
/// values and chrono's durations).
pub const QUANTITIES: &[&str] = &[
    "Percent",
    "PayPercent",
    "VatCreditCoef",
    "Share",
    "Days",
    "WorkingDays",
    "FractionalDays",
    "Months",
    "Hours",
    "DailyHours",
    "Amount",
    "DayOfMonth",
    "Decimal",
    "Duration",
    "TimeDelta",
];

/// The shifts of a date; a literal argument other than 0 and ±1 is a term of the law.
pub const SHIFTS: &[&str] = &[
    "add_days",
    "sub_days",
    "add_months",
    "sub_months",
    "add_years",
    "checked_add_years",
    "add_working_days",
    "with_day",
];

/// Words in the name of a constant that mark its number as a term, a rate or a limit
/// (`ADVANCE_REPORT_WINDOW_DAYS`, `ESV_PAID_BASIS_FROM_YEAR`).
pub const TERM_WORDS: &[&str] = &[
    "DAY",
    "DAYS",
    "WEEKS",
    "MONTH",
    "MONTHS",
    "YEAR",
    "YEARS",
    "HOURS",
    "RATE",
    "PERCENT",
    "PCT",
    "SHARE",
    "LIMIT",
    "AGE",
    "TERM",
    "DEADLINE",
    "THRESHOLD",
    "NORM",
];

/// A name of a term, a rate or a limit; not a guard of a check or a loop (`MAX_…`, `MIN_…`).
fn is_term_name(name: &str) -> bool {
    let guard = name.starts_with("MAX_") || name.starts_with("MIN_");
    !guard && name.split('_').any(|w| TERM_WORDS.contains(&w))
}

const SEP: &str = " | ";

/// The form of a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Form {
    Date,
    Number,
    Shift,
    Age,
    List,
}

impl Form {
    pub fn name(self) -> &'static str {
        match self {
            Form::Date => "date",
            Form::Number => "number",
            Form::Shift => "shift",
            Form::Age => "age",
            Form::List => "list",
        }
    }
}

/// A literal from the law in the tokens of a unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Literal {
    pub form: Form,
    /// The tokens of the finding (`start..end` of the code tokens).
    pub start: usize,
    pub end: usize,
    /// The tokens that name it in the register (within `start..end`).
    pub snippet: std::ops::Range<usize>,
    pub line: u32,
}

/// One line of the register.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry<'a> {
    /// A path relative to `ce/` or a pattern (`**/src/regforms/*.rs`).
    pub pattern: &'a str,
    pub fragment: &'a str,
    /// One of [`KINDS`].
    pub kind: &'a str,
    /// The package of a `pending` line.
    pub package: Option<&'a str>,
}

impl Entry<'_> {
    pub fn is_exception(&self) -> bool {
        self.kind != "pending"
    }
}

fn is_package(p: &str) -> bool {
    let letters = p.chars().take_while(char::is_ascii_uppercase).count();
    (1..=3).contains(&letters)
        && p[letters..].starts_with(|c: char| c.is_ascii_digit())
        && p[letters..].chars().all(|c| c.is_ascii_alphanumeric())
}

/// `<pattern> | <fragment> | <kind>`; the fragment may itself hold ` | `.
pub fn parse_key(key: &str) -> Result<Entry<'_>, String> {
    let shape = || format!("`{key}`: not `<file> | <fragment> | <kind>`");
    let (pattern, rest) = key.split_once(SEP).ok_or_else(shape)?;
    let (fragment, kind_field) = rest.rsplit_once(SEP).ok_or_else(shape)?;
    if pattern.contains(' ') || !pattern.ends_with(".rs") || fragment.trim().is_empty() {
        return Err(shape());
    }
    let (kind, package) = match kind_field.split_once(' ') {
        Some((k, p)) => (k, Some(p)),
        None => (kind_field, None),
    };
    if !KINDS.contains(&kind) {
        return Err(format!(
            "`{key}`: unknown kind `{kind}` (one of: {})",
            KINDS.join(", ")
        ));
    }
    match (kind, package) {
        ("pending", Some(UNNAMED)) => {
            return Err(format!(
                "`{key}`: name the package that moves this norm into data (NP5b … NP5g, NP3, \
                 ST2 for a habit of the program) instead of `{UNNAMED}`"
            ));
        }
        ("pending", Some(p)) if is_package(p) => {}
        ("pending", _) => {
            return Err(format!(
                "`{key}`: `pending` takes a package (`pending NP5b`)"
            ));
        }
        (_, Some(_)) => {
            return Err(format!(
                "`{key}`: an exception `{kind}` takes no package — its reason goes after `#`"
            ));
        }
        _ => {}
    }
    Ok(Entry {
        pattern,
        fragment,
        kind,
        package,
    })
}

/// A path pattern: `*` matches any characters except `/`, `**` any characters.
pub fn glob(pattern: &str, path: &str) -> bool {
    fn go(p: &[u8], s: &[u8]) -> bool {
        match p {
            [] => s.is_empty(),
            [b'*', b'*', rest @ ..] => (0..=s.len()).any(|i| go(rest, &s[i..])),
            [b'*', rest @ ..] => {
                let stop = s.iter().position(|&c| c == b'/').unwrap_or(s.len());
                (0..=stop).any(|i| go(rest, &s[i..]))
            }
            [c, rest @ ..] => s.first() == Some(c) && go(rest, &s[1..]),
        }
    }
    go(pattern.as_bytes(), path.as_bytes())
}

/// Whether the rule looks into the unit: the books (`engine/src/accounting`), the modules but
/// the demo data, `regforms`, `print`.
pub fn in_scope(krate: &str, path: &str) -> bool {
    let scanned = match krate {
        "engine" => path.starts_with("engine/crates/engine/src/accounting/"),
        "regforms" | "print" => true,
        "mod-demo" => false,
        k => is_module_crate(k),
    };
    let file = path.rsplit('/').next().unwrap_or(path);
    let not_books = ["demo", "samples", "testing"]
        .iter()
        .any(|p| file.starts_with(p));
    scanned && !not_books && !path.contains("/demo/")
}

// ---- numbers -------------------------------------------------------------------------------

/// The value of a number literal (`2_000i64` → 2000, `0.5` → 0.5, `0x1F` → 31).
pub fn num_value(text: &str) -> Option<f64> {
    let t: String = text.chars().filter(|&c| c != '_').collect();
    if let Some(hex) = t.strip_prefix("0x") {
        let digits: String = hex.chars().take_while(char::is_ascii_hexdigit).collect();
        return i64::from_str_radix(&digits, 16).ok().map(|v| v as f64);
    }
    let end = t
        .char_indices()
        .find(|&(i, c)| {
            !(c.is_ascii_digit()
                || c == '.'
                || ((c == 'e' || c == 'E')
                    && i > 0
                    && t[i + 1..].starts_with(|d: char| d.is_ascii_digit())))
        })
        .map_or(t.len(), |(i, _)| i);
    t[..end].parse().ok()
}

fn identity(v: f64) -> bool {
    IDENTITIES
        .iter()
        .any(|&i| (v.abs() - i).abs() < f64::EPSILON)
}

/// A (signed) number literal at `i`: its value and the index after it.
fn signed_num(toks: &[Token], i: usize) -> Option<(f64, usize)> {
    match &toks.get(i)?.tok {
        Tok::Num(n) => Some((num_value(n)?, i + 1)),
        Tok::Punct('-') => match &toks.get(i + 1)?.tok {
            Tok::Num(n) => Some((-num_value(n)?, i + 2)),
            _ => None,
        },
        _ => None,
    }
}

/// An argument that is nothing but a (signed) number literal.
fn lone_num(toks: &[Token], arg: &std::ops::Range<usize>) -> Option<f64> {
    signed_num(toks, arg.start).and_then(|(v, end)| (end == arg.end).then_some(v))
}

/// The top-level arguments of the group opening at `open` (`(a, b(c, d), e)` → 3 ranges).
fn args(toks: &[Token], open: usize) -> Vec<std::ops::Range<usize>> {
    let close = skip_group(toks, open).saturating_sub(1);
    let mut out = Vec::new();
    let mut start = open + 1;
    let mut j = open + 1;
    while j < close {
        match toks[j].tok {
            Tok::Punct('(' | '[' | '{') => {
                j = skip_group(toks, j);
                continue;
            }
            Tok::Punct(',') => {
                out.push(start..j);
                start = j + 1;
            }
            _ => {}
        }
        j += 1;
    }
    if start < close {
        out.push(start..close);
    }
    out
}

/// The start of the path that ends with the identifier at `i` (`kernel::date` → at `kernel`).
fn path_start(toks: &[Token], mut i: usize) -> usize {
    while i >= 3
        && toks[i - 1].is_punct(':')
        && toks[i - 2].is_punct(':')
        && toks[i - 3].ident().is_some()
    {
        i -= 3;
    }
    i
}

fn punct(toks: &[Token], i: usize, c: char) -> bool {
    toks.get(i).is_some_and(|t| t.is_punct(c))
}

/// The tokens inside attributes (`#[…]`, `#![…]`): their numbers are not the code's.
fn attribute_mask(toks: &[Token]) -> Vec<bool> {
    let mut mask = vec![false; toks.len()];
    let mut i = 0;
    while i < toks.len() {
        if toks[i].is_punct('#') {
            let open = if punct(toks, i + 1, '!') {
                i + 2
            } else {
                i + 1
            };
            if punct(toks, open, '[') {
                let end = skip_group(toks, open);
                for m in &mut mask[i..end] {
                    *m = true;
                }
                i = end;
                continue;
            }
        }
        i += 1;
    }
    mask
}

fn is_date_string(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
        && s[..4]
            .parse::<u32>()
            .is_ok_and(|y| (1800..=2200).contains(&y))
}

fn is_ymd(y: f64, m: f64, d: f64) -> bool {
    (1900.0..=2100.0).contains(&y) && (1.0..=12.0).contains(&m) && (1.0..=31.0).contains(&d)
}

fn has_segment(ident: &str, seg: &str) -> bool {
    ident
        .split('_')
        .any(|s| s.eq_ignore_ascii_case(seg) || s.eq_ignore_ascii_case(&format!("{seg}s")))
}

fn is_comparison(toks: &[Token], i: usize) -> Option<usize> {
    // `<`, `>`, `<=`, `>=`, `==`, `!=`: the index after the operator
    let t = toks.get(i)?;
    let next_eq = punct(toks, i + 1, '=');
    match t.tok {
        Tok::Punct('<' | '>') => {
            if punct(toks, i + 1, '<')
                || punct(toks, i + 1, '>')
                || punct(toks, i.wrapping_sub(1), '-')
                || punct(toks, i.wrapping_sub(1), '=')
            {
                return None;
            }
            Some(if next_eq { i + 2 } else { i + 1 })
        }
        Tok::Punct('=' | '!') if next_eq => {
            (!punct(toks, i + 2, '=') && !punct(toks, i.wrapping_sub(1), '=')).then_some(i + 2)
        }
        _ => None,
    }
}

/// The operand left of the operator at `op`: the index where it starts.
fn left_operand(toks: &[Token], op: usize) -> usize {
    let mut k = op;
    while k > 0 {
        let t = &toks[k - 1];
        match &t.tok {
            Tok::Punct(')' | ']') => {
                // back over the group
                let mut depth = 0usize;
                let mut j = k - 1;
                loop {
                    match toks[j].tok {
                        Tok::Punct(')' | ']' | '}') => depth += 1,
                        Tok::Punct('(' | '[' | '{') => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    if j == 0 {
                        break;
                    }
                    j -= 1;
                }
                k = j;
            }
            Tok::Punct('.' | ':' | '&' | '*') | Tok::Ident(_) | Tok::Num(_) => {
                if let Tok::Ident(w) = &t.tok
                    && matches!(
                        w.as_str(),
                        "if" | "let" | "return" | "while" | "match" | "else"
                    )
                {
                    break;
                }
                if t.is_punct('&') && punct(toks, k.wrapping_sub(2), '&') {
                    break;
                }
                k -= 1;
            }
            _ => break,
        }
    }
    k
}

/// The operand right of the operator ending at `after`: the index after it.
fn right_operand(toks: &[Token], after: usize) -> usize {
    let mut k = after;
    while k < toks.len() {
        match &toks[k].tok {
            Tok::Punct('(' | '[') => k = skip_group(toks, k),
            Tok::Punct('.' | ':') | Tok::Ident(_) | Tok::Num(_) => k += 1,
            Tok::Punct('-' | '&' | '*') if k == after => k += 1,
            _ => break,
        }
    }
    k
}

/// The number literals at the top level of the group opening at `open` (not in a nested call or
/// group): `Days::new(30)`, `Share::fraction(5, 1)`, `Months::new(12 * n)`.
fn top_level_nums(toks: &[Token], open: usize) -> Vec<f64> {
    let close = skip_group(toks, open).saturating_sub(1);
    let mut out = Vec::new();
    let mut k = open + 1;
    while k < close {
        match &toks[k].tok {
            Tok::Punct('(' | '[' | '{') => k = skip_group(toks, k),
            Tok::Num(n) if !punct(toks, k.wrapping_sub(1), '.') => {
                out.extend(num_value(n));
                k += 1;
            }
            _ => k += 1,
        }
    }
    out
}

fn idents(toks: &[Token], r: std::ops::Range<usize>) -> impl Iterator<Item = &str> {
    toks[r].iter().filter_map(Token::ident)
}

/// The literals from the law in tokens that belong to no file (the test samples).
#[cfg(test)]
pub fn literals(toks: &[Token]) -> Vec<Literal> {
    literals_of("", toks)
}

/// Whether `path` is a file with the options of an accounting policy (`model/policy.rs`): the
/// functions that `#[serde(default = "…")]` names there declare the defaults of its options.
fn is_policy_file(path: &str) -> bool {
    path == "policy.rs" || path.ends_with("/policy.rs")
}

/// The names of the functions an attribute `#[serde(default = "name")]` of the tokens names.
fn serde_defaults(toks: &[Token]) -> Vec<&str> {
    let mut out = Vec::new();
    for k in 0..toks.len() {
        if toks[k].is_ident("serde") && punct(toks, k + 1, '(') {
            let end = skip_group(toks, k + 1);
            for j in k + 2..end.saturating_sub(2) {
                if toks[j].is_ident("default")
                    && punct(toks, j + 1, '=')
                    && let Tok::Str(name) = &toks[j + 2].tok
                {
                    out.push(name.as_str());
                }
            }
        }
    }
    out
}

/// Masks the tokens of declarations whose numbers are defaults, not norms: a setting of the program
/// (`Setting::days(about(..), 60, bounds(1, 365))`, whose default lives only in its declaration)
/// and, in a file with accounting policy options ([`is_policy_file`]), the body of a function that
/// a field names as its serde default (`fn default_transit_days() -> Days { Days::new(5) }`: the
/// enterprise fixes the value by its order, the law names none).
fn default_declarations(path: &str, toks: &[Token], mask: &mut [bool]) {
    for k in 0..toks.len() {
        if toks[k].is_ident("Setting")
            && punct(toks, k + 1, ':')
            && punct(toks, k + 2, ':')
            && toks.get(k + 3).and_then(Token::ident).is_some()
            && punct(toks, k + 4, '(')
        {
            let end = skip_group(toks, k + 4);
            for m in &mut mask[k..end] {
                *m = true;
            }
        }
    }
    if !is_policy_file(path) {
        return;
    }
    let names = serde_defaults(toks);
    for k in 0..toks.len() {
        let named = toks[k].is_ident("fn")
            && toks
                .get(k + 1)
                .and_then(Token::ident)
                .is_some_and(|n| names.contains(&n));
        if !named {
            continue;
        }
        let mut open = k + 2;
        while open < toks.len() && !toks[open].is_punct('{') && !toks[open].is_punct(';') {
            if matches!(toks[open].tok, Tok::Punct('(' | '[')) {
                open = skip_group(toks, open);
            } else {
                open += 1;
            }
        }
        if punct(toks, open, '{') {
            let end = skip_group(toks, open);
            for m in &mut mask[k..end] {
                *m = true;
            }
        }
    }
}

/// The literals from the law in the tokens of the file `path` (relative to its crate or the
/// workspace; `""` means no file).
pub fn literals_of(path: &str, toks: &[Token]) -> Vec<Literal> {
    let mut attr = attribute_mask(toks);
    default_declarations(path, toks, &mut attr);
    let attr = attr;
    // Tokens inside a finding: their numbers are not counted again.
    let mut claimed = vec![false; toks.len()];
    let mut out: Vec<Literal> = Vec::new();
    let push = |out: &mut Vec<Literal>,
                claimed: &mut Vec<bool>,
                form: Form,
                start: usize,
                end: usize,
                snippet: std::ops::Range<usize>| {
        for c in &mut claimed[start..end] {
            *c = true;
        }
        out.push(Literal {
            form,
            start,
            end,
            line: toks[snippet.start].line,
            snippet,
        });
    };
    // The redaction date of a basis is a citation, not a value:
    // `Basis::verified(act, article, 2025, 12, 23)`.
    let mut attr = attr;
    for k in 0..toks.len() {
        if toks[k].is_ident("verified") && punct(toks, k + 1, '(') {
            let end = skip_group(toks, k + 1);
            for m in &mut attr[k..end] {
                *m = true;
            }
        }
    }
    // A constant of the type `Redaction` is the same citation kept for several rules:
    // `const R291: kernel::trace::Redaction = (2025, 10, 31);`.
    for k in 0..toks.len() {
        if !toks[k].is_ident("const") {
            continue;
        }
        let mut j = k + 1;
        while j < toks.len() && !toks[j].is_punct('=') && !toks[j].is_punct(';') {
            j += 1;
        }
        if punct(toks, j, '=')
            && toks
                .get(j.wrapping_sub(1))
                .is_some_and(|t| t.is_ident("Redaction"))
        {
            let mut end = j;
            while end < toks.len() && !toks[end].is_punct(';') {
                if matches!(toks[end].tok, Tok::Punct('(' | '[' | '{')) {
                    end = skip_group(toks, end);
                } else {
                    end += 1;
                }
            }
            for m in &mut attr[k..end.min(toks.len())] {
                *m = true;
            }
        }
    }
    let attr = attr;
    let free = |claimed: &[bool], i: usize| !attr[i] && !claimed[i];

    // dates, quantities, shifts
    let mut i = 0;
    while i < toks.len() {
        if !free(&claimed, i) {
            i += 1;
            continue;
        }
        let t = &toks[i];
        // A tuple `(2024, 10, 1)`.
        if t.is_punct('(')
            && !toks
                .get(i.wrapping_sub(1))
                .is_some_and(|p| p.ident().is_some() || p.is_punct('!'))
        {
            let end = skip_group(toks, i);
            let a = args(toks, i);
            let parts: Vec<f64> = a.iter().filter_map(|r| lone_num(toks, r)).collect();
            if a.len() == 3 && parts.len() == 3 && is_ymd(parts[0], parts[1], parts[2]) {
                push(&mut out, &mut claimed, Form::Date, i, end, i..end);
                i = end;
                continue;
            }
        }
        // a field `year: 2026`
        if t.ident().is_some_and(|w| has_segment(w, "year"))
            && punct(toks, i + 1, ':')
            && !punct(toks, i + 2, ':')
            && let Some((v, end)) = signed_num(toks, i + 2)
            && (1900.0..=2100.0).contains(&v)
            && (punct(toks, end, ',') || punct(toks, end, '}'))
        {
            push(&mut out, &mut claimed, Form::Date, i, end, i..end);
            i = end;
            continue;
        }
        if let Tok::Str(s) = &t.tok {
            if is_date_string(s) {
                push(&mut out, &mut claimed, Form::Date, i, i + 1, i..i + 1);
            }
            i += 1;
            continue;
        }
        let Some(word) = t.ident() else {
            i += 1;
            continue;
        };
        // `date!(2021, 3, 1)`, `period!(2025, 1)`, `dec!(0.18)`
        if punct(toks, i + 1, '!') && punct(toks, i + 2, '(') {
            let end = skip_group(toks, i + 2);
            let a = args(toks, i + 2);
            let start = path_start(toks, i);
            let hit = match word {
                "date" | "period" => a.first().and_then(|r| lone_num(toks, r)).is_some(),
                "dec" => a
                    .first()
                    .and_then(|r| lone_num(toks, r))
                    .is_some_and(|v| !identity(v)),
                _ => false,
            };
            if hit {
                let form = if word == "dec" {
                    Form::Number
                } else {
                    Form::Date
                };
                push(&mut out, &mut claimed, form, start, end, start..end);
                i = end;
                continue;
            }
        }
        // `from_ymd_opt(2024, 1, 1)`; `from_ymd_opt(y, m, 20)`
        if matches!(word, "from_ymd_opt" | "from_ymd") && punct(toks, i + 1, '(') {
            let a = args(toks, i + 1);
            let end = skip_group(toks, i + 1);
            let year = a.first().and_then(|r| lone_num(toks, r)).is_some();
            let part = a
                .iter()
                .skip(1)
                .filter_map(|r| lone_num(toks, r))
                .any(|v| !identity(v));
            if year || part {
                let start = path_start(toks, i);
                push(&mut out, &mut claimed, Form::Date, start, end, start..end);
                i = end;
                continue;
            }
        }
        // `Period::new(2024, 1)`, `Year::new(2024)`, `Year(2024)`
        if matches!(word, "Period" | "Year" | "TaxPeriod") {
            let open = if punct(toks, i + 1, '(') {
                Some(i + 1)
            } else if punct(toks, i + 1, ':')
                && punct(toks, i + 2, ':')
                && toks.get(i + 3).and_then(Token::ident).is_some()
                && punct(toks, i + 4, '(')
            {
                Some(i + 4)
            } else {
                None
            };
            if let Some(open) = open
                && args(toks, open)
                    .first()
                    .and_then(|r| lone_num(toks, r))
                    .is_some_and(|v| v >= 1000.0)
            {
                let end = skip_group(toks, open);
                let start = path_start(toks, i);
                push(&mut out, &mut claimed, Form::Date, start, end, start..end);
                i = end;
                continue;
            }
        }
        // `Percent::from_int(20)`, `Days::new(30)`, `Share::fraction(5, 1)`, `Decimal::new(18, 2)`
        if QUANTITIES.contains(&word) {
            let open = if punct(toks, i + 1, '(') {
                Some(i + 1)
            } else if punct(toks, i + 1, ':')
                && punct(toks, i + 2, ':')
                && toks.get(i + 3).and_then(Token::ident).is_some()
                && punct(toks, i + 4, '(')
            {
                Some(i + 4)
            } else {
                None
            };
            if let Some(open) = open {
                let end = skip_group(toks, open);
                let a = args(toks, open);
                let method = toks.get(i + 3).and_then(Token::ident).unwrap_or("");
                let scaled = |m: usize, s: usize| match (
                    a.get(m).and_then(|r| lone_num(toks, r)),
                    a.get(s).and_then(|r| lone_num(toks, r)),
                ) {
                    (Some(m), Some(s)) => !identity(m / 10f64.powi(s as i32)),
                    _ => false,
                };
                let hit = match (word, method, a.len()) {
                    ("Decimal", "new", 2) => scaled(0, 1),
                    ("Decimal", "from_parts", 5) => scaled(0, 4),
                    _ => top_level_nums(toks, open).into_iter().any(|v| !identity(v)),
                };
                if hit {
                    let form = if matches!(word, "Duration" | "TimeDelta") {
                        Form::Shift
                    } else {
                        Form::Number
                    };
                    let start = path_start(toks, i);
                    push(&mut out, &mut claimed, form, start, end, start..end);
                    i = end;
                    continue;
                }
            }
        }
        // `add_months(-3)`, `dates::add_days(d, 30)`, `with_day(20)`
        if SHIFTS.contains(&word) && punct(toks, i + 1, '(') {
            let end = skip_group(toks, i + 1);
            let hit = args(toks, i + 1)
                .iter()
                .filter_map(|r| lone_num(toks, r))
                .any(|v| v.abs() > 1.0);
            if hit {
                let start = path_start(toks, i);
                push(&mut out, &mut claimed, Form::Shift, start, end, start..end);
                i = end;
                continue;
            }
        }
        i += 1;
    }

    // comparisons: an age with a number, a year with a year literal
    for op in 0..toks.len() {
        if attr[op] || claimed[op] {
            continue;
        }
        let Some(after) = is_comparison(toks, op) else {
            continue;
        };
        // `x >= 18` or `18 <= x`
        let (num_at, operand) = if let Some((_, end)) = signed_num(toks, after)
            && !toks
                .get(end)
                .is_some_and(|t| t.is_punct('.') || t.is_punct('('))
            && end == right_operand(toks, after)
        {
            (after, left_operand(toks, op)..op)
        } else if op > 0
            && matches!(toks[op - 1].tok, Tok::Num(_))
            && left_operand(toks, op) == op - 1
        {
            let neg = op >= 2 && punct(toks, op - 2, '-');
            (
                if neg { op - 2 } else { op - 1 },
                after..right_operand(toks, after),
            )
        } else {
            continue;
        };
        if operand.is_empty() || claimed[num_at] {
            continue;
        }
        let Some((v, num_end)) = signed_num(toks, num_at) else {
            continue;
        };
        let age = idents(toks, operand.clone()).any(|w| has_segment(w, "age"));
        let year = (1900.0..=2100.0).contains(&v)
            && idents(toks, operand.clone()).any(|w| has_segment(w, "year"));
        let form = if age && !identity(v) {
            Form::Age
        } else if year {
            Form::Date
        } else {
            continue;
        };
        let start = operand.start.min(num_at);
        let end = operand.end.max(num_end);
        push(&mut out, &mut claimed, form, start, end, start..end);
    }

    // Lists and named numbers; the bare literals of a range, at any depth.
    let bare = |claimed: &[bool], r: std::ops::Range<usize>| -> usize {
        let mut n = 0;
        let mut k = r.start;
        while k < r.end {
            if !attr[k]
                && !claimed[k]
                && let Some((v, next)) = signed_num(toks, k)
            {
                if !identity(v) && !punct(toks, k.wrapping_sub(1), '.') {
                    n += 1;
                }
                k = next;
                continue;
            }
            k += 1;
        }
        n
    };
    let mut i = 0;
    while i < toks.len() {
        if attr[i] || claimed[i] {
            i += 1;
            continue;
        }
        let t = &toks[i];
        // `const NAME: T = …;`
        if (t.is_ident("const") || t.is_ident("static"))
            && let Some(name) = toks.get(i + 1).and_then(Token::ident)
            && name != "fn"
            && punct(toks, i + 2, ':')
        {
            let mut eq = i + 3;
            while eq < toks.len() && !toks[eq].is_punct('=') && !toks[eq].is_punct(';') {
                if matches!(toks[eq].tok, Tok::Punct('(' | '[' | '{')) {
                    eq = skip_group(toks, eq);
                } else {
                    eq += 1;
                }
            }
            if punct(toks, eq, '=') {
                let mut semi = eq + 1;
                while semi < toks.len() && !toks[semi].is_punct(';') {
                    if matches!(toks[semi].tok, Tok::Punct('(' | '[' | '{')) {
                        semi = skip_group(toks, semi);
                    } else {
                        semi += 1;
                    }
                }
                let init = eq + 1..semi;
                let array = punct(toks, init.start, '[')
                    || (punct(toks, init.start, '&') && punct(toks, init.start + 1, '['));
                let list = array && bare(&claimed, init.clone()) >= 2;
                let number = !array && is_term_name(name) && {
                    // `60`, `24..=120`
                    let parts: Vec<f64> = toks[init.clone()]
                        .iter()
                        .filter_map(|t| match &t.tok {
                            Tok::Num(n) => num_value(n),
                            _ => None,
                        })
                        .collect();
                    let shape = toks[init.clone()]
                        .iter()
                        .all(|t| matches!(t.tok, Tok::Num(_) | Tok::Punct('.' | '=' | '-')));
                    shape && parts.iter().any(|&v| !identity(v))
                };
                if list || number {
                    let form = if number { Form::Number } else { Form::List };
                    let end = (semi + 1).min(toks.len());
                    push(&mut out, &mut claimed, form, i, end, i..i + 2);
                    i = end;
                    continue;
                }
            }
        }
        // An array literal `[2000, 1400, 700]`.
        if t.is_punct('[') {
            let end = skip_group(toks, i);
            let expr = i == 0
                || match &toks[i - 1].tok {
                    Tok::Punct(c) => !matches!(c, ')' | ']'),
                    Tok::Ident(w) => matches!(w.as_str(), "return" | "in" | "mut"),
                    _ => false,
                };
            let repeat = (i + 1..end.saturating_sub(1)).any(|k| toks[k].is_punct(';'));
            // The items that are literals, also in tuples: `[2000, 1400]`, `[("20", 2000), …]`.
            let lone = |r: &std::ops::Range<usize>| {
                !claimed[r.start] && lone_num(toks, r).is_some_and(|v| !identity(v))
            };
            let items: usize = args(toks, i)
                .iter()
                .map(|r| {
                    if lone(r) {
                        1
                    } else if punct(toks, r.start, '(') && skip_group(toks, r.start) == r.end {
                        args(toks, r.start).iter().filter(|a| lone(a)).count()
                    } else {
                        0
                    }
                })
                .sum();
            if expr && !repeat && items >= 2 {
                let snippet_end = if end - i > 24 { i + 12 } else { end };
                push(&mut out, &mut claimed, Form::List, i, end, i..snippet_end);
                i = end;
                continue;
            }
        }
        // `match x { A => 60, B => 40 }`
        if t.is_ident("match") {
            let mut open = i + 1;
            while open < toks.len() && !toks[open].is_punct('{') {
                if matches!(toks[open].tok, Tok::Punct('(' | '[')) {
                    open = skip_group(toks, open);
                } else {
                    open += 1;
                }
            }
            if open < toks.len() {
                let close = skip_group(toks, open);
                // The arms: `<pattern> => <value>`, the value a lone (signed) literal.
                let mut arms: Vec<std::ops::Range<usize>> = Vec::new();
                // Literals below 10 are positions, codes or counts of decimals.
                let mut big = false;
                let mut start = open + 1;
                let mut k = open + 1;
                while k + 1 < close {
                    if toks[k].is_punct('=') && punct(toks, k + 1, '>') {
                        let v = k + 2;
                        let mut stop = v;
                        while stop + 1 < close && !toks[stop].is_punct(',') {
                            if matches!(toks[stop].tok, Tok::Punct('(' | '[' | '{')) {
                                stop = skip_group(toks, stop);
                            } else {
                                stop += 1;
                            }
                        }
                        let stop = stop.min(close - 1);
                        if let Some(x) = lone_num(toks, &(v..stop))
                            && !identity(x)
                            && !claimed[v]
                            && !attr[v]
                        {
                            arms.push(start..stop);
                            big |= x.abs() >= 10.0;
                        }
                        k = stop + 1;
                        start = k;
                        continue;
                    }
                    if matches!(toks[k].tok, Tok::Punct('(' | '[' | '{')) {
                        k = skip_group(toks, k);
                        continue;
                    }
                    k += 1;
                }
                if arms.len() >= 2 && big {
                    let first = arms[0].clone();
                    for a in &arms {
                        for c in &mut claimed[a.clone()] {
                            *c = true;
                        }
                    }
                    out.push(Literal {
                        form: Form::List,
                        start: i,
                        end: close,
                        line: toks[first.start].line,
                        snippet: first,
                    });
                }
            }
        }
        i += 1;
    }
    out.sort_by_key(|l| l.start);
    out
}

// ---- the register --------------------------------------------------------------------------

/// The tokens as text that tokenizes back to them (`Percent::from_int(20)`, `add_months(-3)`,
/// `age >= 18`); `None` if a token has no text (a char literal, a lifetime) or a string contains
/// something a line of the register cannot hold (`#`, a run of spaces).
pub fn render(toks: &[Token]) -> Option<String> {
    fn pc(t: &Token) -> Option<char> {
        match t.tok {
            Tok::Punct(c) => Some(c),
            _ => None,
        }
    }
    let op = |t: &Token| {
        matches!(
            pc(t),
            Some('=' | '<' | '>' | '+' | '-' | '*' | '/' | '%' | '&' | '|' | '^' | '!')
        )
    };
    let value = |t: &Token| {
        matches!(t.tok, Tok::Ident(_) | Tok::Num(_) | Tok::Str(_))
            || matches!(pc(t), Some(')' | ']'))
    };
    let mut out = String::new();
    let mut glued = true;
    for (k, t) in toks.iter().enumerate() {
        let text = match &t.tok {
            Tok::Ident(s) | Tok::Num(s) => s.clone(),
            Tok::Str(s) => {
                let bare_quote = s
                    .char_indices()
                    .any(|(i, c)| c == '"' && !s[..i].ends_with('\\'));
                if s.contains('#') || s.contains("  ") || s.contains('\n') || bare_quote {
                    return None;
                }
                format!("\"{s}\"")
            }
            Tok::Punct(c) => c.to_string(),
            Tok::Other => return None,
        };
        let prev = k.checked_sub(1).map(|p| &toks[p]);
        let next = toks.get(k + 1);
        let macro_bang = t.is_punct('!')
            && prev.is_some_and(|p| p.ident().is_some())
            && next.is_some_and(|n| n.is_punct('(') || n.is_punct('['));
        let unary = matches!(pc(t), Some('-' | '&' | '*' | '!'))
            && !prev.is_some_and(value)
            && !next.is_some_and(op);
        let space = match prev {
            _ if glued => false,
            None => false,
            Some(p) => {
                let (pc, tc) = (pc(p), pc(t));
                if matches!(tc, Some(',' | ';' | ')' | ']' | '.' | '?' | ':'))
                    || matches!(pc, Some('(' | '[' | '{' | '.'))
                    || macro_bang
                {
                    false
                } else if pc == Some(':') {
                    // No space after `::`, but one after `x:`.
                    !(k >= 2 && toks[k - 2].is_punct(':'))
                } else if matches!(tc, Some('(' | '[')) {
                    !(value(p) || matches!(pc, Some('!' | '>')))
                } else {
                    unary || !(op(p) && op(t))
                }
            }
        };
        if space {
            out.push(' ');
        }
        out.push_str(&text);
        glued = unary || macro_bang;
    }
    Some(out)
}

/// The snippet as a fragment of the register: all of it, or, if a token has no text (a char
/// literal), its longest part that renders.
fn renderable(snippet: &[Token]) -> (&[Token], String) {
    if let Some(text) = render(snippet) {
        return (snippet, text);
    }
    // The longest part with a number in it, else the longest part.
    let score = |t: &[Token]| (t.iter().any(|t| matches!(t.tok, Tok::Num(_))), t.len());
    let mut best: (&[Token], String) = (&snippet[..0], String::new());
    for s in 0..snippet.len() {
        for e in (s + 1..=snippet.len()).rev() {
            if let Some(text) = render(&snippet[s..e]) {
                if score(&snippet[s..e]) > score(best.0) {
                    best = (&snippet[s..e], text);
                }
                break;
            }
        }
    }
    best
}

/// Whether `frag[j..]` opens a wildcard group (an opening bracket, `..`, the closing one):
/// `period!(..)` matches `period!(2025, 3)`, with any arguments.
fn wildcard_at(frag: &[Token], j: usize) -> bool {
    let close = match frag.get(j).map(|t| &t.tok) {
        Some(Tok::Punct('(')) => ')',
        Some(Tok::Punct('[')) => ']',
        Some(Tok::Punct('{')) => '}',
        _ => return false,
    };
    punct(frag, j + 1, '.') && punct(frag, j + 2, '.') && punct(frag, j + 3, close)
}

/// The end of the match of `frag` at `code[s..]`, or `None` if it does not match there. A group
/// `(..)` (`[..]`, `{..}`) in the fragment matches any group with the same brackets.
fn match_at(code: &[Token], s: usize, frag: &[Token]) -> Option<usize> {
    let (mut i, mut j) = (s, 0);
    while j < frag.len() {
        let t = code.get(i)?;
        if wildcard_at(frag, j) {
            if t.tok != frag[j].tok {
                return None;
            }
            i = skip_group(code, i);
            j += 4;
            continue;
        }
        if t.tok != frag[j].tok {
            return None;
        }
        i += 1;
        j += 1;
    }
    Some(i)
}

/// The occurrences of `frag` (tokens) in `code`, as token ranges. `(..)` in the fragment is a
/// wildcard group ([`match_at`]), so one line of the register can cover a mechanism with a path
/// pattern and a fragment such as `.valid_from(..)`.
pub fn occurrences(code: &[Token], frag: &[Token]) -> Vec<std::ops::Range<usize>> {
    if frag.is_empty() {
        return Vec::new();
    }
    (0..code.len())
        .filter_map(|s| match_at(code, s, frag).map(|e| s..e))
        .collect()
}

/// The register as it is in the tree (empty when there is no file).
pub fn list() -> Result<ratchet::Allowlist, String> {
    let path = workspace::backend_root().join(LIST);
    match std::fs::read_to_string(&path) {
        Ok(text) => ratchet::parse(&text).map_err(|e| format!("ce/{LIST}: {e}")),
        Err(_) => Ok(ratchet::Allowlist::new()),
    }
}

/// The findings against the register: every line with the count of its fragment in the matching
/// files, and every literal that no line covers, under `<file> | <snippet> | pending ?`, with the
/// number of occurrences of the snippet in the file as its count.
pub fn findings(input: &Input, list: &ratchet::Allowlist) -> Result<Findings, String> {
    let mut entries = Vec::new();
    for (key, line) in list {
        let e = parse_key(key).map_err(|e| format!("{LIST}: {e}"))?;
        if e.is_exception() && line.reason.is_none() {
            return Err(format!(
                "{LIST}: `{key}`: an exception `{}` needs its reason after `#` (norms.md §8.2)",
                e.kind
            ));
        }
        let frag: Vec<Token> = lexer::tokenize(e.fragment);
        entries.push((key, e, frag));
    }
    let mut out = Findings::new();
    for (krate, units) in &input.sources {
        for unit in units {
            scan_unit(krate, unit, &entries, &mut out);
        }
    }
    Ok(out)
}

fn scan_unit(
    krate: &str,
    unit: &Unit,
    entries: &[(&String, Entry<'_>, Vec<Token>)],
    out: &mut Findings,
) {
    let found = if in_scope(krate, &unit.path) {
        literals_of(&unit.path, &unit.code)
    } else {
        Vec::new()
    };
    // A literal declared at its place (`// not-a-norm: <kind>: <why>`) is no finding.
    let found: Vec<Literal> = found
        .into_iter()
        .filter(|l| !declared(&unit.text, l.line))
        .collect();
    let mut covered = vec![false; found.len()];
    for (key, e, frag) in entries {
        if !glob(e.pattern, &unit.path) {
            continue;
        }
        for occ in occurrences(&unit.code, frag) {
            ratchet::count(
                out,
                (*key).clone(),
                format!("{}:{}", unit.path, unit.code[occ.start].line),
            );
            for (n, l) in found.iter().enumerate() {
                if occ.start < l.end && l.start < occ.end {
                    covered[n] = true;
                }
            }
        }
    }
    let mut new: BTreeMap<String, (Vec<Token>, Vec<String>)> = BTreeMap::new();
    for (l, _) in found.iter().zip(&covered).filter(|(_, c)| !**c) {
        let (snippet, text) = renderable(&unit.code[l.snippet.clone()]);
        let e = new
            .entry(text)
            .or_insert_with(|| (snippet.to_vec(), Vec::new()));
        e.1.push(format!(
            "{}:{} — {}: {HINT}",
            unit.path,
            l.line,
            l.form.name()
        ));
    }
    for (text, (toks, at)) in new {
        let key = format!("{}{SEP}{text}{SEP}pending {UNNAMED}", unit.path);
        let n = occurrences(&unit.code, &toks).len().max(at.len());
        out.insert(
            key,
            ratchet::Finding {
                count: Some(n as u64),
                at,
            },
        );
    }
}

/// Marks, at its place, a literal that is not a norm: `// not-a-norm: <kind>: <why>`, with an
/// exception kind of the register (`form`, `algorithm`, `technical`) and its reason. It is the
/// in-place form of an exception line of [`LIST`] (an exception is declared at its owner, not as a
/// line of a list).
pub const NOT_A_NORM: &str = "// not-a-norm:";

/// Whether the literal on `line` of `text` is declared [`NOT_A_NORM`] with a kind and a reason.
pub fn declared(text: &str, line: u32) -> bool {
    crate::checks::silent_fallbacks::marked(text, line, |l| {
        let Some((_, rest)) = l.split_once(NOT_A_NORM) else {
            return false;
        };
        let Some((kind, why)) = rest.split_once(':') else {
            return false;
        };
        KINDS[1..].contains(&kind.trim()) && crate::checks::silent_fallbacks::has_reason(why)
    })
}

pub fn run(input: &Input) -> Result<Findings, String> {
    findings(input, &list()?)
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_literal_declared_at_its_place_with_a_kind_and_a_reason() {
        let text = "// not-a-norm: technical: the epoch of Excel dates\nlet a = f(1899, 12, 30);\n\
                    let b = f(1899, 12, 30); // not-a-norm: technical: the epoch\n\
                    // not-a-norm: law: no such kind\nlet c = f(1899, 12, 30);\n\
                    // not-a-norm: technical:\nlet d = f(1899, 12, 30);\nlet e = f(2024, 1, 1);\n";
        assert!(declared(text, 2));
        assert!(declared(text, 3));
        assert!(!declared(text, 5), "an unknown kind");
        assert!(!declared(text, 7), "no reason");
        assert!(!declared(text, 8), "no declaration");
    }

    use super::*;
    use crate::checks::fake::{input, krate};
    use crate::ratchet::{Problem, compare};

    fn forms(src: &str) -> Vec<(Form, String)> {
        let toks = lexer::strip_cfg_test(lexer::tokenize(src));
        literals(&toks)
            .into_iter()
            .map(|l| (l.form, renderable(&toks[l.snippet.clone()]).1))
            .collect()
    }

    fn one(src: &str) -> (Form, String) {
        let f = forms(src);
        assert_eq!(f.len(), 1, "{src}: {f:?}");
        f.into_iter().next().unwrap()
    }

    #[test]
    fn every_form_of_a_date_is_caught() {
        for (src, snippet) in [
            ("fn f() { let d = date!(2021, 3, 1); }", "date!(2021, 3, 1)"),
            (
                "fn f() { let d = kernel::date!(2021, 3, 1); }",
                "kernel::date!(2021, 3, 1)",
            ),
            (
                "fn f() -> Edition { e.valid_from(period!(2025, 1)) }",
                "period!(2025, 1)",
            ),
            (
                "fn f() { NaiveDate::from_ymd_opt(2024, 1, 1) }",
                "NaiveDate::from_ymd_opt(2024, 1, 1)",
            ),
            (
                "fn f(d: Date) { NaiveDate::from_ymd_opt(d.year(), d.month(), 20) }",
                "NaiveDate::from_ymd_opt(d.year(), d.month(), 20)",
            ),
            ("fn f() { Period::new(2024, 7) }", "Period::new(2024, 7)"),
            ("fn f() { Year::new(2023) }", "Year::new(2023)"),
            ("fn f() { let s = \"2024-01-01\"; }", "\"2024-01-01\""),
            (
                "fn f(p: Period) -> bool { p.year() >= 2025 }",
                "p.year() >= 2025",
            ),
            ("fn f(year: i32) -> bool { 2023 < year }", "2023 < year"),
            (
                "const E: &[Ed] = &[Ed { valid_from: (2024, 10, 1), x }];",
                "(2024, 10, 1)",
            ),
            ("const C: &[Cal] = &[Cal { year: 2026, x }];", "year: 2026"),
        ] {
            assert_eq!(one(src), (Form::Date, snippet.to_string()), "{src}");
        }
    }

    #[test]
    fn every_form_of_a_number_is_caught() {
        for (src, form, snippet) in [
            (
                "fn f() { Percent::from_int(20) }",
                Form::Number,
                "Percent::from_int(20)",
            ),
            (
                "fn f() { Share::fraction(5, 1) }",
                Form::Number,
                "Share::fraction(5, 1)",
            ),
            (
                "fn f() { kernel::Days::new(30) }",
                Form::Number,
                "kernel::Days::new(30)",
            ),
            (
                "fn f() { Amount::from_int(-500) }",
                Form::Number,
                "Amount::from_int(-500)",
            ),
            ("fn f() { dec!(0.18) }", Form::Number, "dec!(0.18)"),
            (
                "fn f() { Decimal::new(18, 2) }",
                Form::Number,
                "Decimal::new(18, 2)",
            ),
            (
                "pub const WINDOW_DAYS: u64 = 60;",
                Form::Number,
                "const WINDOW_DAYS",
            ),
            (
                "const FREE_TERM_MONTHS: RangeInclusive<u32> = 24..=120;",
                Form::Number,
                "const FREE_TERM_MONTHS",
            ),
            (
                "fn f() { Months::new(12 * years) }",
                Form::Number,
                "Months::new(12 * years)",
            ),
            (
                "fn f(d: Date) { d.add_months(-3) }",
                Form::Shift,
                "add_months(-3)",
            ),
            (
                "fn f(d: Date) { dates::add_days(d, 30) }",
                Form::Shift,
                "dates::add_days(d, 30)",
            ),
            (
                "fn f(d: Date) { d.with_day(20) }",
                Form::Shift,
                "with_day(20)",
            ),
            (
                "fn f(b: Date) { kernel::dates::checked_add_years(b, 18) }",
                Form::Shift,
                "kernel::dates::checked_add_years(b, 18)",
            ),
            (
                "fn f(d: Date) { d + chrono::Duration::days(10) }",
                Form::Shift,
                "chrono::Duration::days(10)",
            ),
            (
                "fn f(e: &E) -> bool { e.age_at(on) < 16 }",
                Form::Age,
                "e.age_at(on) < 16",
            ),
            (
                "fn f(age: u32) -> bool { age >= 18 }",
                Form::Age,
                "age >= 18",
            ),
        ] {
            assert_eq!(one(src), (form, snippet.to_string()), "{src}");
        }
    }

    #[test]
    fn every_form_of_a_list_is_caught() {
        for (src, snippet) in [
            (
                "const RATES: [(&str, i64); 3] = [(\"20\", 2000), (\"14\", 1400), (\"7\", 700)];",
                "const RATES",
            ),
            (
                "fn f() { for r in [2000i64, 1400, 700] {} }",
                "[2000i64, 1400, 700]",
            ),
            (
                "const GROUPS: &[G] = &[g(\"2\", Some(15)), g(\"3\", Some(20))];",
                "const GROUPS",
            ),
            (
                "fn f(p: P) -> u32 { match p { P::Year => 60, P::Quarter => 40, } }",
                "P::Year => 60",
            ),
            (
                "fn f(c: char) -> u32 { match c { 'a' => 556, 'b' => 278, _ => 0 } }",
                "=> 556",
            ),
        ] {
            assert_eq!(one(src), (Form::List, snippet.to_string()), "{src}");
        }
    }

    /// The default and the bounds of a setting are only in its declaration, and the default of a
    /// policy option only in the function that its field names; the same numbers elsewhere are
    /// still caught.
    #[test]
    fn the_defaults_of_a_setting_and_of_a_policy_option_are_not_norms() {
        let decl = "pub const WINDOW: Setting<Days> = Setting::days(\
            about(\"cash.window_days\", \"Вікно\", \"Скільки днів шукати\"), 60, bounds(1, 365))\
            .group(NormGroup::Money);\
            pub const AGING: Setting<Vec<Days>> = engine::settings::Setting::days_list(\
            about(\"trade.aging_days\", \"Інтервали\", \"Колонки\"), &[30, 60, 90], bounds(1, 3650));\
            const RATE: Setting<Percent> = Setting::percent(about(\"f.r\", \"Р\", \"Межа\"), 80, bounds(1, 100));";
        assert_eq!(forms(decl), vec![]);
        // The list outside a declaration is a list of the law.
        assert_eq!(
            one("fn f() { let b = [30, 60, 90]; }"),
            (Form::List, "[30, 60, 90]".to_string())
        );
        let policy = "#[derive(Deserialize)] struct P {\
            #[serde(default = \"default_transit_days\")] transit_days: Days,\
            #[serde(default)] other: Days }\
            fn default_tolerance() -> Amount { Amount::from_scaled(5) }\
            fn default_transit_days() -> Days { Days::new(5) }";
        let toks = lexer::strip_cfg_test(lexer::tokenize(policy));
        let found = |path: &str| -> Vec<String> {
            literals_of(path, &toks)
                .into_iter()
                .map(|l| renderable(&toks[l.snippet.clone()]).1)
                .collect()
        };
        // A function that no field names is still a finding, and outside `policy.rs` both are.
        assert_eq!(
            found("modules/retail/backend/src/model/policy.rs"),
            vec!["Amount::from_scaled(5)"]
        );
        assert_eq!(
            found("modules/retail/backend/src/model/options.rs"),
            vec!["Amount::from_scaled(5)", "Days::new(5)"]
        );
    }

    #[test]
    fn a_tuple_of_a_date_that_is_not_a_redaction_is_caught() {
        assert_eq!(
            one("const R: (i32, u32, u32) = (2025, 10, 31);"),
            (Form::Date, "(2025, 10, 31)".to_string())
        );
    }

    #[test]
    fn a_wildcard_group_of_a_fragment_matches_any_arguments() {
        let code = lexer::tokenize(
            "fn f() { p.valid_from(kernel::period!(2025, 3)).valid_to(period!(2026, 12)); x.valid_from(y) }",
        );
        let frag = lexer::tokenize("period!(..)");
        assert_eq!(occurrences(&code, &frag).len(), 2);
        let frag = lexer::tokenize(".valid_from(..)");
        assert_eq!(occurrences(&code, &frag).len(), 2);
        // A plain fragment still matches token by token.
        let frag = lexer::tokenize("period!(2026, 12)");
        assert_eq!(occurrences(&code, &frag).len(), 1);
        // The wildcard must use the same bracket.
        let frag = lexer::tokenize("valid_to[..]");
        assert!(occurrences(&code, &frag).is_empty());
    }

    #[test]
    fn identities_named_operations_and_tests_are_not_norms() {
        for src in [
            "fn f() { Amount::ZERO; Percent::from_int(100); Amount::from_int(0); Share::fraction(1, 1) }",
            "fn f() { dec!(1); dec!(0); dec!(100); Decimal::new(1, 0); Days::new(1) }",
            "fn f(d: Date) { d.add_months(1); d.add_months(-1); dates::add_days(d, 1); d.with_day(1) }",
            "fn f(p: Period) { p.quarter_start(); dates::last_day_of_quarter(d); p.year_start() }",
            "fn f(y: i32) { NaiveDate::from_ymd_opt(y, 1, 1) }",
            "fn f(x: u32) -> bool { x > 18 && page >= 5 }",
            "const ONE: u32 = 1; const NAME: &str = \"x\"; const N: usize = MAX;",
            "fn f() { let a = [1, 0]; let b = x[3]; let c = [0u8; 32]; }",
            "#[serde(default = 30)] struct S; #[cfg(test)] fn t() { Percent::from_int(20); }",
            "fn f(p: P) -> u32 { match p { P::A => 60, P::B => x } }",
            "// Percent::from_int(20) in a comment\nfn f() {}",
            "fn f() { m.norm(Basis::verified(\"Інструкція № 291\", \"п. 1\", 2025, 12, 23)) }",
            "fn f() { let c = [Col::fixed(\"№\", 10, A), Col::text(\"x\", 25)]; }",
            "fn f(q: Q) -> u8 { match q { Q::A => 2, Q::B => 3, Q::C => 4 } }",
            "fn f(x: D) { Hours::new(x.round_dp(2)); Percent::new(x / Decimal::ONE_HUNDRED) }",
            "const MAX_ROWS: usize = 100_000; const ORDER: u32 = 70; const MAX_DAYS_OFF: usize = 31;",
            "const R291: (i32, u32) = (2025, 12);",
            "const R291: kernel::trace::Redaction = (2025, 10, 31); fn f() { Basis::verified(\"I\", \"п. 1\", R291.0, R291.1, R291.2) }",
            "fn f(r: u32) { let a = [(r <= 99, \"C\"), (r >= 10, \"D\")]; let b = [((1..=99).contains(&r), 2)]; }",
        ] {
            assert!(forms(src).is_empty(), "{src}: {:?}", forms(src));
        }
    }

    #[test]
    fn a_rendered_snippet_tokenizes_back() {
        for src in [
            "Percent::from_int(20)",
            "x.add_months(-3)",
            "p.year() >= 2025",
            "date!(2021, 3, 1)",
            "a => -3, b",
            "const X: [(&str, i64); 3] = [(\"20\", 2000)]",
            "x != y && !z || &a == *b",
            "24..=120",
        ] {
            let toks = lexer::tokenize(src);
            let text = render(&toks).unwrap();
            assert_eq!(lexer::tokenize(&text), toks, "{src} → {text}");
        }
        assert_eq!(
            render(&lexer::tokenize("e.age_at( on )<16")).unwrap(),
            "e.age_at(on) < 16"
        );
        assert_eq!(render(&lexer::tokenize("a=>-3")).unwrap(), "a => -3");
    }

    #[test]
    fn keys_have_a_kind_and_a_pending_line_names_its_package() {
        let e = parse_key("engine/crates/m/src/a.rs | a | b || c | pending NP5b").unwrap();
        assert_eq!(
            (e.pattern, e.fragment, e.kind, e.package),
            (
                "engine/crates/m/src/a.rs",
                "a | b || c",
                "pending",
                Some("NP5b")
            )
        );
        let e = parse_key("**/src/regforms/*.rs | .valid_from(period!( | form").unwrap();
        assert!(e.is_exception());
        assert!(parse_key("engine/crates/m/src/a.rs | a | pending").is_err());
        assert!(parse_key("engine/crates/m/src/a.rs | a | pending ?").is_err());
        assert!(parse_key("engine/crates/m/src/a.rs | a | form NP5g").is_err());
        assert!(parse_key("engine/crates/m/src/a.rs | a | not-law").is_err());
        assert!(parse_key("engine/crates/m/src/a.rs | pending NP5b").is_err());
        assert!(parse_key("engine/crates/m/src/a.rs | a | pending ST2").is_ok());
    }

    #[test]
    fn a_path_pattern_matches_within_and_across_folders() {
        assert!(glob(
            "**/src/regforms/*.rs",
            "modules/vat/backend/src/regforms/j1201.rs"
        ));
        assert!(!glob(
            "**/src/regforms/*.rs",
            "modules/payroll/backend/src/payroll/regforms/a.rs"
        ));
        assert!(glob(
            "**/regforms/*.rs",
            "modules/payroll/backend/src/payroll/regforms/a.rs"
        ));
        assert!(glob("engine/crates/a/src/x.rs", "engine/crates/a/src/x.rs"));
        assert!(!glob(
            "engine/crates/a/src/x.rs",
            "engine/crates/a/src/y.rs"
        ));
    }

    #[test]
    fn the_scope_is_the_books_without_the_platform_kernel_and_demo() {
        assert!(in_scope(
            "engine",
            "engine/crates/engine/src/accounting/vat/rates.rs"
        ));
        assert!(!in_scope(
            "engine",
            "engine/crates/engine/src/platform/sql.rs"
        ));
        assert!(in_scope(
            "mod-vat",
            "modules/vat/backend/src/queries/rules.rs"
        ));
        assert!(!in_scope("mod-demo", "modules/demo/backend/src/lib.rs"));
        assert!(!in_scope(
            "mod-assets",
            "modules/assets/backend/src/setup/demo.rs"
        ));
        assert!(!in_scope(
            "mod-trade",
            "modules/trade/backend/src/setup/demo/volume.rs"
        ));
        assert!(!in_scope(
            "mod-cash",
            "modules/cash/backend/src/setup/samples.rs"
        ));
        assert!(!in_scope(
            "engine",
            "engine/crates/engine/src/accounting/testing.rs"
        ));
        assert!(!in_scope("kernel", "engine/crates/kernel/src/dates.rs"));
        assert!(!in_scope("server", "engine/crates/server/src/main.rs"));
        assert!(in_scope(
            "regforms",
            "engine/crates/regforms/src/package.rs"
        ));
        assert!(in_scope("print", "engine/crates/print/src/lib.rs"));
    }

    const SRC: &str = "\
fn rate() -> Percent {
    let r = e.read(rate)?
        .unwrap_or(Percent::from_int(22));
    let d = date!(2021, 3, 1);
    let e = Edition::new().valid_from(period!(2025, 1));
    days(ctx, KEY, start, 24)?
}
";

    fn reg(text: &str) -> ratchet::Allowlist {
        ratchet::parse(text).unwrap()
    }

    #[test]
    fn a_listed_literal_passes_and_a_new_one_fails_with_the_hint() {
        let inp = input(vec![krate("mod-a")], &[("mod-a", "rates.rs", SRC)]);
        let list = reg(
            "modules/a/backend/src/rates.rs | .unwrap_or(Percent::from_int(22)) | pending NP5c 1  # ставка\n\
             modules/a/backend/src/rates.rs | days(ctx, KEY, start, 24)? | pending NP5d 1\n\
             **/src/*.rs | .valid_from(period!( | form 1  # the edition of a form (N4)\n",
        );
        let f = findings(&inp, &list).unwrap();
        let problems = compare(&f, &list);
        assert_eq!(problems.len(), 1, "{problems:?}");
        let Problem::New { key, finding } = &problems[0] else {
            panic!("{problems:?}");
        };
        assert_eq!(
            key,
            "modules/a/backend/src/rates.rs | date!(2021, 3, 1) | pending ?"
        );
        assert_eq!(finding.count, Some(1));
        assert!(
            finding.at[0].contains("rates.rs:4 — date: це норма"),
            "{:?}",
            finding.at
        );
        // The line written for it (with the package named) passes.
        let mut list = list;
        list.insert(
            "modules/a/backend/src/rates.rs | date!(2021, 3, 1) | pending NP5e".into(),
            ratchet::Entry {
                count: Some(1),
                reason: None,
            },
        );
        let f = findings(&inp, &list).unwrap();
        assert!(compare(&f, &list).is_empty(), "{:?}", compare(&f, &list));
    }

    #[test]
    fn a_vanished_fragment_is_stale_and_an_exception_needs_a_reason() {
        let inp = input(vec![krate("mod-a")], &[("mod-a", "rates.rs", SRC)]);
        let list = reg(
            "modules/a/backend/src/rates.rs | .unwrap_or(Percent::from_int(22)) | pending NP5c 1\n\
             modules/a/backend/src/rates.rs | date!(2021, 3, 1) | pending NP5e 1\n\
             modules/a/backend/src/rates.rs | period!(2025, 1) | pending NP5g 1\n\
             modules/a/backend/src/gone.rs | dec!(0.2) | pending NP5b 1\n",
        );
        let f = findings(&inp, &list).unwrap();
        let problems = compare(&f, &list);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(matches!(&problems[0], Problem::Stale { key } if key.contains("gone.rs")));
        let no_reason = reg("**/src/*.rs | .valid_from(period!( | form 1\n");
        let err = findings(&inp, &no_reason).unwrap_err();
        assert!(err.contains("needs its reason"), "{err}");
    }

    /// The register in the tree parses: every line has all its parts, and every exception a reason.
    #[test]
    fn the_register_in_the_tree_parses() {
        for (key, line) in list().unwrap() {
            let e = parse_key(&key).unwrap();
            assert!(
                !e.is_exception() || line.reason.is_some(),
                "{key}: no reason"
            );
        }
    }
}
