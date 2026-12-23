//! The workspace as the checks see it: crates and their dependencies from `cargo metadata`, the
//! Rust sources of the scanned crates, `ownership.json` and the layer aliases. Everything is
//! plain data, so the checks run on fake trees in the unit tests.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use crate::lexer::{self, Token};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DepKind {
    Normal,
    Dev,
    Build,
}

impl DepKind {
    pub fn as_str(self) -> &'static str {
        match self {
            DepKind::Normal => "normal",
            DepKind::Dev => "dev",
            DepKind::Build => "build",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dep {
    pub name: String,
    pub kind: DepKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crate {
    pub name: String,
    /// Directory relative to `ce/` (`modules/vat/backend`).
    pub dir: String,
    /// Dependencies on other workspace crates.
    pub deps: Vec<Dep>,
    /// Dependencies on crates outside the workspace (`rusqlite`, `serde_json`), by package name
    /// (a renamed dependency keeps its package name).
    pub external: Vec<Dep>,
    /// The tier the crate declares in `[package.metadata.oblik] tier`: an extension depends on
    /// `module-sdk` alone (checks/deps.rs).
    pub tier: Tier,
}

/// The tier of a crate as its manifest declares it (`[package.metadata.oblik] tier`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tier {
    /// No declaration: the layer of the crate follows from its name (checks/deps.rs `allowed`).
    #[default]
    ByName,
    /// `tier = "extension"`: an extension, written on `module-sdk` (reads the books, keeps its
    /// own data, posts nothing).
    Extension,
}

/// The tier of a package of `cargo metadata` (`metadata.oblik.tier`); an unknown value is an error.
pub fn tier_of(package: &Value) -> Result<Tier, String> {
    let name = package["name"].as_str().unwrap_or("?");
    match package["metadata"]["oblik"]["tier"].as_str() {
        None => Ok(Tier::ByName),
        Some("extension") => Ok(Tier::Extension),
        Some(other) => Err(format!(
            "crate `{name}`: unknown `[package.metadata.oblik] tier = \"{other}\"` (known: \"extension\")"
        )),
    }
}

/// A Rust source file of a scanned crate.
#[derive(Debug, Clone)]
pub struct Unit {
    /// Path relative to `ce/`, with `/` (`modules/vat/backend/src/docs.rs`).
    pub path: String,
    pub text: String,
    pub lines: usize,
    /// Tokens of the code compiled outside tests (`#[cfg(test)]` items dropped).
    pub code: Vec<Token>,
}

impl Unit {
    pub fn new(path: &str, text: &str) -> Unit {
        Unit {
            path: path.to_string(),
            text: text.to_string(),
            lines: text.lines().count(),
            code: lexer::strip_cfg_test(lexer::tokenize(text)),
        }
    }

    /// The path relative to the crate's `src/` (`docs.rs`), when the unit is under it.
    pub fn in_src<'a>(&'a self, krate: &Crate) -> Option<&'a str> {
        self.path
            .strip_prefix(&krate.dir)
            .and_then(|p| p.strip_prefix("/src/"))
    }
}

/// Who owns which object code (`ce/engine/xtask/ownership.json`).
#[derive(Debug, Clone, Default)]
pub struct Ownership {
    /// Module code → crate (`trade` → `mod-trade`).
    pub module_crate: BTreeMap<String, String>,
    /// Object code → the modules owning an object with this code (one per kind at most).
    pub owners: BTreeMap<String, BTreeSet<String>>,
}

impl Ownership {
    pub fn parse(json: &str) -> Result<Ownership, String> {
        let v: Value =
            serde_json::from_str(json).map_err(|e| format!("ownership.json is not JSON: {e}"))?;
        let mut out = Ownership::default();
        for m in v["modules"]
            .as_array()
            .ok_or("ownership.json: no `modules`")?
        {
            let (Some(code), Some(krate)) = (m["code"].as_str(), m["crate"].as_str()) else {
                return Err("ownership.json: a module without `code`/`crate`".into());
            };
            out.module_crate.insert(code.to_string(), krate.to_string());
        }
        for (kind, map) in v.as_object().ok_or("ownership.json: not an object")? {
            let Some(map) = map.as_object() else { continue };
            for (code, owner) in map {
                let owner = owner
                    .as_str()
                    .ok_or_else(|| format!("ownership.json: {kind}.{code} is not a string"))?;
                out.owners
                    .entry(code.clone())
                    .or_default()
                    .insert(owner.to_string());
            }
        }
        Ok(out)
    }

    /// The module code registered from a crate.
    pub fn module_of(&self, krate: &str) -> Option<&str> {
        self.module_crate
            .iter()
            .find(|(_, c)| c.as_str() == krate)
            .map(|(m, _)| m.as_str())
    }
}

/// A root alias of `engine/src/lib.rs` into a layer: `core_catalogs = accounting::catalogs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alias {
    pub name: String,
    pub target: String,
}

pub fn parse_aliases(text: &str) -> Result<Vec<Alias>, String> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let Some((name, target)) = line.split_once('=') else {
            return Err(format!(
                "layers.txt:{}: expected `alias = target`, got `{line}`",
                n + 1
            ));
        };
        out.push(Alias {
            name: name.trim().to_string(),
            target: target.trim().to_string(),
        });
    }
    Ok(out)
}

/// The Cargo features of a workspace crate as `cargo metadata --no-deps` reports them: its own
/// `[features]` table and the features that each dependency entry turns on (`checks/deps.rs`: the
/// test features stay out of the release build).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CrateFeatures {
    /// `[features]`: a feature and what it turns on (`"x"`, `"dep:x"`, `"x/f"`, `"x?/f"`).
    pub table: BTreeMap<String, Vec<String>>,
    /// The dependency entries on workspace crates, in manifest order.
    pub deps: Vec<FeatureDep>,
}

/// A dependency entry with its features.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeatureDep {
    /// The package name.
    pub name: String,
    /// The name that the manifest gives the dependency (`rename`, otherwise the package name): what
    /// `"x/f"` names.
    pub key: String,
    pub kind: DepKind,
    /// `features = [...]` of the entry.
    pub features: Vec<String>,
    /// `default-features` of the entry.
    pub default_features: bool,
    pub optional: bool,
}

/// Everything the checks read.
#[derive(Debug)]
pub struct Input {
    pub crates: Vec<Crate>,
    /// The features of the workspace crates by crate name ([`parse_features`]).
    pub features: BTreeMap<String, CrateFeatures>,
    /// Sources of the scanned crates (`mod-*`, `engine`, `print`, `regforms`) by crate name.
    pub sources: BTreeMap<String, Vec<Unit>>,
    /// `Err` with the reason when `ownership.json` cannot be read.
    pub ownership: Result<Ownership, String>,
    pub aliases: Vec<Alias>,
    /// What the shared-leaf rule reads beyond the graph, by crate name ([`SHARED_LEAVES`],
    /// checks/deps.rs).
    pub leaves: BTreeMap<String, Leaf>,
    /// What the check `edition` reads (checks/edition.rs).
    pub edition: Edition,
    /// Sources of the other workspace crates (`golden-tests`, `engine-macros`, `engine-seal`;
    /// `xtask` is not a member): the static rules read them besides [`Input::sources`]
    /// (rules/newtype_transparent.rs reads every crate).
    pub extra_sources: BTreeMap<String, Vec<Unit>>,
    /// The Typst templates of the print forms (`**/templates/**.typ`, `engine/crates/print/typ`):
    /// path relative to `ce/` and text (rules/print_literals.rs).
    pub templates: Vec<(String, String)>,
    /// The file names of the compile_fail cases of `engine-seal` (`tests/seal_ui/*.rs`,
    /// `*.stderr`): rules/seal_cases.rs.
    pub seal_cases: Vec<String>,
    /// The XSD schemas of the DPS forms (`ce/engine/crates/regforms/xsd/<form>/*.xsd`): path relative to the
    /// repository and text (rules/regforms_xsd_coverage.rs).
    pub xsds: Vec<(String, String)>,
    /// The Dart sources of the client (`ce/engine/app/lib/**.dart`): path relative to the repository and
    /// text (rules/dart_server_plan.rs).
    pub dart: Vec<(String, String)>,
    /// Files in which a skeleton of the conveyor of reproductions (tools/qa/repro-case.js) may be
    /// left: the YAML cases `spec/cases/**.yaml` and the client tests `ce/engine/app/test/**.dart`,
    /// each as a repository-relative path and text (rules/repro_skeletons.rs).
    pub skeleton_places: Vec<(String, String)>,
    /// The modules (`ce/modules/*/module.toml`) and the edition crates of `ce/`: what the check
    /// `modules` reads (checks/modules.rs); `Err` with the reason when they do not load.
    pub modules: Result<crate::modules::Tree, String>,
}

impl Default for Input {
    fn default() -> Self {
        Input {
            crates: Vec::new(),
            features: BTreeMap::new(),
            sources: BTreeMap::new(),
            ownership: Err("no ownership.json".into()),
            aliases: Vec::new(),
            leaves: BTreeMap::new(),
            edition: Edition::default(),
            extra_sources: BTreeMap::new(),
            templates: Vec::new(),
            seal_cases: Vec::new(),
            xsds: Vec::new(),
            dart: Vec::new(),
            skeleton_places: Vec::new(),
            modules: Err("the modules are not loaded".into()),
        }
    }
}

/// What the check `edition` reads (checks/edition.rs): the program and its release do not know
/// the assistant service, a separate workspace in the folder `assistant` of the repository.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Edition {
    /// Every file under `ce/` except `.git`, the Flutter clients and the build folders (`ce/target`
    /// and any folder with a `CACHEDIR.TAG` or `.rustc_info.json`, which cargo writes into a target
    /// folder), as `(ce/<path>, text)` whatever the folder is called, sorted. A file that is not
    /// UTF-8 is read with its bad bytes replaced.
    pub files: Vec<(String, String)>,
    /// The symbolic links among them: `(ce/<path>, the link's text)`.
    pub links: Vec<(String, String)>,
    /// The path dependencies of the workspace members that lie outside `ce/` (`cargo
    /// metadata`): `<package> -> <dependency> (<path>)`.
    pub outside_deps: Vec<String>,
    /// `ce/Cargo.lock`.
    pub lock: String,
    /// The package names of the service workspace members, read from their manifests; `None`
    /// without the service folder (the open edition has none).
    pub service: Option<Vec<String>>,
    /// The package names of the Enterprise edition workspace members (the `ee` folder of the
    /// repository), read from their manifests; `None` without the folder (the open edition has
    /// none).
    pub enterprise: Option<Vec<String>>,
    /// The database of `make` (`make_db`): the rules and the variables as `make` reads them
    /// (continuation lines, variables, `include`, recipes after `;`). `None` without a `Makefile`,
    /// `Err` when `make` cannot read it.
    pub make_db: Option<Result<String, String>>,
    /// The roots of the `make` closure: those of the Community path and the targets that
    /// `release/build-ce.sh` runs with `make` (`checks::edition`).
    pub make_roots: Vec<String>,
    /// `release/build-ce.sh` (empty when missing).
    pub release_script: String,
    /// The files `release/build-ce.sh` sources or runs as `$ROOT/<path>.sh` but `release/build.sh`:
    /// `(path, text)`.
    pub release_scripts: Vec<(String, String)>,
}

/// The path dependencies of the members listed by `cargo metadata` that lie outside `root`.
pub fn outside_deps(json: &str, root: &Path) -> Result<Vec<String>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("cargo metadata JSON: {e}"))?;
    let mut out = Vec::new();
    for p in v["packages"].as_array().into_iter().flatten() {
        let name = p["name"].as_str().unwrap_or("?");
        for d in p["dependencies"].as_array().into_iter().flatten() {
            if let Some(path) = d["path"].as_str()
                && !Path::new(path).starts_with(root)
                // Dependencies into Enterprise next to ce/ (`ee/crates`, such as report-builder,
                // channel-mcp and mcp-protocol) are allowed, and so are those into the private case
                // runner (`qa/crates/golden-tests`).
                && !root.parent().is_some_and(|repo| {
                    Path::new(path).starts_with(repo.join("ee/crates"))
                        || Path::new(path).starts_with(repo.join("qa/crates"))
                })
            {
                out.push(format!(
                    "{name} -> {} ({path})",
                    d["name"].as_str().unwrap_or("?")
                ));
            }
        }
    }
    Ok(out)
}

/// The database of `make` in `repo` (`make -p -q -r` for a target that does not exist): every rule
/// and variable after the makefiles are read (continuation lines joined, `include`d files read,
/// prerequisites expanded), while no recipe runs. It is not `make -n <target>`, because a recipe
/// line that names `$(MAKE)` runs even under `-n`, with whatever else stands on that line.
pub fn make_db(repo: &Path) -> Result<String, String> {
    let out = Command::new("make")
        .args([
            "-p",
            "-q",
            "-r",
            "--no-print-directory",
            ".edition-no-such-target",
        ])
        .current_dir(repo)
        .env_remove("MAKEFLAGS")
        .env_remove("MAKELEVEL")
        .output()
        .map_err(|e| format!("make -p: {e}"))?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !stderr.contains("No rule to make target") || out.stdout.is_empty() {
        return Err(format!("make -p: {}", stderr.trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The quoted entries of `members = [ … ]` of a workspace manifest (one entry a line or several;
/// comments skipped).
pub fn workspace_members(manifest: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut inside = false;
    for line in manifest.lines() {
        let code = line.split('#').next().unwrap_or("").trim();
        if !inside {
            let Some(rest) = code.strip_prefix("members") else {
                continue;
            };
            let Some(rest) = rest.trim_start().strip_prefix('=') else {
                continue;
            };
            inside = true;
            out.extend(quoted_strings(rest));
            if rest.contains(']') {
                break;
            }
            continue;
        }
        out.extend(quoted_strings(code));
        if code.contains(']') {
            break;
        }
    }
    out
}

/// `name = "…"` of the `[package]` table of a manifest.
pub fn package_name(manifest: &str) -> Option<String> {
    let mut in_package = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_package = line == "[package]";
            continue;
        }
        if in_package
            && let Some(rest) = line.strip_prefix("name")
            && let Some(rest) = rest.trim_start().strip_prefix('=')
        {
            return quoted_strings(rest).into_iter().next();
        }
    }
    None
}

fn quoted_strings(s: &str) -> Vec<String> {
    s.split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

/// The source repository around the program, when `root` is its `ce/`: the folder is called `ce`
/// and the Community release script is next to it. `None` for a clone of the open repository or an
/// export of `ce/`: they can be in a folder of any name, next to somebody else's files, so the
/// checks read nothing outside `root`.
fn source_repository(root: &Path) -> Option<&Path> {
    let parent = root.parent()?;
    (root.file_name().is_some_and(|n| n == "ce")
        && parent
            .join(crate::checks::edition::COMMUNITY_SCRIPT)
            .is_file())
    .then_some(parent)
}

/// The name that the checks use for a program file: `ce/<path under root>`, regardless of what the
/// program folder is called.
fn program_name(root: &Path, f: &Path) -> Result<String, String> {
    f.strip_prefix(root)
        .map(|rel| format!("ce/{}", slash_path(rel)))
        .map_err(|_| format!("{} is outside {}", f.display(), root.display()))
}

/// Reads what the check `edition` needs from the repository around `ce/` (`root`).
///
/// Program files are named `ce/<path under root>` whatever the folder is called, because the rows
/// of the check (`MENTIONS`, `ESCAPES`, `SITE_DOCUMENTS`) are written that way, and a clone of the
/// open repository or an export of `ce/` can be in a folder of any name. What is around `ce/` (the
/// release scripts, the repository Makefile, the service and Enterprise workspaces) is read only in
/// the source repository, where the folder is `ce` and the Community release script is next to it.
/// Elsewhere the parent folder is somebody else's, and those parts of the check have nothing to
/// read.
pub fn load_edition(root: &Path, metadata: &str) -> Result<Edition, String> {
    let mut paths = Vec::new();
    let mut link_paths = Vec::new();
    walk_text(root, root, &mut paths, &mut link_paths)?;
    paths.sort();
    link_paths.sort();
    let rel_of = |p: &Path| program_name(root, p);
    let mut files = Vec::new();
    for p in paths {
        let bytes = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        files.push((rel_of(&p)?, String::from_utf8_lossy(&bytes).into_owned()));
    }
    let mut links = Vec::new();
    for p in link_paths {
        let target = std::fs::read_link(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        links.push((rel_of(&p)?, target.to_string_lossy().into_owned()));
    }
    let lock = std::fs::read_to_string(root.join("Cargo.lock"))
        .map_err(|e| format!("ce/Cargo.lock: {e}"))?;
    let outside_deps = outside_deps(metadata, root)?;
    let Some(repo) = source_repository(root) else {
        return Ok(Edition {
            files,
            links,
            outside_deps,
            lock,
            ..Edition::default()
        });
    };
    use crate::checks::edition::{COMMUNITY_MAKE_ROOTS, COMMUNITY_SCRIPT, SHARED_SCRIPT};
    let release_script = std::fs::read_to_string(repo.join(COMMUNITY_SCRIPT)).unwrap_or_default();
    let (make_targets, scripts) = crate::checks::edition::build_script_calls(&release_script);
    let make_targets: Vec<String> = COMMUNITY_MAKE_ROOTS
        .iter()
        .map(|r| r.to_string())
        .chain(make_targets)
        .collect();
    let make_db = repo.join("Makefile").is_file().then(|| make_db(repo));
    let mut release_scripts = Vec::new();
    for s in scripts.into_iter().filter(|s| s != SHARED_SCRIPT) {
        if let Ok(text) = std::fs::read_to_string(repo.join(&s)) {
            release_scripts.push((s, text));
        }
    }
    let service = member_names(&repo.join("assistant"))?;
    let enterprise = member_names(&repo.join("ee"))?;
    Ok(Edition {
        files,
        links,
        outside_deps,
        lock,
        service,
        enterprise,
        make_db,
        make_roots: make_targets,
        release_script,
        release_scripts,
    })
}

/// The package names of the Cargo workspace members in `dir`, read from their manifests; `None` if
/// there is no workspace there.
fn member_names(dir: &Path) -> Result<Option<Vec<String>>, String> {
    let Ok(manifest) = std::fs::read_to_string(dir.join("Cargo.toml")) else {
        return Ok(None);
    };
    let mut names = Vec::new();
    for member in workspace_members(&manifest) {
        let path = dir.join(&member).join("Cargo.toml");
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        names.push(
            package_name(&text)
                .ok_or_else(|| format!("{}: no `name` in [package]", path.display()))?,
        );
    }
    Ok(Some(names))
}

/// Whether the walk skips `dir`: a Flutter client, `ce/target`, or a folder that cargo marked as a
/// build folder (`CACHEDIR.TAG`, `.rustc_info.json`). Not any folder named `target` is skipped: the
/// module `engine/src/platform/api/target/` is code.
fn is_build_dir(root: &Path, dir: &Path) -> bool {
    dir == root.join("target")
        // The Flutter client in ce/ is skipped: the edition check reads the Rust workspace, and the
        // client has its own guard (test/architecture/edition_boundary_test.dart).
        || dir == root.join("engine/app")
        || dir.parent().and_then(Path::parent) == Some(&root.join("modules")) && dir.ends_with("client")
        || dir.join("CACHEDIR.TAG").is_file()
        || dir.join(".rustc_info.json").is_file()
}

/// Every file under `dir`, except the build folders and `.git`, goes into `out`; symbolic links go
/// into `links`.
fn walk_text(
    root: &Path,
    dir: &Path,
    out: &mut Vec<PathBuf>,
    links: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for e in entries {
        let e = e.map_err(|e| format!("{}: {e}", dir.display()))?;
        let path = e.path();
        let kind = e
            .file_type()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        if kind.is_symlink() {
            links.push(path);
        } else if kind.is_dir() {
            if path.file_name().is_some_and(|n| n != ".git") && !is_build_dir(root, &path) {
                walk_text(root, &path, out, links)?;
            }
        } else if kind.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

/// What a shared leaf has beyond its edges: every Rust file under its directory (`src`, `tests`,
/// `benches`, `examples`, test code included), whether it has a build script, its description and
/// its entries on crates outside the workspace with their features and source.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Leaf {
    /// `(path relative to ce/, text)`, sorted.
    pub files: Vec<(String, String)>,
    pub build_script: bool,
    pub description: String,
    pub external: Vec<ExternalEntry>,
    /// Every package that the leaf reaches through any kind of edge when it is built alone, without
    /// the crate itself (`cargo tree -p <leaf> -e normal,build,dev`): what the graph of the
    /// workspace entries does not show.
    pub reach: Vec<String>,
}

/// A dependency entry on a crate outside the workspace, as `cargo metadata` reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalEntry {
    /// The package name (a renamed entry keeps it).
    pub name: String,
    pub kind: DepKind,
    /// `features = [...]` of the entry, after the inheritance from the workspace entry.
    pub features: Vec<String>,
    pub default_features: bool,
    /// `registry+https://github.com/rust-lang/crates.io-index` for crates.io; `None` for a path.
    pub source: Option<String>,
}

/// The source of a crate from crates.io in `cargo metadata`.
pub const CRATES_IO: &str = "registry+https://github.com/rust-lang/crates.io-index";

/// The leaf `name` from `cargo metadata --no-deps` JSON, without its files.
pub fn parse_leaf(json: &str, name: &str) -> Result<Leaf, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("cargo metadata JSON: {e}"))?;
    let packages = v["packages"]
        .as_array()
        .ok_or("cargo metadata: no `packages`")?;
    let names: BTreeSet<&str> = packages.iter().filter_map(|p| p["name"].as_str()).collect();
    let Some(p) = packages.iter().find(|p| p["name"] == name) else {
        return Ok(Leaf::default());
    };
    let build_script = p["targets"].as_array().into_iter().flatten().any(|t| {
        t["kind"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|k| k == "custom-build")
    });
    let mut external = Vec::new();
    for d in p["dependencies"].as_array().into_iter().flatten() {
        let Some(dep) = d["name"].as_str() else {
            continue;
        };
        if names.contains(dep) {
            continue;
        }
        external.push(ExternalEntry {
            name: dep.to_string(),
            kind: match d["kind"].as_str() {
                Some("dev") => DepKind::Dev,
                Some("build") => DepKind::Build,
                _ => DepKind::Normal,
            },
            features: d["features"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect(),
            default_features: d["uses_default_features"].as_bool().unwrap_or(true),
            source: d["source"].as_str().map(str::to_string),
        });
    }
    Ok(Leaf {
        files: Vec::new(),
        build_script,
        description: p["description"].as_str().unwrap_or_default().to_string(),
        external,
        reach: Vec::new(),
    })
}

/// The packages `cargo tree --prefix none --format {p}` prints (`serde v1.0.228`, `uk-words
/// v0.17.0 (/…/crates/uk-words)`, a repeat with ` (*)`), without `leaf` itself, sorted, once.
pub fn parse_tree(text: &str, leaf: &str) -> Vec<String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    for line in text.lines() {
        let Some(name) = line.split_whitespace().next() else {
            continue;
        };
        if name != leaf {
            out.insert(name.to_string());
        }
    }
    out.into_iter().collect()
}

/// What `leaf` reaches when built alone: `cargo tree -p <leaf>` over every kind of edge, offline.
pub fn cargo_tree(root: &Path, leaf: &str) -> Result<Vec<String>, String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let out = Command::new(cargo)
        .args([
            "tree",
            "-p",
            leaf,
            "--edges",
            "normal,build,dev",
            "--prefix",
            "none",
            "--format",
            "{p}",
            "--offline",
        ])
        .arg("--manifest-path")
        .arg(root.join("Cargo.toml"))
        .output()
        .map_err(|e| format!("cannot run cargo tree: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "cargo tree -p {leaf} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let text = String::from_utf8(out.stdout).map_err(|e| format!("cargo tree output: {e}"))?;
    Ok(parse_tree(&text, leaf))
}

/// Every `.rs` file under `<root>/<dir>`, skipping `target` directories, as
/// `(path relative to root, text)`, sorted.
pub fn read_all_sources(root: &Path, dir: &str) -> Result<Vec<(String, String)>, String> {
    let mut files = Vec::new();
    walk_all(&root.join(dir), &mut files)?;
    files.sort();
    let mut out = Vec::new();
    for f in files {
        let text = std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
        let rel = f
            .strip_prefix(root)
            .map_err(|_| format!("{} is outside {}", f.display(), root.display()))?;
        out.push((slash_path(rel), text));
    }
    Ok(out)
}

fn walk_all(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for e in entries {
        let path = e.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n != "target") {
                walk_all(&path, out)?;
            }
        } else if path.extension().is_some_and(|x| x == "rs") {
            out.push(path);
        }
    }
    Ok(())
}

impl Input {
    pub fn krate(&self, name: &str) -> Option<&Crate> {
        self.crates.iter().find(|c| c.name == name)
    }

    pub fn units(&self, krate: &str) -> &[Unit] {
        self.sources.get(krate).map(Vec::as_slice).unwrap_or(&[])
    }

    /// The `mod-*` crates in name order.
    pub fn module_crates(&self) -> impl Iterator<Item = &Crate> {
        self.crates.iter().filter(|c| is_module_crate(&c.name))
    }

    /// The platform crates ([`is_platform_crate`]) in name order.
    pub fn platform_crates(&self) -> impl Iterator<Item = &Crate> {
        self.crates.iter().filter(|c| is_platform_crate(&c.name))
    }
}

pub fn is_module_crate(name: &str) -> bool {
    name.starts_with("mod-")
}

/// The crate of an edition (`edition-community`), with the list of its modules and its binary
/// `ledgerd`. It is the one place that lists the modules; the engine depends on none.
pub fn is_edition_crate(name: &str) -> bool {
    name.starts_with("edition-")
}

/// A crate of the platform over the engine: print forms, the regulated forms, the report builder. A
/// module may depend on `print` and `regforms`, never on `report-builder` (checks/deps.rs).
pub fn is_platform_crate(name: &str) -> bool {
    matches!(name, "print" | "regforms" | "report-builder")
}

/// A channel: a transport mounted in `ledgerd` as a client of the API inside the process
/// (`channel-mcp`). Its contract is the crate `channel` itself, which is not a channel.
pub fn is_channel_crate(name: &str) -> bool {
    name.starts_with("channel-")
}

/// The shared leaves that the assistant service, a separate workspace, takes by path:
/// `mcp-protocol`, the MCP message types; `rpc-kit`, the use-case engine, and `uk-words`, the word
/// agreement that it is built on. A leaf depends on no workspace crate but its own (checks/deps.rs)
/// and is scanned like a channel, where its code came from.
pub const SHARED_LEAVES: &[&str] = &["mcp-protocol", "rpc-kit", "uk-words"];

pub fn is_shared_leaf(name: &str) -> bool {
    SHARED_LEAVES.contains(&name)
}

/// Crates whose sources are scanned: the crates of the architecture checks ([`is_core_scanned`]),
/// `kernel`, `server`, `channel`, `channel-*`, `rpc-kit`, `uk-words`, the shared leaves for
/// `silent-fallbacks`, and `store` for `sql-format`.
pub fn is_scanned(name: &str) -> bool {
    is_core_scanned(name)
        || matches!(
            name,
            "kernel" | "server" | "channel" | "store" | "rpc-kit" | "uk-words"
        )
        || is_channel_crate(name)
        || is_shared_leaf(name)
}

/// The crates of the architecture checks (the modules, `engine` and the crates of the platform:
/// `print`, `regforms`, `report-builder`).
pub fn is_core_scanned(name: &str) -> bool {
    is_module_crate(name) || name == "engine" || is_platform_crate(name)
}

/// `ce/`, the workspace of this crate. The directory that cargo gives at run time comes first (a
/// build cached from another worktree keeps that worktree's path); a tool on this library runs with
/// the directory of its own crate, and then the directory where this crate was built is used.
pub fn backend_root() -> PathBuf {
    let dir = std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .filter(|d| d.join("src").join("workspace.rs").is_file())
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")));
    // The workspace (ce/) is two folders above the crate (ce/engine/xtask).
    dir.parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or(dir)
}

/// The folder of a crate of the workspace by its name, relative to `ce/` (the layout of the
/// rebuild into ce/, tools/restructure/README.md): `mod-<m>` → `modules/<m>/backend`, the crates of
/// Enterprise → `../ee/crates/<x>` (`ee-roles` → `../ee/crates/roles`, `ee-explanations` → the
/// module `../ee/modules/explanations/backend`), the private tools (`golden-tests`, `xtask-private`) →
/// `../qa/crates/<x>`, `xtask` → `engine/xtask`, the rest → `engine/crates/<x>`.
pub fn crate_dir(name: &str) -> String {
    if let Some(module) = name.strip_prefix("mod-") {
        format!("modules/{module}/backend")
    } else if matches!(
        name,
        "report-builder" | "channel-mcp" | "mcp-protocol" | "mcp-stdio"
    ) {
        format!("../ee/crates/{name}")
    } else if name == "ee-roles" {
        "../ee/crates/roles".to_string()
    } else if name == "ee-explanations" {
        "../ee/modules/explanations/backend".to_string()
    } else if matches!(name, "golden-tests" | "xtask-private") {
        format!("../qa/crates/{name}")
    } else if name == "xtask" {
        "engine/xtask".to_string()
    } else {
        format!("engine/crates/{name}")
    }
}

/// A path relative to `ce/` as `<crate>/<the path in the crate>` — the inverse of [`crate_dir`]:
/// `modules/vat/backend/src/x.rs` → `mod-vat/src/x.rs`, `engine/crates/engine/src/a.rs` →
/// `engine/src/a.rs`, `../ee/crates/report-builder/src/f.rs` → `report-builder/src/f.rs`;
/// `None` outside the crates. The layout before the rebuild (`crates/<crate>/…`) reads the same,
/// so the fixtures of the tests keep their paths.
pub fn in_crates(path: &str) -> Option<String> {
    let path = path
        .strip_prefix("../ee/")
        .or_else(|| path.strip_prefix("../qa/"))
        .unwrap_or(path);
    // A glob over every crate (`**/regforms/*.rs`): the crate is `**`.
    if path.starts_with("**/") {
        return Some(path.to_string());
    }
    if let Some(rest) = path.strip_prefix("modules/") {
        let (module, tail) = rest.split_once("/backend")?;
        if !(tail.is_empty() || tail.starts_with('/')) {
            return None;
        }
        return Some(format!("mod-{module}{tail}"));
    }
    if let Some(tail) = path.strip_prefix("engine/xtask") {
        return (tail.is_empty() || tail.starts_with('/')).then(|| format!("xtask{tail}"));
    }
    path.strip_prefix("engine/crates/")
        .or_else(|| path.strip_prefix("crates/"))
        .map(str::to_string)
}

pub fn cargo_metadata(root: &Path) -> Result<String, String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let out = Command::new(cargo)
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--offline",
        ])
        .arg("--manifest-path")
        .arg(root.join("Cargo.toml"))
        .output()
        .map_err(|e| format!("cannot run cargo metadata: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "cargo metadata failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    String::from_utf8(out.stdout).map_err(|e| format!("cargo metadata output: {e}"))
}

/// The `cargo metadata --no-deps` the checks read: the members of `root` (`ce/`) and, in the
/// private repository, the members of the private workspace next to it (`../ee/Cargo.toml`: the
/// runner of the cases `qa/crates/golden-tests`, the crates of Enterprise), which take the crates
/// of `ce/` by path — the rules name them (`golden-tests -> mod-cash`), as when they were members of
/// `ce/`. The open repository has only `ce/`.
pub fn checked_metadata(root: &Path) -> Result<String, String> {
    let open = cargo_metadata(root)?;
    let Some(repo) = source_repository(root) else {
        return Ok(open);
    };
    let private = repo.join("ee");
    if !private.join("Cargo.toml").is_file() {
        return Ok(open);
    }
    merge_metadata(&open, &cargo_metadata(&private)?)
}

/// The names of the members of the private workspace next to `root` that are not members of `root`
/// (none in the open repository).
pub fn private_members(root: &Path) -> Result<BTreeSet<String>, String> {
    let Some(repo) = source_repository(root) else {
        return Ok(BTreeSet::new());
    };
    let private = repo.join("ee");
    if !private.join("Cargo.toml").is_file() {
        return Ok(BTreeSet::new());
    }
    let names = |json: &str| -> Result<BTreeSet<String>, String> {
        let v: Value =
            serde_json::from_str(json).map_err(|e| format!("cargo metadata JSON: {e}"))?;
        Ok(v["packages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| p["name"].as_str().map(str::to_string))
            .collect())
    };
    let open = names(&cargo_metadata(root)?)?;
    Ok(names(&cargo_metadata(&private)?)?
        .into_iter()
        .filter(|n| !open.contains(n))
        .collect())
}

/// `open` with the packages of `private` it does not have (by name).
pub fn merge_metadata(open: &str, private: &str) -> Result<String, String> {
    let mut a: Value =
        serde_json::from_str(open).map_err(|e| format!("cargo metadata JSON: {e}"))?;
    let b: Value =
        serde_json::from_str(private).map_err(|e| format!("cargo metadata JSON: {e}"))?;
    let names: BTreeSet<String> = a["packages"]
        .as_array()
        .ok_or("cargo metadata: no `packages`")?
        .iter()
        .filter_map(|p| p["name"].as_str().map(str::to_string))
        .collect();
    let extra: Vec<Value> = b["packages"]
        .as_array()
        .ok_or("cargo metadata of the private workspace: no `packages`")?
        .iter()
        .filter(|p| p["name"].as_str().is_some_and(|n| !names.contains(n)))
        .cloned()
        .collect();
    if let Some(packages) = a["packages"].as_array_mut() {
        packages.extend(extra);
    }
    Ok(a.to_string())
}

/// The folder of a member relative to `root` (`ce/`), with `/`: under `ce/`, or a member next to
/// it (`../ee/crates/<x>`, `../qa/crates/<x>`); `None` elsewhere.
fn member_dir(manifest: &Path, root: &Path) -> Option<String> {
    let dir = manifest.parent()?;
    if let Ok(inside) = dir.strip_prefix(root) {
        return Some(slash_path(inside));
    }
    // A member next to the workspace folder: ee/crates/<x> of Enterprise until OC-MCP and OC-RB
    // (tools/export/boundary-allow.json).
    let rest = dir.strip_prefix(root.parent()?).ok()?;
    Some(format!("../{}", slash_path(rest)))
}

/// Workspace crates from `cargo metadata --no-deps` JSON; directories relative to `root`.
pub fn parse_metadata(json: &str, root: &Path) -> Result<Vec<Crate>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("cargo metadata JSON: {e}"))?;
    let packages = v["packages"]
        .as_array()
        .ok_or("cargo metadata: no `packages`")?;
    let names: BTreeSet<&str> = packages.iter().filter_map(|p| p["name"].as_str()).collect();
    let mut out = Vec::new();
    for p in packages {
        let name = p["name"]
            .as_str()
            .ok_or("cargo metadata: package without name")?;
        let manifest = Path::new(
            p["manifest_path"]
                .as_str()
                .ok_or("cargo metadata: package without manifest_path")?,
        );
        let dir = member_dir(manifest, root)
            .ok_or_else(|| format!("crate `{name}` is outside the backend directory"))?;
        let mut deps = Vec::new();
        let mut external = Vec::new();
        for d in p["dependencies"].as_array().into_iter().flatten() {
            let Some(dep) = d["name"].as_str() else {
                continue;
            };
            let kind = match d["kind"].as_str() {
                Some("dev") => DepKind::Dev,
                Some("build") => DepKind::Build,
                _ => DepKind::Normal,
            };
            let dep = Dep {
                name: dep.to_string(),
                kind,
            };
            if names.contains(dep.name.as_str()) {
                deps.push(dep);
            } else {
                external.push(dep);
            }
        }
        out.push(Crate {
            name: name.to_string(),
            dir,
            deps,
            external,
            tier: tier_of(p)?,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// The packages in `cargo metadata --no-deps` JSON whose manifest is in `dir`: a module checked
/// from outside the workspace (`cargo xtask check-deps --module <dir>`). Its dependencies on
/// program crates (`platform`, the names of the members of `ce/`) are its `deps`; all others are
/// `external`, regardless of their source (a path, git, a registry). `dir` is the folder as given.
pub fn module_crates(
    json: &str,
    dir: &Path,
    platform: &BTreeSet<String>,
) -> Result<Vec<Crate>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("cargo metadata JSON: {e}"))?;
    let wanted = dir
        .canonicalize()
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut out = Vec::new();
    for p in v["packages"].as_array().into_iter().flatten() {
        let name = p["name"].as_str().unwrap_or("?");
        let manifest = Path::new(p["manifest_path"].as_str().unwrap_or(""));
        let here = manifest.parent().and_then(|d| d.canonicalize().ok());
        if here.as_deref() != Some(wanted.as_path()) {
            continue;
        }
        let mut deps = Vec::new();
        let mut external = Vec::new();
        for d in p["dependencies"].as_array().into_iter().flatten() {
            let Some(dep) = d["name"].as_str() else {
                continue;
            };
            let kind = match d["kind"].as_str() {
                Some("dev") => DepKind::Dev,
                Some("build") => DepKind::Build,
                _ => DepKind::Normal,
            };
            let dep = Dep {
                name: dep.to_string(),
                kind,
            };
            if platform.contains(&dep.name) {
                deps.push(dep);
            } else {
                external.push(dep);
            }
        }
        out.push(Crate {
            name: name.to_string(),
            dir: slash_path(dir),
            deps,
            external,
            tier: tier_of(p)?,
        });
    }
    if out.is_empty() {
        return Err(format!("{}: no package there", dir.display()));
    }
    Ok(out)
}

/// The features of the workspace crates from `cargo metadata --no-deps` JSON: the `[features]`
/// table of each and the features of its dependency entries on workspace crates.
pub fn parse_features(json: &str) -> Result<BTreeMap<String, CrateFeatures>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("cargo metadata JSON: {e}"))?;
    let packages = v["packages"]
        .as_array()
        .ok_or("cargo metadata: no `packages`")?;
    let names: BTreeSet<&str> = packages.iter().filter_map(|p| p["name"].as_str()).collect();
    let strings = |v: &Value| -> Vec<String> {
        v.as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect()
    };
    let mut out = BTreeMap::new();
    for p in packages {
        let name = p["name"]
            .as_str()
            .ok_or("cargo metadata: package without name")?;
        let table = p["features"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(f, on)| (f.clone(), strings(on)))
            .collect();
        let mut deps = Vec::new();
        for d in p["dependencies"].as_array().into_iter().flatten() {
            let Some(dep) = d["name"].as_str() else {
                continue;
            };
            if !names.contains(dep) {
                continue;
            }
            deps.push(FeatureDep {
                name: dep.to_string(),
                key: d["rename"].as_str().unwrap_or(dep).to_string(),
                kind: match d["kind"].as_str() {
                    Some("dev") => DepKind::Dev,
                    Some("build") => DepKind::Build,
                    _ => DepKind::Normal,
                },
                features: strings(&d["features"]),
                default_features: d["uses_default_features"].as_bool().unwrap_or(true),
                optional: d["optional"].as_bool().unwrap_or(false),
            });
        }
        out.insert(name.to_string(), CrateFeatures { table, deps });
    }
    Ok(out)
}

pub fn slash_path(p: &Path) -> String {
    p.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// The `.rs` files under `<root>/<dir>/src`, as `(path relative to root, text)`, sorted.
pub fn read_sources(root: &Path, dir: &str) -> Result<Vec<(String, String)>, String> {
    let mut files = Vec::new();
    let src = root.join(dir).join("src");
    if src.is_dir() {
        walk(&src, &mut files)?;
    }
    files.sort();
    let mut out = Vec::new();
    for f in files {
        let text = std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
        let rel = f
            .strip_prefix(root)
            .map_err(|_| format!("{} is outside {}", f.display(), root.display()))?;
        out.push((slash_path(rel), text));
    }
    Ok(out)
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for e in entries {
        let path = e.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        if path.is_dir() {
            walk(&path, out)?;
        } else if path.extension().is_some_and(|x| x == "rs") {
            out.push(path);
        }
    }
    Ok(())
}

/// Units of a crate's files, without the files of `#[cfg(test)] mod x;` modules.
pub fn units(files: Vec<(String, String)>) -> Vec<Unit> {
    let mut test_only: Vec<String> = Vec::new();
    for (path, text) in &files {
        let decls = lexer::cfg_test_mod_decls(&lexer::tokenize(text));
        if decls.is_empty() {
            continue;
        }
        let dir = match path.rsplit_once('/') {
            Some((parent, "lib.rs" | "main.rs" | "mod.rs")) => parent.to_string(),
            _ => path.trim_end_matches(".rs").to_string(),
        };
        for m in decls {
            test_only.push(format!("{dir}/{m}.rs"));
            test_only.push(format!("{dir}/{m}/"));
        }
    }
    files
        .into_iter()
        .filter(|(p, _)| {
            !test_only
                .iter()
                .any(|t| p == t || (t.ends_with('/') && p.starts_with(t.as_str())))
        })
        .map(|(p, t)| Unit::new(&p, &t))
        .collect()
}

/// Reads the real workspace.
pub fn load(root: &Path) -> Result<Input, String> {
    let metadata = cargo_metadata(root)?;
    // The crates of ce/ and of the private workspace next to it; `edition` reads ce/ alone.
    let checked = checked_metadata(root)?;
    let crates = parse_metadata(&checked, root)?;
    let features = parse_features(&checked)?;
    let mut sources = BTreeMap::new();
    for c in crates.iter().filter(|c| is_scanned(&c.name)) {
        sources.insert(c.name.clone(), units(read_sources(root, &c.dir)?));
    }
    let ownership_path = root.join("engine/xtask/ownership.json");
    let ownership = match std::fs::read_to_string(&ownership_path) {
        Ok(text) => Ownership::parse(&text),
        Err(e) => Err(format!(
            "cannot read ce/engine/xtask/ownership.json ({e}); generate it: \
             OWNERSHIP_UPDATE=1 cargo test -p server --test ownership"
        )),
    };
    let aliases = match std::fs::read_to_string(root.join("engine/xtask/layers.txt")) {
        Ok(text) => parse_aliases(&text)?,
        Err(_) => Vec::new(),
    };
    let mut leaves = BTreeMap::new();
    for c in crates.iter().filter(|c| is_shared_leaf(&c.name)) {
        let mut leaf = parse_leaf(&metadata, &c.name)?;
        leaf.files = read_all_sources(root, &c.dir)?;
        // A member of the private workspace next to ce/ (`../ee`: mcp-protocol) is a package of
        // that workspace, not of ce/ ([`checked_metadata`]).
        let ws = match root.parent() {
            Some(repo) if c.dir.starts_with("../") => repo.join("ee"),
            _ => root.to_path_buf(),
        };
        leaf.reach = cargo_tree(&ws, &c.name)?;
        leaves.insert(c.name.clone(), leaf);
    }
    let mut extra_sources = BTreeMap::new();
    for c in crates.iter().filter(|c| !is_scanned(&c.name)) {
        extra_sources.insert(c.name.clone(), units(read_sources(root, &c.dir)?));
    }
    let mut templates = Vec::new();
    for c in &crates {
        let dir = root.join(&c.dir);
        if dir.is_dir() {
            walk_ext(&dir, "typ", &mut templates)?;
        }
    }
    templates.sort();
    let templates = templates
        .into_iter()
        .map(|f| {
            let text = std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
            let rel = f
                .strip_prefix(root)
                .map_err(|_| format!("{} is outside {}", f.display(), root.display()))?;
            Ok((slash_path(rel), text))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut seal_cases = Vec::new();
    if let Ok(entries) = std::fs::read_dir(root.join("engine/crates/engine-seal/tests/seal_ui")) {
        for e in entries.flatten() {
            if let Some(name) = e.file_name().to_str() {
                seal_cases.push(name.to_string());
            }
        }
    }
    seal_cases.sort();
    let mut xsd_files = Vec::new();
    let spec = root.join("engine/crates/regforms/xsd");
    if spec.is_dir() {
        walk_ext(&spec, "xsd", &mut xsd_files)?;
    }
    xsd_files.sort();
    let mut xsds = Vec::new();
    for f in xsd_files {
        // The DPS schemas are in windows-1251; the tag names are ASCII.
        let bytes = std::fs::read(&f).map_err(|e| format!("{}: {e}", f.display()))?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        xsds.push((program_name(root, &f)?, text));
    }
    let mut dart_files = Vec::new();
    let lib = root.join("engine/app/lib");
    if lib.is_dir() {
        walk_ext(&lib, "dart", &mut dart_files)?;
    }
    dart_files.sort();
    let mut dart = Vec::new();
    for f in dart_files {
        let text = std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
        dart.push((program_name(root, &f)?, text));
    }
    // The client tests and, where the program lies in a source repository, the YAML cases of that
    // repository (`spec/cases`, named from its root).
    let mut skeleton_files = Vec::new();
    let test_dir = root.join("engine/app/test");
    if test_dir.is_dir() {
        walk_ext(&test_dir, "dart", &mut skeleton_files)?;
    }
    let mut case_files = Vec::new();
    let repo = source_repository(root);
    if let Some(cases) = repo.map(|r| r.join("spec/cases"))
        && cases.is_dir()
    {
        walk_ext(&cases, "yaml", &mut case_files)?;
        walk_ext(&cases, "yml", &mut case_files)?;
    }
    let mut named = Vec::new();
    for f in skeleton_files {
        named.push((program_name(root, &f)?, f));
    }
    if let Some(repo) = repo {
        for f in case_files {
            let rel = f
                .strip_prefix(repo)
                .map_err(|_| format!("{} is outside {}", f.display(), repo.display()))?;
            named.push((slash_path(rel), f));
        }
    }
    named.sort();
    let mut skeleton_places = Vec::new();
    for (name, f) in named {
        let bytes = std::fs::read(&f).map_err(|e| format!("{}: {e}", f.display()))?;
        skeleton_places.push((name, String::from_utf8_lossy(&bytes).into_owned()));
    }
    Ok(Input {
        crates,
        features,
        sources,
        ownership,
        aliases,
        leaves,
        edition: load_edition(root, &metadata)?,
        extra_sources,
        templates,
        seal_cases,
        xsds,
        dart,
        skeleton_places,
        modules: crate::modules::Tree::load(root, &metadata),
    })
}

/// The files with the extension under `dir`, skipping the build folders (`target`, a folder
/// with `CACHEDIR.TAG`).
fn walk_ext(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if dir.join("CACHEDIR.TAG").exists() || dir.file_name().is_some_and(|n| n == "target") {
        return Ok(());
    }
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for e in entries {
        let path = e.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        if path.is_dir() {
            walk_ext(&path, ext, out)?;
        } else if path.extension().is_some_and(|x| x == ext) {
            out.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The check `edition` names program files `ce/<path>` in a folder of any name (a clone of the
    /// open repository, an export of `ce/`) and reads nothing around a folder that is not the `ce/`
    /// of the source repository: there the parent folder is somebody else's.
    #[test]
    fn the_edition_reads_a_clone_in_a_folder_of_any_name_and_nothing_beside_it() {
        let base = std::env::temp_dir().join(format!("xtask-edition-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let write = |rel: &str, text: &str| {
            let p = base.join(rel);
            std::fs::create_dir_all(p.parent().expect("parent")).expect("dir");
            std::fs::write(&p, text).expect("file");
        };
        for folder in ["chekchek-ce", "ce"] {
            write(&format!("{folder}/Cargo.lock"), "# lock");
            write(&format!("{folder}/engine/x.rs"), "fn x() {}");
        }
        // Somebody else's folder around the clone: a Makefile and a workspace named `ee`.
        write("Makefile", "all:\n\ttrue\n");
        write("ee/Cargo.toml", "[workspace]\nmembers = [\"y\"]\n");
        let clone = load_edition(&base.join("chekchek-ce"), "{}").expect("clone");
        let names: Vec<&str> = clone.files.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(names, ["ce/Cargo.lock", "ce/engine/x.rs"]);
        assert_eq!(clone.lock, "# lock");
        assert!(
            clone.make_db.is_none() && clone.enterprise.is_none() && clone.make_roots.is_empty()
        );
        // A folder `ce` without the Community release script next to it is not a source repository
        // either.
        let bare = load_edition(&base.join("ce"), "{}").expect("ce");
        assert_eq!(bare.files, clone.files);
        assert!(bare.make_db.is_none() && bare.enterprise.is_none());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// The walk of the check `edition` reads a folder of code named `target`, skips only the build
    /// folders, and keeps the symbolic links apart.
    #[test]
    fn the_walk_of_the_edition_skips_only_the_build_folders() {
        let root = std::env::temp_dir().join(format!("xtask-walk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let write = |rel: &str| {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().expect("parent")).expect("dir");
            std::fs::write(&p, "x").expect("file");
        };
        write("engine/crates/engine/src/platform/api/target/mod.rs");
        write("target/debug/build.rs");
        write("engine/crates/x/out/CACHEDIR.TAG");
        write("engine/crates/x/out/y.rs");
        write(".git/config");
        #[cfg(unix)]
        std::os::unix::fs::symlink(
            "../../app/pubspec.yaml",
            root.join("engine/crates/engine/p.yaml"),
        )
        .expect("symlink");
        let (mut files, mut links) = (Vec::new(), Vec::new());
        walk_text(&root, &root, &mut files, &mut links).expect("walk");
        let rel = |v: &[PathBuf]| -> Vec<String> {
            let mut r: Vec<String> = v
                .iter()
                .map(|p| slash_path(p.strip_prefix(&root).expect("under root")))
                .collect();
            r.sort();
            r
        };
        assert_eq!(
            rel(&files),
            ["engine/crates/engine/src/platform/api/target/mod.rs"]
        );
        #[cfg(unix)]
        assert_eq!(rel(&links), ["engine/crates/engine/p.yaml"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_tree_of_a_leaf_gives_its_packages_once() {
        let text = "rpc-kit v0.17.0 (/ws/ce/engine/crates/rpc-kit)\nlivr v0.2.0\nserde v1.0.228\n\
                    uk-words v0.17.0 (/ws/ce/engine/crates/uk-words)\nserde v1.0.228 (*)\n\n";
        assert_eq!(
            parse_tree(text, "rpc-kit"),
            vec!["livr", "serde", "uk-words"]
        );
    }

    #[test]
    fn metadata_gives_workspace_edges_only() {
        let json = r#"{"packages": [
            {"name": "mod-a", "manifest_path": "/ws/ce/modules/a/backend/Cargo.toml",
             "dependencies": [
                {"name": "engine", "kind": null},
                {"name": "serde", "kind": null},
                {"name": "mod-b", "kind": "dev"}]},
            {"name": "mod-b", "manifest_path": "/ws/ce/modules/b/backend/Cargo.toml", "dependencies": []},
            {"name": "engine", "manifest_path": "/ws/ce/engine/crates/engine/Cargo.toml", "dependencies": []}
        ]}"#;
        let crates = parse_metadata(json, Path::new("/ws/ce")).unwrap();
        let a = crates.iter().find(|c| c.name == "mod-a").unwrap();
        assert_eq!(a.dir, "modules/a/backend");
        assert_eq!(
            a.external,
            vec![Dep {
                name: "serde".into(),
                kind: DepKind::Normal
            }]
        );
        assert_eq!(
            a.deps,
            vec![
                Dep {
                    name: "engine".into(),
                    kind: DepKind::Normal
                },
                Dep {
                    name: "mod-b".into(),
                    kind: DepKind::Dev
                }
            ]
        );
    }

    #[test]
    fn the_private_members_join_the_crates_of_ce_with_their_edges() {
        let open = r#"{"packages": [
            {"name": "engine", "manifest_path": "/r/ce/engine/crates/engine/Cargo.toml", "dependencies": []},
            {"name": "report-builder", "manifest_path": "/r/ee/crates/report-builder/Cargo.toml",
             "dependencies": [{"name": "engine", "kind": null}]}
        ], "workspace_members": []}"#;
        let private = r#"{"packages": [
            {"name": "golden-tests", "manifest_path": "/r/qa/crates/golden-tests/Cargo.toml",
             "dependencies": [
                {"name": "engine", "kind": "dev", "features": ["test-stubs"]},
                {"name": "report-builder", "kind": null},
                {"name": "libtest-mimic", "kind": null}]},
            {"name": "report-builder", "manifest_path": "/r/ee/crates/report-builder/Cargo.toml",
             "dependencies": []}
        ]}"#;
        let merged = merge_metadata(open, private).unwrap();
        let crates = parse_metadata(&merged, Path::new("/r/ce")).unwrap();
        let names: Vec<&str> = crates.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["engine", "golden-tests", "report-builder"]);
        let g = crates.iter().find(|c| c.name == "golden-tests").unwrap();
        assert_eq!(g.dir, "../qa/crates/golden-tests");
        assert_eq!(
            g.deps,
            vec![
                Dep {
                    name: "engine".into(),
                    kind: DepKind::Dev
                },
                Dep {
                    name: "report-builder".into(),
                    kind: DepKind::Normal
                }
            ]
        );
        // The member of ce/ wins over the package with the same name in the private metadata.
        let rb = crates.iter().find(|c| c.name == "report-builder").unwrap();
        assert_eq!(rb.deps.len(), 1);
        let features = parse_features(&merged).unwrap();
        assert_eq!(features["golden-tests"].deps[0].features, ["test-stubs"]);
    }

    #[test]
    fn metadata_gives_the_features_of_workspace_edges() {
        let json = r#"{"packages": [
            {"name": "mod-a", "manifest_path": "/ws/backend/crates/mod-a/Cargo.toml",
             "features": {"test-stubs": ["engine/test-stubs"], "default": []},
             "dependencies": [
                {"name": "engine", "kind": null, "features": [], "uses_default_features": true,
                 "optional": false, "rename": null},
                {"name": "serde", "kind": null, "features": ["derive"]},
                {"name": "engine", "kind": "dev", "features": ["test-stubs"],
                 "uses_default_features": false, "optional": false, "rename": "core"}]},
            {"name": "engine", "manifest_path": "/ws/backend/crates/engine/Cargo.toml",
             "features": {"test-stubs": []}, "dependencies": []}
        ]}"#;
        let features = parse_features(json).unwrap();
        let a = &features["mod-a"];
        assert_eq!(a.table["test-stubs"], vec!["engine/test-stubs".to_string()]);
        assert_eq!(
            a.deps,
            vec![
                FeatureDep {
                    name: "engine".into(),
                    key: "engine".into(),
                    kind: DepKind::Normal,
                    features: vec![],
                    default_features: true,
                    optional: false,
                },
                FeatureDep {
                    name: "engine".into(),
                    key: "core".into(),
                    kind: DepKind::Dev,
                    features: vec!["test-stubs".into()],
                    default_features: false,
                    optional: false,
                },
            ]
        );
        assert!(features["engine"].deps.is_empty());
    }

    #[test]
    fn files_of_cfg_test_modules_are_skipped() {
        let files = vec![
            (
                "engine/crates/m/src/lib.rs".to_string(),
                "#[cfg(test)]\nmod tests;\nmod real;".to_string(),
            ),
            ("engine/crates/m/src/real.rs".to_string(), String::new()),
            ("engine/crates/m/src/tests.rs".to_string(), String::new()),
            (
                "engine/crates/m/src/tests/support.rs".to_string(),
                String::new(),
            ),
        ];
        let paths: Vec<String> = units(files).into_iter().map(|u| u.path).collect();
        assert_eq!(
            paths,
            vec!["engine/crates/m/src/lib.rs", "engine/crates/m/src/real.rs"]
        );
    }

    #[test]
    fn ownership_collects_owners_across_kinds() {
        let o = Ownership::parse(
            r#"{"about": "x", "modules": [{"code": "trade", "crate": "mod-trade"}],
                "document": {"sale": "trade"}, "report": {"settlements": "trade"},
                "register": {"settlements": "engine"}}"#,
        )
        .unwrap();
        assert_eq!(o.module_of("mod-trade"), Some("trade"));
        assert_eq!(
            o.owners["settlements"],
            BTreeSet::from(["engine".to_string(), "trade".to_string()])
        );
    }

    #[test]
    fn aliases_parse() {
        let a =
            parse_aliases("# comment\ncore_catalogs = accounting::catalogs  # wave 1\n\n").unwrap();
        assert_eq!(
            a,
            vec![Alias {
                name: "core_catalogs".into(),
                target: "accounting::catalogs".into()
            }]
        );
        assert!(parse_aliases("broken").is_err());
    }

    #[test]
    fn the_channel_crates_are_scanned() {
        assert!(is_channel_crate("channel-mcp"));
        assert!(!is_channel_crate("channel"));
        assert!(!is_channel_crate("channels"));
        for name in [
            "channel",
            "channel-mcp",
            "server",
            "kernel",
            "mod-a",
            "engine",
            "report-builder",
            "rpc-kit",
            "uk-words",
        ] {
            assert!(is_scanned(name), "{name}");
        }
        assert!(is_core_scanned("report-builder"));
        assert!(is_platform_crate("report-builder") && !is_platform_crate("mod-report"));
        assert!(is_scanned("mcp-protocol") && is_shared_leaf("mcp-protocol"));
        assert!(!is_channel_crate("mcp-protocol") && !is_core_scanned("mcp-protocol"));
        assert!(!is_scanned("channels"));
        assert!(!is_scanned("golden-tests"));
        assert!(!is_core_scanned("channel-mcp"));
    }
}
