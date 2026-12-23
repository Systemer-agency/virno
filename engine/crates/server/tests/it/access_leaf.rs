//! The key of a server method call is made only in `src/access.rs`, a leaf module outside
//! `usecases`. Rust privacy covers a module and its descendants, so the key module has no child (a
//! child could make a key), is not under `usecases` (its 31 use cases would be its descendants) and
//! is the only file that builds a key.

use std::path::{Path, PathBuf};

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

/// A line with `Key {` that is not a part of another name (`SigningKey {`) or the declaration.
fn builds_a_key(line: &str) -> bool {
    line.match_indices("Key {").any(|(at, _)| {
        let before = line[..at].chars().next_back();
        !before.is_some_and(|c| c.is_alphanumeric() || c == '_') && !line[..at].ends_with("struct ")
    })
}

/// Returns the tokens of Rust code: identifiers and `::`, `{`, `,`, `}`, `;`, `*` (comments,
/// strings and characters left out), enough to read paths with their imports and aliases.
fn tokens(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && next == Some('*') {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i += 2;
        } else if c == 'r' && (next == Some('"') || next == Some('#')) {
            // A raw string: r"…", r#"…"#
            let mut j = i + 1;
            let mut hashes = 0;
            while chars.get(j) == Some(&'#') {
                hashes += 1;
                j += 1;
            }
            if chars.get(j) != Some(&'"') {
                out.push("r".to_string());
                i += 1;
                continue;
            }
            j += 1;
            'raw: while j < chars.len() {
                if chars[j] == '"' && (0..hashes).all(|h| chars.get(j + 1 + h) == Some(&'#')) {
                    j += 1 + hashes;
                    break 'raw;
                }
                j += 1;
            }
            i = j;
        } else if c == '"' {
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                i += if chars[i] == '\\' { 2 } else { 1 };
            }
            i += 1;
        } else if c == '\'' {
            // A character ('a', '\n') or a lifetime ('a).
            if chars.get(i + 2) == Some(&'\'') {
                i += 3;
            } else if next == Some('\\') {
                i += 2;
                while i < chars.len() && chars[i] != '\'' {
                    i += 1;
                }
                i += 1;
            } else {
                i += 1;
                while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
            }
        } else if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            out.push(chars[start..i].iter().collect());
        } else if c == ':' && next == Some(':') {
            out.push("::".to_string());
            i += 2;
        } else {
            if matches!(c, '{' | '}' | ',' | ';' | '*') {
                out.push(c.to_string());
            }
            i += 1;
        }
    }
    out
}

/// What a file says about the access module of the server: every path `crate::access…` and, in an
/// import of the crate, every `access` in a group (`crate::{access, …}`), with the item after it;
/// and every `from_key`.
fn access_paths(tokens: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut crate_group = false;
    for (i, t) in tokens.iter().enumerate() {
        let at = |k: usize| tokens.get(k).map_or("", String::as_str);
        match t.as_str() {
            ";" => crate_group = false,
            "crate" if at(i + 1) == "::" && at(i + 2) == "{" => crate_group = true,
            "access" if at(i.wrapping_sub(1)) == "::" && at(i.wrapping_sub(2)) == "crate" => {
                out.push(format!(
                    "crate::access::{}",
                    if at(i + 1) == "::" { at(i + 2) } else { "" }
                ));
            }
            "access" if crate_group && matches!(at(i.wrapping_sub(1)), "{" | ",") => {
                out.push("crate::{access}".to_string());
            }
            "from_key" => out.push("from_key".to_string()),
            _ => {}
        }
    }
    out
}

/// Only the dispatcher (its two checks, the verdict of the session) and the description of the
/// server as a service (the types of the key) name the access module of the server. Names are read
/// as paths, so an import alias counts as a separate place. The checks are `pub(crate)` and take no
/// verdict from outside (`SessionVerdict` has a private field), so a use case of the server cannot
/// make a key; this list is the second lock.
#[test]
fn the_access_of_the_server_is_named_in_pinned_places() {
    let mut all = Vec::new();
    files(&src(), &mut all);
    all.sort();
    let found: Vec<(String, Vec<String>)> = all
        .iter()
        .filter(|f| !f.ends_with("access.rs"))
        .filter_map(|f| {
            let names = access_paths(&tokens(&std::fs::read_to_string(f).unwrap()));
            (!names.is_empty()).then(|| {
                (
                    f.strip_prefix(src())
                        .unwrap()
                        .to_string_lossy()
                        .into_owned(),
                    names,
                )
            })
        })
        .collect();
    let want: Vec<(String, Vec<String>)> = [
        (
            "rpc.rs",
            vec![
                "crate::access::session_access",
                "crate::access::SessionVerdict",
                "crate::access::check",
                "crate::access::check",
                "from_key",
            ],
        ),
        ("usecases/mod.rs", vec!["crate::access::{"]),
    ]
    .into_iter()
    .map(|(f, v)| (f.to_string(), v.into_iter().map(str::to_string).collect()))
    .collect();
    assert_eq!(found, want, "{found:#?}");
}

#[test]
fn the_key_of_the_server_is_made_in_a_leaf_module_outside_the_use_cases() {
    let access = std::fs::read_to_string(src().join("access.rs")).unwrap();
    // No child module: neither `mod x;` nor `mod x { … }` (the tests of the module included).
    assert!(
        !access
            .lines()
            .any(|l| l.trim_start().starts_with("mod ") || l.contains(" mod ")),
        "src/access.rs declares a module"
    );
    // A module at the root of the crate, not in `usecases`.
    let lib = std::fs::read_to_string(src().join("lib.rs")).unwrap();
    assert!(lib.lines().any(|l| l.trim() == "pub mod access;"));
    assert!(!src().join("usecases/access.rs").exists());
    // Only one file builds a key.
    let mut all = Vec::new();
    files(&src(), &mut all);
    let builders: Vec<String> = all
        .iter()
        .filter(|f| {
            std::fs::read_to_string(f)
                .unwrap()
                .lines()
                .filter(|l| !l.trim_start().starts_with("//"))
                .any(builds_a_key)
        })
        .map(|f| {
            f.strip_prefix(src())
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(builders, vec!["access.rs".to_string()]);
}

/// The text of a file without its `#[cfg(test)]` module at the end.
fn production(text: &str) -> &str {
    text.find("#[cfg(test)]\nmod tests")
        .map_or(text, |at| &text[..at])
}

/// The context of a server call is a leaf module outside `usecases`, so its private fields (the
/// session of the caller and the password of the server administrator) are private to every use
/// case: privacy covers a module and its descendants, and the use cases are descendants of
/// `usecases`. The run of a use case is private there too, so no use case can run another past its
/// access, and only the dispatcher builds and admits the context.
#[test]
fn the_context_of_a_call_is_a_leaf_module_outside_the_use_cases() {
    let ctx = std::fs::read_to_string(src().join("ctx.rs")).unwrap();
    // There is no child module (the module's tests included), so nothing else can see its private
    // fields.
    assert!(
        !ctx.lines()
            .any(|l| l.trim_start().starts_with("mod ") || l.contains(" mod ")),
        "src/ctx.rs declares a module"
    );
    // A module at the root of the crate, so not an ancestor of `usecases`.
    let lib = std::fs::read_to_string(src().join("lib.rs")).unwrap();
    assert!(lib.lines().any(|l| l.trim() == "pub mod ctx;"));
    assert!(!src().join("ctx").exists() && !src().join("usecases/ctx.rs").exists());
    // The context is declared exactly once, and its two dispatcher fields are private.
    let mut all = Vec::new();
    files(&src(), &mut all);
    let declared: Vec<String> = all
        .iter()
        .filter(|f| {
            let t = tokens(&std::fs::read_to_string(f).unwrap());
            t.windows(2).any(|w| w[0] == "struct" && w[1] == "Ctx")
        })
        .map(|f| {
            f.strip_prefix(src())
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(declared, vec!["ctx.rs".to_string()]);
    let body = &ctx[ctx.find("pub struct Ctx<'a> {").unwrap()..];
    let body = &body[..body.find("\n}").unwrap()];
    // What the access and privileges of the server rest on: the application (its roles), the
    // services (the profile), the caller («this computer»), the session, the password of the server
    // administrator and whether the call is the user's own action (the right of a delegated token
    // to write: the dispatcher sets it).
    for field in [
        "app:",
        "services:",
        "caller:",
        "who:",
        "server_admin:",
        "activity:",
    ] {
        let line = body
            .lines()
            .map(str::trim_start)
            .filter(|l| !l.starts_with("//"))
            .find(|l| l.split_whitespace().any(|w| w == field))
            .unwrap_or_else(|| panic!("no field {field}"));
        assert!(line.starts_with(field), "the field is not private: {line}");
    }
    // The runner and the builder of the context: private, or taking what only the dispatcher has.
    let code = production(&ctx);
    assert!(
        code.contains("\nfn run<U: ServerUseCase>("),
        "the runner is private"
    );
    let flat = code.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(flat.contains("pub(crate) fn for_dispatch( d: &Dispatch<'a>,"));
    assert!(code.contains("pub(crate) fn admit_proof(&mut self, granted: &Granted<'_>)"));
    // The dispatcher of a request is made only in `rpc.rs` (its field `sealed` is private).
    let rpc = std::fs::read_to_string(src().join("rpc.rs")).unwrap();
    assert!(
        rpc.contains("    _sealed: (),\n}"),
        "Dispatch has a private field"
    );
    // Who names the builder and the admission of the context: the dispatcher alone.
    let named: Vec<(String, usize)> = all
        .iter()
        .filter(|f| !f.ends_with("ctx.rs"))
        .filter_map(|f| {
            let t = tokens(production(&std::fs::read_to_string(f).unwrap()));
            let n = t
                .iter()
                .filter(|x| *x == "for_dispatch" || *x == "admit_proof")
                .count();
            (n > 0).then(|| {
                (
                    f.strip_prefix(src())
                        .unwrap()
                        .to_string_lossy()
                        .into_owned(),
                    n,
                )
            })
        })
        .collect();
    assert_eq!(named, vec![("rpc.rs".to_string(), 2)]);
}

/// No use case of the server calls the `execute` of another one (the runner is private, so the
/// trait method is the only remaining way past the access check). In `usecases/` the word `execute`
/// appears only in a declaration (`fn execute`) or in a SQLite statement (`conn.execute`,
/// `tx.execute`). A test rather than a type guarantees this, because the trait method is public, as
/// the engine's `Command::execute` is.
#[test]
fn no_use_case_of_the_server_calls_another() {
    let mut all = Vec::new();
    files(&src().join("usecases"), &mut all);
    let mut calls = Vec::new();
    for f in &all {
        let text = std::fs::read_to_string(f).unwrap();
        let t = tokens(&text);
        for (i, x) in t.iter().enumerate() {
            if x != "execute" {
                continue;
            }
            let before = t.get(i.wrapping_sub(1)).map_or("", String::as_str);
            // `tokens` drops the dot: the word before a method is its receiver
            if before == "fn" || matches!(before, "conn" | "tx") {
                continue;
            }
            calls.push(format!(
                "{} (after `{before}`)",
                f.strip_prefix(src()).unwrap().display()
            ));
        }
    }
    assert!(calls.is_empty(), "{calls:#?}");
}
