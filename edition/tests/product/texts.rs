//! The Community edition names no channel of agents that it lacks (the open edition has no function
//! of another edition and no description of one). A channel brings its own texts (`channel::About`,
//! `server::cli::ExtraCommand::vars`), so this build, which has no channels, mentions none to an
//! agent or a user: not in the description of the API, the instruction for an agent, the `docs/api`
//! pages it writes, its startup variables, its command line help or its help pages.
//!
//! The examples of the methods (`docs/api/examples`, embedded) are written from the accounting
//! scenarios of this edition when `docs/api` is regenerated, and a separate test keeps them fresh;
//! they are left out here, so this test does not depend on that step.

use std::process::Command;

use engine::platform::api::openrpc::{self, prompt};
use serde_json::Value;

/// The places of `text` where it names MCP: the word in any case, not inside another word of
/// latin letters or digits (`/mcp`, `MCP-адаптер`, `ledgerd mcp`), with what is around it.
fn mentions(text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    let bytes = lower.as_bytes();
    let word = |i: usize| bytes.get(i).is_some_and(u8::is_ascii_alphanumeric);
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = lower[from..].find("mcp").map(|i| from + i) {
        if !(at > 0 && word(at - 1)) && !word(at + 3) {
            let mut start = at.saturating_sub(60);
            while !lower.is_char_boundary(start) {
                start -= 1;
            }
            let mut end = (at + 63).min(lower.len());
            while !lower.is_char_boundary(end) {
                end += 1;
            }
            out.push(lower[start..end].replace('\n', " "));
        }
        from = at + 3;
    }
    out
}

/// The document without the examples of its methods (see the module).
fn without_examples(mut v: Value) -> Value {
    if let Some(methods) = v["methods"].as_array_mut() {
        for m in methods {
            if let Some(m) = m.as_object_mut() {
                m.remove("examples");
                m.remove("x-errorExamples");
            }
        }
    }
    v
}

fn assert_silent(found: &mut Vec<String>, what: &str, text: &str) {
    found.extend(mentions(text).into_iter().map(|m| format!("{what}: …{m}…")));
}

/// The check finds the word where an agent or a user would read it, but not inside another word.
#[test]
fn the_check_finds_the_word_and_only_it() {
    assert_eq!(mentions("Інструменти MCP-адаптера").len(), 1);
    assert_eq!(mentions("адреса /mcp запущеної програми").len(), 1);
    assert_eq!(mentions("ledgerd mcp").len(), 1);
    assert!(mentions("mcpx, xmcp, rmcp2").is_empty());
}

/// The application of the edition (its API description, the instruction for an agent, the
/// `docs/api` pages, the environment variables) has no MCP, and `api.prompt` takes only `HTTP`.
#[test]
fn the_open_edition_says_nothing_of_a_channel_it_lacks() {
    let app = crate::build_app(None).expect("the application of the edition");
    assert!(
        openrpc::prompt_ways(&app).is_empty(),
        "the open edition has no channel that brings a way of api.prompt"
    );
    let mut found = Vec::new();
    let doc = openrpc::document(&app);
    let published = without_examples(doc.published().clone());
    assert_silent(&mut found, "rpc.discover", &published.to_string());
    let text = prompt::prompt(&doc, prompt::Transport::Http).text;
    assert_silent(&mut found, "api.prompt HTTP", &text);
    let pages = server::api_docs::render(&app);
    for page in ["README.md", "agent-guide.md"] {
        assert_silent(&mut found, page, &pages[page]);
    }
    assert_silent(
        &mut found,
        "the table of the variables of the server",
        &server::config::render_table(),
    );
    for v in server::config::VARS {
        assert_silent(&mut found, v.name, v.what);
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

/// The help of the command line of the binary: `ledgerd --help` and the help of each of its
/// commands.
#[test]
fn the_help_of_the_command_line_names_no_channel() {
    let help = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_ledgerd"))
            .args(args)
            .env("RUST_LOG", "warn")
            .output()
            .expect("ledgerd runs");
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8(out.stdout).expect("UTF-8")
    };
    let main = help(&["--help"]);
    let commands: Vec<String> = main
        .lines()
        .skip_while(|l| !l.starts_with("Commands:"))
        .skip(1)
        .take_while(|l| !l.trim().is_empty())
        .filter_map(|l| l.split_whitespace().next().map(str::to_string))
        .filter(|c| c != "help")
        .collect();
    assert!(commands.len() >= 5, "{main}");
    let mut found = Vec::new();
    assert_silent(&mut found, "ledgerd --help", &main);
    for c in &commands {
        assert_silent(
            &mut found,
            &format!("ledgerd {c} --help"),
            &help(&[c, "--help"]),
        );
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

/// The pages of the help «Можливості програми» of the edition (`engine/docs/help/`).
#[test]
fn the_help_names_no_channel() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine/docs/help");
    let mut found = Vec::new();
    let mut read = 0;
    for entry in std::fs::read_dir(&dir).expect("engine/docs/help") {
        let path = entry.expect("an entry").path();
        if path.extension().is_some_and(|e| e == "md" || e == "yaml") {
            let text = std::fs::read_to_string(&path).expect("a page");
            assert_silent(&mut found, &path.display().to_string(), &text);
            read += 1;
        }
    }
    assert!(read > 10, "{read}");
    assert!(found.is_empty(), "{}", found.join("\n"));
}
