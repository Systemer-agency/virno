//! `account-literals`: where an account is meant, the code of an account of the chart (Інструкція
//! № 291: 2–4 digits, `"63"`, `"631"`, `"3311"`) is not written as a string literal. The typed
//! constants `acc::*` / `ChartAccount` / `AccountSet` name it, so an account that the chart does
//! not have does not compile. A literal of 2–4 digits is in the **context of an account** when it
//! is:
//!
//! - an argument of a call whose name or type refers to an account (`.dr("631")`,
//!   `GlEntry::new("361", "701", …)`, `Account::new("281")`, `is_under("37")`, `covers(…)`), or of
//!   `starts_with` / `ends_with` on a receiver that is an account (`e.account.starts_with("63")`);
//! - compared with `==` / `!=` to an expression that is an account (`dr == "641"`);
//! - the value of a binding, a field or a constant named as an account
//!   (`const DEFAULT_STOCK_ACCOUNT: &str = "281"`, `dr_account: "631"`), alone or in an array;
//! - a pattern of a `match` (or `matches!`) over an account.
//!
//! An account is an identifier with a part `account(s)`, `acc`, `dr`, `cr`, `debit`, `credit`,
//! `dt`, `kt`, `corr`, `chart`, `subaccount`. The owner places are the chart itself
//! (`engine/src/accounting/chart/`, where the constants are made) and the demo data; tests are out
//! (only production code is read). The other accounts that a company adds stay data
//! (`Account::parse` at run time), not a literal.

use super::{Gate, Pending, Rule, Violation, ident, str_lit};
use crate::lexer::{Tok, Token};
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "account-literals",
    guarantee: "T-ACC",
    about: "A literal account code (2–4 digits) in the context of an account — a call, a \
            comparison, a binding or a match about an account — outside the chart of accounts \
            (engine/src/accounting/chart) and the demo. The product crates.",
    run,
    gate: Gate::AllBut(PENDING),
};

const PENDING: &[Pending] = &[
    Pending::planned(
        "engine/crates/engine/src/platform/ledger/gl.rs",
        "the zone platform: the codes of the partial indexes SECOND_SUBCONTO_KEYED / THIRD_SUBCONTO_KEYED",
    ),
    Pending::planned(
        "modules/inventory/backend/src/closing/inventory_nrv_writedown.rs",
        "the zone trade: INCOME_CLASS \"71\"",
    ),
    Pending::planned(
        "modules/inventory/backend/src/documents/inventory_writedown/mod.rs",
        "the zone trade: the income class \"71\"",
    ),
    Pending::planned(
        "modules/inventory/backend/src/reports/inventory_writedowns.rs",
        "the zone trade: the income class \"71\"",
    ),
];

const OWNERS: &[&str] = &["engine/crates/engine/src/accounting/chart/"];

/// An account code: 2–4 digits.
pub fn is_account_code(s: &str) -> bool {
    (2..=4).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
}

const ACCOUNT_PARTS: &[&str] = &[
    "account",
    "accounts",
    "acc",
    "accs",
    "acct",
    "dr",
    "cr",
    "debit",
    "credit",
    "dt",
    "kt",
    "corr",
    "chart",
    "subaccount",
    "subaccounts",
];

/// An identifier that names an account (by a part of its snake or camel case).
pub fn is_account_ident(w: &str) -> bool {
    if w == "GlEntry" || w == "ChartAccount" || w == "AccountSet" {
        return true;
    }
    let mut parts: Vec<String> = Vec::new();
    let mut cur = String::new();
    for c in w.chars() {
        if c == '_' {
            parts.push(std::mem::take(&mut cur));
        } else if c.is_uppercase() && !cur.is_empty() && !cur.chars().all(char::is_uppercase) {
            // A camel case boundary (`corrAccount`), not an upper snake case word.
            parts.push(std::mem::take(&mut cur));
            cur.push(c);
        } else {
            cur.push(c);
        }
    }
    parts.push(cur);
    let parts: Vec<String> = parts.iter().map(|p| p.to_lowercase()).collect();
    // If the head noun is a form line, qualified at most by a balance side (`dr_line` is the
    // balance sheet line that a debit balance goes to; `CREDIT_LINES`, `INVENTORY_LINES`), it is a
    // line code, not an account code. A line of accounts (`AccountLine`, `account_line`) stays an
    // account.
    if parts
        .last()
        .is_some_and(|p| LINE_PARTS.contains(&p.as_str()))
        && !parts
            .iter()
            .any(|p| ACCOUNT_PARTS.contains(&p.as_str()) && !SIDE_PARTS.contains(&p.as_str()))
    {
        return false;
    }
    parts.iter().any(|p| ACCOUNT_PARTS.contains(&p.as_str()))
}

/// The head nouns of an identifier that names a line of a form.
const LINE_PARTS: &[&str] = &["line", "lines"];
/// The parts of [`ACCOUNT_PARTS`] that name only the side of a balance: before a line of a form
/// they qualify the line (`dr_line`), not an account.
const SIDE_PARTS: &[&str] = &["dr", "cr", "debit", "credit", "dt", "kt"];

/// Methods whose argument is an account regardless of the receiver.
const ACCOUNT_METHODS: &[&str] = &["is_under", "under", "covers", "sub_of", "is_sub_of"];
/// Methods whose argument is an account when the receiver is one.
const STRING_METHODS: &[&str] = &["starts_with", "ends_with", "contains", "eq", "strip_prefix"];

fn is_boundary(t: &Token) -> bool {
    matches!(t.tok, Tok::Punct(';' | '{' | '}' | ','))
}

/// The tokens of the operand that ends right before `toks[end]` (back to a boundary at depth 0).
fn operand_before(toks: &[Token], end: usize) -> std::ops::Range<usize> {
    let mut depth = 0i32;
    let mut j = end;
    while j > 0 {
        let t = &toks[j - 1];
        match t.tok {
            Tok::Punct(')' | ']') => depth += 1,
            Tok::Punct('(' | '[') => {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            }
            _ if depth == 0
                && (is_boundary(t) || t.is_punct('=') || t.is_punct('|') || t.is_punct('&')) =>
            {
                break;
            }
            _ if depth == 0
                && (t.is_ident("if") || t.is_ident("return") || t.is_ident("match")) =>
            {
                break;
            }
            _ => {}
        }
        j -= 1;
    }
    j..end
}

/// The tokens of the operand that starts at `toks[start]`.
fn operand_after(toks: &[Token], start: usize) -> std::ops::Range<usize> {
    let mut depth = 0i32;
    let mut j = start;
    while let Some(t) = toks.get(j) {
        match t.tok {
            Tok::Punct('(' | '[') => depth += 1,
            Tok::Punct(')' | ']') => {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            }
            _ if depth == 0
                && (is_boundary(t) || t.is_punct('=') || t.is_punct('|') || t.is_punct('&')) =>
            {
                break;
            }
            _ => {}
        }
        j += 1;
    }
    start..j
}

fn mentions_account(toks: &[Token], r: std::ops::Range<usize>) -> bool {
    toks[r].iter().any(names_account)
}

/// The index of the `(` of the call whose argument list holds `toks[i]` directly.
fn call_open(toks: &[Token], i: usize) -> Option<usize> {
    let mut depth = 0i32;
    let mut j = i;
    while j > 0 {
        j -= 1;
        match toks[j].tok {
            Tok::Punct(')' | ']') => depth += 1,
            Tok::Punct('[') => {
                if depth == 0 {
                    return None;
                }
                depth -= 1;
            }
            Tok::Punct('(') => {
                if depth == 0 {
                    return Some(j);
                }
                depth -= 1;
            }
            Tok::Punct(';' | '{' | '}') => return None,
            _ => {}
        }
    }
    None
}

/// Methods that convert the literal but keep it the same code (`"661".into()`).
const CONVERSIONS: &[&str] = &["into", "to_string", "to_owned", "as_str", "clone"];
/// Types whose `from` wraps the literal but keeps it the same code (`String::from("661")`).
const FROM_TYPES: &[&str] = &["String", "Cow", "Box", "Rc", "Arc"];
/// Methods whose argument is the value when the receiver has none (`.unwrap_or_else(|| "92")`).
const FALLBACKS: &[&str] = &[
    "unwrap_or",
    "unwrap_or_else",
    "map_or",
    "map_or_else",
    "or",
    "or_else",
];

/// The tokens of the literal at `toks[i]`, together with the wrappers that keep it the same code:
/// `"661".into()`, `Some("661")`, `Ok(String::from("661"))`.
fn wrapped(toks: &[Token], i: usize) -> std::ops::Range<usize> {
    let (mut s, mut e) = (i, i + 1);
    loop {
        let conversion = toks.get(e).is_some_and(|t| t.is_punct('.'))
            && CONVERSIONS.contains(&ident(toks.get(e + 1)))
            && toks.get(e + 2).is_some_and(|t| t.is_punct('('))
            && toks.get(e + 3).is_some_and(|t| t.is_punct(')'));
        if conversion {
            e += 4;
            continue;
        }
        let in_parens =
            s >= 2 && toks[s - 1].is_punct('(') && toks.get(e).is_some_and(|t| t.is_punct(')'));
        if in_parens {
            let name = ident(toks.get(s - 2));
            if name == "Some" || name == "Ok" {
                s -= 2;
                e += 1;
                continue;
            }
            if name == "from"
                && s >= 5
                && super::is_path_sep(toks, s - 4)
                && FROM_TYPES.contains(&ident(toks.get(s - 5)))
            {
                s -= 5;
                e += 1;
                continue;
            }
        }
        break;
    }
    s..e
}

fn is_assignment(toks: &[Token], j: usize) -> bool {
    toks[j].is_punct('=')
        && !j.checked_sub(1).and_then(|p| toks.get(p)).is_some_and(|t| {
            t.is_punct('=')
                || t.is_punct('!')
                || t.is_punct('<')
                || t.is_punct('>')
                || t.is_punct('+')
                || t.is_punct('-')
        })
        && !toks
            .get(j + 1)
            .is_some_and(|t| t.is_punct('=') || t.is_punct('>'))
}

fn is_single_colon(toks: &[Token], j: usize) -> bool {
    toks[j].is_punct(':')
        && !j
            .checked_sub(1)
            .and_then(|p| toks.get(p))
            .is_some_and(|t| t.is_punct(':'))
        && !toks.get(j + 1).is_some_and(|t| t.is_punct(':'))
}

/// A name that speaks of an account: an identifier, or a string key (`"account"`,
/// `"expenseAccount"`).
fn names_account(t: &Token) -> bool {
    t.ident().is_some_and(is_account_ident)
        || str_lit(Some(t)).is_some_and(|s| !s.is_empty() && is_account_ident(s))
}

/// Whether the value that starts at `toks[k]` is bound to a name of an account: a binding, a
/// field, a constant (`let dr_account = …`, `account: …`, `"drAccount": …`).
fn named_value(toks: &[Token], k: usize) -> bool {
    let Some(b) = k.checked_sub(1) else {
        return false;
    };
    let binding = is_assignment(toks, b) || is_single_colon(toks, b);
    if !binding {
        return false;
    }
    // The name: the nearest name back to a boundary (`let x: &str =`, `const X: … =`).
    let mut p = b;
    while p > 0 {
        p -= 1;
        let t = &toks[p];
        if is_boundary(t) || t.is_punct('(') {
            break;
        }
        if names_account(t) {
            return true;
        }
        if t.is_ident("let") || t.is_ident("const") || t.is_ident("static") {
            break;
        }
    }
    false
}

/// The start of the expression whose block opens at `toks[brace]`: goes back over its `if` / `else`
/// / `match` at depth 0 to the `=`, `:`, `,` or `;` before it (`let x = if c { … } else { … }`).
fn block_owner_start(toks: &[Token], brace: usize) -> usize {
    let mut depth = 0i32;
    let mut j = brace;
    while j > 0 {
        let t = &toks[j - 1];
        match t.tok {
            Tok::Punct(')' | ']' | '}') => depth += 1,
            Tok::Punct('(' | '[' | '{') => {
                if depth == 0 {
                    return j;
                }
                depth -= 1;
            }
            Tok::Punct(';' | ',') if depth == 0 => return j,
            _ if depth == 0 && (is_assignment(toks, j - 1) || is_single_colon(toks, j - 1)) => {
                return j;
            }
            _ => {}
        }
        j -= 1;
    }
    0
}

/// The `{` of the innermost block that holds `toks[i]`.
fn enclosing_brace(toks: &[Token], i: usize) -> Option<usize> {
    let mut depth = 0i32;
    let mut j = i;
    while j > 0 {
        j -= 1;
        match toks[j].tok {
            Tok::Punct('}') => depth += 1,
            Tok::Punct('{') => {
                if depth == 0 {
                    return Some(j);
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    None
}

/// The value at `w` is the tail of a block (`else { "661".to_string() }`) or an arm of a `match`
/// (`Kind::A => "661",`), and that whole expression is bound to an account name.
fn tail_of_named_block(toks: &[Token], w: &std::ops::Range<usize>) -> bool {
    let after = toks.get(w.end);
    let Some(before) = w.start.checked_sub(1) else {
        return false;
    };
    let tail = toks[before].is_punct('{') && after.is_some_and(|t| t.is_punct('}'));
    if tail && result_of_account_fn(toks, w.start) {
        return true;
    }
    let arm = before >= 1
        && toks[before].is_punct('>')
        && toks[before - 1].is_punct('=')
        && after.is_some_and(|t| t.is_punct(',') || t.is_punct('}'));
    let brace = if tail {
        Some(before)
    } else if arm {
        enclosing_brace(toks, before - 1)
    } else {
        None
    };
    brace.is_some_and(|b| {
        let owner = block_owner_start(toks, b);
        named_value(toks, owner) || result_of_account_fn(toks, owner)
    })
}

/// The name of the function whose body opens at `toks[brace]` (`fn name(…) -> T {`), if it is one.
fn fn_body_name(toks: &[Token], brace: usize) -> Option<&str> {
    let mut j = brace;
    while j > 0 {
        j -= 1;
        let t = &toks[j];
        if t.is_ident("fn") {
            return toks.get(j + 1).and_then(Token::ident);
        }
        if t.is_punct('{') || t.is_punct('}') || t.is_punct(';') {
            return None;
        }
    }
    None
}

/// The expression that starts at `toks[start]` is the result of a function of accounts
/// (`fn default_account() -> &str { "92" }`,
/// `fn expense_account(k) -> String { match k { … => "92".into(), … } }`): it starts a statement in
/// the body of a function named as an account (or one of [`RESULT_ACCOUNT_FNS`]) and runs to the
/// end of that body.
fn result_of_account_fn(toks: &[Token], start: usize) -> bool {
    let Some(prev) = start.checked_sub(1) else {
        return false;
    };
    let body = if toks[prev].is_punct('{') {
        Some(prev)
    } else if toks[prev].is_punct(';') {
        enclosing_brace(toks, prev)
    } else {
        None
    };
    let Some(body) = body else {
        return false;
    };
    let named = fn_body_name(toks, body)
        .is_some_and(|f| is_account_ident(f) || RESULT_ACCOUNT_FNS.contains(&f));
    if !named {
        return false;
    }
    // No statement after it: the expression is the tail of the body.
    let close = super::close_of(toks, body);
    let mut depth = 0i32;
    for t in &toks[start..close] {
        match t.tok {
            Tok::Punct('(' | '[' | '{') => depth += 1,
            Tok::Punct(')' | ']' | '}') => depth -= 1,
            Tok::Punct(';') if depth == 0 => return false,
            _ => {}
        }
    }
    true
}

/// The operand `r` is a closure parameter (`|a| a == "661"`) of a call on a receiver that is an
/// account (`accounts.iter().position(|a| …)`).
fn closure_over_account(toks: &[Token], r: std::ops::Range<usize>) -> bool {
    let names: Vec<&str> = toks[r.clone()]
        .iter()
        .filter(|t| !(t.is_punct('*') || t.is_punct('&')))
        .filter_map(Token::ident)
        .collect();
    let [name] = names.as_slice() else {
        return false;
    };
    // `| … name … |` right before the operand
    let Some(close) = r.start.checked_sub(1).filter(|&c| toks[c].is_punct('|')) else {
        return false;
    };
    let Some(open) = (close.saturating_sub(8)..close)
        .rev()
        .find(|&o| toks[o].is_punct('|'))
    else {
        return false;
    };
    if !toks[open + 1..close].iter().any(|t| t.is_ident(name)) {
        return false;
    }
    let Some(call) = call_open(toks, open) else {
        return false;
    };
    call >= 2
        && toks[call - 2].is_punct('.')
        && mentions_account(toks, operand_before(toks, call - 2))
}

fn mentions_account_or_closure(toks: &[Token], r: std::ops::Range<usize>) -> bool {
    mentions_account(toks, r.clone()) || closure_over_account(toks, r)
}

/// The account parameters (`fn left(…, account: &str)`) of the workspace functions, by function
/// name: for each definition, which parameters (`self` left out) are accounts.
#[derive(Default)]
pub struct Params(std::collections::HashMap<String, Vec<Vec<bool>>>);

impl Params {
    pub fn of(input: &Input) -> Params {
        let mut out = Params::default();
        for (_, u) in super::units(input, |_| true) {
            for s in super::signatures(&u.code) {
                out.0
                    .entry(s.name)
                    .or_default()
                    .push(s.params.iter().map(|p| is_account_ident(&p.name)).collect());
            }
        }
        out
    }

    /// Whether argument `at` of a call to `name` with `n` arguments is an account in every
    /// definition with that name and arity (and at least one exists).
    fn is_account(&self, name: &str, n: usize, at: usize) -> bool {
        let Some(defs) = self.0.get(name) else {
            return false;
        };
        let mut same = defs.iter().filter(|d| d.len() == n).peekable();
        same.peek().is_some() && same.all(|d| d[at])
    }
}

/// The account context of the literal at `toks[i]`, if any.
fn context(toks: &[Token], i: usize, scrutinees: &[bool], params: &Params) -> Option<&'static str> {
    let w = wrapped(toks, i);
    let (s, e) = (w.start, w.end);
    let prev = |k: usize| s.checked_sub(k).and_then(|p| toks.get(p));
    let next = |k: usize| toks.get(e + k - 1);
    // a comparison
    let eq_before = prev(1).is_some_and(|t| t.is_punct('='))
        && prev(2).is_some_and(|t| t.is_punct('=') || t.is_punct('!'));
    if eq_before && mentions_account_or_closure(toks, operand_before(toks, s - 2)) {
        return Some("a comparison with an account");
    }
    let eq_after = next(1).is_some_and(|t| t.is_punct('=') || t.is_punct('!'))
        && next(2).is_some_and(|t| t.is_punct('='));
    if eq_after && mentions_account(toks, operand_after(toks, e + 2)) {
        return Some("a comparison with an account");
    }
    // A pattern of a match over an account.
    let alternative =
        next(1).is_some_and(|t| t.is_punct('|')) && !next(2).is_some_and(|t| t.is_punct('|'));
    let arrow =
        next(1).is_some_and(|t| t.is_punct('=')) && next(2).is_some_and(|t| t.is_punct('>'));
    let pattern = alternative || arrow || next(1).is_some_and(|t| t.is_ident("if"));
    if pattern && scrutinees.get(i).copied().unwrap_or(false) {
        return Some("a pattern of a match over an account");
    }
    // An item of an array stands for the array (`.accounts(&["661", "663"])`).
    let w = array_of(toks, s).map_or(w, |open| array_unit(toks, open));
    let (s, e) = (w.start, w.end);
    if let Some(why) = array_use(toks, &w) {
        return Some(why);
    }
    // The value of a block or an arm bound to an account.
    if tail_of_named_block(toks, &w) {
        return Some("a value named as an account");
    }
    // An argument of a call.
    if let Some(open) = call_open(toks, s) {
        // `matches!(…)`: the name is before the `!`
        let bang = open >= 2 && toks[open - 1].is_punct('!');
        let callee = ident(
            open.checked_sub(if bang { 2 } else { 1 })
                .and_then(|k| toks.get(k)),
        );
        let ty = if open >= 4 && super::is_path_sep(toks, open - 3) {
            ident(toks.get(open - 4))
        } else {
            ""
        };
        let method = open >= 2 && toks[open - 2].is_punct('.');
        if is_account_callee(callee) || is_account_ident(ty) {
            return Some("an argument of a call about an account");
        }
        if method
            && STRING_METHODS.contains(&callee)
            && mentions_account(toks, operand_before(toks, open - 2))
        {
            return Some("a test of an account");
        }
        if callee == "matches" && scrutinees.get(i).copied().unwrap_or(false) {
            return Some("a pattern of a match over an account");
        }
        if callee != "matches" {
            let close = super::close_of(toks, open);
            let args = super::split_commas(toks, open + 1, close);
            let at = args.iter().position(|a| a.contains(&s));
            // An argument next to a key that names an account (`.filter("account", "661")`).
            let keyed = args.iter().any(|a| {
                !a.contains(&s)
                    && a.len() == 1
                    && str_lit(toks.get(a.start)).is_some_and(is_account_ident)
            });
            if keyed {
                return Some("an argument beside an account key");
            }
            // The argument for a parameter named as an account (`fn left(…, account: &str)`).
            if let Some(at) = at
                && args[at] == w
                && params.is_account(callee, args.len(), at)
            {
                return Some("an argument for a parameter named as an account");
            }
            // The value when the receiver has none (`.unwrap_or_else(|| "92".into())`).
            let first = args.first().is_some_and(|a| a.contains(&s));
            let closure = toks[open + 1..s].iter().all(|t| t.is_punct('|'));
            let whole = toks
                .get(e)
                .is_some_and(|t| t.is_punct(',') || t.is_punct(')'));
            if method && FALLBACKS.contains(&callee) && first && closure && whole {
                let receiver = operand_before(toks, open - 2);
                if mentions_account(toks, receiver.clone()) || named_value(toks, receiver.start) {
                    return Some("a fallback of an account");
                }
            }
            return None;
        }
    }
    // A binding, a field, a constant (alone or as an array).
    named_value(toks, s).then_some("a value named as an account")
}

/// Functions that return accounts although their name does not say so (the accounts that a step of
/// the closing posts to, `ClosingStep::posts_to`).
const RESULT_ACCOUNT_FNS: &[&str] = &["posts_to"];

/// Keywords an array literal may follow (`if [..]`, `in [..]`): not the name of an indexed value.
const EXPRESSION_KEYWORDS: &[&str] = &[
    "if", "in", "return", "match", "while", "else", "break", "let", "mut", "move", "for",
];

/// The `[` of the array literal `toks[i]` is directly an item of.
fn array_of(toks: &[Token], i: usize) -> Option<usize> {
    let mut depth = 0i32;
    let mut j = i;
    while j > 0 {
        j -= 1;
        match toks[j].tok {
            Tok::Punct(')' | ']' | '}') => depth += 1,
            Tok::Punct('[') if depth == 0 => {
                // An index (`x[…]`), not an array.
                let index = j > 0
                    && (toks[j - 1]
                        .ident()
                        .is_some_and(|w| !EXPRESSION_KEYWORDS.contains(&w))
                        || toks[j - 1].is_punct(')')
                        || toks[j - 1].is_punct(']'))
                    && !toks[j - 1].is_ident("vec");
                return (!index || (j >= 2 && toks[j - 1].is_punct('!'))).then_some(j);
            }
            Tok::Punct('(' | '{') if depth == 0 => return None,
            Tok::Punct('(' | '[' | '{') => depth -= 1,
            Tok::Punct(';') if depth == 0 => return None,
            _ => {}
        }
    }
    None
}

/// The tokens of the array that opens at `toks[open]`, with `&` and `vec!` before it.
fn array_unit(toks: &[Token], open: usize) -> std::ops::Range<usize> {
    let end = super::close_of(toks, open) + 1;
    let mut start = open;
    if start >= 2 && toks[start - 1].is_punct('!') && toks[start - 2].is_ident("vec") {
        start -= 2;
    }
    while start > 0 && toks[start - 1].is_punct('&') {
        start -= 1;
    }
    start..end
}

/// The calls of the statement from `toks[from]` on take its items as accounts: a call about an
/// account or a test of an account (`.iter().any(|p| account.starts_with(p))`).
fn iterates_into_account(toks: &[Token], from: usize) -> bool {
    (from..statement_end(toks, from)).any(|k| {
        let Some(name) = toks[k].ident() else {
            return false;
        };
        if !toks.get(k + 1).is_some_and(|n| n.is_punct('(')) {
            return false;
        }
        is_account_callee(name)
            || (STRING_METHODS.contains(&name)
                && k >= 1
                && toks[k - 1].is_punct('.')
                && mentions_account(toks, operand_before(toks, k - 1)))
    })
}

/// How the array `w` is used as accounts: looped over by a name of an account, iterated into a
/// call about an account, or the result of a function of accounts.
fn array_use(toks: &[Token], w: &std::ops::Range<usize>) -> Option<&'static str> {
    if !toks
        .get(w.start)
        .is_some_and(|t| t.is_punct('[') || t.is_punct('&') || t.is_ident("vec"))
    {
        return None;
    }
    // `for account in ["661", "663"]`
    if w.start >= 1 && toks[w.start - 1].is_ident("in") {
        let mut p = w.start - 1;
        while p > 0 && !toks[p - 1].is_ident("for") && !is_boundary(&toks[p - 1]) {
            p -= 1;
        }
        if mentions_account(toks, p..w.start - 1) {
            return Some("a loop over accounts");
        }
    }
    // `["30", "31"].iter().any(|p| account.starts_with(p))`
    let iterated = toks.get(w.end).is_some_and(|t| t.is_punct('.'))
        && toks
            .get(w.end + 1)
            .is_some_and(|t| t.is_ident("iter") || t.is_ident("into_iter"));
    if iterated && iterates_into_account(toks, w.end) {
        return Some("a list iterated as accounts");
    }
    // The result of a function of accounts (`fn posts_to(&self) -> &[&str] { &["92"] }`).
    let tail = w.start >= 1
        && toks[w.start - 1].is_punct('{')
        && toks.get(w.end).is_some_and(|t| t.is_punct('}'));
    if tail {
        let fns = super::enclosing_fns(toks);
        if fns[w.start]
            .as_deref()
            .is_some_and(|f| is_account_ident(f) || RESULT_ACCOUNT_FNS.contains(&f))
        {
            return Some("the result of a function of accounts");
        }
    }
    None
}

/// Bindings and constants whose value consists only of literals shaped like an account code
/// (`let money = ["30", "31", "33"];`, `const OTHER: &str = "685";`): the name and the indices of
/// the literals.
fn code_sets(toks: &[Token]) -> Vec<(String, std::ops::Range<usize>, Vec<usize>)> {
    let mut out = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        if !(t.is_ident("let") || t.is_ident("const") || t.is_ident("static")) {
            continue;
        }
        let mut n = i + 1;
        if toks.get(n).is_some_and(|t| t.is_ident("mut")) {
            n += 1;
        }
        let Some(name) = toks.get(n).and_then(Token::ident) else {
            continue;
        };
        let Some(eq) = (n + 1..toks.len().min(n + 16))
            .find(|&j| toks[j].is_punct(';') || toks[j].is_punct('{') || is_assignment(toks, j))
        else {
            continue;
        };
        if !is_assignment(toks, eq) {
            continue;
        }
        let Some(end) = (eq + 1..toks.len()).find(|&j| toks[j].is_punct(';')) else {
            continue;
        };
        let value = &toks[eq + 1..end];
        let only_codes = value.iter().all(|t| {
            t.is_punct(',')
                || t.is_punct('[')
                || t.is_punct(']')
                || t.is_punct('&')
                || str_lit(Some(t)).is_some_and(is_account_code)
        });
        let lits: Vec<usize> = (eq + 1..end)
            .filter(|&j| str_lit(toks.get(j)).is_some())
            .collect();
        if only_codes && !lits.is_empty() {
            out.push((name.to_string(), i..end, lits));
        }
    }
    out
}

/// Endings of call names that mention accounts while the argument is what the accounts belong to: a
/// form line, a key, a kind (`accounts_of("1165")` means the accounts of line 1165 of the balance
/// sheet; `account_balance_of(org, key, …)`, `account_for(doc)`).
const OWNER_ENDINGS: &[&str] = &["_of", "_for", "_by"];

/// A call about an account: its name mentions an account or the account tree (`is_under`,
/// `under_str`), not what the accounts belong to ([`OWNER_ENDINGS`]).
fn is_account_callee(name: &str) -> bool {
    if ACCOUNT_METHODS.contains(&name) {
        return true;
    }
    if OWNER_ENDINGS.iter().any(|e| name.ends_with(e)) {
        return false;
    }
    is_account_ident(name) || name.split('_').any(|p| p == "under")
}

/// The name at `toks[u]` is used as accounts: it stands where an account would (`context`), its
/// items go to a call about an account (`money.iter().any(|m| chart.is_under(&g.cr, m))`), or it is
/// an item of a list next to accounts (`vec![accounts.a, OTHER.to_string()]`).
fn used_as_accounts(toks: &[Token], u: usize, scrutinees: &[bool], params: &Params) -> bool {
    if context(toks, u, scrutinees, params).is_some() {
        return true;
    }
    let iterated = toks.get(u + 1).is_some_and(|t| t.is_punct('.'))
        && toks
            .get(u + 2)
            .is_some_and(|t| t.is_ident("iter") || t.is_ident("into_iter"));
    if toks.get(u + 1).is_some_and(|t| t.is_punct('.'))
        && toks.get(u + 2).is_some_and(|t| t.is_ident("contains"))
        && toks.get(u + 3).is_some_and(|t| t.is_punct('('))
    {
        let close = super::close_of(toks, u + 3);
        if mentions_account(toks, u + 4..close) {
            return true;
        }
    }
    if iterated && iterates_into_account(toks, u + 3) {
        return true;
    }
    // An item of a list next to accounts.
    let w = wrapped(toks, u);
    let mut j = w.start;
    let mut depth = 0i32;
    while j > 0 {
        j -= 1;
        match toks[j].tok {
            Tok::Punct(')' | ']' | '}') => depth += 1,
            Tok::Punct('(' | '{') if depth == 0 => return false,
            Tok::Punct('(' | '{') => depth -= 1,
            Tok::Punct('[') if depth == 0 => {
                let close = super::close_of(toks, j);
                return super::split_commas(toks, j + 1, close)
                    .into_iter()
                    .any(|a| !a.contains(&u) && mentions_account(toks, a));
            }
            Tok::Punct('[') => depth -= 1,
            Tok::Punct(';') => return false,
            _ => {}
        }
    }
    false
}

/// The end of the statement that holds `toks[i]`: the `;` (or the `{` of its block) at depth 0.
fn statement_end(toks: &[Token], i: usize) -> usize {
    let mut depth = 0i32;
    let mut j = i;
    while let Some(t) = toks.get(j) {
        match t.tok {
            Tok::Punct('(' | '[') => depth += 1,
            Tok::Punct(')' | ']') => {
                if depth == 0 {
                    return j;
                }
                depth -= 1;
            }
            Tok::Punct(';' | '{' | '}') if depth == 0 => return j,
            _ => {}
        }
        j += 1;
    }
    j
}

/// A set of codes of a unit: the index of the unit, the tokens of its definition, its literals.
type CodeSet = (usize, std::ops::Range<usize>, Vec<usize>);

/// The literals of the code sets (`code_sets`) that are used as accounts anywhere in their crate (a
/// set from `ledger_rules.rs` is used in `arrears.rs`): the literal indices, keyed by the path of
/// the unit.
fn sets_used_as_accounts(
    input: &Input,
    params: &Params,
) -> std::collections::HashMap<String, Vec<usize>> {
    use std::collections::{HashMap, HashSet};
    let units: Vec<(&str, &crate::workspace::Unit)> =
        super::units(input, super::is_product).collect();
    let mut defs: HashMap<(&str, String), Vec<CodeSet>> = HashMap::new();
    for (n, (krate, u)) in units.iter().enumerate() {
        for (name, def, lits) in code_sets(&u.code) {
            defs.entry((krate, name)).or_default().push((n, def, lits));
        }
    }
    let mut used: HashSet<(&str, String)> = HashSet::new();
    for (n, (krate, u)) in units.iter().enumerate() {
        let toks = &u.code;
        let mut scrutinees = None;
        for (i, t) in toks.iter().enumerate() {
            let Some(w) = t.ident() else { continue };
            let key = (*krate, w.to_string());
            if used.contains(&key) {
                continue;
            }
            let Some(sets) = defs.get(&key) else { continue };
            if sets.iter().any(|(m, def, _)| *m == n && def.contains(&i)) {
                continue;
            }
            let scr = scrutinees.get_or_insert_with(|| match_scrutinees(toks));
            if used_as_accounts(toks, i, scr, params) {
                used.insert(key);
            }
        }
    }
    let mut out: HashMap<String, Vec<usize>> = HashMap::new();
    for (key, sets) in &defs {
        if used.contains(key) {
            for (n, _, lits) in sets {
                out.entry(units[*n].1.path.clone())
                    .or_default()
                    .extend(lits);
            }
        }
    }
    out
}

/// For each token: whether the innermost `match` (or `matches!`) that has it among its patterns is
/// over an account.
fn match_scrutinees(toks: &[Token]) -> Vec<bool> {
    let mut out = vec![false; toks.len()];
    // (over an account, the brace depth of the body)
    let mut stack: Vec<(bool, usize)> = Vec::new();
    let mut depth = 0usize;
    let mut i = 0;
    while i < toks.len() {
        let t = &toks[i];
        if t.is_ident("match") {
            // The scrutinee: to the `{` at bracket depth 0.
            let mut j = i + 1;
            let mut d = 0i32;
            while let Some(u) = toks.get(j) {
                match u.tok {
                    Tok::Punct('(' | '[') => d += 1,
                    Tok::Punct(')' | ']') => d -= 1,
                    Tok::Punct('{') if d == 0 => break,
                    Tok::Punct(';') => break,
                    _ => {}
                }
                j += 1;
            }
            let over = mentions_account(toks, i + 1..j.min(toks.len()));
            if toks.get(j).is_some_and(|u| u.is_punct('{')) {
                for m in out.iter_mut().take(j).skip(i) {
                    *m = stack.last().is_some_and(|s| s.0);
                }
                depth += 1;
                stack.push((over, depth));
                i = j + 1;
                continue;
            }
        }
        if t.is_ident("matches")
            && toks.get(i + 1).is_some_and(|u| u.is_punct('!'))
            && toks.get(i + 2).is_some_and(|u| u.is_punct('('))
        {
            let close = super::close_of(toks, i + 2);
            let args = super::split_commas(toks, i + 3, close);
            if let Some(first) = args.first() {
                let over = mentions_account(toks, first.clone());
                for m in out.iter_mut().take(close).skip(first.end) {
                    *m = over;
                }
            }
            i = close + 1;
            continue;
        }
        match t.tok {
            Tok::Punct('{') => depth += 1,
            Tok::Punct('}') => {
                if stack.last().is_some_and(|s| s.1 == depth) {
                    stack.pop();
                }
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
        out[i] = stack.last().is_some_and(|s| s.0 && s.1 == depth);
        i += 1;
    }
    out
}

/// The literal accounts in the context of an account in one file: `(line, code, context)`.
pub fn places(toks: &[Token], params: &Params, sets: &[usize]) -> Vec<(u32, String, &'static str)> {
    let scrutinees = match_scrutinees(toks);
    let attr = super::in_attribute(toks);
    let mut out = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        let Some(s) = str_lit(Some(t)) else { continue };
        if !is_account_code(s) || attr[i] {
            continue;
        }
        let why = context(toks, i, &scrutinees, params).or_else(|| {
            sets.contains(&i)
                .then_some("a set of codes used as accounts")
        });
        if let Some(why) = why {
            out.push((t.line, s.to_string(), why));
        }
    }
    out
}

pub fn run(input: &Input) -> Vec<Violation> {
    let params = Params::of(input);
    let sets = sets_used_as_accounts(input, &params);
    let mut out = Vec::new();
    for (_, u) in super::units(input, super::is_product) {
        if super::is_demo(&u.path) || OWNERS.iter().any(|o| u.path.starts_with(o)) {
            continue;
        }
        let set = sets.get(&u.path).map_or(&[][..], Vec::as_slice);
        for (line, code, why) in places(&u.code, &params, set) {
            out.push(Violation::new(&u.path, line, format!("\"{code}\": {why}")));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::fake::found;

    #[test]
    fn literals_in_the_context_of_an_account() {
        let src = r#"fn f(e: &Entry, doc: &Doc) {
            let x = GlEntry::new("361", "701", amount);
            b.dr("631").cr("311");
            if e.account.starts_with("63") {}
            if dr == "641" {}
            if "644" != e.cr_account {}
            const DEFAULT_STOCK_ACCOUNT: &str = "281";
            let vat_accounts = ["641", "644"];
            match e.dr.as_str() {
                "361" | "362" => {}
                _ => {}
            }
            let ok = matches!(acc.code(), "3311" | "3312");
            if e.account.is_under("37") {}
        }"#;
        let got = found(run, "mod-x", "modules/x/backend/src/a.rs", src);
        let codes: Vec<String> = got
            .iter()
            .map(|g| g.split(':').next().unwrap().to_string())
            .collect();
        assert_eq!(
            codes,
            vec![
                "2 \"361\"",
                "2 \"701\"",
                "3 \"631\"",
                "3 \"311\"",
                "4 \"63\"",
                "5 \"641\"",
                "6 \"644\"",
                "7 \"281\"",
                "8 \"641\"",
                "8 \"644\"",
                "10 \"361\"",
                "10 \"362\"",
                "13 \"3311\"",
                "13 \"3312\"",
                "14 \"37\""
            ]
        );
    }

    /// Forms that are easy to miss (wrappers, string keys, fallbacks, closures, blocks, named sets,
    /// parameters named as an account).
    #[test]
    fn wrapped_keyed_and_derived_contexts() {
        let src = r#"fn left(&self, ctx: &Ctx, doc: &Doc, employee: Id, account: &str) {}
        fn f(e: &Entry, r: &Row) {
            let q = EntryQuery { dr: Some("661".into()), ..Default::default() };
            let s = Source::register(X).filter("account", "663");
            if r.get_str("account") == "685" {}
            let a = d.read(terms.expense_account).map_or_else(|| "92".into(), |a| a.code());
            let b = c.opt_str("expenseAccount").unwrap_or_else(|| "91".to_string());
            let i = accounts.iter().position(|a| a == "631");
            let account = if c { x } else { "632".to_string() };
            let fee_account = match k { K::A => "651", _ => "652" };
            owed.left(ctx, doc, e, "641");
            let money = ["30", "31"];
            if money.iter().any(|m| chart.is_under(&e.cr, m)) {}
            const OTHER: &str = "685";
            let debt = vec![accounts.suppliers.clone(), OTHER.to_string()];
            let tail = String::from("642");
            let dt_account = Some(String::from("643"));
            const CLASS: &str = "71";
            if e.entry.cr.starts_with(CLASS) {}
            const BY: &[&str] = &["661", "663"];
            if BY.contains(&e.dr) {}
        }"#;
        let got = found(run, "mod-x", "modules/x/backend/src/a.rs", src);
        let codes: Vec<String> = got
            .iter()
            .map(|g| g.split(':').next().unwrap().to_string())
            .collect();
        assert_eq!(
            codes,
            vec![
                "3 \"661\"",
                "4 \"663\"",
                "5 \"685\"",
                "6 \"92\"",
                "7 \"91\"",
                "8 \"631\"",
                "9 \"632\"",
                "10 \"651\"",
                "10 \"652\"",
                "11 \"641\"",
                "12 \"30\"",
                "12 \"31\"",
                "14 \"685\"",
                "17 \"643\"",
                "18 \"71\"",
                "20 \"661\"",
                "20 \"663\"",
            ],
            "{got:#?}"
        );
    }

    #[test]
    fn arrays_of_accounts_and_sets_of_the_crate() {
        let src = r#"fn f(e: &Entry) {
            let q = Query::new().accounts(&["661", "663", GPH_OTHER]);
            let s = tax_account_scope(&["671"]);
            for account in ["661", "663"] {}
            if ["30", "31"].iter().any(|p| account.starts_with(p)) {}
            let w = Writes { accounts: &[TAX_GROUP, "685"], ..Writes::NOTHING };
            for c in ["10", "11"] {}
            let x = codes[0];
        }
        fn posts_to(&self) -> &[&str] {
            &[TAX_GROUP, "23", "91"]
        }
        fn lines(&self) -> &[&str] {
            &["1010", "1020"]
        }"#;
        let rules = r#"pub const GPH_OTHER: &str = "685";
        pub const LINES: &[&str] = &["10", "20"];"#;
        let user = r#"fn g() {
            let q = EntryQuery { account: Some(GPH_OTHER.into()), ..Default::default() };
            let l = form.lines(LINES);
        }"#;
        let input = crate::rules::fake::input(&[
            ("mod-x", "modules/x/backend/src/a.rs", src),
            ("mod-x", "modules/x/backend/src/rules.rs", rules),
            ("mod-x", "modules/x/backend/src/user.rs", user),
        ]);
        let got: Vec<String> = run(&input)
            .into_iter()
            .map(|v| {
                format!(
                    "{}:{} {}",
                    v.path.rsplit('/').next().unwrap(),
                    v.line,
                    v.what
                )
            })
            .map(|g| g.split(": ").next().unwrap().to_string())
            .collect();
        assert_eq!(
            got,
            vec![
                "a.rs:2 \"661\"",
                "a.rs:2 \"663\"",
                "a.rs:3 \"671\"",
                "a.rs:4 \"661\"",
                "a.rs:4 \"663\"",
                "a.rs:5 \"30\"",
                "a.rs:5 \"31\"",
                "a.rs:6 \"685\"",
                "a.rs:11 \"23\"",
                "a.rs:11 \"91\"",
                "rules.rs:1 \"685\"",
            ],
            "{got:#?}"
        );
    }

    /// The result of a function named as an account: a literal tail of its body, or the arms of a
    /// `match` or the branches of an `if` that form that tail, wrapped or not; the abbreviation
    /// `acct`.
    #[test]
    fn results_of_functions_of_accounts() {
        let src = r#"fn default_account() -> &'static str {
            "92"
        }
        fn expense_account(k: K) -> String {
            let x = k.normalize();
            match x { K::A => "91".into(), K::B => "93".to_string() }
        }
        fn credit_account(c: bool) -> Option<String> {
            if c { Some("631".into()) } else { None }
        }
        fn kind_code(k: K) -> &'static str {
            match k { K::A => "10", _ => "11" }
        }
        fn account_note(k: K) -> &'static str {
            let code = match k { K::A => "12", _ => "13" };
            log(code);
            "ok"
        }
        fn f() {
            let acct = "685";
        }"#;
        let got = found(run, "mod-x", "modules/x/backend/src/a.rs", src);
        let codes: Vec<String> = got
            .iter()
            .map(|g| g.split(':').next().unwrap().to_string())
            .collect();
        assert_eq!(
            codes,
            vec![
                "2 \"92\"",
                "6 \"91\"",
                "6 \"93\"",
                "9 \"631\"",
                "20 \"685\"",
            ],
            "{got:#?}"
        );
    }

    #[test]
    fn derived_contexts_leave_other_codes() {
        let src = r#"fn line(&self, code: &str) {}
        fn f(d: &Doc) {
            let x = d.get_str("kind").unwrap_or("10");
            form.line("1010");
            let codes = ["101", "102"];
            for c in codes { push(c); }
            let pos = rows.iter().position(|a| a == "12");
            let kind = if c { "11" } else { "12" };
            let year = Some("2026".to_string());
            let n = x.set("HZ", "12");
            const DEFAULT_INCOME_CODE: &str = "101";
            let field = Field { credit_account: x, default: json!(DEFAULT_INCOME_CODE) };
            const ZO: &str = "83";
            let kind = Kind { zo: ZO, debit_account: acc::WAGES.any() };
            // the lines of the balance sheet (form 1) whose accounts are read
            for c in inp.end.accounts_of("1165") {}
            const INVENTORY_LINES: &[&str] = &["1101", "1102", "1110"];
            for line in INVENTORY_LINES { let a = inp.end.accounts_of(line); }
            let b = ctx.account_balance_of(&org, "1195", at);
            // a rule of the balance sheet: the lines a debit and a credit balance go to
            let rule = MapRule { prefix: x, dr_line: "1104".into(), cr_line: "1104".into() };
            if INVENTORY_LINES.contains(&rule.dr_line.as_str()) {}
            if rule.cr_line == "1660" {}
        }"#;
        let got = found(run, "mod-x", "modules/x/backend/src/a.rs", src);
        assert!(got.is_empty(), "{got:#?}");
    }

    #[test]
    fn other_codes_and_the_owner_places_are_not_accounts() {
        let src = r#"fn f(doc: &Doc) {
            let line = form.line("1010");
            if doc.number.starts_with("12") {}
            let income_code = "101";
            match kind { "101" => {}, _ => {} }
            let year = "2026";
            #[value(code = "10")]
            x.set("HZ", "12");
        }"#;
        assert!(found(run, "mod-x", "modules/x/backend/src/a.rs", src).is_empty());
        let chart = r#"fn f() { let x = GlEntry::new("361", "701", a); }"#;
        assert!(
            found(
                run,
                "engine",
                "engine/crates/engine/src/accounting/chart/acc.rs",
                chart
            )
            .is_empty()
        );
        assert!(found(run, "mod-demo", "modules/demo/backend/src/a.rs", chart).is_empty());
    }

    #[test]
    fn account_identifiers() {
        for w in [
            "account",
            "dr_account",
            "DEFAULT_STOCK_ACCOUNT",
            "acc",
            "corrAccount",
            "cr",
            "GlEntry",
        ] {
            assert!(is_account_ident(w), "{w}");
        }
        // A line's account, a line of accounts: an account.
        for w in [
            "line_account",
            "account_line",
            "AccountLine",
            "MigrationAccountLine",
            "ACCOUNT_LINES",
            "acc_lines",
            "chartLine",
        ] {
            assert!(is_account_ident(w), "{w}");
        }
        for w in [
            "accrual",
            "accept",
            "code",
            "description",
            "crate",
            "drive",
            "dr_line",
            "crLine",
            "INVENTORY_LINES",
            "CREDIT_LINES",
            "debit_line",
            "dtLine",
        ] {
            assert!(!is_account_ident(w), "{w}");
        }
    }
}
