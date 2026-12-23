//! `fold-savepoints`: the fold deltas of a connection wait in its buffer
//! (`engine::platform::ledger::folds`); they are written into the tables before every savepoint and
//! discarded by a rollback to it. So every savepoint of the engine and the server goes through the
//! code of the buffer: `folds::Savepoint`, a scope of `WriteCtx` or the nested transaction of a
//! call. A raw savepoint outside it, with a write to the books inside and then a rollback, would
//! leave the deltas of the rolled back rows in the buffer.
//!
//! **What counts**, in the production code of `engine` and `server`: a string literal that begins a
//! transaction, opens a savepoint or rolls back to one (`BEGIN …`, `SAVEPOINT …`, `ROLLBACK TO …`),
//! and a rusqlite call that does so (`.transaction()` and `.savepoint()` without arguments, so not
//! the scope `WriteCtx::savepoint(|c| …)`, which is the buffer's own;
//! `.transaction_with_behavior(…)`, `.unchecked_transaction()`, `.savepoint_with_name(…)`), in a
//! function whose signature or body does not name the buffer (`folds::…`: `Savepoint::opening`,
//! `flush`, `forget`); a literal outside any function counts too. The module of the buffer itself
//! (`platform/ledger/folds.rs`) is the buffer's code. Key: file, count. No allow-list: the list is
//! empty and stays so (a ban).

use crate::checks::fold_reads::{FnSpan, fn_spans};
use crate::lexer::{Tok, Token};
use crate::ratchet::{Findings, count};
use crate::workspace::Input;

/// The crates whose connections have the fold buffer.
const CRATES: [&str; 2] = ["engine", "server"];

/// The buffer module: its own transactions and savepoints are part of the buffer's code.
const BUFFER: &str = "engine/crates/engine/src/platform/ledger/folds.rs";

/// The calls of rusqlite that open a transaction or a savepoint whatever their arguments.
const OPENING_WITH_ARGS: [&str; 3] = [
    "transaction_with_behavior",
    "unchecked_transaction",
    "savepoint_with_name",
];

/// The calls of rusqlite that open one only without arguments (with a closure it is the scope of
/// `WriteCtx`, which goes through the buffer).
const OPENING_WITHOUT_ARGS: [&str; 2] = ["transaction", "savepoint"];

/// Whether the text begins a transaction, opens a savepoint or rolls back to one. A bare `BEGIN`
/// counts only when written in capitals (SQL in the code); the word «begin» is one the parsers use.
fn is_savepoint_sql(s: &str) -> bool {
    s.split(';').map(statement_words).any(|raw| {
        let raw = raw.as_str();
        let st = raw.to_ascii_uppercase();
        let begin = |w: &str| {
            st.strip_prefix("BEGIN ")
                .is_some_and(|r| r.trim_start().starts_with(w))
        };
        st.starts_with("SAVEPOINT ")
            || st.starts_with("ROLLBACK TO ")
            || raw == "BEGIN"
            || ["DEFERRED", "IMMEDIATE", "EXCLUSIVE", "TRANSACTION"]
                .into_iter()
                .any(begin)
    })
}

/// The text of a statement as SQLite reads its first words: leading comments (`/* … */`, `-- …`)
/// are dropped and every run of whitespace becomes one space (so `"ROLLBACK  TO a"`, a comment
/// before `SAVEPOINT` and a line break are all seen).
fn statement_words(raw: &str) -> String {
    let mut rest = raw.trim_start();
    loop {
        if let Some(r) = rest.strip_prefix("/*") {
            rest = r
                .split_once("*/")
                .map_or("", |(_, after)| after)
                .trim_start();
        } else if let Some(r) = rest.strip_prefix("--") {
            rest = r
                .split_once('\n')
                .map_or("", |(_, after)| after)
                .trim_start();
        } else {
            break;
        }
    }
    rest.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The associated functions of rusqlite that open a transaction or a savepoint without a method
/// call on the connection (`rusqlite::Savepoint::with_name(conn, …)`).
const OPENING_ASSOCIATED: [(&str, &[&str]); 2] = [
    ("Savepoint", &["new", "with_name"]),
    ("Transaction", &["new", "new_unchecked"]),
];

/// Whether the token `i` calls a method of rusqlite that opens a transaction or a savepoint.
fn is_opening_call(t: &[Token], i: usize, name: &str) -> bool {
    // `Savepoint::with_name(`, `Transaction::new(`: the path of the type, then the call.
    let associated = i >= 3
        && t[i - 1].is_punct(':')
        && t[i - 2].is_punct(':')
        && t.get(i + 1).is_some_and(|x| x.is_punct('('))
        && OPENING_ASSOCIATED
            .iter()
            .any(|(ty, fns)| t[i - 3].is_ident(ty) && fns.contains(&name));
    if associated {
        return true;
    }
    let called = i > 0 && t[i - 1].is_punct('.') && t.get(i + 1).is_some_and(|x| x.is_punct('('));
    if !called {
        return false;
    }
    OPENING_WITH_ARGS.contains(&name)
        || (OPENING_WITHOUT_ARGS.contains(&name) && t.get(i + 2).is_some_and(|x| x.is_punct(')')))
}

/// Whether the function works with the buffer of the folds.
fn keeps_the_buffer(t: &[Token], f: &FnSpan) -> bool {
    t[f.sig.start..f.body.end]
        .windows(2)
        .any(|w| w[0].is_ident("folds") && w[1].is_punct(':'))
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    for (krate, units) in &input.sources {
        if !CRATES.contains(&krate.as_str()) {
            continue;
        }
        for u in units {
            if u.path == BUFFER {
                continue;
            }
            let t = &u.code;
            let spans = fn_spans(t);
            for (i, tok) in t.iter().enumerate() {
                let hit = match &tok.tok {
                    Tok::Str(s) => is_savepoint_sql(&crate::lexer::unescape(s)),
                    Tok::Ident(name) => is_opening_call(t, i, name),
                    _ => false,
                };
                if !hit {
                    continue;
                }
                let inner = spans
                    .iter()
                    .filter(|f| f.body.contains(&i))
                    .min_by_key(|f| f.body.len());
                if inner.is_some_and(|f| keeps_the_buffer(t, f)) {
                    continue;
                }
                count(&mut out, &u.path, format!("{}:{}", u.path, tok.line));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fake;

    #[test]
    fn a_savepoint_past_the_buffer_of_the_folds_is_found() {
        let code = "fn good(c: &Connection) { let f = folds::Savepoint::opening(c)?; c.execute_batch(\"SAVEPOINT a\"); }\n\
                    fn scope(ctx: &mut WriteCtx) { ctx.savepoint(|c| c.write())?; ctx.transaction(x); }\n\
                    fn bad(c: &Connection) { c.execute_batch(\"ROLLBACK TO a; RELEASE a\"); }\n\
                    fn raw(c: &mut Connection) { let tx = c.savepoint()?; }\n\
                    fn top(c: &mut Connection) { let tx = c.transaction_with_behavior(b)?; }\n\
                    fn begin(c: &Connection) { c.execute_batch(\"BEGIN DEFERRED\"); }\n\
                    fn read(c: &Connection) { c.prepare(\"SELECT 1\"); c.execute_batch(\"BEGINS\"); at(\"begin\"); }\n\
                    fn spaces(c: &Connection) { c.execute_batch(\"ROLLBACK  TO a\"); }\n\
                    fn comment(c: &Connection) { c.execute_batch(\"/* x */ SAVEPOINT a\"); }\n\
                    fn line(c: &Connection) { c.execute_batch(\"-- x\\n  savepoint\\n a\"); }\n\
                    fn assoc(c: &mut Connection) { let sp = rusqlite::Savepoint::with_name(c, \"a\")?; let tx = Transaction::new_unchecked(c, b)?; }\n\
                    #[cfg(test)]\nmod t { fn g(c: &Connection) { c.execute_batch(\"SAVEPOINT t\"); } }";
        let buffer = "fn folds_read(c: &Connection) { forget(c); c.execute_batch(\"BEGIN\"); }";
        let input = fake::input(
            vec![fake::krate("engine"), fake::krate("store")],
            &[
                ("engine", "ctx.rs", code),
                ("engine", "platform/ledger/folds.rs", buffer),
                ("store", "lib.rs", code),
            ],
        );
        let found = run(&input).unwrap();
        let keys: Vec<String> = found.keys().cloned().collect();
        assert_eq!(keys.len(), 1, "{found:?}");
        assert!(keys[0].contains("ctx.rs"), "{found:?}");
        assert_eq!(
            found.values().map(|f| f.count).sum::<Option<u64>>(),
            Some(9),
            "{found:?}"
        );
    }
}
