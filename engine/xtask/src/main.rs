//! `cargo xtask`: the commands of the architecture lint of the backend (the library `xtask`,
//! engine/xtask/README.md).
#![allow(
    clippy::wildcard_enum_match_arm,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::as_conversions,
    clippy::string_slice,
    clippy::panic,
    clippy::let_underscore_must_use,
    reason = "a developer tool, not the product: it reads the sources and stops with a message, `_ =>` matches the open enums of the lexer and `serde_json`"
)]

use std::path::Path;
use std::process::ExitCode;

use checks::{CHECKS, Check};
use xtask::{
    affected, checks, client_affected, lint_census, metrics, ratchet, rules, sweep, web_compress,
    workspace,
};

const USAGE: &str = "\
cargo xtask — architecture lint of the backend (engine/xtask/README.md)

USAGE:
    cargo xtask check-deps [CHECK…]           all checks (or the named ones) against the ratchet
    cargo xtask check-deps --verbose          … listing every location of a failing key
    cargo xtask check-deps --module <DIR>     an extension in DIR, also outside the workspace:
                                              tier `extension`, only module-sdk
    cargo xtask check-deps --write-allowlists [CHECK…]
                                              rewrite allow/<check>.txt from the tree (coupling,
                                              diia-regime, area-refs, silent-fallbacks: only
                                              lower, a growth needs <CHECK>_ALLOW_GROWTH='why')
    cargo xtask modules list|check|locate|sync|new
                                              the tools of the author of a module: module.toml,
                                              the modules of the editions, a new module from a
                                              template (cargo xtask modules help)
    cargo xtask rules [--verbose] [RULE…]     the static rules by place: in the gate
                                              (zero tolerance) or reported until the named package
                                              converts the place (--verbose: every location)
    cargo xtask metrics [--codes]             coupling and boundary numbers (--codes: top codes)
    cargo xtask lint-census [--all-targets] [--crate <c>]… [--lint <a,b>] [--locations] [--from <json>]
                                              count the places of the compiler rules (deny in
                                              [workspace.lints]) per crate: one clippy
                                              run with -W for each, or saved messages; --crate
                                              repeats or takes a,b
    cargo xtask web-compress <DIR>            the .br and .gz copies of a web build of the client
                                              (make build-web)

CHECKS: deps, layers, raw-sql, engine-root, layout, module-tree, domain-pure, coupling, ports,
        diia-regime, area-refs, silent-fallbacks, law-literals, sql-format,
        sqlite-dialect, doc-readctx-hooks, module-surface, edition, modules

RULES (no allowlists): newtype-transparent, vat-formula, account-literals,
        raw-id-params, string-ref-fields, cur-amount-fields, decimal-pub-fields,
        string-code-match, coupling-enum-code, policy-readers, timeline-readers, rule-norm-reads,
        vat-accounts,
        register-resource-strings, silent-fallbacks-calc, print-literals, book-column-lists,
        disallowed-methods, clippy-bools, seal-cases, witness-types, regforms-xsd-coverage, threads";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("xtask: {e}");
            ExitCode::from(2)
        }
    }
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    let Some((cmd, rest)) = args.split_first() else {
        println!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    };
    match cmd.as_str() {
        "check-deps" => check_deps(rest),
        "metrics" => {
            let codes = match rest {
                [] => false,
                [flag] if flag == "--codes" => true,
                _ => return Err(format!("metrics: unexpected arguments {rest:?}\n\n{USAGE}")),
            };
            let input = workspace::load(&workspace::backend_root())?;
            metrics::print(&input, codes)?;
            Ok(ExitCode::SUCCESS)
        }
        // The steps of the build scripts of the maintainers: they read folders this repository does
        // not have, so the help does not offer them.
        "sweep" => sweep::run(rest),
        "affected" => affected::run(rest),
        "client-tests" => client_affected::run(rest),
        "lint-census" => lint_census::run(rest),
        "rules" => rules_report(rest),
        "modules" => xtask::modules::run(rest),
        "web-compress" => web_compress::run(rest),
        "help" | "--help" | "-h" => {
            println!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        other => Err(format!("unknown command `{other}`\n\n{USAGE}")),
    }
}

/// `check-deps --module <dir>`: the crates of an extension in `dir`, inside the workspace or
/// outside it ([`xtask::modules::extension_findings`]).
fn check_module(dir: &std::path::Path) -> Result<ExitCode, String> {
    let (findings, crates) = xtask::modules::extension_findings(&workspace::backend_root(), dir)?;
    if findings.is_empty() {
        println!(
            "ok    module {}: {crates} crate(s) of an extension",
            dir.display()
        );
        return Ok(ExitCode::SUCCESS);
    }
    for (key, at) in &findings {
        println!("FAIL  module {key}  ({})", at.at.join(", "));
    }
    Ok(ExitCode::FAILURE)
}

fn check_deps(args: &[String]) -> Result<ExitCode, String> {
    if let [flag, dir] = args
        && flag == "--module"
    {
        return check_module(std::path::Path::new(dir));
    }
    let mut write = false;
    let mut max_at = 20;
    let mut selected: Vec<&'static Check> = Vec::new();
    let mut selected_rules: Vec<&'static rules::Rule> = Vec::new();
    for a in args {
        if a == "--write-allowlists" {
            write = true;
        } else if a == "--verbose" {
            max_at = usize::MAX;
        } else if let Some(rule) = rules::find(a) {
            selected_rules.push(rule);
        } else {
            selected
                .push(checks::find(a).ok_or_else(|| format!("unknown check `{a}`\n\n{USAGE}"))?);
        }
    }
    if selected.is_empty() && selected_rules.is_empty() {
        selected = CHECKS.iter().collect();
        selected_rules = rules::RULES.iter().collect();
    }
    let root = workspace::backend_root();
    let input = workspace::load(&root)?;
    let mut failed = Vec::new();
    for check in selected {
        let findings = (check.run)(&input).map_err(|e| format!("check `{}`: {e}", check.name))?;
        let file = format!("engine/xtask/allow/{}.txt", check.name);
        let shown = format!("ce/{file}");
        let path = root.join(&file);
        let mut old = match std::fs::read_to_string(&path) {
            Ok(text) => ratchet::parse(&text).map_err(|e| format!("{shown}: {e}"))?,
            Err(_) => ratchet::Allowlist::new(),
        };
        // The keys of the private workspace beside ce/ (a path out of the tree, its crates) are
        // listed there; the allowlist of the public tree holds only its own.
        let private_path = root.join(PRIVATE_ALLOW).join(format!("{}.txt", check.name));
        let private_shown = format!("{PRIVATE_ALLOW}/{}.txt", check.name);
        if let Some(key) = old.keys().find(|k| private_key(k, &input)) {
            return Err(format!(
                "{shown}: `{key}` is a key of the private workspace — its entry belongs to \
                 {private_shown}"
            ));
        }
        if let Ok(text) = std::fs::read_to_string(&private_path) {
            old.extend(ratchet::parse(&text).map_err(|e| format!("{private_shown}: {e}"))?);
        }
        if write {
            // The first list is written as the tree is; after that it only shrinks.
            let (findings, old) = match check.growth_env.filter(|_| path.exists()) {
                None => (findings, old),
                Some(env) => {
                    let why = std::env::var(env).ok().filter(|w| !w.trim().is_empty());
                    let (kept, old, held) = ratchet::shrink_only(findings, old, why.as_deref());
                    for key in &held {
                        println!(
                            "held  {:<12} {key}: grew — not written; remove the violation (a \
                             silent fallback: or mark it `// saturate: <why>`), or set {env}='why'",
                            check.name
                        );
                    }
                    (kept, old)
                }
            };
            // A key of a crate that is already converted in full (zero tolerance) is never written.
            let (findings, zoned): (ratchet::Findings, ratchet::Findings) = findings
                .into_iter()
                .partition(|(key, _)| ratchet::zero_zone(key).is_none());
            for key in zoned.keys() {
                println!(
                    "held  {:<12} {key}: a crate with zero tolerance — fix the place or declare it \
                     at its owner",
                    check.name
                );
            }
            let (private, findings): (ratchet::Findings, ratchet::Findings) = findings
                .into_iter()
                .partition(|(key, _)| private_key(key, &input));
            if (!private.is_empty() || private_path.exists())
                && let Some(dir) = private_path
                    .parent()
                    .filter(|d| d.parent().is_some_and(Path::is_dir))
            {
                std::fs::create_dir_all(dir).map_err(|e| format!("{private_shown}: {e}"))?;
                let text = ratchet::render(&private_header(check), &private, &old);
                std::fs::write(&private_path, text).map_err(|e| format!("{private_shown}: {e}"))?;
            }
            let text = ratchet::render(&header(check), &findings, &old);
            std::fs::write(&path, text).map_err(|e| format!("{shown}: {e}"))?;
            println!(
                "wrote {:<12} {} entries (were {}) → {shown}",
                check.name,
                findings.len(),
                old.len()
            );
            continue;
        }
        let zoned: Vec<(&String, &'static str)> = old
            .keys()
            .filter_map(|key| ratchet::zero_zone(key).map(|by| (key, by)))
            .collect();
        if !zoned.is_empty() {
            println!(
                "FAIL  {:<12} {} entry(ies) of crates with zero tolerance",
                check.name,
                zoned.len()
            );
            for (key, by) in &zoned {
                println!(
                    "      {shown}: `{key}` — the crate is in the zone `{by}` of zero tolerance: no allowlist \
                     entry; fix the place or declare it at its owner"
                );
            }
            failed.push(check.name);
            continue;
        }
        let problems = ratchet::compare(&findings, &old);
        if problems.is_empty() {
            println!(
                "ok    {:<12} {} accepted violations",
                check.name,
                findings.len()
            );
            continue;
        }
        println!("FAIL  {:<12} {} problem(s)", check.name, problems.len());
        for p in &problems {
            for line in ratchet::describe(p, &shown, max_at) {
                println!("{line}");
            }
        }
        failed.push(check.name);
    }
    if write {
        // The static rules have no allowlists to write.
        return Ok(ExitCode::SUCCESS);
    }
    for rule in selected_rules {
        let outcome = rules::evaluate(rule.gate, (rule.run)(&input));
        if outcome.ok() {
            let reported = outcome.reported_count();
            if reported == 0 {
                println!(
                    "ok    {:<12} 0 violations, in the gate everywhere",
                    rule.name
                );
            } else {
                println!(
                    "ok    {:<12} 0 in the gate; {reported} reported in {} places not converted \
                     yet (cargo xtask rules {})",
                    rule.name,
                    outcome.reported.len(),
                    rule.name
                );
            }
            continue;
        }
        println!(
            "FAIL  {:<12} {} violation(s) in the gate, {} stale pending place(s)",
            rule.name,
            outcome.failed.len(),
            outcome.stale.len()
        );
        for v in outcome.failed.iter().take(max_at) {
            println!("      {}:{} {}", v.path, v.line, v.what);
        }
        if outcome.failed.len() > max_at {
            println!("      … {} more (--verbose)", outcome.failed.len() - max_at);
        }
        for p in &outcome.stale {
            println!(
                "      STALE {}: no violation left — remove the pending place from \
                 engine/xtask/src/rules (converted — {}; the rule is in the gate there)",
                p.place, p.by
            );
        }
        failed.push(rule.name);
    }
    if failed.is_empty() {
        return Ok(ExitCode::SUCCESS);
    }
    println!(
        "\ncheck-deps failed: {}.\n\
         NEW/GREW: the change crosses a module boundary — remove the violation.\n\
         STALE/LOWER: a violation was burnt down — run `cargo xtask check-deps \
         --write-allowlists` and commit the shorter allowlist.",
        failed.join(", ")
    );
    Ok(ExitCode::FAILURE)
}

/// `cargo xtask rules`: the measurement of the static rules by place.
fn rules_report(args: &[String]) -> Result<ExitCode, String> {
    let mut verbose = false;
    let mut selected: Vec<&'static rules::Rule> = Vec::new();
    for a in args {
        if a == "--verbose" {
            verbose = true;
        } else {
            selected.push(rules::find(a).ok_or_else(|| format!("unknown rule `{a}`\n\n{USAGE}"))?);
        }
    }
    if selected.is_empty() {
        selected = rules::RULES.iter().collect();
    }
    let input = workspace::load(&workspace::backend_root())?;
    let mut failed = false;
    for rule in selected {
        let outcome = rules::evaluate(rule.gate, (rule.run)(&input));
        let total = outcome.failed.len() + outcome.reported_count();
        println!("{} ({}): {total} violation(s)", rule.name, rule.guarantee);
        println!("  {}", wrap(rule.about, 94).replace('\n', "\n  "));
        println!("  in the gate: {}", outcome.failed.len());
        for v in &outcome.failed {
            println!(
                "    {}:{} {}  ({})",
                v.path,
                v.line,
                v.what,
                rules::zone_of(&v.path)
            );
        }
        if let rules::Gate::AllBut(pending) = rule.gate {
            for p in pending {
                let found = outcome.reported.get(p.place).map_or(&[][..], Vec::as_slice);
                println!("  {:>5}  {}  — {}", found.len(), p.place, p.by);
                if verbose {
                    for v in found {
                        println!("           {}:{} {}", v.path, v.line, v.what);
                    }
                }
            }
        }
        for p in &outcome.stale {
            println!(
                "  STALE {} — no violation left: remove the pending place",
                p.place
            );
        }
        failed |= !outcome.ok();
    }
    Ok(if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

/// The private allowlists, relative to the root of the public tree. They hold the keys of the
/// private workspace (a path out of the tree, its crates), which the checks see when the repository
/// has it. A clone of the public repository has neither the folder nor such keys.
const PRIVATE_ALLOW: &str = "../qa/crates/xtask-private/allow";

/// Whether a key of an allowlist names the private workspace: a path out of the public tree
/// (`../<folder>/crates/<crate>/src/x.rs`) or a crate whose folder is there.
fn private_key(key: &str, input: &workspace::Input) -> bool {
    key.split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !t.is_empty() && *t != "->")
        .any(|t| {
            t.starts_with("../")
                || input
                    .crates
                    .iter()
                    .any(|c| c.name == t && c.dir.starts_with("../"))
        })
}

fn private_header(check: &Check) -> String {
    format!(
        "{}\n\nThe keys of the private workspace beside ce/ (its crates and paths): the allowlist\n\
         of the public tree holds only its own (ce/engine/xtask/src/main.rs, PRIVATE_ALLOW).",
        header(check)
    )
}

fn header(check: &Check) -> String {
    format!(
        "Allowlist of `cargo xtask check-deps`, check `{}` (engine/xtask/README.md).\n{}\n\n\
         Ratchet: the accepted violations of today. Entries may only be removed or their counts\n\
         lowered: a violation that is not listed fails, and so does an entry that no longer\n\
         occurs or whose count changed. Rewrite from the tree (keeps the reasons):\n\
         cargo xtask check-deps --write-allowlists\n\
         Line: <key> [count]  [# reason]",
        check.name,
        wrap(check.about, 96)
    )
}

fn wrap(text: &str, width: usize) -> String {
    let mut out = String::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.len() + 1 + word.len() > width {
            out.push_str(&line);
            out.push('\n');
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    out.push_str(&line);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every committed allowlist starts with the header that `--write-allowlists` writes. Otherwise
    /// each rewrite changes the file although no entry changed, and the diff of a shrinking list
    /// carries an unrelated header change.
    #[test]
    fn every_allowlist_starts_with_the_header_its_check_writes() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("allow");
        let mut stale = Vec::new();
        for check in CHECKS {
            let path = dir.join(format!("{}.txt", check.name));
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let written = ratchet::render(
                &header(check),
                &ratchet::Findings::new(),
                &ratchet::Allowlist::new(),
            );
            let committed: String = text
                .lines()
                .take_while(|l| l.starts_with('#'))
                .map(|l| format!("{l}\n"))
                .collect();
            if committed != written {
                stale.push(format!(
                    "  ce/engine/xtask/allow/{}.txt: rewrite it with `cargo xtask check-deps \
                     --write-allowlists {}`",
                    check.name, check.name
                ));
            }
        }
        assert!(
            stale.is_empty(),
            "the header of an allowlist differs from the one its check writes (the `about` of \
             the check changed without a rewrite of the list):\n{}",
            stale.join("\n")
        );
    }
}
