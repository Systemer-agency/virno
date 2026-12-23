//! Numbers in the Дія Сіті texts that the accountant reads: a rate is written «48,9000»
//! (`FxRate: Display`, the NBU format), and a percent or an amount takes a decimal comma
//! (`print::format`). `normalize()` writes a number as «48.9», with a point and no trailing zeros.
//! So a `format!` (or `write!`) whose text has Cyrillic letters must not take a `normalize()`d
//! number. The rule is checked over the sources of the Дія Сіті part of the module, with no
//! exceptions (the rule `L-print-literals` of the whole code covers the same class elsewhere).
//! Machine values (a register, a report cell of the kind «decimal») are not texts and keep
//! `normalize()`.

/// The sources of the Дія Сіті part: the texts of its diagnostics, warnings and reports.
const SOURCES: &[(&str, &str)] = &[
    ("diia/mod.rs", include_str!("mod.rs")),
    ("diia/annual.rs", include_str!("annual.rs")),
    ("diia/compliance.rs", include_str!("compliance.rs")),
    (
        "diia/decisions.rs",
        include_str!("../../domain/diia_decisions.rs"),
    ),
    ("diia/limit.rs", include_str!("limit.rs")),
    ("diia/preview.rs", include_str!("preview.rs")),
    ("diia/qualified.rs", include_str!("qualified.rs")),
    ("diia/surcharge.rs", include_str!("surcharge.rs")),
    (
        "closing/diia_city_check.rs",
        include_str!("../../closing/diia_city_check.rs"),
    ),
    (
        "reports/diia_city_annual/mod.rs",
        include_str!("../../reports/diia_city_annual/mod.rs"),
    ),
    (
        "reports/diia_city_limit.rs",
        include_str!("../../reports/diia_city_limit.rs"),
    ),
    (
        "reports/diia_city_qualified.rs",
        include_str!("../../reports/diia_city_qualified.rs"),
    ),
];

/// The macros that build a text.
const TEXT_MACROS: &[&str] = &["format!(", "write!(", "writeln!(", "format_args!("];

/// The arguments of the macro call that starts at `open` (the index of its `(`): up to the
/// matching `)`, the string literals and the comments skipped for the brackets.
fn call_body(src: &str, open: usize) -> &str {
    let bytes = src.as_bytes();
    let mut depth = 0usize;
    let mut i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    if bytes[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return &src[open..=i];
                }
            }
            _ => {}
        }
        i += 1;
    }
    &src[open..]
}

/// The calls of a text macro in `src` that put a `normalize()`d number into a Ukrainian text:
/// `(line, the first line of the call)`.
fn findings(src: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for mac in TEXT_MACROS {
        let mut from = 0;
        while let Some(at) = src[from..].find(mac) {
            let start = from + at;
            let open = start + mac.len() - 1;
            let body = call_body(src, open);
            let ukrainian = body.chars().any(|c| ('\u{400}'..='\u{4ff}').contains(&c));
            if ukrainian && body.contains(".normalize()") {
                let line = src[..start].matches('\n').count() + 1;
                // saturate: text for the user: a missing value shows as empty text
                let first = src[start..].lines().next().unwrap_or("").trim().to_string();
                out.push((line, first));
            }
            from = open + 1;
        }
    }
    out
}

#[test]
fn no_normalized_number_in_a_ukrainian_text() {
    let found: Vec<String> = SOURCES
        .iter()
        .flat_map(|(file, src)| {
            findings(src)
                .into_iter()
                .map(move |(line, text)| format!("{file}:{line}: {text}"))
        })
        .collect();
    assert!(
        found.is_empty(),
        "a number of a Ukrainian text goes through `print::format` or `FxRate: Display`, not \
         `normalize()` («48.9» instead of «48,9000»):\n{}",
        found.join("\n")
    );
}

#[test]
fn the_rule_sees_a_normalized_rate_in_a_text() {
    let src = r#"
        let a = format!("за курсом {} на {}", r.rate().decimal().normalize(), d);
        let b = format!("{}", x.normalize());
        let c = rate.normalize().to_string();
    "#;
    let found = findings(src);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, 2);
}
