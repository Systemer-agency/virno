//! `review_sources_complete` for the adapters of the platform: with every field of a source filled
//! and mapped into a remark, every value must be in the remark (a named field or the details), and
//! two different findings of one source must have different identities.

use chrono::NaiveDate;
use kernel::{Decimal, Id};
use serde_json::{Value, json};

use crate::error::FieldError;
use crate::platform::api::rpc::usecases::engine::{
    ReconcileRow, RepostCheckOutput, RepostDifference, RepostRefusal,
};
use crate::platform::closing::{Link, Severity};
use crate::platform::integrity::{Finding, Gate, InvariantKind, Outcome, RuleMeta};
use crate::platform::review::remark::{Remark, Seen};
use crate::platform::review::run::finish;
use crate::platform::review::{Review, ReviewScope};

fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

/// Whether the remark's JSON contains `needle` (a value of the source) anywhere.
pub(crate) fn carries(remark: &Value, needle: &str) -> bool {
    remark.to_string().contains(needle)
}

/// Asserts every value is in the remark.
pub(crate) fn assert_carries(remark: &Remark, values: &[&str]) {
    let v = serde_json::to_value(remark).unwrap();
    for needle in values {
        assert!(carries(&v, needle), "«{needle}» is lost: {v}");
    }
}

/// The declaration of an adapter of the core as the registry keeps it (the owner set).
pub(crate) fn core(
    mut meta: crate::platform::review::ReviewMeta,
) -> crate::platform::review::ReviewMeta {
    meta.owner = "engine".to_string();
    meta
}

fn scope() -> ReviewScope {
    ReviewScope {
        org: Id::from_u128(7),
        from: day(2026, 1, 1),
        to: day(2026, 1, 31),
        today: day(2026, 2, 10),
    }
}

fn rule_meta(kind: InvariantKind) -> RuleMeta {
    let mut m = RuleMeta::new("x.rule_code", "Назва правила", kind)
        .citation("Норма словами")
        .area("balance_area")
        .gate(Gate::Close)
        .outcome(Outcome::Warn);
    m.owner = "owner_module".to_string();
    m
}

fn full_finding(doc: u128, key: &str) -> Finding {
    Finding::new("Повідомлення знахідки")
        .org(Id::from_u128(7))
        .document(Id::from_u128(doc))
        .details(json!({"figure": "123.45"}))
        .key(json!({"account": key}))
        .magnitude(Decimal::new(98765, 2))
        .at(day(2026, 1, 20))
        .field("goods[0].qty")
        .cause("Причина знахідки")
        .fix("Як виправити знахідку")
        .link(Link::Report {
            code: "account_card".into(),
            params: json!({"account": key}),
        })
        .until(day(2026, 2, 15))
}

#[test]
fn every_field_of_a_finding_of_a_rule_is_in_the_remark() {
    let meta = rule_meta(InvariantKind::Document);
    let f = full_finding(9, "671");
    let r = super::rules::remark_of(
        &meta,
        &f,
        Outcome::Warn,
        Some("Документ № 1".into()),
        Some(Seen {
            first: "2026-01-20T10:00:00Z".into(),
            last: "2026-01-21T10:00:00Z".into(),
        }),
    );
    assert_carries(
        &r,
        &[
            "x.rule_code",
            "Назва правила",
            &Id::from_u128(7).to_string(),
            &Id::from_u128(9).to_string(),
            "Документ № 1",
            "123.45",
            "671",
            "987.65",
            "2026-01-20",
            "goods[0].qty",
            "Причина знахідки",
            "Як виправити знахідку",
            "account_card",
            "2026-02-15",
            "2026-01-20T10:00:00Z",
            "2026-01-21T10:00:00Z",
            "Норма словами",
            "balance_area",
            "L2",
            "owner_module",
        ],
    );
    assert_eq!(r.severity(), Severity::Warning);
    assert_eq!(r.blocks(), None, "a warning blocks nothing");
}

#[test]
fn a_blocking_outcome_names_the_gate_and_a_bug_is_a_defect() {
    let meta = rule_meta(InvariantKind::Document);
    let r = super::rules::remark_of(&meta, &full_finding(9, "671"), Outcome::Bug, None, None);
    assert_eq!(r.severity(), Severity::Error);
    assert_eq!(r.blocks(), Some(Gate::Close));
    assert!(r.program_defect);
}

#[test]
fn two_findings_of_a_rule_have_two_identities() {
    let meta = core(super::Rules.meta());
    let doc_meta = rule_meta(InvariantKind::Document);
    let state_meta = rule_meta(InvariantKind::State);
    let id = |m: &RuleMeta, f: &Finding| {
        let r = super::rules::remark_of(m, f, Outcome::Warn, None, None);
        finish(&meta, r, &scope(), day(2026, 2, 10))
            .unwrap()
            .id()
            .clone()
    };
    // Two documents of one month of a rule of a calculator: one key, two documents.
    let a = Finding::new("x")
        .document(Id::from_u128(1))
        .key(json!({"sources": ["s"]}));
    let b = Finding::new("x")
        .document(Id::from_u128(2))
        .key(json!({"sources": ["s"]}));
    assert_ne!(id(&state_meta, &a), id(&state_meta, &b));
    // Two keys of one document.
    assert_ne!(
        id(&doc_meta, &full_finding(1, "361")),
        id(&doc_meta, &full_finding(1, "631"))
    );
    // Two months of a state rule.
    let jan = Finding::new("x")
        .key(json!({"account": "671"}))
        .at(day(2026, 1, 31));
    let feb = Finding::new("x")
        .key(json!({"account": "671"}))
        .at(day(2026, 2, 28));
    assert_ne!(id(&state_meta, &jan), id(&state_meta, &feb));
    // The text is not the identity.
    let one = Finding::new("один текст")
        .key(json!({"account": "671"}))
        .at(day(2026, 1, 31));
    let other = Finding::new("інший текст")
        .key(json!({"account": "671"}))
        .at(day(2026, 1, 31));
    assert_eq!(id(&state_meta, &one), id(&state_meta, &other));
}

fn row(key: &str, diff: i64) -> ReconcileRow {
    ReconcileRow {
        register: "stock".into(),
        register_label: "Запаси".into(),
        resource: "amount".into(),
        resource_label: "Сума".into(),
        measure: "AMOUNT".into(),
        accounts: vec!["281".into()],
        key: key.into(),
        key_values: serde_json::Map::from_iter([("item".to_string(), json!("Цукор"))]),
        register_value: "1000.00".into(),
        ledger_value: "900.00".into(),
        difference: "100.00".into(),
        values: [
            Decimal::new(100_000, 2),
            Decimal::new(90_000, 2),
            Decimal::new(diff, 2),
        ],
    }
}

#[test]
fn every_field_of_a_row_of_the_reconciliation_is_in_the_remark() {
    let r = super::reconciliation::remark_of(
        &row("item=Цукор", 10_000),
        Id::from_u128(7),
        day(2026, 1, 31),
    );
    assert_carries(
        &r,
        &[
            "stock",
            "Запаси",
            "amount",
            "Сума",
            "AMOUNT",
            "281",
            "item=Цукор",
            "Цукор",
            "1000.00",
            "900.00",
            "100.00",
            "2026-01-31",
        ],
    );
    assert!(r.program_defect);
    let meta = core(super::Reconciliation.meta());
    let a = finish(&meta, r, &scope(), day(2026, 2, 10)).unwrap();
    let b = finish(
        &meta,
        super::reconciliation::remark_of(
            &row("item=Сіль", 10_000),
            Id::from_u128(7),
            day(2026, 1, 31),
        ),
        &scope(),
        day(2026, 2, 10),
    )
    .unwrap();
    assert_ne!(a.id(), b.id());
}

#[test]
fn every_field_of_a_check_of_the_repost_is_in_the_remarks() {
    let out = RepostCheckOutput {
        ok: false,
        reposted: 12,
        recorders: 11,
        differences: vec![
            RepostDifference {
                document: Id::from_u128(1),
                document_title: "Реалізація № 1".into(),
                date: Some(day(2026, 1, 5)),
                sources: vec!["primary".into()],
            },
            RepostDifference {
                document: Id::from_u128(2),
                document_title: "Реалізація № 2".into(),
                date: Some(day(2026, 1, 6)),
                sources: vec!["costing".into()],
            },
        ],
        errors: vec![RepostRefusal {
            document: Id::from_u128(3),
            message: "Відмова перепроведення".into(),
        }],
    };
    let titles = std::collections::HashMap::from([(Id::from_u128(3), "Акт № 3".to_string())]);
    let remarks = super::repost::remarks_of(&out, &titles);
    assert_eq!(remarks.len(), 3);
    assert_carries(
        &remarks[0],
        &[
            &Id::from_u128(1).to_string(),
            "Реалізація № 1",
            "2026-01-05",
            "primary",
            "\"reposted\":12",
            "\"recorders\":11",
            "\"ok\":false",
        ],
    );
    assert_carries(
        &remarks[2],
        &[
            &Id::from_u128(3).to_string(),
            "Акт № 3",
            "Відмова перепроведення",
        ],
    );
    assert!(remarks.iter().all(|r| r.program_defect));
    let meta = core(super::Repost.meta());
    let ids: Vec<_> = remarks
        .into_iter()
        .map(|r| {
            finish(&meta, r, &scope(), day(2026, 2, 10))
                .unwrap()
                .id()
                .clone()
        })
        .collect();
    assert_ne!(ids[0], ids[1]);
    assert_ne!(ids[1], ids[2]);
}

#[test]
fn every_field_of_a_warning_of_a_document_is_in_the_remark() {
    let mut w = FieldError::new("goods[1].price", "Ціна нижча за собівартість");
    w.code = Some("BELOW_COST".into());
    w.rule = Some("min_price".into());
    w.params = Some(json!({"cost": "10.00"}));
    w.pointer = Some("/tables/goods/1/price".into());
    let r = super::document_warnings::remark_of(
        &w,
        Id::from_u128(5),
        "trade.sales_invoice",
        "Реалізація № 5",
        day(2026, 1, 9),
    );
    assert_carries(
        &r,
        &[
            "goods[1].price",
            "Ціна нижча за собівартість",
            "BELOW_COST",
            "min_price",
            "10.00",
            "/tables/goods/1/price",
            "trade.sales_invoice",
            "Реалізація № 5",
            "2026-01-09",
        ],
    );
    assert_eq!(
        r.requires_codes()[0].as_str(),
        "document:trade.sales_invoice:READ"
    );
    let meta = core(super::DocumentWarnings.meta());
    let a = finish(&meta, r, &scope(), day(2026, 2, 10)).unwrap();
    let mut w2 = w.clone();
    w2.field = "goods[2].price".into();
    let b = finish(
        &meta,
        super::document_warnings::remark_of(
            &w2,
            Id::from_u128(5),
            "trade.sales_invoice",
            "Реалізація № 5",
            day(2026, 1, 9),
        ),
        &scope(),
        day(2026, 2, 10),
    )
    .unwrap();
    assert_ne!(a.id(), b.id());
}

#[test]
fn the_core_gives_ordinals_to_a_clash_and_makes_both_not_markable() {
    let meta = core(super::Reconciliation.meta());
    let one = finish(
        &meta,
        super::reconciliation::remark_of(&row("k", 1), Id::from_u128(7), day(2026, 1, 31)),
        &scope(),
        day(2026, 2, 10),
    )
    .unwrap();
    let mut both = vec![one.clone(), one];
    // A clash is a defect in the key of an adapter, so test builds stop on it.
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        crate::platform::review::run::dedupe(&mut both);
        both
    }));
    match caught {
        // A debug build stops (debug_assert).
        Err(_) => {}
        Ok(both) => {
            assert_ne!(both[0].id(), both[1].id());
            assert!(!both[0].markable() && !both[1].markable());
        }
    }
}

#[test]
fn a_remark_of_a_module_review_with_a_deadline_passed_is_an_error_that_blocks_nothing() {
    use crate::platform::review::{Identity, MarkRule, ReviewMeta};
    let mut meta = ReviewMeta::new(
        "x.debts",
        "Борги",
        "Давні борги",
        Identity::AcrossPeriods,
        MarkRule::Grows,
        crate::platform::review::Source::audit(),
    );
    meta.owner = "x".into();
    let r = Remark::warning("x.debts", "Борг")
        .key(json!({"contract": "1"}))
        .until(day(2026, 2, 1));
    let r = finish(&meta, r, &scope(), day(2026, 2, 10)).unwrap();
    assert_eq!(r.severity(), Severity::Error);
    assert!(r.overdue());
    assert_eq!(r.blocks(), None);
    assert!(!r.markable(), "an ERROR is not marked (§11.3)");
    // A review of a module may give only its own code.
    let wrong = Remark::warning("x.other", "Борг").key(json!({"contract": "1"}));
    assert!(finish(&meta, wrong, &scope(), day(2026, 2, 10)).is_err());
    // Nor may a review of a module make an `ERROR` itself: only a remark that the core made (a
    // rejection by a gate, a diagnostic of a source through the `Adapter` of the platform) keeps
    // its severity, block and code.
    let own = Remark::of(Severity::Error, "x.debts", "Помилка").key(json!({"k": 0}));
    assert!(finish(&meta, own, &scope(), day(2026, 2, 10)).is_err());
    let d = crate::platform::closing::Diagnostic::new(
        crate::closing::Severity::Error,
        "x.source",
        "Помилка",
    );
    let adapted = Remark::from_diagnostic(&d, Some(Gate::Approve)).key(json!({"k": 1}));
    let r = finish(&meta, adapted, &scope(), day(2026, 2, 10)).unwrap();
    assert_eq!(
        (r.severity(), r.blocks(), r.code.as_str()),
        (Severity::Error, Some(Gate::Approve), "x.source")
    );
}

#[test]
fn a_review_with_the_identity_per_period_has_the_period_in_its_key() {
    use crate::platform::review::{Identity, MarkRule, ReviewMeta};
    let mut meta = ReviewMeta::new(
        "x.pay",
        "Зарплата",
        "Відхилення",
        Identity::PerPeriod,
        MarkRule::Same,
        crate::platform::review::Source::audit(),
    );
    meta.owner = "x".into();
    let jan = finish(
        &meta,
        Remark::warning("x.pay", "a")
            .key(json!({"employee": "1"}))
            .at(day(2026, 1, 31)),
        &scope(),
        day(2026, 2, 10),
    )
    .unwrap();
    let feb = finish(
        &meta,
        Remark::warning("x.pay", "a")
            .key(json!({"employee": "1"}))
            .at(day(2026, 2, 28)),
        &scope(),
        day(2026, 3, 10),
    )
    .unwrap();
    assert_eq!(jan.key_value()["period"], "2026-01");
    assert_ne!(jan.id(), feb.id());
}
