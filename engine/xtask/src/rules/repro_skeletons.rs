//! `repro-skeletons` (the conveyor «відтворення → червоний YAML-випадок / тест харнесу»): the
//! skeleton that `tools/qa/repro-case.js` makes from a reproduction marks with «ДОПИСАТИ» what only
//! a person writes (the norm, the expectations computed by hand, the family of invariants that
//! should have caught the defect). A YAML case (`spec/cases/**.yaml`) or a client test
//! (`ce/engine/app/test/**.dart`) that still has the mark is a skeleton, not a case: it runs green
//! without expectations, so it would close a finding with nothing checked. In the gate everywhere.

use super::{Gate, Rule, Violation};
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "repro-skeletons",
    guarantee: "W0-6",
    about: "A YAML case of spec/cases or a test of ce/engine/app/test with the mark «ДОПИСАТИ» of the \
            skeleton of tools/qa/repro-case.js: the methodologist writes the norm and the \
            expectations by hand first.",
    run,
    gate: Gate::Everywhere,
};

/// The skeleton mark (`MARK` of tools/qa/repro-case.js).
pub const MARK: &str = "ДОПИСАТИ";

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (path, text) in &input.skeleton_places {
        for (n, line) in text.lines().enumerate() {
            if line.contains(MARK) {
                let line_no = u32::try_from(n + 1).unwrap_or(0);
                out.push(Violation::new(
                    path,
                    line_no,
                    "the mark of a skeleton of the conveyor of reproductions",
                ));
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skeleton_left_in_a_case_or_a_test() {
        let input = Input {
            skeleton_places: vec![
                (
                    "spec/cases/cash/a.yaml".into(),
                    "name: x\nnorms:\n  - \"ДОПИСАТИ: норма\"\ntoday: ДОПИСАТИ\n".into(),
                ),
                ("spec/cases/cash/b.yaml".into(), "name: y\n".into()),
                (
                    "ce/engine/app/test/features/x/x_test.dart".into(),
                    "void main() {\n  fail('ДОПИСАТИ');\n}\n".into(),
                ),
            ],
            ..Input::default()
        };
        let got: Vec<String> = run(&input)
            .into_iter()
            .map(|v| format!("{}:{}", v.path, v.line))
            .collect();
        assert_eq!(
            got,
            vec![
                "spec/cases/cash/a.yaml:3",
                "ce/engine/app/test/features/x/x_test.dart:2"
            ]
        );
    }
}
