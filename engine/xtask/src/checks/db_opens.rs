//! `db-opens`: the program opens a connection only through the opening functions of
//! `store::profile` (`open`, `open_in_memory`, `scratch`), so every connection has its profile (the
//! pragmas, the SQL functions, the authorizer, the identity, the commit guard) and none is set up
//! by hand outside them. The check counts, in the production code of every scanned crate, the path
//! `Connection::open…` (`open`, `open_with_flags`, `open_in_memory`, …) outside
//! `engine/crates/store/src/profile.rs`. The list is empty and stays so (a ban). Key: file, count.

use crate::ratchet::{Findings, count};
use crate::workspace::Input;

/// The one file that opens connections.
const OPENER: &str = "engine/crates/store/src/profile.rs";

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    for units in input.sources.values() {
        for u in units.iter().filter(|u| u.path != OPENER) {
            for w in u.code.windows(4) {
                let opens = w[0].is_ident("Connection")
                    && w[1].is_punct(':')
                    && w[2].is_punct(':')
                    && matches!(&w[3].tok, crate::lexer::Tok::Ident(f) if f.starts_with("open"));
                if opens {
                    count(&mut out, &u.path, format!("{}:{}", u.path, w[0].line));
                }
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
    fn an_open_outside_the_profile_is_found() {
        let open = "fn f(p: &Path) { let c = rusqlite::Connection::open_with_flags(p, F).unwrap(); let m = Connection::open_in_memory(); }\n#[cfg(test)]\nmod t { fn g() { let _ = Connection::open_in_memory(); } }";
        let input = fake::input(
            vec![fake::krate("store"), fake::krate("server")],
            &[
                ("store", "profile.rs", open),
                ("server", "backups.rs", open),
            ],
        );
        let found = run(&input).unwrap();
        assert_eq!(
            found.keys().collect::<Vec<_>>(),
            ["engine/crates/server/src/backups.rs"]
        );
        assert_eq!(found["engine/crates/server/src/backups.rs"].count, Some(2));
    }
}
