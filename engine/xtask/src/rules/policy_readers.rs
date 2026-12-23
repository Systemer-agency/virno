//! `policy-readers`: an option of the accounting policy is read through its typed section
//! (`AccountingPolicy::section::<T>()`), never by a string key. `policy.extra.get("…")`,
//! `.option_in("…")`, `option_value(…)`, `module_section(…)`, `policy.flag("…")` and
//! `policy.record().get("…")` read an option that may have no field on the form and no default in
//! its metadata, so a typo silently gives the default. Zero tolerance in the product crates: the
//! policy record is private (`AccountingPolicy.extra`) and the platform has no string readers, so
//! the rule guards against their return. The owners of the reader are the policy modules of the
//! engine.

use super::{Gate, Rule, Violation, ident, str_lit};
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "policy-readers",
    guarantee: "T-POLICY",
    about: "A read of the accounting policy by a string key: policy.extra.get(…), \
            .option_in(\"…\"), option_value(…), module_section(…), policy.flag(\"…\"), \
            policy.record().get(…) outside the policy owners — the typed section \
            AccountingPolicy::section::<T>(). The product crates.",
    run,
    gate: Gate::Everywhere,
};

const OWNERS: &[&str] = &[
    "engine/crates/engine/src/accounting/policy.rs",
    "engine/crates/engine/src/accounting/policy/",
    "engine/crates/engine/src/platform/policy/",
];

/// Whether the token names the policy (a receiver `policy`, `self.policy`, `acc_policy`).
fn is_policy(t: Option<&crate::lexer::Token>) -> bool {
    ident(t).contains("policy")
}

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (_, u) in super::units(input, super::is_product) {
        if OWNERS.iter().any(|o| u.path.starts_with(o)) {
            continue;
        }
        let toks = &u.code;
        for (i, t) in toks.iter().enumerate() {
            let dot = i > 0 && toks[i - 1].is_punct('.');
            let call = toks.get(i + 1).is_some_and(|p| p.is_punct('('));
            // A call, not the definition of a function of that name.
            if !call || (i > 0 && toks[i - 1].is_ident("fn")) {
                continue;
            }
            let receiver = if dot && i >= 2 { toks.get(i - 2) } else { None };
            let what = match (dot, ident(Some(t))) {
                (true, "get")
                    if i >= 4
                        && toks[i - 2].is_ident("extra")
                        && toks[i - 3].is_punct('.')
                        && is_policy(toks.get(i - 4)) =>
                {
                    Some("policy.extra.get(…)".to_string())
                }
                // `policy.record().get(…)`: the record of the platform read by a key
                (true, "get")
                    if i >= 5
                        && toks[i - 2].is_punct(')')
                        && toks[i - 3].is_punct('(')
                        && toks[i - 4].is_ident("record")
                        && toks[i - 5].is_punct('.') =>
                {
                    Some("policy.record().get(…)".to_string())
                }
                (true, "option_in") => Some(match str_lit(toks.get(i + 2)) {
                    Some(k) => format!(".option_in(\"{k}\")"),
                    None => ".option_in(…)".to_string(),
                }),
                (true, "flag") if is_policy(receiver) => {
                    str_lit(toks.get(i + 2)).map(|k| format!("policy.flag(\"{k}\")"))
                }
                (_, name @ ("option_value" | "module_section" | "option_in" | "flag_in")) => {
                    Some(format!("{name}(…)"))
                }
                _ => None,
            };
            if let Some(what) = what {
                out.push(Violation::new(&u.path, t.line, what));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::fake::found;

    #[test]
    fn string_reads_of_the_policy() {
        let src = r#"fn f(policy: &Policy, p: &Profile, rec: &Record) {
            let n = policy.extra.get(MODULE);
            let a = p.flag("hasFixedAssets");
            let b = policy.option_in("cash.method", &["A"]);
            let typed = policy.section::<Cash>()?.method;
            let other = map.extra.get("x");
            let c = option_value(policy, "trade", "x");
            let d = policy.flag("allowNegativeStock");
            let e = rec.record().get("closing");
            let s = module_section(policy, "closing");
        }"#;
        assert_eq!(
            found(run, "mod-x", "modules/x/backend/src/a.rs", src),
            vec![
                "2 policy.extra.get(…)",
                "4 .option_in(\"cash.method\")",
                "7 option_value(…)",
                "8 policy.flag(\"allowNegativeStock\")",
                "9 policy.record().get(…)",
                "10 module_section(…)",
            ]
        );
        assert!(
            found(
                run,
                "engine",
                "engine/crates/engine/src/accounting/policy.rs",
                src
            )
            .is_empty()
        );
    }
}
