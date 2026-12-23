//! `empty-declarations`: an exception declared at its place must give its reason
//! (`// saturate: <why>`, `// not-a-norm: <kind>: <why>`, `// form-text: <why>`,
//! `// term-exception: <id>: <why>`). A marker without a reason (nothing, or only punctuation,
//! after its colon; for the two-part ones, after the kind or the id) declares nothing: the checks
//! that read the markers do not accept it ([`crate::checks::silent_fallbacks::has_reason`]), and
//! this rule names every such comment, whether or not it stands at a finding. A marker inside a
//! string literal or quoted in a doc comment (`` `// saturate: <why>` ``) is not a declaration.
//! Covers the product crates, tests included.

use super::{Gate, Rule, Violation};
use crate::checks::silent_fallbacks::{SATURATE, has_reason};
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "empty-declarations",
    guarantee: "declared exceptions",
    about: "A comment that declares an exception at its place (`// saturate:`, `// not-a-norm:`, \
            `// form-text:`, `// term-exception:`) without its reason after the colon (after the \
            kind or the id of the two-part ones). The product crates.",
    run,
    // No place in the tree has an empty declaration (every zone is checked).
    gate: Gate::Everywhere,
};

/// The markers, as `(marker, two-part)`; a two-part one takes `<kind or id>: <why>`.
const MARKERS: &[(&str, bool)] = &[
    (SATURATE, false),
    (crate::checks::law_literals::NOT_A_NORM, true),
    (super::print_literals::FORM_TEXT, false),
    ("// term-exception:", true),
];

/// The markers of a line that are comments (not in a string, not quoted) and have no reason.
fn empty_markers(line: &str) -> Vec<&'static str> {
    let mut out = Vec::new();
    for &(marker, two_part) in MARKERS {
        let mut from = 0;
        while let Some(pos) = line[from..].find(marker).map(|p| p + from) {
            from = pos + marker.len();
            let before = &line[..pos];
            let in_string = before.matches('"').count() % 2 == 1;
            let quoted = before.ends_with('`') || before.ends_with('"');
            if in_string || quoted {
                continue;
            }
            let rest = &line[from..];
            let why = if two_part {
                rest.split_once(':').map_or("", |(_, why)| why)
            } else {
                rest
            };
            if !has_reason(why) {
                out.push(marker);
            }
        }
    }
    out
}

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (_, u) in super::units(input, super::is_product) {
        for (i, line) in u.text.lines().enumerate() {
            for marker in empty_markers(line) {
                let n = u32::try_from(i + 1).unwrap_or(u32::MAX);
                out.push(Violation::new(
                    &u.path,
                    n,
                    format!("{} without a reason", marker.trim_start_matches("// ")),
                ));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::fake::input;

    #[test]
    fn a_declaration_without_its_reason() {
        let src = "fn f() {\n\
                   // saturate:\n\
                   let a = x.unwrap_or(0); // saturate: —\n\
                   let b = x.unwrap_or(0); // saturate: never negative\n\
                   // not-a-norm: technical:\n\
                   // not-a-norm: technical: the epoch of Excel dates\n\
                   // form-text:   \n\
                   // form-text: the footnote of the order\n\
                   // term-exception: subconto\n\
                   // term-exception: subconto: the column of BAS\n\
                   const M: &str = \"// saturate:\";\n\
                   /// quoted: `// saturate:` in a doc comment\n\
                   }\n";
        let got: Vec<String> = run(&input(&[(
            "mod-cash",
            "modules/cash/backend/src/a.rs",
            src,
        )]))
        .into_iter()
        .map(|v| format!("{} {}", v.line, v.what))
        .collect();
        assert_eq!(
            got,
            vec![
                "2 saturate: without a reason",
                "3 saturate: without a reason",
                "5 not-a-norm: without a reason",
                "7 form-text: without a reason",
                "9 term-exception: without a reason",
            ]
        );
    }
}
