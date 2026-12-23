//! `coupling`: measures the main rule of the design, minimal coupling between modules, as a number.
//! A crate knows a module if its code (outside `#[cfg(test)]`) spells out something that belongs to
//! that module. There are four kinds:
//!
//! * `code`: a string literal equal to a code the module owns: a document, catalog, register,
//!   information register, report, closing step, print form or RPC method (`ownership.json`), a
//!   namespace of its RPC methods (`profitTax` of `profitTax.*`), or a code its production code
//!   declares as `code: "…"` (the rules and the choice predicates, also as `"@employedOn"`);
//! * `module`: a string literal equal to the code of a module (`"production"`, `"retail"`): the
//!   crate asks whether the module is there, or keys a table, a match or a policy section by it;
//! * `crate`: the module's crate, as a path `mod_x::…` or the literal `"mod-x"`;
//! * `prefix`: a string literal that is not a code itself but starts with a namespace of the module
//!   and a dot (`"statements."`, `"vat.erpn"`, `"hr.tck.extra"`): a prefix of its method or object
//!   names that the crate matches or completes (a table of journal groups by method prefix), or a
//!   name the crate puts into the module's namespace (a demo key `"vat.incoming"` that the VAT part
//!   takes). The namespaces are the first segments of the dotted codes the module owns
//!   (`ownership.json`: `vat` of `vat.declaration.get`, `hr` of `hr.tck`); the literal is a dotted
//!   name (segments of letters, digits and `_`, the last one may be empty), not a text
//!   (`"fop.testova@example.com"`, `"payroll.x: {e}"`). The namespace of a concept of the core
//!   ([`CORE_CONCEPTS`]: `demo` in the keys of the demo generators, `"demo.people"`) belongs to the
//!   core as well, and so does the code of a processor that starts with its core section of the
//!   menu (`ProcessorMeta::new("cash.rates", …)` in «Гроші», [`CORE_SECTIONS`]).
//!
//! Who may name what:
//!
//! * a `mod-*` crate: its own module and the core modules ([`CORE_MODULES`]);
//! * the core and the platform (`engine`, `print`, `regforms`, `report-builder`): only its own
//!   module and `engine` (target 0);
//! * `server` and the channels (`channel`, `channel-*`): the core modules (target 0). The only
//!   place that lists the modules by crate and code is the list of modules of an edition
//!   (`edition_community::EDITION`, a crate `edition-*`): the check does not scan it, and the
//!   engine does not depend on it (see `deps`).
//!
//! A code with owners of several kinds (`settlements`: an engine register and a trade report) is
//! not counted if one of its owners is allowed. A field name equal to a catalog code (`"employee"`)
//! counts too: the metric is a ratchet on how much a crate spells out of other modules.
//!
//! **A module code is often an ordinary word.** `"closing"` is both the namespace `closing.*` of
//! the engine and a closing balance; `"inventory"`, `"payroll"` and `"cash"` are core sections of
//! the menu ([`CORE_SECTIONS`]); `"fop"` is a legal form and the key of a demo counterparty. So a
//! module code counts:
//!
//! * where it names a module ([`names_a_module`]): an identifier with `module` in the same
//!   expression (`module: "production"`, `has_module("retail")`, `.module == "payroll"`,
//!   `const RETAIL_MODULES: &[&str] = &["retail", …]`), a `match` over a module
//!   (`match module { "retail" => … }`) or a section of the accounting policy
//!   (`policy.extra.get("statements")`);
//! * in the core, the platform, the server and the channels, also anywhere else, unless the word
//!   belongs to an allowed owner (the engine namespace `closing`, a core section) or is a path
//!   segment (`.join("demo")`).
//!
//! In a module, a foreign module code that names no module (a demo key `"fop"`) is just a word.
//!
//! Key: file, count of places; each place in the report gives its kind.

use std::collections::{BTreeMap, BTreeSet};

use crate::lexer::{Tok, Token};
use crate::ratchet::{Findings, count};
use crate::workspace::{
    Input, Ownership, is_channel_crate, is_core_scanned, is_module_crate, is_shared_leaf,
};

/// The environment variable that lets `--write-allowlists` add a key or raise a count (its value
/// says why); otherwise the rewrite only lowers the list.
pub const GROWTH_ENV: &str = "COUPLING_ALLOW_GROWTH";

/// Modules whose codes every module may use.
pub const CORE_MODULES: &[&str] = &["engine", "print", "regforms"];

/// Menu sections that stay in the core (`engine::sections::Section`): their codes are words of the
/// engine. «Виробництво» (`production`) and «Роздріб» (`retail`) are not here, because the modules
/// register them.
pub const CORE_SECTIONS: &[&str] = &[
    "main",
    "sales",
    "purchases",
    "inventory",
    "cash",
    "assets",
    "hr",
    "payroll",
    "vat",
    "reporting",
    "closing",
    "catalogs",
    "admin",
];

/// Concepts the core owns in its own module, although a `mod-*` module has the same code. `demo` is
/// the demo layer of the core (`engine::demo`: the parts of the templates, the volume layer, the
/// point `DemoMethods`, `system.reset {seedDemo}` and the field `demo` of its response). The word
/// belongs to the core; a module context (`module: "demo"`) still counts.
pub const CORE_CONCEPTS: &[&str] = &["demo"];

/// The application crates (layer L5): they declare no codes of their own for others to use.
const APP_CRATES: &[&str] = &["mod-demo", "mod-migration"];

/// The crates the check scans: the modules, the core, the platform, the server, the channels,
/// the shared leaves.
pub fn is_coupling_scanned(name: &str) -> bool {
    is_core_scanned(name)
        || name == "server"
        || name == "channel"
        || is_channel_crate(name)
        || is_shared_leaf(name)
}

/// The scanned crates outside the modules: they may name no module at all.
fn is_strict(name: &str) -> bool {
    !is_module_crate(name)
}

/// What a reference names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// A code the module owns.
    Code,
    /// The module code.
    Module,
    /// The crate of the module.
    Crate,
    /// A `<namespace>.` prefix of the module's codes.
    Prefix,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Code => "code",
            Kind::Module => "module",
            Kind::Crate => "crate",
            Kind::Prefix => "prefix",
        }
    }
}

/// One place naming a foreign module or its code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForeignRef {
    pub krate: String,
    pub path: String,
    pub line: u32,
    pub kind: Kind,
    /// The literal, or the crate path (`mod_trade`).
    pub code: String,
    /// The owning modules, `|`-joined when several.
    pub owner: String,
}

/// The modules a crate may name.
fn allowed_of<'a>(krate: &str, ownership: &'a Ownership) -> Vec<&'a str> {
    let mut allowed: Vec<&str> = ownership.module_of(krate).into_iter().collect();
    if is_core_scanned(krate) && !is_module_crate(krate) {
        allowed.push("engine");
    } else {
        allowed.extend(CORE_MODULES);
    }
    allowed
}

/// Who owns which word: the codes of `ownership.json`, the namespaces of the RPC methods, the
/// codes the modules declare (`code: "…"`, also `@…`), the core sections.
struct Words<'a> {
    owners: BTreeMap<String, BTreeSet<String>>,
    /// Module code → crate, for the `mod-*` modules.
    modules: BTreeMap<&'a str, &'a str>,
    /// `mod_trade` / `mod-trade` → `trade`.
    crates: BTreeMap<String, &'a str>,
    /// The namespace of dotted codes → their owners (`vat` of `vat.declaration.get`, `hr` of
    /// `hr.tck`): the kind `prefix`.
    spaces: BTreeMap<String, BTreeSet<String>>,
    /// The codes of the core and platform modules (`engine`, `print`, `regforms`): they are words
    /// of the platform, not of a module (the check `deps` covers the layers).
    platform: BTreeSet<&'a str>,
}

impl<'a> Words<'a> {
    fn new(input: &Input, ownership: &'a Ownership) -> Words<'a> {
        let mut owners = ownership.owners.clone();
        let mut spaces: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (code, set) in &ownership.owners {
            // `profitTax.declaration.get` → the namespace `profitTax`
            if let Some((ns, _)) = code.split_once('.')
                && !ns.is_empty()
            {
                spaces
                    .entry(ns.to_string())
                    .or_default()
                    .extend(set.iter().cloned());
            }
        }
        for (ns, set) in &spaces {
            owners
                .entry(ns.clone())
                .or_default()
                .extend(set.iter().cloned());
        }
        for c in CORE_CONCEPTS {
            if let Some(set) = spaces.get_mut(*c) {
                set.insert("engine".to_string());
            }
        }
        let mut add = |word: String, owner: &str| {
            owners.entry(word).or_default().insert(owner.to_string());
        };
        for s in CORE_SECTIONS.iter().chain(CORE_CONCEPTS) {
            add((*s).to_string(), "engine");
        }
        for (code, krate) in &ownership.module_crate {
            if APP_CRATES.contains(&krate.as_str()) {
                continue;
            }
            for u in input.units(krate) {
                for d in declared_codes(&u.code) {
                    add(format!("@{d}"), code);
                    add(d.to_string(), code);
                }
            }
        }
        let mut modules = BTreeMap::new();
        let mut crates = BTreeMap::new();
        let mut platform = BTreeSet::new();
        for (code, krate) in &ownership.module_crate {
            if is_module_crate(krate) {
                modules.insert(code.as_str(), krate.as_str());
                crates.insert(krate.clone(), code.as_str());
                crates.insert(krate.replace('-', "_"), code.as_str());
            } else {
                platform.insert(code.as_str());
            }
        }
        Words {
            owners,
            modules,
            crates,
            spaces,
            platform,
        }
    }

    /// The foreign owners of the namespace a literal starts with (`"vat.erpn"` → `vat`), when
    /// the literal is `<namespace>.` or longer and no owner of the namespace is allowed.
    fn foreign_space(&self, text: &str, allowed: &[&str]) -> Option<&BTreeSet<String>> {
        let (ns, rest) = text.split_once('.')?;
        let segment = |s: &str| s.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_');
        let mut segments = rest.split('.').peekable();
        while let Some(s) = segments.next() {
            // `"statements."`: only the last segment may be empty
            if !segment(s) || (s.is_empty() && segments.peek().is_some()) {
                return None;
            }
        }
        let owners = self.spaces.get(ns)?;
        (!owners.iter().any(|o| allowed.contains(&o.as_str()))).then_some(owners)
    }

    fn allowed_word(&self, word: &str, allowed: &[&str]) -> bool {
        self.owners
            .get(word)
            .is_some_and(|o| o.iter().any(|o| allowed.contains(&o.as_str())))
    }
}

/// The codes a file declares: a literal after the field `code:` (`code: "employedOn"`) that is
/// an identifier (`retail.stock_matches_ledger`), not a number or a text.
fn declared_codes(toks: &[Token]) -> impl Iterator<Item = &str> {
    // `code` `:` `"…"`, the `:` single (not the path `code::`, not `x::code:`)
    toks.windows(3).enumerate().filter_map(|(k, w)| {
        let [field, colon, lit] = w else { return None };
        let Tok::Str(s) = &lit.tok else { return None };
        let single = k == 0 || !toks[k - 1].is_punct(':');
        let is_field = field.is_ident("code") && colon.is_punct(':') && single;
        // A code of a module is `<space>.<name>` (epoch 8: `hr.tck`): segments joined by `.`.
        let ident = s.len() >= 3
            && s.starts_with(|ch: char| ch.is_ascii_lowercase())
            && s.split('.').all(|seg| {
                !seg.is_empty()
                    && seg
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
            });
        (is_field && ident).then_some(s.as_str())
    })
}

/// The marker that declares a foreign code at its owner (an exception is a declaration in place,
/// not a line of the list): `// core-code: <why>` on the line or in the comment lines right above
/// it. It is for a code in a module's namespace that the core owns by contract (the source of the
/// costing's stock movements, stored in every database, so renaming it would change the format).
pub const CORE_CODE: &str = "// core-code:";

/// Whether the reference on `line` of `text` is declared [`CORE_CODE`] with a reason.
fn declared(text: &str, line: u32) -> bool {
    crate::checks::silent_fallbacks::marked(text, line, |l| {
        l.split_once(CORE_CODE)
            .is_some_and(|(_, why)| !why.trim().is_empty())
    })
}

/// Every foreign reference of the scanned crates, in crate and file order.
pub fn foreign_refs(input: &Input) -> Result<Vec<ForeignRef>, String> {
    let ownership = input.ownership.as_ref().map_err(Clone::clone)?;
    let words = Words::new(input, ownership);
    let mut out = Vec::new();
    for (krate, units) in input.sources.iter().filter(|(k, _)| is_coupling_scanned(k)) {
        let allowed = allowed_of(krate, ownership);
        let strict = is_strict(krate);
        for u in units {
            let mut push = |line: u32, kind: Kind, code: &str, owner: String| {
                if declared(&u.text, line) {
                    return;
                }
                out.push(ForeignRef {
                    krate: krate.clone(),
                    path: u.path.clone(),
                    line,
                    kind,
                    code: code.to_string(),
                    owner,
                });
            };
            for (i, t) in u.code.iter().enumerate() {
                match &t.tok {
                    Tok::Str(text) => {
                        if let Some(&module) = words.crates.get(text.as_str()) {
                            if !allowed.contains(&module) {
                                push(t.line, Kind::Crate, text, module.to_string());
                            }
                            continue;
                        }
                        if words.platform.contains(text.as_str()) {
                            continue;
                        }
                        if words.modules.contains_key(text.as_str()) {
                            if allowed.contains(&text.as_str()) {
                                continue;
                            }
                            let counts = names_a_module(&u.code, i)
                                || (strict
                                    && !words.allowed_word(text, &allowed)
                                    && !is_path_segment(&u.code, i)
                                    && !is_section_help(&u.code, i));
                            if counts {
                                push(t.line, Kind::Module, text, text.clone());
                            }
                            continue;
                        }
                        let Some(owners) = words.owners.get(text.as_str()) else {
                            if let Some(owners) = words.foreign_space(text, &allowed)
                                && !is_section_processor(&u.code, i)
                            {
                                push(
                                    t.line,
                                    Kind::Prefix,
                                    text,
                                    owners.iter().cloned().collect::<Vec<_>>().join("|"),
                                );
                            }
                            continue;
                        };
                        if owners.iter().any(|o| allowed.contains(&o.as_str())) {
                            continue;
                        }
                        push(
                            t.line,
                            Kind::Code,
                            text,
                            owners.iter().cloned().collect::<Vec<_>>().join("|"),
                        );
                    }
                    Tok::Ident(word) => {
                        let Some(&module) = words.crates.get(word.as_str()) else {
                            continue;
                        };
                        if allowed.contains(&module) || !next_is_path(&u.code, i) {
                            continue;
                        }
                        push(t.line, Kind::Crate, word, module.to_string());
                    }
                    Tok::Punct(_) | Tok::Num(_) | Tok::Other => {}
                }
            }
        }
    }
    Ok(out)
}

/// `toks[i]` is followed by `::`.
fn next_is_path(toks: &[Token], i: usize) -> bool {
    toks.get(i + 1).is_some_and(|t| t.is_punct(':'))
        && toks.get(i + 2).is_some_and(|t| t.is_punct(':'))
}

/// The literal at `toks[i]` is the argument of `.join("…")`: a segment of a file path.
fn is_path_segment(toks: &[Token], i: usize) -> bool {
    i >= 2
        && toks[i - 1].is_punct('(')
        && toks[i - 2].is_ident("join")
        && toks.get(i + 1).is_some_and(|t| t.is_punct(')'))
}

/// Whether the literal at `toks[i]` is the help page of a section of the menu: the fifth argument
/// of `SectionMeta::new(code, label, icon, order, help, accent)`, the `id` of a page of the product
/// help (`ce/engine/docs/help/*.md`). It names the page, not a module (the page `statements` of the
/// section «Звітність» lists the module `closing` in its front matter).
fn is_section_help(toks: &[Token], i: usize) -> bool {
    let mut depth = 0usize;
    let mut commas = 0usize;
    let mut j = i;
    while j > 0 && i - j < WALK {
        j -= 1;
        match &toks[j].tok {
            Tok::Punct(')' | ']' | '}') => depth += 1,
            Tok::Punct('(' | '[' | '{') if depth > 0 => depth -= 1,
            Tok::Punct('(') => {
                return commas == 4
                    && j >= 4
                    && toks[j - 1].is_ident("new")
                    && toks[j - 2].is_punct(':')
                    && toks[j - 3].is_punct(':')
                    && toks[j - 4].is_ident("SectionMeta");
            }
            Tok::Punct('[' | '{' | ';') => return false,
            Tok::Punct(',') if depth == 0 => commas += 1,
            _ => {}
        }
    }
    false
}

/// Whether the literal at `toks[i]` is the code of a processor named after its core section of the
/// menu: the first argument of `ProcessorMeta::new("<section>.<name>", …)` with a section of
/// [`CORE_SECTIONS`] (`"cash.rates"`: the rates of the core in «Гроші»), or of the permission on
/// it, `Perm::processor("<section>.<name>", …)` (the brick `base` of the core).
fn is_section_processor(toks: &[Token], i: usize) -> bool {
    let Tok::Str(text) = &toks[i].tok else {
        return false;
    };
    let in_section = text
        .split_once('.')
        .is_some_and(|(ns, _)| CORE_SECTIONS.contains(&ns));
    in_section
        && i >= 5
        && toks[i - 1].is_punct('(')
        && toks[i - 3].is_punct(':')
        && toks[i - 4].is_punct(':')
        && ((toks[i - 2].is_ident("new") && toks[i - 5].is_ident("ProcessorMeta"))
            || (toks[i - 2].is_ident("processor") && toks[i - 5].is_ident("Perm")))
}

/// Whether an identifier marks a module context: it contains `module` (`module`, `has_module`,
/// `RETAIL_MODULES`), or it names the sections of the accounting policy (`extra`, `policy`), which
/// the modules own by their codes (`owns_policy_section`).
fn marks_a_module(word: &str) -> bool {
    let w = word.to_ascii_lowercase();
    w.contains("module") || w == "extra" || w.contains("policy")
}

/// Whether the literal at `toks[i]` (a module code) is where a module is named. Walking back
/// through its expression, it looks for an identifier that [`marks_a_module`] in the same argument,
/// field or element (a `,` at the same level ends the search on that level), or one that names the
/// call, list or binding holding it (`has_module(…)`, `const MODULES: … = [(…), …]`), or the
/// scrutinee of the `match` whose arm holds it (`match module { "fop" if … => … }`). The walk stops
/// at the `;` of the statement and at a block or struct `{`.
fn names_a_module(toks: &[Token], i: usize) -> bool {
    if is_arm_pattern(toks, i)
        && enclosing_brace(toks, i).is_some_and(|b| is_match_over_module(toks, b))
    {
        return true;
    }
    let mut depth = 0usize;
    let mut cut = false;
    let mut j = i;
    while j > 0 && i - j < WALK {
        j -= 1;
        let t = &toks[j];
        match &t.tok {
            // A block before the expression (`for … { … }`): the statement starts after it.
            Tok::Punct('}') if depth == 0 => return false,
            Tok::Punct(')' | ']' | '}') => depth += 1,
            Tok::Punct('(' | '[') => {
                if depth == 0 {
                    // The call or list that holds the literal opens here, so its name counts again.
                    cut = false;
                } else {
                    depth -= 1;
                }
            }
            Tok::Punct('{') => {
                if depth == 0 {
                    return false;
                }
                depth -= 1;
            }
            Tok::Punct(',') if depth == 0 => cut = true,
            Tok::Punct(';') if depth == 0 => return false,
            Tok::Ident(w) if depth == 0 && !cut && marks_a_module(w) => return true,
            _ => {}
        }
    }
    false
}

/// How far back [`names_a_module`] looks, in tokens: a statement, a table of a few dozen rows.
const WALK: usize = 400;

/// The literal at `toks[i]` is a pattern of a `match` arm: `"x" =>`, `"x" if …`, `"x" | …`.
fn is_arm_pattern(toks: &[Token], i: usize) -> bool {
    let next = toks.get(i + 1);
    let fat_arrow =
        next.is_some_and(|t| t.is_punct('=')) && toks.get(i + 2).is_some_and(|t| t.is_punct('>'));
    fat_arrow
        || next.is_some_and(|t| t.is_ident("if"))
        || (next.is_some_and(|t| t.is_punct('|'))
            && !toks.get(i + 2).is_some_and(|t| t.is_punct('|')))
}

/// The `{` that encloses `toks[i]` (balanced groups between them skipped).
fn enclosing_brace(toks: &[Token], i: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut j = i;
    while j > 0 && i - j < WALK * 4 {
        j -= 1;
        match &toks[j].tok {
            Tok::Punct(')' | ']' | '}') => depth += 1,
            Tok::Punct('(' | '[') if depth > 0 => depth -= 1,
            Tok::Punct('(' | '[') => return None,
            Tok::Punct('{') if depth == 0 => return Some(j),
            Tok::Punct('{') => depth -= 1,
            _ => {}
        }
    }
    None
}

/// Whether `toks[open]` is the `{` of a `match <scrutinee> {` whose scrutinee [`marks_a_module`].
fn is_match_over_module(toks: &[Token], open: usize) -> bool {
    let mut j = open;
    let mut seen_module = false;
    while j > 0 && open - j < 12 {
        j -= 1;
        let t = &toks[j];
        if t.is_ident("match") {
            return seen_module;
        }
        if t.is_punct(';') || t.is_punct('{') || t.is_punct('}') {
            return false;
        }
        if let Some(w) = t.ident() {
            seen_module |= w.to_ascii_lowercase().contains("module");
        }
    }
    false
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    for r in foreign_refs(input)? {
        count(
            &mut out,
            r.path.clone(),
            format!(
                "{}:{} {} \"{}\" → {}",
                r.path,
                r.line,
                r.kind.as_str(),
                r.code,
                r.owner
            ),
        );
    }
    Ok(out)
}

/// Per crate: the number of foreign references by target module, by code and by kind.
pub struct Summary {
    pub by_target: BTreeMap<String, BTreeMap<String, u64>>,
    pub by_code: BTreeMap<String, BTreeMap<String, u64>>,
    pub by_kind: BTreeMap<String, BTreeMap<Kind, u64>>,
}

pub fn summary(refs: &[ForeignRef]) -> Summary {
    let mut by_target: BTreeMap<String, BTreeMap<String, u64>> = BTreeMap::new();
    let mut by_code: BTreeMap<String, BTreeMap<String, u64>> = BTreeMap::new();
    let mut by_kind: BTreeMap<String, BTreeMap<Kind, u64>> = BTreeMap::new();
    for r in refs {
        *by_target
            .entry(r.krate.clone())
            .or_default()
            .entry(r.owner.clone())
            .or_default() += 1;
        *by_code
            .entry(r.krate.clone())
            .or_default()
            .entry(format!("{} ({})", r.code, r.owner))
            .or_default() += 1;
        *by_kind
            .entry(r.krate.clone())
            .or_default()
            .entry(r.kind)
            .or_default() += 1;
    }
    Summary {
        by_target,
        by_code,
        by_kind,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fake::{input, krate};
    use crate::workspace::Ownership;

    const OWNERSHIP: &str = r#"{
        "modules": [
            {"code": "engine", "crate": "engine"},
            {"code": "print", "crate": "print"},
            {"code": "regforms", "crate": "regforms"},
            {"code": "trade", "crate": "mod-trade"},
            {"code": "vat", "crate": "mod-vat"},
            {"code": "retail", "crate": "mod-retail"},
            {"code": "payroll", "crate": "mod-payroll"},
            {"code": "closing", "crate": "mod-closing"},
            {"code": "fop", "crate": "mod-fop"},
            {"code": "demo", "crate": "mod-demo"}
        ],
        "document": {"sale": "trade", "tax_invoice": "vat"},
        "catalog": {"item": "engine"},
        "coreItem": {"vat": "engine"},
        "register": {"settlements": "engine"},
        "report": {"settlements": "trade"},
        "printForm": {"generic_report": "print"},
        "rpc": {"vat.declaration.get": "vat", "doc.post": "engine", "closing.month.close": "engine",
                "profitTax.declaration.get": "closing", "demo.seed": "demo",
                "print.document": "print"}
    }"#;

    fn refs(crates: &[&str], files: &[(&str, &str, &str)]) -> Vec<String> {
        let mut input = input(crates.iter().map(|c| krate(c)).collect(), files);
        input.ownership = Ownership::parse(OWNERSHIP);
        foreign_refs(&input)
            .unwrap()
            .iter()
            .map(|r| {
                let file = r.path.rsplit('/').next().unwrap_or_default();
                format!(
                    "{} {} {file}:{} {}→{}",
                    r.krate,
                    r.kind.as_str(),
                    r.line,
                    r.code,
                    r.owner
                )
            })
            .collect()
    }

    #[test]
    fn literals_naming_codes_of_other_modules_are_counted() {
        let seen = refs(
            &["mod-trade", "mod-vat", "engine"],
            &[
                (
                    "mod-trade",
                    "sale.rs",
                    "const A: &str = \"sale\"; const B: &str = \"tax_invoice\";\n\
                     fn f() { call(\"vat.declaration.get\"); call(\"doc.post\"); \"item\"; \
                     \"settlements\"; \"generic_report\"; \"tax_invoice_x\"; }\n\
                     #[cfg(test)] mod tests { const T: &str = \"tax_invoice\"; }\n",
                ),
                ("mod-vat", "inv.rs", "const A: &str = \"tax_invoice\";"),
                (
                    "engine",
                    "sections.rs",
                    "const P: &[&str] = &[\"sale\", \"item\", \"generic_report\"];",
                ),
            ],
        );
        assert_eq!(
            seen,
            vec![
                "engine code sections.rs:1 sale→trade",
                "engine code sections.rs:1 generic_report→print",
                "mod-trade code sale.rs:1 tax_invoice→vat",
                "mod-trade code sale.rs:2 vat.declaration.get→vat",
            ]
        );
    }

    #[test]
    fn namespaces_and_declared_codes_belong_to_their_module() {
        let seen = refs(
            &[
                "engine",
                "mod-retail",
                "mod-payroll",
                "mod-trade",
                "mod-closing",
            ],
            &[
                (
                    "engine",
                    "generate.rs",
                    "fn label(ns: &str) -> &str { match ns { \"closing\" => \"a\", \
                     \"profitTax\" => \"b\", \"print\" => \"c\", _ => \"\" } }",
                ),
                (
                    "mod-retail",
                    "rules.rs",
                    "const RULE: MirrorRule = MirrorRule { code: \"retail.stock_matches_ledger\" };\n\
                     const N: Row = Row { code: \"4\" };",
                ),
                (
                    "mod-payroll",
                    "choice.rs",
                    "const P: Predicate = Predicate { code: \"employedOn\" };",
                ),
                (
                    "mod-trade",
                    "registers.rs",
                    "fn r(app: &mut AppBuilder) { app.legal_path(\"retail.stock_matches_ledger\", &[X]); \
                     choice(ChoiceParam::field(\"@employedOn\", \"date\")); row(\"4\"); }",
                ),
                (
                    "mod-closing",
                    "lib.rs",
                    "fn m() -> Manifest { Manifest::new(\"closing\", \"x\").owns_rpc_prefix(\"profitTax\") }",
                ),
            ],
        );
        assert_eq!(
            seen,
            vec![
                "engine code generate.rs:1 profitTax→closing",
                "mod-trade code registers.rs:1 retail.stock_matches_ledger→retail",
                "mod-trade code registers.rs:1 @employedOn→payroll",
            ]
        );
    }

    #[test]
    fn the_core_and_the_server_name_no_module() {
        let seen = refs(
            &["engine", "server", "channel-mcp", "print"],
            &[
                (
                    "engine",
                    "sections.rs",
                    "const fn code(s: Section) -> &'static str { match s { \
                     Section::Inventory => \"inventory\", Section::Retail => \"retail\", \
                     Section::Payroll => \"payroll\", Section::Closing => \"closing\" } }",
                ),
                (
                    "engine",
                    "applicability.rs",
                    "fn na(module: &str, fop: bool) -> Option<&str> { match module { \
                     \"fop\" if !fop => Some(\"ФОП\"), \"payroll\" => Some(\"x\"), \
                     \"closing\" if fop => Some(\"y\"), \"vat\" => None, _ => None } }",
                ),
                (
                    "engine",
                    "menu.rs",
                    "fn s() -> Vec<SectionMeta> { vec![SectionMeta::new(Section::Reporting.code(), \
                     \"Звітність\", \"assessment\", 120, \"retail\", Area::Reporting), \
                     SectionMeta::new(\"x\", \"retail\", \"i\", 1, \"h\", A::B), \
                     other(\"a\", \"b\", \"c\", 1, \"fop\")] }",
                ),
                (
                    "engine",
                    "reset.rs",
                    "fn r(out: &mut Value) { out[\"demo\"] = summary; m(module: \"demo\"); }",
                ),
                (
                    "engine",
                    "words.rs",
                    "fn w(t: &mut Totals) { t.put(\"closing\", 1); notify(\"closing\"); \
                     let x = tax(\"vat\"); r.area(\"closing\"); \"print\"; \"regforms\"; }",
                ),
                (
                    "server",
                    "api.rs",
                    "const MODULE_SUMMARIES: &[(&str, &str)] = &[(\"engine\", \"a\"), \
                     (\"trade\", \"b\"), (\n\"closing\",\n\"c\",\n)];\n\
                     fn f(dir: &Path) { for (m, s) in MODULE_SUMMARIES { add(m, s); } \
                     catalog.concept(\"closing\", \"d\"); let p = dir.join(\"demo\"); \
                     app.call(\"demo.seed\"); }",
                ),
                (
                    "server",
                    "other.rs",
                    "fn g() { let _ = mod_trade::TradeModule; let k = \"mod-vat\"; }",
                ),
                ("channel-mcp", "tools.rs", "fn t() { call(\"fop\"); }"),
                (
                    "print",
                    "generic.rs",
                    "fn t(d: &Doc) { d.totals.get(\"vat\"); }",
                ),
            ],
        );
        assert_eq!(
            seen,
            vec![
                "channel-mcp module tools.rs:1 fop→fop",
                "engine module sections.rs:1 retail→retail",
                "engine module applicability.rs:1 fop→fop",
                "engine module applicability.rs:1 payroll→payroll",
                "engine module applicability.rs:1 closing→closing",
                "engine module applicability.rs:1 vat→vat",
                "engine module menu.rs:1 retail→retail",
                "engine module menu.rs:1 fop→fop",
                "engine module reset.rs:1 demo→demo",
                "server module api.rs:1 trade→trade",
                "server module api.rs:2 closing→closing",
                "server code api.rs:5 demo.seed→demo",
                "server crate other.rs:1 mod_trade→trade",
                "server crate other.rs:1 mod-vat→vat",
            ]
        );
    }

    #[test]
    fn a_module_names_another_module_only_where_it_means_one() {
        let seen = refs(
            &["mod-closing", "mod-cash", "mod-demo"],
            &[
                (
                    "mod-closing",
                    "overhead.rs",
                    "const RETAIL_MODULE: &str = \"retail\";\n\
                     fn f(app: &App, p: &Policy) -> bool { \
                     app.has_module(\"retail\") || p.extra.get(\"payroll\").is_some() }",
                ),
                (
                    "mod-cash",
                    "demo.rs",
                    "fn d(demo: &mut Demo) { customer_payment(demo, \"fop\", 6); \
                     t.put(\"closing\", 1); section(\"payroll\"); }",
                ),
                (
                    "mod-demo",
                    "templates.rs",
                    "const FOP_MODULES: &[&str] = &[\"trade\", \"fop\"];\n\
                     fn t() { party(demo, \"fop\", \"ФОП Петренко\"); }",
                ),
            ],
        );
        assert_eq!(
            seen,
            vec![
                "mod-closing module overhead.rs:1 retail→retail",
                "mod-closing module overhead.rs:2 retail→retail",
                "mod-closing module overhead.rs:2 payroll→payroll",
                "mod-demo module templates.rs:1 trade→trade",
                "mod-demo module templates.rs:1 fop→fop",
            ]
        );
    }

    #[test]
    fn a_core_code_declared_at_its_place_is_not_counted() {
        let seen = refs(
            &["engine", "mod-vat"],
            &[(
                "engine",
                "stock.rs",
                "// core-code: the source of the movements, stored in every base\n\
                 pub const A: &str = \"vat.erpn\";\n\
                 pub const B: &str = \"vat.erpn\"; // core-code:\n\
                 pub const C: &str = \"vat.erpn\";\n",
            )],
        );
        assert_eq!(seen.len(), 2, "{seen:?}");
    }

    #[test]
    fn prefixes_of_foreign_namespaces_are_counted() {
        let seen = refs(
            &["engine", "mod-trade", "mod-closing"],
            &[
                (
                    "engine",
                    "audit_kinds.rs",
                    "const K: &[(&str, &str)] = &[(\"closing.\", \"a\"), (\"vat.erpn\", \"b\"),\n\
                     (\"profitTax.\", \"c\"), (\"doc.\", \"d\"), (\"vat.declaration.get\", \"e\"),\n\
                     (\"vat\", \"f\"), (\"vatx.\", \"g\"), (\".vat\", \"h\"), (\"vat.a@b.c\", \"i\"),\n\
                     (\"vat.x: {e}\", \"j\"), (\"vat..x\", \"k\"), (\"demo.people\", \"l\")];\n\
                     #[cfg(test)] mod tests { const T: &str = \"vat.erpn\"; }\n",
                ),
                (
                    "mod-trade",
                    "sale.rs",
                    "fn f(m: &str) -> bool { m.starts_with(\"vat.\") || m.starts_with(\"print.\") \
                     || m.starts_with(\"closing.month\") }",
                ),
                (
                    "mod-closing",
                    "lib.rs",
                    "fn f(m: &str) -> bool { m.starts_with(\"profitTax.\") }",
                ),
                (
                    "engine",
                    "sections.rs",
                    "fn p() -> Vec<ProcessorMeta> { vec![ProcessorMeta::new(\"vat.rates\", \"a\"), \
                     ProcessorMeta::new(\"profitTax.rates\", \"b\"), other(\"vat.x\")] }",
                ),
                (
                    "engine",
                    "access.rs",
                    "const B: &[Part] = &[Part::Perm(Perm::processor(\"vat.rates\", View)), \
                     Part::Perm(Perm::processor(\"profitTax.rates\", View))];",
                ),
            ],
        );
        assert_eq!(
            seen,
            vec![
                "engine prefix audit_kinds.rs:1 vat.erpn→vat",
                "engine prefix audit_kinds.rs:2 profitTax.→closing",
                "engine code audit_kinds.rs:2 vat.declaration.get→vat",
                "engine prefix sections.rs:1 profitTax.rates→closing",
                "engine prefix sections.rs:1 vat.x→vat",
                "engine prefix access.rs:1 profitTax.rates→closing",
                "mod-trade prefix sale.rs:1 vat.→vat",
            ]
        );
    }

    #[test]
    fn the_key_is_the_file_and_the_place_says_the_kind() {
        let mut input = input(
            vec![krate("engine"), krate("mod-cash")],
            &[
                ("engine", "a.rs", "fn f() { \"sale\"; \"sale\"; }"),
                (
                    "engine",
                    "b.rs",
                    "fn f(module: &str) { module == \"retail\"; \"sale\"; }",
                ),
            ],
        );
        input.ownership = Ownership::parse(OWNERSHIP);
        let found = run(&input).unwrap();
        assert_eq!(
            found.keys().collect::<Vec<_>>(),
            vec![
                "engine/crates/engine/src/a.rs",
                "engine/crates/engine/src/b.rs"
            ]
        );
        assert_eq!(found["engine/crates/engine/src/a.rs"].count, Some(2));
        assert_eq!(
            found["engine/crates/engine/src/b.rs"].at,
            vec![
                "engine/crates/engine/src/b.rs:1 module \"retail\" → retail",
                "engine/crates/engine/src/b.rs:1 code \"sale\" → trade",
            ]
        );
        let s = summary(&foreign_refs(&input).unwrap());
        assert_eq!(s.by_kind["engine"][&Kind::Code], 3);
        assert_eq!(s.by_target["engine"]["retail"], 1);
    }

    #[test]
    fn the_scanned_crates() {
        for c in [
            "mod-a",
            "engine",
            "print",
            "regforms",
            "report-builder",
            "server",
            "channel",
            "channel-mcp",
            "mcp-protocol",
        ] {
            assert!(is_coupling_scanned(c), "{c}");
        }
        for c in ["kernel", "store", "golden-tests", "xtask"] {
            assert!(!is_coupling_scanned(c), "{c}");
        }
    }

    #[test]
    fn missing_ownership_is_an_error() {
        let input = input(vec![krate("mod-trade")], &[]);
        assert!(run(&input).is_err());
    }
}
