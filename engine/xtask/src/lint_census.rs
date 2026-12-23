//! `cargo xtask lint-census` measures the compiler rules of the workspace.
//!
//! The chosen rules are `deny` in `[workspace.lints]`, the rest (`indexing_slicing`,
//! `unused_results`, …) stay `allow`. This command runs clippy once with `-W <lint>` for each rule
//! (the flag comes after the levels of `[workspace.lints]`, so a `deny` becomes a warning and the
//! run does not stop at the first crate), reads the JSON messages and prints the count of every
//! rule per crate (`engine` per top module: `engine/accounting`, `engine/platform`, …), or the
//! places. A place under `#[expect]` / `#![allow]` is not counted, so the count of a `deny` rule is
//! what `clippy -D warnings` would reject: 0 in production code.
//!
//! ```text
//! cargo xtask lint-census                         the table: production code (--lib --bins)
//! cargo xtask lint-census --all-targets           … with the test targets
//! cargo xtask lint-census --crate mod-vat --locations
//! cargo xtask lint-census --crate kernel --crate store   (or --crate kernel,store)
//! cargo xtask lint-census --lint wildcard_enum_match_arm --locations
//! cargo xtask lint-census --from messages.json    read saved messages instead of running clippy
//! ```
//!
//! Production code means `--lib --bins`, where `#[cfg(test)]` modules are not compiled. With
//! `--all-targets`, the test code adds whatever `clippy.toml` does not exempt (`allow-*-in-tests`
//! covers `#[cfg(test)]` and `#[test]`, not the helpers of `tests/` crates).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};

use serde_json::Value;

use crate::workspace;

/// The rules measured: the main list first, then the narrower or extra rules weighed against
/// them. The name is clippy's (`clippy::` omitted) or rustc's.
pub const LINTS: &[&str] = &[
    // the main list
    "wildcard_enum_match_arm",
    "unwrap_used",
    "expect_used",
    "as_conversions",
    "indexing_slicing",
    "match_same_arms",
    "needless_pass_by_value",
    "unused_results",
    // narrower or extra
    "cast_possible_truncation",
    "cast_possible_wrap",
    "cast_sign_loss",
    "cast_lossless",
    "string_slice",
    "panic",
    "unreachable",
    "todo",
    "unimplemented",
    "let_underscore_must_use",
    "unused_result_ok",
    "match_wildcard_for_single_variants",
    // The exceptions themselves: every one needs a reason, and a single-place one is `#[expect]`.
    "allow_attributes_without_reason",
    "allow_attributes",
];

/// The rustc lints among [`LINTS`]; the rest are clippy's.
const RUSTC_LINTS: &[&str] = &["unused_results"];

/// One place a rule fires at.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Hit {
    pub lint: String,
    /// The crate, `engine/<top module>` for the engine.
    pub area: String,
    pub file: String,
    pub line: u64,
    pub column: u64,
    /// The highlighted source text (the first line of it).
    pub snippet: String,
}

struct Options {
    all_targets: bool,
    from: Option<String>,
    lints: Vec<String>,
    /// `--crate`, repeated or comma-separated; empty means every crate.
    areas: Vec<String>,
    locations: bool,
}

pub fn run(args: &[String]) -> Result<ExitCode, String> {
    let opts = parse_args(args)?;
    let root = workspace::backend_root();
    let text = match &opts.from {
        Some(file) => std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?,
        None => run_clippy(&root, opts.all_targets, &opts.lints)?,
    };
    let hits: Vec<Hit> = parse(&text, &root.to_string_lossy())
        .into_iter()
        .filter(|h| opts.lints.contains(&h.lint))
        .filter(|h| opts.areas.is_empty() || opts.areas.iter().any(|a| area_matches(&h.area, a)))
        .collect();
    if opts.locations {
        for h in &hits {
            println!(
                "{}:{}:{}  {}  {}",
                h.file,
                h.line,
                h.column,
                h.lint,
                h.snippet.trim()
            );
        }
        println!("{} place(s)", hits.len());
    } else {
        print!("{}", table(&hits, &opts.lints));
    }
    Ok(ExitCode::SUCCESS)
}

fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut opts = Options {
        all_targets: false,
        from: None,
        lints: LINTS.iter().map(|l| (*l).to_string()).collect(),
        areas: Vec::new(),
        locations: false,
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--all-targets" => opts.all_targets = true,
            "--locations" => opts.locations = true,
            "--from" => opts.from = Some(value(&mut it, a)?),
            "--crate" => opts.areas.extend(
                value(&mut it, a)?
                    .split(',')
                    .map(str::trim)
                    .filter(|c| !c.is_empty())
                    .map(str::to_string),
            ),
            "--lint" => {
                let list = value(&mut it, a)?;
                opts.lints = list
                    .split(',')
                    .map(|l| l.trim().trim_start_matches("clippy::").to_string())
                    .collect();
                if let Some(bad) = opts.lints.iter().find(|l| !LINTS.contains(&l.as_str())) {
                    return Err(format!(
                        "lint-census: `{bad}` is not measured; known: {}",
                        LINTS.join(", ")
                    ));
                }
            }
            other => return Err(format!("lint-census: unexpected argument `{other}`")),
        }
    }
    Ok(opts)
}

fn value<'a>(it: &mut impl Iterator<Item = &'a String>, flag: &str) -> Result<String, String> {
    it.next()
        .cloned()
        .ok_or_else(|| format!("lint-census: `{flag}` needs a value"))
}

/// `mod-vat` matches `mod-vat`; `engine` matches every `engine/<module>`.
fn area_matches(area: &str, wanted: &str) -> bool {
    area == wanted
        || area
            .strip_prefix(wanted)
            .is_some_and(|r| r.starts_with('/'))
}

fn run_clippy(root: &Path, all_targets: bool, lints: &[String]) -> Result<String, String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let mut cmd = Command::new(cargo);
    let _ = cmd
        .current_dir(root)
        .args(["clippy", "--workspace", "--message-format=json"]);
    if all_targets {
        let _ = cmd.arg("--all-targets");
    } else {
        let _ = cmd.args(["--lib", "--bins"]);
    }
    let _ = cmd.arg("--");
    for l in lints {
        let name = if RUSTC_LINTS.contains(&l.as_str()) {
            l.clone()
        } else {
            format!("clippy::{l}")
        };
        let _ = cmd.args(["-W", &name]);
    }
    let out = cmd
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("cargo clippy: {e}"))?;
    if !out.status.success() {
        return Err(format!("cargo clippy failed ({})", out.status));
    }
    String::from_utf8(out.stdout).map_err(|e| format!("cargo clippy output: {e}"))
}

/// The hits in the JSON messages of cargo, one per lint and place (a file compiled into several
/// targets reports the same place more than once).
pub fn parse(messages: &str, root: &str) -> Vec<Hit> {
    let mut seen = BTreeSet::new();
    let mut hits = Vec::new();
    for line in messages.lines() {
        let Ok(m) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if m["reason"] != "compiler-message" {
            continue;
        }
        let msg = &m["message"];
        let Some(code) = msg["code"]["code"].as_str() else {
            continue;
        };
        let lint = code.trim_start_matches("clippy::").to_string();
        let Some(span) = msg["spans"]
            .as_array()
            .and_then(|s| s.iter().find(|s| s["is_primary"] == true))
        else {
            continue;
        };
        let raw = span["file_name"].as_str().unwrap_or_default();
        let file = raw
            .strip_prefix(root)
            .map_or(raw, |r| r.trim_start_matches('/'))
            .to_string();
        let line_no = span["line_start"].as_u64().unwrap_or_default();
        let column = span["column_start"].as_u64().unwrap_or_default();
        if !seen.insert((lint.clone(), file.clone(), line_no, column)) {
            continue;
        }
        let area = area_of(&file).unwrap_or_else(|| package_of(&m));
        hits.push(Hit {
            lint,
            area,
            file,
            line: line_no,
            column,
            snippet: snippet(span),
        });
    }
    hits.sort();
    hits
}

/// The area of a file relative to the workspace `ce/`: `engine/crates/<name>/…` → `<name>`,
/// `engine/crates/engine/src/<module>/…` → `engine/<module>`, `modules/<m>/backend/…` → `mod-<m>`,
/// `../ee/crates/<name>/…` and `../qa/crates/<name>/…` → `<name>`, `engine/xtask/…` → `xtask`; a
/// file outside the workspace (generated into `OUT_DIR`) → `None`.
fn area_of(file: &str) -> Option<String> {
    let parts: Vec<&str> = file.split('/').collect();
    match parts.as_slice() {
        ["engine", "crates", "engine", "src", module, _, ..] => Some(format!("engine/{module}")),
        ["engine", "crates", "engine", "src", file] => {
            Some(format!("engine/{}", file.trim_end_matches(".rs")))
        }
        ["engine", "crates", name, ..] | ["..", "ee" | "qa", "crates", name, ..] => {
            Some((*name).to_string())
        }
        ["modules", module, "backend", ..] => Some(format!("mod-{module}")),
        ["engine", "xtask", ..] => Some("xtask".to_string()),
        _ => None,
    }
}

/// The package of a message (`path+file:///…/crates/regforms#0.13.1`, `…#name@0.13.1`), marked as
/// generated code.
fn package_of(m: &Value) -> String {
    let id = m["package_id"].as_str().unwrap_or_default();
    let tail = id.rsplit('/').next().unwrap_or(id);
    let name = tail.split(['#', '@']).next().unwrap_or(tail);
    format!("{name} (generated)")
}

fn snippet(span: &Value) -> String {
    let Some(first) = span["text"].as_array().and_then(|t| t.first()) else {
        return String::new();
    };
    let text = first["text"].as_str().unwrap_or_default();
    let from = first["highlight_start"].as_u64().unwrap_or(1);
    let to = first["highlight_end"].as_u64().unwrap_or(from);
    let chars: Vec<char> = text.chars().collect();
    let from = usize::try_from(from.saturating_sub(1)).unwrap_or(0);
    let to = usize::try_from(to.saturating_sub(1)).unwrap_or(from);
    chars
        .get(from..to.max(from).min(chars.len()))
        .map(|c| c.iter().collect())
        .unwrap_or_default()
}

/// A markdown table: a row per area (largest first), a column per rule with hits, and totals.
pub fn table(hits: &[Hit], lints: &[String]) -> String {
    if hits.is_empty() {
        return format!("0 places of {}\n", lints.join(", "));
    }
    let mut by_area: BTreeMap<&str, BTreeMap<&str, usize>> = BTreeMap::new();
    let mut by_lint: BTreeMap<&str, usize> = BTreeMap::new();
    for h in hits {
        *by_area
            .entry(&h.area)
            .or_default()
            .entry(&h.lint)
            .or_default() += 1;
        *by_lint.entry(&h.lint).or_default() += 1;
    }
    let cols: Vec<&str> = lints
        .iter()
        .map(String::as_str)
        .filter(|l| by_lint.contains_key(l))
        .collect();
    let mut rows: Vec<(&str, &BTreeMap<&str, usize>)> =
        by_area.iter().map(|(a, c)| (*a, c)).collect();
    rows.sort_by_key(|(a, c)| (std::cmp::Reverse(c.values().sum::<usize>()), *a));
    let mut out = format!("| crate | {} | total |\n", cols.join(" | "));
    out.push_str(&format!("|---|{}---:|\n", "---:|".repeat(cols.len())));
    for (area, counts) in rows {
        let cells: Vec<String> = cols
            .iter()
            .map(|l| counts.get(l).map_or(String::new(), usize::to_string))
            .collect();
        out.push_str(&format!(
            "| {area} | {} | {} |\n",
            cells.join(" | "),
            counts.values().sum::<usize>()
        ));
    }
    let totals: Vec<String> = cols.iter().map(|l| by_lint[l].to_string()).collect();
    out.push_str(&format!(
        "| **total** | {} | {} |\n",
        totals.join(" | "),
        hits.len()
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(code: &str, file: &str, line: u64, col: u64, package: &str) -> String {
        serde_json::json!({
            "reason": "compiler-message",
            "package_id": package,
            "message": {
                "code": {"code": code},
                "spans": [
                    {"is_primary": false, "file_name": "other.rs", "line_start": 1, "column_start": 1, "text": []},
                    {"is_primary": true, "file_name": file, "line_start": line, "column_start": col,
                     "text": [{"text": "    let x = v[0];", "highlight_start": 13, "highlight_end": 17}]}
                ]
            }
        })
        .to_string()
    }

    #[test]
    fn hits_are_deduplicated_and_grouped_by_crate_and_engine_module() {
        let pkg = "path+file:///w/ce/engine/crates/engine#0.13.1";
        let lines = [
            message(
                "clippy::indexing_slicing",
                "engine/crates/engine/src/accounting/vat/cover.rs",
                10,
                13,
                pkg,
            ),
            message(
                "clippy::indexing_slicing",
                "engine/crates/engine/src/accounting/vat/cover.rs",
                10,
                13,
                pkg,
            ),
            message(
                "clippy::indexing_slicing",
                "engine/crates/engine/src/lib.rs",
                3,
                13,
                pkg,
            ),
            message(
                "unused_results",
                "modules/vat/backend/src/lib.rs",
                5,
                1,
                pkg,
            ),
            message(
                "clippy::match_same_arms",
                "/w/target/debug/build/regforms-1/out/forms.rs",
                7,
                1,
                "path+file:///w/ce/engine/crates/regforms#0.13.1",
            ),
            r#"{"reason":"compiler-artifact"}"#.to_string(),
            "not json".to_string(),
        ];
        let hits = parse(&lines.join("\n"), "/w/ce");
        let areas: Vec<(&str, &str)> = hits
            .iter()
            .map(|h| (h.area.as_str(), h.lint.as_str()))
            .collect();
        assert_eq!(
            areas,
            [
                ("engine/accounting", "indexing_slicing"),
                ("engine/lib", "indexing_slicing"),
                ("regforms (generated)", "match_same_arms"),
                ("mod-vat", "unused_results"),
            ]
        );
        assert_eq!(hits[0].snippet, "v[0]");
    }

    #[test]
    fn table_has_a_row_per_area_and_totals() {
        let hit = |lint: &str, area: &str, line| Hit {
            lint: lint.into(),
            area: area.into(),
            file: "f.rs".into(),
            line,
            column: 1,
            snippet: String::new(),
        };
        let hits = [
            hit("expect_used", "mod-vat", 1),
            hit("expect_used", "kernel", 1),
            hit("as_conversions", "kernel", 2),
        ];
        let lints: Vec<String> = LINTS.iter().map(|l| (*l).to_string()).collect();
        let t = table(&hits, &lints);
        assert_eq!(
            t,
            "| crate | expect_used | as_conversions | total |\n\
             |---|---:|---:|---:|\n\
             | kernel | 1 | 1 | 2 |\n\
             | mod-vat | 1 |  | 1 |\n\
             | **total** | 2 | 1 | 3 |\n"
        );
    }

    #[test]
    fn no_hits_is_a_line_not_an_empty_table() {
        let lints = vec!["expect_used".to_string(), "panic".to_string()];
        assert_eq!(table(&[], &lints), "0 places of expect_used, panic\n");
    }

    #[test]
    fn a_crate_filter_matches_the_engine_modules() {
        assert!(area_matches("engine/accounting", "engine"));
        assert!(area_matches("engine/accounting", "engine/accounting"));
        assert!(area_matches("mod-vat", "mod-vat"));
        assert!(!area_matches("mod-vat-x", "mod-vat"));
    }

    #[test]
    fn several_crates_are_given_by_repeating_the_flag_or_by_commas() {
        let args: Vec<String> = ["--crate", "kernel", "--crate", "store,engine/accounting"]
            .iter()
            .map(|a| (*a).to_string())
            .collect();
        let opts = parse_args(&args).unwrap();
        assert_eq!(opts.areas, ["kernel", "store", "engine/accounting"]);
        assert!(parse_args(&[]).unwrap().areas.is_empty());
    }

    #[test]
    fn the_rustc_lints_are_measured() {
        assert!(RUSTC_LINTS.iter().all(|l| LINTS.contains(l)));
    }
}
