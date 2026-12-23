//! `rule-norm-reads`: a ledger rule reads a norm only through the check (`CheckCtx::norm`, or a
//! shared reader over the check as its `NormSource`) and gets a `NormOn<T>` that has the gap «не
//! задано» as a variant, which the check records as a finding of the rule. The reads that posting
//! uses (`KEY.on(ctx, date)?`, `.sourced(…)`, `.version(…)` of a norm key, `norm_str(…)`,
//! `NormOn::required()`, the posting entry of a shared reader: `Rates::on`, `YearRates::load`,
//! `EsvRates::load`, `DeadlineRules::load`, `VatRates::on`) turn a gap into an error that stops the
//! check (−32603). And `Error::internal(e)` over the text of another error (a memo of
//! `Result<_, String>`) makes «не задано» or a business refusal a defect of the program, where the
//! database is only incomplete.
//!
//! Rule code is the rule folders (`src/rules/`, `src/invariants/`, the core of the check
//! `engine/src/platform/integrity/`, `engine/src/accounting/invariants/`) and every other file with
//! an `impl … Invariant for`. The owner of the reading, `integrity/norms.rs`, is not rule code.
//! Zero tolerance.

use super::{Gate, Rule, Violation, ident};
use crate::lexer::Token;
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "rule-norm-reads",
    guarantee: "T-DATED",
    about: "In the code of the rules of the books a norm is read only through the check \
            (CheckCtx::norm, a shared reader over the check — NormOn<T>): no KEY.on / \
            .sourced / .version of a norm key, norm_str, NormOn::required, the posting entries \
            of the shared readers (Rates::on, YearRates::load, EsvRates::load, \
            DeadlineRules::load, VatRates::on), Error::internal(e) over another error.",
    run,
    gate: Gate::Everywhere,
};

/// The folders of the ledger rules.
const RULE_DIRS: &[&str] = &[
    "/src/rules/",
    "/src/invariants/",
    "/control/invariants/",
    "engine/crates/engine/src/platform/integrity/",
    "engine/crates/engine/src/accounting/invariants/",
];

/// The owner of how the check reads a norm.
const OWNERS: &[&str] = &["engine/crates/engine/src/platform/integrity/norms.rs"];

/// The posting entries of the shared readers of several norms: `Type::method(`.
const SHARED_POSTING: &[(&str, &str)] = &[
    ("Rates", "on"),
    ("YearRates", "load"),
    ("EsvRates", "load"),
    ("DeadlineRules", "load"),
    ("VatRates", "on"),
];

/// A norm key: a constant (`MIN_WAGE`, `norms::ESV_RATE`).
fn is_key(name: &str) -> bool {
    name.len() > 1
        && name.chars().any(|c| c.is_ascii_uppercase())
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// The number of arguments of the call whose `(` is at `open` (a norm is read with the reads and
/// the date, a module setting with the reads only).
fn args(toks: &[Token], open: usize) -> usize {
    let mut depth = 0usize;
    let mut count = 0;
    // Whether the argument being read has a token yet (a trailing comma starts none).
    let mut filled = false;
    for t in &toks[open..] {
        let opens = t.is_punct('(') || t.is_punct('[') || t.is_punct('{');
        let closes = t.is_punct(')') || t.is_punct(']') || t.is_punct('}');
        if opens {
            depth += 1;
            if depth == 1 {
                continue;
            }
        } else if closes {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                break;
            }
        } else if depth == 1 && t.is_punct(',') {
            if filled {
                count += 1;
            }
            filled = false;
            continue;
        }
        filled = true;
    }
    count + usize::from(filled)
}

/// The file implements a rule of the books (`impl Invariant for`, `impl … Invariant for`).
fn implements_invariant(toks: &[Token]) -> bool {
    toks.windows(2)
        .any(|w| w[0].is_ident("Invariant") && w[1].is_ident("for"))
}

fn is_rule_code(path: &str, toks: &[Token]) -> bool {
    if OWNERS.contains(&path) {
        return false;
    }
    RULE_DIRS.iter().any(|d| path.contains(d)) || implements_invariant(toks)
}

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (_, u) in super::units(input, super::is_engine_or_module) {
        let toks = &u.code;
        if !is_rule_code(&u.path, toks) {
            continue;
        }
        for (i, t) in toks.iter().enumerate() {
            let name = ident(Some(t));
            let call = toks.get(i + 1).is_some_and(|p| p.is_punct('('));
            if !call {
                continue;
            }
            let dot = i > 0 && toks[i - 1].is_punct('.');
            let path = i > 2 && toks[i - 1].is_punct(':') && toks[i - 2].is_punct(':');
            let receiver = if dot || path {
                ident(toks.get(i.saturating_sub(if dot { 2 } else { 3 })))
            } else {
                ""
            };
            let what = match name {
                "on" | "sourced" | "version"
                    if dot && is_key(receiver) && args(toks, i + 1) == 2 =>
                {
                    format!("{receiver}.{name}(…) — the reading of the posting")
                }
                "norm_str" => "norm_str(…) — the reading of the posting".to_string(),
                "required" if dot => {
                    ".required() of a NormOn — the error of the posting".to_string()
                }
                // The text of another error made internal (a memo of `Result<_, String>`) loses the
                // kind of the error («не задано», a business refusal).
                "internal"
                    if path
                        && receiver == "Error"
                        && toks.get(i + 2).is_some_and(|a| a.ident().is_some())
                        && toks.get(i + 3).is_some_and(|p| p.is_punct(')')) =>
                {
                    "Error::internal(e) — another error made internal".to_string()
                }
                m if path && SHARED_POSTING.contains(&(receiver, m)) => {
                    format!("{receiver}::{m}(…) — the posting entry of a shared reader")
                }
                _ => continue,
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
    fn the_readings_of_the_posting_in_a_rule() {
        let src = r#"impl Invariant for R {
            fn check_state(&self, ctx: &CheckCtx<'_>) -> Result<()> {
                let a = ISSUE_DAYS.on(ctx.read, d)?;
                let b = ctx.norm(ISSUE_DAYS, d)?;
                let c = Rates::on(&ctx.read, d)?;
                let e = Error::internal(e);
                let e2 = Error::internal(format!("defect"));
                let f = b.required()?;
                let g = timeline.on(d);
                let s = WINDOW_DAYS.sourced(&ctx.read)?;
                let m = MIN_WAGE.on(
                    &ctx.read,
                    d,
                )?;
                let h = Rates::read(ctx, d)?;
            }
        }"#;
        assert_eq!(
            found(run, "mod-x", "modules/x/backend/src/registers/a.rs", src),
            vec![
                "3 ISSUE_DAYS.on(…) — the reading of the posting",
                "5 Rates::on(…) — the posting entry of a shared reader",
                "6 Error::internal(e) — another error made internal",
                "8 .required() of a NormOn — the error of the posting",
                "11 MIN_WAGE.on(…) — the reading of the posting",
            ]
        );
        let posting = src.replace("impl Invariant for R", "impl Calc for R");
        assert!(found(run, "mod-x", "modules/x/backend/src/calc/a.rs", &posting).is_empty());
        assert_eq!(
            found(run, "mod-x", "modules/x/backend/src/rules/a.rs", &posting).len(),
            5
        );
    }
}
