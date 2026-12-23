//! `disallowed-methods`: old paths that a typed one replaced. A path is written into
//! `disallowed-methods` of `clippy.toml` as soon as it has no call left outside its owner (then the
//! compiler is the gate; the owner place declares
//! `#[expect(clippy::disallowed_methods, reason = "…")]`). Until then this rule reports the calls
//! by place:
//!
//! - `Rate::new` — a currency rate is a `FxRate` (checked > 0, with its currency);
//! - `vat_from_gross` — `GrossAmount::split_vat(rate, rounding)`;
//! - `Utc::now`, `Local::now`, `SystemTime::now` — the clock of the application (`App::now`,
//!   `ctx.now()`, `kernel::business_time`), which a test can stop;
//! - `ZipArchive::new` — `read_zip` with its limits;
//! - `Account::new` of the typed accounts — `Account::parse` / `acc::*`;
//! - `GlEntry::new` — the typed entry of the chart;
//! - `prepare_cached` of a writing statement (`INSERT`, `UPDATE`, `DELETE`, `REPLACE`).
//!
//! A call inside an item or a statement with `#[expect(clippy::disallowed_methods` (a declared
//! owner place) is not counted. Applies to the product crates.

use super::{Gate, Pending, Rule, Violation, ident, is_path_sep, str_lit};
use crate::lexer::Token;
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "disallowed-methods",
    guarantee: "T-MONEY, T-ACC, T-DATED",
    about: "A call of an old path a type replaced — Rate::new, vat_from_gross, Utc::now, \
            Local::now, SystemTime::now, ZipArchive::new, Account::new, GlEntry::new, \
            prepare_cached of a writing statement — outside its owner and an \
            #[expect(clippy::disallowed_methods, reason)]; goes to clippy.toml when its calls \
            are gone. The product crates.",
    run,
    gate: Gate::AllBut(PENDING),
};

const PENDING: &[Pending] = &[];

/// `(type, function, owner path prefixes)`.
const PATHS: &[(&str, &str, &[&str])] = &[
    ("Rate", "new", &["engine/crates/kernel/"]),
    (
        "",
        "vat_from_gross",
        &["engine/crates/kernel/src/number.rs"],
    ),
    (
        "Utc",
        "now",
        &[
            "engine/crates/kernel/src/business_time.rs",
            "engine/crates/engine/src/platform/app/",
            // `Stamp::now`: the machine clock for a service that has no application.
            "engine/crates/engine/src/platform/stamp.rs",
        ],
    ),
    (
        "Local",
        "now",
        &[
            "engine/crates/kernel/src/business_time.rs",
            // The time zone of the server machine, for the lines of its log and the names of
            // backups.
            "engine/crates/server/src/clock.rs",
        ],
    ),
    (
        "SystemTime",
        "now",
        &[
            "engine/crates/kernel/src/business_time.rs",
            // `unix_now`: the seconds of the sealed values of a channel (the contract crate
            // depends on no workspace crate, so on no clock of the engine)
            "engine/crates/channel/src/signer.rs",
        ],
    ),
    ("ZipArchive", "new", &["engine/crates/regforms/src/zip.rs"]),
    (
        "Account",
        "new",
        &[
            "engine/crates/engine/src/accounting/chart/",
            "engine/crates/engine/src/platform/typed/value.rs",
        ],
    ),
    (
        "GlEntry",
        "new",
        &[
            "engine/crates/engine/src/accounting/chart/",
            "engine/crates/engine/src/platform/ledger/",
        ],
    ),
];

/// The call of a disallowed path at `toks[i]` (the function name), if any.
fn call_at(
    toks: &[Token],
    i: usize,
) -> Option<(&'static str, &'static str, &'static [&'static str])> {
    let f = ident(toks.get(i));
    let called = toks.get(i + 1).is_some_and(|t| t.is_punct('('));
    for (ty, func, owners) in PATHS {
        if f != *func {
            continue;
        }
        if ty.is_empty() {
            let not_def = i == 0 || !toks[i - 1].is_ident("fn");
            if called && not_def {
                return Some((ty, func, owners));
            }
        } else if i >= 3 && is_path_sep(toks, i - 2) && ident(toks.get(i - 3)) == *ty {
            // `Utc::now` is also passed as a function (`unwrap_or_else(Utc::now)`).
            return Some((ty, func, owners));
        }
    }
    if f == "prepare_cached" && called && i > 0 && toks[i - 1].is_punct('.') {
        let writes = str_lit(toks.get(i + 2)).is_some_and(|sql| {
            let up = sql.trim_start().to_uppercase();
            ["INSERT", "UPDATE", "DELETE", "REPLACE"]
                .iter()
                .any(|w| up.starts_with(w))
        });
        if writes {
            return Some(("", "prepare_cached", &[]));
        }
    }
    None
}

/// Whether the call at `toks[i]` is under `#[expect(clippy::disallowed_methods…)]`: on its
/// statement, or on the header of a block that encloses it (a `fn`, an `impl`, a `mod`).
fn declared(toks: &[Token], i: usize) -> bool {
    let boundary = |t: &Token| t.is_punct(';') || t.is_punct('{') || t.is_punct('}');
    // The start of the statement.
    let mut j = i;
    let mut depth = 0i32;
    while j > 0 {
        let t = &toks[j - 1];
        if t.is_punct(')') || t.is_punct(']') {
            depth += 1;
        } else if t.is_punct('(') || t.is_punct('[') {
            depth -= 1;
        } else if depth <= 0 && boundary(t) {
            break;
        }
        j -= 1;
    }
    if expect_at(toks, j) {
        return true;
    }
    // The headers of the enclosing blocks.
    let mut braces = 0usize;
    let mut k = i;
    while k > 0 {
        k -= 1;
        if toks[k].is_punct('}') {
            braces += 1;
        } else if toks[k].is_punct('{') {
            if braces > 0 {
                braces -= 1;
                continue;
            }
            let mut m = k;
            while m > 0 && !boundary(&toks[m - 1]) {
                m -= 1;
            }
            if expect_at(toks, m) {
                return true;
            }
        }
    }
    false
}

/// `#[expect(… disallowed_methods …)]` among the attributes at `toks[s..]`.
fn expect_at(toks: &[Token], s: usize) -> bool {
    let mut k = s;
    while toks.get(k).is_some_and(|t| t.is_punct('#'))
        && toks.get(k + 1).is_some_and(|t| t.is_punct('['))
    {
        let end = super::close_of(toks, k + 1);
        let attr = &toks[k..end.min(toks.len())];
        if attr.iter().any(|t| t.is_ident("expect"))
            && attr.iter().any(|t| t.is_ident("disallowed_methods"))
        {
            return true;
        }
        k = end + 1;
    }
    false
}

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (_, u) in super::units(input, super::is_product) {
        let toks = &u.code;
        for (i, t) in toks.iter().enumerate() {
            let Some((ty, func, owners)) = call_at(toks, i) else {
                continue;
            };
            if owners.iter().any(|o| u.path.starts_with(o)) || declared(toks, i) {
                continue;
            }
            let name = if ty.is_empty() {
                func.to_string()
            } else {
                format!("{ty}::{func}")
            };
            out.push(Violation::new(&u.path, t.line, name));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::fake::found;

    #[test]
    fn old_paths_outside_their_owners() {
        let src = r#"fn f(conn: &Connection) {
            let r = Rate::new(dec!(41.5));
            let now = chrono::Utc::now();
            let v = kernel::vat_from_gross(a, r);
            let at = self.now.unwrap_or_else(Utc::now);
            conn.prepare_cached("INSERT INTO t VALUES (?1)")?;
            conn.prepare_cached("SELECT 1")?;
            let a = typed::Account::new("631");
            #[expect(clippy::disallowed_methods, reason = "the owner of the clock")]
            let owned = Utc::now();
        }
        #[expect(clippy::disallowed_methods, reason = "the reader of the zip")]
        fn read_zip() { let z = ZipArchive::new(r); }"#;
        assert_eq!(
            found(run, "mod-x", "modules/x/backend/src/a.rs", src),
            vec![
                "2 Rate::new",
                "3 Utc::now",
                "4 vat_from_gross",
                "5 Utc::now",
                "6 prepare_cached",
                "8 Account::new"
            ]
        );
        assert!(
            found(
                run,
                "kernel",
                "engine/crates/kernel/src/business_time.rs",
                "fn now() { Utc::now() }"
            )
            .is_empty()
        );
    }
}
