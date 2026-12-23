//! `print-literals`: the print forms take the details of a party and the accounts from their typed
//! sources, not from a literal in the template:
//!
//! - «ЄДРПОУ» / «Код за ЄДРПОУ» is written by the party helper (`Party` of
//!   `engine::accounting::print_party`, `party` / the head of an act in `print/typ/lib.typ`), which
//!   knows that a ФОП has a РНОКПП and not an ЄДРПОУ; a template or print code that writes it
//!   itself is a violation;
//! - «Дт 631» / «Кт 311» with an account number in the text of a template or in a literal of the
//!   print code is an account as text: the account comes from the entry;
//! - «Дт {}» / «Кт {dr}», a `format!` placeholder after the side in a literal of the print code (or
//!   «Дт #…» in a template), and a field `accounts: &'static str` are a correspondence put together
//!   outside the primitive `print::correspondence`, which alone builds it from the entries of the
//!   document; no exceptions;
//! - `.normalize()` on a number inside a `format!` with Cyrillic text formats a figure for the
//!   accountant past the formatting of the print (`format_amount_ua`).
//!
//! Reads the templates `**/templates/**.typ`, `engine/crates/print/typ/` and the print code (a path
//! with a `print` folder, the crate `print`).

use super::{Gate, Pending, Rule, Violation, ident};
use crate::lexer::Tok;
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "print-literals",
    guarantee: "T-ACC",
    about: "In the templates (.typ) and the print code: «ЄДРПОУ» outside the helper of a party \
            (print/typ/lib.typ, engine::accounting::print_party), «Дт NNN» / «Кт NNN» as text, \
            the kind of a party compared in a template, \
            «Дт {…}» / «Кт {…}» and a field `accounts: &'static str` outside \
            print::correspondence, .normalize() inside a format! with Cyrillic.",
    run,
    gate: Gate::AllBut(PENDING),
};

const PENDING: &[Pending] = &[];

const PARTY_OWNERS: &[&str] = &[
    "engine/crates/print/typ/lib.typ",
    "engine/crates/engine/src/accounting/print_party.rs",
];

/// The primitive that alone writes a correspondence of accounts, from the entries of the
/// document.
const CORRESPONDENCE_OWNER: &str = "engine/crates/print/src/correspondence.rs";

/// The names of a field or a binding that holds a correspondence of accounts.
const ACCOUNT_FIELDS: &[&str] = &["account", "accounts", "correspondence"];

/// A file of the print code.
pub fn is_print_code(path: &str) -> bool {
    path.starts_with("engine/crates/print/") || path.split('/').any(|s| s == "print")
}

/// `val(p, "kind") == "NONRESIDENT"` in a template compares the kind of a party by its code. A
/// template takes the meaning of the kind from the data that the print code gives (`codeLabel` and
/// the captions of `engine::Party`) and never decides it itself.
pub fn kind_compared(line: &str) -> bool {
    line.contains("\"kind\")") && (line.contains("==") || line.contains("!="))
}

/// «Дт 631», «Кт 3311» in a text: the positions (byte offsets are not needed, a count is).
pub fn account_as_text(text: &str) -> usize {
    let mut n = 0;
    for side in ["Дт", "Кт"] {
        let mut rest = text;
        while let Some(pos) = rest.find(side) {
            let after = &rest[pos + side.len()..];
            let digits: String = after
                .trim_start_matches([' ', '\u{a0}'])
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            let boundary_before = rest[..pos]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphanumeric());
            if (2..=4).contains(&digits.len()) && boundary_before {
                n += 1;
            }
            rest = after;
        }
    }
    n
}

/// Counts the sides of a correspondence put together from values outside the primitive: «Дт {}»,
/// «Кт {dr}» in a literal (a `format!` placeholder after the side) and «Дт #d.dr» in a template (a
/// Typst interpolation).
pub fn side_with_placeholder(text: &str, mark: char) -> usize {
    let mut n = 0;
    for side in ["Дт", "Кт"] {
        let mut rest = text;
        while let Some(pos) = rest.find(side) {
            let after = &rest[pos + side.len()..];
            let boundary_before = rest[..pos]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphanumeric());
            let next = after.trim_start_matches([' ', '\u{a0}']).chars().next();
            if boundary_before && next == Some(mark) {
                n += 1;
            }
            rest = after;
        }
    }
    n
}

fn has_cyrillic(s: &str) -> bool {
    s.chars().any(|c| ('\u{400}'..='\u{4ff}').contains(&c))
}

/// The marker for text of a statutory form that names the code itself (a footnote from the order
/// that approves the form, a register column that holds either code): `// form-text: <why>` on the
/// line or in the comment lines right above it. Such text is not a detail of a party, so the party
/// helper does not write it. Only for «ЄДРПОУ»; an account as text has no exception.
pub const FORM_TEXT: &str = "// form-text:";

fn form_text(text: &str, line: u32) -> bool {
    crate::checks::silent_fallbacks::marked(text, line, |l| {
        l.split_once(FORM_TEXT)
            .is_some_and(|(_, why)| crate::checks::silent_fallbacks::has_reason(why))
    })
}

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (path, text) in &input.templates {
        let owner = PARTY_OWNERS.contains(&path.as_str());
        for (n, line) in text.lines().enumerate() {
            let line_no = u32::try_from(n + 1).unwrap_or(u32::MAX);
            if line.trim_start().starts_with("//") {
                continue;
            }
            if !owner && line.contains("ЄДРПОУ") && !form_text(text, line_no) {
                out.push(Violation::new(
                    path,
                    line_no,
                    "«ЄДРПОУ» outside the helper of a party",
                ));
            }
            for _ in 0..account_as_text(line) {
                out.push(Violation::new(path, line_no, "«Дт/Кт NNN» as text"));
            }
            if kind_compared(line) {
                out.push(Violation::new(
                    path,
                    line_no,
                    "the kind of a party compared in a template",
                ));
            }
            for _ in 0..side_with_placeholder(line, '#') {
                out.push(Violation::new(
                    path,
                    line_no,
                    "«Дт/Кт #…» outside print::correspondence",
                ));
            }
        }
    }
    for (_, u) in super::units(input, super::is_product) {
        if !is_print_code(&u.path) {
            continue;
        }
        let owner = PARTY_OWNERS.contains(&u.path.as_str());
        let toks = &u.code;
        let attr = super::in_attribute(toks);
        for (i, t) in toks.iter().enumerate() {
            if let Tok::Str(s) = &t.tok {
                if attr[i] {
                    continue;
                }
                if !owner && s.contains("ЄДРПОУ") && !form_text(&u.text, t.line) {
                    out.push(Violation::new(
                        &u.path,
                        t.line,
                        "«ЄДРПОУ» outside the helper of a party",
                    ));
                }
                for _ in 0..account_as_text(s) {
                    out.push(Violation::new(&u.path, t.line, "«Дт/Кт NNN» as text"));
                }
                if u.path != CORRESPONDENCE_OWNER {
                    for _ in 0..side_with_placeholder(s, '{') {
                        out.push(Violation::new(
                            &u.path,
                            t.line,
                            "«Дт/Кт {…}» outside print::correspondence",
                        ));
                    }
                }
            }
            if ACCOUNT_FIELDS.iter().any(|f| t.is_ident(f))
                && toks.get(i + 1).is_some_and(|p| p.is_punct(':'))
                && toks.get(i + 2).is_some_and(|p| p.is_punct('&'))
            {
                // `&'static str`: the lifetime is `Other` for the lexer
                if toks.get(i + 3).is_some_and(|p| p.tok == Tok::Other)
                    && toks.get(i + 4).is_some_and(|p| p.is_ident("str"))
                {
                    out.push(Violation::new(
                        &u.path,
                        t.line,
                        "an account as `&'static str` outside print::correspondence",
                    ));
                }
            }
            if t.is_ident("format")
                && toks.get(i + 1).is_some_and(|p| p.is_punct('!'))
                && toks.get(i + 2).is_some_and(|p| p.is_punct('('))
            {
                let close = super::close_of(toks, i + 2);
                let cyr =
                    matches!(toks.get(i + 3).map(|t| &t.tok), Some(Tok::Str(s)) if has_cyrillic(s));
                let normalize = (i + 3..close)
                    .any(|k| ident(toks.get(k)) == "normalize" && toks[k - 1].is_punct('.'));
                if cyr && normalize {
                    out.push(Violation::new(
                        &u.path,
                        t.line,
                        ".normalize() in a format! for the accountant",
                    ));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {

    #[test]
    fn the_text_of_a_form_declared_at_its_place() {
        let text = "// form-text: the footnote of the order\nlet a = \"код ЄДРПОУ\";\nlet b = \"код ЄДРПОУ\";\n";
        assert!(form_text(text, 2));
        assert!(!form_text(text, 3));
    }

    use super::*;
    use crate::rules::fake::input;

    #[test]
    fn literals_of_the_print() {
        let mut inp = input(&[
            (
                "mod-x",
                "modules/x/backend/src/print/act.rs",
                r#"fn f() {
                let a = "Код за ЄДРПОУ";
                let b = format!("Дт {} Кт {}", dr, cr);
                let c = "Списано: Дт 201 Кт 631";
                let d = format!("Ставка {} %", rate.normalize());
                let e = format!("{}", rate.normalize());
                let g = format!("Дт {dr} — Кт{}", cr);
            }
            struct D { accounts: &'static str, account: &str, title: &'static str }"#,
            ),
            (
                "print",
                "engine/crates/print/src/correspondence.rs",
                r#"fn codes(p: &Pair) -> String { format!("Дт {} Кт {}", p.dr, p.cr) }"#,
            ),
        ]);
        inp.templates = vec![
            (
                "modules/x/backend/templates/x.typ".into(),
                "#let a = [Код за ЄДРПОУ]\n// ЄДРПОУ in a comment\n[Дт 361]\n[Дт #d.dr Кт #d.cr]"
                    .into(),
            ),
            (
                "engine/crates/print/typ/lib.typ".into(),
                "[код за ЄДРПОУ]\n#if val(p, \"kind\") == \"FOP\" [x]".into(),
            ),
        ];
        let got: Vec<String> = run(&inp)
            .into_iter()
            .map(|v| format!("{} {} {}", v.path, v.line, v.what))
            .collect();
        assert_eq!(
            got,
            vec![
                "modules/x/backend/templates/x.typ 1 «ЄДРПОУ» outside the helper of a party",
                "modules/x/backend/templates/x.typ 3 «Дт/Кт NNN» as text",
                "modules/x/backend/templates/x.typ 4 «Дт/Кт #…» outside print::correspondence",
                "modules/x/backend/templates/x.typ 4 «Дт/Кт #…» outside print::correspondence",
                "engine/crates/print/typ/lib.typ 2 the kind of a party compared in a template",
                "modules/x/backend/src/print/act.rs 2 «ЄДРПОУ» outside the helper of a party",
                "modules/x/backend/src/print/act.rs 3 «Дт/Кт {…}» outside print::correspondence",
                "modules/x/backend/src/print/act.rs 3 «Дт/Кт {…}» outside print::correspondence",
                "modules/x/backend/src/print/act.rs 4 «Дт/Кт NNN» as text",
                "modules/x/backend/src/print/act.rs 4 «Дт/Кт NNN» as text",
                "modules/x/backend/src/print/act.rs 5 .normalize() in a format! for the accountant",
                "modules/x/backend/src/print/act.rs 7 «Дт/Кт {…}» outside print::correspondence",
                "modules/x/backend/src/print/act.rs 7 «Дт/Кт {…}» outside print::correspondence",
                "modules/x/backend/src/print/act.rs 9 an account as `&'static str` outside print::correspondence",
            ]
        );
    }
}
