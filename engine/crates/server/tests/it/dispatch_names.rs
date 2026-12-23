//! The server's dispatcher names no method outside the «method → feature» table
//! (`src/rpc/features.rs`), which the build checks against the registries (the server's registry at
//! compile time, the engine's when the application is assembled).
//!
//! The test reads every file in `src/` (the list comes from the directory): the dispatcher, access,
//! the call context, the transport and the server registry, everything but the use cases
//! (`usecases/*/`, where `NAME` declares a method and a use case calls the engine by name) and the
//! table itself. The files in [`DATA`], where a name is data rather than a branch, are read too,
//! and each has its allowed findings as «file → literals» pairs. In code (not in comments or tests)
//! it finds:
//!
//! 1. a string literal with a method name from either registry, or with a method namespace and a
//!    dot (`"user."`, part of a name assembled later);
//! 2. `concat!` with a literal containing a dot (a name assembled from parts);
//! 3. a comparison (`==`, `!=`) of `method`, `name` or `….name()` with a literal, a constant
//!    (`UPPER_CASE`) or a crate path;
//! 4. `<CONSTANT>.contains(… method / name …)` with a list the table does not derive
//!    (`NOT_ACTIVITY`, `SERVICE_WRITES`, `LOGIN_SCREEN`, `REWRITE_A_BASE`).
//!
//! **Its limit**: a name built at run time (`format!`, a `String` pushed together), compared
//! through its own function (`is(m, X)`) or through a variable not called `method` / `name`, gets
//! through. That is why the dispatcher reads only the table, and the build checks the table, not
//! the source text.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The files of `src/` where a method name is data, not a branch of the dispatcher, each with the
/// reason and exactly the findings of rules 1–4 it is allowed. These are «file → its literals»
/// pairs, not whole files left out: a new branch on a name in such a file is a finding like
/// anywhere else, and an allowed finding the file no longer has also fails, so the lists only
/// shrink. [`LITERALS`] allows all names of rules 1–2 (a literal, `concat!`) in a file whose
/// literals are data by their nature and numerous (`docs/api` pages, print form samples, value
/// sources of the description). A comparison or a list of its own (rules 3–4) is still a finding
/// there unless named exactly, so a branch on a name cannot hide in any file of the list.
const DATA: &[(&str, &str, &[&str])] = &[
    (
        "api.rs",
        "the sources of the values of the params in the description of the API (VALUES_FROM)",
        &[LITERALS],
    ),
    (
        "api_docs.rs",
        "the text of the pages of `docs/api` that `ledgerd api-docs` writes (it names methods to a reader)",
        &[LITERALS],
    ),
    (
        "samples.rs",
        "`ledgerd print-samples` calls the methods that make the samples of the print forms",
        &[LITERALS, "порівняння назви методу == зі сталою «name»"],
    ),
    (
        "templates.rs",
        "the template of a new base calls `ui.prefs.*` and `catalog.list` of the engine from code",
        &[
            "рядок з назвою «ui.prefs.set»: «ui.prefs.set»",
            "рядок з назвою «ui.prefs.get»: «ui.prefs.get»",
            "рядок з назвою «catalog.list»: «catalog.list»",
        ],
    ),
    (
        "upgrade.rs",
        "the background upgrade of a base calls `closing.afterUpdate.step` from code",
        &["рядок з назвою «closing.afterUpdate.step»: «closing.afterUpdate.step»"],
    ),
    (
        "trial_reclose.rs",
        "the background trial re-closing of a free base calls `closing.trial.step` from code",
        &["рядок з назвою «closing.trial.step»: «closing.trial.step»"],
    ),
    (
        "bug_report/body.rs",
        "a report of a problem leaves out the calls that tell nothing of what the person did (`is_noise`); the call itself was answered already",
        &[LITERALS, "EXACT.contains(…) за назвою методу"],
    ),
    (
        "logging.rs",
        "the log of requests names the type of a document of a `doc.*` call; it reads the answer, it decides nothing of the call",
        &["частина назви «doc.»"],
    ),
];

/// As an allowed finding of a file in [`DATA`], stands for every finding of rules 1–2 (a name as a
/// literal or assembled by `concat!`).
const LITERALS: &str = "<літерали з назвами>";

/// Whether a finding is of the rules 1–2.
fn of_literals(finding: &str) -> bool {
    ["рядок з назвою", "частина назви", "concat! з крапкою"]
        .iter()
        .any(|p| finding.starts_with(p))
}

/// The lists the table derives (`rpc::features`): reading them is reading the table.
const TABLE_LISTS: &[&str] = &[
    "NOT_ACTIVITY",
    "SERVICE_WRITES",
    "LOGIN_SCREEN",
    "REWRITE_A_BASE",
];

fn src() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// The files the test reads, relative to `src/`.
fn dispatcher_files() -> Vec<String> {
    let mut all = Vec::new();
    files(&src(), &mut all);
    let mut out: Vec<String> = all
        .iter()
        .map(|f| {
            f.strip_prefix(src())
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|f| !f.starts_with("usecases/") || f == "usecases/mod.rs")
        .filter(|f| f != "rpc/features.rs")
        .collect();
    out.sort();
    out
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Ident(String),
    Lit(String),
    Punct(&'static str),
}

/// The code tokens of `text`: identifiers, string literals (raw strings and escapes are handled)
/// and the punctuation the rules read. Comments, characters, lifetimes and the `#[cfg(test)]`
/// module at the end are skipped (`mod tests`, also `pub(crate) mod tests`, a test module whose
/// helpers another test module uses).
fn tokens(text: &str) -> Vec<Tok> {
    let text = [
        "#[cfg(test)]\nmod tests",
        "#[cfg(test)]\npub(crate) mod tests",
        "#[cfg(test)]\npub mod tests",
    ]
    .iter()
    .filter_map(|m| text.find(m))
    .min()
    .map_or(text, |at| &text[..at]);
    let c: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let next = c.get(i + 1).copied();
        let prev_ident = i > 0 && (c[i - 1].is_alphanumeric() || c[i - 1] == '_');
        if c[i] == '/' && next == Some('/') {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
        } else if c[i] == '/' && next == Some('*') {
            i += 2;
            while i + 1 < c.len() && !(c[i] == '*' && c[i + 1] == '/') {
                i += 1;
            }
            i += 2;
        } else if c[i] == 'r' && matches!(next, Some('"' | '#')) && !prev_ident {
            let mut j = i + 1;
            let mut hashes = 0;
            while c.get(j) == Some(&'#') {
                hashes += 1;
                j += 1;
            }
            if c.get(j) != Some(&'"') {
                out.push(Tok::Ident("r".into()));
                i += 1;
                continue;
            }
            let start = j + 1;
            j = start;
            while j < c.len()
                && !(c[j] == '"' && (0..hashes).all(|h| c.get(j + 1 + h) == Some(&'#')))
            {
                j += 1;
            }
            out.push(Tok::Lit(c[start..j.min(c.len())].iter().collect()));
            i = j + 1 + hashes;
        } else if c[i] == '"' {
            let mut s = String::new();
            i += 1;
            while i < c.len() && c[i] != '"' {
                if c[i] == '\\' {
                    i += 1;
                }
                if let Some(ch) = c.get(i) {
                    s.push(*ch);
                }
                i += 1;
            }
            out.push(Tok::Lit(s));
            i += 1;
        } else if c[i] == '\'' {
            // A character ('a', '\n', '"') or a lifetime ('a).
            if c.get(i + 2) == Some(&'\'') {
                i += 3;
            } else if next == Some('\\') {
                i += 2;
                while i < c.len() && c[i] != '\'' {
                    i += 1;
                }
                i += 1;
            } else {
                i += 1;
                while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                    i += 1;
                }
            }
        } else if c[i].is_alphabetic() || c[i] == '_' {
            let start = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            out.push(Tok::Ident(c[start..i].iter().collect()));
        } else {
            let two: String = c[i..(i + 2).min(c.len())].iter().collect();
            let p = match two.as_str() {
                "==" => Some(("==", 2)),
                "!=" => Some(("!=", 2)),
                "=>" => Some(("=>", 2)),
                "::" => Some(("::", 2)),
                _ => match c[i] {
                    '!' => Some(("!", 1)),
                    '(' => Some(("(", 1)),
                    ')' => Some((")", 1)),
                    ',' => Some((",", 1)),
                    ';' => Some((";", 1)),
                    '{' => Some(("{", 1)),
                    '}' => Some(("}", 1)),
                    _ => None,
                },
            };
            match p {
                Some((p, n)) => {
                    out.push(Tok::Punct(p));
                    i += n;
                }
                None => i += 1,
            }
        }
    }
    out
}

/// Whether `text` names `method`: the name itself, not a part of a longer name.
fn names(text: &str, method: &str) -> bool {
    let part =
        |ch: Option<char>| ch.is_some_and(|ch| ch.is_alphanumeric() || ch == '.' || ch == '_');
    text.match_indices(method).any(|(at, _)| {
        !part(text[..at].chars().next_back()) && !part(text[at + method.len()..].chars().next())
    })
}

fn is_upper(s: &str) -> bool {
    s.len() > 1
        && s.chars().any(|c| c.is_ascii_uppercase())
        && s.chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// What of the rules 1–4 of the module the tokens break, with the registered `methods` and their
/// namespaces.
fn findings(t: &[Tok], methods: &[String], spaces: &BTreeSet<String>) -> Vec<String> {
    let mut out = Vec::new();
    let ident = |k: usize| match t.get(k) {
        Some(Tok::Ident(s)) => s.as_str(),
        _ => "",
    };
    for (i, tok) in t.iter().enumerate() {
        match tok {
            // 1. a name, or a namespace with a dot
            Tok::Lit(l) => {
                for m in methods.iter().filter(|m| names(l, m)) {
                    out.push(format!("рядок з назвою «{m}»: «{l}»"));
                }
                if let Some(space) = l.strip_suffix('.')
                    && spaces.contains(space)
                {
                    out.push(format!("частина назви «{l}»"));
                }
            }
            // 2. a name glued from parts
            Tok::Ident(s) if s == "concat" && t.get(i + 1) == Some(&Tok::Punct("!")) => {
                let mut depth = 0;
                for x in &t[i + 2..] {
                    match x {
                        Tok::Punct("(") => depth += 1,
                        Tok::Punct(")") => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        Tok::Lit(l) if l.contains('.') => {
                            out.push(format!("concat! з крапкою: «{l}»"));
                        }
                        _ => {}
                    }
                }
            }
            // 4. A separate list of names.
            Tok::Ident(s)
                if is_upper(s)
                    && ident(i + 1) == "contains"
                    && !TABLE_LISTS.contains(&s.as_str())
                    && (i + 2..i + 8).any(|k| matches!(ident(k), "method" | "name")) =>
            {
                out.push(format!("{s}.contains(…) за назвою методу"));
            }
            // 3. a comparison of a method with a constant
            Tok::Punct(op @ ("==" | "!=")) => {
                let left = (i.saturating_sub(4)..i).any(|k| matches!(ident(k), "method" | "name"));
                let right = (i + 1..i + 5).any(|k| matches!(ident(k), "method" | "name"));
                let constant = |k: usize| match t.get(k) {
                    Some(Tok::Lit(_)) => true,
                    Some(Tok::Ident(s)) => is_upper(s) || s == "crate" || s == "concat",
                    _ => false,
                };
                let before = i.checked_sub(1).is_some_and(constant);
                let subject = |k: usize| match t.get(k) {
                    Some(Tok::Lit(l)) => l.clone(),
                    Some(Tok::Ident(s)) => s.clone(),
                    _ => String::new(),
                };
                if left && constant(i + 1) {
                    out.push(format!(
                        "порівняння назви методу {op} зі сталою «{}»",
                        subject(i + 1)
                    ));
                } else if right && before {
                    out.push(format!(
                        "порівняння назви методу {op} зі сталою «{}»",
                        subject(i - 1)
                    ));
                }
            }
            _ => {}
        }
    }
    out
}

#[test]
fn the_dispatcher_of_the_server_names_no_method_outside_the_table() {
    let app = crate::build_app(None).unwrap();
    let mut methods: Vec<String> = app.rpc_methods().map(|m| m.name().to_string()).collect();
    methods.extend(server::usecases::methods().map(|m| m.name().to_string()));
    assert!(methods.len() > 300, "{}", methods.len());
    let spaces: BTreeSet<String> = methods
        .iter()
        .filter_map(|m| m.split_once('.').map(|(s, _)| s.to_string()))
        .collect();
    let read = dispatcher_files();
    for must in [
        "rpc.rs",
        "lib.rs",
        "access.rs",
        "ctx.rs",
        "usecases/mod.rs",
        "auth.rs",
        "auth_agents.rs",
        "body.rs",
        "channels.rs",
    ] {
        assert!(read.iter().any(|f| f == must), "{must} is read: {read:?}");
    }
    let mut found = Vec::new();
    for file in &read {
        let text = std::fs::read_to_string(src().join(file)).unwrap();
        found.extend(unallowed(file, &text, &methods, &spaces));
    }
    assert!(found.is_empty(), "{found:#?}");
}

/// For the file `file` of `src/` with the contents `text`: the findings its [`DATA`] row does not
/// allow, and the allowed findings it no longer has (the list shrinks along with the file).
fn unallowed(file: &str, text: &str, methods: &[String], spaces: &BTreeSet<String>) -> Vec<String> {
    let of_file = findings(&tokens(text), methods, spaces);
    let allowed: &[&str] = DATA
        .iter()
        .find(|(d, _, _)| *d == file)
        .map_or(&[], |(_, _, a)| a);
    let literals = allowed.contains(&LITERALS);
    let mut found = Vec::new();
    for f in &of_file {
        if !allowed.contains(&f.as_str()) && !(literals && of_literals(f)) {
            found.push(format!("{file}: {f}"));
        }
    }
    for a in allowed.iter().filter(|a| **a != LITERALS) {
        if !of_file.iter().any(|f| f == a) {
            found.push(format!("{file}: дозволене «{a}» більше не знайдено"));
        }
    }
    found
}

/// A name-based branch hidden in a data file and called from the dispatcher is found: the probe in
/// `logging.rs`, and a comparison in a file whose literals are allowed.
#[test]
fn a_branch_in_a_file_of_data_is_found() {
    let methods: Vec<String> = ["user.disable", "doc.post"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let spaces: BTreeSet<String> = ["user", "doc"].iter().map(|s| s.to_string()).collect();
    let probe = "pub fn probe_special(method: &str) -> bool { method == \"user.disable\" }\n";
    for file in ["logging.rs", "api.rs", "templates.rs"] {
        let text = std::fs::read_to_string(src().join(file)).unwrap();
        let clean = unallowed(file, &text, &methods, &spaces)
            .into_iter()
            .filter(|f| !f.contains("більше не знайдено"))
            .count();
        let probed = unallowed(file, &format!("{probe}{text}"), &methods, &spaces)
            .into_iter()
            .filter(|f| !f.contains("більше не знайдено"))
            .count();
        assert!(probed > clean, "{file}: the probe is not found");
    }
}

/// Probes of the reader itself. Found: a constant from another module, a name assembled by
/// `concat!`, a separate list, a `match` arm. Not found: a comment, a test, the table's lists and
/// an HTTP method.
#[test]
fn the_reader_of_the_dispatcher_finds_a_name_in_every_form() {
    let methods: Vec<String> = [
        "system.reset",
        "user.disable",
        "presence.set",
        "changes.since",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let spaces: BTreeSet<String> = ["system", "user", "presence", "changes"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let found = |code: &str| findings(&tokens(code), &methods, &spaces);
    for code in [
        r#"fn f(m: &str) -> bool { m == "system.reset" }"#,
        r##"let x = r#"changes.since"#;"##,
        r#"if method == crate::auth::PROBE_METHOD { return false; }"#,
        r#"if method == concat!("presence", ".", "set") {}"#,
        r#"if m.name() != OTHER { }"#,
        r#"const P: &str = "user.";"#,
        r#"if MINE.contains(&method) {}"#,
        r#"match method { "user.disable" => 1, _ => 0 }"#,
    ] {
        assert!(!found(code).is_empty(), "not found: {code}");
    }
    for code in [
        "// \"system.reset\"\nfn f() {}",
        "fn f() {}\n#[cfg(test)]\nmod tests { const X: &str = \"user.disable\"; }",
        r#"if NOT_ACTIVITY.contains(&method) {}"#,
        r#"if method != Method::GET && method != Method::HEAD {}"#,
        r#"let x = "system.resetx"; let y = "a.b"; let z = v.method == m.name();"#,
        r#"let s = concat!("oblik-ledgerd/", env!("CARGO_PKG_VERSION"));"#,
    ] {
        assert!(found(code).is_empty(), "found in {code}: {:?}", found(code));
    }
}

/// The files where a name is data say why, and exist (a file renamed would leave its row).
#[test]
fn the_files_of_data_are_named_with_a_reason() {
    for (file, why, _) in DATA {
        assert!(src().join(file).is_file(), "{file}");
        assert!(!why.is_empty(), "{file}");
    }
}
