//! `domain-pure`: the `domain/` folders of the modules hold pure rules and value objects, with no
//! platform context, no SQL, no «today» and no I/O. A function of `domain/` takes its inputs as
//! values and returns values; the use case, the posting or the query reads the data and calls it.
//!
//! A file is a domain file if a folder on its path under `src/` is `domain` (also inside an area:
//! `src/payroll/domain/…`) or the file is `domain.rs`. The check counts in code compiled outside
//! tests (`#[cfg(test)]` items dropped), with one key `<kind> <file>` per kind:
//!
//! * `ctx`: the identifier `ctx` or a type `…Ctx` (`ReadCtx`, `PostingCtx`, `WriteCtx`, …);
//! * `sql`: `rusqlite`, `Connection`, a path through a `store` module (`store::…`,
//!   `engine::stock::store::…`), a string literal with SQL (`SELECT … FROM`, `INSERT INTO`,
//!   `DELETE FROM`, `UPDATE … SET`, `CREATE TABLE`);
//! * `today`: a call `today(…)` / `.today()`, a call `X::now()` (`Local`, `Utc`, `SystemTime`,
//!   `Instant`); a parameter or a variable named `today` is a value and is free, and so is
//!   converting a given moment (`kernel::business_time::at(utc)`);
//! * `io`: `std::{fs, net, io, env, process}`, `fs::…`, `File`, `OpenOptions`, sockets, `reqwest` /
//!   `ureq` / `tokio`, the console macros `println!`, `eprintln!`, `print!`, `eprint!`, `dbg!`;
//! * `app-layer`: a path `crate::[<area>::]<folder>` into the application layer of the module
//!   ([`APP_LAYER`]: use cases, queries, setup, ports, closing steps, calculators, the menu). Those
//!   read through the context, so a domain rule that calls them is not pure either.

use crate::lexer::{self, Tok, Token};
use crate::ratchet::{Findings, count};
use crate::workspace::Input;

/// The folders of a module that read or write through the context of the platform.
pub const APP_LAYER: &[&str] = &[
    "usecases",
    "queries",
    "setup",
    "ports",
    "closing",
    "calculators",
    "sections",
];

/// Types and crates of files, sockets and processes.
const IO_IDENTS: &[&str] = &[
    "File",
    "OpenOptions",
    "TcpStream",
    "TcpListener",
    "UdpSocket",
    "reqwest",
    "ureq",
    "tokio",
];

/// The modules of `std` that do I/O.
const STD_IO: &[&str] = &["fs", "net", "io", "env", "process"];

const CONSOLE_MACROS: &[&str] = &["println", "eprintln", "print", "eprint", "dbg"];

/// Whether the path of a unit relative to `src/` is a domain file.
pub fn is_domain(rel: &str) -> bool {
    let mut parts: Vec<&str> = rel.split('/').collect();
    let file = parts.pop().unwrap_or_default();
    file == "domain.rs" || parts.contains(&"domain")
}

/// Whether a string literal holds SQL.
pub fn is_sql(text: &str) -> bool {
    (text.contains("SELECT ") && text.contains("FROM "))
        || text.contains("INSERT INTO")
        || text.contains("DELETE FROM")
        || (text.contains("UPDATE ") && text.contains(" SET "))
        || text.contains("CREATE TABLE")
}

fn punct_at(toks: &[Token], i: usize, c: char) -> bool {
    toks.get(i).is_some_and(|t| t.is_punct(c))
}

/// `::` at `toks[i]`, `toks[i + 1]`.
fn path_sep_at(toks: &[Token], i: usize) -> bool {
    punct_at(toks, i, ':') && punct_at(toks, i + 1, ':')
}

/// `::` right before `toks[i]`.
fn after_path_sep(toks: &[Token], i: usize) -> bool {
    i >= 2 && path_sep_at(toks, i - 2)
}

/// The kind of impurity at `toks[i]`, with what was found.
pub fn impurity(toks: &[Token], i: usize) -> Option<(&'static str, String)> {
    let t = &toks[i];
    if let Tok::Str(s) = &t.tok {
        return is_sql(&lexer::unescape(s)).then(|| ("sql", "SQL literal".to_string()));
    }
    let id = t.ident()?;
    let next_is = |c: char| punct_at(toks, i + 1, c);
    let kind = match id {
        "ctx" => "ctx",
        _ if id.len() > 3 && id.ends_with("Ctx") => "ctx",
        "rusqlite" | "Connection" => "sql",
        "store" if path_sep_at(toks, i + 1) => "sql",
        "today" if next_is('(') => "today",
        "now" if next_is('(') && after_path_sep(toks, i) => "today",
        "std"
            if path_sep_at(toks, i + 1)
                && toks
                    .get(i + 3)
                    .and_then(Token::ident)
                    .is_some_and(|m| STD_IO.contains(&m)) =>
        {
            "io"
        }
        "fs" if path_sep_at(toks, i + 1) => "io",
        _ if IO_IDENTS.contains(&id) => "io",
        _ if CONSOLE_MACROS.contains(&id) && next_is('!') => "io",
        "crate" if path_sep_at(toks, i + 1) => return app_layer(toks, i + 3),
        _ => return None,
    };
    Some((kind, id.to_string()))
}

/// The `crate::[<area>::]<folder>` path that starts at `toks[i]` (after `crate::`) and reaches
/// a folder of [`APP_LAYER`], also inside a `{…}` group of a `use`.
fn app_layer(toks: &[Token], i: usize) -> Option<(&'static str, String)> {
    let hit = |name: &str| APP_LAYER.contains(&name);
    let found = |name: &str| Some(("app-layer", format!("crate::{name}")));
    match toks.get(i)?.tok {
        Tok::Ident(ref first) => {
            if hit(first) {
                return found(first);
            }
            // one area level: `crate::payroll::queries`
            if path_sep_at(toks, i + 1)
                && let Some(second) = toks.get(i + 3).and_then(Token::ident)
                && hit(second)
            {
                return found(&format!("{first}::{second}"));
            }
            None
        }
        Tok::Punct('{') => {
            // In `crate::{queries::x, model::Y}`, takes the first segment of every path of the
            // group.
            let end = lexer::skip_group(toks, i);
            let mut j = i + 1;
            let mut expect_head = true;
            while j < end {
                if expect_head
                    && let Some(name) = toks[j].ident()
                    && hit(name)
                {
                    return found(name);
                }
                expect_head = toks[j].is_punct(',') || toks[j].is_punct('{');
                j += 1;
            }
            None
        }
        _ => None,
    }
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    for c in input.module_crates() {
        for u in input.units(&c.name) {
            let Some(rel) = u.in_src(c) else { continue };
            if !is_domain(rel) {
                continue;
            }
            for i in 0..u.code.len() {
                if let Some((kind, seen)) = impurity(&u.code, i) {
                    count(
                        &mut out,
                        format!("{kind} {}", u.path),
                        format!("{}:{} {seen}", u.path, u.code[i].line),
                    );
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fake::{input, krate};

    #[test]
    fn domain_files_by_path() {
        assert!(is_domain("domain/mod.rs"));
        assert!(is_domain("domain/costing/rows.rs"));
        assert!(is_domain("payroll/domain/rules/taxes.rs"));
        assert!(is_domain("domain.rs"));
        assert!(!is_domain("documents/domain_name.rs"));
        assert!(!is_domain("queries/limits.rs"));
    }

    #[test]
    fn sql_literals() {
        assert!(is_sql("SELECT id FROM vat_x WHERE a = ?"));
        assert!(is_sql("INSERT INTO t VALUES (?)"));
        assert!(is_sql("UPDATE t SET a = 1"));
        assert!(!is_sql("Оберіть рахунок"));
        assert!(!is_sql("select from"));
    }

    #[test]
    fn impurities_of_domain_files_are_counted_by_kind() {
        let input = input(
            vec![krate("mod-a")],
            &[
                (
                    "mod-a",
                    "domain/rules.rs",
                    "use engine::prelude::*;\n\
                     use std::fs;\n\
                     pub fn f(ctx: &ReadCtx<'_>) -> Date { ctx.today() }\n\
                     pub fn overdue(today: Date, due: Date) -> bool { due < today }\n\
                     pub fn g() { let n = chrono::Local::now(); println!(\"{n}\"); }\n\
                     pub fn h() { crate::queries::limits::load(); }\n\
                     use crate::{model::Card, usecases::x};\n\
                     pub use engine::stock::store::MovRow;\n\
                     const Q: &str = \"SELECT a FROM t\";\n\
                     // ctx.today() in a comment\n\
                     #[cfg(test)] mod tests { fn t(ctx: &ReadCtx) {} }\n",
                ),
                (
                    "mod-a",
                    "payroll/domain/x.rs",
                    "fn f() { crate::payroll::queries::q(); let t = std::time::SystemTime::now(); }\n",
                ),
                (
                    "mod-a",
                    "queries/limits.rs",
                    "pub fn load(ctx: &ReadCtx) {}\n",
                ),
            ],
        );
        let found = run(&input).unwrap();
        let summary: Vec<(String, Option<u64>)> =
            found.iter().map(|(k, f)| (k.clone(), f.count)).collect();
        assert_eq!(
            summary,
            vec![
                (
                    "app-layer modules/a/backend/src/domain/rules.rs".to_string(),
                    Some(2)
                ),
                (
                    "app-layer modules/a/backend/src/payroll/domain/x.rs".to_string(),
                    Some(1)
                ),
                (
                    "ctx modules/a/backend/src/domain/rules.rs".to_string(),
                    Some(3)
                ),
                (
                    "io modules/a/backend/src/domain/rules.rs".to_string(),
                    Some(2)
                ),
                (
                    "sql modules/a/backend/src/domain/rules.rs".to_string(),
                    Some(2)
                ),
                (
                    "today modules/a/backend/src/domain/rules.rs".to_string(),
                    Some(2)
                ),
                (
                    "today modules/a/backend/src/payroll/domain/x.rs".to_string(),
                    Some(1)
                ),
            ]
        );
    }
}
