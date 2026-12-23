//! The engine dispatcher names no method: what a call does is its plan, built from the method's
//! description (`Runs`, the effect, the policies), never a branch on its name. The test reads the
//! dispatcher files (the files of the steps in `platform/api/rpc/`, listed from the directory, but
//! not the use cases; the method call from code; and the access key) and rejects every way of
//! naming a method there:
//!
//! * a string literal that is a well-formed method name, also with format holes (`"system.{x}"`);
//! * a use case's name constant (`::NAME`), `concat!` and `stringify!`;
//! * a comparison with a method name (`.name() ==`, `!=`).
//!
//! Each allowed place is listed below with its reason.

use std::path::Path;

/// The dispatcher files, relative to `src/platform/api`.
fn dispatcher_files() -> Vec<String> {
    let api = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/platform/api");
    let mut files: Vec<String> = std::fs::read_dir(api.join("rpc"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "rs"))
        .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        // This file names the methods it looks for.
        .filter(|n| n != "no_method_names.rs")
        .map(|n| format!("rpc/{n}"))
        .collect();
    files.sort();
    files.push("call.rs".to_string());
    files.push("access/key.rs".to_string());
    files
}

/// The string literals of Rust code (comments and characters left out), raw strings included, and
/// the code itself without comments, each literal as `""` and each character as `' '`.
fn scan(text: &str) -> (Vec<String>, String) {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut code = String::new();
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
        } else if c == 'r'
            && (next == Some('"') || next == Some('#'))
            && !chars
                .get(i.wrapping_sub(1))
                .is_some_and(|p| p.is_alphanumeric() || *p == '_')
        {
            let mut j = i + 1;
            let mut hashes = 0;
            while chars.get(j) == Some(&'#') {
                hashes += 1;
                j += 1;
            }
            if chars.get(j) != Some(&'"') {
                code.push(c);
                i += 1;
                continue;
            }
            j += 1;
            let start = j;
            while j < chars.len()
                && !(chars[j] == '"' && (0..hashes).all(|h| chars.get(j + 1 + h) == Some(&'#')))
            {
                j += 1;
            }
            out.push(chars[start..j.min(chars.len())].iter().collect());
            code.push_str("\"\"");
            i = j + 1 + hashes;
        } else if c == '"' {
            i += 1;
            let mut s = String::new();
            while i < chars.len() && chars[i] != '"' {
                if chars[i] == '\\' {
                    i += 1;
                }
                if let Some(ch) = chars.get(i) {
                    s.push(*ch);
                }
                i += 1;
            }
            out.push(s);
            code.push_str("\"\"");
            i += 1;
        } else if c == '\'' {
            // A character ('a', '"', '\n') or a lifetime ('a).
            if chars.get(i + 2) == Some(&'\'') {
                code.push_str("' '");
                i += 3;
            } else if next == Some('\\') {
                i += 2;
                while i < chars.len() && chars[i] != '\'' {
                    i += 1;
                }
                code.push_str("' '");
                i += 1;
            } else {
                code.push(c);
                i += 1;
            }
        } else {
            code.push(c);
            i += 1;
        }
    }
    (out, code)
}

/// The literals of Rust code ([`scan`]).
fn literals(text: &str) -> Vec<String> {
    scan(text).0
}

/// A literal with the holes of a format (`{…}`) filled.
fn filled(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    for c in s.chars() {
        match c {
            '{' => {
                if depth == 0 {
                    out.push('x');
                }
                depth += 1;
            }
            '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// Every way `text` names a method: `"name"` literals and the other forms in the module docs.
fn names(text: &str) -> Vec<String> {
    let (literals, code) = scan(text);
    let mut out: Vec<String> = literals
        .iter()
        // A name begins with its namespace: `"{path}.{k}"` (a path of a field) is none.
        .filter(|s| s.starts_with(|c: char| c.is_ascii_lowercase()))
        .filter(|s| rpc_kit::name_problem(&filled(s)).is_none())
        .map(|s| format!("\"{s}\""))
        .collect();
    for line in code.lines() {
        for form in ["::NAME", "concat!", "stringify!"] {
            for _ in line.matches(form) {
                out.push(form.to_string());
            }
        }
        if line.contains("name()") && (line.contains("==") || line.contains("!=")) {
            out.push("name() ==".to_string());
        }
    }
    out
}

/// A file's code without its test module.
fn product_code(text: &str) -> &str {
    text.split_once("#[cfg(test)]\nmod tests")
        .map_or(text, |(code, _)| code)
}

/// The names in the dispatcher that are not a branch by the name of a method: `(file, what, why)`.
const ALLOWED: &[(&str, &str, &str)] = &[
    (
        "rpc/mod.rs",
        "\"notify.changed\"",
        "the notification the server sends after a commit (`change_notification`), not a method it dispatches",
    ),
    // A dry run (`dryRun`) response shows the entries and movements of every document the call
    // would save, the same for every method, read by a core method. This is a call of a known core
    // method (by its type), not a dispatcher decision based on the name of the method it runs: no
    // plan or description changes with it.
    (
        "rpc/run.rs",
        "::NAME",
        "`DocMovementsGet::NAME`: is the method there",
    ),
    (
        "rpc/run.rs",
        "::NAME",
        "`DocMovementsGet::NAME`: its call from code",
    ),
];

#[test]
fn the_dispatcher_names_no_method() {
    let api = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/platform/api");
    let mut named = Vec::new();
    for file in dispatcher_files() {
        let text = std::fs::read_to_string(api.join(&file)).unwrap();
        for name in names(product_code(&text)) {
            named.push(format!("{file}: {name}"));
        }
    }
    let mut allowed: Vec<String> = ALLOWED
        .iter()
        .map(|(file, what, _)| format!("{file}: {what}"))
        .collect();
    named.sort();
    allowed.sort();
    assert_eq!(
        named, allowed,
        "the dispatcher names methods — make it a declaration of the method (its plan), or name the place here with its reason"
    );
}

/// The reader sees the code's literals, raw ones too, and nothing from comments or character
/// literals; it also sees every other form of naming a method.
#[test]
fn the_reader_sees_every_form_of_a_name() {
    let text = "// \"in.comment\"\n/* \"in.block\" */ let a = \"system.reset\"; let c = '\"';\n\
                let r = r#\"doc.movements.get\"#; let e = \"a \\\"q\\\" b\"; fn f<'a>(x: &'a str) {}\n\
                let k = rpc_method(\"x.y\");";
    assert_eq!(
        literals(text),
        vec!["system.reset", "doc.movements.get", "a \"q\" b", "x.y"]
    );
    assert_eq!(
        names(text),
        vec!["\"system.reset\"", "\"doc.movements.get\"", "\"x.y\""]
    );
    let forms = "const X: &str = \"system.reset\";\n\
                 if n == <SystemReset as Command>::NAME {}\n\
                 let a = concat!(\"system\", \".reset\");\n\
                 let b = format!(\"system.{x}\");\n\
                 let c = stringify!(system.reset);\n\
                 if m.name() == other {}\n\
                 let d = format!(\"метод «{}»\", m.name());\n\
                 let p = format!(\"{path}.{k}\");";
    assert_eq!(
        names(forms),
        vec![
            "\"system.reset\"",
            "\"system.{x}\"",
            "::NAME",
            "concat!",
            "stringify!",
            "name() =="
        ]
    );
    assert!(dispatcher_files().contains(&"rpc/mod.rs".to_string()));
    assert!(dispatcher_files().contains(&"rpc/run.rs".to_string()));
    assert!(dispatcher_files().contains(&"rpc/plan.rs".to_string()));
}
