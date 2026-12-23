//! `coupling-enum-code`: the `enum-code` kind of module coupling, that is, a string literal equal
//! to the code of an enum value (`#[value(code = "…")]`) that **another** module declares.
//! `coupling` sees the codes of documents, catalogs, registers and methods, but not those of enum
//! values, so it misses a module that parses the operation codes of another one (such as the `Op`
//! codes of `mod-cash`). The port is a typed boundary (a role, a closed enum that the owner
//! exposes). A code declared by the module itself, or by the engine, is not a violation; a literal
//! inside an attribute is metadata. Reads the `mod-*` crates.

use std::collections::{BTreeMap, BTreeSet};

use super::{Gate, Pending, Rule, Violation, Z6, in_attribute, str_lit};
use crate::lexer::Token;
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "coupling-enum-code",
    guarantee: "T-PORTS",
    about: "In a mod-* crate, a string literal equal to the code of an enum value \
            (#[value(code = \"…\")]) that another module declares and neither the module itself \
            nor the engine does — a typed port.",
    run,
    gate: Gate::AllBut(PENDING),
};

const PENDING: &[Pending] = &[Pending::zone("modules/fop/backend/", Z6)];

/// The codes a file declares: `#[value(code = "…")]` of an enum; `PartyRole::new("…", …)`, a party
/// role that a module declares itself (`engine::meta::PartyRole`); and the arms of a hand-written
/// `fn code(self) -> &'static str { match self { X => "…" } }` (the `Op` operations of `mod-cash`:
/// `"VAT_ACCOUNT_TOPUP"`).
pub fn declared(toks: &[Token]) -> Vec<String> {
    let mut out = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        if t.is_ident("fn")
            && toks.get(i + 1).is_some_and(|n| n.is_ident("code"))
            && let Some(open) =
                (i + 2..toks.len()).find(|&j| toks[j].is_punct('{') || toks[j].is_punct(';'))
            && toks[open].is_punct('{')
        {
            let close = super::close_of(toks, open);
            for j in open..close {
                if toks[j].is_punct('=')
                    && toks.get(j + 1).is_some_and(|g| g.is_punct('>'))
                    && let Some(code) = str_lit(toks.get(j + 2))
                {
                    out.push(code.to_string());
                }
            }
        }
        if t.is_ident("value")
            && toks.get(i + 1).is_some_and(|p| p.is_punct('('))
            && toks.get(i + 2).is_some_and(|p| p.is_ident("code"))
            && toks.get(i + 3).is_some_and(|p| p.is_punct('='))
            && let Some(code) = str_lit(toks.get(i + 4))
        {
            out.push(code.to_string());
        }
        if t.is_ident("PartyRole")
            && toks.get(i + 1).is_some_and(|p| p.is_punct(':'))
            && toks.get(i + 2).is_some_and(|p| p.is_punct(':'))
            && toks.get(i + 3).is_some_and(|p| p.is_ident("new"))
            && toks.get(i + 4).is_some_and(|p| p.is_punct('('))
            && let Some(code) = str_lit(toks.get(i + 5))
        {
            out.push(code.to_string());
        }
    }
    out
}

/// A code worth the check: UPPER_SNAKE of three characters or more (two-letter codes are too
/// often common words of the data).
fn checked(code: &str) -> bool {
    code.len() >= 3 && super::string_code_match::is_code(code) && !dps_form(code)
}

/// A ДПС form code (`J0901107`, `F0103407`: a letter and seven digits, наказ ДПС про формати
/// електронних документів). It is a code from the state register of forms that a module fills, not
/// a value of an enum that the module invented, so naming it in another module (the annexes of the
/// profit tax return list the forms of the financial statements) is no coupling of their enums.
fn dps_form(code: &str) -> bool {
    let b = code.as_bytes();
    b.len() == 8 && matches!(b[0], b'J' | b'F') && b[1..].iter().all(u8::is_ascii_digit)
}

pub fn run(input: &Input) -> Vec<Violation> {
    // Code → crates that declare it.
    let mut owners: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
    for (krate, u) in super::units(input, |k| k == "engine" || k.starts_with("mod-")) {
        for code in declared(&u.code) {
            owners.entry(code).or_default().insert(krate);
        }
    }
    let mut out = Vec::new();
    for (krate, u) in super::units(input, |k| k.starts_with("mod-")) {
        let attr = in_attribute(&u.code);
        for (i, t) in u.code.iter().enumerate() {
            let Some(s) = str_lit(Some(t)) else { continue };
            if attr[i] || !checked(s) {
                continue;
            }
            let Some(by) = owners.get(s) else { continue };
            if by.contains(krate) || by.contains("engine") {
                continue;
            }
            let list: Vec<&str> = by.iter().copied().collect();
            out.push(Violation::new(
                &u.path,
                t.line,
                format!("\"{s}\" of {}", list.join(", ")),
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::fake::input;

    #[test]
    fn a_role_a_module_declares_is_its_own_code() {
        let trade = r#"enum A { #[value(code = "DEBTOR")] Debtor }"#;
        let closing =
            r#"pub const DEBTOR: PartyRole = PartyRole::new("DEBTOR", "Дебітор", "НП(С)БО 10");"#;
        let got = run(&input(&[
            ("mod-trade", "modules/trade/backend/src/a.rs", trade),
            (
                "mod-closing",
                "modules/closing/backend/src/roles.rs",
                closing,
            ),
        ]));
        assert!(got.is_empty(), "{got:?}");
    }

    /// The codes of a hand-written `fn code` of an enum (`mod-cash` `Op`) are declared codes too.
    #[test]
    fn the_arms_of_a_hand_written_code_fn() {
        let cash = r#"impl Op { pub fn code(self) -> &'static str { match self {
            Op::VatAccountTopup => "VAT_ACCOUNT_TOPUP", Op::Other => "OTHER_CODE" } }
            pub fn label(self) -> &'static str { match self { Op::VatAccountTopup => "NOT_A_CODE" } } }"#;
        let vat = r#"fn f(op: &str) -> bool { op == "VAT_ACCOUNT_TOPUP" || op == "NOT_A_CODE" }"#;
        let own = r#"impl K { fn code(self) -> &'static str { match self { K::A => "OTHER_CODE" } } }
            fn g() { let _ = "OTHER_CODE"; }"#;
        let got: Vec<String> = run(&input(&[
            ("mod-cash", "modules/cash/backend/src/ops.rs", cash),
            ("mod-vat", "modules/vat/backend/src/a.rs", vat),
            ("mod-trade", "modules/trade/backend/src/k.rs", own),
        ]))
        .into_iter()
        .map(|v| format!("{} {} {}", v.path, v.line, v.what))
        .collect();
        assert_eq!(
            got,
            vec!["modules/vat/backend/src/a.rs 1 \"VAT_ACCOUNT_TOPUP\" of mod-cash"]
        );
    }

    /// A ДПС form code that another module fills is a code from the register of forms.
    #[test]
    fn a_code_of_a_dps_form_is_not_an_enum_code() {
        let statements = r#"impl Form { fn code(self) -> &'static str { match self { Form::Small => "J0901107" } } }"#;
        let closing = r#"pub const J0901107: &str = "J0901107";"#;
        let got = run(&input(&[
            (
                "mod-statements",
                "modules/statements/backend/src/f.rs",
                statements,
            ),
            ("mod-closing", "modules/closing/backend/src/r.rs", closing),
        ]));
        assert!(got.is_empty(), "{got:?}");
    }

    /// The exception covers exactly the format of a ДПС form code (J/F, seven digits): a module's
    /// enum code that only looks like one (another letter, another length, letters among the
    /// digits) is still a coupling.
    #[test]
    fn only_the_format_of_a_dps_form_is_excepted() {
        let codes = ["K0901107", "J090110", "J09011070", "J09A1107", "JX901107"];
        let decl = codes
            .iter()
            .enumerate()
            .map(|(i, c)| format!("#[value(code = \"{c}\")] V{i},"))
            .collect::<String>();
        let statements = format!("enum E {{ {decl} }}");
        let uses = codes
            .iter()
            .map(|c| format!("let _ = \"{c}\";"))
            .collect::<String>();
        let closing = format!("fn f() {{ {uses} }}");
        let got = run(&input(&[
            (
                "mod-statements",
                "modules/statements/backend/src/f.rs",
                &statements,
            ),
            ("mod-closing", "modules/closing/backend/src/r.rs", &closing),
        ]));
        assert_eq!(got.len(), codes.len(), "{got:?}");
    }

    #[test]
    fn the_code_of_another_module() {
        let cash = r#"enum Op { #[value(code = "CUSTOMER_PAYMENT")] Customer, #[value(code = "OTHER")] Other }"#;
        let fop = r#"fn classify(op: &str) { if op == "CUSTOMER_PAYMENT" {} if op == "OTHER" {} }
            enum Own { #[value(code = "OTHER")] Other }"#;
        let engine = r#"enum E { #[value(code = "SHARED_CODE")] S }"#;
        let trade = r#"fn f() { let a = "SHARED_CODE"; }"#;
        let got: Vec<String> = run(&input(&[
            ("mod-cash", "modules/cash/backend/src/op.rs", cash),
            ("mod-fop", "modules/fop/backend/src/classify.rs", fop),
            ("engine", "engine/crates/engine/src/e.rs", engine),
            ("mod-trade", "modules/trade/backend/src/a.rs", trade),
        ]))
        .into_iter()
        .map(|v| format!("{} {} {}", v.path, v.line, v.what))
        .collect();
        assert_eq!(
            got,
            vec!["modules/fop/backend/src/classify.rs 1 \"CUSTOMER_PAYMENT\" of mod-cash"]
        );
    }
}
