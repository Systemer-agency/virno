//! `ports`: a module reads only the extension points its manifest declares, each with the verb of
//! the point's arity. `build` fails for a missing contribution only on the points that a manifest
//! declares with `requires`; `uses` and `gathers` document a use and check nothing, so a reading
//! the manifest does not name is invisible coupling. This check keeps the manifest a full list of
//! what a module consumes.
//!
//! In the production code (outside `#[cfg(test)]`) of each `mod-*` crate it collects:
//!
//! - a reading: the turbofish calls `service::<P>` (`One`), `port::<P>` / `port_arc::<P>`
//!   (`Optional`), `contributions::<P>` (`Many`), `provides::<P>` (any arity), and a call of a
//!   helper of the core or of a platform crate that reads a point for its caller ([`HELPERS`]:
//!   `stock_card`, `input_rows`, `ClosingHooks::inputs`, `regforms::registry::find`, …). A helper
//!   is recognized by its path: `engine::…::name(…)`, `regforms::registry::find(…)`, or a name
//!   imported from that crate by a `use` of the file (a function of the module with the same name
//!   is not the helper);
//! - a declaration: `requires::<P>` (`One`), `uses::<P>` (`Optional`), `gathers::<P>` (`Many`);
//! - a contribution: `contribute::<P>` (and `provide::<P>` of the old API).
//!
//! The arity of a point is read from its declaration in the crates of the core and the platform
//! (`impl Point for X { type Arity = …; }`, `port!(dyn X, Arity, "…")`); a point the scan does not
//! know (a test double) takes the arity of the reading verb. A reading of `P` is declared if the
//! same crate declares `P` with the verb of its arity (`requires` for `One`, `uses` for `Optional`,
//! `gathers` for `Many`). A contribution is not a declaration of a reading, with one exception: a
//! module that contributes to a `One` or `Optional` point reads its own contribution (D08 admits no
//! second one), which couples it to nobody; the contributions to a `Many` point are the other
//! modules' too. An undeclared reading is the finding `<crate> -> <Point>`. A `port` lookup without
//! a turbofish (`ctx.port()`, with the type inferred) names no point and cannot be checked: it is
//! the finding `<crate> -> ?`.
//!
//! Points are matched by the last segment of their path (`dyn engine::ports::Staffing` →
//! `Staffing`), so two points of the core with the same last segment are an error of the check (no
//! allowlist): the match would be ambiguous. A helper of [`HELPERS`] that the core does not define,
//! or whose point it does not declare, is an error too: the table would silently stop seeing
//! readings.
//!
//! Blind spots: a helper called as a method on a variable (`kind.doc_type(ctx)`, whose receiver
//! type a lexer does not know; `OrderKind::Receipt.doc_type(ctx)` is seen), a helper passed as a
//! function value, and a helper reached through a glob import (`use engine::stock::*`).

use std::collections::{BTreeMap, BTreeSet};

use crate::checks::layers::use_tree;
use crate::lexer::{self, Tok, Token};
use crate::ratchet::{Findings, flag};
use crate::workspace::{Input, is_module_crate};

/// The arity of a point (`engine::app::{One, Optional, Many}`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Arity {
    One,
    Optional,
    Many,
}

impl Arity {
    fn of_name(name: &str) -> Option<Arity> {
        match name {
            "One" => Some(Arity::One),
            "Optional" => Some(Arity::Optional),
            "Many" => Some(Arity::Many),
            _ => None,
        }
    }

    /// The verb of the manifest that declares a reading of a point of this arity.
    pub fn verb(self) -> &'static str {
        match self {
            Arity::One => "requires",
            Arity::Optional => "uses",
            Arity::Many => "gathers",
        }
    }
}

/// What a call does with the point it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    /// A reading, with the arity of its verb (`service` for `One`, …); `None` for `provides` or a
    /// helper, whose arity is that of the point.
    Read(Option<Arity>),
    /// A declaration in the manifest with the verb of an arity.
    Declare(Arity),
    /// A contribution to the point.
    Contribute,
}

/// The method names of the point API and what each does.
fn use_of(method: &str) -> Option<Use> {
    match method {
        "service" => Some(Use::Read(Some(Arity::One))),
        "port" | "port_arc" => Some(Use::Read(Some(Arity::Optional))),
        "contributions" => Some(Use::Read(Some(Arity::Many))),
        "provides" => Some(Use::Read(None)),
        "requires" => Some(Use::Declare(Arity::One)),
        "uses" => Some(Use::Declare(Arity::Optional)),
        "gathers" => Some(Use::Declare(Arity::Many)),
        "contribute" | "provide" => Some(Use::Contribute),
        _ => None,
    }
}

/// The readings that the check also flags without a turbofish (`ctx.port()`). The other names
/// (`service`, `contributions`) are common words in the code of the modules, so only their
/// turbofish form counts as reading a point.
fn untyped_lookup(method: &str) -> bool {
    matches!(method, "port" | "port_arc" | "provides")
}

/// The crates besides `engine` whose helpers read a point for their caller (the first segment of
/// a full path in [`HELPERS`]).
pub const HELPER_CRATES: &[&str] = &["regforms"];

/// The helpers of the core that read a point for the calling module: the tail of the helper's path
/// under `engine` (a function or `Type::method`) and the point it reads. A helper of another crate
/// of [`HELPER_CRATES`] is written by its full path from that crate (`regforms::registry::find`: a
/// module, then the function). A helper through which the core reads for every module
/// (`ctx.is_vat_payer` for `TaxStatusHistory`, the valuation of the posting pipeline for
/// `ValuedRegisters`) is not listed here: there the reader is the core
/// (`engine::ports::read_by_core`).
pub const HELPERS: &[(&[&str], &str)] = &[
    (&["stock_card"], "StockCard"),
    (&["input_rows"], "VatInputRows"),
    (&["supply_rows"], "ConditionalSupplyRows"),
    (&["daily_invoice_group"], "DailyInvoiceGroups"),
    (&["valued_registers"], "ValuedRegisters"),
    (&["valued_register"], "ValuedRegisters"),
    (&["ValuedLayout", "of"], "ValuedRegisters"),
    (&["Layouts", "of"], "ValuedRegisters"),
    (&["ClosingHooks", "inputs"], "ClosingInputs"),
    (&["ClosingHooks", "snapshots"], "ClosingSnapshots"),
    (&["ClosingHooks", "year_checks"], "YearCloseChecks"),
    (&["estimate_issues"], "CostingProvider"),
    // The goods bought with the input VAT compensated at the purchase.
    (&["Compensated", "load"], "PurchaseTaxInvoices"),
    (&["sale_store"], "RetailPricing"),
    (&["reserve_order_number"], "CashOrderSeries"),
    (&["require_order_number"], "CashOrderSeries"),
    (&["OrderKind", "doc_type"], "CashOrderSeries"),
    // The DPS and Derzhstat forms that the modules contribute.
    (&["regforms", "registry", "find"], "RegForms"),
    (&["regforms", "registry", "require"], "RegForms"),
    (&["regforms", "registry", "version_for"], "RegForms"),
    (&["regforms", "registry", "all"], "RegForms"),
    (&["regforms", "registry", "area_of"], "FormAreas"),
];

/// Whether the helper's path is a full path from a crate of [`HELPER_CRATES`].
fn is_full(tail: &[&str]) -> bool {
    tail.first().is_some_and(|c| HELPER_CRATES.contains(c))
}

/// Whether the resolved path `full` of a call is the helper `tail`.
fn is_helper(full: &[String], tail: &[&str]) -> bool {
    if is_full(tail) {
        return full.len() == tail.len() && full.iter().zip(tail).all(|(a, b)| a == b);
    }
    full.first().map(String::as_str) == Some("engine")
        && full.len() > tail.len()
        && full[full.len() - tail.len()..]
            .iter()
            .zip(tail.iter())
            .all(|(a, b)| a == b)
}

/// A call of the point API in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub what: Use,
    /// The point (`Staffing`); `None` for a lookup without a turbofish.
    pub port: Option<String>,
    pub line: u32,
    /// The helper the reading goes through (`stock_card`), `None` for a direct call.
    pub via: Option<String>,
}

fn punct(toks: &[Token], i: usize, c: char) -> bool {
    toks.get(i).is_some_and(|t| t.is_punct(c))
}

fn path_sep(toks: &[Token], i: usize) -> bool {
    punct(toks, i, ':') && punct(toks, i + 1, ':')
}

/// The turbofish calls of the point API in the tokens of a file.
pub fn calls(toks: &[Token]) -> Vec<Call> {
    let mut out = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        let Some(what) = t.ident().and_then(use_of) else {
            continue;
        };
        if path_sep(toks, i + 1) && punct(toks, i + 3, '<') {
            if let Some(port) = point_of(&toks[i + 4..]).map(|(p, _)| p) {
                out.push(Call {
                    what,
                    port: Some(port),
                    line: t.line,
                    via: None,
                });
            }
            continue;
        }
        // `.port()` is a method call whose type parameter is inferred.
        let method_call = i > 0 && toks[i - 1].is_punct('.') && punct(toks, i + 1, '(');
        if method_call && matches!(what, Use::Read(_)) && t.ident().is_some_and(untyped_lookup) {
            out.push(Call {
                what,
                port: None,
                line: t.line,
                via: None,
            });
        }
    }
    out
}

/// The point of a type at the start of `rest`: the last segment of the path after an optional
/// `dyn` (`dyn engine::ports::Staffing` → `Staffing`), and the index after the path.
fn point_of(rest: &[Token]) -> Option<(String, usize)> {
    let mut i = usize::from(rest.first().is_some_and(|t| t.is_ident("dyn")));
    let mut last = None;
    while let Some(name) = rest.get(i).and_then(Token::ident) {
        last = Some(name.to_string());
        if !path_sep(rest, i + 1) {
            i += 1;
            break;
        }
        i += 3;
    }
    last.map(|l| (l, i))
}

/// The names a file binds by its `use` declarations, with their full paths
/// (`use engine::stock::{self, valued_registers}` → `stock` → `engine::stock`, …). A `use` inside a
/// function counts for the whole file.
pub fn imports(toks: &[Token]) -> BTreeMap<String, Vec<String>> {
    let mut out = BTreeMap::new();
    for (i, t) in toks.iter().enumerate() {
        if !t.is_ident("use") {
            continue;
        }
        let end = (i..toks.len())
            .find(|&k| toks[k].is_punct(';'))
            .unwrap_or(toks.len());
        let mut bindings = Vec::new();
        use_tree(toks, i + 1, end, &[], &mut bindings);
        for (name, path) in bindings {
            out.insert(name, path);
        }
    }
    out
}

/// The path that ends at the identifier `toks[i]`: `engine::stock::stock_card` for
/// `stock_card`.
fn path_to(toks: &[Token], i: usize) -> Vec<String> {
    let mut segs: Vec<String> = toks[i].ident().map(str::to_string).into_iter().collect();
    let mut j = i;
    while j >= 3 && path_sep(toks, j - 2) {
        let Some(name) = toks[j - 3].ident() else {
            break;
        };
        segs.insert(0, name.to_string());
        j -= 3;
    }
    segs
}

/// Whether `name` is the root of the helpers: `engine` or a crate of [`HELPER_CRATES`].
fn helper_root(name: &str) -> bool {
    name == "engine" || HELPER_CRATES.contains(&name)
}

/// The full path of `segs` from the root `engine` (or a crate of [`HELPER_CRATES`]), if its first
/// segment is the root or a name the file imports from it; `None` for a path of the module itself
/// (or a glob import).
fn resolve(segs: &[String], imports: &BTreeMap<String, Vec<String>>) -> Option<Vec<String>> {
    let first = segs.first()?;
    let full: Vec<String> = if helper_root(first) {
        segs.to_vec()
    } else {
        let bound = imports.get(first)?;
        bound.iter().chain(&segs[1..]).cloned().collect()
    };
    full.first().is_some_and(|r| helper_root(r)).then_some(full)
}

/// The calls of core helpers ([`HELPERS`]) in the tokens of a file.
pub fn helper_calls(toks: &[Token], imports: &BTreeMap<String, Vec<String>>) -> Vec<Call> {
    let mut out = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        let Some(name) = t.ident() else {
            continue;
        };
        if !punct(toks, i + 1, '(') || !HELPERS.iter().any(|(tail, _)| tail.last() == Some(&name)) {
            continue;
        }
        let segs = if i > 0 && toks[i - 1].is_punct('.') {
            // `OrderKind::Receipt.doc_type(…)` is a method on a value named by a path, so the type
            // is the path without its last segment (the variant).
            if i < 2 || toks[i - 2].ident().is_none() || !(i >= 4 && path_sep(toks, i - 4)) {
                continue;
            }
            let mut receiver = path_to(toks, i - 2);
            receiver.pop();
            receiver.push(name.to_string());
            receiver
        } else if i > 0 && toks[i - 1].is_ident("fn") {
            continue;
        } else {
            path_to(toks, i)
        };
        let Some(full) = resolve(&segs, imports) else {
            continue;
        };
        let found = HELPERS.iter().find(|(tail, _)| is_helper(&full, tail));
        if let Some((tail, point)) = found {
            out.push(Call {
                what: Use::Read(None),
                port: Some(point.to_string()),
                line: t.line,
                via: Some(tail.join("::")),
            });
        }
    }
    out
}

/// A declared point: its arity and where it is declared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PointDecl {
    pub arity: Arity,
    pub at: String,
}

/// Whether `Point` at `toks[i]` is in `impl … Point for`, with an `impl` before it in the same
/// item.
fn point_impl(toks: &[Token], i: usize) -> bool {
    if !(toks[i].is_ident("Point") && toks.get(i + 1).is_some_and(|t| t.is_ident("for"))) {
        return false;
    }
    for t in toks[..i].iter().rev() {
        match &t.tok {
            Tok::Ident(w) if w == "impl" => return true,
            Tok::Punct(';' | '{' | '}') => return false,
            _ => {}
        }
    }
    false
}

/// The points declared in the tokens of a file of the core or the platform: `impl Point for X
/// { type Arity = A; … }` and `port!(dyn X, A, "…")`.
fn declared_points(toks: &[Token]) -> Vec<(String, Arity, u32)> {
    let mut out = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        if point_impl(toks, i) {
            // `impl Point for $port` of a macro names no point
            let Some((name, after)) = point_of(&toks[i + 2..]) else {
                continue;
            };
            let Some(open) = (i + 2 + after..toks.len()).find(|&k| toks[k].is_punct('{')) else {
                continue;
            };
            let close = lexer::skip_group(toks, open);
            let arity = (open..close).find_map(|k| {
                let is_arity = toks[k].is_ident("type")
                    && toks.get(k + 1).is_some_and(|n| n.is_ident("Arity"))
                    && punct(toks, k + 2, '=');
                if !is_arity {
                    return None;
                }
                point_of(&toks[k + 3..]).and_then(|(a, _)| Arity::of_name(&a))
            });
            if let Some(a) = arity {
                out.push((name, a, t.line));
            }
        } else if t.is_ident("port") && punct(toks, i + 1, '!') && punct(toks, i + 2, '(') {
            let Some((name, after)) = point_of(&toks[i + 3..]) else {
                continue;
            };
            let comma = i + 3 + after;
            if !punct(toks, comma, ',') {
                continue;
            }
            if let Some(a) = point_of(&toks[comma + 1..]).and_then(|(a, _)| Arity::of_name(&a)) {
                out.push((name, a, t.line));
            }
        }
    }
    out
}

/// The points of the application by the last segment of their path, from the crates of the core
/// and the platform; two points with the same name are an error.
pub fn points(input: &Input) -> Result<BTreeMap<String, PointDecl>, String> {
    let mut out: BTreeMap<String, PointDecl> = BTreeMap::new();
    let mut twice = Vec::new();
    for c in input.crates.iter().filter(|c| !is_module_crate(&c.name)) {
        for u in input.units(&c.name) {
            for (name, arity, line) in declared_points(&u.code) {
                let at = format!("{}:{line}", u.path);
                if let Some(first) = out.get(&name) {
                    twice.push(format!("  `{name}`: {} and {at}", first.at));
                    continue;
                }
                out.insert(name, PointDecl { arity, at });
            }
        }
    }
    if !twice.is_empty() {
        return Err(format!(
            "two points of contribution have the same last segment of the path: the check \
             `ports` matches the readings of the modules by it, so give one of them another \
             name\n{}",
            twice.join("\n")
        ));
    }
    Ok(out)
}

/// Checks that every helper of [`HELPERS`] is defined by the core (a helper of [`HELPER_CRATES`]:
/// by its crate, in the file of its module path) and reads a declared point (checked when the
/// workspace has `engine`).
fn check_helpers(input: &Input, points: &BTreeMap<String, PointDecl>) -> Result<(), String> {
    if input.krate("engine").is_none() {
        return Ok(());
    }
    let mut fns: BTreeSet<&str> = BTreeSet::new();
    let mut types: BTreeSet<&str> = BTreeSet::new();
    for u in input.units("engine") {
        for (i, t) in u.code.iter().enumerate() {
            let Some(next) = u.code.get(i + 1).and_then(Token::ident) else {
                continue;
            };
            if t.is_ident("fn") {
                fns.insert(next);
            } else if t.is_ident("impl") {
                types.insert(next);
            }
        }
    }
    let mut stale = Vec::new();
    for (tail, point) in HELPERS {
        let name = tail.join("::");
        let defined = match tail {
            [krate, modules @ .., f] if is_full(tail) => defined_in(input, krate, modules, f),
            _ => {
                tail.last().is_some_and(|f| fns.contains(f))
                    && tail[..tail.len() - 1].iter().all(|ty| types.contains(ty))
            }
        };
        if !defined {
            stale.push(format!("  `{name}`: the core defines no such function"));
        } else if !points.contains_key(*point) {
            stale.push(format!(
                "  `{name}`: the core declares no point `{point}` it would read"
            ));
        }
    }
    if stale.is_empty() {
        return Ok(());
    }
    Err(format!(
        "the table of the helpers of the core that read a point (`HELPERS`, \
         ce/engine/xtask/src/checks/ports.rs) is out of date: the check would no longer see the \
         readings through them\n{}",
        stale.join("\n")
    ))
}

/// Whether the crate `krate` defines `fn f` in the file of the module path `modules`
/// (`src/registry.rs` or `src/registry/mod.rs`; the crate root for an empty path).
fn defined_in(input: &Input, krate: &str, modules: &[&str], f: &str) -> bool {
    let Some(c) = input.krate(krate) else {
        return false;
    };
    let files: Vec<String> = if modules.is_empty() {
        vec![format!("{}/src/lib.rs", c.dir)]
    } else {
        let m = modules.join("/");
        vec![
            format!("{}/src/{m}.rs", c.dir),
            format!("{}/src/{m}/mod.rs", c.dir),
        ]
    };
    input
        .units(krate)
        .iter()
        .filter(|u| files.contains(&u.path))
        .any(|u| {
            u.code
                .windows(2)
                .any(|w| w[0].is_ident("fn") && w[1].is_ident(f))
        })
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let points = points(input)?;
    check_helpers(input, &points)?;
    let mut out = Findings::new();
    for c in input.module_crates() {
        let mut reads: Vec<(Option<String>, Option<Arity>, String)> = Vec::new();
        let mut declared: BTreeMap<String, BTreeSet<Arity>> = BTreeMap::new();
        let mut contributed: BTreeSet<String> = BTreeSet::new();
        for u in input.units(&c.name) {
            let imports = imports(&u.code);
            for call in calls(&u.code)
                .into_iter()
                .chain(helper_calls(&u.code, &imports))
            {
                match call.what {
                    Use::Read(arity) => {
                        let at = match &call.via {
                            Some(h) => format!("{}:{} via {h}", u.path, call.line),
                            None => format!("{}:{}", u.path, call.line),
                        };
                        reads.push((call.port, arity, at));
                    }
                    Use::Declare(arity) => {
                        if let Some(p) = call.port {
                            declared.entry(p).or_default().insert(arity);
                        }
                    }
                    Use::Contribute => {
                        if let Some(p) = call.port {
                            contributed.insert(p);
                        }
                    }
                }
            }
        }
        for (port, verb, at) in reads {
            let Some(p) = port else {
                flag(&mut out, format!("{} -> ?", c.name), at);
                continue;
            };
            let arity = points.get(&p).map(|d| d.arity).or(verb);
            let ok = match arity {
                Some(a) => {
                    declared.get(&p).is_some_and(|v| v.contains(&a))
                        || (a != Arity::Many && contributed.contains(&p))
                }
                None => declared.contains_key(&p) || contributed.contains(&p),
            };
            if !ok {
                let at = match arity {
                    Some(a) => format!("{at} (declare `{}`)", a.verb()),
                    None => at,
                };
                flag(&mut out, format!("{} -> {p}", c.name), at);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fake::{input, krate};

    fn code(src: &str) -> Vec<Token> {
        lexer::strip_cfg_test(lexer::tokenize(src))
    }

    /// The core of a fake workspace: the points the tests read and every helper of
    /// [`HELPERS`], so that the table is not stale.
    fn core() -> String {
        let mut src = String::from(
            "impl Point for dyn Staffing { type Item = dyn Staffing; type Arity = Optional; const NAME: &'static str = \"staffing\"; }\n\
             impl crate::app::Point for Patches { type Item = Patch; type Arity = engine::app::Many; }\n\
             port!(dyn CostingProvider, One, \"costing_provider\");\n\
             port!(dyn crate::ports::Totals, One, \"totals\");\n\
             macro_rules! port { ($p:ty, $a:ty, $n:literal) => { impl Point for $p { type Arity = $a; } }; }\n\
             struct StockCard; impl Point for StockCard { type Arity = Optional; }\n\
             struct VatInputRows; impl Point for VatInputRows { type Arity = Many; }\n\
             struct ConditionalSupplyRows; impl Point for ConditionalSupplyRows { type Arity = Many; }\n\
             struct DailyInvoiceGroups; impl Point for DailyInvoiceGroups { type Arity = Many; }\n\
             struct ValuedRegisters; impl Point for ValuedRegisters { type Arity = Many; }\n\
             struct ClosingInputs; impl Point for ClosingInputs { type Arity = Many; }\n\
             struct ClosingSnapshots; impl Point for ClosingSnapshots { type Arity = Many; }\n\
             struct YearCloseChecks; impl Point for YearCloseChecks { type Arity = Many; }\n\
             impl Point for dyn RetailPricing { type Arity = Optional; }\n\
             struct CashOrderSeries; impl Point for CashOrderSeries { type Arity = Optional; }\n\
             impl Point for dyn PurchaseTaxInvoices { type Arity = Optional; }\n",
        );
        for (tail, _) in HELPERS.iter().filter(|(t, _)| !is_full(t)) {
            match tail {
                [f] => src.push_str(&format!("pub fn {f}() {{}}\n")),
                [ty, f] => src.push_str(&format!("impl {ty} {{ pub fn {f}() {{}} }}\n")),
                _ => unreachable!(),
            }
        }
        src
    }

    /// The file `src/registry.rs` of a fake `regforms`: its points and the helpers of
    /// [`HELPERS`] under `regforms::registry`.
    fn registry() -> String {
        let mut src = String::from(
            "pub struct RegForms; impl Point for RegForms { type Arity = Many; }\n\
             pub struct FormAreas; impl Point for FormAreas { type Arity = Many; }\n",
        );
        for (tail, _) in HELPERS {
            if let ["regforms", "registry", f] = tail {
                src.push_str(&format!("pub fn {f}() {{}}\n"));
            }
        }
        src
    }

    #[test]
    fn calls_name_the_last_segment_of_the_point() {
        let found = calls(&code(
            "fn f(ctx: &ReadCtx) {\n\
             let a = ctx.port::<dyn engine::ports::Staffing>();\n\
             let b = ctx.port_arc::<dyn VatReturn>();\n\
             let c: Option<&dyn X> = ctx.port();\n\
             let s = \"port::<dyn Fake>\";\n\
             }\n\
             fn port<T>(x: T) {}\n\
             fn r(app: &mut AppBuilder) { app.provide::<dyn ImportVat>(Arc::new(P)); }\n\
             fn n() -> Manifest { Manifest::new(\"a\", \"A\").requires::<dyn Costing>().uses::<dyn Pricing>().gathers::<Patches>() }\n\
             fn c(m: &mut ModuleBuilder) { m.contribute::<engine::app::ChartPatches>(Arc::new(p)); }\n\
             fn read(r: &dyn PostingReads) { r.service::<dyn Costing>(); r.contributions::<Patches>(); t.service(\"Доставка\"); r.provides::<dyn X>(); }\n",
        ));
        let short: Vec<(Use, Option<&str>, u32)> = found
            .iter()
            .map(|c| (c.what, c.port.as_deref(), c.line))
            .collect();
        assert_eq!(
            short,
            vec![
                (Use::Read(Some(Arity::Optional)), Some("Staffing"), 2),
                (Use::Read(Some(Arity::Optional)), Some("VatReturn"), 3),
                (Use::Read(Some(Arity::Optional)), None, 4),
                (Use::Contribute, Some("ImportVat"), 8),
                (Use::Declare(Arity::One), Some("Costing"), 9),
                (Use::Declare(Arity::Optional), Some("Pricing"), 9),
                (Use::Declare(Arity::Many), Some("Patches"), 9),
                (Use::Contribute, Some("ChartPatches"), 10),
                (Use::Read(Some(Arity::One)), Some("Costing"), 11),
                (Use::Read(Some(Arity::Many)), Some("Patches"), 11),
                (Use::Read(None), Some("X"), 11),
            ]
        );
    }

    #[test]
    fn helpers_of_the_core_are_seen_by_their_path() {
        let toks = code(
            "use engine::stock::{self, valued_registers};\n\
             use engine::cash::OrderKind;\n\
             use engine::closing::ClosingHooks as Hooks;\n\
             use crate::model::policy::daily_invoice_group as group;\n\
             fn f(ctx: &ReadCtx, app: &App) {\n\
             engine::stock::stock_card(app, &org, from, to, &wh, &it);\n\
             stock::estimate_issues(ctx, doc, t, None);\n\
             valued_registers(app);\n\
             OrderKind::Receipt.doc_type(ctx);\n\
             Hooks::inputs(app);\n\
             engine::vat::input::input_rows(ctx, src);\n\
             daily_invoice_group(&policy, &z);\n\
             group(&policy, &z);\n\
             crate::ports::sale_store(ctx, org, wh);\n\
             kind.doc_type(ctx);\n\
             let v = s.valued_register;\n\
             regforms::registry::find(ctx, code);\n\
             find(ctx); v.iter().all(|x| x); registry::all(ctx);\n\
             }\n\
             pub fn sale_store(ctx: &ReadCtx) {}\n",
        );
        let calls = helper_calls(&toks, &imports(&toks));
        let found: Vec<(Use, &str, u32, &str)> = calls
            .iter()
            .map(|c| {
                (
                    c.what,
                    c.port.as_deref().unwrap_or(""),
                    c.line,
                    c.via.as_deref().unwrap_or(""),
                )
            })
            .collect();
        let read = Use::Read(None);
        assert_eq!(
            found,
            vec![
                (read, "StockCard", 6, "stock_card"),
                (read, "CostingProvider", 7, "estimate_issues"),
                (read, "ValuedRegisters", 8, "valued_registers"),
                (read, "CashOrderSeries", 9, "OrderKind::doc_type"),
                (read, "ClosingInputs", 10, "ClosingHooks::inputs"),
                (read, "VatInputRows", 11, "input_rows"),
                (read, "RegForms", 17, "regforms::registry::find"),
            ]
        );
    }

    #[test]
    fn a_reading_needs_the_verb_of_its_arity() {
        let core = core();
        let registry = registry();
        let input = input(
            vec![
                krate("mod-a"),
                krate("mod-b"),
                krate("mod-c"),
                krate("mod-d"),
                krate("engine"),
                krate("regforms"),
            ],
            &[
                ("engine", "points.rs", core.as_str()),
                ("regforms", "registry.rs", registry.as_str()),
                // A regforms helper reads the `Many` point of the forms: `gathers` declares it, but
                // contributing the module's own forms does not.
                (
                    "mod-d",
                    "lib.rs",
                    "use regforms::registry;\n\
                     fn manifest() -> Manifest { Manifest::new(\"d\", \"D\").gathers::<regforms::RegForms>() }\n\
                     fn q(ctx: &ReadCtx) { regforms::registry::find(ctx, \"J1\"); registry::area_of(ctx, \"d\"); }\n\
                     fn r(m: &mut ModuleBuilder) { m.contribute::<regforms::FormAreas>(A); }\n",
                ),
                (
                    "mod-a",
                    "lib.rs",
                    "fn manifest() -> Manifest {\n\
                     Manifest::new(\"a\", \"A\")\n\
                     .uses::<dyn engine::ports::DebtSettlement>()\n\
                     .requires::<dyn engine::stock::CostingProvider>()\n\
                     .uses::<engine::stock::StockCard>()\n\
                     }\n",
                ),
                (
                    "mod-a",
                    "docs.rs",
                    "use engine::stock::valued_registers;\n\
                     fn post(ctx: &ReadCtx) {\n\
                     ctx.port::<dyn engine::ports::DebtSettlement>();\n\
                     ctx.service::<dyn CostingProvider>();\n\
                     ctx.port::<dyn engine::ports::Staffing>();\n\
                     ctx.port::<dyn engine::ports::Staffing>();\n\
                     ctx.port::<dyn Own>();\n\
                     ctx.port();\n\
                     engine::stock::stock_card(app, &o, f, t, &w, &i);\n\
                     valued_registers(app);\n\
                     }\n\
                     fn register(m: &mut ModuleBuilder) { m.contribute::<dyn Own>(Arc::new(O)); }\n",
                ),
                // A contribution excuses reading the same `Optional` point, but not a `Many` point.
                (
                    "mod-b",
                    "q.rs",
                    "use engine::cash::{OrderKind, require_order_number};\n\
                     fn q(ctx: &ReadCtx) { require_order_number(ctx, o, k, d); ctx.contributions::<Patches>(); }\n\
                     fn r(m: &mut ModuleBuilder) {\n\
                     m.contribute::<engine::cash::CashOrderSeries>(Arc::new(S));\n\
                     m.contribute::<engine::app::Patches>(Arc::new(P));\n\
                     }\n",
                ),
                // A verb of another arity does not declare the reading.
                (
                    "mod-c",
                    "lib.rs",
                    "fn manifest() -> Manifest { Manifest::new(\"c\", \"C\").uses::<Totals>() }\n\
                     fn q(ctx: &ReadCtx) { ctx.app().provides::<dyn Totals>(); }\n",
                ),
            ],
        );
        let found = run(&input).unwrap();
        let keys: Vec<&str> = found.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            vec![
                "mod-a -> ?",
                "mod-a -> Staffing",
                "mod-a -> ValuedRegisters",
                "mod-b -> Patches",
                "mod-c -> Totals",
                "mod-d -> FormAreas",
            ]
        );
        assert_eq!(
            found["mod-d -> FormAreas"].at,
            vec![
                "modules/d/backend/src/lib.rs:3 via regforms::registry::area_of (declare `gathers`)"
            ]
        );
        let staffing = &found["mod-a -> Staffing"];
        assert_eq!(staffing.count, None);
        assert_eq!(
            staffing.at,
            vec![
                "modules/a/backend/src/docs.rs:5 (declare `uses`)",
                "modules/a/backend/src/docs.rs:6 (declare `uses`)"
            ]
        );
        assert_eq!(
            found["mod-a -> ValuedRegisters"].at,
            vec!["modules/a/backend/src/docs.rs:10 via valued_registers (declare `gathers`)"]
        );
    }

    #[test]
    fn the_points_have_unique_names_and_the_helpers_exist() {
        let core = core();
        let registry = registry();
        let base = vec![krate("engine"), krate("print"), krate("regforms")];
        // The table of the fake core is complete.
        let ok = input(
            base.clone(),
            &[
                ("engine", "points.rs", core.as_str()),
                ("regforms", "registry.rs", registry.as_str()),
            ],
        );
        let points = points(&ok).unwrap();
        assert_eq!(points["Staffing"].arity, Arity::Optional);
        assert_eq!(points["Patches"].arity, Arity::Many);
        assert_eq!(points["Totals"].arity, Arity::One);
        assert_eq!(
            points["CostingProvider"].at,
            "engine/crates/engine/src/points.rs:3"
        );
        assert!(run(&ok).unwrap().is_empty());
        // Two points with one last segment.
        let twice = input(
            base.clone(),
            &[
                ("engine", "points.rs", core.as_str()),
                ("regforms", "registry.rs", registry.as_str()),
                (
                    "print",
                    "samples.rs",
                    "pub struct Staffing; impl Point for Staffing { type Arity = Many; }\n",
                ),
            ],
        );
        let err = run(&twice).unwrap_err();
        assert!(
            err.contains(
                "`Staffing`: engine/crates/engine/src/points.rs:1 and engine/crates/print/src/samples.rs:1"
            ),
            "{err}"
        );
        // A helper that the core does not define.
        let stale = core.replace("pub fn stock_card() {}", "");
        let gone = input(
            base.clone(),
            &[
                ("engine", "points.rs", stale.as_str()),
                ("regforms", "registry.rs", registry.as_str()),
            ],
        );
        let err = run(&gone).unwrap_err();
        assert!(
            err.contains("`stock_card`: the core defines no such function"),
            "{err}"
        );
        // A helper of regforms looked up in the file of its module, not anywhere in the crate.
        let moved = input(
            base,
            &[
                ("engine", "points.rs", core.as_str()),
                ("regforms", "lib.rs", registry.as_str()),
            ],
        );
        let err = run(&moved).unwrap_err();
        assert!(
            err.contains("`regforms::registry::find`: the core defines no such function"),
            "{err}"
        );
    }

    #[test]
    fn test_code_is_not_scanned() {
        // Like mod-closing/src/ports/income_statement.rs: a test module contributes to the point
        // the crate requires, and a test looks up a point the manifest does not name.
        let input = input(
            vec![krate("mod-a")],
            &[
                (
                    "mod-a",
                    "ports/totals.rs",
                    "pub fn totals(ctx: &ReadCtx) { ctx.service::<dyn Totals>(); }\n\
                     #[cfg(test)]\n\
                     mod tests {\n\
                     fn register(m: &mut ModuleBuilder) { m.contribute::<dyn Totals>(Arc::new(Z)); }\n\
                     fn t(ctx: &ReadCtx) { ctx.port::<dyn Other>(); }\n\
                     }\n",
                ),
                (
                    "mod-a",
                    "lib.rs",
                    "fn manifest() -> Manifest { Manifest::new(\"a\", \"A\").requires::<dyn Totals>() }\n\
                     #[cfg(test)]\n\
                     fn helper(ctx: &ReadCtx) { ctx.port::<dyn Hidden>(); }\n",
                ),
            ],
        );
        assert!(run(&input).unwrap().is_empty());
        // Without the declaration the contribution under #[cfg(test)] does not excuse the lookup.
        let bare = crate::checks::fake::input(
            vec![krate("mod-a")],
            &[(
                "mod-a",
                "ports/totals.rs",
                "pub fn totals(ctx: &ReadCtx) { ctx.service::<dyn Totals>(); }\n\
                 #[cfg(test)]\n\
                 mod tests { fn r(m: &mut ModuleBuilder) { m.contribute::<dyn Totals>(Arc::new(Z)); } }\n",
            )],
        );
        let keys: Vec<String> = run(&bare).unwrap().into_keys().collect();
        assert_eq!(keys, vec!["mod-a -> Totals"]);
    }
}
