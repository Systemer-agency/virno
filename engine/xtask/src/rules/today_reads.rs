//! `today-reads` («`ctx.today()` у розрахунках»): the accounting reads a dated fact (a norm, the
//! tax status, the policy, the card of an organization, the term of a contract) on the date of the
//! operation (the date of the document, the end of the period), never on the server's today.
//! `today()` given as the date of a call (`norm.on(ctx, ctx.today())`,
//! `HrPolicy::for_org(ctx, &org, ctx.app().today())`, `with_status_on(ctx, org, ctx.today(), …)`)
//! or as the default of an empty date (`date.unwrap_or_else(|| ctx.today())`, for example in a
//! payment schedule) makes the same document give different figures tomorrow.
//!
//! Not in this class: a comparison with today (a guard «the month has not begun»,
//! `period.first_day() <= ctx.today()`), a clamp (`.max(ctx.today())`), the text of a message
//! (`format_date_ua(ctx.today())`), today bound to a name (`let today = …`, then compared), and the
//! end of the area of an integrity check that has none (`area.to.unwrap_or_else(|| …today())`: a
//! check of the books as they are now). The views of «now» are outside the scope: `usecases/` and
//! `queries/` (a reading method takes the date of the user, and today when none is given),
//! `reports/`, `review/` (overdue against today), `erpn/` (the current state of a registration),
//! `setup/`, the demo.
//!
//! A view of «now» outside those folders (the card of an organization that shows today's status, a
//! reading method without a date, the guard «the month has begun» passed down) declares itself at
//! its place with `// now: <why>` on the line or in the comment lines right above it: a declaration
//! with its reason at the owner, never a list.
//!
//! Reads the production units of `mod-*` and `engine::accounting`.

use super::{Gate, Pending, Rule, Violation, Z4, Z5, Z6, ident};
use crate::lexer::Token;
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "today-reads",
    guarantee: "T-DATED",
    about: "In the accounting (mod-*, engine::accounting; not usecases/, queries/, reports/, \
            review/, erpn/, setup/, the demo), the server's today given as the date of a call \
            (`norm.on(ctx, ctx.today())`) or as the default of an empty date \
            (`unwrap_or_else(|| ctx.today())`) — the date of the operation.",
    run,
    gate: Gate::AllBut(PENDING),
};

const PENDING: &[Pending] = &[
    Pending::zone("modules/assets/backend/", Z6),
    Pending::zone("modules/finance/backend/", Z6),
    Pending::zone("modules/localtax/backend/", Z6),
    Pending::zone("modules/payroll/backend/", Z4),
    Pending::zone("modules/vat/backend/", Z5),
];

/// The folders that hold views of «now» (see the module comment).
const VIEWS: &[&str] = &[
    "usecases", "queries", "reports", "review", "erpn", "setup", "demo", "tests",
];

/// Calls in which a `today` argument is not the date of a read: a clamp, a comparison, a message.
const NEUTRAL: &[&str] = &[
    "max",
    "min",
    "cmp",
    "partial_cmp",
    "format_date_ua",
    "format_date",
    "push",
    "eq",
    // A part of today for a guard (`year(&today)`: a year not later than the next one).
    "year",
    "month",
];

/// The marker that declares a view of «now» at its place (see the module comment).
const NOW_MARK: &str = "// now:";

/// Calls that give an empty date a default.
const DEFAULTS: &[&str] = &["unwrap_or_else", "unwrap_or", "map_or_else", "map_or"];

fn in_scope(krate: &str, path: &str) -> bool {
    let accounting =
        krate.starts_with("mod-") || path.starts_with("engine/crates/engine/src/accounting/");
    accounting
        && !super::is_demo(path)
        && !path
            .split('/')
            .any(|seg| VIEWS.contains(&seg.trim_end_matches(".rs")))
}

/// The name of the call whose argument list holds `toks[i]` directly (the nearest unclosed `(`
/// preceded by an identifier, or `>` of a turbofish), stopping at `;`, `{` and `}`; `None`
/// when `toks[i]` is not inside the arguments of a call.
fn enclosing_call(toks: &[Token], i: usize) -> Option<&str> {
    let mut depth = 0usize;
    let mut k = i;
    while k > 0 {
        k -= 1;
        let t = &toks[k];
        if t.is_punct(')') || t.is_punct(']') {
            depth += 1;
        } else if t.is_punct('[') {
            depth = depth.saturating_sub(1);
        } else if t.is_punct('(') {
            if depth == 0 {
                let name = ident(toks.get(k.wrapping_sub(1)));
                return (k > 0 && !name.is_empty()).then_some(name);
            }
            depth -= 1;
        } else if depth == 0 && (t.is_punct(';') || t.is_punct('{') || t.is_punct('}')) {
            return None;
        }
    }
    None
}

/// `area.to.unwrap_or_else(|| ….today())`: the value that gets the default is the end of the area
/// of a check.
fn area_end(toks: &[Token], i: usize) -> bool {
    // Back to the `(` of the default, then `area . to . unwrap_or_else`.
    let mut k = i;
    while k > 0 && !toks[k].is_punct('(') {
        k -= 1;
    }
    k >= 5
        && DEFAULTS.contains(&ident(toks.get(k - 1)))
        && toks[k - 2].is_punct('.')
        && ident(toks.get(k - 3)) == "to"
        && toks[k - 4].is_punct('.')
        && ident(toks.get(k - 5)) == "area"
}

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (krate, u) in super::units(input, super::is_engine_or_module) {
        if !in_scope(krate, &u.path) {
            continue;
        }
        let toks = &u.code;
        for (i, t) in toks.iter().enumerate() {
            // `.today()`
            let call = t.is_ident("today")
                && i > 0
                && toks[i - 1].is_punct('.')
                && toks.get(i + 1).is_some_and(|p| p.is_punct('('))
                && toks.get(i + 2).is_some_and(|p| p.is_punct(')'));
            if !call {
                continue;
            }
            let Some(callee) = enclosing_call(toks, i) else {
                continue;
            };
            if NEUTRAL.contains(&callee) || area_end(toks, i) {
                continue;
            }
            let declared = crate::checks::silent_fallbacks::marked(&u.text, t.line, |l| {
                l.split_once(NOW_MARK)
                    .is_some_and(|(_, why)| !why.trim().is_empty())
            });
            if declared {
                continue;
            }
            let what = if DEFAULTS.contains(&callee) {
                "today() as the default of an empty date".to_string()
            } else {
                format!("today() as the date of {callee}(…)")
            };
            out.push(Violation::new(&u.path, t.line, what));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::fake::found;

    #[test]
    fn a_view_of_now_declared_at_its_place() {
        let src = "fn card(ctx: &Ctx, org: &Id) {
            // now: the card shows the status on today
            let s = dated_status(ctx, org, ctx.today());
            let b = balance(p.date.unwrap_or_else(|| ctx.today())); // now: a read without a date
            // now:
            let c = dated_status(ctx, org, ctx.today());
        }";
        assert_eq!(
            found(run, "mod-x", "modules/x/backend/src/documents/a.rs", src),
            vec!["6 today() as the date of dated_status(…)"]
        );
    }

    #[test]
    fn a_dated_read_on_today() {
        let src = r#"fn post(ctx: &Ctx, doc: &Doc) {
            let h = norms::WEEK.on(ctx, ctx.app().today())?;
            let d = doc.date.unwrap_or_else(|| ctx.today());
            if period.first_day() <= ctx.today() {}
            let drawn = invoice.date.max(self.ctx.today());
            let msg = format_date_ua(ctx.today());
            let today = ctx.today();
            let p = HrPolicy::for_org(ctx, &org, today);
            let end = area.to.unwrap_or_else(|| ctx.read.today());
            let draft = Draft { date: Some(ctx.today()) };
        }"#;
        assert_eq!(
            found(run, "mod-x", "modules/x/backend/src/documents/a.rs", src),
            vec![
                "2 today() as the date of on(…)",
                "3 today() as the default of an empty date",
                "10 today() as the date of Some(…)"
            ]
        );
        assert!(found(run, "mod-x", "modules/x/backend/src/usecases/a.rs", src).is_empty());
        assert!(found(run, "mod-x", "modules/x/backend/src/queries/list.rs", src).is_empty());
        assert!(found(run, "engine", "engine/crates/engine/src/platform/a.rs", src).is_empty());
    }
}
