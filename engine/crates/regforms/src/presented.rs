//! The presented values of a form in thousands of hryvnias. A module gives the exact values of a
//! form's money fields, and the framework rounds them by the shared rule for presented values,
//! algorithm R of the kernel ([`kernel::thousands`]), with the formulas of the totals taken from
//! the arithmetic controls of the package ([`crate::FormPackage::checks`]). A total is a key line
//! (its own exact value rounded). Its difference goes one unit to a component, the one whose new
//! value is closest to its exact value, so every printed total is the sum of its printed components
//! and the control of the form holds (№ 1-ПВ 5010 = 5020 + 5030 + 5060).

use std::collections::BTreeMap;

use kernel::Amount;
use kernel::thousands::{Half, RoundSpec, Rounded, round};

use crate::checks::Check;

/// The formulas `T = ±A ± B …` among the controls `checks` that involve only the fields in `fields`
/// (`A5010 = A5020 + A5030 + A5060`). A control over other fields, a comparison or a function is
/// not a formula of a total.
pub fn sum_formulas(checks: &[Check], fields: &[&str]) -> BTreeMap<String, Vec<(i64, String)>> {
    let mut out = BTreeMap::new();
    for c in checks {
        if let Some((total, terms)) = parse_sum(&c.expr)
            && fields.contains(&total.as_str())
            && terms.iter().all(|(_, t)| fields.contains(&t.as_str()))
        {
            out.insert(total, terms);
        }
    }
    out
}

/// The «у тому числі» breakdowns among the controls `checks` over the fields in `fields`:
/// `T >= A + B + C` (the lines of a breakdown do not exceed their line, Роз'яснення до № 1-ПВ
/// (кв.), розд. IV п. 2) → `(A, T)`, `(B, T)`, `(C, T)`.
pub fn breakdowns(checks: &[Check], fields: &[&str]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for c in checks {
        let Some((left, right)) = c.expr.split_once(">=") else {
            continue;
        };
        let parent = left.trim();
        let lines: Vec<&str> = right.split('+').map(str::trim).collect();
        if is_tag(parent)
            && fields.contains(&parent)
            && lines.iter().all(|l| is_tag(l) && fields.contains(l))
        {
            out.extend(lines.iter().map(|l| ((*l).to_string(), parent.to_string())));
        }
    }
    out
}

/// `T = A + B − C` → `(T, [(1, A), (1, B), (−1, C)])`; `None` for anything else.
fn parse_sum(expr: &str) -> Option<(String, Vec<(i64, String)>)> {
    let (left, right) = expr.split_once('=')?;
    let total = left.trim();
    if !is_tag(total) || right.contains('=') || left.contains(['<', '>', '!']) {
        return None;
    }
    let mut terms = Vec::new();
    let mut sign = 1;
    let mut tag = String::new();
    for ch in right.chars().filter(|c| !c.is_whitespace()) {
        match ch {
            '+' | '-' => {
                if !tag.is_empty() {
                    terms.push((sign, std::mem::take(&mut tag)));
                }
                sign = if ch == '-' { -1 } else { 1 };
            }
            _ => tag.push(ch),
        }
    }
    if !tag.is_empty() {
        terms.push((sign, tag));
    }
    (!terms.is_empty() && terms.iter().all(|(_, t)| is_tag(t))).then(|| (total.to_string(), terms))
}

/// A field tag of a form: a letter, then letters, digits and `_`.
fn is_tag(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The presented values of the money fields `exact` (tag → hryvnias) in units of `step` (100:
/// thousands with one decimal; 1 000: whole thousands), rounding halves by `half`. The totals of
/// `checks` over these fields and every field outside a formula get `R(exact)`; the components of a
/// total take its difference, one unit per line. The order of `exact` is the order of the form
/// (used for ties).
pub fn present(exact: &[(&str, Amount)], checks: &[Check], step: u32, half: Half) -> Rounded {
    let fields: Vec<&str> = exact.iter().map(|(t, _)| *t).collect();
    let formulas = sum_formulas(checks, &fields);
    let memos = breakdowns(checks, &fields)
        .into_iter()
        .map(|(line, parent)| (line, Some(parent)))
        .collect();
    let components: Vec<&String> = formulas.values().flatten().map(|(_, c)| c).collect();
    let spec = RoundSpec {
        half,
        order: fields.iter().map(|t| (*t).to_string()).collect(),
        // The totals that are no component of another total are rounded first.
        roots: formulas
            .keys()
            .filter(|t| !components.contains(t))
            .cloned()
            .collect(),
        formulas,
        memos,
        ..RoundSpec::default()
    };
    let values: BTreeMap<String, Amount> =
        exact.iter().map(|(t, a)| ((*t).to_string(), *a)).collect();
    round(&values, &spec, step)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_total_of_a_control_is_kept_and_its_component_takes_the_difference() {
        // 5010 = 141 233,54 → 141,2; 5020 = 134 254,81 → 134,3; 5030 = 6 978,73 → 7,0; 5060 = 0:
        // 141,3 ≠ 141,2, so 5020 = 134,2 (the even digit of the forms on labour)
        let checks = [Check::new(
            "A5010 = A5020 + A5030 + A5060",
            "Рядок 5010 = 5020 + 5030 + 5060",
        )];
        let a = |s: &str| s.parse::<Amount>().unwrap();
        let r = present(
            &[
                ("A5010", a("141233.54")),
                ("A5020", a("134254.81")),
                ("A5030", a("6978.73")),
                ("A5060", Amount::ZERO),
            ],
            &checks,
            100,
            Half::ToEven,
        );
        assert_eq!(r.presented("A5010").decimal().to_string(), "141.2");
        assert_eq!(r.presented("A5020").decimal().to_string(), "134.2");
        assert_eq!(r.presented("A5030").decimal().to_string(), "7.0");
        assert!(r.presented("A5060").is_zero());
    }

    #[test]
    fn a_breakdown_stays_within_its_line() {
        // 5030 = 1 460,00 → 1,5, and its only line 5050 = 1 460,00; 5010 = 11 650,00 → 11,6, 5020 =
        // 10 190,00 → 10,2: 10,2 + 1,5 = 11,7 ≠ 11,6. 5030 takes −0,1 (1,46 − 1,4 = 0,06, while
        // 10,19 − 10,1 = 0,09 is farther), and 5050 follows its line: 1,4
        let checks = [
            Check::new("A5010 = A5020 + A5030", ""),
            Check::new("A5030 >= A5050", ""),
        ];
        let a = |s: &str| s.parse::<Amount>().unwrap();
        let r = present(
            &[
                ("A5010", a("11650")),
                ("A5020", a("10190")),
                ("A5030", a("1460")),
                ("A5050", a("1460")),
            ],
            &checks,
            100,
            Half::ToEven,
        );
        assert_eq!(r.presented("A5010").decimal().to_string(), "11.6");
        assert_eq!(r.presented("A5020").decimal().to_string(), "10.2");
        assert_eq!(r.presented("A5030").decimal().to_string(), "1.4");
        assert_eq!(r.presented("A5050").decimal().to_string(), "1.4");
    }

    #[test]
    fn only_sums_over_the_money_fields_are_formulas() {
        let checks = [
            Check::new("A1 = A2 + A3 - A4", ""),
            Check::new("A1 >= A2", ""),
            Check::new("A5 = A2 + B7", ""),
        ];
        let f = sum_formulas(&checks, &["A1", "A2", "A3", "A4", "A5"]);
        assert_eq!(f.len(), 1);
        assert_eq!(
            f["A1"],
            vec![(1, "A2".into()), (1, "A3".into()), (-1, "A4".into())]
        );
    }
}
