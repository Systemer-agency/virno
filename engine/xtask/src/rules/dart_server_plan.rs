//! The part of the rule «клієнт показує план сервера» that xtask checks: the lists of choices live
//! only on the server, and the client shows what the server offers without predicting it. xtask
//! reads `ce/engine/app/lib` for:
//!
//! - `dart-local-based-on`: the client decides «на підставі» itself. It takes the options from type
//!   metadata (`.basedOn.contains(…)`, `.any`, `.where`) instead of `doc.basedOn.options`, or a
//!   client function dates the draft of a document «на підставі» (`basedOn…Date`) although
//!   `doc.new {basedOn}` keeps the same rule (a second place for one rule, «список варіантів = те,
//!   що сервер прийме»).
//!
//! The other client rules are architecture tests next to the client code, in
//! `ce/engine/app/test/architecture/`: `server_enums_test.dart` (the enums are generated from
//! `rpc.discover`, with no copy of them and no wildcard over them), `enum_code_literals_test.dart`,
//! `client_account_literals_test.dart`, `no_client_accounting_test.dart`,
//! `no_client_order_rules_test.dart` (the closing plan), `no_local_doc_build_test.dart`. The
//! analyzer rules (`strict-inference`, `no_default_cases`, `exhaustive_cases`) are in
//! `ce/engine/app/analysis_options.yaml`.

use super::{Gate, Pending, Rule, Violation};
use crate::workspace::Input;

pub const LOCAL_BASED_ON: Rule = Rule {
    name: "dart-local-based-on",
    guarantee: "T-CLIENT",
    about: "In ce/engine/app/lib: the options of «на підставі» from the metadata (.basedOn.contains / any / \
            where) instead of doc.basedOn.options, and a function basedOn…Date dating the draft \
            the server dates in doc.new {basedOn}.",
    run: run_local_based_on,
    gate: Gate::AllBut(BASED_ON_PENDING),
};

const BASED_ON_PENDING: &[Pending] = &[Pending::zone("ce/engine/app/lib/", "the client")];

fn client_sources(input: &Input) -> impl Iterator<Item = &(String, String)> {
    input
        .dart
        .iter()
        .filter(|(p, _)| p.starts_with("ce/engine/app/lib/") && !p.ends_with(".g.dart"))
}

fn run_local_based_on(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (path, text) in client_sources(input) {
        for (n, l) in text.lines().enumerate() {
            let line = u32::try_from(n + 1).unwrap_or(0);
            let code = l.split("//").next().unwrap_or("");
            for m in ["contains", "any", "where"] {
                if code.contains(&format!(".basedOn.{m}(")) {
                    out.push(Violation::new(
                        path,
                        line,
                        format!("the options of «на підставі» from the metadata (.basedOn.{m})"),
                    ));
                }
            }
            // A declaration (`String? basedOnDraftDate(`), not a call.
            let declared = code
                .split_whitespace()
                .collect::<Vec<_>>()
                .windows(2)
                .find_map(|w| {
                    let ty = w[0];
                    let name = w[1].split('(').next().unwrap_or("");
                    let is_type = ty
                        .trim_end_matches('?')
                        .chars()
                        .next()
                        .is_some_and(char::is_uppercase);
                    (is_type
                        && w[1].contains('(')
                        && name.starts_with("basedOn")
                        && name.ends_with("Date"))
                    .then(|| name.to_string())
                });
            if let Some(name) = declared {
                out.push(Violation::new(
                    path,
                    line,
                    format!("{name}(…): the date of «на підставі» decided by the client"),
                ));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(files: &[(&str, &str)]) -> Input {
        Input {
            dart: files
                .iter()
                .map(|(p, t)| ((*p).to_string(), (*t).to_string()))
                .collect(),
            ..Input::default()
        }
    }

    fn lines(v: Vec<Violation>) -> Vec<String> {
        v.into_iter()
            .map(|v| format!("{} {}", v.line, v.what))
            .collect()
    }

    #[test]
    fn the_client_decides_based_on() {
        let src = "final o = [for (final t in types) if (t.basedOn.contains(meta.code)) t];\n\
                   String? basedOnDraftDate(String? d, String s, String? l) {\n\
                   final x = basedOnDraftDate(a, b, c);\n\
                   // t.basedOn.contains(x) in a comment\n";
        assert_eq!(
            lines(run_local_based_on(&input(&[(
                "ce/engine/app/lib/core/x.dart",
                src
            )]))),
            vec![
                "1 the options of «на підставі» from the metadata (.basedOn.contains)",
                "2 basedOnDraftDate(…): the date of «на підставі» decided by the client"
            ]
        );
        assert!(run_local_based_on(&input(&[("ce/engine/app/lib/core/x.g.dart", src)])).is_empty());
    }
}
