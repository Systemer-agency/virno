//! `cargo xtask modules`: the tools for the author of a module:
//!
//! * `list`: every module (its tier, order, crate, requirements) and the modules of every edition;
//! * `check <code>…`: one module alone, that is, its `module.toml` against its crate and client
//!   files, and the dependencies of its crate (for an extension, the rules of
//!   `check-deps --module`; for a ledger module, the findings of the check `deps` on its crate);
//! * `locate <code>`: `<tier>\t<folder of its crate>`, for `make module-check`;
//! * `sync [--check]`: writes the modules of every edition crate from the `module.toml` of its
//!   modules (`src/modules_generated.rs`, and the dependencies between `# modules:begin` and
//!   `# modules:end` of its `Cargo.toml`); `--check` writes nothing and fails on a stale file;
//! * `new <code> [--tier ledger|extension] [--name <назва>]`: a new module folder from the template
//!   of its tier (`modules/template`, `modules/sample`), made a member of the workspace and, for a
//!   ledger module, a module of the editions.
//!
//! The check `modules` of `cargo xtask check-deps` reports the same problems (checks/modules.rs):
//! the gate fails on a manifest that does not match its module and on a stale edition.
//!
//! **An edition crate** (`edition-community`) declares the folders of its modules,
//!
//! ```toml
//! [package.metadata.oblik.edition]
//! modules = ["../modules"]       # from the folder of the crate
//! ```
//!
//! and includes the generated table in its root (`include!("modules_generated.rs")`): `MODULES`,
//! the ledger modules of those folders that are not examples, sorted by `order`. An extension is
//! never a module of an edition: nothing depends on it normally (the check `deps`), so by
//! construction the open build is green without it.

pub mod manifest;

mod generate;
mod scaffold;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::Value as Json;
use toml::{Table, Value};

use crate::ratchet::{self, Findings};
use crate::workspace;
use manifest::{Manifest, Tier};

pub use generate::{Output, members, outputs};

/// The file in a module folder that the tools read.
pub const MANIFEST: &str = "module.toml";
/// The folder in `ce/` that holds the module folders.
pub const MODULES_DIR: &str = "modules";
/// The API reference with the table «Модулі» (`ledgerd api-docs`), in `ce/`: the name and the
/// requirements of every module of the open build, as the build computes them.
pub const API_README: &str = "engine/docs/api/README.md";

const USAGE: &str = "\
cargo xtask modules — the tools of the author of a module (ce/engine/xtask/README.md)

USAGE:
    cargo xtask modules list                  every module: tier, order, crate, requirements;
                                              the modules of every edition
    cargo xtask modules check <CODE>…         one module alone: module.toml against its crate and
                                              client, the dependencies of its crate
    cargo xtask modules locate <CODE>         `<tier>\\t<folder of its crate>` (make module-check)
    cargo xtask modules sync [--check]        write the modules of every edition crate from
                                              module.toml (--check: write nothing, fail when stale)
    cargo xtask modules new <CODE> [--tier ledger|extension] [--name <НАЗВА>]
                                              a new module from the template of its tier
                                              (ledger: modules/template, extension — the default:
                                              modules/sample)";

/// The path written with `/`, relative to `base` if it is inside `base`.
pub fn shown(path: &Path, base: &Path) -> String {
    match path.strip_prefix(base) {
        Ok(rel) => workspace::slash_path(rel),
        Err(_) => path.display().to_string(),
    }
}

/// The path as the file system resolves it (following links), otherwise as given.
fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// What the tools read from the crate of a module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrateFacts {
    /// `package.name`.
    pub package: String,
    /// The Rust name of the library (the package name with `_` for `-`, or `[lib] name`).
    pub lib: String,
    /// `[package.metadata.oblik] tier` and `code`.
    pub tier: Option<String>,
    pub code: Option<String>,
    /// The text of the crate root (`src/lib.rs`, or `[lib] path`).
    pub root: String,
}

/// A `module.toml` and what its module is made of.
#[derive(Debug, Clone)]
pub struct Loaded {
    /// The file, relative to `ce/` (`modules/trade/module.toml`).
    pub shown: String,
    /// The folder of the module.
    pub dir: PathBuf,
    /// The folder name, which must be the code of the module.
    pub folder: String,
    pub manifest: Result<Manifest, Vec<String>>,
    /// `None` when the manifest does not read.
    pub krate: Option<Result<CrateFacts, String>>,
    /// The text of every `[[client]]` file, in order.
    pub clients: Vec<Result<String, String>>,
}

/// A workspace crate, as `cargo metadata` reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceCrate {
    pub name: String,
    pub dir: PathBuf,
    /// `[package.metadata.oblik] tier`.
    pub tier: Option<String>,
}

/// An edition crate: `[package.metadata.oblik.edition]`.
#[derive(Debug, Clone)]
pub struct Edition {
    pub package: String,
    pub dir: PathBuf,
    /// The folders that hold its module folders.
    pub roots: Vec<PathBuf>,
    /// The names of `[workspace.dependencies]`: a dependency the sync writes is
    /// `{ workspace = true }` when its crate is there, a path otherwise.
    pub workspace_deps: BTreeSet<String>,
    /// The text of its `Cargo.toml`.
    pub cargo_toml: String,
    /// Problems found in its declaration.
    pub problems: Vec<String>,
}

/// A row of the table «Модулі» in the API reference ([`API_README`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiRow {
    pub code: String,
    pub name: String,
    pub requires: BTreeSet<String>,
}

/// A problem: the key of the check `modules` (`<file>: <what>`), where, and the folder of the
/// module it is about (for `modules check <code>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub key: String,
    pub at: String,
    pub module: Option<String>,
}

/// Every module of `ce/modules`, the workspace crates and its edition crates.
#[derive(Debug, Clone)]
pub struct Tree {
    /// `ce/`: the folder that paths in messages are relative to.
    pub root: PathBuf,
    pub modules: Vec<Loaded>,
    pub crates: Vec<WorkspaceCrate>,
    pub editions: Vec<Edition>,
    /// The table of the API reference; empty if the file does not exist.
    pub api: Vec<ApiRow>,
}

/// The crates and the edition crates of `cargo metadata --no-deps` JSON.
pub fn parse_workspace(json: &str) -> Result<(Vec<WorkspaceCrate>, Vec<Edition>), String> {
    let v: Json = serde_json::from_str(json).map_err(|e| format!("cargo metadata JSON: {e}"))?;
    let workspace_deps: BTreeSet<String> = v["workspace_root"]
        .as_str()
        .and_then(|root| std::fs::read_to_string(Path::new(root).join("Cargo.toml")).ok())
        .and_then(|text| text.parse::<Table>().ok())
        .and_then(|t| {
            t.get("workspace")?
                .get("dependencies")?
                .as_table()
                .map(|d| d.keys().cloned().collect())
        })
        .unwrap_or_default();
    let mut crates = Vec::new();
    let mut editions = Vec::new();
    for p in v["packages"].as_array().into_iter().flatten() {
        let name = p["name"].as_str().unwrap_or("?").to_string();
        let manifest = PathBuf::from(p["manifest_path"].as_str().unwrap_or(""));
        let dir = canonical(manifest.parent().unwrap_or(&manifest));
        let oblik = &p["metadata"]["oblik"];
        crates.push(WorkspaceCrate {
            name: name.clone(),
            dir: dir.clone(),
            tier: oblik["tier"].as_str().map(str::to_string),
        });
        let decl = &oblik["edition"];
        if decl.is_null() {
            continue;
        }
        let mut problems = Vec::new();
        match decl.as_object() {
            Some(keys) => {
                for key in keys.keys().filter(|k| *k != "modules") {
                    problems.push(format!("unknown key `{key}` (known: modules)"));
                }
            }
            None => problems.push("`[package.metadata.oblik.edition]` is not a table".to_string()),
        }
        let roots: Vec<PathBuf> = decl["modules"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Json::as_str)
            .map(|r| canonical(&dir.join(r)))
            .collect();
        if roots.is_empty() {
            problems.push(
                "no `modules`: the folders of the module folders of the edition, from its crate"
                    .to_string(),
            );
        }
        let cargo_toml = std::fs::read_to_string(&manifest)
            .map_err(|e| format!("{}: {e}", manifest.display()))?;
        editions.push(Edition {
            package: name,
            dir,
            roots,
            workspace_deps: workspace_deps.clone(),
            cargo_toml,
            problems,
        });
    }
    crates.sort_by(|a, b| a.name.cmp(&b.name));
    editions.sort_by(|a, b| a.package.cmp(&b.package));
    Ok((crates, editions))
}

/// The rows of the table «Модулі» of [`API_README`]: `| [`code`](code.md) Name | What |
/// `req`, `req` | …`.
pub fn parse_api(text: &str) -> Vec<ApiRow> {
    let backticked = |cell: &str| -> Vec<String> {
        cell.split('`')
            .skip(1)
            .step_by(2)
            .map(str::to_string)
            .collect()
    };
    let mut out = Vec::new();
    let mut in_table = false;
    for line in text.lines() {
        if line.starts_with("| Модуль |") {
            in_table = true;
            continue;
        }
        if !in_table {
            continue;
        }
        if !line.starts_with('|') {
            break;
        }
        let cells: Vec<&str> = line.split('|').map(str::trim).collect();
        let [_, first, _, requires, ..] = cells.as_slice() else {
            continue;
        };
        let Some(code) = backticked(first).into_iter().next() else {
            continue;
        };
        let name = first
            .split_once(')')
            .map_or("", |(_, rest)| rest)
            .trim()
            .to_string();
        out.push(ApiRow {
            code,
            name,
            requires: backticked(requires).into_iter().collect(),
        });
    }
    out
}

/// Reads what the tools need from the crate in `dir`.
fn crate_facts(dir: &Path) -> Result<CrateFacts, String> {
    let path = dir.join("Cargo.toml");
    let text = std::fs::read_to_string(&path).map_err(|_| "no Cargo.toml".to_string())?;
    let table: Table = text
        .parse()
        .map_err(|e: toml::de::Error| format!("Cargo.toml: {}", e.message()))?;
    let package = table
        .get("package")
        .and_then(Value::as_table)
        .ok_or("Cargo.toml: no [package]")?;
    let name = package
        .get("name")
        .and_then(Value::as_str)
        .ok_or("Cargo.toml: no package.name")?
        .to_string();
    let lib = table.get("lib").and_then(Value::as_table);
    let oblik = package
        .get("metadata")
        .and_then(|m| m.get("oblik"))
        .and_then(Value::as_table);
    let meta = |key: &str| {
        oblik
            .and_then(|o| o.get(key))
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let root_path = lib
        .and_then(|l| l.get("path"))
        .and_then(Value::as_str)
        .unwrap_or("src/lib.rs");
    let root = std::fs::read_to_string(dir.join(root_path))
        .map_err(|_| format!("no crate root {root_path}"))?;
    Ok(CrateFacts {
        lib: lib
            .and_then(|l| l.get("name"))
            .and_then(Value::as_str)
            .map_or_else(|| name.replace('-', "_"), str::to_string),
        package: name,
        tier: meta("tier"),
        code: meta("code"),
        root,
    })
}

/// Reads `<dir>/module.toml` and what its module is made of.
pub fn load_module(dir: &Path, root: &Path) -> Result<Loaded, String> {
    let file = dir.join(MANIFEST);
    let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    let manifest = manifest::parse(&text, dir);
    let (krate, clients) = match &manifest {
        Err(_) => (None, Vec::new()),
        Ok(m) => (
            Some(crate_facts(&m.backend())),
            m.client
                .iter()
                .map(|c| {
                    std::fs::read_to_string(&c.path).map_err(|_| format!("no file {}", c.file))
                })
                .collect(),
        ),
    };
    Ok(Loaded {
        shown: shown(&file, root),
        dir: dir.to_path_buf(),
        folder: dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        manifest,
        krate,
        clients,
    })
}

/// The module folders of `dir` (the folders with a `module.toml`), sorted.
fn module_dirs(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for e in entries {
        let path = e.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        if path.join(MANIFEST).is_file() {
            out.push(canonical(&path));
        }
    }
    out.sort();
    Ok(out)
}

impl Tree {
    /// Reads the modules of `root` (`ce/`) and of the folders its editions name, using `metadata`,
    /// the output of `cargo metadata --no-deps` for the workspace.
    pub fn load(root: &Path, metadata: &str) -> Result<Tree, String> {
        let root = canonical(root);
        let (crates, editions) = parse_workspace(metadata)?;
        let mut folders = vec![canonical(&root.join(MODULES_DIR))];
        for e in &editions {
            folders.extend(e.roots.iter().cloned());
        }
        let mut seen = BTreeSet::new();
        let mut modules = Vec::new();
        for folder in folders {
            for dir in module_dirs(&folder)? {
                if seen.insert(dir.clone()) {
                    modules.push(load_module(&dir, &root)?);
                }
            }
        }
        let api = std::fs::read_to_string(root.join(API_README))
            .map(|t| parse_api(&t))
            .unwrap_or_default();
        Ok(Tree {
            root,
            modules,
            crates,
            editions,
            api,
        })
    }

    /// The modules whose manifest parses.
    pub fn manifests(&self) -> impl Iterator<Item = (&Loaded, &Manifest)> {
        self.modules
            .iter()
            .filter_map(|l| l.manifest.as_ref().ok().map(|m| (l, m)))
    }

    /// The module with the code `code`.
    pub fn module(&self, code: &str) -> Option<(&Loaded, &Manifest)> {
        self.manifests().find(|(_, m)| m.code == code)
    }

    /// Every problem except the stale files.
    pub fn problems(&self) -> Vec<Problem> {
        let mut out = Vec::new();
        let mut by_code: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        let mut by_crate: BTreeMap<PathBuf, Vec<&str>> = BTreeMap::new();
        for l in &self.modules {
            let mut push = |what: String| {
                out.push(Problem {
                    key: format!("{}: {what}", l.shown),
                    at: l.shown.clone(),
                    module: Some(l.folder.clone()),
                });
            };
            let m = match &l.manifest {
                Err(problems) => {
                    for p in problems {
                        push(p.clone());
                    }
                    continue;
                }
                Ok(m) => m,
            };
            by_code.entry(&m.code).or_default().push(&l.shown);
            by_crate
                .entry(canonical(&m.backend()))
                .or_default()
                .push(&l.shown);
            match &l.krate {
                None => {}
                Some(Err(e)) => push(format!("its crate {}: {e}", manifest::BACKEND)),
                Some(Ok(k)) => {
                    for p in crate_problems(m, k) {
                        push(p);
                    }
                }
            }
            for (c, text) in m.client.iter().zip(&l.clients) {
                match text {
                    Err(e) => push(format!("client `{}`: {e}", c.name)),
                    Ok(t) if !declares(t, &c.name) => push(format!(
                        "client `{}`: {} declares no `{} = ClientModule(`",
                        c.name, c.file, c.name
                    )),
                    Ok(_) => {}
                }
            }
            for p in self.requires_problems(m) {
                push(p);
            }
        }
        for (code, files) in &by_code {
            if files.len() > 1 {
                for f in files {
                    out.push(Problem {
                        key: format!("{f}: the code `{code}` is the code of another module too"),
                        at: files.join(", "),
                        module: Some((*code).to_string()),
                    });
                }
            }
        }
        for c in &self.crates {
            let module = workspace::is_module_crate(&c.name)
                || c.tier.as_deref() == Some(Tier::Extension.as_str());
            if module && !by_crate.contains_key(&c.dir) {
                out.push(Problem {
                    key: format!(
                        "crate `{}`: a module without {MANIFEST} (its folder is \
                         modules/<code>/, the crate in modules/<code>/{})",
                        c.name,
                        manifest::BACKEND
                    ),
                    at: shown(&c.dir, &self.root),
                    module: c.name.strip_prefix("mod-").map(str::to_string),
                });
            }
        }
        for e in &self.editions {
            let at = format!("{}/Cargo.toml", shown(&e.dir, &self.root));
            let generated = outputs(self, e).err().unwrap_or_default();
            for p in e.problems.iter().chain(&generated) {
                out.push(Problem {
                    key: format!("edition `{}`: {p}", e.package),
                    at: at.clone(),
                    module: None,
                });
            }
        }
        out.sort_by(|a, b| a.key.cmp(&b.key));
        out.dedup_by(|a, b| a.key == b.key);
        out
    }

    /// The requirements of `m` against the modules and the reference of the API, and its name.
    fn requires_problems(&self, m: &Manifest) -> Vec<String> {
        let mut out = Vec::new();
        for r in &m.requires {
            match self.module(r) {
                _ if *r == m.code => out.push(format!("`requires`: `{r}` is the module itself")),
                None => out.push(format!("`requires`: no module `{r}`")),
                Some((_, req)) if req.tier != Tier::Ledger || req.example => out.push(format!(
                    "`requires`: `{r}` is no ledger module of an edition: a module requires \
                     what the editions compose"
                )),
                Some(_) => {}
            }
        }
        if let Some(row) = self.api.iter().find(|r| r.code == m.code) {
            let declared: BTreeSet<String> = m.requires.iter().cloned().collect();
            if declared != row.requires {
                out.push(format!(
                    "`requires = {:?}`: the build computes {:?} (the column «Потребує» of {API_README})",
                    declared, row.requires
                ));
            }
            if m.name != row.name {
                out.push(format!(
                    "`name = \"{}\"`: the module is named «{}» in its code ({API_README})",
                    m.name, row.name
                ));
            }
        }
        out
    }

    /// The generated files that differ from what [`outputs`] writes (their shown paths).
    pub fn stale(&self) -> Vec<String> {
        let mut out = Vec::new();
        for e in &self.editions {
            if let Ok(files) = outputs(self, e) {
                out.extend(
                    files
                        .into_iter()
                        .filter(|f| f.current.as_deref() != Some(f.text.as_str()))
                        .map(|f| f.shown),
                );
            }
        }
        out
    }
}

/// Whether the Dart text declares the value `name` (`final <name> = ClientModule(`, or `const`).
fn declares(text: &str, name: &str) -> bool {
    text.lines().any(|l| {
        let l = l.trim_start();
        l.strip_prefix("final ")
            .or_else(|| l.strip_prefix("const "))
            .and_then(|rest| rest.strip_prefix(name))
            .is_some_and(|rest| rest.trim_start().starts_with("= ClientModule("))
    })
}

/// Whether the crate root declares `pub struct <type_name>`.
fn declares_type(root: &str, type_name: &str) -> bool {
    let needle = format!("pub struct {type_name}");
    root.match_indices(&needle).any(|(at, _)| {
        root.get(at + needle.len()..)
            .and_then(|rest| rest.chars().next())
            .is_some_and(|c| !c.is_ascii_alphanumeric() && c != '_')
    })
}

/// The problems of a manifest checked against its crate.
fn crate_problems(m: &Manifest, k: &CrateFacts) -> Vec<String> {
    let mut out = Vec::new();
    let ledger_name = format!("mod-{}", m.code);
    match m.tier {
        Tier::Ledger => {
            if k.package != ledger_name {
                out.push(format!(
                    "the crate `{}` of a ledger module is named `{ledger_name}`",
                    k.package
                ));
            }
            if let Some(t) = &k.tier {
                out.push(format!(
                    "the crate `{}` declares `[package.metadata.oblik] tier = \"{t}\"`: a ledger \
                     module does not",
                    k.package
                ));
            }
        }
        Tier::Extension => {
            if workspace::is_module_crate(&k.package) {
                out.push(format!(
                    "the crate `{}` of an extension is not named `mod-*`",
                    k.package
                ));
            }
            if k.tier.as_deref() != Some(Tier::Extension.as_str()) {
                out.push(format!(
                    "the crate `{}` has no `[package.metadata.oblik] tier = \"extension\"`",
                    k.package
                ));
            }
            if k.code.as_deref() != Some(m.code.as_str()) {
                out.push(format!(
                    "the crate `{}` has no `[package.metadata.oblik] code = \"{}\"`",
                    k.package, m.code
                ));
            }
        }
    }
    if !declares_type(&k.root, &m.type_name) {
        out.push(format!(
            "`type = \"{}\"`: the crate root of `{}` has no `pub struct {}`",
            m.type_name, k.package, m.type_name
        ));
    }
    out
}

/// The findings of `cargo xtask check-deps --module <dir>` for the crates of an extension in `dir`,
/// inside the workspace `root` or outside it: whether the tier `extension` is declared and its
/// rules are kept (`checks::deps::extension`). No allowlist accepts a finding. Also returns the
/// number of crates.
pub fn extension_findings(root: &Path, dir: &Path) -> Result<(Findings, usize), String> {
    let platform: BTreeSet<String> =
        workspace::parse_metadata(&workspace::cargo_metadata(root)?, root)?
            .into_iter()
            .map(|c| c.name)
            .collect();
    let crates = workspace::module_crates(&workspace::cargo_metadata(dir)?, dir, &platform)?;
    let mut findings = Findings::new();
    for c in &crates {
        if c.tier != workspace::Tier::Extension {
            ratchet::flag(
                &mut findings,
                format!(
                    "{} tier: no `[package.metadata.oblik] tier = \"extension\"`",
                    c.name
                ),
                format!("{}/Cargo.toml", c.dir),
            );
        }
        crate::checks::deps::extension(c, &mut findings);
    }
    Ok((findings, crates.len()))
}

/// The findings of the check `deps` on the crate of a ledger module that its allowlist does not
/// accept.
fn ledger_findings(root: &Path, package: &str) -> Result<Findings, String> {
    let input = workspace::load(root)?;
    let findings = crate::checks::deps::run(&input)?;
    let allow = match std::fs::read_to_string(root.join("engine/xtask/allow/deps.txt")) {
        Ok(text) => ratchet::parse(&text)?,
        Err(_) => ratchet::Allowlist::new(),
    };
    let prefix = format!("{package} ");
    Ok(findings
        .into_iter()
        .filter(|(key, _)| key.starts_with(&prefix) && !allow.contains_key(key))
        .collect())
}

/// `cargo xtask modules …`.
pub fn run(args: &[String]) -> Result<ExitCode, String> {
    let Some((cmd, rest)) = args.split_first() else {
        println!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    };
    let root = workspace::backend_root();
    match cmd.as_str() {
        "list" if rest.is_empty() => {
            list(&load(&root)?);
            Ok(ExitCode::SUCCESS)
        }
        "check" if !rest.is_empty() => check(&root, rest),
        "locate" => {
            let [code] = rest else {
                return Err(format!("locate: one code\n\n{USAGE}"));
            };
            let tree = load(&root)?;
            let (_, m) = tree
                .module(code)
                .ok_or_else(|| format!("no module `{code}` (cargo xtask modules list)"))?;
            println!("{}\t{}", m.tier.as_str(), m.backend().display());
            Ok(ExitCode::SUCCESS)
        }
        "sync" => match rest {
            [] => sync(&load(&root)?, false),
            [flag] if flag == "--check" => sync(&load(&root)?, true),
            _ => Err(format!("sync: unexpected arguments {rest:?}\n\n{USAGE}")),
        },
        "new" => scaffold::run(&root, rest),
        "help" | "--help" | "-h" => {
            println!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        _ => Err(format!("modules: unexpected arguments {args:?}\n\n{USAGE}")),
    }
}

/// The tree of the workspace `root` (`ce/`).
pub fn load(root: &Path) -> Result<Tree, String> {
    Tree::load(root, &workspace::cargo_metadata(root)?)
}

fn list(tree: &Tree) {
    println!(
        "{:<12} {:<9} {:>5}  {:<16} {:<18} folder",
        "code", "tier", "order", "crate", "requires"
    );
    let mut rows: Vec<&Loaded> = tree.modules.iter().collect();
    rows.sort_by_key(|l| match &l.manifest {
        Ok(m) => (m.example, m.tier, m.order.unwrap_or(0), m.code.clone()),
        Err(_) => (true, Tier::Extension, i64::MAX, l.folder.clone()),
    });
    for l in rows {
        let Ok(m) = &l.manifest else {
            println!(
                "{:<12} (does not read: cargo xtask modules check {})",
                l.folder, l.folder
            );
            continue;
        };
        let krate = match &l.krate {
            Some(Ok(k)) => k.package.clone(),
            _ => "?".to_string(),
        };
        let order = m.order.map(|o| o.to_string()).unwrap_or_default();
        let example = if m.example { "  (example)" } else { "" };
        println!(
            "{:<12} {:<9} {:>5}  {:<16} {:<18} {}{example}",
            m.code,
            m.tier.as_str(),
            order,
            krate,
            m.requires.join(","),
            shown(&m.dir, &tree.root)
        );
    }
    for e in &tree.editions {
        let codes: Vec<&str> = members(tree, e)
            .iter()
            .map(|(_, m)| m.code.as_str())
            .collect();
        println!("edition {}: {}", e.package, codes.join(", "));
    }
}

/// `modules check <code>…`.
fn check(root: &Path, codes: &[String]) -> Result<ExitCode, String> {
    let tree = load(root)?;
    let problems = tree.problems();
    let mut failed = false;
    for code in codes {
        let l = tree
            .modules
            .iter()
            .find(|l| l.folder == *code)
            .ok_or_else(|| format!("no module folder `{code}` (cargo xtask modules list)"))?;
        let mine: Vec<&Problem> = problems
            .iter()
            .filter(|p| p.module.as_deref() == Some(code.as_str()))
            .collect();
        for p in &mine {
            println!("FAIL  module {code}: {}", p.key);
        }
        failed |= !mine.is_empty();
        let (Ok(m), Some(Ok(k))) = (&l.manifest, &l.krate) else {
            continue;
        };
        let deps = match m.tier {
            Tier::Extension => extension_findings(root, &m.backend())?.0,
            Tier::Ledger => ledger_findings(root, &k.package)?,
        };
        for (key, at) in &deps {
            println!("FAIL  module {code}: {key}  ({})", at.at.join(", "));
        }
        failed |= !deps.is_empty();
        if mine.is_empty() && deps.is_empty() {
            println!(
                "ok    module {code}: {} ({}), its manifest and the dependencies of its crate",
                m.name,
                m.tier.as_str()
            );
        }
    }
    Ok(if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

/// Writes the generated files of every edition of `tree` (or, with `check_only`, reports the stale
/// ones).
pub fn write_editions(tree: &Tree, check_only: bool) -> Result<usize, String> {
    let mut stale = 0;
    for e in &tree.editions {
        let files = outputs(tree, e).map_err(|p| p.join("; "))?;
        for f in files {
            if f.current.as_deref() == Some(f.text.as_str()) {
                continue;
            }
            stale += 1;
            if check_only {
                println!("stale {}: cargo xtask modules sync", f.shown);
                continue;
            }
            std::fs::write(&f.path, &f.text).map_err(|e| format!("{}: {e}", f.shown))?;
            println!("wrote {}", f.shown);
        }
    }
    Ok(stale)
}

/// `modules sync [--check]`.
fn sync(tree: &Tree, check_only: bool) -> Result<ExitCode, String> {
    let problems = tree.problems();
    if !problems.is_empty() {
        for p in &problems {
            println!("FAIL  {}  ({})", p.key, p.at);
        }
        println!(
            "modules sync: {} problem(s); nothing written",
            problems.len()
        );
        return Ok(ExitCode::FAILURE);
    }
    let stale = write_editions(tree, check_only)?;
    if stale == 0 {
        println!(
            "ok    the editions ({}) match the module.toml of their modules",
            tree.editions
                .iter()
                .map(|e| e.package.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    Ok(if check_only && stale > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}
