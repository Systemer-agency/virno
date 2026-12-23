//! `area-refs`: the boundary between the areas of a big module inside its crate. `mod-payroll`
//! keeps «Кадри» (`src/hr`) and «Зарплата» (`src/payroll`) in one crate. The number of references
//! across the boundary may only go down, so no new mixed code appears, and a split, if ever needed,
//! is half done.
//!
//! A reference is a path from a file of one area into another area of the same crate, in code
//! compiled outside tests: `crate::hr::…` in `src/payroll/**` and `crate::payroll::…` in
//! `src/hr/**`, both in a `use` and as a full path in code. A `use` group counts each of its leaves
//! (`use crate::hr::{model::Employee, queries::timeline}` is two references). There are two kinds:
//!
//! * `deep`: the path goes into a folder or a file of the other area (`crate::hr::queries::…`,
//!   `crate::hr::model::Employee`), so it knows how that area is built. Narrow facades in
//!   `hr/mod.rs` and `payroll/mod.rs` bring these to 0. A namespace the facade re-exports whole
//!   (`pub(crate) use domain::rules;` → `crate::payroll::rules`) counts as a folder too: a path
//!   that continues into a file or a folder of it (`crate::payroll::rules::average::…`) is `deep`,
//!   as is such a path through the name that a `use` in the file binds to the namespace
//!   (`use crate::payroll::rules;` … `rules::average::split_by_days_t`). An item the namespace
//!   itself provides (`crate::payroll::rules::PspSize`, `rules::psp_right`) is `facade`;
//! * `facade`: the path names an item of the area's `mod.rs` (`crate::hr::Employee`, once the
//!   facade re-exports it there), the public face of the area. It is not a finding (no list of
//!   violations): what one area gives the other is declared where it is owned, in the
//!   `pub(crate) use` items of the area's `mod.rs`, each group with its reason (the module guide,
//!   «Межа між областями»), so a new item of the facade is a reviewed change to that file, not a
//!   line of a list.
//!
//! [`BOUNDED`] lists the crates and areas; the areas themselves are `module_tree::AREAS`. Only
//! `deep` references are findings, with zero tolerance. Key: `deep <from>-><to> <file>`, count.

use std::collections::{BTreeMap, BTreeSet};

use crate::checks::module_tree::AREAS;
use crate::lexer::{Tok, Token};
use crate::ratchet::{Findings, count};
use crate::workspace::Input;

/// The crates whose areas are bounded by this check (a subset of the crates of `AREAS`).
pub const BOUNDED: &[&str] = &["mod-payroll"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Deep,
    Facade,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Deep => "deep",
            Kind::Facade => "facade",
        }
    }
}

/// One path from an area into another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AreaRef {
    pub path: String,
    pub line: u32,
    pub from: String,
    pub to: String,
    pub kind: Kind,
    /// The path after `crate::` (`hr::queries::timeline`).
    pub target: String,
}

fn punct(toks: &[Token], i: usize, c: char) -> bool {
    toks.get(i).is_some_and(|t| t.is_punct(c))
}

fn path_sep(toks: &[Token], i: usize) -> bool {
    punct(toks, i, ':') && punct(toks, i + 1, ':')
}

/// One leaf of a path tree: its segments, its line (0 if unknown) and the name an `as` gives it.
type Leaf = (Vec<String>, u32, Option<String>);

/// The paths that start at the `crate::` at `toks[i]` (the identifier `crate`), each as its
/// segments after `crate`, with its line: a plain path gives one, and a `use` group gives one for
/// each of its leaves.
fn paths_from(toks: &[Token], i: usize) -> Vec<Leaf> {
    let mut out = Vec::new();
    if path_sep(toks, i + 1) {
        leaves(toks, i + 3, Vec::new(), &mut out);
    }
    out
}

/// The leaves of the path tree that starts at `toks[j]` under `prefix`.
fn leaves(toks: &[Token], mut j: usize, mut prefix: Vec<String>, out: &mut Vec<Leaf>) {
    loop {
        let Some(t) = toks.get(j) else {
            if !prefix.is_empty() {
                out.push((prefix, 0, None));
            }
            return;
        };
        match &t.tok {
            Tok::Ident(w) => {
                prefix.push(w.clone());
                let line = t.line;
                if path_sep(toks, j + 1) {
                    j += 3;
                    continue;
                }
                let alias = toks
                    .get(j + 1)
                    .filter(|a| a.is_ident("as"))
                    .and_then(|_| toks.get(j + 2))
                    .and_then(Token::ident)
                    .map(str::to_string);
                out.push((prefix, line, alias));
                return;
            }
            Tok::Punct('{') => {
                // A `use` group: each comma-separated subtree.
                let end = crate::lexer::skip_group(toks, j);
                let mut k = j + 1;
                while k < end.saturating_sub(1) {
                    leaves(toks, k, prefix.clone(), out);
                    // To the next `,` of this group.
                    let mut depth = 0usize;
                    while k < end.saturating_sub(1) {
                        match toks[k].tok {
                            Tok::Punct('{') => depth += 1,
                            Tok::Punct('}') => depth = depth.saturating_sub(1),
                            Tok::Punct(',') if depth == 0 => break,
                            _ => {}
                        }
                        k += 1;
                    }
                    k += 1;
                }
                return;
            }
            // `crate::hr::*`, `crate::hr::<…>`: the path ends here
            _ => {
                if !prefix.is_empty() {
                    out.push((prefix, t.line, None));
                }
                return;
            }
        }
    }
}

/// The namespaces that the facade of each area re-exports whole, with their contents:
/// `(area, name)` → the files and folders in the folder of the namespace (`("payroll", "rules")` →
/// `average`, `taxes`, … of `payroll/domain/rules/`). They are read from the `use` declarations of
/// the area's `mod.rs`; a re-exported item or a file module without a folder is not a namespace.
fn namespaces(
    units: &[crate::workspace::Unit],
    src: &str,
    areas: &[&str],
) -> BTreeMap<(String, String), BTreeSet<String>> {
    let rels: Vec<&str> = units
        .iter()
        .filter_map(|u| u.path.strip_prefix(src))
        .collect();
    let mut out = BTreeMap::new();
    for area in areas {
        let facade = format!("{area}/mod.rs");
        let Some(u) = units
            .iter()
            .find(|u| u.path.strip_prefix(src) == Some(facade.as_str()))
        else {
            continue;
        };
        for (i, t) in u.code.iter().enumerate() {
            if !t.is_ident("use") {
                continue;
            }
            let mut found = Vec::new();
            leaves(&u.code, i + 1, Vec::new(), &mut found);
            for (mut segs, _, alias) in found {
                if segs.first().is_some_and(|s| s == "self") {
                    segs.remove(0);
                }
                // `use calc::average::{self, …}` re-exports `average`
                if segs.last().is_some_and(|s| s == "self") {
                    segs.pop();
                }
                let Some(name) = alias.or_else(|| segs.last().cloned()) else {
                    continue;
                };
                let dir = format!("{area}/{}/", segs.join("/"));
                let children: BTreeSet<String> = rels
                    .iter()
                    .filter_map(|r| r.strip_prefix(&dir))
                    .filter_map(|r| r.split('/').next())
                    .filter(|c| *c != "mod.rs")
                    .map(|c| c.trim_end_matches(".rs").to_string())
                    .collect();
                if !children.is_empty() {
                    out.insert((area.to_string(), name), children);
                }
            }
        }
    }
    out
}

/// Every reference between the areas of the [`BOUNDED`] crates.
pub fn area_refs(input: &Input) -> Vec<AreaRef> {
    let mut out = Vec::new();
    for (krate, areas) in AREAS.iter().filter(|(c, _)| BOUNDED.contains(c)) {
        let Some(c) = input.krate(krate) else {
            continue;
        };
        let src = format!("{}/src/", c.dir);
        // Collects the folders and files of each area, which a deep path goes into.
        let mut children: BTreeSet<(String, String)> = BTreeSet::new();
        for u in input.units(krate) {
            let Some(rel) = u.path.strip_prefix(&src) else {
                continue;
            };
            let mut parts = rel.split('/');
            if let (Some(area), Some(child)) = (parts.next(), parts.next())
                && areas.contains(&area)
                && child != "mod.rs"
            {
                children.insert((area.to_string(), child.trim_end_matches(".rs").to_string()));
            }
        }
        let spaces = namespaces(input.units(krate), &src, areas);
        // A path into a file or a folder of a namespace of the facade.
        let into_space = |to: &str, space: &str, next: Option<&str>| {
            next.is_some_and(|n| {
                spaces
                    .get(&(to.to_string(), space.to_string()))
                    .is_some_and(|c| c.contains(n))
            })
        };
        for u in input.units(krate) {
            let Some(rel) = u.path.strip_prefix(&src) else {
                continue;
            };
            let Some(from) = rel.split('/').next().filter(|a| areas.contains(a)) else {
                continue;
            };
            if !rel.contains('/') {
                continue;
            }
            // The names the file binds to a namespace of another area: name → (area, namespace).
            let mut bound: BTreeMap<String, (String, String)> = BTreeMap::new();
            for (i, t) in u.code.iter().enumerate() {
                if !t.is_ident("crate") {
                    continue;
                }
                for (segs, line, alias) in paths_from(&u.code, i) {
                    let Some(to) = segs
                        .first()
                        .filter(|s| areas.contains(&s.as_str()) && *s != from)
                    else {
                        continue;
                    };
                    // `crate::hr` itself (`use crate::hr;`, `{self, …}`) opens the whole area
                    let deep = match segs.get(1) {
                        None => true,
                        Some(s) => {
                            s == "self"
                                || children.contains(&(to.clone(), s.clone()))
                                || into_space(to, s, segs.get(2).map(String::as_str))
                        }
                    };
                    // `use crate::payroll::rules;`, `{self, …}` of it, `… as r`
                    if let Some(space) = segs.get(1)
                        && spaces.contains_key(&(to.clone(), space.clone()))
                        && (segs.len() == 2 || (segs.len() == 3 && segs[2] == "self"))
                    {
                        bound.insert(
                            alias.unwrap_or_else(|| space.clone()),
                            (to.clone(), space.clone()),
                        );
                    }
                    out.push(AreaRef {
                        path: u.path.clone(),
                        line: if line == 0 { t.line } else { line },
                        from: from.to_string(),
                        to: to.clone(),
                        kind: if deep { Kind::Deep } else { Kind::Facade },
                        target: segs.join("::"),
                    });
                }
            }
            // `rules::average::…` through a bound name: the start of a path, not a segment of one
            for (i, t) in u.code.iter().enumerate() {
                let Some((to, space)) = t.ident().and_then(|n| bound.get(n)) else {
                    continue;
                };
                let continues = i >= 2 && path_sep(&u.code, i - 2);
                let next = u.code.get(i + 3).and_then(Token::ident);
                if continues || !path_sep(&u.code, i + 1) {
                    continue;
                }
                let Some(next) = next.filter(|n| into_space(to, space, Some(n))) else {
                    continue;
                };
                out.push(AreaRef {
                    path: u.path.clone(),
                    line: t.line,
                    from: from.to_string(),
                    to: to.clone(),
                    kind: Kind::Deep,
                    target: format!("{to}::{space}::{next}"),
                });
            }
        }
    }
    out
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    for r in area_refs(input)
        .into_iter()
        .filter(|r| r.kind == Kind::Deep)
    {
        count(
            &mut out,
            format!("{} {}->{} {}", r.kind.as_str(), r.from, r.to, r.path),
            format!("{}:{} crate::{}", r.path, r.line, r.target),
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fake::{input, krate};

    #[test]
    fn paths_between_the_areas_are_counted_by_direction_and_kind() {
        let input = input(
            vec![krate("mod-payroll")],
            &[
                (
                    "mod-payroll",
                    "payroll/calc/mod.rs",
                    "use crate::hr::queries::timeline::Timeline;\n\
                     use crate::hr::{model::Employee, queries::{absences, calendar::Calendar}};\n\
                     use crate::hr::Staffing;\n\
                     use crate::payroll::model::Accrual;\n\
                     use crate::setup::seed;\n\
                     fn f() { let x = crate::hr::model::Employee::load(); crate::hr::queries::absences::of(); }\n\
                     #[cfg(test)] mod tests { use crate::hr::model::Employee; }\n",
                ),
                (
                    "mod-payroll",
                    "hr/documents/vacation.rs",
                    "use crate::payroll::calc::average::{self, Average};\n",
                ),
                ("mod-payroll", "hr/model/mod.rs", "pub struct Employee;"),
                ("mod-payroll", "hr/queries/mod.rs", "pub mod timeline;"),
                (
                    "mod-payroll",
                    "hr/mod.rs",
                    "pub mod model; pub mod queries;",
                ),
                ("mod-payroll", "payroll/calc/average.rs", ""),
                // A shared file at the root of the crate is no area.
                (
                    "mod-payroll",
                    "setup/mod.rs",
                    "use crate::hr::model::Employee;",
                ),
                ("mod-payroll", "lib.rs", "pub mod hr; pub mod payroll;"),
            ],
        );
        let seen: Vec<String> = area_refs(&input)
            .iter()
            .map(|r| {
                format!(
                    "{} {}->{} :{} {}",
                    r.kind.as_str(),
                    r.from,
                    r.to,
                    r.line,
                    r.target
                )
            })
            .collect();
        assert_eq!(
            seen,
            vec![
                "deep payroll->hr :1 hr::queries::timeline::Timeline",
                "deep payroll->hr :2 hr::model::Employee",
                "deep payroll->hr :2 hr::queries::absences",
                "deep payroll->hr :2 hr::queries::calendar::Calendar",
                "facade payroll->hr :3 hr::Staffing",
                "deep payroll->hr :6 hr::model::Employee::load",
                "deep payroll->hr :6 hr::queries::absences::of",
                "deep hr->payroll :1 payroll::calc::average::self",
                "deep hr->payroll :1 payroll::calc::average::Average",
            ]
        );
        let found = run(&input).unwrap();
        assert_eq!(
            found["deep payroll->hr modules/payroll/backend/src/payroll/calc/mod.rs"].count,
            Some(6)
        );
        // A path through the facade is the declared face of the area, not a finding.
        assert!(
            !found
                .contains_key("facade payroll->hr modules/payroll/backend/src/payroll/calc/mod.rs")
        );
        assert_eq!(
            found["deep hr->payroll modules/payroll/backend/src/hr/documents/vacation.rs"].count,
            Some(2)
        );
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn a_path_into_a_folder_of_a_namespace_of_the_facade_is_deep() {
        let input = input(
            vec![krate("mod-payroll")],
            &[
                (
                    "mod-payroll",
                    "payroll/mod.rs",
                    "pub mod domain; pub mod explain;\n\
                     pub(crate) use domain::rules;\n\
                     pub(crate) use explain::average as explain_average;\n\
                     pub(crate) use domain::rules::taxes::reasons::PSP_NOT_WAGE;\n",
                ),
                (
                    "mod-payroll",
                    "payroll/domain/rules/mod.rs",
                    "pub mod average; pub mod taxes; pub use average::*;",
                ),
                ("mod-payroll", "payroll/domain/rules/average.rs", ""),
                ("mod-payroll", "payroll/domain/rules/taxes.rs", ""),
                // A file module without a folder is no namespace.
                ("mod-payroll", "payroll/explain/average.rs", ""),
                (
                    "mod-payroll",
                    "hr/documents/vacation.rs",
                    "use crate::payroll::rules;\n\
                     use crate::payroll::rules::average::avg_reasons::AVG_BY_SALARY;\n\
                     use crate::payroll::{PSP_NOT_WAGE, explain_average};\n\
                     fn f() { rules::average_pay_t(); rules::average::split_by_days_t(); crate::payroll::rules::PspSize::Full; explain_average::lines(); }\n\
                     fn g() { other::rules::average::y(); }\n",
                ),
                (
                    "mod-payroll",
                    "hr/model/person.rs",
                    "use crate::payroll::rules::{self as r, PspSize};\n\
                     fn f() { r::taxes::zero_t(); r::psp_right(); rules::taxes::x(); }\n",
                ),
            ],
        );
        let seen: Vec<String> = area_refs(&input)
            .iter()
            .map(|r| {
                let file = r.path.rsplit('/').next().unwrap_or("");
                format!("{} {file}:{} {}", r.kind.as_str(), r.line, r.target)
            })
            .collect();
        assert_eq!(
            seen,
            vec![
                "facade vacation.rs:1 payroll::rules",
                "deep vacation.rs:2 payroll::rules::average::avg_reasons::AVG_BY_SALARY",
                "facade vacation.rs:3 payroll::PSP_NOT_WAGE",
                "facade vacation.rs:3 payroll::explain_average",
                "facade vacation.rs:4 payroll::rules::PspSize::Full",
                "deep vacation.rs:4 payroll::rules::average",
                "facade person.rs:1 payroll::rules::self",
                "facade person.rs:1 payroll::rules::PspSize",
                "deep person.rs:2 payroll::rules::taxes",
            ]
        );
    }

    #[test]
    fn crates_without_a_bounded_area_are_not_scanned() {
        let input = input(
            vec![krate("mod-vat")],
            &[("mod-vat", "invoices/x.rs", "use crate::vat_return::y::Z;")],
        );
        assert!(run(&input).unwrap().is_empty());
    }
}
