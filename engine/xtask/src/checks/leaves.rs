//! Checks the shared leaves beyond their dependency edges, as part of `deps`: a crate that another
//! workspace takes by path must not bring the program with it in ways the Cargo graph does not
//! show.
//!
//! For each crate of [`SHARED_LEAVES`] (`mcp-protocol`, `rpc-kit`, `uk-words`):
//!
//! - **the entries from outside** ([`LEAF_EXTERNAL`]): an allowed crate only from crates.io, with
//!   its default features and exactly the features of the list, which are those of the workspace
//!   entry; any other feature (`arbitrary_precision`, one more or one less) changes the bytes of
//!   the whole program, since Cargo unifies the features of a crate across a build
//!   (`<leaf> -> <crate> <kind> features […]`, `… without the default features`,
//!   `… source <source>`). A crate outside the list is a finding of `deps` itself;
//! - **no build script** (`<leaf> build script`): it could read any file of the repository;
//! - **no file of another crate** in any of its Rust files, tests included: `include!`,
//!   `include_str!`, `include_bytes!` and `#[path = …]` only with a literal path that stays inside
//!   the directory of the crate (`<leaf> <file> include_str!(…) outside the crate`,
//!   `… not a literal path`);
//! - **no words of the program**: no name of the program ([`NAMES`], any case) in its Rust files or
//!   its description (`<leaf> <file> the name <name>`), and no Cyrillic, because texts for users,
//!   names and server policy belong to the server that uses the crate (`<leaf> <file> Cyrillic`).
//!   The exception to the Cyrillic ban is the leaves of [`UKRAINIAN`], whose job is general
//!   Ukrainian text (the texts of the standard LIVR rules, the grammar of numbers): there a word of
//!   the books ([`BOOKS`]) outside test code is banned instead (`<leaf> <file> the word <word>`),
//!   and the names of the program stay banned;
//! - **nothing forbidden within reach** ([`REACH_FORBIDDEN`]: an async runtime, SQLite) in the
//!   graph of the leaf built alone, through any crate and any kind of edge
//!   (`<leaf> reaches <crate>`).

use crate::lexer::{self, Tok, Token};
use crate::ratchet::{Findings, flag};
use crate::workspace::{CRATES_IO, Input, Leaf};

/// What a leaf may take from outside the workspace, of any kind of entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Allowed {
    pub name: &'static str,
    /// The features the entry turns on: those of the workspace entry (`ce/Cargo.toml`),
    /// no more and no fewer.
    pub features: &'static [&'static str],
}

/// The shared leaves and the crates each of them may take from outside the workspace.
pub const LEAF_EXTERNAL: &[(&str, &[Allowed])] = &[
    (
        "mcp-protocol",
        &[Allowed {
            name: "serde_json",
            // `preserve_order` keeps the order of the keys on the wire (mcp-protocol/Cargo.toml).
            features: &["preserve_order"],
        }],
    ),
    (
        "rpc-kit",
        // The entries of the workspace (ce/Cargo.toml), dev `pretty_assertions` too.
        &[
            Allowed {
                name: "serde",
                features: &["derive"],
            },
            Allowed {
                name: "serde_json",
                features: &["preserve_order"],
            },
            Allowed {
                name: "livr",
                features: &[],
            },
            Allowed {
                name: "indexmap",
                features: &["serde"],
            },
            Allowed {
                name: "sha2",
                features: &[],
            },
            Allowed {
                name: "schemars",
                features: &["indexmap2", "preserve_order"],
            },
            Allowed {
                name: "thiserror",
                features: &[],
            },
            // The key a type refuses inside an object (`shape`: the error of a wrong required key
            // at the key itself); on serde alone.
            Allowed {
                name: "serde_path_to_error",
                features: &[],
            },
            Allowed {
                name: "pretty_assertions",
                features: &[],
            },
        ],
    ),
    // the standard library only
    ("uk-words", &[]),
];

/// Leaves whose job is general Ukrainian text: Cyrillic is allowed there, words of the books
/// ([`BOOKS`]) are not.
pub const UKRAINIAN: &[&str] = &["rpc-kit", "uk-words"];

/// Lowercase stems of words of the books that a leaf of [`UKRAINIAN`] may not use outside its test
/// code.
pub const BOOKS: &[&str] = &[
    "сума",
    "суми",
    "рахун",
    "документ",
    "проводк",
    "період",
    "пдв",
    "товар",
    "контрагент",
    "організац",
    "бухгалтер",
    "облік",
    "amount",
    "ledger",
    "accountant",
    "invoice",
];

/// The phrases of the standard texts with such a stem: the IBAN rule of LIVR 2.5.
pub const BOOKS_ALLOWED: &[&str] = &["рахунку iban", "контрольна сума"];

/// What no leaf may reach, through any crate: an async runtime, SQLite.
pub const REACH_FORBIDDEN: &[&str] = &["tokio", "rusqlite", "libsqlite3-sys"];

/// The names of the program that may not appear in a leaf.
pub const NAMES: &[&str] = &["ledgerd", "oblik"];

/// The macros that read a file at compile time.
const INCLUDES: &[&str] = &["include", "include_str", "include_bytes"];

/// What leaf `name` may take from outside; `None` for a crate that is not a leaf.
pub fn allowed_external(name: &str) -> Option<&'static [Allowed]> {
    LEAF_EXTERNAL
        .iter()
        .find(|(leaf, _)| *leaf == name)
        .map(|(_, allowed)| *allowed)
}

pub fn run(input: &Input, out: &mut Findings) {
    for (name, leaf) in &input.leaves {
        let Some(krate) = input.krate(name) else {
            continue;
        };
        let manifest = format!("{}/Cargo.toml", krate.dir);
        entries(name, leaf, &manifest, out);
        if leaf.build_script {
            flag(out, format!("{name} build script"), manifest.clone());
        }
        for r in &leaf.reach {
            if REACH_FORBIDDEN.contains(&r.as_str()) {
                flag(out, format!("{name} reaches {r}"), manifest.clone());
            }
        }
        let ukrainian = UKRAINIAN.contains(&name.as_str());
        words(
            name,
            "description",
            &leaf.description,
            &manifest,
            ukrainian,
            out,
        );
        let test_modules = test_module_files(&krate.dir, &leaf.files);
        for (path, text) in &leaf.files {
            let file = path
                .strip_prefix(&format!("{}/", krate.dir))
                .unwrap_or(path);
            includes(name, &krate.dir, path, file, text, out);
            words(name, file, text, path, ukrainian, out);
            let test_file = file.starts_with("tests/")
                || file.starts_with("benches/")
                || file.starts_with("examples/")
                || test_modules.contains(path);
            if ukrainian && !test_file {
                books(name, file, &production_text(text), path, out);
            }
        }
    }
}

/// The files of the modules a leaf declares under `#[cfg(test)]` (`#[cfg(test)] mod testing;`
/// in `src/lib.rs` → `<dir>/src/testing.rs`).
fn test_module_files(dir: &str, files: &[(String, String)]) -> Vec<String> {
    let mut out = Vec::new();
    for (path, text) in files {
        let Some(parent) = path.rsplit_once('/').map(|(p, _)| p) else {
            continue;
        };
        for m in lexer::cfg_test_mod_decls(&lexer::tokenize(text)) {
            out.push(format!("{parent}/{m}.rs"));
            out.push(format!("{parent}/{m}/mod.rs"));
        }
    }
    out.retain(|p| p.starts_with(&format!("{dir}/")));
    out
}

/// The text of a file without the lines of its `#[cfg(test)]` items (replaced by blank lines, so
/// line numbers do not change).
fn production_text(text: &str) -> String {
    let all = lexer::tokenize(text);
    let kept = lexer::strip_cfg_test(all.clone());
    // The runs of dropped tokens, as line spans (the comments inside a run go with it).
    let mut dropped: Vec<(u32, u32)> = Vec::new();
    let mut k = 0;
    let mut in_run = false;
    for t in &all {
        if kept.get(k) == Some(t) {
            k += 1;
            in_run = false;
            continue;
        }
        match dropped.last_mut() {
            Some((_, end)) if in_run => *end = (*end).max(t.line),
            _ => dropped.push((t.line, t.line)),
        }
        in_run = true;
    }
    text.lines()
        .enumerate()
        .map(|(i, l)| {
            let n = u32::try_from(i + 1).unwrap_or(u32::MAX);
            if dropped.iter().any(|(a, b)| (*a..=*b).contains(&n)) {
                ""
            } else {
                l
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Reports words of the books in the production text of a Ukrainian leaf.
fn books(name: &str, file: &str, text: &str, at: &str, out: &mut Findings) {
    let mut lower = text.to_lowercase();
    for phrase in BOOKS_ALLOWED {
        lower = lower.replace(phrase, &" ".repeat(phrase.len()));
    }
    for word in BOOKS {
        if let Some(byte) = lower.find(word) {
            let line = lower.get(..byte).map_or(0, |b| b.matches('\n').count()) + 1;
            flag(
                out,
                format!("{name} {file} the word {word}"),
                format!("{at}:{line}"),
            );
        }
    }
}

fn entries(name: &str, leaf: &Leaf, manifest: &str, out: &mut Findings) {
    let allowed = allowed_external(name).unwrap_or(&[]);
    for e in &leaf.external {
        let Some(a) = allowed.iter().find(|a| a.name == e.name) else {
            continue; // not allowed at all: the finding of `deps`
        };
        let edge = format!("{name} -> {} {}", e.name, e.kind.as_str());
        let mut got: Vec<&str> = e.features.iter().map(String::as_str).collect();
        got.sort_unstable();
        let mut want: Vec<&str> = a.features.to_vec();
        want.sort_unstable();
        if got != want {
            flag(
                out,
                format!("{edge} features [{}]", got.join(", ")),
                manifest.to_string(),
            );
        }
        if !e.default_features {
            flag(
                out,
                format!("{edge} without the default features"),
                manifest.to_string(),
            );
        }
        if e.source.as_deref() != Some(CRATES_IO) {
            flag(
                out,
                format!("{edge} source {}", e.source.as_deref().unwrap_or("path")),
                manifest.to_string(),
            );
        }
    }
}

/// `include!`-like macros and `#[path = …]` in one file: a literal path inside `dir` only.
fn includes(name: &str, dir: &str, path: &str, file: &str, text: &str, out: &mut Findings) {
    let toks = lexer::tokenize(text);
    let base = path.rsplit_once('/').map_or("", |(parent, _)| parent);
    let mut check = |what: String, lit: Option<&Token>, at: u32| {
        let at = format!("{path}:{at}");
        match lit.map(|t| &t.tok) {
            Some(Tok::Str(raw)) => {
                let target = lexer::unescape(raw);
                if !inside(base, &target, dir) {
                    flag(
                        out,
                        format!("{name} {file} {what}(\"{target}\") outside the crate"),
                        at,
                    );
                }
            }
            _ => flag(out, format!("{name} {file} {what} not a literal path"), at),
        }
    };
    let mut i = 0;
    while i < toks.len() {
        let t = &toks[i];
        // `include_str!("…")`, `include!["…"]`, `std::include_bytes! { "…" }`
        if let Tok::Ident(id) = &t.tok
            && INCLUDES.contains(&id.as_str())
            && toks.get(i + 1).is_some_and(|n| n.is_punct('!'))
            && toks
                .get(i + 2)
                .is_some_and(|n| n.is_punct('(') || n.is_punct('[') || n.is_punct('{'))
        {
            let lit = toks.get(i + 3).filter(|_| {
                toks.get(i + 4)
                    .is_some_and(|c| c.is_punct(')') || c.is_punct(']') || c.is_punct('}'))
            });
            check(format!("{id}!"), lit, t.line);
            i += 3;
            continue;
        }
        // An attribute `#[…]` or `#![…]`: `path = "…"` anywhere in it (also in `cfg_attr`).
        if t.is_punct('#') {
            let open = if toks.get(i + 1).is_some_and(|n| n.is_punct('!')) {
                i + 2
            } else {
                i + 1
            };
            if toks.get(open).is_some_and(|n| n.is_punct('[')) {
                let end = lexer::skip_group(&toks, open);
                for (j, a) in toks.iter().enumerate().take(end).skip(open) {
                    if a.tok == Tok::Ident("path".into())
                        && toks.get(j + 1).is_some_and(|n| n.is_punct('='))
                    {
                        check("#[path]".into(), toks.get(j + 2), a.line);
                    }
                }
                i = end;
                continue;
            }
        }
        i += 1;
    }
}

/// Whether `target`, relative to the directory `base` (both relative to `ce/`), stays inside the
/// directory `dir`. A path here may only be shallower than the one the compiler resolves (an inline
/// module adds directories), so the check is never weaker than the compiler.
fn inside(base: &str, target: &str, dir: &str) -> bool {
    if target.starts_with('/') || target.contains('\\') || target.contains(':') {
        return false;
    }
    let mut parts: Vec<&str> = base.split('/').filter(|p| !p.is_empty()).collect();
    for p in target.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return false;
                }
            }
            p => parts.push(p),
        }
    }
    let resolved = parts.join("/");
    resolved.starts_with(&format!("{dir}/"))
}

/// Reports Cyrillic (except in a leaf of [`UKRAINIAN`]) and names of the program in a text of a
/// leaf.
fn words(name: &str, file: &str, text: &str, at: &str, ukrainian: bool, out: &mut Findings) {
    let line_of = |byte: usize| text.get(..byte).map_or(0, |b| b.matches('\n').count()) + 1;
    if let Some((byte, _)) = text
        .char_indices()
        .find(|(_, c)| ('\u{0400}'..='\u{052F}').contains(c))
        .filter(|_| !ukrainian)
    {
        flag(
            out,
            format!("{name} {file} Cyrillic"),
            format!("{at}:{}", line_of(byte)),
        );
    }
    let lower = text.to_lowercase();
    for word in NAMES {
        if let Some(byte) = lower.find(word) {
            flag(
                out,
                format!("{name} {file} the name {word}"),
                format!("{at}:{}", line_of(byte)),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fake::{input, krate};
    use crate::workspace::{DepKind, ExternalEntry, SHARED_LEAVES};

    fn serde_json(features: &[&str]) -> ExternalEntry {
        ExternalEntry {
            name: "serde_json".into(),
            kind: DepKind::Normal,
            features: features.iter().map(|f| f.to_string()).collect(),
            default_features: true,
            source: Some(CRATES_IO.into()),
        }
    }

    fn found(leaf: Leaf) -> Vec<String> {
        let mut input = input(vec![krate("mcp-protocol")], &[]);
        input.leaves.insert("mcp-protocol".into(), leaf);
        let mut out = Findings::new();
        run(&input, &mut out);
        out.into_keys().collect()
    }

    fn file(path: &str, text: &str) -> (String, String) {
        (
            format!("../ee/crates/mcp-protocol/{path}"),
            text.to_string(),
        )
    }

    /// Every shared leaf, and only a shared leaf, has a list of its outside crates.
    #[test]
    fn the_leaves_are_listed_once() {
        let listed: Vec<&str> = LEAF_EXTERNAL.iter().map(|(leaf, _)| *leaf).collect();
        assert_eq!(listed, SHARED_LEAVES);
    }

    #[test]
    fn the_leaf_as_it_is_has_no_finding() {
        let leaf = Leaf {
            files: vec![
                file(
                    "src/lib.rs",
                    "//! The protocol «on the wire».\nconst A: &str = include_str!(\"../README.md\");\n\
                     #[path = \"inner/x.rs\"]\nmod x;\nfn f() { let path = \"../../x\"; }\n",
                ),
                file("tests/it.rs", "#[test]\nfn t() { let a = \"a-server\"; }\n"),
            ],
            build_script: false,
            description: "The Model Context Protocol on the wire.".into(),
            external: vec![serde_json(&["preserve_order"])],
            reach: vec!["serde_json".into()],
        };
        assert!(found(leaf).is_empty());
    }

    /// The ways a review got the program into the leaf past the graph of Cargo.
    #[test]
    fn the_files_of_other_crates_are_found() {
        let leaf = Leaf {
            files: vec![
                file(
                    "src/lib.rs",
                    "pub const LEAKED: &str = include_str!(\"../../channel-mcp/src/handler.rs\");\n\
                     #[path = \"../../channel/src/lib.rs\"]\nmod borrowed;\n\
                     #[cfg_attr(all(), path = \"/etc/x.rs\")]\nmod other;\n\
                     const B: &[u8] = std::include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/x\"));\n\
                     include![\"../../../../Cargo.toml\"];\n",
                ),
                file(
                    "tests/it.rs",
                    "const T: &str = include_str!(\"../../server/src/lib.rs\");\n",
                ),
            ],
            build_script: true,
            external: vec![serde_json(&["preserve_order"])],
            ..Leaf::default()
        };
        assert_eq!(
            found(leaf),
            vec![
                "mcp-protocol build script",
                "mcp-protocol src/lib.rs #[path](\"../../channel/src/lib.rs\") outside the crate",
                "mcp-protocol src/lib.rs #[path](\"/etc/x.rs\") outside the crate",
                "mcp-protocol src/lib.rs include!(\"../../../../Cargo.toml\") outside the crate",
                "mcp-protocol src/lib.rs include_bytes! not a literal path",
                "mcp-protocol src/lib.rs include_str!(\"../../channel-mcp/src/handler.rs\") outside the crate",
                "mcp-protocol tests/it.rs include_str!(\"../../server/src/lib.rs\") outside the crate",
            ]
        );
    }

    #[test]
    fn the_words_of_the_program_are_found() {
        let leaf = Leaf {
            files: vec![file(
                "src/lib.rs",
                "//! Served by ledgerd.\npub const NAME: &str = \"Oblik-Ledgerd\";\nconst T: &str = \"Невідомий метод\";\n",
            )],
            description: "Shared with oblik".into(),
            external: vec![serde_json(&["preserve_order"])],
            ..Leaf::default()
        };
        assert_eq!(
            found(leaf),
            vec![
                "mcp-protocol description the name oblik",
                "mcp-protocol src/lib.rs Cyrillic",
                "mcp-protocol src/lib.rs the name ledgerd",
                "mcp-protocol src/lib.rs the name oblik",
            ]
        );
    }

    /// `arbitrary_precision` or a missing `preserve_order` changes the bytes of every response of
    /// the program, since the features of a crate are unified across a build.
    #[test]
    fn the_features_and_the_source_of_serde_json_are_checked() {
        let leaf = Leaf {
            external: vec![
                serde_json(&["preserve_order", "arbitrary_precision"]),
                ExternalEntry {
                    kind: DepKind::Dev,
                    ..serde_json(&[])
                },
                ExternalEntry {
                    kind: DepKind::Build,
                    default_features: false,
                    source: None,
                    ..serde_json(&["preserve_order"])
                },
                ExternalEntry {
                    name: "serde".into(),
                    ..serde_json(&["derive"])
                },
            ],
            ..Leaf::default()
        };
        assert_eq!(
            found(leaf),
            vec![
                "mcp-protocol -> serde_json build source path",
                "mcp-protocol -> serde_json build without the default features",
                "mcp-protocol -> serde_json dev features []",
                "mcp-protocol -> serde_json normal features [arbitrary_precision, preserve_order]",
            ]
        );
    }

    fn kit_found(name: &str, leaf: Leaf) -> Vec<String> {
        let mut input = input(vec![krate(name)], &[]);
        input.leaves.insert(name.into(), leaf);
        let mut out = Findings::new();
        run(&input, &mut out);
        out.into_keys().collect()
    }

    fn entry(name: &str, kind: DepKind, features: &[&str]) -> ExternalEntry {
        ExternalEntry {
            name: name.into(),
            kind,
            ..serde_json(features)
        }
    }

    /// The kit as it is: its entries with the features of the workspace, Ukrainian texts of the
    /// standard rules (the IBAN rule with its account and checksum), and words of the books only in
    /// its test code and test module.
    #[test]
    fn the_kit_says_ukrainian_texts_without_the_books() {
        let lib = "//! The input of a method.\n#[cfg(test)]\nmod testing;\n\
                   const T: &str = \"некоректний номер рахунку IBAN\";\n\
                   const D: &str = \"контрольна сума mod 97\";\n\
                   #[cfg(test)]\nmod tests {\n    // «Поле «Сума»»\n    const L: &str = \"Організація\";\n}\n";
        let leaf = Leaf {
            files: vec![
                ("engine/crates/rpc-kit/src/lib.rs".into(), lib.into()),
                (
                    "engine/crates/rpc-kit/src/testing.rs".into(),
                    "const L: &str = \"Сума\";\n".into(),
                ),
                (
                    "engine/crates/rpc-kit/tests/it.rs".into(),
                    "const D: &str = \"документ\";\n".into(),
                ),
            ],
            description: "The engine of use cases shared by the program and its services.".into(),
            external: vec![
                entry("serde", DepKind::Normal, &["derive"]),
                entry("serde_json", DepKind::Normal, &["preserve_order"]),
                entry("livr", DepKind::Normal, &[]),
                entry(
                    "schemars",
                    DepKind::Normal,
                    &["preserve_order", "indexmap2"],
                ),
                entry("pretty_assertions", DepKind::Dev, &[]),
            ],
            reach: vec!["livr".into(), "serde".into(), "uk-words".into()],
            ..Leaf::default()
        };
        assert!(kit_found("rpc-kit", leaf).is_empty());
        let words = Leaf {
            files: vec![(
                "engine/crates/uk-words/src/lib.rs".into(),
                "//! «22 нові файли»\n".into(),
            )],
            ..Leaf::default()
        };
        assert!(kit_found("uk-words", words).is_empty());
    }

    /// Finds words of the books and the name of the program outside the tests, a feature that
    /// differs from that of the workspace and a crate the kit must not reach through another.
    #[test]
    fn the_books_and_the_reach_of_the_kit_are_found() {
        let leaf = Leaf {
            files: vec![(
                "engine/crates/rpc-kit/src/messages.rs".into(),
                "/// A label (`Сума`) of ledgerd.\nconst T: &str = \"некоректна проводка\";\n\
                 #[cfg(test)]\nmod tests { const X: &str = \"Товари\"; }\n"
                    .into(),
            )],
            external: vec![entry(
                "serde_json",
                DepKind::Normal,
                &["arbitrary_precision"],
            )],
            reach: vec!["mio".into(), "tokio".into(), "libsqlite3-sys".into()],
            ..Leaf::default()
        };
        assert_eq!(
            kit_found("rpc-kit", leaf),
            vec![
                "rpc-kit -> serde_json normal features [arbitrary_precision]",
                "rpc-kit reaches libsqlite3-sys",
                "rpc-kit reaches tokio",
                "rpc-kit src/messages.rs the name ledgerd",
                "rpc-kit src/messages.rs the word ledger",
                "rpc-kit src/messages.rs the word проводк",
                "rpc-kit src/messages.rs the word сума",
            ]
        );
    }

    #[test]
    fn the_production_text_drops_the_test_items() {
        let text = "fn a() {}\n#[cfg(test)]\nmod tests {\n    // x\n    fn b() {}\n}\nfn c() {}\n";
        assert_eq!(production_text(text), "fn a() {}\n\n\n\n\n\nfn c() {}");
    }

    #[test]
    fn a_path_is_inside_the_crate_only_below_its_directory() {
        let dir = "../ee/crates/mcp-protocol";
        assert!(inside("../ee/crates/mcp-protocol/src", "x.rs", dir));
        assert!(inside("../ee/crates/mcp-protocol/src", "../README.md", dir));
        assert!(inside(
            "../ee/crates/mcp-protocol/src/a",
            "./../b/c.rs",
            dir
        ));
        assert!(!inside(
            "../ee/crates/mcp-protocol/src",
            "../../mcp-protocol-x/a.rs",
            dir
        ));
        assert!(!inside(
            "../ee/crates/mcp-protocol/src",
            "../../channel/src/lib.rs",
            dir
        ));
        assert!(!inside("../ee/crates/mcp-protocol/src", "/etc/passwd", dir));
        assert!(!inside("../ee/crates/mcp-protocol/src", "C:/x", dir));
        assert!(!inside(
            "../ee/crates/mcp-protocol",
            "../../../../../x",
            dir
        ));
    }
}
