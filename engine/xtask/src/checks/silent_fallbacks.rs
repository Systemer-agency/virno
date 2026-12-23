//! `silent-fallbacks`: the places where a failure or an absence silently becomes a value
//! («Заборонене виправлення»). Counted per file in the production code (outside `#[cfg(test)]`) of
//! `mod-*`, `engine`, `kernel`, `regforms`, `print`, `report-builder`, `server`, `channel`,
//! `channel-*`, `rpc-kit`, `uk-words` and the shared leaves (`mcp-protocol`):
//!
//! - `.unwrap_or(`, `.unwrap_or_default(`, `.map_or(`;
//! - `.unwrap_or_else(|| <literal>)`: a number, a string, `true` / `false`;
//! - `.ok()` not followed by `?` or by `.ok_or…` (the error is dropped, not turned into another);
//! - a `match` arm `Err(_) => <empty value>`, also among alternatives
//!   (`Ok(None) | Err(_) => None`): the empty value is `None`, `false`, a zero (`0`, `0.0`,
//!   `…::ZERO`), `""`, `String::new()` / `Vec::new()` / a new empty collection,
//!   `Default::default()` / `X::default()`, `vec![]`, `()`, `{}`, and each of them inside `Ok(…)`,
//!   a block `{ … }` or after `return`. An arm with a guard (`Err(_) if …`) or another value is not
//!   counted;
//! - `.unwrap_or_else(|_| <literal>)`: an error read as a constant;
//! - the dropped error of a reader of a stored value: a reader of `Fields` ([`FIELD_READERS`]) or
//!   of the typed layer ([`TYPED_READERS`]) whose value is bound by `let Ok(…) = …` /
//!   `if let Ok(…) = …` / `while let Ok(…) = …`, matched by `matches!(…, Ok(…))`, followed by
//!   `.is_ok_and(` or by `.unwrap_or_else(|_| …)` with any value, or matched by a `match` with an
//!   arm `Err(_) => …` of any value (a damaged value is skipped as if blank, or read as «ні» or as
//!   a default);
//! - a raw JSON mark: `.as_bool()` / `Value::as_bool`, by which a mark that is not a JSON boolean
//!   is read as «немає» (`== Some(true)`, `match … { Some(true) => …, _ => … }`); the strict reader
//!   `fields::value::boolean` reads a mark (`flag_of`, `flag_at`, a typed `bool`).
//!
//! - `.ok()` right after a reader: its error is dropped as if the value were blank;
//! - the value of a reading of a draft taken without its problems: `.value` / `.into_value()` right
//!   after `read_draft(…)`, `read_draft_in(…)`, `data_draft(…)`, `ext_draft(…)`, `table_draft(…)`
//!   ([`DRAFT_READERS`]). A malformed field is blank in it, so on a stored value the damage is read
//!   as «немає»; a strict reading is `.strict()?` (every problem at once, with the labels);
//! - `Id::parse(…).ok()` and `Id::parse(…).ok()?`: a text that is not an identifier is read as «no
//!   reference», whatever text it is (a stored dimension or subconto, a parameter, a memo);
//!   `engine::stored_id` reads a stored reference (with an error that names it);
//! - the method form `str::parse::<Id>()` / `parse::<kernel::Id>` is a reader of the forms above:
//!   `.ok()`, `let Ok` / `if let Ok` / `let Some(Ok(…))` (the function `str::parse::<Id>` passed to
//!   `map` too), a `match` with `Err(_)`, `matches!(…, Ok)`, `.unwrap_or_else(|_| …)`,
//!   `.is_ok_and`; `.unwrap_or…` / `.map_or…` right after either spelling of an id parse is one
//!   too.
//!
//! A place whose line, or the comment lines right above it, has `// saturate: <why>` is a justified
//! saturation and is not counted. A place of a reader (the forms above over a reader, a raw mark, a
//! draft without its problems, `Id::parse(…).ok()`) is justified only by a reason from the closed
//! list [`READER_REASONS`]: `// saturate(<reason>): <why>` ([`justified_reader`]). «A blank value
//! is none» is no reason, since a blank value is `Ok(None)` of the reader, not its error. Free text
//! is no reason either: nothing checks a word in it against the code (it could say `damaged` over a
//! reading of stored data). The allowlist only shrinks: `--write-allowlists` lowers the counts and
//! drops the files, and raises or adds one only with `SILENT_FALLBACKS_ALLOW_GROWTH='why'` (written
//! after `# growth:`).

use crate::lexer::{Tok, Token};
use crate::ratchet::{Findings, count};
use crate::workspace::{
    Input, Unit, is_channel_crate, is_module_crate, is_platform_crate, is_shared_leaf,
};

/// The environment variable that lets `--write-allowlists` raise a count (its value says why).
pub const GROWTH_ENV: &str = "SILENT_FALLBACKS_ALLOW_GROWTH";

/// The marker of a justified saturation.
pub const SATURATE: &str = "// saturate:";

/// The marker of a justified saturation of a reader: `// saturate(<reason>): <why>`, where the
/// reason is one of [`READER_REASONS`].
pub const SATURATE_READER: &str = "// saturate(";

/// The closed list of reasons for which the error of a reader of a stored value may be dropped,
/// each with what it claims, which a reviewer checks at the place. A reading of the database for
/// the books (a posting, a print, a report, a journal, an integrity rule) has none of them: it
/// reads strictly, and a damaged document is a separate state (`engine::document::damage`).
pub const READER_REASONS: &[(&str, &str)] = &[
    (
        "reported",
        "the error is turned right here into the error of its field (the generic validation, the \
         check of a draft of the wizard): nothing is dropped, only the message is its own",
    ),
    (
        "input",
        "the value is the input of this call — a form, a card, a draft or the parameters being \
         typed or saved now (a fill, a default, the context of a choice, a recalculation, a check \
         of the save), never a value read from the base: the generic check of the save names the \
         malformed field (1001)",
    ),
    (
        "own_value",
        "a value the program wrote itself, not data of a person: a memo of this call, the \
         server's own answer, a profile whose every value was checked when it was built",
    ),
    (
        "body_rule",
        "a rule of the integrity that reads every stored document of a period: a damaged \
         document is the finding of `engine.body_matches_structure` (a draft — \
         `engine.draft_body_matches_structure`) with its field named, so this rule passes its \
         damaged value by instead of stopping for every document",
    ),
    (
        "not_only_ids",
        "the text holds by its declaration either an identifier or a value of another kind (the \
         values of any field gathered for one prefetch of their names, a value of a change of a \
         card — an id, a date or a code): a text that is no id is that other kind and is read as \
         such; never a stored reference of a known kind — that one is read by `engine::stored_id`, \
         an error naming it",
    ),
    (
        "shown_as_stored",
        "the damaged value is shown as it is stored (the text of a print or of a message), not \
         replaced by a blank or a default",
    ),
];

/// The readings of a draft (`engine::typed::Drafted`): a malformed field is blank in `.value`.
pub const DRAFT_READERS: &[&str] = &[
    "read_draft",
    "read_draft_in",
    "data_draft",
    "ext_draft",
    "table_draft",
];

/// Whether the crate's production code is counted.
pub fn is_counted(krate: &str) -> bool {
    is_module_crate(krate)
        || is_channel_crate(krate)
        || is_shared_leaf(krate)
        || is_platform_crate(krate)
        || matches!(
            krate,
            "engine" | "kernel" | "server" | "channel" | "rpc-kit" | "uk-words"
        )
}

/// The silent fallbacks of one file: `(line, what)`.
pub fn places(toks: &[Token]) -> Vec<(u32, &'static str)> {
    let mut out = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        let Some(name) = t.ident() else { continue };
        let after_dot = i > 0 && toks[i - 1].is_punct('.');
        let call = toks.get(i + 1).is_some_and(|n| n.is_punct('('));
        if !after_dot || !call {
            continue;
        }
        let what = match name {
            // An id parse whose error becomes a value.
            "unwrap_or" | "unwrap_or_default" | "map_or" | "map_or_else"
                if after_an_id_parse(toks, i) =>
            {
                Some("unwrap_or(Id::parse)(reader)")
            }
            // The error of any other reader becoming a value.
            "unwrap_or" | "unwrap_or_default" | "map_or" | "map_or_else"
                if after_a_reader(toks, i) =>
            {
                Some("unwrap_or(reader)")
            }
            "unwrap_or" => Some("unwrap_or"),
            "unwrap_or_default" => Some("unwrap_or_default"),
            "map_or" => Some("map_or"),
            "unwrap_or_else" if literal_closure(&toks[i + 2..]) => {
                Some("unwrap_or_else(|| literal)")
            }
            // `Id::parse(…).ok()` and `Id::parse(…).ok()?` (in a function of an `Option` the `?`
            // drops the error as well): a text that is no identifier read as «no reference»
            "ok" if toks.get(i + 2).is_some_and(|n| n.is_punct(')'))
                && id_parse_at(toks, i)
                && !converted(&toks[i + 3..]) =>
            {
                Some("ok()(Id::parse)(reader)")
            }
            "ok" if toks.get(i + 2).is_some_and(|n| n.is_punct(')'))
                && !error_kept(&toks[i + 3..]) =>
            {
                Some(if after_a_reader(toks, i) {
                    "ok()(reader)"
                } else {
                    "ok()"
                })
            }
            "is_ok_and" if after_a_reader(toks, i) => Some("is_ok_and(reader)"),
            "unwrap_or_else" if after_a_reader(toks, i) && error_closure(&toks[i + 2..]) => {
                Some("unwrap_or_else(|_| …)(reader)")
            }
            "unwrap_or_else" if error_literal_closure(&toks[i + 2..]) => {
                Some("unwrap_or_else(|_| literal)")
            }
            "as_bool" => Some("raw as_bool"),
            "into_value" if after_a_draft(toks, i) => Some("draft value(reader)"),
            _ => None,
        };
        if let Some(what) = what {
            out.push((t.line, what));
        }
    }
    for (i, t) in toks.iter().enumerate() {
        // `.value` of a reading of a draft (a field, not a call)
        if t.is_ident("value")
            && i > 0
            && toks[i - 1].is_punct('.')
            && !toks.get(i + 1).is_some_and(|n| n.is_punct('('))
            && after_a_draft(toks, i)
        {
            out.push((t.line, "draft value(reader)"));
        }
        if t.is_ident("let") && ok_of_a_reader(toks, i) {
            out.push((t.line, "let Ok(reader)"));
        }
        if t.is_ident("matches") && matches_ok_of_a_reader(toks, i) {
            out.push((t.line, "matches!(reader, Ok)"));
        }
        if t.is_ident("match")
            && let Some(line) = err_arm_of_a_reader(toks, i)
        {
            out.push((line, "match reader { Err(_) }"));
        }
        // `Value::as_bool` passed as a function (`.and_then(Value::as_bool)`)
        if t.is_ident("as_bool") && i >= 2 && toks[i - 1].is_punct(':') && toks[i - 2].is_punct(':')
        {
            out.push((t.line, "raw as_bool"));
        }
    }
    for (i, t) in toks.iter().enumerate() {
        if t.is_ident("Err") && silent_err_arm(toks, i) {
            out.push((t.line, "Err(_) => empty"));
        }
    }
    out.sort_by_key(|(line, _)| *line);
    // An arm `Err(_) => <empty>` of a match over a reader is one place, not two: the form of the
    // reader (its saturation must name the damage).
    let reader_arms: Vec<u32> = out
        .iter()
        .filter(|(_, w)| *w == "match reader { Err(_) }")
        .map(|(l, _)| *l)
        .collect();
    out.retain(|(l, w)| *w != "Err(_) => empty" || !reader_arms.contains(l));
    out
}

/// Whether `toks[i]` is the `ok` of `Id::parse(…).ok()`, whatever text it parses: a reference of a
/// stored value, a parameter, a memo text (every such place gives its reason).
fn id_parse_at(toks: &[Token], i: usize) -> bool {
    i >= 2
        && toks[i - 1].is_punct('.')
        && opener_of(toks, i - 2).is_some_and(|k| id_parse_called(toks, k))
}

/// The `(` at `toks[open]` opens the call of an id parse: `Id::parse(…)` or the method form
/// `….parse::<Id>(…)` / `parse::<kernel::Id>(…)`.
fn id_parse_called(toks: &[Token], open: usize) -> bool {
    let function = open >= 4
        && toks[open - 1].is_ident("parse")
        && toks[open - 2].is_punct(':')
        && toks[open - 3].is_punct(':')
        && toks[open - 4].is_ident("Id");
    function
        || (open >= 1
            && (open.saturating_sub(10)..open).any(|s| id_turbofish(toks, s) == Some(open - 1)))
}

/// If `toks[k]` is the `parse` of `parse::<Id>` or `parse::<kernel::Id>`, called
/// (`s.parse::<Id>()`) or passed as a function (`.map(str::parse::<Id>)`), the index of the `>`
/// that closes the turbofish.
fn id_turbofish(toks: &[Token], k: usize) -> Option<usize> {
    let p = |j: usize, c: char| toks.get(j).is_some_and(|t| t.is_punct(c));
    if !(toks[k].is_ident("parse") && p(k + 1, ':') && p(k + 2, ':') && p(k + 3, '<')) {
        return None;
    }
    let mut j = k + 4;
    if toks.get(j).is_some_and(|t| t.is_ident("kernel")) && p(j + 1, ':') && p(j + 2, ':') {
        j += 3;
    }
    (toks.get(j).is_some_and(|t| t.is_ident("Id")) && p(j + 1, '>')).then_some(j + 1)
}

/// `.<name>` at `toks[i]` follows the call of an id parse ([`id_parse_called`]).
fn after_an_id_parse(toks: &[Token], i: usize) -> bool {
    i >= 2
        && toks[i - 1].is_punct('.')
        && opener_of(toks, i - 2).is_some_and(|k| id_parse_called(toks, k))
}

/// Whether the `Option` of `.ok()` is turned into a new error (`.ok_or(…)`, `.ok_or_else(…)`).
fn converted(rest: &[Token]) -> bool {
    matches!(rest, [dot, name, ..] if dot.is_punct('.')
        && name.ident().is_some_and(|n| n.starts_with("ok_or")))
}

/// The index of the `(` that `)` at `toks[close]` closes; `None` if it is not a `)`.
fn opener_of(toks: &[Token], close: usize) -> Option<usize> {
    if !toks[close].is_punct(')') {
        return None;
    }
    let mut depth = 0usize;
    let mut k = close;
    loop {
        match &toks[k].tok {
            Tok::Punct(')') => depth += 1,
            Tok::Punct('(') => {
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

/// Whether `.<name>` at `toks[i]` follows the call of a reading of a draft ([`DRAFT_READERS`]),
/// with or without a turbofish: `X::read_draft(row).value` does, `item.data_draft::<D>()?.value`
/// does not (a `?` stands between), and `t.data_draft::<D>().value` does.
fn after_a_draft(toks: &[Token], i: usize) -> bool {
    if i < 2 || !toks[i - 1].is_punct('.') {
        return false;
    }
    let Some(open) = opener_of(toks, i - 2) else {
        return false;
    };
    let mut k = open;
    // A turbofish `::<…>` before the parenthesis.
    if k >= 1 && toks[k - 1].is_punct('>') {
        let mut depth = 0usize;
        let mut j = k - 1;
        loop {
            if toks[j].is_punct('>') {
                depth += 1;
            } else if toks[j].is_punct('<') {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            let Some(prev) = j.checked_sub(1) else {
                return false;
            };
            j = prev;
        }
        if j < 2 || !toks[j - 1].is_punct(':') || !toks[j - 2].is_punct(':') {
            return false;
        }
        k = j - 2;
    }
    k >= 1
        && toks[k - 1]
            .ident()
            .is_some_and(|w| DRAFT_READERS.contains(&w))
}

/// Whether `Err(_)` at `toks[i]` is a pattern of a `match` arm (alone or among alternatives) that
/// has no guard and an empty value ([`empty_value`]).
fn silent_err_arm(toks: &[Token], i: usize) -> bool {
    let wildcard = toks.get(i + 1).is_some_and(|t| t.is_punct('('))
        && toks.get(i + 2).is_some_and(|t| t.is_ident("_"))
        && toks.get(i + 3).is_some_and(|t| t.is_punct(')'));
    if !wildcard {
        return false;
    }
    // To the `=>` of the arm, over the alternatives after it (`| Ok(None)`).
    let mut depth = 0usize;
    let mut j = i + 4;
    while let Some(t) = toks.get(j) {
        match &t.tok {
            Tok::Punct('=') if depth == 0 => {
                if !toks.get(j + 1).is_some_and(|n| n.is_punct('>')) {
                    return false;
                }
                let Some(len) = empty_value(&toks[j + 2..]) else {
                    return false;
                };
                // The value is the whole body of the arm (a block needs no comma after it).
                let block = toks.get(j + 2).is_some_and(|b| b.is_punct('{'));
                return block
                    || match toks.get(j + 2 + len) {
                        None => true,
                        Some(n) => n.is_punct(',') || n.is_punct('}'),
                    };
            }
            Tok::Punct('(' | '[') => depth += 1,
            Tok::Punct(')' | ']') => {
                if depth == 0 {
                    return false;
                }
                depth -= 1;
            }
            Tok::Punct(',' | ';' | '{' | '}') if depth == 0 => return false,
            Tok::Ident(w) if depth == 0 && w == "if" => return false,
            _ => {}
        }
        j += 1;
    }
    false
}

/// The number of tokens of an empty value at the start of `rest` (see the module docs), `None`
/// when it is not one.
fn empty_value(rest: &[Token]) -> Option<usize> {
    let first = rest.first()?;
    let punct = |k: usize, c: char| rest.get(k).is_some_and(|t| t.is_punct(c));
    match &first.tok {
        Tok::Str(text) if text.is_empty() => Some(1),
        Tok::Num(n) if zero(n) => Some(1),
        Tok::Ident(w) if w == "None" || w == "false" => Some(1),
        // `return None`
        Tok::Ident(w) if w == "return" => empty_value(&rest[1..]).map(|n| n + 1),
        // `Ok(None)`, `Ok(())`
        Tok::Ident(w) if w == "Ok" && punct(1, '(') => {
            let n = empty_value(&rest[2..])?;
            punct(2 + n, ')').then_some(n + 3)
        }
        // `vec![]`
        Tok::Ident(w) if w == "vec" && punct(1, '!') && punct(2, '[') && punct(3, ']') => Some(4),
        // `X::ZERO`, `Vec::new()`, `Default::default()`, `Settings::default()`
        Tok::Ident(_) => {
            let mut k = 0;
            while rest.get(k).is_some_and(|t| t.ident().is_some())
                && punct(k + 1, ':')
                && punct(k + 2, ':')
            {
                k += 3;
            }
            let last = rest.get(k)?.ident()?;
            if k == 0 {
                return None;
            }
            let ty = rest.get(k - 3).and_then(Token::ident).unwrap_or("");
            if last == "ZERO" {
                return Some(k + 1);
            }
            let called = punct(k + 1, '(') && punct(k + 2, ')');
            let empty_new = last == "new" && EMPTY_NEW.contains(&ty);
            (called && (last == "default" || empty_new)).then_some(k + 3)
        }
        // `()`
        Tok::Punct('(') if punct(1, ')') => Some(2),
        // `{}`, `{ None }`
        Tok::Punct('{') => {
            if punct(1, '}') {
                return Some(2);
            }
            let n = empty_value(&rest[1..])?;
            punct(1 + n, '}').then_some(n + 2)
        }
        _ => None,
    }
}

/// The types whose `new()` is an empty value.
const EMPTY_NEW: &[&str] = &[
    "String", "Vec", "BTreeMap", "BTreeSet", "HashMap", "HashSet", "VecDeque",
];

/// A number literal equal to zero (`0`, `0.0`, `0i64`, `0_u32`).
fn zero(n: &str) -> bool {
    let digits: String = n
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '_')
        .collect();
    digits.starts_with('0') && digits.chars().all(|c| matches!(c, '0' | '.' | '_'))
}

/// `|| <literal> )` after the opening parenthesis.
fn literal_closure(rest: &[Token]) -> bool {
    let [a, b, value, close, ..] = rest else {
        return false;
    };
    a.is_punct('|') && b.is_punct('|') && literal(value) && close.is_punct(')')
}

/// A literal: a string, a number, `true` / `false`.
fn literal(value: &Token) -> bool {
    match &value.tok {
        Tok::Str(_) | Tok::Num(_) | Tok::Other => true,
        Tok::Ident(s) => s == "true" || s == "false",
        Tok::Punct(_) => false,
    }
}

/// `|_| <literal> )` after the opening parenthesis: the error dropped for a constant.
fn error_literal_closure(rest: &[Token]) -> bool {
    let [a, under, b, value, close, ..] = rest else {
        return false;
    };
    a.is_punct('|')
        && under.is_ident("_")
        && b.is_punct('|')
        && literal(value)
        && close.is_punct(')')
}

/// The strict readers of `engine::fields::Fields`: their error means that a stored value is
/// damaged, so `let Ok(v) = row.text_of("x", "X") else { … }` or
/// `row.flag_of("x", "X").is_ok_and(|b| b)` skips the damaged value as if it were blank.
pub const FIELD_READERS: &[&str] = &[
    "text_of",
    "opt_text_of",
    "flag_of",
    "opt_flag_of",
    "req_str",
    "get_id",
    "opt_id_of",
    "req_id",
    "get_amount",
    "opt_amount",
    "get_qty",
    "opt_qty",
    "get_price",
    "opt_price",
    "get_rate",
    "opt_rate",
    "get_decimal",
    "opt_decimal",
    "get_i64",
    "opt_i64",
    "get_date",
    "req_date",
    "get_period",
    "get_as",
];

/// The readers of the typed layer (`engine::typed`): a field by its identifier
/// (`TypedRow`), a structure of a row (`FieldSet::read`): their error names the damaged field.
pub const TYPED_READERS: &[&str] = &[
    "read",
    "read_req",
    "read_or_default",
    "read_code",
    "read_number",
    "text_at",
    "opt_text_at",
    "flag_at",
    "opt_flag_at",
];

/// The typed readers of a whole structure of fields, called with its type (`.data::<D>()`,
/// `.data_in::<D>(…)` of `CatalogItem`): they return a `Result` whose error names the damaged field
/// by its label.
pub const TURBOFISH_READERS: &[&str] = &["data", "data_in"];

/// The name at `toks[k]` is a call of a reader (`.reader(` / `Type::reader(`).
fn reader_call(toks: &[Token], k: usize) -> bool {
    let Some(w) = toks[k].ident() else {
        return false;
    };
    // The method form of an id parse, called or passed as a function.
    if k >= 1
        && (toks[k - 1].is_punct('.') || toks[k - 1].is_punct(':'))
        && id_turbofish(toks, k).is_some()
    {
        return true;
    }
    // The typed reading of a whole card or record, such as `item.data::<OrdinaryPrice>()` (the
    // minimum base reads the ordinary price this way).
    if TURBOFISH_READERS.contains(&w)
        && k >= 1
        && toks[k - 1].is_punct('.')
        && toks.get(k + 1).is_some_and(|n| n.is_punct(':'))
        && toks.get(k + 2).is_some_and(|n| n.is_punct(':'))
        && toks.get(k + 3).is_some_and(|n| n.is_punct('<'))
    {
        return true;
    }
    (FIELD_READERS.contains(&w) || TYPED_READERS.contains(&w))
        && k >= 1
        && (toks[k - 1].is_punct('.') || toks[k - 1].is_punct(':'))
        && toks.get(k + 1).is_some_and(|n| n.is_punct('('))
        // A reader takes a field (`ctx.read()` is a context, not a reader).
        && toks.get(k + 2).is_some_and(|n| !n.is_punct(')'))
        && !io_read(toks, k)
}

/// Whether the `read` at `toks[k]` reads a file or a stream rather than a stored value: a function
/// of a module `fs` (`std::fs::read(path)`, `tokio::fs::read`) or `std::io::Read::read(&mut buf)`.
/// A reader of the typed layer takes a field, never a buffer.
fn io_read(toks: &[Token], k: usize) -> bool {
    if !toks[k].is_ident("read") {
        return false;
    }
    let of_fs = k >= 3
        && toks[k - 1].is_punct(':')
        && toks[k - 2].is_punct(':')
        && toks[k - 3].is_ident("fs");
    let into_a_buffer = toks.get(k + 2).is_some_and(|t| t.is_punct('&'))
        && toks.get(k + 3).is_some_and(|t| t.is_ident("mut"));
    of_fs || into_a_buffer
}

/// `let` at `toks[i]` binds `Ok(…)` (`let Ok(…) = … else`, `if let Ok(…) = … {`) to a value
/// that calls a reader ([`reader_call`]).
fn ok_of_a_reader(toks: &[Token], i: usize) -> bool {
    // The pattern to its `=`.
    let mut depth = 0usize;
    let mut ok = false;
    let mut j = i + 1;
    while let Some(t) = toks.get(j) {
        match &t.tok {
            Tok::Punct('(' | '[') => depth += 1,
            Tok::Punct(')' | ']') => depth = depth.saturating_sub(1),
            Tok::Punct('=') if depth == 0 => break,
            Tok::Punct(';' | '{' | '}') if depth == 0 => return false,
            // `Ok(…)` as the pattern or inside `Some(…)` (`let Some(Ok(item)) = arg.map(…)`); a
            // tuple of readings `let (Ok(a), Ok(b)) = (…)` is not counted yet
            Tok::Ident(w)
                if w == "Ok"
                    && toks.get(j + 1).is_some_and(|n| n.is_punct('('))
                    && (j == i + 1
                        || (j >= i + 3
                            && toks[j - 1].is_punct('(')
                            && toks[j - 2].is_ident("Some"))) =>
            {
                ok = true;
            }
            _ => {}
        }
        j += 1;
    }
    if !ok {
        return false;
    }
    // The value to its end: `{` of the block, `else`, `;`.
    let mut depth = 0usize;
    let mut k = j + 1;
    while let Some(t) = toks.get(k) {
        match &t.tok {
            Tok::Punct('(' | '[') => depth += 1,
            Tok::Punct(')' | ']') => depth = depth.saturating_sub(1),
            Tok::Punct('{' | ';') if depth == 0 => return false,
            Tok::Ident(w) if depth == 0 && w == "else" => return false,
            Tok::Ident(_) if reader_call(toks, k) => return true,
            _ => {}
        }
        k += 1;
    }
    false
}

/// `matches` at `toks[i]` is `matches!(<value calling a reader>, Ok(…) …)`.
fn matches_ok_of_a_reader(toks: &[Token], i: usize) -> bool {
    if !(toks.get(i + 1).is_some_and(|t| t.is_punct('!'))
        && toks.get(i + 2).is_some_and(|t| t.is_punct('(')))
    {
        return false;
    }
    let mut depth = 0usize;
    let mut reads = false;
    let mut k = i + 3;
    while let Some(t) = toks.get(k) {
        match &t.tok {
            Tok::Punct('(' | '[' | '{') => depth += 1,
            Tok::Punct(')' | ']' | '}') => {
                if depth == 0 {
                    return false;
                }
                depth -= 1;
            }
            Tok::Punct(',') if depth == 0 => {
                return reads && toks.get(k + 1).is_some_and(|n| n.is_ident("Ok"));
            }
            Tok::Ident(_) if reader_call(toks, k) => reads = true,
            _ => {}
        }
        k += 1;
    }
    false
}

/// If the `match` at `toks[i]` matches a value that calls a reader, and one of its arms is `Err(_)`
/// (alone or among alternatives, with any value), the line of that arm.
fn err_arm_of_a_reader(toks: &[Token], i: usize) -> Option<u32> {
    // The scrutinee to the `{` of the body.
    let mut depth = 0usize;
    let mut reads = false;
    let mut k = i + 1;
    loop {
        let t = toks.get(k)?;
        match &t.tok {
            Tok::Punct('(' | '[') => depth += 1,
            Tok::Punct(')' | ']') => depth = depth.saturating_sub(1),
            Tok::Punct('{') if depth == 0 => break,
            Tok::Punct(';' | '}') if depth == 0 => return None,
            Tok::Ident(_) if reader_call(toks, k) => reads = true,
            _ => {}
        }
        k += 1;
    }
    if !reads {
        return None;
    }
    // The arms of the body (brace depth 1, outside the parentheses of a pattern).
    let mut braces = 0usize;
    let mut parens = 0usize;
    while let Some(t) = toks.get(k) {
        match &t.tok {
            Tok::Punct('{') => braces += 1,
            Tok::Punct('}') => {
                braces -= 1;
                if braces == 0 {
                    return None;
                }
            }
            Tok::Punct('(' | '[') => parens += 1,
            Tok::Punct(')' | ']') => parens = parens.saturating_sub(1),
            Tok::Ident(w)
                if braces == 1
                    && parens == 0
                    && w == "Err"
                    && toks.get(k + 1).is_some_and(|n| n.is_punct('('))
                    && toks.get(k + 2).is_some_and(|n| n.is_ident("_"))
                    && toks.get(k + 3).is_some_and(|n| n.is_punct(')')) =>
            {
                return Some(t.line);
            }
            _ => {}
        }
        k += 1;
    }
    None
}

/// `.<name>` at `toks[i]` follows the call of a reader ([`reader_call`]):
/// `row.flag_of("x", "X").is_ok_and(…)`, `row.read(F.kind).unwrap_or_else(|_| …)`.
fn after_a_reader(toks: &[Token], i: usize) -> bool {
    if i < 2 || !toks[i - 2].is_punct(')') {
        return false;
    }
    let mut depth = 0usize;
    let mut k = i - 2;
    loop {
        match &toks[k].tok {
            Tok::Punct(')') => depth += 1,
            Tok::Punct('(') => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            _ => {}
        }
        if k == 0 {
            return false;
        }
        k -= 1;
    }
    k >= 1
        && (reader_call(toks, k - 1)
            || turbofish_name(toks, k).is_some_and(|n| reader_call(toks, n)))
}

/// The `(` at `toks[open]` follows a turbofish, `….name::<…>(`: the index of `name`
/// (`parse::<Id>`, `data::<OrdinaryPrice>`).
fn turbofish_name(toks: &[Token], open: usize) -> Option<usize> {
    if open < 1 || !toks[open - 1].is_punct('>') {
        return None;
    }
    let mut depth = 0usize;
    let mut j = open - 1;
    loop {
        if toks[j].is_punct('>') {
            depth += 1;
        } else if toks[j].is_punct('<') {
            depth -= 1;
            if depth == 0 {
                break;
            }
        }
        j = j.checked_sub(1)?;
    }
    (j >= 3 && toks[j - 1].is_punct(':') && toks[j - 2].is_punct(':')).then_some(j - 3)
}

/// Whether `|_| …` follows the opening parenthesis: the error is dropped, whatever the value.
fn error_closure(rest: &[Token]) -> bool {
    matches!(rest, [a, under, b, ..] if a.is_punct('|') && under.is_ident("_") && b.is_punct('|'))
}

/// Whether `?`, `.ok_or(` or `.ok_or_else(` follows `.ok()`, so the absence is still an error.
fn error_kept(rest: &[Token]) -> bool {
    match rest {
        [q, ..] if q.is_punct('?') => true,
        [dot, name, ..] if dot.is_punct('.') => {
            name.ident().is_some_and(|n| n.starts_with("ok_or"))
        }
        _ => false,
    }
}

/// Whether the line `line` (1-based) of the file, or the comment lines right above it, carry
/// [`SATURATE`] with its reason ([`has_reason`]): a bare marker declares nothing.
pub fn justified(text: &str, line: u32) -> bool {
    marked(text, line, |l| {
        l.split_once(SATURATE)
            .is_some_and(|(_, why)| has_reason(why))
            || reader_reason(l).is_some()
    })
}

/// Whether the text after the marker of a declaration is a reason: at least one letter or digit, so
/// not blank and not only punctuation (`// saturate: —`). This is the one test for every marker of
/// an exception at its place (`saturate`, `not-a-norm`, `form-text`, `term-exception`; the rule
/// `empty-declarations`).
pub fn has_reason(why: &str) -> bool {
    why.chars().any(char::is_alphanumeric)
}

/// Whether the line `line` (1-based) of `text`, or one of the comment lines right above it,
/// passes `mark`: the declaration of an exception at its place (`// saturate: <why>`,
/// `// not-a-norm: <kind>: <why>`).
pub fn marked(text: &str, line: u32, mark: impl Fn(&str) -> bool) -> bool {
    let lines: Vec<&str> = text.lines().collect();
    let Some(idx) = usize::try_from(line).ok().and_then(|l| l.checked_sub(1)) else {
        return false;
    };
    if lines.get(idx).is_some_and(|l| mark(l)) {
        return true;
    }
    let mut k = idx;
    while k > 0 {
        k -= 1;
        let l = lines[k].trim_start();
        if !l.starts_with("//") {
            return false;
        }
        if mark(l) {
            return true;
        }
    }
    false
}

/// Whether `what` drops the error of a reader of a stored value (or reads a raw mark): its
/// saturation must give a reason of the closed list ([`justified_reader`]).
pub fn of_a_reader(what: &str) -> bool {
    what.contains("reader") || what == "raw as_bool"
}

/// The reason of a marker `// saturate(<reason>): <why>` on `line`, when it is one of
/// [`READER_REASONS`] and has its explanation.
pub fn reader_reason(line: &str) -> Option<&'static str> {
    let (_, rest) = line.split_once(SATURATE_READER)?;
    let (reason, why) = rest.split_once("):")?;
    let known = READER_REASONS.iter().find(|(r, _)| *r == reason)?;
    has_reason(why).then_some(known.0)
}

/// [`justified`] for a place of [`of_a_reader`]: `// saturate(<reason>): <why>` with a reason of
/// [`READER_REASONS`].
pub fn justified_reader(text: &str, line: u32) -> bool {
    marked(text, line, |l| reader_reason(l).is_some())
}

fn file_findings(out: &mut Findings, u: &Unit) {
    for (line, what) in places(&u.code) {
        let ok = if of_a_reader(what) {
            justified_reader(&u.text, line)
        } else {
            justified(&u.text, line)
        };
        if !ok {
            count(out, u.path.clone(), format!("{}:{line} {what}", u.path));
        }
    }
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    for (krate, units) in &input.sources {
        if !is_counted(krate) {
            continue;
        }
        for u in units {
            file_findings(&mut out, u);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fake;
    use crate::lexer::{strip_cfg_test, tokenize};

    fn found(src: &str) -> Vec<&'static str> {
        places(&strip_cfg_test(tokenize(src)))
            .into_iter()
            .map(|(_, w)| w)
            .collect()
    }

    #[test]
    fn counts_the_silent_fallbacks() {
        let src = r#"
fn f(x: Option<i64>, r: Result<i64, E>) -> Option<i64> {
    let a = x.unwrap_or(0);
    let b = x.unwrap_or_default();
    let c = x.map_or(0, |v| v);
    let d = x.unwrap_or_else(|| 7);
    let e = x.unwrap_or_else(|| "x");
    let g = r.ok();
    let h = x.unwrap_or_else(|| compute());
    let i = r.ok()?;
    let j = r.ok().ok_or_else(|| e)?;
    let k = x.map_or_else(|| 0, |v| v);
    Ok(1)
}
#[cfg(test)]
mod tests { fn t() { let _ = x.unwrap_or(0); } }
"#;
        assert_eq!(
            found(src),
            vec![
                "unwrap_or",
                "unwrap_or_default",
                "map_or",
                "unwrap_or_else(|| literal)",
                "unwrap_or_else(|| literal)",
                "ok()"
            ]
        );
    }

    #[test]
    fn an_err_arm_with_an_empty_value_is_counted() {
        let src = r#"
fn f(r: Result<i64, E>) -> Option<i64> {
    let a = match r { Ok(v) => Some(v), Err(_) => None };
    let b = match r { Ok(Some(v)) => v, Ok(None) | Err(_) => 0 };
    let c = match r { Err(_) => String::new(), Ok(_) => s };
    let d = match r { Err(_) => Default::default(), Ok(v) => v };
    let e = match r { Err(_) => Settings::default(), Ok(v) => v };
    let g = match r { Err(_) => { None } Ok(v) => v };
    let h = match r { Err(_) => return Ok(None), Ok(v) => v };
    match r { Ok(_) => go(), Err(_) => {} }
    let i = match r { Err(_) => Decimal::ZERO, Ok(v) => v };
    let j = match r { Err(_) => vec![], Ok(v) => v };
    let k = match r { Err(_) => "", Ok(v) => v };
    let l = match r { Err(_) => 0.0, Ok(v) => v };
    let m = match r { Ok(v) => v, Err(_) => false };
    // not counted: a guard, another value, an error kept, a condition
    let n = match r { Err(_) if late => None, Err(_) => fallback(), Ok(v) => v };
    let o = match r { Err(_) => None.unwrap_or_else(go), Ok(v) => v };
    let p = match r { Err(_) => Vec::with_capacity(2), Err(e) => None, Ok(v) => v };
    let q = match r { Err(_) => Some(1), Ok(v) => v };
    if let Err(_) = r { return None; }
    let t = matches!(r, Err(_));
    Ok(1)
}
#[cfg(test)]
mod tests { fn t() { match r { Err(_) => None, _ => x } } }
"#;
        let arms: Vec<u32> = places(&strip_cfg_test(tokenize(src)))
            .into_iter()
            .filter(|(_, w)| *w == "Err(_) => empty")
            .map(|(l, _)| l)
            .collect();
        assert_eq!(arms, vec![3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);
        // like mod-assets/src/extensions/fixed_asset.rs::account_class
        let src = "fn account_class(data: &Row) -> Option<AssetClass> {\n    match data.read(F) {\n        Ok(Some(a)) => asset_class(a.code()),\n        Ok(None) | Err(_) => None,\n    }\n}\n";
        assert_eq!(found(src), vec!["match reader { Err(_) }"]);
    }

    /// An error of a reader of a stored value dropped.
    #[test]
    fn a_dropped_error_of_a_reader_is_counted() {
        let src = r#"
fn f(row: &Row, r: Result<bool, E>) -> Result<bool> {
    let a = row.flag_of("vatPayer", "Платник ПДВ").is_ok_and(|b| b);
    let b = row.flag_of("x", "X").unwrap_or_else(|_| false);
    let Ok(c) = row.text_of("kind", "Вид") else { return Ok(false) };
    if let Ok(Some(d)) = row.opt_text_of("from", "З") { go(d) }
    if let Ok(e) = row.read(F.kind) { go(e) }
    let g = matches!(row.read(F.risky), Ok(Some(true)));
    let h = row.read(F.kind).unwrap_or_else(|_| None);
    let i = match item.data.read(F.kind) {
        Ok(Some(k)) => k,
        Ok(None) | Err(_) => ItemKind::Goods,
    };
    let j = row.read_or_default(F.rate).is_ok_and(|r| r.is_zero());
    let k = ItemData::read(&row).unwrap_or_else(|_| fallback());
    // not counted: the error kept, another Result, a context, a computed fallback of the error
    let l = parse(s).is_ok_and(|v| v > 0);
    let m = row.flag_of("x", "X")?;
    let Ok(n) = lock.lock() else { return Ok(false) };
    if let Ok(o) = parse(s) { go(o) }
    let p = row.flag_of("x", "X").unwrap_or_else(|e| log(e));
    let Ok(q) = ctx.read().catalog_item(id) else { return Ok(false) };
    let t = matches!(parse(s), Ok(1));
    let u = match row.read(F.kind)? { Some(k) => k, None => ItemKind::Goods };
    Ok(true)
}
"#;
        assert_eq!(
            found(src),
            vec![
                "is_ok_and(reader)",
                "unwrap_or_else(|_| …)(reader)",
                "let Ok(reader)",
                "let Ok(reader)",
                "let Ok(reader)",
                "matches!(reader, Ok)",
                "unwrap_or_else(|_| …)(reader)",
                "match reader { Err(_) }",
                "is_ok_and(reader)",
                "unwrap_or_else(|_| …)(reader)",
            ]
        );
    }

    /// `.ok()` over a reader, and a saturation of a reader's error that names no damage.
    #[test]
    fn a_reader_dropped_by_ok_needs_a_reason_of_the_closed_list() {
        let src = "fn f(row: &Row) -> Option<Kind> {\n    // saturate: a blank kind is none\n    let a = row.read(F.kind).ok().flatten();\n    // saturate(input): the kind of the form being typed, the save names a malformed one\n    let b = row.read(F.kind).ok().flatten();\n    // saturate: a blank amount is zero\n    let c = x.ok().unwrap_or(0);\n    // saturate: a damaged value is none (a free text with the word is no reason)\n    let d = row.read(F.kind).ok().flatten();\n    // saturate(because): a reason outside the list\n    let e = row.read(F.kind).ok().flatten();\n    // saturate(input):\n    let g = row.read(F.kind).ok().flatten();\n    a\n}\n";
        assert_eq!(
            places(&strip_cfg_test(tokenize(src))),
            vec![
                (3, "ok()(reader)"),
                (5, "ok()(reader)"),
                (7, "ok()"),
                (7, "unwrap_or"),
                (9, "ok()(reader)"),
                (11, "ok()(reader)"),
                (13, "ok()(reader)"),
            ]
        );
        let input = fake::input(vec![fake::krate("kernel")], &[("kernel", "a.rs", src)]);
        let f = run(&input).unwrap();
        let entry = &f["engine/crates/kernel/src/a.rs"];
        // `b` gives a reason from the list with its explanation, and `c` is no reader; the others
        // give no valid reason.
        assert_eq!(entry.count, Some(4), "{:?}", entry.at);
        for (k, line) in [3, 9, 11, 13].iter().enumerate() {
            assert!(
                entry.at[k].ends_with(&format!(":{line} ok()(reader)")),
                "{:?}",
                entry.at
            );
        }
    }

    #[test]
    fn a_draft_read_without_its_problems_and_a_parsed_id_dropped_are_counted() {
        let src = "fn f(row: &Row, t: &Item) -> Result<()> {\n    let a = Header::read_draft(row).value;\n    let b = t.data_draft::<D>().value;\n    let c = Header::read_draft_in(row, &cur).into_value();\n    let d = Header::read_draft(row).strict()?;\n    let e = Header::read_draft(row).problems;\n    let g = Id::parse(&o.text_at(F.x)?).ok();\n    let h = Id::parse(&text)?;\n    // saturate(input): the header of the form being typed\n    let k = Header::read_draft(row).value;\n    let m = other.value;\n    let n = Id::parse(&text).ok();\n    // saturate: a free text is no reason for a parsed id\n    let p = Id::parse(&text).ok();\n    // saturate(own_value): the id of the server's own answer\n    let q = Id::parse(&text).ok();\n    Ok(())\n}\nfn g(s: &str) -> Option<Id> {\n    let r = Id::parse(s).ok()?;\n    let t = Id::parse(s).ok().ok_or(E)?;\n    Some(r)\n}\n";
        assert_eq!(
            places(&strip_cfg_test(tokenize(src))),
            vec![
                (2, "draft value(reader)"),
                (3, "draft value(reader)"),
                (4, "draft value(reader)"),
                (7, "ok()(Id::parse)(reader)"),
                (10, "draft value(reader)"),
                (12, "ok()(Id::parse)(reader)"),
                (14, "ok()(Id::parse)(reader)"),
                (16, "ok()(Id::parse)(reader)"),
                (20, "ok()(Id::parse)(reader)"),
            ]
        );
        let input = fake::input(vec![fake::krate("kernel")], &[("kernel", "a.rs", src)]);
        let entry = &run(&input).unwrap()["engine/crates/kernel/src/a.rs"];
        // Every `Id::parse(…).ok()` (and `.ok()?` in a function that returns an `Option`) needs a
        // reason from the closed list, whatever text it parses; free text is not one. `.ok_or`
        // keeps the error.
        assert_eq!(entry.count, Some(7), "{:?}", entry.at);
    }

    /// The method form `str::parse::<Id>()` reads an id as `Id::parse` does, so every way of
    /// dropping its error is a place of a reader: `.ok()`, `let Ok` / `if let Ok` /
    /// `let Some(Ok(…))`, a `match` with `Err(_)`, `matches!(…, Ok)`, `.unwrap_or…` / `.map_or…` /
    /// `.is_ok_and`. Where the error is kept (`?`, `.map_err`, `.transpose()?`), there is no such
    /// place.
    #[test]
    fn a_parsed_id_of_the_method_form_dropped_is_counted() {
        let src = "fn f(s: &str, o: Option<&str>) -> Result<()> {
    let a = s.parse::<Id>().ok();
    let b = o.and_then(|s| s.parse::<kernel::Id>().ok());
    let Ok(c) = s.parse::<Id>() else { return Ok(()) };
    if let Ok(d) = s.parse::<Id>() { go(d) }
    let e = match s.parse::<Id>() { Ok(id) => id.to_string(), Err(_) => s.to_string() };
    let g = s.parse::<Id>().unwrap_or_else(|_| fallback());
    let h = s.parse::<Id>().is_ok_and(|id| ids.contains(&id));
    let Some(Ok(k)) = o.map(str::parse::<Id>) else { return Ok(()) };
    let m = matches!(s.parse::<Id>(), Ok(_));
    let n = s.parse::<Id>()?;
    let p = s.parse::<Id>().map_err(|_| e)?;
    let q = o.map(str::parse::<Id>).transpose()?;
    let r = s.parse::<u32>().ok();
    // saturate(own_value): the id of the server's own answer
    let t = s.parse::<Id>().ok();
    // saturate: a free text is no reason for a parsed id
    let u = s.parse::<Id>().ok();
    Ok(())
}
";
        assert_eq!(
            places(&strip_cfg_test(tokenize(src))),
            vec![
                (2, "ok()(Id::parse)(reader)"),
                (3, "ok()(Id::parse)(reader)"),
                (4, "let Ok(reader)"),
                (5, "let Ok(reader)"),
                (6, "match reader { Err(_) }"),
                (7, "unwrap_or_else(|_| …)(reader)"),
                (8, "is_ok_and(reader)"),
                (9, "let Ok(reader)"),
                (10, "matches!(reader, Ok)"),
                (14, "ok()"),
                (16, "ok()(Id::parse)(reader)"),
                (18, "ok()(Id::parse)(reader)"),
            ]
        );
        let input = fake::input(vec![fake::krate("kernel")], &[("kernel", "a.rs", src)]);
        let entry = &run(&input).unwrap()["engine/crates/kernel/src/a.rs"];
        // A reason from the closed list justifies one; free text does not.
        assert_eq!(entry.count, Some(11), "{:?}", entry.at);
    }

    /// The typed reading of a whole card (`item.data::<D>()`, the way the minimum base reads the
    /// ordinary price, п. 188.1 ПКУ) counts as a reader, and so does any reader whose error
    /// `.unwrap_or…` / `.map_or…` turns into a value; an `Option` unwrapped after `?` and a
    /// `.data()` without a type do not.
    #[test]
    fn a_typed_card_read_and_a_reader_unwrapped_are_counted() {
        let src = "fn f(item: &CatalogItem, row: &Row) -> Result<()> {
    let a = item.data::<OrdinaryPrice>().ok();
    let b = item.data::<OrdinaryPrice>().unwrap_or(OrdinaryPrice::default());
    let Ok(c) = item.data_in::<ContractData>(&cur) else { return Ok(()) };
    let d = row.read(F.amount).unwrap_or(None);
    let e = row.read(F.amount).map_or(0, |v| 1);
    let g = item.data::<OrdinaryPrice>()?;
    let h = row.read(F.amount)?.unwrap_or(Amount::ZERO);
    let k = item.data_draft::<OrdinaryPrice>();
    let m = cfg.data().unwrap_or(x);
    // saturate(input): the card being typed
    let n = item.data::<OrdinaryPrice>().ok();
    Ok(())
}
";
        assert_eq!(
            places(&strip_cfg_test(tokenize(src))),
            vec![
                (2, "ok()(reader)"),
                (3, "unwrap_or(reader)"),
                (4, "let Ok(reader)"),
                (5, "unwrap_or(reader)"),
                (6, "unwrap_or(reader)"),
                (8, "unwrap_or"),
                (10, "unwrap_or"),
                (12, "ok()(reader)"),
            ]
        );
        let input = fake::input(vec![fake::krate("kernel")], &[("kernel", "a.rs", src)]);
        let entry = &run(&input).unwrap()["engine/crates/kernel/src/a.rs"];
        // A reason from the closed list justifies the last one.
        assert_eq!(entry.count, Some(7), "{:?}", entry.at);
    }

    #[test]
    fn every_reason_of_the_closed_list_is_read_and_nothing_else() {
        for (reason, why) in READER_REASONS {
            assert!(!why.is_empty());
            let line = format!("// saturate({reason}): an explanation");
            assert_eq!(reader_reason(&line), Some(*reason));
        }
        assert_eq!(reader_reason("// saturate(damaged): a value"), None);
        assert_eq!(reader_reason("// saturate: damaged"), None);
        assert_eq!(reader_reason("// saturate(input): —"), None);
    }

    #[test]
    fn a_read_of_a_file_or_a_stream_is_no_reader() {
        let src = "fn f() {\n    let a = std::fs::read(path).ok();\n    let b = fs::read(&path).ok();\n    let Ok(n) = stdin.read(&mut buf) else { return };\n    let c = row.read(F.kind).ok();\n}\n";
        assert_eq!(
            places(&strip_cfg_test(tokenize(src))),
            vec![(2, "ok()"), (3, "ok()"), (5, "ok()(reader)")]
        );
    }

    /// A raw JSON mark: a value that is not a JSON boolean is read as «немає».
    #[test]
    fn a_raw_json_mark_is_counted() {
        let src = r#"
fn f(row: &Row, v: &Value) -> bool {
    let a = row.get("risky").and_then(Value::as_bool) == Some(true);
    let b = v.as_bool() == Some(true);
    let c = match v.as_bool() { Some(true) => 1, _ => 0 };
    let d = v.get("x").and_then(serde_json::Value::as_bool);
    // not counted: the strict reader
    let e = row.flag_of("risky", "Ризиковий")?;
    a
}
"#;
        assert_eq!(
            found(src),
            vec!["raw as_bool", "raw as_bool", "raw as_bool", "raw as_bool"]
        );
    }

    #[test]
    fn a_saturation_without_a_reason_is_counted() {
        let src = "fn f() -> i64 {\n    // saturate:\n    let a = x.unwrap_or(0);\n    let b = x.unwrap_or(0); // saturate: —\n    let c = x.unwrap_or(0); // saturate: never negative\n    a\n}\n";
        assert!(!justified(src, 3));
        assert!(!justified(src, 4));
        assert!(justified(src, 5));
    }

    #[test]
    fn a_saturation_with_its_reason_is_not_counted() {
        let src = "fn f(n: usize) -> i64 {\n    // the length of a collection fits i64\n    // saturate: at most isize::MAX items\n    let a = i64::try_from(n).unwrap_or(i64::MAX);\n    let b = x.unwrap_or(0); // saturate: never negative\n    let c = x.unwrap_or(0);\n    a\n}\n";
        let input = fake::input(vec![fake::krate("kernel")], &[("kernel", "a.rs", src)]);
        let f = run(&input).unwrap();
        let entry = &f["engine/crates/kernel/src/a.rs"];
        assert_eq!(entry.count, Some(1), "{:?}", entry.at);
        assert!(entry.at[0].ends_with(":6 unwrap_or"), "{:?}", entry.at);
    }

    #[test]
    fn only_the_production_crates_are_counted() {
        let src = "fn f() { x.unwrap_or(0); }";
        let input = fake::input(
            vec![
                fake::krate("xtask"),
                fake::krate("mod-a"),
                fake::krate("server"),
                fake::krate("channel"),
                fake::krate("channel-mcp"),
                fake::krate("golden-tests"),
            ],
            &[
                ("xtask", "a.rs", src),
                ("mod-a", "a.rs", src),
                ("server", "a.rs", src),
                ("channel", "a.rs", src),
                ("channel-mcp", "a.rs", src),
                ("golden-tests", "a.rs", src),
            ],
        );
        let keys: Vec<String> = run(&input).unwrap().into_keys().collect();
        assert_eq!(
            keys,
            vec![
                "../ee/crates/channel-mcp/src/a.rs",
                "engine/crates/channel/src/a.rs",
                "engine/crates/server/src/a.rs",
                "modules/a/backend/src/a.rs"
            ]
        );
    }
}
