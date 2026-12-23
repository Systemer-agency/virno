//! Computes the formula and result lines of a form from its other lines (pure, no `ctx`). The
//! queries of the statements and the tables of the notes call it on the values they read.

use std::collections::{BTreeMap, BTreeSet};

use engine::prelude::*;

use crate::model::edition::{LineDef, LineKind, parse_formula};

/// Formula and result lines computed from the other lines (in any order of definition).
pub fn apply_formulas(lines: &[LineDef], values: &mut BTreeMap<String, Amount>) {
    let formulas: BTreeMap<&str, Vec<(i64, String)>> = lines
        .iter()
        .filter(|l| matches!(l.kind, LineKind::Formula | LineKind::Result))
        .filter_map(|l| {
            l.formula
                .as_deref()
                // saturate: a formula of the edition parses (the editions are checked by their
                // tests); none means a line without a formula
                .and_then(|f| parse_formula(f).ok())
                .map(|t| (l.code.as_str(), t))
        })
        .collect();
    fn evaluate(
        code: &str,
        formulas: &BTreeMap<&str, Vec<(i64, String)>>,
        values: &mut BTreeMap<String, Amount>,
        done: &mut BTreeSet<String>,
        depth: usize,
    ) -> Amount {
        if done.contains(code) || depth > 64 {
            // saturate: a line without a value is zero
            return values.get(code).copied().unwrap_or_default();
        }
        let Some(terms) = formulas.get(code) else {
            // saturate: a line without a value is zero
            return values.get(code).copied().unwrap_or_default();
        };
        let mut sum = Amount::ZERO;
        for (k, c) in terms {
            let v = evaluate(c, formulas, values, done, depth + 1);
            if *k < 0 {
                sum -= v;
            } else {
                sum += v;
            }
        }
        values.insert(code.to_string(), sum);
        done.insert(code.to_string());
        sum
    }
    let mut done = BTreeSet::new();
    for code in formulas.keys() {
        #[expect(
            unused_must_use,
            reason = "the value of the line is written into `values`"
        )]
        evaluate(code, &formulas, values, &mut done, 0);
    }
}
