//! Pinned lists, read from the engine sources, of the places that make a call key and of the write
//! contexts that may not call a method. A new place is an access decision, so it fails here until
//! it is listed with its reason.

use std::path::{Path, PathBuf};

/// Every `.rs` file under `dir`.
fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs")
            && !path.ends_with("access/key_sites.rs")
        {
            // This file names the patterns it looks for.
            out.push(path);
        }
    }
}

/// The code of a file, with comment lines left out.
fn code(path: &Path) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `(file relative to src, count)` for the occurrences of `pattern` whose statement (up to the next
/// `;`) has none of `marks`, in file order.
fn sites(pattern: &str, marks: &[&str]) -> Vec<(String, usize)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&root, &mut files);
    files.sort();
    let mut out = Vec::new();
    for file in files {
        let text = code(&file);
        let count = text
            .match_indices(pattern)
            .filter(|(at, _)| {
                let rest = &text[*at..];
                let statement = &rest[..rest.find(';').unwrap_or(rest.len())];
                !marks.iter().any(|m| statement.contains(m))
            })
            .count();
        if count > 0 {
            let name = file
                .strip_prefix(&root)
                .unwrap_or(&file)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((name, count));
        }
    }
    out
}

fn pinned(list: &[(&str, usize, &str)]) -> Vec<(String, usize)> {
    list.iter()
        .map(|(f, n, _)| ((*f).to_string(), *n))
        .collect()
}

/// Tokens of Rust code: identifiers and `::`, `{`, `,`, `}`, `;`, `*`, `.`, `(` (comments, strings
/// and characters left out), enough to read paths, including imports and aliases, and method calls.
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
            if matches!(c, '{' | '}' | ',' | ';' | '*' | '.' | '(') {
                out.push(c.to_string());
            }
            i += 1;
        }
    }
    out
}

/// The items of the key module.
const KEY_ITEMS: &[&str] = &[
    "check_static",
    "checked",
    "nested",
    "within",
    "root",
    "test_root",
    "Static",
    "Key",
    "Within",
    "Outer",
    "Root",
    "*",
];

/// How a file refers to the key module (other modules are also named `key`, such as the stock key):
/// every path `access::key…` with what follows it (an item, `as`, a group), every
/// `key::<item of the module>`, and in an import every `key` in an `access` group
/// (`access::{key, …}`), in order.
fn key_paths(tokens: &[String]) -> Vec<String> {
    let at = |k: Option<usize>| k.and_then(|k| tokens.get(k)).map_or("", String::as_str);
    let mut out = Vec::new();
    let mut in_use = false;
    let mut access_group = false;
    for (i, t) in tokens.iter().enumerate() {
        let before = |n: usize| at(i.checked_sub(n));
        let after = |n: usize| at(i.checked_add(n));
        match t.as_str() {
            "use" => in_use = true,
            ";" => {
                in_use = false;
                access_group = false;
            }
            "access" if in_use && after(1) == "::" && after(2) == "{" => access_group = true,
            // An alias of the parent module: `access as acc`, `{self as z}` in an `access` group,
            // `key as k` (the key module under another name).
            "access" if after(1) == "as" => out.push(format!("access as {}", after(2))),
            "self" if access_group && after(1) == "as" => {
                out.push("access::{self as}".to_string());
            }
            // A glob of a module named `access` brings its `key` in under no path (Т1).
            "access" if after(1) == "::" && after(2) == "*" => out.push("access::*".to_string()),
            "}" => access_group = false,
            // The module of the key named from inside its parent (`self::key`, `use key …`).
            "key" if before(1) == "::" && before(2) == "self" => out.push("self::key".to_string()),
            "key" if before(1) == "use" => out.push("use key".to_string()),
            "key" if before(1) == "::" && before(2) == "access" => {
                out.push(match (after(1), after(2)) {
                    ("::", item) => format!("access::key::{item}"),
                    ("as", alias) => format!("access::key as {alias}"),
                    _ => "access::key".to_string(),
                });
            }
            "key" if access_group && matches!(before(1), "{" | ",") => {
                out.push("access::{key}".to_string());
            }
            "key" if after(1) == "as" => out.push(format!("key as {}", after(2))),
            "key" if after(1) == "::" && KEY_ITEMS.contains(&after(2)) => {
                out.push(format!("key::{}", after(2)));
            }
            _ => {}
        }
    }
    out
}

/// Where a file names `from_key`, the proof constructor, found by its own name whatever the type is
/// called there (an alias of `Granted` does not get around it, because an associated function is
/// not imported under another name). Other functions with that name count as places too.
fn proof_paths(tokens: &[String]) -> Vec<String> {
    tokens
        .iter()
        .filter(|t| t.as_str() == "from_key")
        .cloned()
        .collect()
}

/// Where a file puts the mark of a checked call into a context or reads it (`.within(…)`,
/// `.mark(…)`, the field `.within`): every such place is a deliberate decision, because the mark
/// lets a nested call go without a new check. The setters and the getter themselves (`fn within`,
/// `fn mark`) are not calls.
fn mark_sites(tokens: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for (i, t) in tokens.iter().enumerate() {
        let before = i.checked_sub(1).map(|j| tokens[j].as_str());
        let after = tokens.get(i + 1).map(String::as_str);
        if before == Some(".") && matches!(t.as_str(), "within" | "mark") {
            let call = if after == Some("(") { "()" } else { "" };
            out.push(format!(".{t}{call}"));
        }
    }
    out
}

/// `(file relative to src, what it names)` of every file that names something of `pick`.
fn named(pick: impl Fn(&[String]) -> Vec<String>) -> Vec<(String, Vec<String>)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&root, &mut files);
    files.sort();
    let mut out = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let found = pick(&tokens(&text));
        if !found.is_empty() {
            let name = file
                .strip_prefix(&root)
                .unwrap_or(&file)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((name, found));
        }
    }
    out
}

fn expected(list: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
    list.iter()
        .map(|(f, names)| {
            (
                (*f).to_string(),
                names.iter().map(|n| (*n).to_string()).collect(),
            )
        })
        .collect()
}

/// Every `from_key` in the engine ([`proof_paths`]): the proof in the two places that make a key,
/// and names that are not the proof (a variable of a report, the random seed of the demo data,
/// `DemoRng::from_key`).
const PROOFS: &[(&str, &[&str])] = &[
    // A variable: the key of a line a total is carried from.
    ("accounting/reports/ledger.rs", &["from_key", "from_key"]),
    // `WriteCtx::call_method`: the proof of the named key of the context
    ("platform/api/call.rs", &["from_key"]),
    // `admit::object` of `App::call_as`: the proof of the key after the object part of the access
    ("platform/api/rpc/admit.rs", &["from_key"]),
    // The test of the mark in a context of another actor (`#[cfg(test)]`).
    ("platform/api/rpc/mod.rs", &["from_key"]),
    // `DemoRng::from_key`: the seed of the demo data
    ("platform/demo/generators/addresses.rs", &["from_key"]),
    ("platform/demo/generators/companies.rs", &["from_key"]),
    ("platform/demo/generators/people.rs", &["from_key"]),
    ("platform/demo/mod.rs", &["from_key"]),
    (
        "platform/demo/rng.rs",
        &[
            "from_key", "from_key", "from_key", "from_key", "from_key", "from_key", "from_key",
            "from_key",
        ],
    ),
];

/// Every place that puts the mark of a checked call into a context or reads it ([`mark_sites`]),
/// with the other names `.mark` (the savepoint marks of the integrity and the ledger, the flag
/// `mark` of the params of «позначити на вилучення»). The mark of a checked call carries its actor
/// (`key::Outer`), and `key::nested` rejects a mark put into a context of another actor; a new
/// place is still a deliberate decision.
const MARKS: &[(&str, &[&str])] = &[
    // `TestApp::read`, `TestApp::try_write`: the mark of the tests
    ("accounting/testing.rs", &[".within()", ".within()"]),
    // `key::nested`: the mark of the context it makes the key for
    ("platform/api/access/key.rs", &[".mark()"]),
    // The test of the mark in a context of another actor (`#[cfg(test)]`): its own actor and
    // «Система».
    ("platform/api/rpc/mod.rs", &[".within()", ".within()"]),
    // `run::handler` of `App::call_as`: the context of the checked call gets its mark
    ("platform/api/rpc/run.rs", &[".within()"]),
    // The flag `mark` of the params (not the mark of a call).
    (
        "platform/api/rpc/usecases/attachment/mark_deleted.rs",
        &[".mark"],
    ),
    (
        "platform/api/rpc/usecases/catalog/mark_deleted.rs",
        &[".mark"],
    ),
    ("platform/api/rpc/usecases/doc/mark_deleted.rs", &[".mark"]),
    (
        "platform/api/rpc/usecases/report/variant_mark_deleted.rs",
        &[".mark"],
    ),
    // The field with its setters and getter (`with_explain` keeps it, `call_read` carries the mark
    // of its read context into the write context of the same actor); `integrity.mark()`: the
    // integrity savepoint mark (one: `open_scope` of a savepoint and a dry run).
    (
        "platform/ctx.rs",
        &[
            ".within", ".within", ".within", ".within", ".within", ".within", ".mark()",
        ],
    ),
    // `ledger.mark()`: the ledger savepoint mark; `App::write_as_module`: the mark of the
    // composition root
    ("platform/integrity/commit.rs", &[".mark()", ".within()"]),
];

/// The key module ([`super::key`]) is named only in these places, each with what it names. The
/// names are read as paths, so an import alias or a glob is a separate place and fails here. Key
/// constructors are visible only to `platform::api`, and the root marks only to the root
/// (`&mut App`) and the tests; this list is the second lock: the dispatcher makes the key after the
/// object part of the access check (`key::checked`), a method call from code takes the named key of
/// its context (`key::nested`), the composition root its mark (`key::root`), and tests theirs
/// (`key::test_root`).
#[test]
fn the_keys_and_the_marks_are_made_in_pinned_places() {
    let places: &[(&str, &[&str])] = &[
        // `engine::access` re-exports `platform::access` (the catalog of permissions and the
        // views), a module without a `key`; the module of the key is `platform::api::access`
        ("access.rs", &["access::*"]),
        // `key` of the stock (`accounting::stock::key::StockKey`), another module of that name
        ("accounting/stock/mod.rs", &["use key"]),
        // `TestApp::read`, `TestApp::try_write`: the code of the tests (test features only)
        (
            "accounting/testing.rs",
            &["access::key::test_root", "access::key::test_root"],
        ),
        // `WriteCtx::call_method`, `call_handler`, `dry_call_method`: the key of the context
        ("platform/api/call.rs", &["access::key", "key::nested"]),
        // `admit::object`: the key after the object part, from the proof of the static part
        (
            "platform/api/rpc/admit.rs",
            &["access::key::{", "key::checked"],
        ),
        // `App::call_as`: the static part of the access; the object part before the rejection of an
        // agent token; then its tests (`#[cfg(test)]`): the rejection of a reset by an agent (×3
        // `check_static`) and the mark in the context of another actor (`check_static`, `checked`,
        // `within`, `nested` ×2)
        (
            "platform/api/rpc/mod.rs",
            &[
                "access::key::{",
                "key::check_static",
                "key::checked",
                "key::check_static",
                "key::check_static",
                "key::check_static",
                "key::check_static",
                "key::checked",
                "key::within",
                "key::nested",
                "key::nested",
            ],
        ),
        // `system.reset`: the proof of the static part is its whole access
        ("platform/api/rpc/reset.rs", &["access::key::Static"]),
        // `run::handler`: the mark of the checked call with its actor
        ("platform/api/rpc/run.rs", &["access::key", "key::within"]),
        // `Host::Key` of the engine
        ("platform/api/usecase/method.rs", &["access::key::Key"]),
        // The mark in a context: the field, its setters, its getter.
        (
            "platform/ctx.rs",
            &[
                "access::key::Within",
                "access::key::Within",
                "access::key::Within",
                "access::key::Within",
            ],
        ),
        // `App::write_as_module`: the root of the composition with `&mut App`
        ("platform/integrity/commit.rs", &["access::key::root"]),
        // `key` of search keys (`typed::key::{Key, KeyCond, KeyFilter}`), another module with that
        // name
        ("platform/typed/mod.rs", &["use key"]),
    ];
    let mut want = expected(places);
    want.retain(|(_, names)| !names.is_empty());
    let found = named(key_paths);
    assert_eq!(found, want, "{found:#?}");
    // The proof is made from a key in the two places that make one; every other `from_key` is a
    // different function with that name, listed here so that a new one gets looked at.
    let proofs = named(proof_paths);
    assert_eq!(proofs, expected(PROOFS), "{proofs:#?}");
    // The mark is put into a context and read only here.
    let marks = named(mark_sites);
    assert_eq!(marks, expected(MARKS), "{marks:#?}");
    // The key module is a leaf: privacy holds for a module and its descendants.
    let key = tokens(
        &std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("src/platform/api/access/key.rs"),
        )
        .unwrap_or_default(),
    );
    assert!(
        !key.iter().any(|t| t == "mod"),
        "the module of the key declares a module"
    );
}

/// The path reader counts an alias, a glob and a group as separate places.
#[test]
fn the_reader_of_paths_sees_aliases_globs_and_groups() {
    let t = tokens(
        "use crate::platform::api::access::key::nested as make; // key::checked\n\
         use crate::platform::api::access::{key, check};\n\
         use super::key::*; let s = \"key::root\"; let key = 1; key + 1;\n\
         use crate::platform::api::access::key as k;\n\
         use crate::platform::api::access::*; use self::key as k2; use key::nested;",
    );
    assert_eq!(
        key_paths(&t),
        vec![
            "access::key::nested",
            "access::{key}",
            "key::*",
            "access::key as k",
            "access::*",
            "self::key",
            "use key",
        ]
    );
    // Aliases of the parent module: each is a separate place.
    let aliases = tokens(
        "use crate::platform::api::access as acc; use acc::key as k; k::nested();\n\
         use crate::platform::api as p2; use p2::access as q; use q::key as kk; kk::check_static();\n\
         use crate::platform::api::access::{self as z}; use z::{key as w}; w::within();",
    );
    assert_eq!(
        key_paths(&aliases),
        vec![
            "access as acc",
            "key as k",
            "access as q",
            "key as kk",
            "access::{self as}",
            "key as w",
        ]
    );
    let p =
        tokens("Granted::from_key(k); type P<'m> = Granted<'m>; P::from_key(k); Rng::from_key(1);");
    assert_eq!(proof_paths(&p), vec!["from_key", "from_key", "from_key"]);
    let m = tokens(
        "ctx.within(&w); let m = ctx.read().mark(); ctx.read.within = self.within; \
         fn within(self) {} let mark = ChangeMark::now(); mark.kept_since();",
    );
    assert_eq!(
        mark_sites(&m),
        vec![".within()", ".mark()", ".within", ".within"]
    );
}

/// Write contexts made without the mark of a checked call ([`super::key::Within`]). Their code
/// calls no method from code (`WriteCtx::call_method` rejects it), only `App::call_as` with the
/// whole chain of checks. Each one is listed with its reason; a new one is a decision.
#[test]
fn the_write_contexts_without_the_mark_are_named() {
    let without: &[(&str, usize, &str)] = &[
        (
            "accounting/closing/recompute.rs",
            1,
            "the recalculation of a closing inside a read: no method",
        ),
        (
            "accounting/review/closing_preview.rs",
            1,
            "the dry run of the closing of an open month inside the heavy review: no method",
        ),
        (
            "accounting/testing.rs",
            2,
            "write_ctx, write_ctx_of: the tests of the write API",
        ),
        (
            "platform/api/interactive.rs",
            1,
            "ReadCtx::trial_write: the check of a repost inside a read (`integrity.repost.start`), \
             rolled back: no method",
        ),
        (
            "platform/api/rpc/mod.rs",
            1,
            "App::complete_answer: the answer of a document after the commit, a read: no method",
        ),
        (
            "platform/api/rpc/service.rs",
            1,
            "ServiceTx: the service writes (an event of a base, a password, an event of a user)",
        ),
        (
            "platform/app/mod.rs",
            2,
            "the seeders of App::init, and the sets of reference data of a base of this revision \
             (App::apply_reference_locked)",
        ),
        (
            "platform/ctx.rs",
            1,
            "ReadCtx::marked_write (of ReadCtx::call_read and ReadCtx::nested_write): the mark of \
             its read context, set on the next line",
        ),
        (
            "platform/integrity/guarantees.rs",
            1,
            "the verification of a calculator: no method",
        ),
        (
            "platform/integrity/templates/recompute_doc.rs",
            1,
            "the recalculation of a document inside a read: no method",
        ),
        (
            "platform/ledger/accounts.rs",
            2,
            "the tests of the cache of the chart",
        ),
        (
            "platform/storage/tiers.rs",
            1,
            "the rebuild of the derived data by the administrator (`ledgerd bases derived rebuild`, \
             `infobase.derived.rebuild`): the engine folds the books, no method of a person",
        ),
    ];
    let mut found = sites("WriteCtx::new(", &[".within("]);
    for (file, n) in sites("WriteCtx::with_actor(", &[".within("]) {
        match found.iter_mut().find(|(f, _)| *f == file) {
            Some((_, count)) => *count += n,
            None => found.push((file, n)),
        }
    }
    found.sort();
    assert_eq!(found, pinned(without));
}
