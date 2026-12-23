//! `cargo xtask metrics`: the numbers behind the checks, for the report of every change, and the
//! modularity gauges. The checks ratchet these numbers; this command only prints them.

use std::collections::BTreeMap;

use std::collections::BTreeSet;
use std::path::Path;

use crate::checks::{
    area_refs, coupling, deps, diia_regime, doc_readctx_hooks, engine_root, foreign_sql,
    law_literals, layers, layout, module_api, module_surface, ports, raw_sql, sqlite_dialect,
};
use crate::lexer::{self, Tok, Token};
use crate::ratchet::Findings;
use crate::workspace::{self, Input, Unit, is_module_crate};

/// `a 3, b 2, …` of the largest values.
fn top(map: &BTreeMap<String, u64>, n: usize) -> String {
    let mut v: Vec<(&String, &u64)> = map.iter().collect();
    v.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    let mut parts: Vec<String> = v.iter().take(n).map(|(k, c)| format!("{k} {c}")).collect();
    if v.len() > n {
        parts.push("…".into());
    }
    parts.join(", ")
}

fn total(f: &Findings) -> u64 {
    f.values().map(|x| x.count.unwrap_or(1)).sum()
}

/// The crate of a finding key that contains a path `crates/<crate>/…`.
fn crate_of(key: &str) -> String {
    key.split_whitespace()
        .find_map(crate::workspace::in_crates)
        .and_then(|p| p.split('/').next().map(str::to_string))
        .unwrap_or_else(|| "?".to_string())
}

pub fn print(input: &Input, codes: bool) -> Result<(), String> {
    let refs = coupling::foreign_refs(input)?;
    let s = coupling::summary(&refs);
    let ownership = input.ownership.as_ref().map_err(Clone::clone)?;
    let sum = |krate: &str| {
        s.by_target
            .get(krate)
            .map_or(0, |m| m.values().sum::<u64>())
    };

    let kinds = |krate: &str| {
        let empty = BTreeMap::new();
        let m = s.by_kind.get(krate).unwrap_or(&empty);
        [
            coupling::Kind::Code,
            coupling::Kind::Module,
            coupling::Kind::Crate,
            coupling::Kind::Prefix,
        ]
        .map(|k| m.get(&k).copied().unwrap_or(0))
    };

    println!("Coupling — places naming another module or its codes (architecture.md §1.0)");
    println!(
        "{:<16} {:<11} {:>7} {:>5} {:>6} {:>5} {:>6}  top targets",
        "crate", "module", "foreign", "code", "module", "crate", "prefix"
    );
    let mut all = 0;
    for c in input.module_crates() {
        let n = sum(&c.name);
        all += n;
        let [code, module, krate, prefix] = kinds(&c.name);
        let empty = BTreeMap::new();
        println!(
            "{:<16} {:<11} {:>7} {:>5} {:>6} {:>5} {:>6}  {}",
            c.name,
            ownership.module_of(&c.name).unwrap_or("-"),
            n,
            code,
            module,
            krate,
            prefix,
            top(s.by_target.get(&c.name).unwrap_or(&empty), 4)
        );
    }
    println!("{:<16} {:<11} {:>7}", "all mod-*", "", all);
    println!("\nCore, platform, server and channels naming modules (target 0)");
    let mut outside = 0;
    for c in input
        .crates
        .iter()
        .filter(|c| !is_module_crate(&c.name) && coupling::is_coupling_scanned(&c.name))
    {
        let n = sum(&c.name);
        outside += n;
        let [code, module, krate, prefix] = kinds(&c.name);
        let empty = BTreeMap::new();
        println!(
            "{:<16} {:<11} {:>7} {:>5} {:>6} {:>5} {:>6}  {}",
            c.name,
            ownership.module_of(&c.name).unwrap_or("-"),
            n,
            code,
            module,
            krate,
            prefix,
            top(s.by_target.get(&c.name).unwrap_or(&empty), 5)
        );
    }
    println!("{:<16} {:<11} {:>7}", "all outside", "", outside);

    println!("\nBoundaries");
    let edges = deps::run(input)?;
    let mut by_kind: BTreeMap<String, u64> = BTreeMap::new();
    let mut mod_edges = 0;
    for key in edges.keys() {
        let parts: Vec<&str> = key.split_whitespace().collect();
        if let [from, "->", to, kind] = parts.as_slice()
            && is_module_crate(from)
            && is_module_crate(to)
        {
            mod_edges += 1;
            *by_kind.entry((*kind).to_string()).or_default() += 1;
        }
    }
    println!(
        "  Cargo edges mod-* -> mod-* (target 0): {mod_edges} ({}); other layer violations: {}",
        top(&by_kind, 3),
        edges.len() - mod_edges
    );
    let sql = raw_sql::run(input)?;
    let mut sql_by_crate: BTreeMap<String, u64> = BTreeMap::new();
    let mut table_refs = 0;
    for (k, f) in &sql {
        *sql_by_crate.entry(crate_of(k)).or_default() += f.count.unwrap_or(0);
        // A location is `path:line KEYWORD table, KEYWORD table`.
        table_refs +=
            f.at.iter()
                .map(|a| a.matches(", ").count() + 1)
                .sum::<usize>();
    }
    println!(
        "  raw SQL literals on core tables: {} in {} files, {table_refs} table references ({})",
        total(&sql),
        sql.len(),
        top(&sql_by_crate, 8)
    );
    // Counts references per kind and, per crate, references of every kind.
    let mut sql_kinds: BTreeMap<String, u64> = BTreeMap::new();
    let mut foreign_by_crate: BTreeMap<String, u64> = BTreeMap::new();
    let mut foreign_files = std::collections::BTreeSet::new();
    for r in foreign_sql::foreign_refs(input)? {
        *sql_kinds.entry(r.kind.to_string()).or_default() += 1;
        *foreign_by_crate.entry(r.krate).or_default() += 1;
        foreign_files.insert(r.path);
    }
    let kind = |k: &str| sql_kinds.get(k).copied().unwrap_or(0);
    println!(
        "  raw SQL on tables of other modules (target 0): write {}, read {}; core tables outside raw-sql: write {}, read {}; in {} files ({})",
        kind("write"),
        kind("read"),
        kind("core-write"),
        kind("core-read"),
        foreign_files.len(),
        top(&foreign_by_crate, 8)
    );
    let undeclared = ports::run(input)?;
    let mut ports_by_crate: BTreeMap<String, u64> = BTreeMap::new();
    for key in undeclared.keys() {
        let krate = key.split_whitespace().next().unwrap_or("?").to_string();
        *ports_by_crate.entry(krate).or_default() += 1;
    }
    println!(
        "  ports looked up, not declared in the manifest (target 0): {} pairs ({})",
        undeclared.len(),
        top(&ports_by_crate, 8)
    );
    let root = engine_root::run(input)?;
    let lib_lines = root
        .iter()
        .find(|(k, _)| k.starts_with("lib-lines "))
        .and_then(|(_, f)| f.count)
        .unwrap_or(0);
    println!(
        "  engine root: {} files and {} folders besides platform/ and accounting/; lib.rs code lines: {lib_lines}",
        root.keys()
            .filter(|k| k.ends_with(".rs") && !k.starts_with("lib-lines"))
            .count(),
        root.keys().filter(|k| k.ends_with('/')).count(),
    );
    let lay = layers::run(input)?;
    println!(
        "  engine platform -> accounting references: {}",
        total(&lay)
    );
    let lay_out = layout::run(input)?;
    let mut by_rule: BTreeMap<String, u64> = BTreeMap::new();
    for (k, f) in &lay_out {
        let rule = k.split_whitespace().next().unwrap_or("?").to_string();
        let n = if rule.ends_with("-lines") {
            1
        } else {
            f.count.unwrap_or(0)
        };
        *by_rule.entry(rule).or_default() += n;
    }
    println!(
        "  module layout: {} (lib-lines/file-lines: files; others: misplaced impls)",
        top(&by_rule, 10)
    );
    let copies = diia_regime::run(input)?;
    println!(
        "  copies of the Diia City regime outside ctx.tax_regime (target 0): {} functions in {} files",
        total(&copies),
        copies.len()
    );
    // Per direction and kind: references, files.
    let mut areas: BTreeMap<String, (u64, std::collections::BTreeSet<String>)> = BTreeMap::new();
    for r in area_refs::area_refs(input) {
        let e = areas
            .entry(format!("{}->{} {}", r.from, r.to, r.kind.as_str()))
            .or_default();
        e.0 += 1;
        e.1.insert(r.path);
    }
    let parts: Vec<String> = areas
        .iter()
        .map(|(k, (n, files))| format!("{k} {n} in {} files", files.len()))
        .collect();
    println!(
        "  mod-payroll areas «Кадри» / «Зарплата» (deep: target 0 after H1): {}",
        if parts.is_empty() {
            "0".to_string()
        } else {
            parts.join(", ")
        }
    );

    let api = module_api::by_crate(input);
    let (builders, legacies) = api.iter().fold((0, 0), |(a, l), (_, b, c)| (a + b, l + c));
    let parts: Vec<String> = api
        .iter()
        .filter(|(_, b, l)| b + l > 0)
        .map(|(k, b, l)| format!("{k} {b}/{l}"))
        .collect();
    println!(
        "  old registration API in the modules, AppBuilder/legacy (target 0): {builders}/{legacies}: {}",
        if parts.is_empty() {
            "0".to_string()
        } else {
            parts.join(", ")
        }
    );

    let surface = module_surface::run(input)?;
    let groups = module_surface::by_group(&surface);
    let group = |g: &str| groups.get(g).copied().unwrap_or(0);
    println!(
        "  module API surface (QL7; grows only with a reason, `// surface:` at each name): {} names — \
         builder {}, handles {}, manifest {}, extension {}, module {}, points {}",
        surface.len(),
        group("builder"),
        group("handle"),
        group("manifest"),
        group("extension"),
        group("module"),
        group("point")
    );

    plan2(input, &workspace::backend_root(), codes)?;

    if codes {
        println!("\nTop foreign codes per crate");
        for (krate, m) in &s.by_code {
            println!("  {krate}: {}", top(m, 12));
        }
    }
    Ok(())
}

// ------------------------------------------------------------------------------------------------
// The modularity gauges. Each is a count over the production code (outside `#[cfg(test)]` and
// comments).
// ------------------------------------------------------------------------------------------------

/// The file with the typed keys of the core norms (the `norms!` macro).
const CORE_NORM_KEYS: &str = "engine/crates/engine/src/accounting/norms/keys.rs";
/// The built-in values of the core parameters (`BUILTIN`).
const CORE_NORM_BUILTIN: &str = "engine/crates/engine/src/accounting/norms/builtin.rs";
/// The folder of the definitions, values and upgrades of the core parameters: not a reader.
const CORE_NORMS_DIR: &str = "engine/crates/engine/src/accounting/norms/";
/// Readings of a norm by its code as a string. `<…ctx>.norm(code, date)` with two arguments counts
/// too (a `.param(name, value)` of an explanation does not).
const STRING_READS: &[&str] = &[
    "norm_str",
    "norm_version",
    "norm_month",
    "norm_series",
    "norm_versions",
];
/// A seeder of parameters by its name (`params`, `limit_params`,
/// `per_diem_abroad`, `dividend_rates`, `limitation_params`, `tax_min_terms`).
const PARAM_SEEDER_WORDS: &[&str] = &[
    "params",
    "per_diem_abroad",
    "dividend_rates",
    "tax_min_terms",
];
/// Seeders that only bring an existing database to the state of a new one. They are meant to be
/// removed: the gauge counts the ones still registered.
const UPDATE_SEEDERS: &[&str] = &[
    "engine.spec2_upgrade",
    "engine.audit_chain_v1",
    "engine.chart_names_v1",
    "engine.catalogs_v2",
    "engine.catalogs_v3",
    "engine.access_admins",
    "engine.params_v2",
    "engine.params_v3",
    "engine.params_v4",
    "engine.params_v5",
    "engine.params_v6",
    "payroll.params_hr_3494",
    "payroll.tab_numbers",
    "payroll.positions_profession",
    "payroll.params_hr_f5",
    "payroll.params_hr_military_age",
    "payroll.params_hr_leaves_2026_11",
    "payroll.kinds_spec2",
    "payroll.kinds_2026_11",
    "payroll.positions_dk003",
    "payroll.kinds_hr_2026_11",
    "payroll.kinds_idle_2026_11",
    "payroll.kinds_diia_2026_11",
    "payroll.kinds_diia_xml_2026_11",
    "payroll.kinds_wage_fund_2026_11",
    "payroll.params_2026_11_norms",
    "payroll.params_deduction_damage",
    "payroll.kinds_per_diem_2026_11",
    "payroll.kinds_trip_contract_2026_11",
    "closing.catalog_items.fx_non_operating",
    "closing.params.capital_tax",
    "closing.catalog_items.doubtful_debts",
    "fop.taxes_budget_codes_2026_11",
    "inventory.nrv_restoration_719",
    "vat.params.spec2",
];
/// The exceptions of D13: the document types without a print form (`<module> unprinted <code>`) and
/// the modules without a recipe.
const D13_EXCEPTIONS: &str = "engine/crates/server/tests/it/d13_exceptions.txt";
/// The test of the reversed module order and its list of exceptions.
const MODULE_ORDER_TEST: &str = "../qa/crates/golden-tests/tests/it/module_order.rs";
/// The places of the words the dictionary of terms forbids (golden-tests `terms::`).
const TERMS_ALLOW: &str = "engine/xtask/allow/terms.allow";
/// The metadata structures whose `module` field a module could set.
const META_DIR: &str = "engine/crates/engine/src/platform/meta/";

/// The production units of the scanned crates that `keep` accepts, with their crate.
fn units_where(input: &Input, keep: impl Fn(&str) -> bool) -> impl Iterator<Item = (&str, &Unit)> {
    input
        .sources
        .iter()
        .filter(move |(k, _)| keep(k))
        .flat_map(|(k, units)| units.iter().map(move |u| (k.as_str(), u)))
}

/// `.name(` at `toks[i]`.
fn is_method_call(toks: &[Token], i: usize, name: &str) -> bool {
    toks[i].is_punct('.')
        && toks.get(i + 1).is_some_and(|t| t.is_ident(name))
        && toks.get(i + 2).is_some_and(|t| t.is_punct('('))
}

/// `name!(` at `toks[i]`.
fn is_macro_call(toks: &[Token], i: usize, name: &str) -> bool {
    toks[i].is_ident(name)
        && toks.get(i + 1).is_some_and(|t| t.is_punct('!'))
        && toks.get(i + 2).is_some_and(|t| t.is_punct('('))
}

/// `A::b(` at `toks[i]`.
fn is_path_call(toks: &[Token], i: usize, ty: &str, f: &str) -> bool {
    toks[i].is_ident(ty)
        && toks.get(i + 1).is_some_and(|t| t.is_punct(':'))
        && toks.get(i + 2).is_some_and(|t| t.is_punct(':'))
        && toks.get(i + 3).is_some_and(|t| t.is_ident(f))
        && toks.get(i + 4).is_some_and(|t| t.is_punct('('))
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

/// The number of elements of the array `NAME: … = &[…]` (or `= […]`) declared in the tokens.
fn array_len(toks: &[Token], name: &str) -> Option<usize> {
    let at = (1..toks.len()).find(|&i| {
        toks[i].is_ident(name) && (toks[i - 1].is_ident("const") || toks[i - 1].is_ident("static"))
    })?;
    let eq = at + toks.get(at..)?.iter().position(|t| t.is_punct('='))?;
    let open = eq + toks.get(eq..)?.iter().position(|t| t.is_punct('['))?;
    Some(top_level_items(inside(toks, open)))
}

fn has_cyrillic(s: &str) -> bool {
    s.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c))
}

/// A literal shaped like SQL: `SELECT `, `FROM x`, `WHERE `, `INSERT INTO`,
/// `UPDATE x SET`, `DELETE FROM`, `ORDER BY`, `JOIN `, `json_extract`.
fn sql_shaped(s: &str) -> bool {
    const WORDS: &[&str] = &[
        "SELECT ",
        "WHERE ",
        "INSERT INTO",
        "DELETE FROM",
        "ORDER BY",
        "JOIN ",
        "json_extract",
    ];
    let from_x = s.match_indices("FROM ").any(|(at, w)| {
        s[at + w.len()..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '{' || c == '(')
    });
    WORDS.iter().any(|w| s.contains(w))
        || from_x
        || s.find("UPDATE ")
            .is_some_and(|at| s[at..].contains(" SET "))
}

/// A format string that substitutes something (`{x}`, `{}`; `{{` is a brace).
fn substitutes(s: &str) -> bool {
    s.replace("{{", "").replace("}}", "").contains('{')
}

/// `a 3, b 2, …` of a count per key, or `0`.
fn spread(map: &BTreeMap<String, u64>, n: usize) -> String {
    if map.is_empty() {
        "0".to_string()
    } else {
        top(map, n)
    }
}

/// The places of `engine/xtask/allow/terms.allow` (`<id> <file> <count>  # reason`) and their count per
/// entry of the dictionary.
fn terms_allow(text: &str) -> (u64, BTreeMap<String, u64>) {
    let mut by_term = BTreeMap::new();
    let mut total = 0;
    for line in text.lines() {
        let entry = line.split_once("  #").map_or(line, |(e, _)| e).trim();
        if entry.is_empty() || entry.starts_with('#') {
            continue;
        }
        let mut words = entry.split_whitespace();
        let (Some(id), Some(n)) = (
            words.next(),
            words.last().and_then(|n| n.parse::<u64>().ok()),
        ) else {
            continue;
        };
        bump(&mut by_term, id, n);
        total += n;
    }
    (total, by_term)
}

fn bump(map: &mut BTreeMap<String, u64>, key: &str, n: u64) {
    *map.entry(key.to_string()).or_default() += n;
}

/// Whether the string literal `pattern` names `code`, also when it is a `format!` pattern:
/// `limit_{p}_assets` matches `limit_micro_assets`. The example is deliberately not a code of the
/// build, because code renames rewrite the codes they know.
fn pattern_matches(pattern: &str, code: &str) -> bool {
    if !pattern.contains('{') {
        return pattern == code;
    }
    let mut parts = Vec::new();
    let mut rest = pattern;
    while let Some(open) = rest.find('{') {
        parts.push(&rest[..open]);
        match rest[open..].find('}') {
            Some(close) => rest = &rest[open + close + 1..],
            None => return false,
        }
    }
    parts.push(rest);
    let (Some(first), Some(last)) = (parts.first(), parts.last()) else {
        return false;
    };
    // A code pattern, as opposed to a text, has snake-case parts and a prefix of its own
    // (`category_`).
    let snake = |p: &&str| {
        p.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    };
    if first.len() < 4 || !parts.iter().all(snake) {
        return false;
    }
    if !code.starts_with(first) || !code.ends_with(last) {
        return false;
    }
    let mut at = first.len();
    for p in &parts[1..parts.len() - 1] {
        match code[at..].find(p) {
            Some(i) => at += i + p.len(),
            None => return false,
        }
    }
    at + last.len() <= code.len()
}

/// The keys of the core parameters (`NAME`, code) and the number of built-in values.
fn core_params(input: &Input) -> (Vec<(String, String)>, usize) {
    let unit = |path: &str| units_where(input, |k| k == "engine").find(|(_, u)| u.path == path);
    let mut keys = Vec::new();
    if let Some((_, u)) = unit(CORE_NORM_KEYS) {
        let t = &u.code;
        let start = (0..t.len()).find(|&i| {
            t[i].is_ident("norms")
                && t.get(i + 1).is_some_and(|x| x.is_punct('!'))
                && t.get(i + 2).is_some_and(|x| x.is_punct('{'))
        });
        if let Some(i) = start {
            let body = inside(t, i + 2);
            for j in 0..body.len() {
                let Some(name) = body[j].ident() else {
                    continue;
                };
                let typed = body.get(j + 1).is_some_and(|x| x.is_punct(':'))
                    && body
                        .get(j + 2)
                        .is_some_and(|x| x.is_ident("Norm") || x.is_ident("NormSeries"))
                    && body.get(j + 3).is_some_and(|x| x.is_punct('<'))
                    && (j == 0 || !body[j - 1].is_punct(':'));
                if !typed {
                    continue;
                }
                let code = body[j..]
                    .iter()
                    .take_while(|x| !x.is_punct(';'))
                    .find_map(|x| match &x.tok {
                        Tok::Str(s) => Some(s.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();
                keys.push((name.to_string(), code));
            }
        }
    }
    let builtins = unit(CORE_NORM_BUILTIN)
        .and_then(|(_, u)| array_len(&u.code, "BUILTIN"))
        .unwrap_or(0);
    (keys, builtins)
}

/// For each key, the crates outside the folder of the core parameters that name it: by the
/// constant, or by a literal equal to its code (or a `format!` pattern that produces it).
fn key_readers(input: &Input, keys: &[(String, String)]) -> Vec<BTreeSet<String>> {
    let mut out = vec![BTreeSet::new(); keys.len()];
    for (krate, u) in units_where(input, |_| true) {
        if u.path.starts_with(CORE_NORMS_DIR) {
            continue;
        }
        for t in &u.code {
            for (n, (name, code)) in keys.iter().enumerate() {
                let hit = match &t.tok {
                    Tok::Ident(s) => s == name,
                    Tok::Str(s) => pattern_matches(s, code),
                    _ => false,
                };
                if hit {
                    out[n].insert(krate.to_string());
                }
            }
        }
    }
    out
}

/// Every seeder, as its crate and its name (a literal, or a `const` of the same crate).
fn seeders(input: &Input) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (krate, u) in units_where(input, |_| true) {
        let t = &u.code;
        for i in 0..t.len() {
            if !(is_path_call(t, i, "Seed", "run") || is_path_call(t, i, "Seed", "revised")) {
                continue;
            }
            let args = inside(t, i + 4);
            let name = match args.first().map(|x| &x.tok) {
                Some(Tok::Str(s)) => s.clone(),
                _ => {
                    let last = args
                        .iter()
                        .take_while(|x| !x.is_punct(','))
                        .filter_map(Token::ident)
                        .last()
                        .unwrap_or("?");
                    const_str(input, krate, last).unwrap_or_else(|| format!("?{last}"))
                }
            };
            out.push((krate.to_string(), name));
        }
    }
    out
}

/// The value of `const NAME: &str = "…"` in a crate.
fn const_str(input: &Input, krate: &str, name: &str) -> Option<String> {
    units_where(input, |k| k == krate).find_map(|(_, u)| {
        let t = &u.code;
        (0..t.len()).find_map(|i| {
            if !(t[i].is_ident("const") && t.get(i + 1).is_some_and(|x| x.is_ident(name))) {
                return None;
            }
            t[i..]
                .iter()
                .take_while(|x| !x.is_punct(';'))
                .find_map(|x| match &x.tok {
                    Tok::Str(s) => Some(s.clone()),
                    _ => None,
                })
        })
    })
}

/// The trait an `impl` at `toks[i]` implements (the last segment of its path), and the index of
/// its `{`: `None` for an inherent impl.
fn impl_trait(t: &[Token], i: usize) -> Option<(&str, usize)> {
    let mut j = i + 1;
    if t.get(j)?.is_punct('<') {
        let mut depth = 0usize;
        while j < t.len() {
            match t[j].tok {
                Tok::Punct('<') => depth += 1,
                Tok::Punct('>') => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
            j += 1;
        }
        j += 1;
    }
    let mut name = None;
    let mut k = j;
    while k < t.len() && !t[k].is_punct('<') && !t[k].is_ident("for") && !t[k].is_punct('{') {
        if let Some(s) = t[k].ident() {
            name = Some(s);
        }
        k += 1;
    }
    let open = k + t
        .get(k..)?
        .iter()
        .position(|x| x.is_punct('{') || x.is_punct(';'))?;
    let has_for = t[j..open].iter().any(|x| x.is_ident("for"));
    (has_for && t[open].is_punct('{')).then_some((name?, open))
}

/// Prints the modularity gauges, after the first numbers.
fn plan2(input: &Input, root: &Path, codes: bool) -> Result<(), String> {
    println!("\nModularity plan, part 2");

    // Parameters of the core and their readers.
    let (keys, builtins) = core_params(input);
    let readers = key_readers(input, &keys);
    let mut single: BTreeMap<String, u64> = BTreeMap::new();
    let (mut shared, mut unread) = (0, 0);
    for r in &readers {
        match r.iter().collect::<Vec<_>>().as_slice() {
            [] => unread += 1,
            [one] if is_module_crate(one) => bump(&mut single, one, 1),
            _ => shared += 1,
        }
    }
    println!(
        "  core parameters: {} keys (norms! of keys.rs), {builtins} built-in values; read by one \
         module only (target 0): {} ({}); by the core or several crates: {shared}; by none: {unread}",
        keys.len(),
        single.values().sum::<u64>(),
        spread(&single, 8)
    );
    if codes {
        for ((name, code), r) in keys.iter().zip(&readers) {
            let r: Vec<&str> = r.iter().map(String::as_str).collect();
            println!("    {name} `{code}`: {}", r.join(", "));
        }
    }

    // string reads
    let mut reads: BTreeMap<String, u64> = BTreeMap::new();
    for (krate, u) in units_where(input, |_| true) {
        let t = &u.code;
        for i in 0..t.len() {
            let by_string = STRING_READS.iter().any(|m| is_method_call(t, i, m))
                || (is_method_call(t, i, "norm")
                    && i > 0
                    && t[i - 1].ident().is_some_and(|r| r.ends_with("ctx"))
                    && top_level_items(inside(t, i + 2)) == 2);
            if by_string {
                bump(&mut reads, krate, 1);
            }
        }
    }
    let (in_modules, elsewhere): (BTreeMap<_, _>, BTreeMap<_, _>) = reads
        .into_iter()
        .partition(|(k, _)| is_module_crate(k) || k == "print" || k == "regforms");
    println!(
        "  string reads of a parameter (`.norm_str(` … `.norm_versions(`, `ctx.param(code, date)`): \
         mod-*, print, regforms {} (target 0: {}); elsewhere {} ({})",
        in_modules.values().sum::<u64>(),
        spread(&in_modules, 10),
        elsewhere.values().sum::<u64>(),
        spread(&elsewhere, 4)
    );

    // seeders
    let all = seeders(input);
    let mut by_param: BTreeMap<String, u64> = BTreeMap::new();
    for (krate, name) in &all {
        if PARAM_SEEDER_WORDS.iter().any(|w| name.contains(w)) {
            bump(&mut by_param, krate, 1);
        }
    }
    let names: BTreeSet<&str> = all.iter().map(|(_, n)| n.as_str()).collect();
    let updates = UPDATE_SEEDERS.iter().filter(|n| names.contains(*n)).count();
    println!(
        "  seeders: {}; of parameters (target 1, `engine.params_sync`): {} ({}); updates of \
         epoch-8.md §5 still registered (target 0): {updates} of {}",
        all.len(),
        by_param.values().sum::<u64>(),
        spread(&by_param, 8),
        UPDATE_SEEDERS.len()
    );

    // composed SQL
    let mut sql: BTreeMap<String, u64> = BTreeMap::new();
    let mut sql_files = BTreeSet::new();
    for (krate, u) in units_where(input, |_| true) {
        let t = &u.code;
        for i in 0..t.len() {
            let fmt = ["format", "write", "writeln", "format_args"]
                .iter()
                .any(|m| is_macro_call(t, i, m));
            if !fmt {
                continue;
            }
            for x in inside(t, i + 2) {
                if let Tok::Str(s) = &x.tok
                    && substitutes(s)
                    && sql_shaped(s)
                {
                    bump(&mut sql, krate, 1);
                    sql_files.insert(u.path.as_str());
                }
            }
        }
    }
    println!(
        "  composed SQL (`format!`/`write!` of a SQL literal with `{{…}}`; target 0 reachable \
         from RPC): {} in {} files ({})",
        sql.values().sum::<u64>(),
        sql_files.len(),
        spread(&sql, 8)
    );

    // Counts the modules' own use of SQLite.
    let mut conn: BTreeMap<String, u64> = BTreeMap::new();
    for (krate, u) in units_where(input, |k| is_module_crate(k) || k == "regforms") {
        let t = &u.code;
        let n = (0..t.len())
            .filter(|&i| {
                is_method_call(t, i, "conn") && t.get(i + 3).is_some_and(|x| x.is_punct(')'))
            })
            .count();
        bump(&mut conn, krate, n as u64);
    }
    conn.retain(|_, n| *n > 0);
    let rusqlite: Vec<String> = input
        .module_crates()
        .flat_map(|c| {
            c.external
                .iter()
                .filter(|d| d.name == "rusqlite")
                .map(move |d| format!("{} {}", c.name, d.kind.as_str()))
        })
        .collect();
    println!(
        "  `.conn()` in mod-* and regforms: {} ({}); Cargo edges mod-* -> rusqlite (target 0): {}",
        conn.values().sum::<u64>(),
        spread(&conn, 6),
        rusqlite.len()
    );

    // Hooks that read through `&ReadCtx`.
    let mut hooks: BTreeMap<&str, (u64, u64)> = BTreeMap::new();
    for (_, u) in units_where(input, |_| true) {
        let t = &u.code;
        for i in 0..t.len() {
            if !t[i].is_ident("impl") {
                continue;
            }
            let Some((name @ ("DocInvariants" | "FromBasis"), open)) = impl_trait(t, i) else {
                continue;
            };
            let e = hooks.entry(name).or_default();
            e.0 += 1;
            if inside(t, open).iter().any(|x| x.is_ident("ReadCtx")) {
                e.1 += 1;
            }
        }
    }
    let hook = |n: &str| hooks.get(n).copied().unwrap_or((0, 0));
    let (inv, inv_ctx) = hook("DocInvariants");
    let (basis, basis_ctx) = hook("FromBasis");
    println!(
        "  impl DocInvariants / FromBasis on `&ReadCtx` (target 0 / 0): {inv_ctx} / {basis_ctx} \
         (of {inv} / {basis} impls)"
    );
    // Counts the same by the old methods (`doc-readctx-hooks`), that is, what is still to be moved.
    let old = doc_readctx_hooks::by_crate(input);
    let old_inv: u64 = old.iter().map(|(_, n)| n).sum();
    let parts: Vec<String> = old.iter().map(|(k, n)| format!("{k} {n}")).collect();
    println!(
        "  old `DocInvariants::check` with `&ReadCtx` (doc-readctx-hooks, target 0): \
         {old_inv}: {}",
        if parts.is_empty() {
            "0".to_string()
        } else {
            parts.join(", ")
        }
    );

    // The owner set by the verb.
    let mut sections: BTreeMap<String, u64> = BTreeMap::new();
    for (krate, u) in units_where(input, is_module_crate) {
        let t = &u.code;
        let n = (0..t.len())
            .filter(|&i| is_method_call(t, i, "section"))
            .count();
        bump(&mut sections, krate, n as u64);
    }
    sections.retain(|_, n| *n > 0);
    let module_fields = units_where(input, |k| k == "engine")
        .filter(|(_, u)| u.path.starts_with(META_DIR))
        .map(|(_, u)| {
            let t = &u.code;
            (0..t.len())
                .filter(|&i| {
                    t[i].is_ident("pub")
                        && t.get(i + 1).is_some_and(|x| x.is_ident("module"))
                        && t.get(i + 2).is_some_and(|x| x.is_punct(':'))
                })
                .count()
        })
        .sum::<usize>();
    println!(
        "  `.section(` in mod-*/src (target 0): {} ({}); public fields `module` of the metadata \
         (engine/src/platform/meta, target 0): {module_fields}",
        sections.values().sum::<u64>(),
        spread(&sections, 6)
    );

    // English texts of `build`
    let mut english: BTreeMap<String, u64> = BTreeMap::new();
    let mut english_sql = 0;
    let platform = |k: &str| k == "engine" || workspace::is_platform_crate(k);
    for (_, u) in units_where(input, platform) {
        let t = &u.code;
        for i in 0..t.len() {
            let push = t[i].ident().is_some_and(|s| s.ends_with("errors"))
                && is_method_call(t, i + 1, "push");
            if !push {
                continue;
            }
            for x in inside(t, i + 3) {
                let Tok::Str(s) = &x.tok else {
                    continue;
                };
                let words = s
                    .split(|c: char| !c.is_ascii_alphabetic())
                    .any(|w| w.len() >= 2);
                // A text, not a field path or a code (`draft.organization.name`).
                if has_cyrillic(s) || !words || !s.contains(' ') {
                    continue;
                }
                if sql_shaped(s) {
                    english_sql += 1;
                } else {
                    let file =
                        crate::workspace::in_crates(&u.path).unwrap_or_else(|| u.path.clone());
                    bump(&mut english, &file, 1);
                }
            }
        }
    }
    println!(
        "  English texts of `build` (literals with spaces and without Cyrillic in `errors.push(…)` \
         of engine and the platform; target 0): {} in {} files ({}); SQL, not counted: \
         {english_sql}",
        english.values().sum::<u64>(),
        english.len(),
        spread(&english, 4)
    );

    // The template in the lists.
    let mut template = 0;
    let allow = root.join("engine/xtask/allow");
    let mut lists: Vec<_> = std::fs::read_dir(&allow)
        .map_err(|e| format!("{}: {e}", allow.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .collect();
    lists.sort();
    for p in &lists {
        let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
        template += text
            .lines()
            .filter(|l| !l.trim_start().starts_with('#') && l.contains("mod-template"))
            .count();
    }
    println!("  entries of mod-template in engine/xtask/allow/* (target 0): {template}");

    // norms in the code
    let laws = law_literals::run(input)?;
    let mut by_kind: BTreeMap<String, u64> = BTreeMap::new();
    let mut lines_by_kind: BTreeMap<String, u64> = BTreeMap::new();
    let mut by_package: BTreeMap<String, u64> = BTreeMap::new();
    let mut lines_by_package: BTreeMap<String, u64> = BTreeMap::new();
    for (key, f) in &laws {
        let n = f.count.unwrap_or(1);
        let (kind, package) = match law_literals::parse_key(key) {
            Ok(e) => (e.kind.to_string(), e.package.map(str::to_string)),
            // A finding no line covers yet.
            Err(_) => ("new".to_string(), None),
        };
        bump(&mut by_kind, &kind, n);
        bump(&mut lines_by_kind, &kind, 1);
        if let Some(p) = package {
            bump(&mut by_package, &p, n);
            bump(&mut lines_by_package, &p, 1);
        }
    }
    let pairs = |places: &BTreeMap<String, u64>, lines: &BTreeMap<String, u64>| {
        places
            .iter()
            .map(|(k, n)| format!("{k} {n}/{}", lines.get(k).copied().unwrap_or(0)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    println!(
        "  norms in the code (law-literals, places/lines; target: no `pending` by the release of \
         epoch 8): {} in {} lines ({}); pending by package: {}",
        total(&laws),
        laws.len(),
        pairs(&by_kind, &lines_by_kind),
        pairs(&by_package, &lines_by_package)
    );

    // SQLite outside the layer of the dialect
    let dialect = sqlite_dialect::run(input)?;
    let mut by_kind: BTreeMap<String, u64> = BTreeMap::new();
    let mut by_area: BTreeMap<String, u64> = BTreeMap::new();
    for (key, f) in &dialect {
        let n = f.count.unwrap_or(1);
        let kind = sqlite_dialect::kind_of(key).unwrap_or("?");
        let path = key.split_once(' ').map_or("", |(_, p)| p);
        bump(&mut by_kind, kind, n);
        let area = if let Some(rest) = path.strip_prefix("engine/crates/engine/src/") {
            format!("engine/{}", rest.split('/').next().unwrap_or(""))
        } else if crate::workspace::in_crates(path).is_some_and(|p| p.starts_with("mod-")) {
            "modules".to_string()
        } else {
            crate_of(path)
        };
        bump(&mut by_area, &area, n);
    }
    let files: BTreeSet<&str> = dialect
        .keys()
        .filter_map(|k| k.split_once(' ').map(|(_, p)| p))
        .collect();
    println!(
        "  SQLite outside the layer of the dialect (sqlite-dialect, only falls): {} in {} files \
         ({}); by area: {}",
        total(&dialect),
        files.len(),
        spread(&by_kind, 8),
        spread(&by_area, 8)
    );

    // Counts the exceptions of the reversed module order.
    let order = std::fs::read_to_string(root.join(MODULE_ORDER_TEST))
        .ok()
        .and_then(|text| array_len(&lexer::tokenize(&text), "DEMO_CONTENT"));
    println!(
        "  exceptions of the reversed module order (DEMO_CONTENT, target 0): {}",
        order.map_or("?".to_string(), |n| n.to_string())
    );

    // The words the dictionary of terms forbids (the test golden-tests `terms::`).
    println!(
        "  forbidden words in the texts (engine/xtask/allow/terms.allow, target 0): {}",
        std::fs::read_to_string(root.join(TERMS_ALLOW)).map_or_else(
            |_| "?".to_string(),
            |text| {
                let (places, by_term) = terms_allow(&text);
                format!(
                    "{places} in {} lines ({})",
                    text.lines()
                        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
                        .count(),
                    spread(&by_term, 6)
                )
            }
        )
    );

    println!("\nThe window of epoch 8");
    let unprinted = std::fs::read_to_string(root.join(D13_EXCEPTIONS)).map_or_else(
        |_| "?".to_string(),
        |text| {
            text.lines()
                .filter(|l| l.split_whitespace().nth(1) == Some("unprinted"))
                .count()
                .to_string()
        },
    );
    println!(
        "  object codes outside the namespace of their module (target 0): 0 — D03 without \
         exceptions since E8b; types without a print form ({D13_EXCEPTIONS}): {unprinted}"
    );
    let gaps = known_gaps(&root.join(CASES_DIR))?;
    let mut by_package: BTreeMap<String, u64> = BTreeMap::new();
    for g in &gaps {
        bump(&mut by_package, &g.package, 1);
    }
    println!(
        "  known-gaps: cases with `ignore: \"прогалина …\"` (only falls, target 0 — \
         a condition of the epoch 8 release): {} ({})",
        gaps.len(),
        spread(&by_package, 16)
    );
    if codes {
        for g in &gaps {
            println!("    {} {} — {}", g.package, g.gap, g.path);
        }
    }
    epoch_rest(input, &all, updates)
}

/// The YAML cases, from the backend root.
pub const CASES_DIR: &str = "../spec/cases";

/// A case that reproduces a known gap in the accounting. It carries
/// `ignore: "прогалина <id>: чекає <package>"` until the package of its area fixes the gap.
#[derive(Debug, PartialEq, Eq)]
pub struct KnownGap {
    pub path: String,
    pub gap: String,
    pub package: String,
}

/// The gap of a case from its top-level `ignore:` line, if the reason names one.
fn gap_of(text: &str) -> Option<(String, String)> {
    let value = text.lines().find_map(|l| l.strip_prefix("ignore:"))?.trim();
    let value = value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
        .unwrap_or(value);
    let rest = value.strip_prefix("прогалина ")?;
    let (gap, after) = rest.split_once(':').unwrap_or((rest, ""));
    let package = after
        .split_once("чекає ")
        .map(|(_, p)| p)
        .and_then(|p| {
            p.split(|c: char| c.is_whitespace() || c == ',' || c == ';')
                .next()
        })
        .filter(|p| !p.is_empty())
        .unwrap_or("?");
    Some((gap.trim().to_string(), package.to_string()))
}

/// Every case under `dir` that reproduces a known gap, sorted by path.
pub fn known_gaps(dir: &Path) -> Result<Vec<KnownGap>, String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let entries = std::fs::read_dir(&d).map_err(|e| format!("{}: {e}", d.display()))?;
        for e in entries {
            let p = e.map_err(|e| format!("{}: {e}", d.display()))?.path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            if !p.extension().is_some_and(|x| x == "yaml" || x == "yml") {
                continue;
            }
            let text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            if let Some((gap, package)) = gap_of(&text) {
                let path = p.strip_prefix(dir).unwrap_or(&p).display().to_string();
                out.push(KnownGap { path, gap, package });
            }
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

/// Prints the rows of «The window of epoch 8» that follow the kept codes.
fn epoch_rest(input: &Input, all: &[(String, String)], updates: usize) -> Result<(), String> {
    let engine_len = |name: &str| {
        units_where(input, |k| k == "engine").find_map(|(_, u)| array_len(&u.code, name))
    };
    let unprefixed_rule = units_where(input, is_module_crate)
        .map(|(_, u)| {
            let t = &u.code;
            (0..t.len())
                .filter(|&i| is_method_call(t, i, "unprefixed_rule"))
                .count()
        })
        .sum::<usize>();
    let shown = |n: Option<usize>| n.map_or("0 (gone)".to_string(), |n| n.to_string());
    println!(
        "  rules without a prefix and old rule codes (target 0, lists removed): UNPREFIXED_RULES {}, \
         .unprefixed_rule( {unprefixed_rule}, RENAMED_RULES {}",
        shown(engine_len("UNPREFIXED_RULES")),
        shown(engine_len("RENAMED_RULES"))
    );
    let coupling = crate::checks::find("coupling")
        .ok_or_else(|| "no check `coupling`".to_string())
        .and_then(|c| (c.run)(input))?;
    println!(
        "  coupling (target 0): {} places in {} files",
        total(&coupling),
        coupling.len()
    );
    let mut migrations: BTreeMap<String, u64> = BTreeMap::new();
    for (krate, u) in units_where(input, |_| true) {
        let t = &u.code;
        let n = (0..t.len())
            .filter(|&i| {
                // The id: a literal or a `const` (not the `$id` of a macro).
                (is_path_call(t, i, "Migration", "new")
                    && t.get(i + 5).is_some_and(|x| match &x.tok {
                        Tok::Str(_) => true,
                        Tok::Ident(s) => s.chars().all(|c| c.is_ascii_uppercase() || c == '_'),
                        _ => false,
                    }))
                    || is_macro_call(t, i, "extension_fields_migration")
            })
            .count();
        bump(&mut migrations, krate, n as u64);
    }
    migrations.retain(|_, n| *n > 0);
    println!(
        "  migrations (target: one base schema per owner): {} ({}); seeders: {}, of them updates \
         {updates} (above)",
        migrations.values().sum::<u64>(),
        spread(&migrations, 12),
        all.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::tokenize;

    #[test]
    fn the_places_of_the_dictionary_of_terms_are_counted_per_entry() {
        let (total, by) = terms_allow(
            "# header\nubutok ce/engine/docs/help/a.md 3  # why\nubutok b.rs 1\nsubkonto c.rs 2\n",
        );
        assert_eq!(total, 6);
        assert_eq!(by["ubutok"], 4);
        assert_eq!(by["subkonto"], 2);
    }

    #[test]
    fn items_of_an_array_are_counted_at_the_top_level() {
        let t = tokenize(
            r#"pub const RENAMED: &[(&str, &str)] = &[("a", "b"), ("c", "d"),];
               const ONE: [&str; 1] = ["x"];
               const EMPTY: &[&str] = &[];"#,
        );
        assert_eq!(array_len(&t, "RENAMED"), Some(2));
        assert_eq!(array_len(&t, "ONE"), Some(1));
        assert_eq!(array_len(&t, "EMPTY"), Some(0));
        assert_eq!(array_len(&t, "NONE"), None);
        // A use before the declaration is not it.
        let t = tokenize(
            r#"use x::LIST; fn f() -> usize { let a = [1]; 0 } const LIST: [&str; 2] = ["a", "b"];"#,
        );
        assert_eq!(array_len(&t, "LIST"), Some(2));
    }

    #[test]
    fn a_format_pattern_names_the_codes_it_gives() {
        assert!(pattern_matches("limit_{p}_assets", "limit_micro_assets"));
        assert!(!pattern_matches("limit_{p}_assets", "limit_micro_staff"));
        assert!(pattern_matches("min_wage", "min_wage"));
        assert!(!pattern_matches("{x}", "min_wage"));
        assert!(!pattern_matches("min_wage_{h}", "min_wage"));
        // A text with a placeholder is not a code pattern.
        assert!(!pattern_matches("{a}_{b}", "min_wage"));
        assert!(!pattern_matches("min {x}", "min_wage"));
    }

    #[test]
    fn sql_is_recognised_by_its_shape() {
        assert!(sql_shaped("SELECT x FROM {t} WHERE id = ?1"));
        assert!(sql_shaped("UPDATE {t} SET a = 1"));
        assert!(sql_shaped(" FROM {table}"));
        assert!(!sql_shaped("catalog `{code}`: unknown field"));
        assert!(!sql_shaped("FROM 2026"));
        assert!(substitutes("WHERE {col} = ?"));
        assert!(!substitutes("SELECT '{{}}'"));
    }

    #[test]
    fn a_known_gap_is_an_ignore_reason_that_names_a_gap() {
        let gap = |t: &str| gap_of(t).map(|(g, p)| format!("{g} {p}"));
        assert_eq!(
            gap("name: x\nignore: \"прогалина А14.1: чекає FG4\"\n").as_deref(),
            Some("А14.1 FG4")
        );
        assert_eq!(
            gap("ignore: прогалина В1: чекає NP5c, потім FG10\n").as_deref(),
            Some("В1 NP5c")
        );
        assert_eq!(gap("ignore: 'прогалина Б8'\n").as_deref(), Some("Б8 ?"));
        // Another reason, an indented key, no key.
        assert_eq!(gap("ignore: \"дефект OMNI-13\"\n"), None);
        assert_eq!(
            gap("steps:\n  - ignore: \"прогалина А1: чекає FG4\"\n"),
            None
        );
        assert_eq!(gap("name: x\n"), None);
    }

    #[test]
    fn the_trait_of_an_impl_is_its_last_path_segment() {
        let t = tokenize(
            "impl<T: X> engine::FromBasis<A<B>> for $kind { fn f(c: &ReadCtx) {} }
             impl DocInvariants for D { }
             impl D { fn x() {} }",
        );
        let impls: Vec<_> = (0..t.len())
            .filter(|&i| t[i].is_ident("impl"))
            .map(|i| impl_trait(&t, i).map(|(n, _)| n))
            .collect();
        assert_eq!(impls, [Some("FromBasis"), Some("DocInvariants"), None]);
    }
}
