//! `cargo xtask affected`: the checks a change needs while it is being developed. From the files
//! changed since the base (committed, staged, unstaged and untracked) it derives the changed
//! crates, their reverse dependencies (of every kind, transitively, from `cargo metadata`) and the
//! folders of YAML cases, then prints or runs:
//!
//! * `cargo fmt --all --check`, `cargo xtask check-deps` (when Rust or a manifest changed);
//! * `cargo clippy --workspace --all-targets -- -D warnings` on the whole workspace, as in the
//!   gate: cargo re-checks only the changed crates and their dependents, and the artifacts stay
//!   those of the gate (a `-p` selection unifies the features of the dependencies differently and
//!   builds them a second time);
//! * `cargo nextest run --workspace -E <filter>`: the tests of the affected crates; of the golden
//!   `it` tests, only the modules of changed `mod-*` crates if the core did not change;
//! * the tests that read a changed file outside their crate, according to the table of the private
//!   tools (`outside_reads::table_path`; none without it), which holds a scan of the literals in
//!   the tests and rows written by hand for the reads the scan cannot see; and, if a YAML case
//!   changed, the golden module `case_lint` that lints the cases;
//! * the YAML cases of the affected folders (`CASES_AREAS`), or all of them if the core changed;
//! * the snapshot of the demo databases if the application code changed;
//! * for the assistant service, a separate workspace in the repository's `assistant` folder: a
//!   change there runs `make assistant-check`, built into its own target directory
//!   (`$TMPDIR/assistant-target`), and nothing of the program. A change of a leaf the service
//!   shares (`workspace::SHARED_LEAVES`) runs it too, along with the checks of the program. The
//!   SaaS client (its folder `client`) runs `make assistant-client-test` only. A change of
//!   `ce/engine/app/` (the SaaS client package is built on the client's internal libraries) does
//!   not run it, because an agent's cycle runs only the cheap affected checks: the plan prints one
//!   line, [`SAAS_REMINDER`], and `tools/agents/final-check.sh` runs the tests of the SaaS client
//!   on the merge;
//! * the tests of the client `ce/engine/app/` and of the SaaS client that the change reaches **by
//!   the graph of the Dart imports** (`client_affected`, «тести клієнта — лише зачеплені»):
//!   `make app-test APP_TESTS='…'` / `make assistant-client-test ASSISTANT_CLIENT_TESTS='…'`
//!   (format and analysis of the whole package, the tests in a test slot), or every test when in
//!   doubt. In `run` they replace the whole gate of the SaaS client and the reminder above; the
//!   full client gate stays in `tools/agents/final-check.sh`;
//! * `cargo xtask check-deps edition` if the `Makefile` or `release/build-ce.sh` changed (the
//!   Community release builds neither the service nor Enterprise), and the tests of the release
//!   checks (`make release-check-test`) if those checks or the edition markers changed.
//!
//! The full gate at the end of the work is still required: this is the fast loop, not the proof.
//!
//! ```text
//! cargo xtask affected                # print the plan for the changes since the base of the worktree
//!                                     # (the branch it was made from; `default_base`)
//! cargo xtask affected --base <rev>   # … since another base
//! cargo xtask affected --run          # run the plan (every step, no fail-fast)
//! cargo xtask affected --run --no-fail-fast   # the same: the flag is accepted and changes nothing
//! ```
//!
//! Any other argument is an error that prints the usage and runs nothing (exit 2).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::{Command, ExitCode};

use crate::client_affected;
use crate::outside_reads;
use crate::workspace::{self, Crate};

/// Crates whose change affects every accounting rule: all YAML cases and all golden tests run.
const CORE: &[&str] = &["kernel", "store", "engine", "print", "regforms", "server"];

/// Files of the repository whose change affects every crate.
const EVERYTHING: &[&str] = &[
    "ce/Cargo.toml",
    "ce/Cargo.lock",
    "ce/.cargo/",
    "ce/.config/",
    // The private workspace: its manifest, lock file and configuration build every crate of ce/ a
    // second time, with the features and versions it sets.
    "ee/Cargo.toml",
    "ee/Cargo.lock",
    "ee/.cargo/",
    "ee/.config/",
    ".cargo/",
    // Included into engine and regforms (catalog of tax offices, XSD).
    "ce/engine/crates/regforms/xsd/",
];

/// Golden `it` modules that check documentation (`docs/`): anchors, the rule book, contracts.
const DOC_TESTS: &[&str] = &[
    "book",
    "docs_anchors",
    "api_contract_docs",
    "invariants_inventory",
    "code_of_inventory",
    "naming_inventory",
    "choice_inventory",
    "architecture_doc",
    // The glossary and the generated map of the contexts.
    "glossary",
    // The dictionary of terms: the words of the help pages, the generated page of the terms.
    "terms",
];

/// The crates of the repository's tools, not of the program (the lint, the case runner, the tools
/// over the private sources): their code holds none of the program's texts and affects no YAML
/// case.
const TOOLS: &[&str] = &["xtask", "golden-tests", "xtask-private"];

/// The golden `it` module of the dictionary of terms (`spec/terms.yaml`, tests/it/terms.rs). It
/// reads the texts of the metadata, the client, the print forms, the help and the case names, so a
/// change to any of them runs it.
const TERMS_TEST: &str = "terms";

/// The folder of the assistant service, a separate Cargo workspace, and of the SaaS client inside
/// it, a Flutter package over `ce/engine/app/`. The development tools name the client's folder only
/// here: `client_affected` (the graph of its Dart imports) and `outside_reads` take it from here.
const SERVICE: &str = "assistant/";
pub(crate) const SAAS_CLIENT: &str = "assistant/client/";

/// What the plan says instead of running the tests of the SaaS client after a change in
/// `ce/engine/app/`.
pub const SAAS_REMINDER: &str = "зміни в `ce/engine/app/` перевіряє ще й `make assistant-client-test` — його \
                                 проганяє `tools/agents/final-check.sh` на злитті";

const SERVICE_TARGET: &str = "\"${TMPDIR:-$HOME/tmp/bookkeeping}/assistant-target\"";

/// Files whose change triggers the `edition` check of `check-deps`: the Community release builds
/// neither the service nor Enterprise.
const EDITION_SOURCES: &[&str] = &["Makefile", "release/build-ce.sh"];

/// The release checks that a change to any of these runs (`make release-check-test`): the scan of a
/// build for the markers of another edition and for paths of the build machine, the markers
/// themselves, the official Community build from the ce/ export (release/build-ce.sh) and the
/// helpers its tests run (the text placeholders, the smoke norms).
const RELEASE_CHECKS: &[&str] = &[
    "release/bundle_check.js",
    // Every marker file: edition-markers.txt (SaaS), edition-markers-ee.txt (Enterprise).
    "release/edition-markers",
    // The markers of Enterprise in ledgerd (the build of Community and the control of Enterprise).
    "release/ee-ledgerd-markers.txt",
    "release/build-ce.sh",
    "release/render.py",
    "release/smoke.py",
    // The headers of the universal macOS ledgerd (release/test/build_ce.test.js).
    "release/macho_check.py",
    "release/test/",
];

#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    /// Everything changed (a manifest, the cargo config, an included file).
    pub everything: bool,
    /// Crates whose code (not only tests) changed.
    pub code: BTreeSet<String>,
    /// Crates with changed tests only.
    pub tests_only: BTreeSet<String>,
    /// Changed modules of the golden `it` binary (`tests/it/<module>.rs` or `<module>/`).
    pub golden_modules: BTreeSet<String>,
    /// Changed folders of `spec/cases/`.
    pub case_folders: BTreeSet<String>,
    pub docs: bool,
    pub client: bool,
    pub rust: bool,
    /// The assistant service changed, or a leaf it shares: `make assistant-check`.
    pub service: bool,
    /// The SaaS client changed: `make assistant-client-test`.
    pub saas_client: bool,
    /// The client part of a module over the books (`modules/<code>/client/`) changed:
    /// `make modules-client-test`.
    pub module_client: bool,
    /// `ce/engine/app/` or the edition markers changed, and the SaaS client depends on them: the
    /// line [`SAAS_REMINDER`], no step.
    pub saas_reminder: bool,
    /// The `Makefile` or `release/build-ce.sh` changed: `cargo xtask check-deps edition`.
    pub edition: bool,
    /// A manifest of a module (`module.toml`), a client module it names (`*_module.dart`) or the
    /// table of the modules of the reference of the API changed: `cargo xtask check-deps modules`.
    pub modules: bool,
    /// The release checks or the edition markers changed.
    pub release_checks: bool,
    /// Test binaries that depend on a changed file outside their crate (`outside_reads`), as
    /// `binary_id(…)` in the nextest filter.
    pub reader_binaries: BTreeSet<String>,
    /// The YAML cases or the snapshot depend on a changed file outside the crate.
    pub reader_cases: bool,
    pub reader_snapshot: bool,
}

/// The usage of `cargo xtask affected`, shown with an argument it does not take.
const USAGE: &str = "usage: cargo xtask affected [--base <rev>] [--run] [--no-fail-fast]\n\
     \x20 --base <rev>     the changes since <rev> (default: the merge-base with the branch the \
     worktree was made from — <git dir>/oblik-base, else the nearest of master and work/*-int)\n\
     \x20 --run            run the plan (default: print it)\n\
     \x20 --no-fail-fast   accepted, changes nothing: every step runs whatever the others do, and \
     the tests inside a step run without fail-fast too";

/// The arguments of `cargo xtask affected`.
#[derive(Debug, Default, PartialEq)]
pub struct Args {
    pub base: Option<String>,
    pub execute: bool,
}

/// Parses the arguments. An unknown one is an error that shows the usage: it is never ignored, and
/// never a bare «unexpected argument» lost in the tail of a log (the `tools/agents/` callers pass
/// `--no-fail-fast` out of the habit of `cargo test`).
pub fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut out = Args::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--base" => {
                let rev = it
                    .next()
                    .filter(|r| !r.starts_with("--"))
                    .ok_or_else(|| format!("affected: --base needs a revision\n{USAGE}"))?;
                out.base = Some(rev.clone());
            }
            "--run" => out.execute = true,
            // The steps never stop on a failure (`run`), the tests inside them neither
            // (`--no-fail-fast` of `cargo test`, `fail-fast = false` of .config/nextest.toml).
            "--no-fail-fast" => {}
            other => {
                return Err(format!(
                    "affected: unknown argument `{other}` — nothing was run\n{USAGE}"
                ));
            }
        }
    }
    Ok(out)
}

/// The base when `--base` is not given: the merge-base of HEAD and the branch the worktree was made
/// from, which `tools/agents/new-agent.sh` wrote into `<git dir of the worktree>/oblik-base`. For a
/// worktree without that record, it is the nearest of `master` and the local `work/*-int` branches
/// other than the worktree's own. Against `master`, a branch off an integration branch would check
/// the whole integration branch.
fn default_base(repo: &Path) -> Result<String, String> {
    let git_dir = git(repo, &["rev-parse", "--absolute-git-dir"])?;
    let recorded = std::fs::read_to_string(Path::new(git_dir.trim()).join("oblik-base"))
        .ok()
        .and_then(|t| t.lines().next().map(|l| l.trim().to_string()))
        .filter(|b| {
            !b.is_empty()
                && git(
                    repo,
                    &["rev-parse", "-q", "--verify", &format!("{b}^{{commit}}")],
                )
                .is_ok()
        });
    let branch = match recorded {
        Some(b) => b,
        None => {
            let own = git(repo, &["symbolic-ref", "-q", "--short", "HEAD"])
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            let ints = git(
                repo,
                &[
                    "for-each-ref",
                    "--format=%(refname:short)",
                    "refs/heads/work/*-int",
                ],
            )?;
            let mut distances = Vec::new();
            for c in std::iter::once("master").chain(ints.lines()) {
                if c == own || c.is_empty() {
                    continue;
                }
                let Ok(mb) = git(repo, &["merge-base", "HEAD", c]) else {
                    continue;
                };
                let count = git(
                    repo,
                    &["rev-list", "--count", &format!("{}..HEAD", mb.trim())],
                )?;
                if let Ok(n) = count.trim().parse::<u64>() {
                    distances.push((c.to_string(), n));
                }
            }
            nearest(&distances).unwrap_or_else(|| "master".to_string())
        }
    };
    Ok(git(repo, &["merge-base", "HEAD", &branch])?
        .trim()
        .to_string())
}

/// Of `(branch, commits from its merge-base to HEAD)`, the branch with the fewest; on a tie the
/// first (master comes first).
fn nearest(distances: &[(String, u64)]) -> Option<String> {
    let mut best: Option<&(String, u64)> = None;
    for d in distances {
        if best.is_none_or(|b| d.1 < b.1) {
            best = Some(d);
        }
    }
    best.map(|b| b.0.clone())
}

pub fn run(args: &[String]) -> Result<ExitCode, String> {
    let Args { base, execute } = parse_args(args)?;
    let backend = workspace::backend_root();
    let repo = backend.parent().unwrap_or(&backend).to_path_buf();
    let base = match base {
        Some(b) => b,
        None => default_base(&repo)?,
    };
    let mut files = BTreeSet::new();
    // `--no-renames`: a file moved from a crate of the program into the service (or back) is a
    // change of both its old and its new place
    for out in [
        git(
            &repo,
            &[
                "diff",
                "--name-only",
                "--no-renames",
                &format!("{base}...HEAD"),
            ],
        )?,
        git(&repo, &["diff", "--name-only", "--no-renames", "HEAD"])?,
        git(&repo, &["ls-files", "--others", "--exclude-standard"])?,
    ] {
        files.extend(out.lines().map(str::to_string).filter(|l| !l.is_empty()));
    }
    let crates = workspace::parse_metadata(&workspace::checked_metadata(&backend)?, &backend)?;
    // the members of the private workspace next to ce/ (`../ee/Cargo.toml`): their steps run there
    let private = workspace::private_members(&backend)?;
    let areas =
        std::fs::read_to_string(backend.join("../qa/crates/golden-tests/src/book/areas.rs"))
            .map(|t| module_folders(&t))
            .unwrap_or_default();
    let (plan, mut notes) = for_edition(
        plan_with(&files, &crates, &outside_reads::reads()),
        repo.join(SERVICE).join("Cargo.toml").is_file(),
        repo.join(SAAS_CLIENT).is_dir(),
    );
    let mut steps = steps_in(&plan, &crates, &areas, nextest_present(), &private);
    // Picks the tests of the client and of the SaaS client that the change reaches by the graph of
    // the Dart imports (client_affected); they replace the whole gate of the SaaS client and its
    // reminder.
    let graph = client_affected::Graph::load(&repo);
    for (path, why) in &graph.broken {
        notes.push(format!("{path}: не розібрано ({why}) — усі тести пакета"));
    }
    let choices = client_affected::select(&graph, &files);
    steps.retain(|s| s.cmd != SAAS_CLIENT_STEP);
    notes.retain(|n| n != SAAS_REMINDER);
    for (pkg, choice) in &choices {
        match choice {
            client_affected::Choice::All(why) => {
                notes.push(format!("{}: усі тести — {why}", pkg.dir()));
            }
            client_affected::Choice::Some(t) => {
                notes.push(format!(
                    "{}: {} тестів за графом імпортів",
                    pkg.dir(),
                    t.len()
                ));
            }
            client_affected::Choice::Nothing | client_affected::Choice::AnalyzeOnly => {}
        }
    }
    steps.extend(
        client_affected::commands(&choices)
            .into_iter()
            .map(Step::new),
    );
    println!(
        "affected: {} changed files since {}",
        files.len(),
        &base[..base.len().min(12)]
    );
    for note in notes {
        println!("affected: {note}");
    }
    if steps.is_empty() {
        println!("affected: nothing to check");
        return Ok(ExitCode::SUCCESS);
    }
    let mut failed = Vec::new();
    for s in &steps {
        println!("  {}", s.shown());
        if execute {
            let status = Command::new("sh")
                .arg("-c")
                .arg(s.shown())
                .current_dir(&backend)
                .status()
                .map_err(|e| format!("{}: {e}", s.shown()))?;
            if !status.success() {
                failed.push(s.shown());
            }
        }
    }
    if !execute {
        println!("(cargo xtask affected --run runs them)");
        return Ok(ExitCode::SUCCESS);
    }
    if failed.is_empty() {
        println!("affected: all {} steps passed", steps.len());
        Ok(ExitCode::SUCCESS)
    } else {
        println!(
            "affected: {} of {} steps FAILED:",
            failed.len(),
            steps.len()
        );
        for f in failed {
            println!("  {f}");
        }
        Ok(ExitCode::from(1))
    }
}

/// One command of the plan, run in `ce/` — or in the private workspace `../ee` (`private`: the
/// runner of the cases and the crates of Enterprise).
#[derive(Debug, PartialEq)]
pub struct Step {
    pub env: Vec<(String, String)>,
    pub cmd: String,
    pub private: bool,
}

impl Step {
    fn new(cmd: impl Into<String>) -> Step {
        Step {
            env: Vec::new(),
            cmd: cmd.into(),
            private: false,
        }
    }

    fn in_private(mut self) -> Step {
        self.private = true;
        self
    }

    pub fn shown(&self) -> String {
        let env: String = self.env.iter().map(|(k, v)| format!("{k}={v} ")).collect();
        let dir = if self.private { "cd ../ee && " } else { "" };
        format!("{dir}{env}{}", self.cmd)
    }
}

/// The plan for the tree as it is: the open edition has no service (`service` says whether its
/// workspace is here) and no SaaS client (`client`), so their steps are not planned, and a line
/// says so; the reminder of the SaaS client is printed only where the client exists.
pub fn for_edition(mut p: Plan, service: bool, client: bool) -> (Plan, Vec<String>) {
    let mut notes = Vec::new();
    if p.service && !service {
        p.service = false;
        notes.push(
            "редакція без сервісу помічника: `make assistant-check` не плановано".to_string(),
        );
    }
    if p.saas_client && !client {
        p.saas_client = false;
        notes.push(
            "редакція без клієнта SaaS: `make assistant-client-test` не плановано".to_string(),
        );
    }
    if p.saas_reminder {
        p.saas_reminder = false;
        if client {
            notes.push(SAAS_REMINDER.to_string());
        }
    }
    (p, notes)
}

/// What the changed files touch, without the readers of files outside their crate (the rules of
/// the folders and the crates alone; the tests of those rules).
#[cfg(test)]
pub fn plan(files: &BTreeSet<String>, crates: &[Crate]) -> Plan {
    plan_with(files, crates, &[])
}

/// What the changed files touch: the rules of [`plan`] plus the backend tests that depend on a
/// changed file outside their crate, according to the table `reads` (`outside_reads::reads()` in
/// `run`).
pub fn plan_with(files: &BTreeSet<String>, crates: &[Crate], reads: &[(&str, &str)]) -> Plan {
    let mut p = Plan::default();
    for f in files {
        // Adds the backend tests that read this file or carry its rules (one declared table,
        // checked by outside_reads::tests::every_read_outside_a_crate_is_declared): a change to the
        // client runs ui_targets, client_meta, client_methods…, and a change to docs/api runs the
        // tests that read it.
        for r in outside_reads::runs_in(reads, f) {
            if let Some(m) = r.strip_prefix("golden:") {
                p.golden_modules.insert(m.to_string());
            } else if r == "golden-tests::cases" {
                p.reader_cases = true;
            } else if r == "golden-tests::snapshot" {
                p.reader_snapshot = true;
            } else {
                p.reader_binaries.insert(r);
            }
        }
        if is_module_manifest_input(f) {
            p.modules = true;
        }
        // The client package of an over-ledger module has its own gate and runs none of the
        // program's checks.
        if is_module_client(f) {
            p.module_client = true;
            continue;
        }
        // The service and its client have their own checks and run none of the program's.
        if f.starts_with(SAAS_CLIENT) {
            p.saas_client = true;
            continue;
        }
        if f.starts_with(SERVICE) {
            p.service = true;
            continue;
        }
        if EDITION_SOURCES.contains(&f.as_str()) {
            p.edition = true;
        }
        // release/test checks the web entry point and the step check of release/build.sh
        if f == "release/build.sh" {
            p.release_checks = true;
        }
        // A test of this crate reads final-check.sh (the reminder of the SaaS client names it).
        if f == "tools/agents/final-check.sh" {
            p.tests_only.insert("xtask".into());
        }
        if RELEASE_CHECKS.iter().any(|r| f.starts_with(r)) {
            p.release_checks = true;
            // The markers are read by the guards of the SaaS client too: checked on the merge.
            p.saas_reminder = true;
            continue;
        }
        if EVERYTHING
            .iter()
            .any(|e| f == e || (e.ends_with('/') && f.starts_with(e)))
        {
            p.everything = true;
            continue;
        }
        if f.ends_with(".rs") || f.ends_with("Cargo.toml") {
            p.rust = true;
        }
        if let Some(rest) = f.strip_prefix("spec/cases/") {
            // Checks the case names against the dictionary of terms.
            p.golden_modules.insert(TERMS_TEST.into());
            // Lints the cases (`case_lint`: a value cut by a comma in `{…}`).
            p.golden_modules.insert("case_lint".into());
            match rest.split_once('/') {
                Some((folder, _)) => {
                    p.case_folders.insert(folder.to_string());
                }
                // case.schema.json and other top files: the schema test of golden-tests
                None => {
                    p.tests_only.insert("golden-tests".into());
                }
            }
            continue;
        }
        // The glossary of the model (tests/it/glossary.rs).
        if f == "spec/glossary.yaml" {
            p.golden_modules.insert("glossary".into());
            continue;
        }
        // The dictionary of terms (tests/it/terms.rs).
        if f == "spec/terms.yaml" {
            p.golden_modules.insert(TERMS_TEST.into());
            continue;
        }
        // The docs and the help pages of the program (`ce/engine/docs/help/`, docs/features before
        // the rebuild into ce/).
        if f.starts_with("docs/") || f.starts_with("ce/engine/docs/") {
            p.docs = true;
            continue;
        }
        if f.starts_with("ce/engine/app/") {
            p.client = true;
            // The SaaS client imports the libraries and the harnesses of ce/engine/app/: its tests
            // run on the merge (final-check.sh), the plan only reminds.
            p.saas_reminder = true;
            if f.starts_with("ce/engine/app/lib/") {
                p.golden_modules.insert(TERMS_TEST.into());
            }
            continue;
        }
        // the crate folders are relative to `ce/` (`workspace::crate_dir`): Enterprise and the
        // private runner lie beside it (`../ee/crates/…`, `../qa/crates/…`)
        let rel = if let Some(r) = f.strip_prefix("ce/") {
            r.to_string()
        } else if f.starts_with("ee/") || f.starts_with("qa/") {
            format!("../{f}")
        } else {
            continue;
        };
        // The longest crate directory that contains the file.
        let Some(c) = crates
            .iter()
            .filter(|c| rel.starts_with(&format!("{}/", c.dir)))
            .max_by_key(|c| c.dir.len())
        else {
            continue;
        };
        let inner = &rel[c.dir.len() + 1..];
        if let Some(t) = inner.strip_prefix("tests/") {
            if c.name == "golden-tests"
                && let Some(m) = t.strip_prefix("it/")
            {
                let module = m.split(['/', '.']).next().unwrap_or(m);
                if module != "main" {
                    p.golden_modules.insert(module.to_string());
                    continue;
                }
            }
            p.tests_only.insert(c.name.clone());
        } else {
            p.code.insert(c.name.clone());
            // The labels, the messages and the print forms of a crate against the dictionary.
            if !TOOLS.contains(&c.name.as_str()) {
                p.golden_modules.insert(TERMS_TEST.into());
            }
        }
    }
    // A change to a leaf the service takes by path (or to the whole program workspace, whose
    // manifest gives the leaves their dependencies) also rebuilds and retests the service.
    if p.everything
        || p.code
            .iter()
            .chain(&p.tests_only)
            .any(|c| workspace::is_shared_leaf(c))
    {
        p.service = true;
    }
    p
}

/// Crates that depend on any of `of` (every dependency kind), transitively, with `of` itself.
pub fn with_dependents(of: &BTreeSet<String>, crates: &[Crate]) -> BTreeSet<String> {
    let mut out = of.clone();
    loop {
        let before = out.len();
        for c in crates {
            if c.deps.iter().any(|d| out.contains(&d.name)) {
                out.insert(c.name.clone());
            }
        }
        if out.len() == before {
            return out;
        }
    }
}

/// The module name of a `mod-*` crate in the golden `it` binary and the rule book (`mod-local-x` →
/// `local_x`). The report builder, a platform crate registered as the module `report_builder`, has
/// one too (`report-builder` → `report_builder`: its golden module and its case folder, not every
/// case of the core).
fn module_of(krate: &str) -> Option<String> {
    if krate == "report-builder" {
        return Some("report_builder".into());
    }
    krate.strip_prefix("mod-").map(|m| m.replace('-', "_"))
}

/// The commands of a plan in one workspace (every crate a member of `ce/`).
#[cfg(test)]
pub fn steps(
    p: &Plan,
    crates: &[Crate],
    areas: &BTreeMap<String, Vec<String>>,
    nextest: bool,
) -> Vec<Step> {
    steps_in(p, crates, areas, nextest, &BTreeSet::new())
}

/// The commands of a plan. `private` holds the crates that are members of the private workspace
/// `../ee` (empty in the open repository): their test steps run there, fmt and clippy run in both,
/// and `check-deps` runs in `ce/` (it reads the members of both).
pub fn steps_in(
    p: &Plan,
    crates: &[Crate],
    areas: &BTreeMap<String, Vec<String>>,
    nextest: bool,
    private: &BTreeSet<String>,
) -> Vec<Step> {
    let mut steps = Vec::new();
    let two = !private.is_empty();
    let golden_private = private.contains("golden-tests");
    // A step of the case runner runs in the workspace that golden-tests belongs to.
    let golden_step = |s: Step| if golden_private { s.in_private() } else { s };
    let all: BTreeSet<String> = crates.iter().map(|c| c.name.clone()).collect();
    let code_closure = if p.everything {
        all.clone()
    } else {
        with_dependents(&p.code, crates)
    };
    let core = p.everything
        || p.code
            .iter()
            .any(|c| CORE.contains(&c.as_str()) || c == "golden-tests");
    if p.rust || p.everything {
        steps.push(Step::new("cargo fmt --all --check"));
        if two {
            steps.push(Step::new("cargo fmt --all --check").in_private());
        }
        steps.push(Step::new("cargo xtask check-deps"));
        steps.push(Step::new(
            "cargo clippy --workspace --all-targets -- -D warnings",
        ));
        if two {
            steps.push(
                Step::new("cargo clippy --workspace --all-targets -- -D warnings").in_private(),
            );
        }
    }
    // nextest filter: whole packages, and modules of the golden `it` binary
    let mut packages: BTreeSet<String> = code_closure.clone();
    packages.extend(p.tests_only.iter().cloned());
    let mut golden: BTreeSet<String> = p.golden_modules.clone();
    if !core && packages.remove("golden-tests") {
        // A module changed, the core did not: the golden tests of that module only.
        golden.extend(p.code.iter().filter_map(|c| module_of(c)));
        if p.tests_only.contains("golden-tests") {
            packages.insert("golden-tests".into());
        }
    }
    if p.docs {
        golden.extend(DOC_TESTS.iter().map(|s| s.to_string()));
        packages.insert("server".into());
    }
    if p.client {
        golden.insert("client_methods".into());
    }
    if packages.contains("golden-tests") {
        golden.clear();
    }
    // One filter per workspace, the open one and then the private one; each part goes where its
    // crate is.
    let mut filter: [Vec<String>; 2] = [Vec::new(), Vec::new()];
    let side = |krate: &str| usize::from(private.contains(krate));
    for c in &packages {
        filter[side(c)].push(format!("package({c})"));
    }
    for b in &p.reader_binaries {
        let krate = b.split_once("::").map_or(b.as_str(), |(k, _)| k);
        filter[side(krate)].push(format!("binary_id({b})"));
    }
    if !golden.is_empty() {
        let alt: Vec<&str> = golden.iter().map(String::as_str).collect();
        // `vat` also selects `vat_corrections::`, `trade` also `trade_module::` …
        filter[side("golden-tests")].push(format!(
            "(binary_id(golden-tests::it) & test(/^({})[a-z_]*::/))",
            alt.join("|")
        ));
    }
    let in_side = |i: usize, s: Step| if i == 1 { s.in_private() } else { s };
    if packages == all {
        for i in 0..if two { 2 } else { 1 } {
            steps.push(in_side(
                i,
                Step::new(if nextest {
                    "cargo nextest run --workspace"
                } else {
                    "cargo test --workspace --no-fail-fast"
                }),
            ));
        }
    } else if nextest {
        for (i, f) in filter.iter().enumerate() {
            if !f.is_empty() {
                steps.push(in_side(
                    i,
                    Step::new(format!(
                        "cargo nextest run --workspace -E '{}'",
                        f.join(" | ")
                    )),
                ));
            }
        }
    } else {
        for i in 0..2 {
            let ps: Vec<String> = packages
                .iter()
                .filter(|c| side(c) == i)
                .map(|c| format!("-p {c}"))
                .collect();
            if !ps.is_empty() {
                steps.push(in_side(
                    i,
                    Step::new(format!("cargo test {} --no-fail-fast", ps.join(" "))),
                ));
            }
        }
        for m in &golden {
            steps.push(golden_step(Step::new(format!(
                "cargo test --workspace --test it --no-fail-fast -- {m}"
            ))));
        }
    }
    // YAML cases
    let app_changed = code_closure
        .iter()
        .any(|c| !TOOLS.contains(&c.as_str()) && c != "mod-template")
        || p.everything;
    if core
        || p.reader_cases
        || p.tests_only.contains("golden-tests") && p.golden_modules.is_empty()
    {
        steps.push(golden_step(Step::new(
            "cargo test --workspace --test cases --no-fail-fast",
        )));
    } else {
        let mut folders = p.case_folders.clone();
        for c in &p.code {
            if c == "mod-template" {
                folders.insert("template".into());
            }
            if let Some(m) = module_of(c) {
                folders.extend(areas.get(&m).into_iter().flatten().cloned());
            }
        }
        if !folders.is_empty() {
            let list: Vec<&str> = folders.iter().map(String::as_str).collect();
            steps.push(golden_step(Step {
                env: vec![("CASES_AREAS".into(), list.join(","))],
                cmd: "cargo test --workspace --test cases --no-fail-fast".into(),
                private: false,
            }));
        }
    }
    if app_changed || p.reader_snapshot {
        steps.push(golden_step(Step::new(
            "cargo test --workspace --test snapshot --no-fail-fast",
        )));
    }
    if p.edition && !(p.rust || p.everything) {
        steps.push(Step::new("cargo xtask check-deps edition"));
    }
    if p.modules && !(p.rust || p.everything) {
        steps.push(Step::new("cargo xtask check-deps modules"));
    }
    if p.release_checks {
        steps.push(Step::new(
            "make -C .. --no-print-directory release-check-test",
        ));
    }
    if p.service {
        steps.push(Step {
            env: vec![("CARGO_TARGET_DIR".into(), SERVICE_TARGET.into())],
            cmd: "make -C .. --no-print-directory assistant-check".into(),
            private: false,
        });
    }
    if p.saas_client {
        steps.push(Step::new(SAAS_CLIENT_STEP));
    }
    if p.module_client {
        steps.push(Step::new(MODULE_CLIENT_STEP));
    }
    steps
}

/// The gate of the client packages of the modules over the books (`ce/modules/<code>/client/`, a
/// Flutter package over `ce/engine/app/`).
const MODULE_CLIENT_STEP: &str = "make -C .. --no-print-directory modules-client-test";

/// Whether the check `modules` (checks/modules.rs) reads `f` besides the Rust sources: a
/// `module.toml`, a client module, the module table of the API reference.
fn is_module_manifest_input(f: &str) -> bool {
    (f.starts_with("ce/modules/") && f.ends_with("/module.toml"))
        || (f.starts_with("ce/") && f.ends_with("_module.dart") && f.contains("/lib/"))
        || f == "ce/engine/docs/api/README.md"
}

/// Whether `f` is a file of the client package of a module over the books:
/// `ce/modules/<code>/client/…`.
fn is_module_client(f: &str) -> bool {
    f.strip_prefix("ce/modules/")
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(code, rest)| !code.is_empty() && rest.starts_with("client/"))
}

/// The whole gate of the SaaS client; `run` replaces it with the tests the change reaches.
const SAAS_CLIENT_STEP: &str = "make -C .. --no-print-directory assistant-client-test";

/// Module → folders of cases, from the areas of the rule book
/// (`../qa/crates/golden-tests/src/book/areas.rs`: `folders: &[…]` followed by `modules: &[…]`).
pub fn module_folders(text: &str) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut folders: Option<Vec<String>> = None;
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("folders: &[") {
            folders = Some(quoted(rest));
        } else if let Some(rest) = line.strip_prefix("modules: &[")
            && let Some(f) = folders.take()
        {
            for m in quoted(rest) {
                out.entry(m).or_default().extend(f.iter().cloned());
            }
        }
    }
    out
}

fn quoted(s: &str) -> Vec<String> {
    s.split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

/// The output of `git -C <repo> <args>`.
pub fn git(repo: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .map_err(|e| format!("git: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn nextest_present() -> bool {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    Command::new(cargo)
        .args(["nextest", "--version"])
        .output()
        .is_ok_and(|o| o.status.success())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::{Dep, DepKind};

    fn args(a: &[&str]) -> Result<Args, String> {
        parse_args(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn no_fail_fast_is_accepted_and_an_unknown_flag_is_a_loud_error() {
        assert_eq!(args(&[]).unwrap(), Args::default());
        let run = Args {
            base: None,
            execute: true,
        };
        assert_eq!(args(&["--run"]).unwrap(), run);
        assert_eq!(args(&["--run", "--no-fail-fast"]).unwrap(), run);
        assert_eq!(args(&["--no-fail-fast", "--run"]).unwrap(), run);
        assert_eq!(
            args(&["--base", "abc", "--run"]).unwrap(),
            Args {
                base: Some("abc".into()),
                execute: true
            }
        );
        let err = args(&["--run", "--fail-fast"]).unwrap_err();
        assert!(err.contains("unknown argument `--fail-fast`"), "{err}");
        assert!(err.contains("nothing was run"), "{err}");
        assert!(err.contains("--no-fail-fast"), "{err}");
        let err = args(&["--base", "--run"]).unwrap_err();
        assert!(err.contains("--base needs a revision"), "{err}");
        assert!(args(&["--base"]).is_err());
    }

    fn krate(name: &str, deps: &[&str]) -> Crate {
        Crate {
            name: name.into(),
            dir: crate::workspace::crate_dir(name),
            deps: deps
                .iter()
                .map(|d| Dep {
                    name: d.to_string(),
                    kind: DepKind::Normal,
                })
                .collect(),
            external: vec![],
            tier: crate::workspace::Tier::ByName,
        }
    }

    /// The default base is the nearest branch, not master: a branch off `work/x-int`, 3 commits
    /// ahead of it and 140 ahead of master, checks its 3 commits; on a tie master wins.
    #[test]
    fn the_default_base_is_the_nearest_branch() {
        let d = |v: &[(&str, u64)]| -> Vec<(String, u64)> {
            v.iter().map(|(b, n)| ((*b).to_string(), *n)).collect()
        };
        assert_eq!(
            nearest(&d(&[
                ("master", 140),
                ("work/x-int", 3),
                ("work/y-int", 90)
            ])),
            Some("work/x-int".to_string())
        );
        assert_eq!(
            nearest(&d(&[("master", 2), ("work/x-int", 2)])),
            Some("master".to_string())
        );
        assert_eq!(nearest(&[]), None);
    }

    fn ws() -> Vec<Crate> {
        vec![
            krate("kernel", &[]),
            krate("engine", &["kernel"]),
            krate("mod-vat", &["engine"]),
            krate("mod-cash", &["engine"]),
            krate("server", &["mod-vat", "mod-cash"]),
            krate("golden-tests", &["server"]),
            Crate {
                name: "xtask".into(),
                dir: "xtask".into(),
                deps: vec![],
                external: vec![],
                tier: crate::workspace::Tier::ByName,
            },
        ]
    }

    fn files(f: &[&str]) -> BTreeSet<String> {
        f.iter().map(|s| s.to_string()).collect()
    }

    fn areas() -> BTreeMap<String, Vec<String>> {
        module_folders(
            "folders: &[\"vat\", \"vat-corrections\"],\n modules: &[\"vat\"],\n\
             folders: &[\"cash\"],\nmodules: &[\"cash\"],",
        )
    }

    fn shown(steps: &[Step]) -> Vec<String> {
        steps.iter().map(Step::shown).collect()
    }

    #[test]
    fn a_module_change_runs_its_tests_dependents_and_cases() {
        let p = plan(&files(&["ce/modules/vat/backend/src/lib.rs"]), &ws());
        assert_eq!(p.code, files(&["mod-vat"]));
        let s = shown(&steps(&p, &ws(), &areas(), true));
        assert!(s.contains(&"cargo clippy --workspace --all-targets -- -D warnings".to_string()));
        assert!(s.contains(
            &"cargo nextest run --workspace -E 'package(mod-vat) | package(server) | (binary_id(golden-tests::it) & test(/^(terms|vat)[a-z_]*::/))'"
                .to_string()
        ), "{s:?}");
        assert!(s.contains(
            &"CASES_AREAS=vat,vat-corrections cargo test --workspace --test cases --no-fail-fast".to_string()
        ));
        assert!(s.contains(&"cargo test --workspace --test snapshot --no-fail-fast".to_string()));
    }

    /// The case runner is a member of the private workspace (`../ee`): its tests, the cases and the
    /// snapshot run there, the crates of ce/ run here, and fmt and clippy run in both.
    #[test]
    fn the_steps_of_a_private_member_run_in_its_workspace() {
        let p = plan(&files(&["ce/modules/vat/backend/src/lib.rs"]), &ws());
        let private = files(&["golden-tests"]);
        let s = shown(&steps_in(&p, &ws(), &areas(), true, &private));
        assert_eq!(
            s.iter()
                .filter(|x| x.contains("fmt") || x.contains("clippy") || x.contains("check-deps"))
                .collect::<Vec<_>>(),
            [
                "cargo fmt --all --check",
                "cd ../ee && cargo fmt --all --check",
                "cargo xtask check-deps",
                "cargo clippy --workspace --all-targets -- -D warnings",
                "cd ../ee && cargo clippy --workspace --all-targets -- -D warnings",
            ]
        );
        assert!(
            s.contains(
                &"cargo nextest run --workspace -E 'package(mod-vat) | package(server)'"
                    .to_string()
            ),
            "{s:?}"
        );
        assert!(s.contains(
            &"cd ../ee && cargo nextest run --workspace -E '(binary_id(golden-tests::it) & test(/^(terms|vat)[a-z_]*::/))'"
                .to_string()
        ), "{s:?}");
        assert!(s.contains(
            &"cd ../ee && CASES_AREAS=vat,vat-corrections cargo test --workspace --test cases --no-fail-fast"
                .to_string()
        ));
        assert!(s.contains(
            &"cd ../ee && cargo test --workspace --test snapshot --no-fail-fast".to_string()
        ));
        // Without nextest, each workspace gets its own `-p` list.
        let s = shown(&steps_in(&p, &ws(), &areas(), false, &private));
        assert!(
            s.contains(&"cargo test -p mod-vat -p server --no-fail-fast".to_string()),
            "{s:?}"
        );
        assert!(s.contains(
            &"cd ../ee && cargo test --workspace --test it --no-fail-fast -- terms".to_string()
        ));
        // everything: the whole of both
        let p = plan(&files(&["ce/Cargo.toml"]), &ws());
        let s = shown(&steps_in(&p, &ws(), &areas(), true, &private));
        assert!(s.contains(&"cargo nextest run --workspace".to_string()));
        assert!(s.contains(&"cd ../ee && cargo nextest run --workspace".to_string()));
    }

    /// A change to the report builder runs its crate, the crates that depend on it, the golden
    /// module `report_builder` and the cases of its folder, but not every YAML case and golden
    /// test, as a change to the engine does.
    #[test]
    fn a_report_builder_change_runs_its_module_and_folder() {
        let mut crates = ws();
        crates.push(krate("report-builder", &["engine", "kernel"]));
        for c in crates.iter_mut() {
            if c.name == "server" {
                c.deps.push(Dep {
                    name: "report-builder".into(),
                    kind: DepKind::Normal,
                });
            }
        }
        let p = plan(&files(&["ee/crates/report-builder/src/run.rs"]), &crates);
        assert_eq!(p.code, files(&["report-builder"]));
        let areas = module_folders(
            "folders: &[\"report-builder\"],\nmodules: &[\"report_builder\"],\n\
             folders: &[\"reports\", \"engine-core\"],\nmodules: &[\"engine\"],",
        );
        let s = shown(&steps(&p, &crates, &areas, true));
        assert!(s.contains(
            &"cargo nextest run --workspace -E 'package(report-builder) | package(server) | (binary_id(golden-tests::it) & test(/^(report_builder|terms)[a-z_]*::/))'"
                .to_string()
        ), "{s:?}");
        assert!(
            s.contains(
                &"CASES_AREAS=report-builder cargo test --workspace --test cases --no-fail-fast"
                    .to_string()
            ),
            "{s:?}"
        );
        assert!(!s.contains(&"cargo test --workspace --test cases --no-fail-fast".to_string()));
    }

    #[test]
    fn a_channel_change_runs_no_case_of_every_module() {
        // A channel is not a core crate; its change runs the crates that depend on it, not all YAML
        // cases and golden tests.
        let mut ws = ws();
        ws.push(krate("channel", &[]));
        ws.push(krate("channel-mcp", &["channel"]));
        if let Some(server) = ws.iter_mut().find(|c| c.name == "server") {
            server.deps.extend(["channel", "channel-mcp"].map(|d| Dep {
                name: d.to_string(),
                kind: DepKind::Normal,
            }));
        }
        let p = plan(&files(&["ee/crates/channel-mcp/src/handler.rs"]), &ws);
        let s = shown(&steps(&p, &ws, &areas(), true));
        assert!(
            s.iter().any(|x| x.contains("package(channel-mcp)")
                && x.contains("package(server)")
                && !x.contains("package(golden-tests)")),
            "{s:?}"
        );
        assert!(!s.iter().any(|x| x.contains("--test cases")), "{s:?}");
    }

    #[test]
    fn a_core_change_runs_everything_below_it() {
        let p = plan(&files(&["ce/engine/crates/engine/src/x.rs"]), &ws());
        let s = shown(&steps(&p, &ws(), &areas(), true));
        assert!(
            s.iter()
                .any(|x| x.contains("package(golden-tests)") && x.contains("package(mod-cash)"))
        );
        assert!(s.contains(&"cargo test --workspace --test cases --no-fail-fast".to_string()));
    }

    #[test]
    fn a_changed_case_runs_its_folder_only() {
        let p = plan(&files(&["spec/cases/cash/a.yaml"]), &ws());
        let s = shown(&steps(&p, &ws(), &areas(), true));
        assert!(s.contains(
            &"CASES_AREAS=cash cargo test --workspace --test cases --no-fail-fast".to_string()
        ));
        // It also lints the cases and checks their names against the dictionary, and nothing else
        // (the readers of the case folder come from the table, `plan_with`).
        assert!(
            s.iter().any(|x| x.ends_with(
                "-E '(binary_id(golden-tests::it) & test(/^(case_lint|terms)[a-z_]*::/))'"
            )),
            "{s:?}"
        );
        assert_eq!(s.len(), 2, "{s:?}");
    }

    #[test]
    fn a_changed_golden_module_runs_that_module() {
        let p = plan(&files(&["qa/crates/golden-tests/tests/it/vat.rs"]), &ws());
        let s = shown(&steps(&p, &ws(), &areas(), true));
        assert!(
            s.iter().any(|x| x.ends_with("test(/^(vat)[a-z_]*::/))'")),
            "{s:?}"
        );
        assert!(!s.iter().any(|x| x.contains("snapshot")));
    }

    /// A change to the dictionary or to the client texts runs the dictionary of terms test (the
    /// Instruction's table, `ce/engine/crates/engine/data/chart-291.yaml`, is a file of `engine`,
    /// so a change to it runs every golden test).
    #[test]
    fn the_dictionary_and_the_texts_run_the_terms_test() {
        for file in [
            "spec/terms.yaml",
            "ce/engine/app/lib/features/x/x.dart",
            "ce/engine/docs/help/07-retail.md",
        ] {
            let p = plan(&files(&[file]), &ws());
            let s = shown(&steps(&p, &ws(), &areas(), true));
            assert!(
                s.iter()
                    .any(|x| x.contains("test(/^(") && x.contains("terms")),
                "{file}: {s:?}"
            );
        }
        // The table of reads covers the account names table of Інструкція № 291.
        let p = plan_with(
            &files(&["ce/engine/crates/engine/data/chart-291.yaml"]),
            &ws(),
            &[("ce/engine/crates/engine", "golden-lib:terms")],
        );
        assert!(p.golden_modules.contains(TERMS_TEST), "{p:?}");
        // The code of xtask is not one of the program's texts.
        let p = plan(&files(&["ce/engine/xtask/src/main.rs"]), &ws());
        assert!(!p.golden_modules.contains(TERMS_TEST), "{p:?}");
    }

    #[test]
    fn a_manifest_change_is_everything() {
        let p = plan(&files(&["ce/Cargo.lock"]), &ws());
        assert!(p.everything);
        let s = shown(&steps(&p, &ws(), &areas(), true));
        assert!(
            s.contains(&"cargo nextest run --workspace".to_string()),
            "{s:?}"
        );
    }

    #[test]
    fn docs_run_the_documentation_tests() {
        let p = plan(&files(&["docs/guide/invariants.md"]), &ws());
        let s = shown(&steps(&p, &ws(), &areas(), true));
        assert_eq!(s.len(), 1, "{s:?}");
        assert!(
            s[0].contains("package(server)") && s[0].contains("book|"),
            "{s:?}"
        );
    }

    /// `ws()` plus the shared leaf `rpc-kit` (and `uk-words` under it), which `server` depends on.
    fn ws_with_leaves() -> Vec<Crate> {
        let mut ws = ws();
        ws.push(krate("uk-words", &[]));
        ws.push(krate("rpc-kit", &["uk-words"]));
        if let Some(server) = ws.iter_mut().find(|c| c.name == "server") {
            server.deps.push(Dep {
                name: "rpc-kit".into(),
                kind: DepKind::Normal,
            });
        }
        ws
    }

    const SERVICE_CHECK: &str = "CARGO_TARGET_DIR=\"${TMPDIR:-$HOME/tmp/bookkeeping}/assistant-target\" \
                                 make -C .. --no-print-directory assistant-check";
    const CLIENT_CHECK: &str = "make -C .. --no-print-directory assistant-client-test";

    /// «Процес релізу той самий»: a change to the service runs its own gate, built into its own
    /// target directory, and nothing of the program.
    #[test]
    fn a_change_of_the_service_runs_its_checks_only() {
        for file in [
            format!("{SERVICE}engine/crates/app/src/usecases/run_start.rs"),
            format!("{SERVICE}Cargo.toml"),
            format!("{SERVICE}Cargo.lock"),
            format!("{SERVICE}engine/xtask/src/main.rs"),
            format!("{SERVICE}prices.yaml"),
        ] {
            let p = plan(&files(&[&file]), &ws_with_leaves());
            assert!(p.service && !p.rust && !p.saas_client, "{file}: {p:?}");
            let s = shown(&steps(&p, &ws_with_leaves(), &areas(), true));
            assert_eq!(s, [SERVICE_CHECK], "{file}");
        }
    }

    /// … a change of a leaf the service shares runs the checks of both.
    #[test]
    fn a_change_of_a_shared_leaf_runs_the_program_and_the_service() {
        for file in [
            "ce/engine/crates/rpc-kit/src/registry.rs",
            "ce/engine/crates/rpc-kit/tests/envelope.rs",
            "ce/engine/crates/uk-words/src/lib.rs",
        ] {
            let p = plan(&files(&[file]), &ws_with_leaves());
            assert!(p.service, "{file}: {p:?}");
            let s = shown(&steps(&p, &ws_with_leaves(), &areas(), true));
            assert!(s.contains(&SERVICE_CHECK.to_string()), "{file}: {s:?}");
            assert!(
                s.iter().any(
                    |x| x.contains("cargo nextest run") && x.contains("package(rpc-kit)")
                        || x.contains("package(uk-words)")
                ),
                "{file}: {s:?}"
            );
            assert!(
                s.contains(&"cargo clippy --workspace --all-targets -- -D warnings".to_string()),
                "{file}: {s:?}"
            );
        }
        // A crate of the program that the service does not depend on does not run the service
        // checks.
        let p = plan(
            &files(&["ce/modules/vat/backend/src/lib.rs"]),
            &ws_with_leaves(),
        );
        assert!(!p.service, "{p:?}");
    }

    /// A change to the client routes runs the golden tests that read the client or carry its rules
    /// (the declared table of outside_reads; here a table with the same rows, since the tests of
    /// `xtask-private` check the real one), not only `terms`: otherwise `ui_targets` would be left
    /// out.
    #[test]
    fn a_change_of_the_client_runs_the_backend_tests_that_read_it() {
        let reads = [
            ("ce/engine/app/lib", "golden:ui_targets"),
            ("ce/engine/app/lib", "golden:client_meta"),
            ("ce/engine/app/lib", "golden:client_methods"),
            ("ce/engine/app/lib", "golden:regforms_visible"),
            ("ce/engine/app/lib", "golden:code_of_inventory"),
            ("ce/engine/app/lib", "golden-lib:terms"),
            ("ce/engine/app/lib", "golden-lib:snapshot"),
        ];
        let p = plan_with(
            &files(&["ce/engine/app/lib/shell/routes.dart"]),
            &ws(),
            &reads,
        );
        for m in [
            "ui_targets",
            "client_meta",
            "client_methods",
            "regforms_visible",
            "code_of_inventory",
            "terms",
        ] {
            assert!(p.golden_modules.contains(m), "{m}: {p:?}");
        }
        assert!(
            p.reader_snapshot,
            "the snapshot ports the logic of the reports of the client"
        );
        let s = shown(&steps(&p, &ws(), &BTreeMap::new(), true));
        assert!(s.iter().any(|x| x.contains("ui_targets")), "{s:?}");
    }

    /// A change to the SaaS client runs only its tests. A change to ce/engine/app/ (which the
    /// package imports) does not run them, because an agent's cycle runs only the cheap affected
    /// checks; it only reminds, and final-check.sh runs them on the merge.
    #[test]
    fn app_reminds_of_the_saas_client_and_the_saas_client_runs_its_tests() {
        let p = plan(
            &files(&["ce/engine/app/lib/shell/top_bar.dart"]),
            &ws_with_leaves(),
        );
        assert!(p.saas_reminder && !p.saas_client, "{p:?}");
        let s = shown(&steps(&p, &ws_with_leaves(), &areas(), true));
        assert!(!s.contains(&CLIENT_CHECK.to_string()), "{s:?}");
        assert!(
            s.iter().any(|x| x.contains("client_methods")),
            "the checks of the program stay: {s:?}"
        );
        assert!(!s.contains(&SERVICE_CHECK.to_string()), "{s:?}");
        assert!(SAAS_REMINDER.contains("make assistant-client-test"));
        assert!(SAAS_REMINDER.contains("tools/agents/final-check.sh"));
        // A golden test checks that the integrator's gate keeps the link (final-check.sh runs the
        // target), because the script is outside the program
        // (`outside_ce_sources::the_reminder_of_the_saas_client_is_a_step_of_the_final_check`).
        for file in [
            format!("{SAAS_CLIENT}lib/main.dart"),
            format!("{SAAS_CLIENT}test/main_test.dart"),
            format!("{SAAS_CLIENT}pubspec.yaml"),
        ] {
            let p = plan(&files(&[&file]), &ws_with_leaves());
            let s = shown(&steps(&p, &ws_with_leaves(), &areas(), true));
            assert_eq!(s, [CLIENT_CHECK], "{file}");
        }
    }

    /// A change of the client package of a module over the books runs its gate
    /// only; its server part is a crate of the workspace, as any.
    #[test]
    fn the_client_of_a_module_over_the_books_runs_its_gate() {
        for file in [
            "ce/modules/sample/client/lib/sample.dart",
            "ce/modules/sample/client/pubspec.yaml",
        ] {
            let p = plan(&files(&[file]), &ws_with_leaves());
            assert!(p.module_client && !p.rust && !p.client, "{file}: {p:?}");
            let s = shown(&steps(&p, &ws_with_leaves(), &areas(), true));
            assert_eq!(s, [MODULE_CLIENT_STEP], "{file}");
        }
        assert!(!is_module_client("ce/modules/sample/backend/src/lib.rs"));
        assert!(!is_module_client("ce/modules/sample/module.toml"));
    }

    #[test]
    fn a_manifest_of_a_module_runs_the_check_of_the_modules() {
        for f in [
            "ce/modules/trade/module.toml",
            "ce/engine/docs/api/README.md",
            "ce/engine/app/lib/features/trade/trade_module.dart",
            "ce/modules/sample/client/lib/features/sample/sample_module.dart",
        ] {
            let p = plan(&files(&[f]), &ws());
            let s = shown(&steps(&p, &ws(), &areas(), true));
            assert!(
                s.contains(&"cargo xtask check-deps modules".to_string()),
                "{f}: {s:?}"
            );
        }
    }

    #[test]
    fn the_makefile_and_the_release_run_their_checks() {
        let p = plan(&files(&["Makefile"]), &ws());
        let s = shown(&steps(&p, &ws(), &areas(), true));
        assert_eq!(s, ["cargo xtask check-deps edition"]);
        // The Community release script triggers the edition rule.
        let p = plan(&files(&["release/build-ce.sh"]), &ws());
        let s = shown(&steps(&p, &ws(), &areas(), true));
        assert!(
            s.contains(&"cargo xtask check-deps edition".to_string()),
            "{s:?}"
        );
        // release/build.sh, the shared script of the private releases (no rule of the edition),
        // has its tests in release/test (Н6 of the review)
        let p = plan(&files(&["release/build.sh"]), &ws());
        let s = shown(&steps(&p, &ws(), &areas(), true));
        assert_eq!(s, ["make -C .. --no-print-directory release-check-test"]);
        // A test of xtask reads final-check.sh.
        let p = plan(&files(&["tools/agents/final-check.sh"]), &ws());
        assert!(p.tests_only.contains("xtask"), "{p:?}");
        for file in [
            "release/bundle_check.js",
            "release/edition-markers.txt",
            "release/edition-markers-ee.txt",
            "release/ee-ledgerd-markers.txt",
            "release/test/bundle_check.test.js",
        ] {
            let p = plan(&files(&[file]), &ws());
            let s = shown(&steps(&p, &ws(), &areas(), true));
            assert_eq!(
                s,
                ["make -C .. --no-print-directory release-check-test"],
                "{file}"
            );
            // The markers are read by the tests of the SaaS client too: checked on the merge.
            assert!(p.saas_reminder, "{file}");
        }
        // With Rust changed the whole check-deps runs already.
        let p = plan(&files(&["Makefile", "ce/engine/xtask/src/main.rs"]), &ws());
        let s = shown(&steps(&p, &ws(), &areas(), true));
        assert!(
            !s.contains(&"cargo xtask check-deps edition".to_string()),
            "{s:?}"
        );
        assert!(s.contains(&"cargo xtask check-deps".to_string()), "{s:?}");
    }

    /// A file moved from a shared leaf into the service runs the checks of both sides
    /// (`git diff --no-renames` gives both names).
    #[test]
    fn a_file_moved_between_a_leaf_and_the_service_runs_both() {
        let moved = files(&[
            "ce/engine/crates/rpc-kit/src/call.rs",
            &format!("{SERVICE}engine/crates/domain/src/call.rs"),
        ]);
        let p = plan(&moved, &ws_with_leaves());
        let s = shown(&steps(&p, &ws_with_leaves(), &areas(), true));
        assert!(s.contains(&SERVICE_CHECK.to_string()), "{s:?}");
        assert!(s.iter().any(|x| x.contains("package(rpc-kit)")), "{s:?}");
    }

    /// In the open edition (no service, no SaaS client) the steps of the service and of the client
    /// are not planned, a line says so, and no reminder of the client is printed.
    #[test]
    fn the_open_edition_plans_no_step_of_the_service() {
        let p = plan(
            &files(&[
                "ce/engine/crates/rpc-kit/src/registry.rs",
                "ce/engine/app/lib/main.dart",
            ]),
            &ws_with_leaves(),
        );
        assert!(p.service && p.saas_reminder);
        let (open, notes) = for_edition(
            Plan {
                saas_client: true,
                ..p
            },
            false,
            false,
        );
        let s = shown(&steps(&open, &ws_with_leaves(), &areas(), true));
        assert!(!s.contains(&SERVICE_CHECK.to_string()), "{s:?}");
        assert!(!s.contains(&CLIENT_CHECK.to_string()), "{s:?}");
        assert!(
            s.iter().any(|x| x.contains("package(rpc-kit)")),
            "the program stays: {s:?}"
        );
        assert_eq!(
            notes,
            [
                "редакція без сервісу помічника: `make assistant-check` не плановано",
                "редакція без клієнта SaaS: `make assistant-client-test` не плановано",
            ]
        );
        // With the service and the client: their steps, and the reminder for ce/engine/app/
        let p = plan(
            &files(&[
                "ce/engine/crates/rpc-kit/src/registry.rs",
                "ce/engine/app/lib/main.dart",
            ]),
            &ws_with_leaves(),
        );
        let (ours, notes) = for_edition(p, true, true);
        assert!(ours.service);
        assert_eq!(notes, [SAAS_REMINDER]);
    }

    #[test]
    fn areas_map_modules_to_folders() {
        let a = areas();
        assert_eq!(a["vat"], ["vat", "vat-corrections"]);
        assert_eq!(a["cash"], ["cash"]);
    }
}
