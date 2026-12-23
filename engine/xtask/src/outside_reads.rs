//! The tests of the backend that depend on files of the repository outside their own crate. They
//! read them (`repo_root().join("ce/engine/app/lib")`, `include_str!("../../../../docs/api/…")`, a
//! literal path) or carry the rules of the client (`regforms_visible`: «the client's rules … ported
//! verbatim», naming `ce/engine/app/lib/…` in a comment). They are declared in **one** table, which
//! `cargo xtask affected` reads: a change of such a file runs the tests that depend on it.
//!
//! The table describes the whole repository, its private parts too, so it is not part of the
//! program: it lies next to the private tools (`outside-reads.tsv` of the crate `xtask-private`,
//! [`table_path`]). Without it (the program alone) there are no such reads to run. This module is
//! the mechanism (the scan, the parse of the table, the lock), and the private tools apply it:
//! `cargo run -p xtask-private -- outside-reads [--write]` writes the table from the scan, and
//! their test keeps it complete. The scan looks for the paths named in the sources of the tests of
//! every crate of the workspace (and of the library of `golden-tests`, which the tests call). The
//! lock fails on a reader or a path that the table does not have, and on a row that nothing reads
//! any more. A path is a string literal that starts with a folder of the repository
//! (`ce/engine/app/`, `docs/`, `spec/`, `release/`, `tools/`, `analytics/`, `.claude/`, `Makefile`,
//! `ce/` outside the own crate; relative `../…` literals are resolved from the file and from the
//! crate). For the client (`ce/engine/app/` and the SaaS client, `affected::SAAS_CLIENT`) a mention
//! anywhere counts too, even in a comment, because a test that ports the rules of the client names
//! their file there. The folder of the service is not a root: no file of `ce/` may name it (the
//! check `edition`), and the SaaS client is found as a mention.
//!
//! A read that the scan cannot see, such as a test that reads a file through a library of another
//! module (the book reads the register of decisions through a library of the runner), is a row
//! written by hand with a third column `via: <how>`: `--write` keeps it, and the lock checks its
//! reader.
//!
//! Readers: `golden:<module>` is a module of the golden `it` binary; `golden-lib:<module>` is a
//! module of the library of `golden-tests`, run by the golden modules that this file names for it;
//! `<crate>` is the tests inside the sources of a crate; `<crate>::<binary>` is an integration test
//! binary; `<crate>::<binary>::<module>` is a module of one.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The table: one `<prefix of a repository path>\t<reader>` line per row, in the folder of the
/// private tools next to the program (`outside-reads.tsv` of `xtask-private`). It is written from
/// the scan; a new row is a reviewed diff.
pub fn table_path() -> PathBuf {
    crate::workspace::backend_root()
        .join(crate::workspace::crate_dir("xtask-private"))
        .join("outside-reads.tsv")
}

/// The text of the table at [`table_path`], read once; empty when there is none (the program
/// alone).
pub fn table() -> &'static str {
    static TABLE: OnceLock<String> = OnceLock::new();
    TABLE.get_or_init(|| std::fs::read_to_string(table_path()).unwrap_or_default())
}

/// The rows of [`table`]: see [`reads_in`].
pub fn reads() -> Vec<(&'static str, &'static str)> {
    reads_in(table())
}

/// The rows of a table as `(prefix, reader)`: both the generated ones and the ones written by hand,
/// which have a third column, `unresolved: <literal>` ([`manual_rows`]) or `via: <how>`
/// ([`via_rows`]).
pub fn reads_in(table: &str) -> Vec<(&str, &str)> {
    table
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let mut cols = l.split('\t');
            Some((cols.next()?, cols.next()?))
        })
        .collect()
}

/// What `affected` runs for a reader: `golden:<module>` (a module of the golden `it` binary) or a
/// nextest binary (`<crate>` for the tests in its sources, `<crate>::<binary>`); `None` means
/// nothing (the path only enters a hash). A module of the library of `golden-tests` runs through
/// the tests that call it. They are named here, because the scan cannot see the calls.
pub fn run_of(reader: &str) -> Result<Option<String>, String> {
    if reader.starts_with("golden:") {
        return Ok(Some(reader.to_string()));
    }
    if let Some(lib) = reader.strip_prefix("golden-lib:") {
        return match lib {
            // Only the hash of the sources of a prepared database, not its meaning.
            "bases" => Ok(None),
            "book" => Ok(Some("golden:book".into())),
            "decisions" => Ok(Some("golden:decisions".into())),
            // The provenance side files of the cases (`spec/provenance/`). Their own checks are in
            // `decisions::` (their basis against the register). `book::` and `checks::` read them
            // too: `affected` names those for the folder itself.
            "provenance" => Ok(Some("golden:decisions".into())),
            // The format of the confidence map: the model, the acceptances, the decisions.
            "assurance" => Ok(Some("golden:checks".into())),
            "glossary" => Ok(Some("golden:glossary".into())),
            "terms" => Ok(Some("golden:terms".into())),
            // `tax_payees`: the test payee details of taxes that a case enters in its setup (the
            // runner). `matrix`: the dictionary of the dimensions that the variants of a case take.
            "explain" | "lib" | "artifacts" | "exec" | "tax_payees" | "matrix" => {
                Ok(Some("golden-tests::cases".into()))
            }
            "snapshot" => Ok(Some("golden-tests::snapshot".into())),
            // The notices of the program and their proving cases: the catalogue of the notices (the
            // Enterprise build checks its own codes with the same library, in ee/edition).
            "notices" => Ok(Some("golden:notices_catalogue".into())),
            // The examples of the server-level methods: the collector runs them last in the YAML
            // case run that writes the API examples.
            "server_examples" => Ok(Some("golden-tests::cases".into())),
            // The private map «key of a registry → YAML cases» (`spec/proofs`). The inventories of
            // the `it` binary read it (notices, rules, checks, norms, calculation rules, recipes,
            // limitations of the help, the book). The check Г7 of the runner also reads it after
            // every case, and the runs of the cases cover that.
            "proofs" => Ok(Some("golden-tests::it".into())),
            // `scenarios`: the catalogue of the scenario generator, checked against the process map
            // and the dictionary. Its rules run in the unit tests of the library; the run itself
            // (`golden:scenario_generator`) is outside the gate.
            "ratchet" | "schema" | "scenarios" => Ok(Some("golden-tests".into())),
            other => Err(format!(
                "golden-lib:{other} reads a path outside the crate: name the tests that run it in \
                 outside_reads::run_of"
            )),
        };
    }
    Ok(Some(reader.to_string()))
}

/// One path a reader names.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Found {
    pub reader: String,
    pub path: String,
}

/// The repository as git knows it. It says what a literal must start with to be a path: the first
/// components of the tracked files, so a new top-level folder or file is never invisible. The
/// folder of the service is not one of them, because no file of `ce/` may name it (the check
/// `edition`). It also says what exists: the tracked files and their folders as the index has them,
/// not the disk, because an untracked build folder such as `ce/engine/app/build` must not change
/// the verdict of the lock between a fresh tree and a built one.
#[derive(Debug, Default)]
pub struct Repo {
    roots: BTreeSet<String>,
    known: BTreeSet<String>,
}

impl Repo {
    /// From a list of tracked files (repository-relative).
    pub fn of_files<'a>(files: impl IntoIterator<Item = &'a str>) -> Repo {
        let mut r = Repo::default();
        for f in files {
            let mut p = f.trim_end_matches('/');
            if let Some(top) = p.split('/').next()
                && !top.is_empty()
                && top != SERVICE_DIR
            {
                r.roots.insert(top.to_string());
            }
            while !p.is_empty() {
                if !r.known.insert(p.to_string()) {
                    break;
                }
                p = dir_of(p);
            }
        }
        r
    }

    /// `git ls-files` of the repository `repo`; `None` outside git.
    pub fn of_git(repo: &Path) -> Option<Repo> {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(["ls-files", "-z"])
            .output()
            .ok()
            .filter(|o| o.status.success())?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        Some(Repo::of_files(text.split('\0').filter(|f| !f.is_empty())))
    }

    pub fn is_root(&self, top: &str) -> bool {
        self.roots.contains(top)
    }

    /// A tracked file or a folder of one.
    fn exists(&self, p: &str) -> bool {
        !p.is_empty() && self.known.contains(p.trim_end_matches('/'))
    }
}

/// The folder of the assistant service (`affected::SAAS_CLIENT` is in it): never a root here.
pub const SERVICE_DIR: &str = {
    // The first component of the SaaS client's folder, `const`: up to its first `/`.
    let b = crate::affected::SAAS_CLIENT.as_bytes();
    let mut n = 0;
    while n < b.len() && b[n] != b'/' {
        n += 1;
    }
    match std::str::from_utf8(b.split_at(n).0) {
        Ok(s) => s,
        Err(_) => "",
    }
};

/// Names of methods and other strings that look like paths and are not files.
const NOT_PATHS: &[&str] = &["tools/list", "tools/call"];

/// Roots whose bare name is also a word of the code. `data`, the private data root of the reference
/// packs, is also the key of every JSON-RPC answer and error (`["data"]`, the pointer `/data/kind`)
/// and the folder of the installed program (`exe_dir.join("data")`). A bare `data` means that word;
/// a read of the root has its `/` (`data/sets/…`) and is still found.
const WORD_ROOTS: &[&str] = &["data"];

/// The reader name for a source file of the crate `krate` (`rel` is relative to the crate).
fn reader_of(krate: &str, rel: &str) -> String {
    let stem = |s: &str| s.split(['/', '.']).next().unwrap_or(s).to_string();
    if let Some(t) = rel.strip_prefix("tests/") {
        if krate == "golden-tests"
            && let Some(m) = t.strip_prefix("it/")
        {
            return format!("golden:{}", stem(m));
        }
        let bin = stem(t);
        return format!("{krate}::{bin}");
    }
    if krate == "golden-tests"
        && let Some(m) = rel.strip_prefix("src/")
    {
        return format!("golden-lib:{}", stem(m));
    }
    krate.to_string()
}

/// A string literal of a Rust source: its text and its position (the character offset of the
/// opening quote and the one right after the closing quote).
#[derive(Debug, Clone, PartialEq)]
struct Lit {
    text: String,
    start: usize,
    end: usize,
    /// The array or slice literal that holds it, by the offset of its `[`
    /// (`for dir in ["tools", "release"] { root.join(dir) }`). An index (`v["tools"]`) and the
    /// arguments of a command (`.args(["app", "--port"])`) do not count.
    array: Option<usize>,
}

/// The string literals of a Rust source (plain, raw `r#"…"#`, byte `b"…"` and `br"…"`), found by a
/// lexer that knows comments (nested `/* */`), character literals (`'"'`, `'\''`) and lifetimes, so
/// a quote inside them opens no string.
#[cfg(test)]
fn literals(src: &str) -> Vec<String> {
    lex(&src.chars().collect::<Vec<_>>())
        .into_iter()
        .map(|l| l.text)
        .collect()
}

fn lex(chars: &[char]) -> Vec<Lit> {
    let mut out = Vec::new();
    let mut i = 0;
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    // The open brackets outside strings and comments.
    let mut brackets: Vec<(char, Option<usize>)> = Vec::new();
    while i < chars.len() {
        let c = chars[i];
        if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'*') {
            let mut depth = 0usize;
            while i < chars.len() {
                if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    depth = depth.saturating_sub(1);
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            continue;
        }
        if c == '\'' {
            // A character literal ('x', '\n', '\'', '\u{..}') or a lifetime / label ('a).
            if chars.get(i + 1) == Some(&'\\') {
                let mut j = i + 2;
                while j < chars.len() && chars[j] != '\'' {
                    j += 1;
                }
                // `'\''`: the escaped quote itself
                if chars.get(i + 2) == Some(&'\'') {
                    j = i + 3;
                }
                i = j + 1;
            } else if chars.get(i + 2) == Some(&'\'') {
                i += 3;
            } else {
                i += 1;
            }
            continue;
        }
        match c {
            '(' | '{' => brackets.push((c, None)),
            '[' => {
                // An array literal, not an index: no value right before it (`v[`, `f()[`, `a][`),
                // or the keyword `in` / `return`, or a macro (`vec![`); and not `.args([`.
                let before: String = chars[..i]
                    .iter()
                    .rev()
                    .filter(|c| !c.is_whitespace())
                    .take(7)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                let word: String = chars[..i]
                    .iter()
                    .rev()
                    .skip_while(|c| c.is_whitespace())
                    .take_while(|c| ident(**c))
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                let indexes = before
                    .chars()
                    .last()
                    .is_some_and(|l| ident(l) || l == ')' || l == ']')
                    && !matches!(word.as_str(), "in" | "return");
                let command = before.ends_with(".args(") || before.ends_with(".arg(");
                brackets.push(('[', (!indexes && !command).then_some(i)));
            }
            ')' | ']' | '}' => {
                brackets.pop();
            }
            _ => {}
        }
        let at_word_start = i == 0 || !ident(chars[i - 1]);
        // r"…", r#"…"#, br"…", b"…"
        let (raw, prefix) = match (c, chars.get(i + 1), chars.get(i + 2)) {
            ('r', Some('"' | '#'), _) if at_word_start => (true, 1),
            ('b', Some('r'), Some('"' | '#')) if at_word_start => (true, 2),
            ('b', Some('"'), _) if at_word_start => (false, 1),
            ('"', _, _) => (false, 0),
            _ => {
                i += 1;
                continue;
            }
        };
        let start = i;
        let mut j = i + prefix;
        let mut hashes = 0;
        if raw {
            while chars.get(j) == Some(&'#') {
                hashes += 1;
                j += 1;
            }
            if chars.get(j) != Some(&'"') {
                i += 1;
                continue;
            }
        }
        j += 1; // the opening quote
        let mut text = String::new();
        while let Some(&ch) = chars.get(j) {
            if !raw && ch == '\\' && chars.get(j + 1) == Some(&'\n') {
                // A string continued on the next line: the break and the indentation are not part
                // of it.
                j += 2;
                while chars.get(j).is_some_and(|c| c.is_whitespace()) {
                    j += 1;
                }
                continue;
            }
            if !raw && ch == '\\' {
                if let Some(&n) = chars.get(j + 1) {
                    text.push(n);
                }
                j += 2;
                continue;
            }
            if ch == '"' && (0..hashes).all(|k| chars.get(j + 1 + k) == Some(&'#')) {
                j += 1 + hashes;
                break;
            }
            text.push(ch);
            j += 1;
        }
        out.push(Lit {
            text,
            start,
            end: j,
            array: brackets.last().and_then(|(_, a)| *a),
        });
        i = j;
    }
    out
}

/// What a literal says about a path outside its crate.
#[derive(Debug, PartialEq)]
enum Reads {
    /// a repository-relative path (or a prefix of one)
    Path(String),
    /// A path the scan cannot place: the table must name it by hand (a row with
    /// `unresolved: <this text>`).
    Unresolved(String),
}

/// The calls whose argument is a piece of a path. There a bare folder name is a path
/// (`.join("docs")`); anywhere else it is a word (`"app"`: a name, a subcommand, a message).
const PATH_CALLS: &[&str] = &[".join(", "Path::new(", "PathBuf::from(", ".push("];

/// What a literal right after is relative to the folder of its file (the rest is relative to the
/// crate).
const INCLUDES: &[&str] = &["include_str!(", "include_bytes!(", "include!(", "#[path="];

/// The paths named by the literals of one source, resolved against the repository `repo`
/// (`file_dir` and `crate_rel` are the repository-relative folders of the file and of its crate).
fn reads_of(src: &str, repo: &Repo, file_dir: &str, crate_rel: &str) -> Vec<Reads> {
    let chars: Vec<char> = src.chars().collect();
    let lits = lex(&chars);
    let code = |a: usize, b: usize| -> String {
        chars[a.min(chars.len())..b.min(chars.len())]
            .iter()
            .filter(|c| !c.is_whitespace())
            .collect()
    };
    let before = |l: &Lit| -> String {
        let from = l.start.saturating_sub(80);
        code(from, l.start)
    };
    let exists = |p: &str| repo.exists(p);
    let is_root = |t: &str| repo.is_root(t);
    // A bare name of a root that is a word of the code is that word (see `WORD_ROOTS`).
    let bare_root = |t: &str| is_root(t) && !WORD_ROOTS.contains(&t);
    // The lists that hold a path (`"ce/engine/app/e2e"`, `"../docs"`): their bare folder names are
    // paths too.
    let path_arrays: BTreeSet<usize> = lits
        .iter()
        .filter(|l| {
            let t = &l.text;
            t.starts_with("../") || (t.contains('/') && is_root(t.split('/').next().unwrap_or("")))
        })
        .filter_map(|l| l.array)
        .collect();
    const MANIFEST_DIR: &str = "env!(\"CARGO_MANIFEST_DIR\")";
    let mut out = Vec::new();
    let mut k = 0;
    while k < lits.len() {
        let mut text = lits[k].text.clone();
        let prev = before(&lits[k]);
        let in_call = PATH_CALLS.iter().any(|c| prev.ends_with(c));
        let array = lits[k].array;
        // A chain of pieces: `.join("docs").join("api")` → docs/api.
        while in_call && k + 1 < lits.len() && code(lits[k].end, lits[k + 1].start) == ").join(" {
            k += 1;
            text = format!("{}/{}", text.trim_end_matches('/'), lits[k].text);
        }
        // The pieces of `concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../", "Makefile")`.
        let from_manifest = prev.ends_with(&format!("{MANIFEST_DIR},"));
        while from_manifest && k + 1 < lits.len() && code(lits[k].end, lits[k + 1].start) == "," {
            k += 1;
            text.push_str(&lits[k].text);
        }
        // The code after the literal: `format!("{}/../…", env!("CARGO_MANIFEST_DIR"))`.
        let after = code(lits[k].end, lits[k].end + 80);
        let manifest_near = prev.contains(MANIFEST_DIR) || after.contains(MANIFEST_DIR);
        k += 1;
        // A format string: the part before the first placeholder.
        let (head, placeholder) = match text.find('{') {
            Some(at) => (text[..at].to_string(), true),
            None => (text.clone(), false),
        };
        let first = |p: &str| p.split('/').next().unwrap_or("").to_string();
        let path_like = |p: &str| p.contains('/') && is_root(&first(p));
        // `{}/../…` with the manifest folder as the argument: the tail is from the crate
        if placeholder
            && text.starts_with("{}/..")
            && let Some(rest) = text.strip_prefix("{}/")
        {
            let tail_head = rest.split('{').next().unwrap_or("");
            match manifest_near
                .then(|| normalize(&format!("{crate_rel}/{tail_head}")))
                .flatten()
                .filter(|p| exists(p) || exists(dir_of(p)))
            {
                Some(p) => out.push(Reads::Path(p)),
                None => out.push(Reads::Unresolved(text.clone())),
            }
            continue;
        }
        if head.starts_with("../") || head.starts_with("./") {
            // Under include_str! / include_bytes! / include! / #[path] the path is relative to the
            // file; anywhere else it is relative to the crate (CARGO_MANIFEST_DIR joined, or the
            // working folder of a test, which is its crate). It is kept when it is on disk (for a
            // literal cut by a placeholder inside a name, when its folder is). The repository
            // itself (`"../../.."`, with the rest read in pieces after it) or a path that exists
            // nowhere is a finding.
            let from_file = INCLUDES.iter().any(|c| prev.ends_with(c));
            let base = if from_file { file_dir } else { crate_rel };
            let cut_in_name = placeholder && !head.ends_with('/');
            let placed = normalize(&format!("{base}/{head}")).filter(|p| {
                if cut_in_name {
                    exists(dir_of(p))
                } else {
                    exists(p)
                }
            });
            match placed {
                Some(p) => out.push(Reads::Path(p)),
                None => out.push(Reads::Unresolved(text.clone())),
            }
        } else if let Some(rest) = head.strip_prefix('/') {
            // `concat!(env!("CARGO_MANIFEST_DIR"), "/../../../docs/…")`,
            // `env!(…).to_owned() + "/../…"`: resolved from the crate when the manifest folder
            // stands next to it, otherwise a finding.
            if rest.starts_with("..") {
                match manifest_near
                    .then(|| normalize(&format!("{crate_rel}/{rest}")))
                    .flatten()
                    .filter(|p| exists(p) || (placeholder && exists(dir_of(p))))
                {
                    Some(p) => out.push(Reads::Path(p)),
                    None => out.push(Reads::Unresolved(text.clone())),
                }
            } else if manifest_near && let Some(p) = normalize(&format!("{crate_rel}/{rest}")) {
                // `concat!(env!("CARGO_MANIFEST_DIR"), "/docs/…")`: a path of the crate itself
                out.push(Reads::Path(p));
            }
            // Anywhere else `/…` is an absolute path or a JSON pointer (`/data/kind`), not a path
            // of the repository.
        } else if head.is_empty() && placeholder {
            // `format!("{}/docs/api/{name}.json", root)`: a path from a root folder after an
            // unknown prefix.
            let tail = text.split_once('}').map_or("", |(_, t)| t);
            if let Some(rest) = tail.strip_prefix('/')
                && is_root(&first(rest))
            {
                out.push(Reads::Unresolved(text.clone()));
            }
        } else if path_like(&head) || (in_call && bare_root(head.trim_end_matches('/'))) {
            out.push(Reads::Path(head.trim_end_matches('/').to_string()));
        } else if prev.ends_with('=')
            && !prev.ends_with("==")
            && !prev.ends_with("!=")
            && bare_root(&head)
        {
            // A bare folder name bound to a name (`const SPEC: &str = "spec";`, joined later)
            // cannot be told from a word. It is a finding; a row written by hand says which it is.
            out.push(Reads::Unresolved(format!("= {head}")));
        } else if let Some(a) = array
            && bare_root(&head)
        {
            // A bare folder name in a list is a path when the list holds paths
            // (`for dir in ["tools", "release", "ce/engine/app/e2e"] { root.join(dir) }`).
            // Otherwise it cannot be told from a name (`["engine", "app", "serve"]`): it is a
            // finding, and a row written by hand says which it is.
            if path_arrays.contains(&a) {
                out.push(Reads::Path(head.clone()));
            } else {
                out.push(Reads::Unresolved(format!("[{head}]")));
            }
        }
        // A bare folder name anywhere else (a key of JSON, an argument, a message) is a word.
    }
    out
}

/// The folder of a repository-relative path.
fn dir_of(p: &str) -> &str {
    p.rsplit_once('/').map_or("", |(d, _)| d)
}

/// The client paths a text mentions anywhere (code or comment): `ce/engine/app/lib/…` and those of the SaaS
/// client.
fn client_mentions(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    for start in ["ce/engine/app/", crate::affected::SAAS_CLIENT] {
        let mut from = 0;
        while let Some(i) = src.get(from..).and_then(|s| s.find(start)) {
            let at = from + i;
            from = at + start.len();
            // A word boundary before: `myapp/` is not `ce/engine/app/`.
            let before = src.get(..at).and_then(|s| s.chars().last());
            if before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '/' || c == '.') {
                continue;
            }
            let path: String = src
                .get(at..)
                .unwrap_or("")
                .chars()
                .take_while(|c| c.is_alphanumeric() || matches!(c, '/' | '_' | '-' | '.'))
                .collect();
            out.push(path.trim_end_matches('.').to_string());
        }
    }
    out
}

/// The prefix kept in the table: the first two components (`docs/api`), or the file itself at the
/// top (`Makefile`). A path in the program or in the private crates keeps more of them, so that a
/// row names the crate, the module or the part of the engine that is read (`ce/engine/app/lib`),
/// not every crate.
pub fn prefix(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    // A crate, a module or a part of the engine (`ce/engine/crates/kernel`,
    // `ce/modules/vat/backend`, `ce/engine/app/lib`), a crate of Enterprise or of the runner
    // (`ee/crates/report-builder`).
    let n = if parts.starts_with(&["ce", "engine"]) || parts.starts_with(&["ce", "modules"]) {
        4
    } else if parts.starts_with(&["ee", "crates"]) || parts.starts_with(&["qa", "crates"]) {
        3
    } else {
        2
    };
    parts.iter().take(n).copied().collect::<Vec<_>>().join("/")
}

/// `a/b/../c` → `a/c`; `None` when it climbs out.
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

/// What the scan finds: the paths that the tests name outside their crate, and the literals that
/// look like such a path but cannot be placed (`path` is then the literal itself). Each of the
/// latter needs a row of the table written by hand.
#[derive(Debug, Default)]
pub struct Scan {
    pub found: BTreeSet<Found>,
    pub unresolved: BTreeSet<Found>,
}

/// Every path outside its crate that a test source of the workspace names (`backend` is the backend
/// folder of the repository).
pub fn scan(backend: &Path) -> Scan {
    let root = backend.parent().unwrap_or(backend);
    let repo = Repo::of_git(root).unwrap_or_else(|| {
        // Outside git (a copy of the sources): the folders on disk, at the top only.
        let names: Vec<String> = std::fs::read_dir(root)
            .map(|d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        Repo::of_files(names.iter().map(String::as_str))
    });
    scan_with(backend, &repo)
}

/// The crates whose code itself reads the repository, not only their tests: the runner of the
/// cases (`golden-tests`, its library) and the tools over the private sources (`xtask-private`).
const SOURCE_READERS: &[&str] = &["golden-tests", "xtask-private"];

/// [`scan`] against a given view of the repository.
pub fn scan_with(backend: &Path, repo: &Repo) -> Scan {
    let mut out = Scan::default();
    let Some(repo_root) = backend.parent() else {
        return out;
    };
    // The crate folders after the rebuild: ce/engine/crates/*, ce/modules/*/backend, ee/crates/*
    let mut crates = Vec::new();
    for (folder, below) in [
        ("ce/engine/crates", ""),
        ("ce/modules", "backend"),
        ("ee/crates", ""),
        ("qa/crates", ""),
    ] {
        let Ok(entries) = std::fs::read_dir(repo_root.join(folder)) else {
            continue;
        };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let (krate, rel) = if below.is_empty() {
                (name.clone(), format!("{folder}/{name}"))
            } else {
                (format!("mod-{name}"), format!("{folder}/{name}/{below}"))
            };
            crates.push((krate, repo_root.join(&rel), rel));
        }
    }
    crates.sort();
    for (krate, dir, crate_rel) in crates {
        let mut files = Vec::new();
        walk(&dir, &mut files);
        let sources: Vec<(String, String)> = files
            .iter()
            .filter_map(|f| {
                let rel = f
                    .strip_prefix(&dir)
                    .ok()?
                    .to_string_lossy()
                    .replace('\\', "/");
                Some((rel, std::fs::read_to_string(f).ok()?))
            })
            .collect();
        // The files of the test modules that a source declares (`#[cfg(test)] mod tests;` →
        // `tests.rs` beside it, and everything under such a module).
        let test_modules = test_module_files(&sources);
        for (rel, src) in &sources {
            let (rel, src) = (rel.as_str(), src.as_str());
            // src/ of a crate other than golden-tests: only its test modules read the repository
            let test_code = src.contains("#[cfg(test)]")
                || test_modules.iter().any(|m| {
                    rel == m || rel.starts_with(&format!("{}/", m.trim_end_matches(".rs")))
                });
            if rel.starts_with("src/") && !SOURCE_READERS.contains(&krate.as_str()) && !test_code {
                continue;
            }
            let reader = reader_of(&krate, rel);
            let file_dir = format!(
                "{crate_rel}/{}",
                rel.rsplit_once('/').map_or("", |(d, _)| d)
            );
            let mut paths = Vec::new();
            for r in reads_of(src, repo, &file_dir, &crate_rel) {
                match r {
                    Reads::Path(p) => paths.push(p),
                    Reads::Unresolved(text) => {
                        out.unresolved.insert(Found {
                            reader: reader.clone(),
                            path: text,
                        });
                    }
                }
            }
            paths.extend(client_mentions(src));
            for p in paths {
                let top = p.split('/').next().unwrap_or("");
                if !repo.is_root(top) || p.contains(char::is_whitespace) {
                    continue;
                }
                if NOT_PATHS.iter().any(|n| p.starts_with(n)) {
                    continue;
                }
                if p == crate_rel || p.starts_with(&format!("{crate_rel}/")) {
                    continue;
                }
                // A name that matches nothing git tracks (`backend/crates/mod-x/src/a.rs` in the
                // sample of a test, the untracked build `ce/engine/app/build/web`) reads nothing
                // that a change can touch; once it is tracked, the scan sees it.
                if !repo.exists(&prefix(&p)) {
                    continue;
                }
                out.found.insert(Found {
                    reader: reader.clone(),
                    path: p,
                });
            }
        }
    }
    out
}

/// The files of the test modules declared out of line: `#[cfg(test)] mod name;` in `src/a.rs` gives
/// `src/a/name.rs` (in `lib.rs`, `main.rs` or `mod.rs` it gives `name.rs` beside the file).
/// `name/mod.rs` and the files under `name/` are test code too (the set holds `<folder>/name.rs`,
/// and its folder is `<folder>/name/`).
fn test_module_files(sources: &[(String, String)]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (rel, src) in sources {
        let mut rest = src.as_str();
        while let Some(at) = rest.find("#[cfg(test)]") {
            rest = &rest[at + "#[cfg(test)]".len()..];
            // Attributes in between are skipped, so a `#[path = …]` module is treated as if it had
            // its default file name.
            let mut t = rest.trim_start();
            while t.starts_with("#[") {
                t = t.find(']').map_or("", |e| t[e + 1..].trim_start());
            }
            let Some(decl) = t
                .strip_prefix("mod ")
                .or_else(|| t.strip_prefix("pub mod "))
            else {
                continue;
            };
            let name: String = decl
                .trim_start()
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if name.is_empty()
                || !decl.trim_start()[name.len()..]
                    .trim_start()
                    .starts_with(';')
            {
                continue;
            }
            let file = rel.rsplit('/').next().unwrap_or(rel.as_str());
            let base = if matches!(file, "lib.rs" | "main.rs" | "mod.rs") {
                dir_of(rel).to_string()
            } else {
                rel.trim_end_matches(".rs").to_string()
            };
            out.insert(format!("{base}/{name}.rs"));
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
            if p.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// What a change of `file` runs by the table `table`: the targets of the readers in the rows whose
/// prefix `file` is under (a prefix of one component, such as `app`, covers every file under it).
pub fn runs_in(table: &[(&str, &str)], file: &str) -> BTreeSet<String> {
    table
        .iter()
        .filter(|(p, _)| file == *p || file.starts_with(&format!("{p}/")))
        .filter_map(|(_, r)| run_of(r).ok().flatten())
        .collect()
}

/// The rows the scan gives (`prefix\treader`, sorted, unique).
pub fn rows(found: &BTreeSet<Found>) -> BTreeSet<(String, String)> {
    found
        .iter()
        .map(|f| (prefix(&f.path), f.reader.clone()))
        .collect()
}

/// The rows of the table written by hand, as `(prefix, reader, the literal)` from the lines
/// `<prefix>\t<reader>\tunresolved: <literal>`: each declares a path that the scan cannot place.
pub fn manual_rows(table: &str) -> Vec<(String, String, String)> {
    table.lines().filter_map(manual_row).collect()
}

/// The rows of a read the scan cannot see: `(prefix, reader)` of the lines
/// `<prefix>\t<reader>\tvia: <how>` (the module header).
pub fn via_rows(table: &str) -> Vec<(String, String)> {
    table
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let mut cols = l.splitn(3, '\t');
            let (p, r, m) = (cols.next()?, cols.next()?, cols.next()?);
            m.starts_with("via: ")
                .then(|| (p.to_string(), r.to_string()))
        })
        .collect()
}

/// One row written by hand: `<prefix>\t<reader>\tunresolved: <literal>[\t<why>]`; the prefix `-`
/// says the literal names no file of the repository (a name, a sample of a path traversal).
pub fn manual_row(line: &str) -> Option<(String, String, String)> {
    if line.starts_with('#') {
        return None;
    }
    let mut cols = line.splitn(4, '\t');
    let (p, r, m) = (cols.next()?, cols.next()?, cols.next()?);
    let lit = m.strip_prefix("unresolved: ")?;
    Some((p.to_string(), r.to_string(), lit.to_string()))
}

/// What the lock finds wrong.
#[derive(Debug, Default)]
pub struct Problems {
    /// rows the scan needs that the table lacks (with an example path)
    pub missing: Vec<String>,
    /// Rows of the table that nothing needs.
    pub stale: Vec<String>,
    /// Readers in the library of `golden-tests` with no tests named to run them.
    pub unmapped: Vec<String>,
    /// Literals that the scan cannot place without a row written by hand.
    pub unresolved: Vec<String>,
}

impl Problems {
    pub fn is_empty(&self) -> bool {
        self.missing.is_empty()
            && self.stale.is_empty()
            && self.unmapped.is_empty()
            && self.unresolved.is_empty()
    }
}

/// The lock against the table `table`.
pub fn check_against(scan: &Scan, table: &str) -> Problems {
    let found = &scan.found;
    let need = rows(found);
    let manual = manual_rows(table);
    let via = via_rows(table);
    let have: BTreeSet<(String, String)> = table
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let mut cols = l.split('\t');
            Some((cols.next()?.to_string(), cols.next()?.to_string()))
        })
        .collect();
    let generated: BTreeSet<(String, String)> = table
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#') && l.split('\t').count() == 2)
        .filter_map(|l| l.split_once('\t'))
        .map(|(p, r)| (p.to_string(), r.to_string()))
        .collect();
    let example = |p: &str, r: &str| {
        found
            .iter()
            .find(|f| f.reader == r && prefix(&f.path) == p)
            .map_or(String::new(), |f| format!(" (e.g. {})", f.path))
    };
    let mut problems = Problems {
        missing: need
            .difference(&have)
            .map(|(p, r)| format!("{p}\t{r}{}", example(p, r)))
            .collect(),
        stale: generated
            .difference(&need)
            .map(|(p, r)| format!("{p}\t{r}"))
            .collect(),
        // The readers of the rows that the scan gives and of the rows written by hand.
        unmapped: need
            .iter()
            .map(|(_, r)| r.as_str())
            .chain(manual.iter().map(|(_, r, _)| r.as_str()))
            .chain(via.iter().map(|(_, r)| r.as_str()))
            .filter_map(|r| run_of(r).err())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect(),
        unresolved: Vec::new(),
    };
    for u in &scan.unresolved {
        if !manual
            .iter()
            .any(|(_, r, lit)| *r == u.reader && *lit == u.path)
        {
            problems.unresolved.push(format!(
                "{}\t«{}» — a path the scan cannot place: add a row `<prefix>\\t{}\\tunresolved: {}`",
                u.reader, u.path, u.reader, u.path
            ));
        }
    }
    for (p, r, lit) in &manual {
        if !scan
            .unresolved
            .iter()
            .any(|u| u.reader == *r && u.path == *lit)
        {
            problems
                .stale
                .push(format!("{p}\t{r}\tunresolved: {lit} (the literal is gone)"));
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row for a read that the scan cannot see is declared by hand: it is never stale, and its
    /// reader is mapped.
    #[test]
    fn a_row_via_a_library_is_declared_by_hand() {
        let table = "spec/x\tgolden:book\tvia: the book reads it through a library\n";
        assert_eq!(
            via_rows(table),
            [("spec/x".to_string(), "golden:book".to_string())]
        );
        let p = check_against(&Scan::default(), table);
        assert!(p.is_empty(), "{p:?}");
        let bad = check_against(&Scan::default(), "spec/x\tgolden-lib:nothing\tvia: x\n");
        assert_eq!(bad.unmapped.len(), 1, "{bad:?}");
    }

    /// A small repository as git knows it: a crate, the folders its tests read, the top-level
    /// files and folders (`deploy/`, `README.md`), and no build folder (`ce/engine/app/build` is untracked).
    fn repo() -> Repo {
        Repo::of_files([
            "ce/engine/crates/k/tests/it/a.rs",
            "ce/engine/crates/k/fixtures/a.txt",
            "ce/engine/crates/k/src/lib.rs",
            "docs/api/examples/doc.post.json",
            "docs/api/openrpc.json",
            "docs/guide/api-contract.md",
            "ce/engine/crates/regforms/xsd/F0103309/sample.xml",
            "spec/rules/x.yaml",
            "ce/engine/app/lib/core/json.dart",
            "release/README.md",
            "tools/doctor.sh",
            "analytics/README.md",
            "deploy/swarm/stack.yml",
            "README.md",
            "Makefile",
            "data/sets/x.json",
        ])
    }

    fn paths_in(src: &str, file_dir: &str) -> (Vec<String>, Vec<String>) {
        let repo = repo();
        let mut paths = Vec::new();
        let mut unresolved = Vec::new();
        for r in reads_of(src, &repo, file_dir, "ce/engine/crates/k") {
            match r {
                Reads::Path(p) => paths.push(p),
                Reads::Unresolved(t) => unresolved.push(t),
            }
        }
        (paths, unresolved)
    }

    /// A relative literal is placed both from the folder of the file and from the crate, wherever
    /// it exists on disk: `CARGO_MANIFEST_DIR.join("../../../../docs/…")` and a test reading
    /// `../../../../docs/…` from its working folder are relative to the crate, not to the file.
    #[test]
    fn a_relative_path_is_placed_where_it_is_on_disk() {
        // The macro name is passed separately: the check `edition` reads this file and rejects an
        // include that leaves the crate.
        let src = format!(
            r#"let e = env!("CARGO_MANIFEST_DIR"); Path::new(e).join("../../../../docs/api/examples/");
               let x = std::fs::read(format!("../../../../docs/api/examples/{{m}}.json"));
               let y = {}("../../fixtures/a.txt");"#,
            "include_str!"
        );
        let (p, u) = paths_in(&src, "ce/engine/crates/k/tests/it");
        assert!(p.contains(&"docs/api/examples".to_string()), "{p:?}");
        assert!(
            !p.iter().any(|x| x.starts_with("ce/engine/crates/docs")),
            "{p:?}"
        );
        // include_str! from the file's folder
        assert!(
            p.contains(&"ce/engine/crates/k/fixtures/a.txt".to_string()),
            "{p:?}"
        );
        assert!(u.is_empty(), "{u:?}");
        // For a relative path that exists nowhere on disk, the lock asks for a row written by hand.
        let (_, u) = paths_in(
            r#"let z = read("../../nowhere/x.json");"#,
            "ce/engine/crates/k/tests",
        );
        assert_eq!(u, vec!["../../nowhere/x.json"]);
    }

    /// A character literal `'"'` opens no string. A path built by `concat!`, `format!` or a chain
    /// of `join` is placed or, when it cannot be placed, is a finding, never «no read».
    #[test]
    fn a_path_built_in_pieces_is_placed_or_declared() {
        let (p, _) = paths_in(
            r#"let q = '"'; let s = root.join("ce/engine/crates/regforms/xsd"); let r = read_to_string("docs/guide/glossary-terms.md");"#,
            "ce/engine/crates/k/src",
        );
        assert_eq!(
            p,
            vec![
                "ce/engine/crates/regforms/xsd",
                "docs/guide/glossary-terms.md"
            ]
        );
        let (p, _) = paths_in(
            r#"include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../docs/api/openrpc.json"))"#,
            "ce/engine/crates/k/tests",
        );
        assert_eq!(p, vec!["docs/api/openrpc.json"]);
        let (p, u) = paths_in(
            r#"format!("{}/docs/api/{name}.json", root)"#,
            "ce/engine/crates/k/tests",
        );
        assert!(p.is_empty());
        assert_eq!(u, vec!["{}/docs/api/{name}.json"]);
        let (p, _) = paths_in(
            r#"root.join("docs").join("api")"#,
            "ce/engine/crates/k/tests",
        );
        assert_eq!(p, vec!["docs/api"]);
        let (p, _) = paths_in(
            r#"let x = "ce/engine/app/lib/{name}.dart";"#,
            "ce/engine/crates/k/tests",
        );
        assert_eq!(p, vec!["ce/engine/app/lib"]);
    }

    /// A bare word is not a path: `"app"` is the name of a module, `ledgerd app` the subcommand,
    /// `.expect("app")` a message. Under `join` it is a path.
    #[test]
    fn a_word_is_no_path() {
        let (p, u) = paths_in(
            r#"cmd.arg("app"); x.expect("app"); json!({"docs": 1}); if x == "spec" {}"#,
            "ce/engine/crates/k/tests",
        );
        assert!(p.is_empty() && u.is_empty(), "{p:?} {u:?}");
        // A bare folder name bound to a name may be joined later, so it is a finding.
        let (p, u) = paths_in(r#"let d = "docs";"#, "ce/engine/crates/k/tests");
        assert!(p.is_empty() && u == vec!["= docs"], "{p:?} {u:?}");
        let (p, _) = paths_in(r#"repo.join("spec")"#, "ce/engine/crates/k/tests");
        assert_eq!(p, vec!["spec"]);
    }

    /// The rows written by hand: a literal the scan cannot place is declared by its text, and a
    /// row whose literal is gone is stale.
    #[test]
    fn an_unresolved_literal_needs_a_row_by_hand() {
        let mut s = Scan::default();
        s.unresolved.insert(Found {
            reader: "server::it".into(),
            path: "{}/docs/api/{name}.json".into(),
        });
        let p = check_against(&s, "");
        assert_eq!(p.unresolved.len(), 1, "{p:?}");
        let table = "docs/api\tserver::it\tunresolved: {}/docs/api/{name}.json\n";
        assert!(
            check_against(&s, table).is_empty(),
            "{:?}",
            check_against(&s, table)
        );
        let p = check_against(&Scan::default(), table);
        assert_eq!(p.stale.len(), 1, "{p:?}");
    }

    // ---- the second look of the review ----

    /// The roots are the first components of what git tracks, so `deploy/` and the files at the top
    /// of the repository (`README.md`) are paths; the folder of the service is never a root. The
    /// tests of `xtask-private` cover the real repository and its table.
    #[test]
    fn every_top_level_folder_and_file_git_tracks_is_a_root() {
        let (p, u) = paths_in(
            r#"for dir in ["tools", "deploy", "ce/engine/app/e2e"] { names_in(&root.join(dir)); }
               let readme = read_to_string(root().join("README.md"));
               let s = "deploy/swarm/stack.yml";"#,
            "ce/engine/crates/k/tests",
        );
        for want in ["deploy", "README.md", "deploy/swarm/stack.yml"] {
            assert!(p.iter().any(|x| x == want), "{want} not in {p:?} ({u:?})");
        }
        let r = Repo::of_files(["deploy/x", "README.md", &format!("{SERVICE_DIR}/x")]);
        assert!(r.is_root("deploy") && r.is_root("README.md") && !r.is_root(SERVICE_DIR));
        // By a table, a new file in deploy/ runs its reader, and an edit of README.md runs its own
        // reader.
        let table = "deploy\tgolden:config_vars\nREADME.md\tgolden:architecture_doc\n";
        let table = reads_in(table);
        assert!(runs_in(&table, "deploy/probe.sh").contains("golden:config_vars"));
        assert!(runs_in(&table, "README.md").contains("golden:architecture_doc"));
        assert!(runs_in(&table, "README.mdx").is_empty());
    }

    /// What exists is what git tracks. An untracked build folder (`ce/engine/app/build/web`, named
    /// by `server/build.rs`) is not a read, whether it is on disk or not, so the lock gives the
    /// same verdict in a fresh tree and in a built one.
    #[test]
    fn existence_is_the_index_not_the_disk() {
        let r = repo();
        assert!(r.exists("docs/api") && r.exists("docs/api/examples/doc.post.json"));
        assert!(!r.exists("ce/engine/app/build") && !r.exists("ce/engine/app/build/web"));
        let (_, u) = paths_in(
            r#"let web = root.join("../../app/build/web");"#,
            "ce/engine/crates/k",
        );
        assert_eq!(
            u,
            vec!["../../app/build/web"],
            "an untracked folder cannot be placed"
        );
    }

    /// Six forms of a path: each is placed or is a finding, never «no read».
    #[test]
    fn the_forms_of_the_second_look_are_placed_or_declared() {
        // E: a folder through a constant
        let (_, u) = paths_in(
            r#"const SPEC: &str = "spec"; root.join(SPEC).join("norms")"#,
            "ce/engine/crates/k/tests",
        );
        assert_eq!(u, vec!["= spec"]);
        // F: `format!("{}/../…", env!("CARGO_MANIFEST_DIR"))` (closing.rs:276)
        let (p, u) = paths_in(
            r#"let path = format!(
        "{}/../../crates/regforms/xsd/{code}/sample.xml",
        env!("CARGO_MANIFEST_DIR")
    );"#,
            "ce/engine/crates/k/tests",
        );
        assert_eq!(
            (p, u),
            (vec!["ce/engine/crates/regforms/xsd".to_string()], vec![])
        );
        // G: a literal continued with `\` on the next line
        let (p, _) = paths_in(
            "read(\"analytics/\\\n        README.md\")",
            "ce/engine/crates/k/tests",
        );
        assert_eq!(p, vec!["analytics/README.md"]);
        // H: `env!(…).to_owned() + "/../…"`
        let (p, _) = paths_in(
            r#"let d = env!("CARGO_MANIFEST_DIR").to_owned() + "/../../../../tools/doctor.sh";"#,
            "ce/engine/crates/k/tests",
        );
        assert_eq!(p, vec!["tools/doctor.sh"]);
        // I: `concat!` of three pieces
        let (p, _) = paths_in(
            r#"include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../", "Makefile"))"#,
            "ce/engine/crates/k/tests",
        );
        assert_eq!(p, vec!["Makefile"]);
        // The same without a manifest folder next to it is a finding.
        let (p, u) = paths_in(
            r#"let d = base + "/../../../../tools/doctor.sh";"#,
            "ce/engine/crates/k",
        );
        assert!(
            p.is_empty() && u == vec!["/../../../../tools/doctor.sh"],
            "{p:?} {u:?}"
        );
        // A test module in a separate file: with `#[cfg(test)] mod tests;`, `tests.rs` is test
        // code.
        let sources = vec![
            (
                "src/envelope.rs".to_string(),
                "#[cfg(test)]\nmod tests;\n".to_string(),
            ),
            (
                "src/lib.rs".to_string(),
                "#[cfg(test)]\n#[path = \"x.rs\"]\nmod checks;".to_string(),
            ),
        ];
        assert_eq!(
            test_module_files(&sources),
            [
                "src/checks.rs".to_string(),
                "src/envelope/tests.rs".to_string()
            ]
            .into_iter()
            .collect()
        );
    }

    /// Bare, the data root (`data/`) is a word of the code: the key of a JSON-RPC answer, a pointer
    /// into it, a folder next to the installed program. With its `/` it is a read. An absolute `/…`
    /// after the manifest folder is a path of the crate; anywhere else it is not a path of the
    /// repository.
    #[test]
    fn the_word_data_and_absolute_paths_are_not_reads_of_the_repository() {
        let (p, u) = paths_in(
            r#"let k = &v["data"]["kind"]; let at = v.pointer("/data/children/1/name");
            let packs = exe_dir.join("data").join(PACKS_DIR); let e = ["data", "kind"];"#,
            "ce/engine/crates/k/tests",
        );
        assert!(p.is_empty() && u.is_empty(), "{p:?} {u:?}");
        let (p, _) = paths_in(
            r#"let s = std::fs::read(root.join("data/sets/x.json"));"#,
            "ce/engine/crates/k/tests",
        );
        assert_eq!(p, vec!["data/sets/x.json"]);
        let (p, u) = paths_in(
            r#"let path = concat!(env!("CARGO_MANIFEST_DIR"), "/docs/oblikdata.schema.json");"#,
            "ce/engine/crates/k/src",
        );
        assert!(
            p == vec!["ce/engine/crates/k/docs/oblikdata.schema.json"] && u.is_empty(),
            "{p:?} {u:?}"
        );
        let (p, u) = paths_in(r#"let url = "/docs/api";"#, "ce/engine/crates/k/tests");
        assert!(p.is_empty() && u.is_empty(), "{p:?} {u:?}");
    }

    /// A change of a file runs the readers of every row whose prefix it is under, through
    /// [`run_of`]: a module of the runner library runs through the tests that call it. The tests of
    /// `xtask-private` cover the real table.
    #[test]
    fn a_change_of_a_file_runs_the_readers_of_its_prefixes() {
        let table = "ce/engine/app/lib\tgolden:ui_targets\n\
                     ce/engine/app/lib\tgolden-lib:terms\n\
                     ce/engine/app/lib\tgolden-lib:snapshot\n\
                     ce/engine/app/lib/shell\tserver::it\n\
                     ce/engine/docs/api\tgolden-lib:bases\n";
        let table = reads_in(table);
        let r = runs_in(&table, "ce/engine/app/lib/shell/routes.dart");
        for t in [
            "golden:ui_targets",
            "golden:terms",
            "golden-tests::snapshot",
            "server::it",
        ] {
            assert!(r.contains(t), "{t} not in {r:?}");
        }
        // A reader that only enters a hash runs nothing.
        assert!(runs_in(&table, "ce/engine/docs/api/openrpc.json").is_empty());
        assert!(runs_in(&table, "ce/engine/app/libx/a.dart").is_empty());
    }

    #[test]
    fn literals_comments_and_relative_paths_are_found() {
        let src = r#"
// the client's rules, ported: ce/engine/app/lib/features/regforms/regforms_models.dart
fn t() {
    let a = repo_root().join("ce/engine/app/lib/shell/routes.dart");
    let b = fs::read_to_string("../../../../docs/api/openrpc.json");
    let c = "tools/call"; // a method of MCP, not a path
    let d = "myapp/lib";
}
"#;
        assert!(literals(src).contains(&"ce/engine/app/lib/shell/routes.dart".to_string()));
        assert_eq!(
            client_mentions(src),
            vec![
                "ce/engine/app/lib/features/regforms/regforms_models.dart",
                "ce/engine/app/lib/shell/routes.dart"
            ]
        );
        assert_eq!(
            prefix("ce/engine/app/lib/shell/routes.dart"),
            "ce/engine/app/lib"
        );
        assert_eq!(prefix("Makefile"), "Makefile");
        assert_eq!(
            normalize("backend/crates/golden-tests/tests/it/../../../../../docs/api/x.json")
                .as_deref(),
            Some("docs/api/x.json")
        );
        assert_eq!(
            reader_of("golden-tests", "tests/it/ui_targets.rs"),
            "golden:ui_targets"
        );
        assert_eq!(
            reader_of("golden-tests", "tests/it/report_builder/sql.rs"),
            "golden:report_builder"
        );
        assert_eq!(
            reader_of("golden-tests", "src/terms/extract.rs"),
            "golden-lib:terms"
        );
        assert_eq!(reader_of("server", "tests/it/help_pages.rs"), "server::it");
        assert_eq!(reader_of("server", "tests/api_docs.rs"), "server::api_docs");
        assert_eq!(reader_of("engine", "src/lib.rs"), "engine");
    }
}
