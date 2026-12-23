//! The Flutter client tests that a change touches (`cargo xtask affected`, the step of
//! `ce/engine/app/` and of the SaaS client: [`PACKAGES`]).
//!
//! The choice follows **the graph of the Dart imports**, not mirrored folders: a test runs when a
//! file it stands on has changed. These files are the test itself and every file it imports,
//! exports or takes as a part, transitively, through `lib/` and the props of `test/` and across the
//! two packages (`package:oblik/…` is `ce/engine/app/lib/…`, the `package:` URIs of the SaaS client
//! are its `lib/…`, and it imports files of `ce/engine/app/test/` by relative paths). Every form of
//! a directive counts: `import`, `export`, `part`, the conditional URIs of
//! `import 'a.dart' if (dart.library.io) 'b.dart'`, relative and `package:` URIs.
//!
//! Besides the code, a test reads files: `File('../docs/api/…')`,
//! `'../crates/kernel/data/search-fold.json'`, golden images next to it, the fixtures of
//! `test/support`. Every string literal of a file of the closure that looks like a path (`../…`,
//! `test/…`, `assets/…`, `lib/…`, `goldens/…`, `web/…`; up to the first `$` of an interpolation) is
//! a file the test reads: a change of a file under it runs the test. A changed file under `test/`
//! that is not Dart (golden images, fixtures) runs the tests of the folder above the one that holds
//! it; under `test/support` or `test/harness_core`, it runs every test.
//!
//! When in doubt, run more. These run every test of the package: a file that cannot be read or
//! scanned, a file of the package of a kind nothing here knows, the manifest, the lock, the
//! analysis options, the test config, the entry point, generated code. `test/architecture/**`
//! always runs (those tests read the whole tree). `dart format` and `flutter analyze` always run on
//! the whole package (the make targets `app-test` / `assistant-client-test` run them first).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// A Flutter package of the repository: its folder and its name in `package:` URIs.
pub struct Package {
    /// the folder with its trailing `/`
    root: &'static str,
    pub name: &'static str,
}

impl Package {
    /// The folder, repository-relative, without the trailing `/`.
    pub fn dir(&self) -> &'static str {
        self.root.trim_end_matches('/')
    }
}

/// The packages whose tests are chosen: the client and the SaaS client over it (its folder is the
/// one constant of `affected`; the check `edition` holds the tools to it).
pub const PACKAGES: &[Package] = &[
    Package {
        root: "ce/engine/app/",
        name: "oblik",
    },
    Package {
        root: crate::affected::SAAS_CLIENT,
        name: "oblik_assistant",
    },
];

/// Package files (paths relative to the package) whose change runs every test of the package. So
/// does a change to a `flutter_test_config.dart` in any folder of `test/` ([`TEST_CONFIG`]), and to
/// the file that the `include:` of `analysis_options.yaml` names ([`included_options`]).
const ALL_TESTS_OF_PACKAGE: &[&str] = &[
    "pubspec.yaml",
    "pubspec.lock",
    "analysis_options.yaml",
    "dart_test.yaml",
    "l10n.yaml",
    "lib/main.dart",
];

/// The test configuration of a folder: `flutter test` runs every test under the folder inside this
/// file's `testExecutable`, so the file and its imports are in the closure of each of those tests.
const TEST_CONFIG: &str = "flutter_test_config.dart";

/// Repository files that run the tests of the packages. A change to one of them runs one test of
/// each package through `make`, so the whole chain (the target, the slot launcher, the exit code)
/// is checked, not only the code under it.
const RUNNERS: &[&str] = &[
    "tools/agents/flutter-test.sh",
    "tools/agents/flutter-analyze.sh",
    "tools/agents/run-slot.sh",
    "Makefile",
];

/// Folders of a package that `flutter test` never runs (the tests in `test/` do not read them
/// unless a literal path says so): a change there runs `dart format` / `flutter analyze` only.
const OUTSIDE_UNIT_TESTS: &[&str] = &[
    "e2e/",
    "integration_test/",
    "integration_api/",
    "test_driver/",
    "tool/",
    "web/",
    "linux/",
    "windows/",
    "macos/",
    "android/",
    "ios/",
    "README.md",
    ".gitignore",
    ".metadata",
];

/// Test props: a change of a non-Dart file there (a fixture, a table) runs every test of the
/// package. The Dart files there are followed by the graph.
const PROPS: &[&str] = &["test/support/", "test/harness_core/"];

/// Prefixes of a string literal that make it a path the code reads.
const PATH_PREFIXES: &[&str] = &["../", "./", "test/", "assets/", "lib/", "goldens/", "web/"];

/// The directives and the path-like literals of one Dart file.
#[derive(Debug, Default, PartialEq)]
pub struct Scanned {
    /// Every URI of the `import`, `export` and `part` directives, the conditional ones included.
    pub uris: Vec<String>,
    /// Every string literal that starts like a path, up to its first interpolation.
    pub paths: Vec<String>,
}

/// Scans a Dart source: skips comments and reads strings (single, double, triple, raw, with nested
/// `${…}`) whole. An unterminated string or comment is an error, and the caller then takes every
/// test. It is also an error when a line starts with `import` / `export` / `part` and a quote but
/// the scan does not see the start of a statement there: the scan would lose that directive.
pub fn scan(src: &str) -> Result<Scanned, String> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = Scanned::default();
    let mut i = 0;
    // A library may open with a byte order mark and a script line (`#!/usr/bin/env dart`).
    if chars.first() == Some(&'\u{feff}') {
        i = 1;
    }
    if chars.get(i) == Some(&'#') && chars.get(i + 1) == Some(&'!') {
        while i < chars.len() && chars[i] != '\n' {
            i += 1;
        }
    }
    // Inside a directive: its string literals are URIs until `;`.
    let mut in_directive = false;
    // The last significant token, to tell a directive keyword at the start of a statement.
    let mut at_statement_start = true;
    while i < chars.len() {
        let c = chars[i];
        if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'*') {
            i = skip_block_comment(&chars, i)?;
            continue;
        }
        if c == '\'' || c == '"' || (c == 'r' && matches!(chars.get(i + 1), Some('\'' | '"'))) {
            let (text, next) = read_string(&chars, i)?;
            if in_directive {
                out.uris.push(text.clone());
            }
            if PATH_PREFIXES.iter().any(|p| text.starts_with(p)) {
                out.paths.push(text);
            }
            i = next;
            at_statement_start = false;
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            if matches!(word.as_str(), "import" | "export" | "part") {
                if at_statement_start {
                    in_directive = true;
                } else if !in_directive
                    && line_starts_with_word(&chars, start)
                    && quote_follows(&chars, i)
                {
                    // An `import '…'` opens a line, yet the scan is inside a statement: it lost
                    // track (an annotation of a form it does not know, a construct before the
                    // directives). The file is one it cannot place, never one with «no imports».
                    return Err(format!(
                        "`{word}` with a URI opens a line that the scan does not see as the start \
                         of a statement"
                    ));
                }
            }
            at_statement_start = false;
            continue;
        }
        if c == ';' {
            in_directive = false;
            at_statement_start = true;
        } else if c == '{' || c == '}' {
            at_statement_start = true;
        } else if c == '@' {
            // An annotation before a directive (`@Deprecated('…') import …`) keeps the start: its
            // name and its arguments are skipped whole.
            i = skip_annotation(&chars, i + 1)?;
            continue;
        } else if !c.is_whitespace() {
            at_statement_start = false;
        }
        i += 1;
    }
    if in_directive {
        return Err("a directive without `;` at the end of the file".into());
    }
    Ok(out)
}

/// Only whitespace between the start of the line and `at`.
fn line_starts_with_word(chars: &[char], at: usize) -> bool {
    chars[..at]
        .iter()
        .rev()
        .take_while(|c| **c != '\n')
        .all(|c| c.is_whitespace() || *c == '\u{feff}')
}

/// After whitespace from `at`, a string literal opens (`'`, `"`, `r'`, `r"`).
fn quote_follows(chars: &[char], at: usize) -> bool {
    let mut j = at;
    while j < chars.len() && chars[j].is_whitespace() {
        j += 1;
    }
    matches!(chars.get(j), Some('\'' | '"'))
        || (chars.get(j) == Some(&'r') && matches!(chars.get(j + 1), Some('\'' | '"')))
}

/// Skips an annotation from just after `@`: `name`, `a.b`, `name<T, …>` (type arguments, nested),
/// `name(…)` with balanced parentheses and strings inside.
fn skip_annotation(chars: &[char], start: usize) -> Result<usize, String> {
    let mut i = start;
    while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '.') {
        i += 1;
    }
    let mut j = i;
    while j < chars.len() && chars[j].is_whitespace() {
        j += 1;
    }
    if chars.get(j) == Some(&'<') {
        let mut depth = 0usize;
        while j < chars.len() {
            match chars[j] {
                '<' => depth += 1,
                '>' => {
                    depth -= 1;
                    if depth == 0 {
                        j += 1;
                        break;
                    }
                }
                _ => {}
            }
            j += 1;
        }
        if depth != 0 {
            return Err("unterminated type arguments of an annotation".into());
        }
        i = j;
        while j < chars.len() && chars[j].is_whitespace() {
            j += 1;
        }
    }
    if chars.get(j) != Some(&'(') {
        return Ok(i);
    }
    let mut depth = 0usize;
    while j < chars.len() {
        let c = chars[j];
        if c == '\'' || c == '"' || (c == 'r' && matches!(chars.get(j + 1), Some('\'' | '"'))) {
            let (_, next) = read_string(chars, j)?;
            j = next;
            continue;
        }
        if c == '(' {
            depth += 1;
        } else if c == ')' {
            depth -= 1;
            if depth == 0 {
                return Ok(j + 1);
            }
        }
        j += 1;
    }
    Err("an unterminated annotation".into())
}

fn skip_block_comment(chars: &[char], start: usize) -> Result<usize, String> {
    // Dart block comments nest
    let mut depth = 0usize;
    let mut i = start;
    while i < chars.len() {
        if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
            depth += 1;
            i += 2;
        } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return Ok(i);
            }
        } else {
            i += 1;
        }
    }
    Err("an unterminated block comment".into())
}

/// Reads the string literal at `start`: its text up to the first interpolation (`$x`, `${…}`),
/// and the index after its closing quote.
fn read_string(chars: &[char], start: usize) -> Result<(String, usize), String> {
    let mut i = start;
    let raw = chars[i] == 'r';
    if raw {
        i += 1;
    }
    let q = chars[i];
    let triple = chars.get(i + 1) == Some(&q) && chars.get(i + 2) == Some(&q);
    i += if triple { 3 } else { 1 };
    let mut text = String::new();
    let mut interpolated = false;
    while i < chars.len() {
        let c = chars[i];
        if !raw && c == '\\' {
            if !interpolated && let Some(n) = chars.get(i + 1) {
                text.push(*n);
            }
            i += 2;
            continue;
        }
        if !triple && c == '\n' {
            return Err("a line break in a single-line string".into());
        }
        if c == q && (!triple || (chars.get(i + 1) == Some(&q) && chars.get(i + 2) == Some(&q))) {
            return Ok((text, i + if triple { 3 } else { 1 }));
        }
        if !raw && c == '$' {
            interpolated = true;
            if chars.get(i + 1) == Some(&'{') {
                i = skip_interpolation(chars, i + 2)?;
                continue;
            }
        }
        if !interpolated {
            text.push(c);
        }
        i += 1;
    }
    Err("an unterminated string".into())
}

/// Skips the expression of `${…}` from just after `{` to just after its `}`: braces nest, and
/// strings and comments inside are read whole.
fn skip_interpolation(chars: &[char], start: usize) -> Result<usize, String> {
    let mut depth = 1usize;
    let mut i = start;
    while i < chars.len() {
        let c = chars[i];
        if c == '/' && chars.get(i + 1) == Some(&'*') {
            i = skip_block_comment(chars, i)?;
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '\'' || c == '"' || (c == 'r' && matches!(chars.get(i + 1), Some('\'' | '"'))) {
            let (_, next) = read_string(chars, i)?;
            i = next;
            continue;
        }
        if c == '{' {
            depth += 1;
        } else if c == '}' {
            depth -= 1;
            if depth == 0 {
                return Ok(i + 1);
            }
        }
        i += 1;
    }
    Err("an unterminated interpolation".into())
}

/// `a/b/../c` → `a/c`; `None` when it climbs out of the repository.
fn normalize(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for p in path.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    Some(parts.join("/"))
}

/// The folder of a repository-relative file (`ce/engine/app/lib/a.dart` → `ce/engine/app/lib`).
fn dir_of(file: &str) -> &str {
    file.rsplit_once('/').map_or("", |(d, _)| d)
}

/// The repository-relative file a URI of `from` names; `None` for `dart:` and other packages.
pub fn resolve(from: &str, uri: &str) -> Option<String> {
    if uri.starts_with("dart:") {
        return None;
    }
    if let Some(rest) = uri.strip_prefix("package:") {
        let (name, path) = rest.split_once('/')?;
        let pkg = PACKAGES.iter().find(|p| p.name == name)?;
        return normalize(&format!("{}/lib/{path}", pkg.dir()));
    }
    if uri.contains(':') {
        return None;
    }
    normalize(&format!("{}/{uri}", dir_of(from)))
}

/// The package of a repository-relative path.
fn package_of(path: &str) -> Option<&'static Package> {
    // The longest folder first: the SaaS client before anything shorter.
    PACKAGES
        .iter()
        .filter(|p| path.starts_with(&format!("{}/", p.dir())))
        .max_by_key(|p| p.dir().len())
}

/// The Dart files of the packages, scanned.
#[derive(Debug, Default)]
pub struct Graph {
    /// file → the files it imports, exports or takes as parts (repository-relative)
    pub deps: BTreeMap<String, BTreeSet<String>>,
    /// file → the paths it reads (repository-relative, as prefixes)
    pub reads: BTreeMap<String, BTreeSet<String>>,
    /// files that could not be read or scanned, with the reason
    pub broken: BTreeMap<String, String>,
    /// package folder → the repository files that its `analysis_options.yaml` pulls in with
    /// `include:` (transitively; the options of the SaaS client include the ones of
    /// `ce/engine/app/`)
    pub includes: BTreeMap<String, BTreeSet<String>>,
}

impl Graph {
    /// Adds one file: its source scanned, its URIs resolved, its path literals placed.
    pub fn add(&mut self, file: &str, src: &str) {
        match scan(src) {
            Err(e) => {
                self.broken.insert(file.to_string(), e);
            }
            Ok(s) => {
                let deps = s.uris.iter().filter_map(|u| resolve(file, u)).collect();
                self.deps.insert(file.to_string(), deps);
                let mut reads = BTreeSet::new();
                if let Some(pkg) = package_of(file) {
                    for p in &s.paths {
                        // Relative to the package (the working folder of `flutter test`) and, for
                        // golden images and fixtures named next to the file, to its folder.
                        if let Some(r) = normalize(&format!("{}/{p}", pkg.dir())) {
                            reads.insert(r);
                        }
                        if let Some(r) = normalize(&format!("{}/{p}", dir_of(file))) {
                            reads.insert(r);
                        }
                    }
                }
                self.reads.insert(file.to_string(), reads);
            }
        }
    }

    /// Loads every Dart file under `lib/` and `test/` of the packages present in `repo`, and the
    /// `include:` chain of their analysis options.
    pub fn load(repo: &Path) -> Graph {
        let mut g = Graph::default();
        for pkg in PACKAGES {
            let options = format!("{}/analysis_options.yaml", pkg.dir());
            let chain = included_options(&options, |f| std::fs::read_to_string(repo.join(f)).ok());
            g.includes.insert(pkg.dir().to_string(), chain);
            for sub in ["lib", "test"] {
                let mut files = Vec::new();
                walk(&repo.join(pkg.dir()).join(sub), &mut files);
                for f in files {
                    let Ok(rel) = f.strip_prefix(repo) else {
                        continue;
                    };
                    let rel = rel.to_string_lossy().replace('\\', "/");
                    match std::fs::read_to_string(&f) {
                        Ok(src) => g.add(&rel, &src),
                        Err(e) => {
                            g.broken.insert(rel, e.to_string());
                        }
                    }
                }
            }
        }
        g
    }

    /// The tests of a package: `test/**/*_test.dart`.
    fn tests_of(&self, pkg: &Package) -> BTreeSet<String> {
        let prefix = format!("{}/test/", pkg.dir());
        self.deps
            .keys()
            .chain(self.broken.keys())
            .filter(|f| f.starts_with(&prefix) && f.ends_with("_test.dart"))
            .cloned()
            .collect()
    }

    /// The files a test depends on, itself included (missing files stay as names, so a deleted
    /// import is a change the test sees). They include every `flutter_test_config.dart` from its
    /// folder up to the `test/` of its package, with their imports, because `flutter test` runs the
    /// test inside each of them (`testExecutable`).
    fn closure(&self, test: &str) -> BTreeSet<String> {
        let mut seen = BTreeSet::new();
        let mut todo = vec![test.to_string()];
        if let Some(pkg) = package_of(test) {
            let top = format!("{}/test", pkg.dir());
            let mut dir = dir_of(test);
            while dir.starts_with(&top) {
                let config = format!("{dir}/{TEST_CONFIG}");
                if self.deps.contains_key(&config) || self.broken.contains_key(&config) {
                    todo.push(config);
                }
                if dir == top {
                    break;
                }
                dir = dir_of(dir);
            }
        }
        while let Some(f) = todo.pop() {
            if !seen.insert(f.clone()) {
                continue;
            }
            if let Some(d) = self.deps.get(&f) {
                todo.extend(d.iter().filter(|x| !seen.contains(*x)).cloned());
            }
        }
        seen
    }
}

/// The repository files that the analysis options `options` (repository-relative) pull in with
/// `include:`, transitively: `include: ../../ce/engine/app/analysis_options.yaml`, or a list of
/// them. A `package:` include is not followed (the package lock changes with it).
pub fn included_options(options: &str, read: impl Fn(&str) -> Option<String>) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut todo = vec![options.to_string()];
    while let Some(f) = todo.pop() {
        let Some(text) = read(&f) else { continue };
        let mut in_list = false;
        for line in text.lines() {
            let entry = if let Some(v) = line.strip_prefix("include:") {
                in_list = v.trim().is_empty();
                v.trim()
            } else if in_list && line.trim_start().starts_with('-') {
                line.trim_start().trim_start_matches('-').trim()
            } else {
                if !line.starts_with(' ') && !line.trim().is_empty() {
                    in_list = false;
                }
                continue;
            };
            let entry = entry.trim_matches(|c| c == '\'' || c == '"');
            if entry.is_empty() || entry.contains(':') {
                continue;
            }
            if let Some(r) = normalize(&format!("{}/{entry}", dir_of(&f)))
                && out.insert(r.clone())
            {
                todo.push(r);
            }
        }
    }
    out
}

fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x == "dart") {
            out.push(p);
        }
    }
}

/// What to run of one package.
#[derive(Debug, PartialEq)]
pub enum Choice {
    /// The package is not touched.
    Nothing,
    /// The package is touched, no test needs it: `dart format` and `flutter analyze` only.
    AnalyzeOnly,
    /// Every test, and why.
    All(String),
    /// These tests (paths relative to the package).
    Some(BTreeSet<String>),
}

/// The tests of every package that the changed files (repository-relative) touch.
pub fn select(graph: &Graph, changed: &BTreeSet<String>) -> Vec<(&'static Package, Choice)> {
    let mut out = Vec::new();
    for pkg in PACKAGES {
        out.push((pkg, select_one(graph, pkg, changed)));
    }
    out
}

fn select_one(graph: &Graph, pkg: &Package, changed: &BTreeSet<String>) -> Choice {
    let tests = graph.tests_of(pkg);
    if tests.is_empty() {
        return Choice::Nothing;
    }
    let root = format!("{}/", pkg.dir());
    let in_pkg = |f: &str| package_of(f).is_some_and(|p| p.dir() == pkg.dir());
    let mut touched = false;
    let mut all: Option<String> = None;
    // Changes that the graph and the literal paths cannot place: decided here.
    let mut by_folder: BTreeSet<String> = BTreeSet::new();
    for f in changed {
        let Some(rel) = f.strip_prefix(&root).filter(|_| in_pkg(f)) else {
            continue;
        };
        touched = true;
        if ALL_TESTS_OF_PACKAGE.contains(&rel)
            || is_generated(rel)
            || (rel.starts_with("test/") && rel.ends_with(&format!("/{TEST_CONFIG}")))
        {
            all.get_or_insert_with(|| format!("{f} changed"));
            continue;
        }
        if f.ends_with(".dart") && (rel.starts_with("lib/") || rel.starts_with("test/")) {
            continue; // the graph places it (a file it cannot scan: below)
        }
        if rel.starts_with("test/") {
            if PROPS.iter().any(|p| rel.starts_with(p)) {
                all.get_or_insert_with(|| format!("{f}: a prop of the tests changed"));
            } else {
                // A golden image or a fixture: the tests of the folder above its folder.
                let parent = dir_of(dir_of(f));
                by_folder.insert(format!("{parent}/"));
            }
            continue;
        }
        if OUTSIDE_UNIT_TESTS.iter().any(|o| rel.starts_with(o)) {
            continue;
        }
        // Any other file runs every test: a file under `lib/` that is not Dart, an asset or a font
        // (a test loads them by a name in the code or through the manifest of the fonts and assets,
        // `FontManifest.json`, which the graph cannot see), or a file of a kind not known here.
        all.get_or_insert_with(|| format!("{f}: a file this choice cannot tie to tests"));
    }
    // The SaaS client is built on ce/engine/app/: it copies the lock and depends on the manifest of
    // that app.
    if pkg.dir() != "ce/engine/app" {
        for f in ["ce/engine/app/pubspec.lock", "ce/engine/app/pubspec.yaml"] {
            if changed.contains(f) {
                touched = true;
                all.get_or_insert_with(|| format!("{f} changed (the SaaS client takes it)"));
            }
        }
    }
    // The analysis options it includes (the SaaS client's include the ones of ce/engine/app/).
    if let Some(f) = graph
        .includes
        .get(pkg.dir())
        .and_then(|inc| inc.iter().find(|f| changed.contains(*f)))
    {
        touched = true;
        all.get_or_insert_with(|| format!("{f} changed (its analysis options include it)"));
    }
    // A file of the package that the scan could not read has unknown dependencies, so any change of
    // the package, or a change outside the Rust of the program (which a test may read), may affect
    // it.
    if let Some((f, e)) = graph
        .broken
        .iter()
        .find(|(f, _)| package_of(f).is_some_and(|p| p.dir() == pkg.dir()))
        && (touched || changed.iter().any(|c| !is_rust_side(c)))
    {
        touched = true;
        all.get_or_insert_with(|| {
            format!("{f} cannot be scanned ({e}): what it stands on is unknown")
        });
    }
    if let Some(why) = all {
        return Choice::All(why);
    }
    // Collects the tests that a change reaches. The architecture tests are added whenever the
    // package is touched at all.
    let mut real = BTreeSet::new();
    let mut architecture = BTreeSet::new();
    for t in &tests {
        if t.starts_with(&format!("{root}test/architecture/")) {
            architecture.insert(t.clone());
        }
        let closure = graph.closure(t);
        let code = closure.iter().any(|f| changed.contains(f));
        let reads = closure
            .iter()
            .filter_map(|f| graph.reads.get(f))
            .flatten()
            .any(|r| {
                changed.iter().any(|c| {
                    c == r || c.starts_with(&format!("{}/", r.trim_end_matches('/'))) || {
                        // A literal cut by an interpolation: `assets/fonts/LiberationSans-$f.ttf`.
                        !r.ends_with('/') && !r.ends_with(".dart") && c.starts_with(r.as_str())
                    }
                })
            });
        let folder = by_folder.iter().any(|d| t.starts_with(d.as_str()));
        if code || reads || folder {
            real.insert(t.clone());
        }
    }
    // If the launcher of the tests or the make targets changed, one test of the package (the first
    // one, by name) runs through them, so a broken chain shows up here and not in the gate.
    if RUNNERS.iter().any(|r| changed.contains(*r)) {
        touched = true;
        if real.is_empty()
            && let Some(first) = tests.iter().next()
        {
            real.insert(first.clone());
        }
    }
    if !touched && real.is_empty() {
        return Choice::Nothing;
    }
    let chosen: BTreeSet<String> = real
        .union(&architecture)
        .filter_map(|t| t.strip_prefix(&root).map(str::to_string))
        .collect();
    if chosen.is_empty() {
        return Choice::AnalyzeOnly;
    }
    Choice::Some(chosen)
}

/// The make target of a package, its target for format and analysis alone, and the variable that
/// narrows its tests (an empty value means every test).
fn targets(pkg: &Package) -> (&'static str, &'static str, &'static str) {
    if pkg.dir() == "ce/engine/app" {
        ("app-test", "app-analyze", "APP_TESTS")
    } else {
        // The SaaS client has no target of analysis alone: its whole gate is three test files.
        (
            "assistant-client-test",
            "assistant-client-test",
            "ASSISTANT_CLIENT_TESTS",
        )
    }
}

/// Whether the file is on the Rust side of the program (the crates of the engine and the modules,
/// xtask, the workspace, Enterprise `ee/`, the runner `qa/`), which no client test reads.
fn is_rust_side(path: &str) -> bool {
    [
        "ce/engine/crates/",
        "ce/engine/xtask/",
        "ce/modules/",
        "ce/Cargo.",
        "ee/",
        "qa/",
    ]
    .iter()
    .any(|p| path.starts_with(p))
}

/// The commands (run in `ce/`) for a choice: `make app-test APP_TESTS='…'` and the like. The
/// targets first run `dart format` and `flutter analyze` on the whole package, then `flutter test`
/// in a test slot of the machine's budget (`tools/agents/flutter-test.sh`).
pub fn commands(choices: &[(&'static Package, Choice)]) -> Vec<String> {
    let mut out = Vec::new();
    for (pkg, choice) in choices {
        let (test, analyze, var) = targets(pkg);
        let make = "make -C .. --no-print-directory";
        match choice {
            Choice::Nothing => {}
            Choice::AnalyzeOnly => out.push(format!("{make} {analyze}")),
            Choice::All(_) => out.push(format!("{make} {test}")),
            Choice::Some(tests) => {
                let list: Vec<&str> = tests.iter().map(String::as_str).collect();
                out.push(format!("{make} {test} {var}='{}'", list.join(" ")));
            }
        }
    }
    out
}

/// `cargo xtask client-tests [--root <dir>] <file>…`: the choice for these changed files, one line
/// per test (`<package>\t<kind>\t<test>`). When no test is listed, there is one line
/// `<package>\t<kind>\t`, followed by the reason if every test is to run.
pub fn run(args: &[String]) -> Result<std::process::ExitCode, String> {
    let mut root = crate::workspace::backend_root()
        .parent()
        .map(Path::to_path_buf)
        .ok_or("client-tests: no repository above ce/")?;
    let mut files = BTreeSet::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--root" {
            root = it
                .next()
                .ok_or("client-tests: --root needs a folder")?
                .into();
        } else {
            files.insert(a.clone());
        }
    }
    let graph = Graph::load(&root);
    for (path, why) in &graph.broken {
        eprintln!("client-tests: {path}: {why}");
    }
    for (pkg, choice) in select(&graph, &files) {
        match choice {
            Choice::Nothing => println!("{}\tnothing\t", pkg.dir()),
            Choice::AnalyzeOnly => println!("{}\tanalyze\t", pkg.dir()),
            Choice::All(why) => println!("{}\tall\t{why}", pkg.dir()),
            Choice::Some(tests) => {
                for t in tests {
                    println!("{}\tsome\t{t}", pkg.dir());
                }
            }
        }
    }
    Ok(std::process::ExitCode::SUCCESS)
}

/// Generated Dart (`*.g.dart`, `*.freezed.dart`, `*.gr.dart`, `*.mocks.dart`, `lib/generated/`).
fn is_generated(rel: &str) -> bool {
    [".g.dart", ".freezed.dart", ".gr.dart", ".mocks.dart"]
        .iter()
        .any(|s| rel.ends_with(s))
        || rel.contains("/generated/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::affected::SAAS_CLIENT;

    #[test]
    fn every_form_of_a_directive_is_read() {
        let src = r#"
// import 'commented.dart';
/* import 'block.dart'; /* nested */ */
library x;
import 'dart:async';
import 'package:flutter/material.dart' show Widget;
import 'package:oblik/core/json.dart';
import '../support/fake_rpc.dart' as fake;
import 'io_stub.dart'
    if (dart.library.io) 'io_real.dart'
    if (dart.library.js_interop) "io_web.dart";
export 'src/a.dart' hide B;
part 'part_file.dart';
part of 'owner.dart';
@Deprecated('x') import 'annotated.dart';
void main() {
  final s = 'import "not_a_directive.dart";';
  final p = '../docs/api/$name.json';
  final q = "test/support/meta/${f('x')}.json";
}
"#;
        let s = scan(src).unwrap();
        assert_eq!(
            s.uris,
            vec![
                "dart:async",
                "package:flutter/material.dart",
                "package:oblik/core/json.dart",
                "../support/fake_rpc.dart",
                "io_stub.dart",
                "io_real.dart",
                "io_web.dart",
                "src/a.dart",
                "part_file.dart",
                "owner.dart",
                "annotated.dart",
            ]
        );
        assert_eq!(
            s.paths,
            vec![
                "../support/fake_rpc.dart",
                "../docs/api/",
                "test/support/meta/"
            ]
        );
    }

    #[test]
    fn an_unterminated_string_or_directive_is_an_error() {
        assert!(scan("import 'a.dart").is_err());
        assert!(scan("import 'a.dart'").is_err());
        assert!(scan("/* never closed").is_err());
        assert!(scan("final s = '''multi\nline''';").is_ok());
    }

    #[test]
    fn uris_resolve_across_the_packages() {
        assert_eq!(
            resolve(
                "ce/engine/app/test/core/x_test.dart",
                "../support/fake_rpc.dart"
            )
            .as_deref(),
            Some("ce/engine/app/test/support/fake_rpc.dart")
        );
        assert_eq!(
            resolve(
                "ce/engine/app/test/x_test.dart",
                "package:oblik/core/json.dart"
            )
            .as_deref(),
            Some("ce/engine/app/lib/core/json.dart")
        );
        let own = format!("package:{}/main.dart", PACKAGES[1].name);
        assert_eq!(
            resolve(&saas("test/x.dart"), &own),
            Some(saas("lib/main.dart"))
        );
        assert_eq!(
            resolve(
                &saas("test/x.dart"),
                "../../../ce/engine/app/test/support/fixtures.dart"
            )
            .as_deref(),
            Some("ce/engine/app/test/support/fixtures.dart")
        );
        assert_eq!(
            resolve("ce/engine/app/lib/a.dart", "package:flutter/widgets.dart"),
            None
        );
        assert_eq!(resolve("ce/engine/app/lib/a.dart", "dart:io"), None);
    }

    /// A small client: a component, a page over it, a harness, tests; and the SaaS client.
    fn graph() -> Graph {
        let mut g = Graph::default();
        g.add(
            "ce/engine/app/lib/core/ui/ds/button.dart",
            "import 'tokens.dart';",
        );
        g.add("ce/engine/app/lib/core/ui/ds/tokens.dart", "");
        g.add(
            "ce/engine/app/lib/core/ui/ds/ds.dart",
            "export 'button.dart';",
        );
        g.add(
            "ce/engine/app/lib/features/cash/page.dart",
            "import '../../core/ui/ds/ds.dart';",
        );
        g.add(
            "ce/engine/app/lib/features/vat/page.dart",
            "import 'package:oblik/core/json.dart';",
        );
        g.add("ce/engine/app/lib/core/json.dart", "");
        g.add("ce/engine/app/test/harness_core/harness.dart", "");
        g.add(
            "ce/engine/app/test/support/fake_rpc.dart",
            "final f = 'test/support/meta/types.json';",
        );
        g.add(
            "ce/engine/app/test/features/cash/page_test.dart",
            "import 'package:oblik/features/cash/page.dart'; import '../../harness_core/harness.dart';",
        );
        g.add(
            "ce/engine/app/test/features/vat/page_test.dart",
            "import 'package:oblik/features/vat/page.dart'; import '../../support/fake_rpc.dart';",
        );
        g.add(
            "ce/engine/app/test/core/modules_test.dart",
            "void t() { Directory('../../../docs/api'); File('goldens/row.png'); }",
        );
        g.add("ce/engine/app/test/architecture/rules_test.dart", "");
        g.add(
            &saas("test/main_test.dart"),
            "import 'package:oblik/features/cash/page.dart'; import '../../../ce/engine/app/test/harness_core/harness.dart';",
        );
        g.add(&saas("test/architecture/a4_test.dart"), "");
        g
    }

    /// A path inside the SaaS client (its folder is the single constant in `affected`).
    fn saas(rest: &str) -> String {
        format!("{SAAS_CLIENT}{rest}")
    }

    fn chosen(c: &Choice) -> Vec<&str> {
        match c {
            Choice::Some(s) => s.iter().map(String::as_str).collect(),
            other => panic!("not a selection: {other:?}"),
        }
    }

    fn sel(files: &[&str]) -> Vec<Choice> {
        let changed = files.iter().map(|s| s.to_string()).collect();
        select(&graph(), &changed)
            .into_iter()
            .map(|(_, c)| c)
            .collect()
    }

    #[test]
    fn a_shared_component_runs_every_test_that_stands_on_it_in_both_packages() {
        let c = sel(&["ce/engine/app/lib/core/ui/ds/tokens.dart"]);
        assert_eq!(
            chosen(&c[0]),
            vec![
                "test/architecture/rules_test.dart",
                "test/features/cash/page_test.dart"
            ]
        );
        assert_eq!(
            chosen(&c[1]),
            vec!["test/architecture/a4_test.dart", "test/main_test.dart"]
        );
    }

    #[test]
    fn a_feature_runs_its_tests_and_not_the_others() {
        let c = sel(&["ce/engine/app/lib/core/json.dart"]);
        assert_eq!(
            chosen(&c[0]),
            vec![
                "test/architecture/rules_test.dart",
                "test/features/vat/page_test.dart"
            ]
        );
        assert_eq!(c[1], Choice::Nothing);
    }

    #[test]
    fn a_read_file_outside_the_package_runs_the_tests_that_read_it() {
        let c = sel(&["docs/api/openrpc.json"]);
        assert_eq!(
            chosen(&c[0]),
            vec![
                "test/architecture/rules_test.dart",
                "test/core/modules_test.dart"
            ]
        );
        // A golden image next to the test, a fixture of the props.
        let c = sel(&["ce/engine/app/test/core/goldens/row.png"]);
        assert!(chosen(&c[0]).contains(&"test/core/modules_test.dart"));
        let c = sel(&["ce/engine/app/test/support/meta/types.json"]);
        assert!(matches!(c[0], Choice::All(_)), "{:?}", c[0]);
    }

    #[test]
    fn when_in_doubt_every_test() {
        for f in [
            "ce/engine/app/pubspec.yaml",
            "ce/engine/app/analysis_options.yaml",
            "ce/engine/app/test/flutter_test_config.dart",
            "ce/engine/app/lib/main.dart",
            "ce/engine/app/lib/core/models/x.g.dart",
            "ce/engine/app/lib/core/data.json",
            "ce/engine/app/something_new.txt",
        ] {
            assert!(matches!(sel(&[f])[0], Choice::All(_)), "{f}");
        }
        // The SaaS client takes the lock of ce/engine/app/.
        assert!(matches!(
            sel(&["ce/engine/app/pubspec.lock"])[1],
            Choice::All(_)
        ));
        // A file that cannot be scanned.
        let mut g = graph();
        g.add("ce/engine/app/lib/broken.dart", "import 'x.dart");
        let changed = ["ce/engine/app/lib/broken.dart".to_string()]
            .into_iter()
            .collect();
        assert!(matches!(select(&g, &changed)[0].1, Choice::All(_)));
    }

    #[test]
    fn a_change_outside_the_unit_tests_runs_only_the_architecture_tests() {
        for f in [
            "ce/engine/app/integration_api/x_test.dart",
            "ce/engine/app/web/index.html",
        ] {
            assert_eq!(
                chosen(&sel(&[f])[0]),
                vec!["test/architecture/rules_test.dart"],
                "{f}"
            );
        }
        assert_eq!(
            sel(&["ce/engine/crates/kernel/src/lib.rs"])[0],
            Choice::Nothing
        );
        assert_eq!(
            sel(&["ce/engine/crates/kernel/src/lib.rs"])[1],
            Choice::Nothing
        );
    }

    #[test]
    fn the_commands_run_the_make_targets_with_the_chosen_tests() {
        let c = select(
            &graph(),
            &["ce/engine/app/lib/core/json.dart".to_string()]
                .into_iter()
                .collect(),
        );
        assert_eq!(
            commands(&c),
            vec![
                "make -C .. --no-print-directory app-test \
                 APP_TESTS='test/architecture/rules_test.dart test/features/vat/page_test.dart'"
            ]
        );
        let c = select(
            &graph(),
            &["ce/engine/app/pubspec.yaml".to_string()]
                .into_iter()
                .collect(),
        );
        assert_eq!(
            commands(&c),
            vec![
                "make -C .. --no-print-directory app-test",
                "make -C .. --no-print-directory assistant-client-test",
            ]
        );
    }

    #[test]
    fn a_deleted_import_is_seen() {
        // The cash page still names the component: a deleted button.dart runs its tests.
        let c = sel(&["ce/engine/app/lib/core/ui/ds/button.dart"]);
        assert!(chosen(&c[0]).contains(&"test/features/cash/page_test.dart"));
    }

    // ---- the findings of the review ----

    fn select_in(g: &Graph, files: &[&str]) -> Vec<Choice> {
        let changed = files.iter().map(|s| s.to_string()).collect();
        select(g, &changed).into_iter().map(|(_, c)| c).collect()
    }

    /// A font or an asset is loaded by a name in the code or through the manifest of the fonts
    /// (`FontManifest.json`), which the graph cannot see, so every test runs, even when some test
    /// names the file with a literal.
    #[test]
    fn an_asset_or_a_font_runs_every_test() {
        let mut g = graph();
        g.add(
            "ce/engine/app/test/core/print_fonts_test.dart",
            "final f = 'assets/fonts/LiberationSans-$style.ttf';",
        );
        let c = select_in(
            &g,
            &["ce/engine/app/assets/fonts/LiberationSans-Regular.ttf"],
        );
        assert!(matches!(c[0], Choice::All(_)), "{:?}", c[0]);
        let c = select_in(&g, &["ce/engine/app/assets/icons/x.svg"]);
        assert!(matches!(c[0], Choice::All(_)), "{:?}", c[0]);
    }

    /// `flutter_test_config.dart` runs around every test under its folder, so it and its imports
    /// are in the closure of each of them, across the packages (the config of the SaaS client calls
    /// the one of ce/engine/app/).
    #[test]
    fn the_test_config_and_its_imports_stand_under_every_test() {
        let mut g = graph();
        g.add(
            "ce/engine/app/test/flutter_test_config.dart",
            "import 'package:oblik/core/ui/input_mode.dart';",
        );
        g.add("ce/engine/app/lib/core/ui/input_mode.dart", "");
        g.add(
            &saas("test/flutter_test_config.dart"),
            "import '../../../ce/engine/app/test/flutter_test_config.dart';",
        );
        let c = select_in(&g, &["ce/engine/app/lib/core/ui/input_mode.dart"]);
        let every_app_test: Vec<String> = g
            .tests_of(&PACKAGES[0])
            .iter()
            .map(|t| t.trim_start_matches("ce/engine/app/").to_string())
            .collect();
        assert_eq!(chosen(&c[0]), every_app_test);
        assert!(chosen(&c[1]).contains(&"test/main_test.dart"), "{:?}", c[1]);
        // The config of ce/engine/app/ changed: the SaaS client's main_test runs under it.
        let c = select_in(&g, &["ce/engine/app/test/flutter_test_config.dart"]);
        assert!(matches!(c[0], Choice::All(_)));
        assert!(chosen(&c[1]).contains(&"test/main_test.dart"), "{:?}", c[1]);
        // A config in a nested folder is a config too.
        let c = select_in(&g, &["ce/engine/app/test/core/flutter_test_config.dart"]);
        assert!(matches!(c[0], Choice::All(_)), "{:?}", c[0]);
    }

    /// A file the scan cannot read has unknown dependencies, so any change of its package, or
    /// outside the Rust of the program, runs every test. A comment inside `${…}` is read correctly.
    #[test]
    fn a_file_that_cannot_be_scanned_is_in_every_choice() {
        let mut g = graph();
        g.add(
            "ce/engine/app/test/interp_test.dart",
            "import 'package:oblik/g.dart';\nfinal a = '${1 /* it's */}';",
        );
        assert!(g.broken.is_empty(), "{:?}", g.broken);
        let c = select_in(&g, &["ce/engine/app/lib/g.dart"]);
        assert!(
            chosen(&c[0]).contains(&"test/interp_test.dart"),
            "{:?}",
            c[0]
        );
        g.add("ce/engine/app/test/odd_test.dart", "import 'x.dart");
        for f in ["ce/engine/app/lib/core/json.dart", "docs/api/openrpc.json"] {
            let c = select_in(&g, &[f]);
            assert!(matches!(c[0], Choice::All(_)), "{f}: {:?}", c[0]);
        }
        // A change of the backend alone reaches no Dart file.
        assert_eq!(
            select_in(&g, &["ce/engine/crates/kernel/src/lib.rs"])[0],
            Choice::Nothing
        );
    }

    /// The analysis options of the SaaS client include the ones of ce/engine/app/, so a change
    /// there runs its analysis (and its tests).
    #[test]
    fn the_included_analysis_options_reach_the_package_that_includes_them() {
        let own = saas("analysis_options.yaml");
        let read = |f: &str| {
            if f == own {
                Some(
                    "include: ../../ce/engine/app/analysis_options.yaml\nlinter:\n  rules: []\n"
                        .into(),
                )
            } else if f == "ce/engine/app/analysis_options.yaml" {
                Some("include: package:flutter_lints/flutter.yaml\n".into())
            } else {
                None
            }
        };
        assert_eq!(
            included_options(&own, read),
            ["ce/engine/app/analysis_options.yaml".to_string()]
                .into_iter()
                .collect()
        );
        let list = |f: &str| {
            (f == "a/analysis_options.yaml").then(|| {
                "include:\n  - ../b/x.yaml\n  - package:lints/core.yaml\nanalyzer: {}\n".into()
            })
        };
        assert_eq!(
            included_options("a/analysis_options.yaml", list),
            ["b/x.yaml".to_string()].into_iter().collect()
        );
        let mut g = graph();
        g.includes.insert(
            PACKAGES[1].dir().to_string(),
            ["ce/engine/app/analysis_options.yaml".to_string()]
                .into_iter()
                .collect(),
        );
        let c = select_in(&g, &["ce/engine/app/analysis_options.yaml"]);
        assert!(matches!(c[1], Choice::All(_)), "{:?}", c[1]);
    }

    /// Imports are still read after a byte order mark, a script line or an annotation with type
    /// arguments before the directives. A directive the scan lost is an error, not «no imports».
    #[test]
    fn a_directive_after_a_mark_a_script_line_or_a_generic_annotation_is_read() {
        for src in [
            "\u{feff}import 'a.dart';",
            "#!/usr/bin/env dart\nimport 'a.dart';",
            "@Foo<int>()\nimport 'a.dart';",
            "@Foo<Map<String, int>>(1)\nimport 'a.dart';",
        ] {
            assert_eq!(scan(src).unwrap().uris, vec!["a.dart"], "{src:?}");
        }
        // The scan sees no start of a statement before the line (a `;` is missing), so it has lost
        // track: an error.
        assert!(scan("final x = 1\nimport 'a.dart';").is_err());
    }

    /// Review 9: a path `./…` is a path.
    #[test]
    fn a_path_from_the_current_folder_is_read() {
        let mut g = graph();
        g.add(
            "ce/engine/app/test/core/dot_test.dart",
            "void t() { File('./../../../docs/api/x.json'); }",
        );
        let c = select_in(&g, &["docs/api/x.json"]);
        assert!(
            chosen(&c[0]).contains(&"test/core/dot_test.dart"),
            "{:?}",
            c[0]
        );
    }

    /// A change of the launcher of the tests or of the make targets runs a test of each package
    /// through them.
    #[test]
    fn a_change_of_the_launcher_runs_a_test_of_each_package() {
        for f in ["tools/agents/flutter-test.sh", "Makefile"] {
            let c = sel(&[f]);
            for (i, choice) in c.iter().enumerate() {
                assert!(!chosen(choice).is_empty(), "{f}, package {i}: {choice:?}");
            }
        }
    }
}
