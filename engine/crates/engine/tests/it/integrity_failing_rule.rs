//! A rule that fails to run does not stop the check, the write or the closing with an internal
//! error: the rule runner turns the error into the rule's finding («Перевірку «…» не виконано: …»).
//! The full check completes and shows it; a document write passes and records it; the closing stops
//! on it (even for a rule that only warns), naming the rule and the error instead of returning
//! −32603. Only an error that ends the call (`Error::Fatal`) propagates.

use engine::invariants::{FindingFilter, Gate, Outcome, RuleScope};
use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};
use engine::{Area, Basis, CheckCtx, Finding, Invariant, InvariantKind, RecorderData, RuleMeta};
use pretty_assertions::assert_eq;

/// The error the failing rules return.
const BROKEN: &str = "Норму «Тестова межа» на 10.03.2026 не задано";

/// A commit-gate document rule that always fails («помилка програми»).
struct FailsOnDocuments;

impl Invariant for FailsOnDocuments {
    fn code(&self) -> &str {
        "test.fails_on_documents"
    }
    fn label(&self) -> &str {
        "Тестове правило документа, що падає"
    }
    fn norm(&self) -> &str {
        "Тестова норма, п. 1"
    }
    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("Тестова норма", "п. 1"))
            .area("test")
            .gate(Gate::Commit)
            .outcome(Outcome::Bug)
    }
    fn check_document(
        &self,
        _ctx: &CheckCtx<'_>,
        _doc: &RecorderData,
        _out: &mut Vec<Finding>,
    ) -> Result<()> {
        Err(Error::business(BROKEN))
    }
}

/// A state rule of the closing that only warns and always fails.
struct WarnsButFails;

impl Invariant for WarnsButFails {
    fn code(&self) -> &str {
        "test.warns_but_fails"
    }
    fn label(&self) -> &str {
        "Тестове правило-попередження, що падає"
    }
    fn norm(&self) -> &str {
        "Тестова норма, п. 2"
    }
    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("Тестова норма", "п. 2"))
            .area("test")
            .gate(Gate::Close)
            .outcome(Outcome::Warn)
    }
    fn check_state(
        &self,
        _ctx: &CheckCtx<'_>,
        _org: &Id,
        _area: &Area,
        _out: &mut Vec<Finding>,
    ) -> Result<()> {
        Err(Error::internal("значення норми не того типу"))
    }
}

/// A state rule whose error ends the call.
struct Fatal;

impl Invariant for Fatal {
    fn code(&self) -> &str {
        "test.fatal"
    }
    fn label(&self) -> &str {
        "Тестове правило з фатальною помилкою"
    }
    fn norm(&self) -> &str {
        "Тестова норма, п. 3"
    }
    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("Тестова норма", "п. 3"))
            .area("test_fatal")
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
    }
    fn check_state(
        &self,
        _ctx: &CheckCtx<'_>,
        _org: &Id,
        _area: &Area,
        _out: &mut Vec<Finding>,
    ) -> Result<()> {
        Err(Error::fatal("збій бази даних: диск заповнено"))
    }
}

/// A commit-gate document rule that panics (an index out of range in a rule).
struct Panics;

impl Invariant for Panics {
    fn code(&self) -> &str {
        "test.panics"
    }
    fn label(&self) -> &str {
        "Тестове правило, що панікує"
    }
    fn norm(&self) -> &str {
        "Тестова норма, п. 4"
    }
    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("Тестова норма", "п. 4"))
            .area("test")
            .gate(Gate::Commit)
            .outcome(Outcome::Bug)
    }
    fn check_document(
        &self,
        _ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        _out: &mut Vec<Finding>,
    ) -> Result<()> {
        let lines: Vec<i64> = Vec::new();
        // A defect in the rule: an index out of range.
        let _ = lines[doc.entries.len()];
        Ok(())
    }
}

/// A closing step that runs the rules of the area `test` at the gate of the closing.
struct RulesStep;

impl ClosingStep for RulesStep {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        "test_rules"
    }
    fn label(&self) -> &str {
        "Перевірочний крок правил"
    }
    fn order(&self) -> u32 {
        46
    }
    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }
    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let mut out = StepOutcome::default();
        out.diagnostics.extend(cx.check_rules(
            org,
            period,
            &RuleScope::area("test"),
            Gate::Close,
        )?);
        Ok(out)
    }
}

/// `test_note`: one entry Дт 949 Кт 719 for the header amount.
fn note() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new("test_note", "Довідка", "Довідки", "test")
            .writes_entries()
            .field(FieldMeta::amount("amount", "Сума")),
        |_ctx, doc| {
            let amount = doc.header.get_amount("amount")?;
            let mut set = MovementSet::new();
            set.entry(GlEntry::new("949", "719", amount));
            Ok(set)
        },
    )
    .checked()
}

fn app(fatal: bool) -> TestApp {
    TestApp::builder()
        .today(engine::testing::date("2026-04-20"))
        .configure(move |m| {
            m.document(note());
            m.rule(FailsOnDocuments);
            m.rule(WarnsButFails);
            if fatal {
                m.rule(Fatal);
            }
            m.closing_step(RulesStep);
        })
        .build()
}

fn org_with_policy(t: &mut TestApp) -> Id {
    let org = t.org("ТОВ «Тест»");
    t.set_policy(org, "2026-01-01", &AccountingPolicy::default());
    org
}

#[test]
fn a_failing_rule_is_a_finding_of_the_check_the_write_and_the_closing() {
    let mut t = app(false);
    let org = org_with_policy(&mut t);

    // The write passes: a failure of a commit-gate rule is recorded, not reported as 1008.
    let doc = t.doc_json(
        "test_note",
        org,
        "2026-03-10",
        json!({"amount": "1500"}),
        json!({}),
    );
    let saved = t.ok("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(saved["status"], "POSTED");
    let id = Id::parse(saved["id"].as_str().unwrap()).unwrap();
    let rows = t.read(|ctx| {
        ctx.integrity_findings(&FindingFilter {
            recorder: Some(id),
            ..Default::default()
        })
    });
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].rule, "test.fails_on_documents");
    assert_eq!(
        rows[0].message,
        format!("Перевірку «Тестове правило документа, що падає» не виконано: {BROKEN}")
    );

    // The full check completes: the failure of the defect rule is a violation, that of the warning
    // rule a finding, and the other rules ran.
    let r = t.ok("integrity.start", json!({}));
    let codes = |list: &str, key: &str| -> Vec<String> {
        r[list]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v[key].as_str().unwrap_or_default().to_string())
            .collect()
    };
    assert_eq!(codes("violations", "code"), vec!["test.fails_on_documents"]);
    assert!(
        codes("findings", "rule").contains(&"test.warns_but_fails".to_string()),
        "{r:#}"
    );
    let violation = &r["violations"][0];
    assert_eq!(violation["norm"], "Тестова норма, п. 1");
    assert_eq!(violation["details"]["ruleFailed"], true);

    // The closing stops on both, including the rule that only warns, with the rule and the error
    // instead of −32603.
    let closed = t.close_month(json!({"org": org, "period": "2026-03"}));
    assert_eq!(closed["closed"], false, "{closed:#}");
    let step = closed["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["code"] == "test_rules")
        .expect("the step of the rules");
    assert_eq!(step["status"], "ERROR", "{step:#}");
    let diagnostics = step["diagnostics"].as_array().unwrap();
    let warn = diagnostics
        .iter()
        .find(|d| d["code"] == "test.warns_but_fails")
        .expect("the failure of the warning rule");
    assert_eq!(warn["severity"], "ERROR", "{warn:#}");
    assert_eq!(
        warn["message"],
        "Перевірку «Тестове правило-попередження, що падає» не виконано: Внутрішня помилка: значення норми не того типу",
        "{warn:#}"
    );
    assert!(
        warn["cause"]
            .as_str()
            .unwrap()
            .contains("Тестова норма, п. 2"),
        "{warn:#}"
    );
    assert!(
        diagnostics
            .iter()
            .any(|d| d["code"] == "test.fails_on_documents" && d["severity"] == "ERROR"),
        "{diagnostics:#?}"
    );
}

/// A fatal error of a rule is not a finding: the check ends with it.
#[test]
fn a_fatal_error_of_a_rule_ends_the_check() {
    let mut t = app(true);
    org_with_policy(&mut t);
    let e = t.err("integrity.start", json!({}));
    assert_eq!(e.code, -32603, "{}", e.message);
    assert!(e.message.contains("диск заповнено"), "{}", e.message);
}

/// A rule that panics counts as a failed rule: the write passes and records it, the full check
/// completes with it, and the closing stops on it, instead of the call failing with −32603.
#[test]
fn a_panicking_rule_is_a_finding_not_the_end_of_the_call() {
    let mut t = TestApp::builder()
        .today(engine::testing::date("2026-04-20"))
        .configure(|m| {
            m.document(note());
            m.rule(Panics);
            m.closing_step(RulesStep);
        })
        .build();
    let org = org_with_policy(&mut t);
    let doc = t.doc_json(
        "test_note",
        org,
        "2026-03-10",
        json!({"amount": "100"}),
        json!({}),
    );
    let saved = t.ok("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(saved["status"], "POSTED");
    let r = t.ok("integrity.start", json!({}));
    let v = &r["violations"][0];
    assert_eq!(v["code"], "test.panics", "{r:#}");
    let message = v["message"].as_str().unwrap();
    assert!(
        message.starts_with("Перевірку «Тестове правило, що панікує» не виконано:")
            && message.contains("паніка"),
        "{message}"
    );
    let closed = t.close_month(json!({"org": org, "period": "2026-03"}));
    assert_eq!(closed["closed"], false, "{closed:#}");
}
