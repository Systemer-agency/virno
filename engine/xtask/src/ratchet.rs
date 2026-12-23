//! Ratchet allowlists: `ce/engine/xtask/allow/<check>.txt` lists the accepted violations of a
//! check. A violation that is not listed fails; so does an entry that no longer occurs, or a
//! count that changed in either direction, so the lists only shrink and stay exact.
//!
//! A line is `<key> [<count>]  [# reason]`: the key of the finding (a path, a crate, an edge),
//! the count for counted findings.

use std::collections::BTreeMap;
use std::fmt::Write as _;

/// The fully converted crates and layers, each with its zone. No allowlist of `check-deps` holds an
/// entry for them, and `--write-allowlists` never writes one (with or without a `*_ALLOW_GROWTH`).
/// A violation there is fixed or declared at the place that owns it (`// saturate: <why>`,
/// `// not-a-norm: <kind>: <why>`, an `#[expect(…, reason)]`).
pub const ZERO_TOLERANCE: &[(&str, &str)] = &[
    // the other modules
    ("mod-assets", "modules"),
    ("mod-cash", "modules"),
    ("mod-consignment", "modules"),
    ("mod-demo", "modules"),
    ("mod-finance", "modules"),
    ("mod-fop", "modules"),
    ("mod-fuel", "modules"),
    ("mod-localtax", "modules"),
    ("mod-migration", "modules"),
    ("mod-production", "modules"),
    ("mod-template", "modules"),
    // The closing and the statements.
    ("mod-closing", "closing"),
    ("mod-statements", "closing"),
    // The crate `kernel` and the layer `engine::accounting`. The latter is a path prefix without
    // `crates/`; the platform of the same crate belongs to the platform zone.
    ("kernel", "core"),
    ("engine/src/accounting/", "core"),
    // mod-payroll (with its area «Кадри», src/hr)
    ("mod-payroll", "payroll"),
    // trade, inventory, retail, VAT
    ("mod-inventory", "trade"),
    ("mod-retail", "trade"),
    ("mod-trade", "trade"),
    ("mod-vat", "trade"),
    // The crates of the platform and the layer engine::platform (a path of a crate).
    ("channel", "platform"),
    ("channel-mcp", "platform"),
    ("engine/src/platform/", "platform"),
    ("mcp-protocol", "platform"),
    ("print", "platform"),
    ("regforms", "platform"),
    ("report-builder", "platform"),
    ("rpc-kit", "platform"),
    ("server", "platform"),
    ("store", "platform"),
    ("uk-words", "platform"),
];

/// Folders of a [`ZERO_TOLERANCE`] zone that are converted in a second step, after other work that
/// rewrites them now. This is a schedule for the zone, not a list of violations: their keys stay in
/// the allowlists until then.
pub const ZERO_TOLERANCE_LATER: &[(&str, &str)] = &[
    ("engine/src/platform/analytics/", "platform, second step"),
    ("engine/src/platform/ledger/", "platform, second step"),
    ("report-builder/src/filter.rs", "platform, second step"),
];

/// The zone of [`ZERO_TOLERANCE`] that owns an allowlist key. It is decided by the file of the key
/// (`modules/cash/backend/src/…`; under a path prefix such as
/// `engine/crates/engine/src/accounting/…`, the zone of that prefix; a file in a folder of
/// [`ZERO_TOLERANCE_LATER`] belongs to none yet), and otherwise by the first segment of the key
/// that names a crate (`mod-cash`, `mod-cash -> mod-vat`).
pub fn zero_zone(key: &str) -> Option<&'static str> {
    // The file in a key, wherever it stands, is its source: `table <file> -> <owner>`
    // (foreign-sql), `deep <from>-><to> <file>` (area-refs, whose areas belong to the file's crate
    // and are not crates).
    let path = key.split_whitespace().find_map(crate::workspace::in_crates);
    if let Some(path) = path.as_deref() {
        if ZERO_TOLERANCE_LATER
            .iter()
            .any(|(p, _)| path.starts_with(p))
        {
            return None;
        }
        if let Some((_, by)) = ZERO_TOLERANCE
            .iter()
            .find(|(place, _)| place.contains('/') && path.starts_with(place))
        {
            return Some(by);
        }
        let krate = path.split('/').next()?;
        return ZERO_TOLERANCE
            .iter()
            .find(|(k, _)| *k == krate)
            .map(|(_, by)| *by);
    }
    // An edge without a file (`<from> -> <to>` of deps, `<crate> -> <Point>` of ports) belongs to
    // its source: the target does not put a key of an unconverted crate into a zone.
    let key = key.split_once("->").map_or(key, |(source, _)| source);
    let first = key
        .split(|c: char| c.is_whitespace() || c == '/')
        .find(|seg| seg.starts_with("mod-") || ZERO_TOLERANCE.iter().any(|(k, _)| k == seg))?;
    ZERO_TOLERANCE
        .iter()
        .find(|(k, _)| *k == first)
        .map(|(_, by)| *by)
}
/// What a check found under one key.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Finding {
    /// `None` for a presence finding (an edge, a file), the number of occurrences otherwise.
    pub count: Option<u64>,
    /// Where (`path:line …`), for the report of a failing key.
    pub at: Vec<String>,
}

pub type Findings = BTreeMap<String, Finding>;

/// Adds one occurrence of a counted finding.
pub fn count(findings: &mut Findings, key: impl Into<String>, at: impl Into<String>) {
    let f = findings.entry(key.into()).or_default();
    f.count = Some(f.count.unwrap_or(0) + 1);
    f.at.push(at.into());
}

/// Sets a counted finding to a value (line counts).
pub fn set_count(findings: &mut Findings, key: impl Into<String>, n: u64, at: impl Into<String>) {
    findings.insert(
        key.into(),
        Finding {
            count: Some(n),
            at: vec![at.into()],
        },
    );
}

/// Adds a presence finding.
pub fn flag(findings: &mut Findings, key: impl Into<String>, at: impl Into<String>) {
    findings.entry(key.into()).or_default().at.push(at.into());
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub count: Option<u64>,
    pub reason: Option<String>,
}

pub type Allowlist = BTreeMap<String, Entry>;

pub fn parse(text: &str) -> Result<Allowlist, String> {
    let mut out = Allowlist::new();
    for (n, line) in text.lines().enumerate() {
        let (body, reason) = match line.split_once('#') {
            Some((b, r)) => (b, Some(r.trim().to_string()).filter(|r| !r.is_empty())),
            None => (line, None),
        };
        let words: Vec<&str> = body.split_whitespace().collect();
        let Some((last, rest)) = words.split_last() else {
            continue;
        };
        let (key, count) = match last.parse::<u64>() {
            Ok(c) if !rest.is_empty() => (rest.join(" "), Some(c)),
            _ => (words.join(" "), None),
        };
        if out.insert(key.clone(), Entry { count, reason }).is_some() {
            return Err(format!("line {}: `{key}` is listed twice", n + 1));
        }
    }
    Ok(out)
}

/// The allowlist file for the findings, keeping the reasons of the entries that remain.
pub fn render(header: &str, findings: &Findings, old: &Allowlist) -> String {
    let mut out = String::new();
    for line in header.lines() {
        if line.is_empty() {
            out.push_str("#\n");
        } else {
            let _ = writeln!(out, "# {line}");
        }
    }
    for (key, f) in findings {
        let mut line = key.clone();
        if let Some(c) = f.count {
            let _ = write!(line, " {c}");
        }
        if let Some(reason) = old.get(key).and_then(|e| e.reason.as_deref()) {
            let _ = write!(line, "  # {reason}");
        }
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

/// The findings to write for a list that only shrinks. A count is lowered and a key is dropped
/// freely, but a new or grown key keeps its allowed state (a new key is left out, a grown count
/// stays at the allowed one), unless `growth` says why: then the key is written with the reason
/// `growth: <why>`. Returns the findings to render, the allowlist with the reasons, and the keys
/// held back.
pub fn shrink_only(
    findings: Findings,
    mut old: Allowlist,
    growth: Option<&str>,
) -> (Findings, Allowlist, Vec<String>) {
    let mut out = Findings::new();
    let mut held = Vec::new();
    for (key, f) in findings {
        let allowed = old.get(&key).map(|e| e.count);
        let grew = match (allowed, f.count) {
            (None, _) => true,
            (Some(Some(a)), Some(n)) => n > a,
            (Some(None), Some(_)) => true,
            (Some(_), None) => false,
        };
        if !grew {
            out.insert(key, f);
            continue;
        }
        match growth {
            Some(why) => {
                old.insert(
                    key.clone(),
                    Entry {
                        count: f.count,
                        reason: Some(format!("growth: {why}")),
                    },
                );
                out.insert(key, f);
            }
            None => {
                if let Some(Some(a)) = allowed {
                    out.insert(
                        key.clone(),
                        Finding {
                            count: Some(a),
                            at: f.at,
                        },
                    );
                }
                held.push(key);
            }
        }
    }
    (out, old, held)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// A violation that is not in the allowlist.
    New { key: String, finding: Finding },
    /// A counted violation above its allowed count.
    Grew {
        key: String,
        allowed: u64,
        finding: Finding,
    },
    /// A counted violation below its allowed count: lower the entry.
    Lowered { key: String, allowed: u64, now: u64 },
    /// An entry that no longer occurs: remove it.
    Stale { key: String },
}

pub fn compare(findings: &Findings, allow: &Allowlist) -> Vec<Problem> {
    let mut out = Vec::new();
    for (key, f) in findings {
        let Some(entry) = allow.get(key) else {
            out.push(Problem::New {
                key: key.clone(),
                finding: f.clone(),
            });
            continue;
        };
        match (f.count, entry.count) {
            (Some(now), Some(allowed)) if now > allowed => out.push(Problem::Grew {
                key: key.clone(),
                allowed,
                finding: f.clone(),
            }),
            (Some(now), Some(allowed)) if now < allowed => out.push(Problem::Lowered {
                key: key.clone(),
                allowed,
                now,
            }),
            (Some(_), None) => out.push(Problem::Grew {
                key: key.clone(),
                allowed: 0,
                finding: f.clone(),
            }),
            (None, Some(_)) => out.push(Problem::Stale { key: key.clone() }),
            _ => {}
        }
    }
    for key in allow.keys() {
        if !findings.contains_key(key) {
            out.push(Problem::Stale { key: key.clone() });
        }
    }
    out
}

/// One problem as report lines (at most `max_at` locations).
pub fn describe(p: &Problem, file: &str, max_at: usize) -> Vec<String> {
    let at = |f: &Finding| -> Vec<String> {
        let mut v: Vec<String> =
            f.at.iter()
                .take(max_at)
                .map(|a| format!("      {a}"))
                .collect();
        if f.at.len() > max_at {
            v.push(format!("      … and {} more", f.at.len() - max_at));
        }
        v
    };
    match p {
        Problem::New { key, finding } => {
            let mut v = vec![match finding.count {
                Some(c) => format!("  NEW    {key} ({c}): not in {file}"),
                None => format!("  NEW    {key}: not in {file}"),
            }];
            v.extend(at(finding));
            v
        }
        Problem::Grew {
            key,
            allowed,
            finding,
        } => {
            let mut v = vec![format!(
                "  GREW   {key}: {} > {allowed} allowed by {file}",
                finding.count.unwrap_or(0)
            )];
            v.extend(at(finding));
            v
        }
        Problem::Lowered { key, allowed, now } => vec![format!(
            "  LOWER  {key}: {now} < {allowed} — good, now lower the count in {file}"
        )],
        Problem::Stale { key } => vec![format!(
            "  STALE  {key}: no longer occurs — stale allowlist entry, remove it from {file}"
        )],
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_key_of_a_converted_crate_is_in_its_zone() {
        assert_eq!(
            super::zero_zone("modules/cash/backend/src/x.rs"),
            Some("modules")
        );
        assert_eq!(super::zero_zone("mod-fuel"), Some("modules"));
        // An edge belongs to its source crate: an edge of a crate not converted yet
        // (`golden-tests`) is in no zone, regardless of its target. `server` and `store` belong to
        // the platform zone.
        assert_eq!(super::zero_zone("golden-tests -> mod-cash"), None);
        assert_eq!(super::zero_zone("server -> mod-cash"), Some("platform"));
        assert_eq!(super::zero_zone("store -> kernel"), Some("platform"));
        assert_eq!(
            super::zero_zone("golden-tests -> mod-cash dev feature test-stubs"),
            None
        );
        assert_eq!(
            super::zero_zone("table ../qa/crates/golden-tests/src/a.rs -> mod-cash"),
            None
        );
        assert_eq!(
            super::zero_zone("table engine/crates/server/src/a.rs -> mod-cash"),
            Some("platform")
        );
        assert_eq!(
            super::zero_zone("table modules/cash/backend/src/a.rs -> mod-vat"),
            Some("modules")
        );
        assert_eq!(
            super::zero_zone("deep golden-tests->mod-cash ../qa/crates/golden-tests/src/a.rs"),
            None
        );
        assert_eq!(
            super::zero_zone("deep mod-cash->server modules/cash/backend/src/a.rs"),
            Some("modules")
        );
        assert_eq!(super::zero_zone("mod-cash -> AreaPoint"), Some("modules"));
        // In area-refs, `deep <from>-><to> <file>`, the areas belong to the file's crate.
        assert_eq!(
            super::zero_zone("deep payroll->hr modules/payroll/backend/src/payroll/calc/mod.rs"),
            Some("payroll")
        );
        assert_eq!(
            super::zero_zone("deep fx->settlements engine/crates/engine/src/accounting/fx/mod.rs"),
            Some("core")
        );
        // A folder of the second step of the platform zone.
        assert_eq!(
            super::zero_zone("deep ledger->rpc engine/crates/engine/src/platform/ledger/gl.rs"),
            None
        );
        assert_eq!(super::zero_zone("mod-closing"), Some("closing"));
        assert_eq!(
            super::zero_zone("modules/statements/backend/src/x.rs"),
            Some("closing")
        );
        assert_eq!(super::zero_zone("engine/crates/engine/src/a.rs"), None);
        assert_eq!(
            super::zero_zone("engine/crates/kernel/src/x.rs"),
            Some("core")
        );
        assert_eq!(
            super::zero_zone("json engine/crates/engine/src/accounting/a.rs"),
            Some("core")
        );
        // An edge belongs to its source crate.
        assert_eq!(super::zero_zone("mod-cash -> kernel"), Some("modules"));
        assert_eq!(super::zero_zone("mod-cash -> mod-closing"), Some("modules"));
        assert_eq!(super::zero_zone("mod-cash -> mod-payroll"), Some("modules"));
        assert_eq!(super::zero_zone("mod-cash -> mod-vat"), Some("modules"));
        assert_eq!(super::zero_zone("mod-vat -> mod-cash"), Some("trade"));
        assert_eq!(
            super::zero_zone("modules/payroll/backend/src/x.rs"),
            Some("payroll")
        );
        assert_eq!(super::zero_zone("mod-payroll"), Some("payroll"));
        assert_eq!(
            super::zero_zone("modules/vat/backend/src/x.rs"),
            Some("trade")
        );
        assert_eq!(super::zero_zone("mod-trade"), Some("trade"));
        // A zone that is a path of a crate, and its folders of the second step.
        assert_eq!(
            super::zero_zone("engine/crates/engine/src/platform/api/x.rs"),
            Some("platform")
        );
        assert_eq!(
            super::zero_zone("json engine/crates/engine/src/platform/catalog.rs"),
            Some("platform")
        );
        assert_eq!(
            super::zero_zone("engine/crates/engine/src/platform/ledger/gl.rs"),
            None
        );
        assert_eq!(
            super::zero_zone("engine/crates/server/src/x.rs"),
            Some("platform")
        );
        // The crate of the path, not a folder named like a crate (`print` is of the platform zone).
        assert_eq!(
            super::zero_zone("engine/crates/engine/src/accounting/print/x.rs"),
            Some("core")
        );
        assert_eq!(
            super::zero_zone("modules/vat/backend/src/print/x.rs"),
            Some("trade")
        );
        assert_eq!(
            super::zero_zone("engine/crates/engine/src/print/x.rs"),
            None
        );
    }
    use super::*;

    fn findings(items: &[(&str, Option<u64>)]) -> Findings {
        items
            .iter()
            .map(|(k, c)| {
                (
                    k.to_string(),
                    Finding {
                        count: *c,
                        at: vec![format!("{k}:1")],
                    },
                )
            })
            .collect()
    }

    #[test]
    fn parse_reads_keys_counts_and_reasons() {
        let a = parse(
            "# header\n\nmod-a -> mod-b normal  # port in wave 3\nengine/crates/x/src/a.rs 12\n",
        )
        .unwrap();
        assert_eq!(
            a["mod-a -> mod-b normal"],
            Entry {
                count: None,
                reason: Some("port in wave 3".into())
            }
        );
        assert_eq!(a["engine/crates/x/src/a.rs"].count, Some(12));
        assert!(parse("a 1\na 2\n").is_err());
    }

    #[test]
    fn new_grown_lowered_and_stale_entries_fail() {
        let allow = parse("kept\ngone\nsame.rs 3\nmore.rs 3\nless.rs 3\n").unwrap();
        let found = findings(&[
            ("kept", None),
            ("fresh", None),
            ("same.rs", Some(3)),
            ("more.rs", Some(4)),
            ("less.rs", Some(2)),
        ]);
        let problems = compare(&found, &allow);
        let kinds: Vec<String> = problems
            .iter()
            .map(|p| match p {
                Problem::New { key, .. } => format!("new {key}"),
                Problem::Grew { key, .. } => format!("grew {key}"),
                Problem::Lowered { key, .. } => format!("lowered {key}"),
                Problem::Stale { key } => format!("stale {key}"),
            })
            .collect();
        assert_eq!(
            kinds,
            vec!["new fresh", "lowered less.rs", "grew more.rs", "stale gone"]
        );
    }

    #[test]
    fn a_shrink_only_rewrite_never_grows_without_a_reason() {
        let old = parse("a.rs 5  # data\nb.rs 2\ngone.rs 1\n").unwrap();
        let found = findings(&[("a.rs", Some(3)), ("b.rs", Some(4)), ("new.rs", Some(1))]);
        let (kept, reasons, held) = shrink_only(found.clone(), old.clone(), None);
        assert_eq!(held, vec!["b.rs".to_string(), "new.rs".to_string()]);
        assert_eq!(
            render("h", &kept, &reasons),
            "# h\na.rs 3  # data\nb.rs 2\n"
        );
        let (kept, reasons, held) = shrink_only(found, old, Some("a new form"));
        assert!(held.is_empty());
        assert_eq!(
            render("h", &kept, &reasons),
            "# h\na.rs 3  # data\nb.rs 4  # growth: a new form\nnew.rs 1  # growth: a new form\n"
        );
    }

    #[test]
    fn render_round_trips_and_keeps_reasons() {
        let old = parse("a.rs 5  # data table\nb.rs 1\n").unwrap();
        let found = findings(&[("a.rs", Some(4)), ("c.rs", None)]);
        let text = render("Allowlist of x.\n\nSecond paragraph.", &found, &old);
        assert_eq!(
            text,
            "# Allowlist of x.\n#\n# Second paragraph.\na.rs 4  # data table\nc.rs\n"
        );
        let back = parse(&text).unwrap();
        assert!(compare(&found, &back).is_empty());
    }
}
