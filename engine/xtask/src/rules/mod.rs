//! The static rules cover classes of defects that the compiler cannot see by itself (an account as
//! a string, a raw `Id` pair in a signature, a currency amount as a hryvnia `Amount`, a string
//! `match` over codes, a silent zero in a calculation). A lexical pass finds them in the sources,
//! like the checks of `check-deps`, but **without allowlists, counters or ratchets** (by design).
//!
//! Every rule has **zero tolerance** wherever it is in the gate: one violation fails
//! `cargo xtask check-deps`. Where the class is not converted yet, the rule only reports. The rule
//! itself names these places in [`Gate::AllBut`], each with what will convert the whole class there
//! (the concepts and their changes). That list is a schedule, not a count: it holds no numbers, a
//! new crate or folder is in the gate from the first day, and an entry whose place has no violation
//! left fails as stale. The change that removes the last violations also removes the entry, and
//! from that merge the rule is in the gate there. An exception is only a declaration at the place
//! that owns the rule, with its reason: each rule writes its owner places in its code (the chart of
//! accounts for `account-literals`, `kernel::vat` for `vat-formula`…), never as a list of
//! violations.
//!
//! `cargo xtask rules` prints what every rule measures by place (for task briefs);
//! `cargo xtask check-deps` runs the rules together with the checks.

use std::collections::BTreeMap;

use crate::lexer::{Tok, Token};
use crate::workspace::{Input, Unit};

pub mod account_literals;
pub mod average_complete;
pub mod book_column_lists;
pub mod cash_moves;
pub mod clippy_bools;
pub mod cost_address_groups;
pub mod coupling_enum_code;
pub mod cur_amount_fields;
pub mod dart_server_plan;
pub mod decimal_pub_fields;
pub mod disallowed_methods;
pub mod empty_declarations;
pub mod filing_home;
pub mod json_sql;
pub mod literal_codes;
pub mod module_surface;
pub mod newtype_transparent;
pub mod policy_readers;
pub mod print_literals;
pub mod raw_id_params;
pub mod regforms_xsd_coverage;
pub mod register_resource_strings;
pub mod repro_skeletons;
pub mod rule_norm_reads;
pub mod seal_cases;
pub mod silent_fallbacks_calc;
pub mod string_code_match;
pub mod string_ref_fields;
pub mod table_names;
pub mod threads;
pub mod timeline_readers;
pub mod today_reads;
pub mod vat_accounts;
pub mod vat_formula;
pub mod witness_types;

/// One place that breaks a rule.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Violation {
    /// The path relative to `ce/` (`modules/vat/backend/src/x.rs`), or to the repository for the
    /// files outside it.
    pub path: String,
    pub line: u32,
    /// What was found (`"641" in a GlEntry`).
    pub what: String,
}

impl Violation {
    pub fn new(path: &str, line: u32, what: impl Into<String>) -> Self {
        Violation {
            path: path.to_string(),
            line,
            what: what.into(),
        }
    }
}

/// A place where a rule only reports until the named package converts its whole class there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pending {
    /// A path prefix relative to `ce/` (`engine/crates/engine/src/accounting/`,
    /// `modules/vat/backend/`), or relative to the repository for the client
    /// (`ce/engine/app/lib/`).
    pub place: &'static str,
    /// What converts the class there and puts the place in the gate: the zone of zero tolerance
    /// ([`Z1`]…[`Z6`]), the client, or a planned change in words.
    pub by: &'static str,
    pub kind: PlaceKind,
}

/// The kind of a pending place: the test `pending_places_are_zones` enforces the allowed shapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceKind {
    /// A zone: a crate root (`modules/vat/backend/`), an engine layer
    /// (`engine/crates/engine/src/accounting/`, `engine/crates/engine/src/platform/`) or a client
    /// folder (`ce/engine/app/lib/`, `ce/engine/app/lib/features/`). It is never a file or a line,
    /// so a place is not a list of violations.
    Zone,
    /// A file a named concept creates or changes (a planned `compile_fail` case, the generated
    /// enums of the client, the options of the analyzer): a schedule, not a violation found.
    Planned,
}

impl Pending {
    pub const fn zone(place: &'static str, by: &'static str) -> Self {
        Pending {
            place,
            by,
            kind: PlaceKind::Zone,
        }
    }

    pub const fn planned(place: &'static str, by: &'static str) -> Self {
        Pending {
            place,
            by,
            kind: PlaceKind::Planned,
        }
    }
}

/// Where a rule is in the gate.
#[derive(Debug, Clone, Copy)]
pub enum Gate {
    /// Everywhere: any violation fails.
    Everywhere,
    /// Everywhere but these places, which the named packages convert (a violation there is
    /// reported, not failed).
    AllBut(&'static [Pending]),
}

pub struct Rule {
    /// The name of the rule (`account-literals`).
    pub name: &'static str,
    /// The typing guarantees that the rule serves (`T-ACC`).
    pub guarantee: &'static str,
    /// What it forbids and where its owner places are.
    pub about: &'static str,
    pub run: fn(&Input) -> Vec<Violation>,
    pub gate: Gate,
}

/// The outcome of a rule over the tree.
#[derive(Debug, Default)]
pub struct Outcome {
    /// Violations in the gate: each fails.
    pub failed: Vec<Violation>,
    /// Violations reported only, by the pending place.
    pub reported: BTreeMap<&'static str, Vec<Violation>>,
    /// Pending places with no violation left: the entry is stale and fails.
    pub stale: Vec<Pending>,
}

impl Outcome {
    pub fn ok(&self) -> bool {
        self.failed.is_empty() && self.stale.is_empty()
    }

    pub fn reported_count(&self) -> usize {
        self.reported.values().map(Vec::len).sum()
    }
}

/// Splits the violations by the gate of the rule.
pub fn evaluate(gate: Gate, mut violations: Vec<Violation>) -> Outcome {
    violations.sort();
    let pending: &[Pending] = match gate {
        Gate::Everywhere => &[],
        Gate::AllBut(p) => p,
    };
    let mut out = Outcome::default();
    for v in violations {
        // The longest pending prefix that covers the place.
        let place = pending
            .iter()
            .filter(|p| v.path.starts_with(p.place))
            .max_by_key(|p| p.place.len());
        match place {
            Some(p) => out.reported.entry(p.place).or_default().push(v),
            None => out.failed.push(v),
        }
    }
    for p in pending {
        if !out.reported.contains_key(p.place) {
            out.stale.push(*p);
        }
    }
    out
}

pub const RULES: &[Rule] = &[
    newtype_transparent::RULE,
    vat_formula::RULE,
    account_literals::RULE,
    json_sql::RULE,
    raw_id_params::RULE,
    string_ref_fields::RULE,
    cur_amount_fields::RULE,
    cost_address_groups::RULE,
    decimal_pub_fields::RULE,
    string_code_match::RULE,
    coupling_enum_code::RULE,
    policy_readers::RULE,
    timeline_readers::RULE,
    rule_norm_reads::RULE,
    today_reads::RULE,
    average_complete::RULE,
    vat_accounts::RULE,
    cash_moves::RULE,
    register_resource_strings::RULE,
    silent_fallbacks_calc::RULE,
    print_literals::RULE,
    book_column_lists::RULE,
    table_names::RULE,
    literal_codes::RULE,
    disallowed_methods::RULE,
    clippy_bools::RULE,
    seal_cases::RULE,
    witness_types::RULE,
    filing_home::RULE,
    regforms_xsd_coverage::RULE,
    repro_skeletons::RULE,
    threads::RULE,
    empty_declarations::RULE,
    module_surface::RULE,
    dart_server_plan::LOCAL_BASED_ON,
];

pub fn find(name: &str) -> Option<&'static Rule> {
    RULES.iter().find(|r| r.name == name)
}

// ---- the zones of zero tolerance (ratchet::ZERO_TOLERANCE) ----

/// engine::accounting, kernel.
pub const Z1: &str = "the zone core";
/// engine::platform, regforms, print, server, rpc-kit, report-builder, store, channels.
pub const Z2: &str = "the zone platform";
/// mod-statements, mod-closing.
pub const Z3: &str = "the zone closing";
/// mod-payroll.
pub const Z4: &str = "the zone payroll";
/// mod-vat, mod-trade, mod-inventory, mod-retail.
pub const Z5: &str = "the zone trade";
/// The other modules.
pub const Z6: &str = "the zone modules";

/// The zone that holds the path (`crates/<crate>/…`).
pub fn zone_of(path: &str) -> &'static str {
    let owned = crate::workspace::in_crates(path);
    let rest = owned.as_deref().unwrap_or(path);
    let krate = rest.split('/').next().unwrap_or("");
    match krate {
        "kernel" => Z1,
        "engine" if rest.starts_with("engine/src/accounting/") => Z1,
        "engine" | "regforms" | "print" | "server" | "rpc-kit" | "report-builder" | "store"
        | "channel" | "channel-mcp" | "mcp-protocol" | "uk-words" => Z2,
        "mod-statements" | "mod-closing" => Z3,
        "mod-payroll" => Z4,
        "mod-vat" | "mod-trade" | "mod-inventory" | "mod-retail" => Z5,
        _ => Z6,
    }
}

// ---- what the rules read ----

/// The production units of the crates that the predicate accepts (from the sources of the scanned
/// crates and of the others), each with its crate name.
pub fn units<'a>(
    input: &'a Input,
    take: impl Fn(&str) -> bool + 'a,
) -> impl Iterator<Item = (&'a str, &'a Unit)> + 'a {
    input
        .sources
        .iter()
        .chain(input.extra_sources.iter())
        .filter(move |(k, _)| take(k))
        .flat_map(|(k, us)| us.iter().map(move |u| (k.as_str(), u)))
}

/// `engine` and the modules: the code of the accounting.
pub fn is_engine_or_module(krate: &str) -> bool {
    krate == "engine" || krate.starts_with("mod-")
}

/// The product: every scanned crate (the modules, the engine, the platform, kernel, server,
/// channels, the shared leaves), but not the tool and test crates (`golden-tests`, `engine-macros`,
/// `engine-seal`).
pub fn is_product(krate: &str) -> bool {
    crate::workspace::is_scanned(krate)
}

/// The demo data of the program: fictional companies and their documents, outside the rules of
/// the accounting code («поза … демо/тестами»).
pub fn is_demo(path: &str) -> bool {
    path.starts_with("modules/demo/backend/") || path.contains("/src/platform/demo/")
}

/// The ident of a token, or "".
pub fn ident(t: Option<&Token>) -> &str {
    t.and_then(Token::ident).unwrap_or("")
}

/// The string of a literal token.
pub fn str_lit(t: Option<&Token>) -> Option<&str> {
    match t.map(|t| &t.tok) {
        Some(Tok::Str(s)) => Some(s.as_str()),
        _ => None,
    }
}

/// `toks[i]` is `a :: b` path separator start (`:` `:`).
pub fn is_path_sep(toks: &[Token], i: usize) -> bool {
    toks.get(i).is_some_and(|t| t.is_punct(':')) && toks.get(i + 1).is_some_and(|t| t.is_punct(':'))
}

/// The index of the bracket that closes the group opened at `toks[open]` (`(`, `[`, `{` or `<`).
/// For `<` only angle brackets are counted, and the scan stops at `;` and `{`, which cannot be in a
/// type.
pub fn close_of(toks: &[Token], open: usize) -> usize {
    let (o, c) = match toks.get(open).map(|t| &t.tok) {
        Some(Tok::Punct('(')) => ('(', ')'),
        Some(Tok::Punct('[')) => ('[', ']'),
        Some(Tok::Punct('{')) => ('{', '}'),
        Some(Tok::Punct('<')) => ('<', '>'),
        _ => return open,
    };
    let mut depth = 0usize;
    let mut j = open;
    while let Some(t) = toks.get(j) {
        if t.is_punct(o) {
            depth += 1;
        } else if t.is_punct(c) {
            // `->` inside generics is not a closing angle bracket
            let arrow = c == '>' && j > 0 && toks[j - 1].is_punct('-');
            if !arrow {
                depth -= 1;
                if depth == 0 {
                    return j;
                }
            }
        } else if o == '<' && (t.is_punct(';') || t.is_punct('{')) {
            return j;
        }
        j += 1;
    }
    toks.len()
}

/// The token ranges between the top-level commas of `toks[from..to]` (brackets of every kind, angle
/// brackets too, count as nesting).
pub fn split_commas(toks: &[Token], from: usize, to: usize) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = from;
    let mut j = from;
    while j < to {
        match &toks[j].tok {
            Tok::Punct('(' | '[' | '{' | '<') => depth += 1,
            Tok::Punct(')' | ']' | '}') => depth -= 1,
            Tok::Punct('>') if !(j > 0 && toks[j - 1].is_punct('-')) => depth -= 1,
            Tok::Punct(',') if depth == 0 => {
                out.push(start..j);
                start = j + 1;
            }
            _ => {}
        }
        j += 1;
    }
    if start < to {
        out.push(start..to);
    }
    out
}

/// The outer attributes `#[…]` that end right before `toks[i]` (the start of an item, after its
/// visibility): their token ranges, nearest first.
pub fn attrs_before(toks: &[Token], mut i: usize) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    while i > 0 && toks[i - 1].is_punct(']') {
        // The `[` that opens it.
        let mut depth = 0usize;
        let mut j = i - 1;
        loop {
            if toks[j].is_punct(']') {
                depth += 1;
            } else if toks[j].is_punct('[') {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            if j == 0 {
                return out;
            }
            j -= 1;
        }
        if j == 0 || !toks[j - 1].is_punct('#') {
            return out;
        }
        out.push(j - 1..i);
        i = j - 1;
    }
    out
}

/// The index before the visibility of an item whose keyword is at `toks[i]` (`pub`,
/// `pub(crate)`, `pub(in …)`): where its attributes end.
pub fn before_visibility(toks: &[Token], i: usize) -> usize {
    let mut k = i;
    if k > 0 && toks[k - 1].is_punct(')') {
        // `pub(crate)`
        let mut j = k - 1;
        while j > 0 && !toks[j].is_punct('(') {
            j -= 1;
        }
        if j > 0 && toks[j - 1].is_ident("pub") {
            k = j - 1;
        }
    } else if k > 0 && toks[k - 1].is_ident("pub") {
        k -= 1;
    }
    // `const fn`, `async fn`, `unsafe fn`
    while k > 0
        && matches!(
            ident(toks.get(k - 1)),
            "const" | "async" | "unsafe" | "extern"
        )
    {
        k -= 1;
    }
    k
}

/// Whether one of the attributes mentions all the words (`repr`, `transparent`).
pub fn attrs_mention(toks: &[Token], attrs: &[std::ops::Range<usize>], words: &[&str]) -> bool {
    attrs.iter().any(|r| {
        words
            .iter()
            .all(|w| toks[r.clone()].iter().any(|t| t.is_ident(w)))
    })
}

/// The name of the function that encloses each token (innermost), by the token index: for the
/// rules that allow a pattern only in a parser (`from_code`) or an owner function.
pub fn enclosing_fns(toks: &[Token]) -> Vec<Option<String>> {
    let mut out = vec![None; toks.len()];
    // (name, the depth of `{` of its body)
    let mut stack: Vec<(String, usize)> = Vec::new();
    let mut depth = 0usize;
    let mut pending: Option<String> = None;
    let mut paren = 0usize;
    for (i, t) in toks.iter().enumerate() {
        match &t.tok {
            Tok::Ident(w) if w == "fn" => {
                if let Some(name) = toks.get(i + 1).and_then(Token::ident) {
                    pending = Some(name.to_string());
                    paren = 0;
                }
            }
            Tok::Punct('(') if pending.is_some() => paren += 1,
            Tok::Punct(')') if pending.is_some() => paren = paren.saturating_sub(1),
            Tok::Punct(';') if pending.is_some() && paren == 0 => pending = None,
            Tok::Punct('{') => {
                depth += 1;
                if paren == 0
                    && let Some(name) = pending.take()
                {
                    stack.push((name, depth));
                }
            }
            Tok::Punct('}') => {
                if stack.last().is_some_and(|(_, d)| *d == depth) {
                    stack.pop();
                }
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
        out[i] = stack.last().map(|(n, _)| n.clone());
    }
    out
}

/// The tokens of the item attributes `#[…]` and `#![…]` (to skip literals that are metadata, not
/// code): a mask by token index.
pub fn in_attribute(toks: &[Token]) -> Vec<bool> {
    let mut out = vec![false; toks.len()];
    let mut i = 0;
    while i < toks.len() {
        if toks[i].is_punct('#') {
            let open = if toks.get(i + 1).is_some_and(|t| t.is_punct('!')) {
                i + 2
            } else {
                i + 1
            };
            if toks.get(open).is_some_and(|t| t.is_punct('[')) {
                let end = close_of(toks, open);
                for m in out.iter_mut().take(end.min(toks.len() - 1) + 1).skip(i) {
                    *m = true;
                }
                i = end + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// A parameter of a function or a field of a struct: its name and the tokens of its type.
#[derive(Debug, Clone)]
pub struct Typed {
    pub name: String,
    pub line: u32,
    pub ty: std::ops::Range<usize>,
    /// For a field: whether it is `pub` (with any restriction).
    pub public: bool,
    /// The tokens of the outer attributes before it (`#[field(label = "…")]`), empty without them.
    pub attrs: std::ops::Range<usize>,
}

/// A function signature: its name, line and parameters (`self` dropped).
#[derive(Debug, Clone)]
pub struct Signature {
    pub name: String,
    pub line: u32,
    pub params: Vec<Typed>,
}

/// The function signatures of a file (items, methods, trait methods; not closures).
pub fn signatures(toks: &[Token]) -> Vec<Signature> {
    let mut out = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        if !t.is_ident("fn") {
            continue;
        }
        let Some(name) = toks.get(i + 1).and_then(Token::ident) else {
            continue;
        };
        let mut j = i + 2;
        if toks.get(j).is_some_and(|t| t.is_punct('<')) {
            j = close_of(toks, j) + 1;
        }
        if !toks.get(j).is_some_and(|t| t.is_punct('(')) {
            continue;
        }
        let close = close_of(toks, j);
        let mut params = Vec::new();
        for r in split_commas(toks, j + 1, close) {
            if let Some(p) = typed_item(toks, r, false)
                && p.name != "self"
            {
                params.push(p);
            }
        }
        out.push(Signature {
            name: name.to_string(),
            line: t.line,
            params,
        });
    }
    out
}

/// A struct with named fields.
#[derive(Debug, Clone)]
pub struct Struct {
    pub name: String,
    pub line: u32,
    pub fields: Vec<Typed>,
}

/// The structs with named fields of a file.
pub fn structs(toks: &[Token]) -> Vec<Struct> {
    let mut out = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        if !t.is_ident("struct") {
            continue;
        }
        let Some(name) = toks.get(i + 1).and_then(Token::ident) else {
            continue;
        };
        let mut j = i + 2;
        if toks.get(j).is_some_and(|t| t.is_punct('<')) {
            j = close_of(toks, j) + 1;
        }
        while toks
            .get(j)
            .is_some_and(|t| !t.is_punct('{') && !t.is_punct(';') && !t.is_punct('('))
        {
            j += 1;
        }
        if !toks.get(j).is_some_and(|t| t.is_punct('{')) {
            continue;
        }
        let close = close_of(toks, j);
        let fields = split_commas(toks, j + 1, close)
            .into_iter()
            .filter_map(|r| typed_item(toks, r, true))
            .collect();
        out.push(Struct {
            name: name.to_string(),
            line: t.line,
            fields,
        });
    }
    out
}

/// Parses `[#[attr]] [pub[(…)]] [mut] name: Type` in `toks[r]`; a pattern that is not a single name
/// (`(a, b): (u8, u8)`, `&self`) gives `self` or nothing.
fn typed_item(toks: &[Token], r: std::ops::Range<usize>, field: bool) -> Option<Typed> {
    let mut k = r.start;
    while toks.get(k).is_some_and(|t| t.is_punct('#')) && k + 1 < r.end {
        k = close_of(toks, k + 1) + 1;
    }
    let attrs = r.start..k.min(r.end);
    let mut public = false;
    if toks.get(k).is_some_and(|t| t.is_ident("pub")) {
        public = true;
        k += 1;
        if toks.get(k).is_some_and(|t| t.is_punct('(')) {
            k = close_of(toks, k) + 1;
        }
    }
    // `&self`, `&'a mut self`, `mut self`, `self: Box<Self>`
    let selfish = toks[k.min(r.end)..r.end]
        .iter()
        .take_while(|t| !t.is_punct(':'))
        .any(|t| t.is_ident("self"));
    if selfish && !field {
        return Some(Typed {
            name: "self".into(),
            line: toks.get(k).map_or(0, |t| t.line),
            ty: r.end..r.end,
            public,
            attrs,
        });
    }
    if toks.get(k).is_some_and(|t| t.is_ident("mut")) {
        k += 1;
    }
    let name = toks.get(k).and_then(Token::ident)?;
    if !toks.get(k + 1).is_some_and(|t| t.is_punct(':')) || k + 2 > r.end {
        return None;
    }
    Some(Typed {
        name: name.to_string(),
        line: toks[k].line,
        ty: k + 2..r.end,
        public,
        attrs,
    })
}

/// The identifiers of a type without references, lifetimes and `mut` (`Option<&kernel::Id>` →
/// `Option kernel Id`).
pub fn type_words(toks: &[Token], ty: std::ops::Range<usize>) -> Vec<&str> {
    toks[ty]
        .iter()
        .filter_map(Token::ident)
        .filter(|w| *w != "mut" && *w != "dyn")
        .collect()
}

/// The type is `X`, `&X`, `Option<X>`, `Option<&X>` with the last path segment `X` in `names`
/// (paths before it dropped: `kernel::Id`).
pub fn type_is(toks: &[Token], ty: std::ops::Range<usize>, names: &[&str]) -> bool {
    let words = type_words(toks, ty.clone());
    let puncts_ok = toks[ty].iter().all(|t| {
        matches!(
            t.tok,
            Tok::Ident(_) | Tok::Other | Tok::Punct('&' | ':' | '<' | '>')
        )
    });
    if !puncts_ok {
        return false;
    }
    let core: Vec<&str> = match words.first() {
        Some(&"Option") => words[1..].to_vec(),
        _ => words,
    };
    core.last().is_some_and(|l| names.contains(l))
        && core
            .iter()
            .rev()
            .skip(1)
            .all(|w| w.chars().next().is_some_and(char::is_lowercase))
}

#[cfg(test)]
pub(crate) mod fake {
    //! Inputs of one or more files for the tests of the rules.

    use crate::workspace::{Input, Unit};

    /// An input with the files (`crate`, path under `ce/`, text).
    pub fn input(files: &[(&str, &str, &str)]) -> Input {
        let mut input = Input::default();
        for (krate, path, text) in files {
            input
                .sources
                .entry(krate.to_string())
                .or_default()
                .push(Unit::new(path, text));
        }
        input
    }

    /// The violations of a rule over one file of a crate, as `line what`.
    pub fn found(
        run: fn(&Input) -> Vec<super::Violation>,
        krate: &str,
        path: &str,
        text: &str,
    ) -> Vec<String> {
        run(&input(&[(krate, path, text)]))
            .into_iter()
            .map(|v| format!("{} {}", v.line, v.what))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::tokenize;

    #[test]
    fn a_pending_place_reports_and_the_rest_fails() {
        const P: &[Pending] = &[
            Pending::zone("engine/crates/engine/", Z2),
            Pending::zone("engine/crates/engine/src/accounting/", Z1),
            Pending::zone("modules/x/backend/", Z6),
        ];
        let v = |p: &str| Violation::new(p, 1, "x");
        let out = evaluate(
            Gate::AllBut(P),
            vec![
                v("engine/crates/engine/src/accounting/a.rs"),
                v("engine/crates/engine/src/platform/b.rs"),
                v("modules/y/backend/src/c.rs"),
            ],
        );
        assert_eq!(out.failed, vec![v("modules/y/backend/src/c.rs")]);
        assert_eq!(
            out.reported["engine/crates/engine/src/accounting/"].len(),
            1
        );
        assert_eq!(out.reported["engine/crates/engine/"].len(), 1);
        // mod-x has no violation left, so the entry is stale and fails.
        assert_eq!(out.stale, vec![P[2]]);
        assert!(!out.ok());
        let clean = evaluate(Gate::Everywhere, Vec::new());
        assert!(clean.ok());
    }

    /// No allowlist, no counter (by design): a rule has no file in
    /// `ce/engine/xtask/allow/`, and its pending places are folders of the tree (a typo would put
    /// a place in neither the gate nor the report).
    #[test]
    fn rules_have_no_allowlists_and_their_places_exist() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        // The workspace `ce/`: the pending places are relative to it.
        let backend = crate::workspace::backend_root();
        let backend = backend.as_path();
        let mut names = std::collections::BTreeSet::new();
        for rule in RULES {
            assert!(names.insert(rule.name), "two rules named {}", rule.name);
            assert!(
                crate::checks::find(rule.name).is_none(),
                "{} is both a check and a rule",
                rule.name
            );
            let list = root.join("allow").join(format!("{}.txt", rule.name));
            assert!(
                !list.exists(),
                "{}: a static rule has no allowlist — convert the place or keep it in \
                 the pending places of the rule with the package that converts it",
                list.display()
            );
            if let Gate::AllBut(pending) = rule.gate {
                for p in pending {
                    // A place of the client is named from the repository (`ce/engine/app/…`), the
                    // program is `ce/` itself (and the root of the public repository).
                    let path = backend.join(p.place.strip_prefix("ce/").unwrap_or(p.place));
                    // A planned file (a seal case) may not exist yet: its folder does.
                    let there = path.exists()
                        || path.extension().is_some()
                            && path.parent().is_some_and(std::path::Path::exists);
                    assert!(
                        there,
                        "{}: the pending place {} does not exist",
                        rule.name, p.place
                    );
                }
            }
        }
    }

    /// «A place is a zone» is a mechanism, not an agreement: a pending place of a zone is a crate
    /// root, an engine layer or a client folder, never a file or the folder of one form, which
    /// would be a list of violations with a ratchet. A planned place is a file (it has an
    /// extension), the schedule of a concept.
    #[test]
    fn pending_places_are_zones() {
        let zone = |p: &str| {
            // A crate or a folder of it that a named zone owns (the payroll postings:
            // `modules/payroll/backend/src/payroll/`), never a file or a line.
            let folder_of_a_crate = p
                .strip_prefix("engine/crates/")
                .or_else(|| p.strip_prefix("modules/"))
                .or_else(|| p.strip_prefix("../ee/crates/"))
                .and_then(|r| r.strip_suffix('/'))
                .is_some_and(|path| {
                    !path.is_empty()
                        && path
                            .split('/')
                            .all(|seg| !seg.is_empty() && !seg.contains('.'))
                });
            folder_of_a_crate
                || matches!(
                    p,
                    "engine/crates/engine/src/accounting/"
                        | "engine/crates/engine/src/platform/"
                        | "ce/engine/app/lib/"
                        | "ce/engine/app/lib/features/"
                )
        };
        let mut wrong = Vec::new();
        for rule in RULES {
            let Gate::AllBut(pending) = rule.gate else {
                continue;
            };
            for p in pending {
                let ok = match p.kind {
                    PlaceKind::Zone => zone(p.place),
                    PlaceKind::Planned => std::path::Path::new(p.place).extension().is_some(),
                };
                if !ok {
                    wrong.push(format!("{}: {} ({:?})", rule.name, p.place, p.kind));
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "pending places that are not a zone (a crate root, engine/src/accounting|platform, \
             ce/engine/app/lib, ce/engine/app/lib/features) or a planned file:\n{}",
            wrong.join("\n")
        );
    }

    #[test]
    fn enclosing_functions_by_token() {
        let toks = tokenize("fn a() { x; fn b(y: u8) { z } w } fn c();");
        let names = enclosing_fns(&toks);
        let at = |w: &str| {
            let i = toks.iter().position(|t| t.is_ident(w)).unwrap();
            names[i].clone()
        };
        assert_eq!(at("x").as_deref(), Some("a"));
        assert_eq!(at("z").as_deref(), Some("b"));
        assert_eq!(at("w").as_deref(), Some("a"));
    }

    #[test]
    fn attributes_before_an_item() {
        let toks = tokenize("#[derive(Clone)]\n#[repr(transparent)]\npub struct A(u8);");
        let s = toks.iter().position(|t| t.is_ident("struct")).unwrap();
        let attrs = attrs_before(&toks, before_visibility(&toks, s));
        assert_eq!(attrs.len(), 2);
        assert!(attrs_mention(&toks, &attrs, &["repr", "transparent"]));
    }
}
