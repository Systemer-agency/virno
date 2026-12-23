//! `migration.import_idempotent` («ідемпотентність імпорту»): repeating an import of the BAS / 1С
//! files right after itself creates and changes nothing, because the catalogs are matched by the
//! links of the first run and the balance documents stay `unchanged`. `migration.import` checks
//! this on every real import: after the run it repeats the same request as a dry run (always rolled
//! back) and judges the report of that second run ([`breaks`]). A second run that would create or
//! change something is a defect of the program (the matching does not find what the first run
//! wrote): the import is refused with 1008 and nothing is kept, so a later re-import of the same
//! files cannot double the catalogs or the balances (Закон № 996-XIV ст. 4 — повне висвітлення без
//! задвоєння, ст. 9 ч. 3).

use engine::prelude::*;
use engine::{Basis, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta};
use serde::Serialize;

use crate::report::Report;

/// Code of the rule.
pub const IMPORT_IDEMPOTENT: &str = "migration.import_idempotent";

pub struct ImportIdempotent;

impl Invariant for ImportIdempotent {
    fn code(&self) -> &str {
        IMPORT_IDEMPOTENT
    }

    fn label(&self) -> &str {
        "Повторне перенесення тих самих файлів нічого не створює й не змінює"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 4 (повне висвітлення: кожна операція відображається один раз), ст. 9 ч. 3 (своєчасне й достовірне відображення в регістрах)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    /// Checked by the use case of the import itself (`WriteCtx::report_rule_violation`).
    fn write_time(&self) -> bool {
        true
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("Закон № 996-XIV", "ст. 4", 2026, 4, 1))
            .also(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 3", 2026, 4, 1))
            .area("migration")
            .level(Level::L2)
            .gate(Gate::Commit)
            .outcome(Outcome::Bug)
            .since("0.8.0")
            .cost(Cost::PerRecorder)
            .legal_paths(&["opening_balance"])
            .violation_test("modules/migration/backend/src/invariants.rs::a_second_run_that_creates_or_changes_breaks_the_rule")
    }
}

/// What a second run of the same request would create or change, as `(what, how many)`; empty if it
/// would leave the database as it is.
pub fn breaks(second: &Report) -> Vec<(String, u32)> {
    let mut out = Vec::new();
    for (ty, c) in &second.counts {
        if c.create > 0 {
            out.push((format!("{ty}.create"), c.create));
        }
        if c.update > 0 {
            out.push((format!("{ty}.update"), c.update));
        }
    }
    for d in &second.balances.documents {
        if d.action != "unchanged" {
            out.push((format!("{}.{}", d.doc_type, d.action), 1));
        }
    }
    out
}

/// The rule's finding for the breaks of a second run.
pub fn finding(org: &Id, breaks: &[(String, u32)]) -> Finding {
    let list: Vec<String> = breaks.iter().map(|(w, n)| format!("{w}: {n}")).collect();
    Finding::new(format!(
        "Повторне перенесення тих самих файлів змінило б базу ({}): зіставлення не знаходить того, що записало перше перенесення",
        list.join(", ")
    ))
    .org(*org)
    .key(to_value(BreaksKey { breaks: list }))
    .details(to_value(BreaksDetails {
        breaks: breaks
            .iter()
            .map(|(what, count)| Break { what, count: *count })
            .collect(),
    }))
}

/// The finding's key: the breaks as text.
#[derive(Serialize)]
struct BreaksKey {
    breaks: Vec<String>,
}

/// The details of the finding: what the second run would create or change, how many.
#[derive(Serialize)]
struct BreaksDetails<'a> {
    breaks: Vec<Break<'a>>,
}

#[derive(Serialize)]
struct Break<'a> {
    what: &'a str,
    count: u32,
}

fn to_value(v: impl Serialize) -> Value {
    // saturate: a structure of ids, dates and texts always serializes
    serde_json::to_value(v).unwrap_or(Value::Null)
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.rule(ImportIdempotent);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::{Counts, DocAccounts, DocReport};

    #[test]
    fn a_second_run_that_creates_or_changes_breaks_the_rule() {
        let mut r = Report::new();
        assert!(
            breaks(&r).is_empty(),
            "a second run that matches everything"
        );
        r.counts.insert(
            "counterparty".into(),
            Counts {
                create: 1,
                matched: 2,
                ..Default::default()
            },
        );
        r.balances.documents.push(DocReport {
            doc_type: "opening_balance".into(),
            action: "update".into(),
            id: None,
            number: None,
            accounts: DocAccounts::default(),
        });
        r.balances.documents.push(DocReport {
            doc_type: "assets.opening".into(),
            action: "unchanged".into(),
            id: None,
            number: None,
            accounts: DocAccounts::default(),
        });
        assert_eq!(
            breaks(&r),
            vec![
                ("counterparty.create".to_string(), 1),
                ("opening_balance.update".to_string(), 1)
            ]
        );
        let f = finding(&Id::from_u128(1), &breaks(&r));
        assert!(
            f.message.contains("counterparty.create: 1"),
            "{}",
            f.message
        );
    }
}
