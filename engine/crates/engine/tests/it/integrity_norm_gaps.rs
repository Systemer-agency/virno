//! A gap in the norms is a finding of the rule that needs the norm; it does not stop the check. A
//! rule reads a norm through the check (`CheckCtx::norm`), gets a gap as a variant and judges what
//! it can, and the check reports the gap as the rule's finding Т11 «Норму … на … не задано».

use engine::invariants::{Gate, Outcome};
use engine::norms::{NormOn, keys::MIN_WAGE};
use engine::prelude::*;
use engine::testing::{TestApp, date};
use engine::{Area, Basis, CheckCtx, Finding, Invariant, InvariantKind, RuleMeta};

/// A state rule that needs the minimum wage on two dates: 01.06.2010, before the first version (the
/// built-in versions cover history from the accounting floor of 01.01.2011, so earlier it is «не
/// задано»), and 01.06.2026, when it is in force.
struct NeedsMinWage;

impl Invariant for NeedsMinWage {
    fn code(&self) -> &str {
        "test.needs_min_wage"
    }
    fn label(&self) -> &str {
        "Тестове правило: мінімальна зарплата на дату"
    }
    fn norm(&self) -> &str {
        "Тестова норма, п. 1"
    }
    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("Тестова норма", "п. 1"))
            .area("test")
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .reads_norms(&[MIN_WAGE.code()])
    }
    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        _area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        for d in [date("2010-06-01"), date("2026-06-01")] {
            match ctx.norm(MIN_WAGE, d)? {
                NormOn::InForce(v) => out.push(
                    Finding::new(format!("Мінімальна зарплата на {d}: {}", v.value()))
                        .key(json!({"org": org, "date": d}))
                        .at(d),
                ),
                // The check reports the gap itself.
                NormOn::Unset(_) | NormOn::NotInForce(_) => {}
            }
        }
        Ok(())
    }
}

#[test]
fn the_check_reports_the_gap_and_the_rule_judges_the_other_dates() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.rule(NeedsMinWage);
        })
        .build();
    let org = t.org("ТОВ «Тест»");
    t.set_policy(org, "2010-01-01", &AccountingPolicy::default());
    let r = t.ok("integrity.start", json!({}));
    let ours: Vec<&Value> = r["findings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|f| f["rule"] == "test.needs_min_wage")
        .collect();
    let messages: Vec<String> = ours
        .iter()
        .map(|f| f["message"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(ours.len(), 2, "{messages:?}");
    assert!(
        messages.iter().any(|m| m
            .starts_with("Норму «Мінімальна заробітна плата (місячна)» на 01.06.2010 не задано")),
        "{messages:?}"
    );
    assert!(
        messages.iter().any(|m| m.contains("на 2026-06-01")),
        "{messages:?}"
    );
}

/// A document rule that meets a gap: with `through_check` it reads the norm through the check
/// (`CheckCtx::norm`), otherwise through a posting calculation that fails with «не задано» (the
/// run's watch notes it).
struct GapOnDocument {
    code: &'static str,
    norm: engine::norms::keys::Norm<kernel::Amount>,
    through_check: bool,
}

impl Invariant for GapOnDocument {
    fn code(&self) -> &str {
        self.code
    }
    fn label(&self) -> &str {
        "Тестове правило: норма на дату документа"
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
            .outcome(Outcome::Warn)
            .reads_norms(&[self.norm.code()])
    }
    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &engine::RecorderData,
        _out: &mut Vec<Finding>,
    ) -> Result<()> {
        if self.through_check {
            let _ = ctx.norm(self.norm, doc.date)?.in_force_value();
            Ok(())
        } else {
            engine::testing::norm(&ctx.read, self.norm.code(), doc.date).map(|_| ())
        }
    }
}

/// Two rules of one write meet two gaps, one through the check and one through a calculation: each
/// «Норму … не задано» finding belongs to the rule that met the gap, both at posting and at
/// reposting (another check on the same thread judges the state before the transaction).
#[test]
fn each_gap_of_one_write_is_the_finding_of_its_own_rule() {
    use engine::invariants::FindingFilter;
    // Norms of the kind «не задано» before the floor of the accounting (the rates of ЄСВ and ПДФО
    // are «не діє» before their laws).
    use engine::norms::keys::{MIN_WAGE, SUBSISTENCE_MIN_ABLE};
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(
                engine::testing::FnDocument::new(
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
                .checked(),
            );
            m.rule(GapOnDocument {
                code: "test.gap_through_check",
                norm: MIN_WAGE,
                through_check: true,
            });
            m.rule(GapOnDocument {
                code: "test.gap_through_calculation",
                norm: SUBSISTENCE_MIN_ABLE,
                through_check: false,
            });
        })
        .build();
    let org = t.org("ТОВ «Тест»");
    t.set_policy(org, "2010-01-01", &AccountingPolicy::default());
    let doc = t.doc_json(
        "test_note",
        org,
        "2010-06-01",
        json!({"amount": "100"}),
        json!({}),
    );
    let saved = t.ok("doc.save", json!({"doc": doc, "post": true}));
    let id = Id::parse(saved["id"].as_str().unwrap()).unwrap();
    let gaps_by_rule = |t: &TestApp| -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = t
            .read(|ctx| {
                ctx.integrity_findings(&FindingFilter {
                    recorder: Some(id),
                    ..Default::default()
                })
            })
            .into_iter()
            .filter(|f| f.message.starts_with("Норму «"))
            .map(|f| (f.rule, f.message))
            .collect();
        v.sort();
        v
    };
    let expect = |found: Vec<(String, String)>| {
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(found[0].0, "test.gap_through_calculation", "{found:?}");
        assert!(
            found[0]
                .1
                .starts_with("Норму «Прожитковий мінімум для працездатних осіб» на 01.06.2010"),
            "{found:?}"
        );
        assert_eq!(found[1].0, "test.gap_through_check", "{found:?}");
        assert!(
            found[1]
                .1
                .starts_with("Норму «Мінімальна заробітна плата (місячна)» на 01.06.2010"),
            "{found:?}"
        );
    };
    expect(gaps_by_rule(&t));
    // The repost judges the state before the write with another check on the same thread.
    let mut again = t.ok("doc.get", json!({"id": id}));
    again["header"]["amount"] = json!("200");
    t.ok("doc.save", json!({"doc": again, "post": true}));
    expect(gaps_by_rule(&t));
}
