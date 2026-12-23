//! `review_sources_complete` for the closing adapters: the remark carries every field of a step
//! diagnostic and of a year check; two diagnostics of one step give two remarks; the same
//! `(code, link)` twice in a step gets ordinals and is not markable.

use chrono::NaiveDate;
use kernel::{Id, Period};
use serde_json::json;

use crate::platform::closing::{Diagnostic, DiagnosticTable, Link, Severity};
use crate::platform::integrity::Gate;
use crate::platform::review::sources::tests::assert_carries;
use crate::platform::review::{Review, ReviewScope};

fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn full(code: &str, link: Option<Link>) -> Diagnostic {
    let mut t = DiagnosticTable::new("tbl_code", "Таблиця розрахунку").column(
        "k",
        "Колонка",
        kernel::trace::Unit::Money,
    );
    t.row(vec![Some("123.45".into())]);
    let mut d = Diagnostic::new(crate::closing::Severity::Warning, code, "Текст діагностики")
        .cause("Причина діагностики")
        .fix("Як виправити діагностику")
        .until(day(2026, 2, 7))
        .table(t);
    if let Some(l) = link {
        d = d.link(l);
    }
    d
}

fn scope() -> ReviewScope {
    ReviewScope {
        org: Id::from_u128(7),
        from: day(2026, 1, 1),
        to: day(2026, 1, 31),
        today: day(2026, 2, 1),
    }
}

#[test]
fn every_field_of_a_diagnostic_of_a_step_is_in_the_remark() {
    let p = Period::new(2026, 1).unwrap();
    let d = full(
        "staff_over",
        Some(Link::Document {
            id: Id::from_u128(4),
        }),
    );
    let r = super::closing::remark_of(("payroll.check", "Перевірка зарплати"), p, &d, None);
    assert_carries(
        &r,
        &[
            "staff_over",
            "Текст діагностики",
            "Причина діагностики",
            "Як виправити діагностику",
            &Id::from_u128(4).to_string(),
            "2026-02-07",
            "tbl_code",
            "123.45",
            "payroll.check",
            "Перевірка зарплати",
            "2026-01",
        ],
    );
    assert_eq!(r.severity(), Severity::Warning);
    assert_eq!(r.blocks(), None);
    let err = super::closing::remark_of(
        ("final_checks", "Контрольні перевірки"),
        p,
        &Diagnostic::new(crate::closing::Severity::Error, "engine.x", "Помилка"),
        None,
    );
    assert_eq!(
        err.blocks(),
        Some(Gate::Close),
        "an error of a step blocks the closing"
    );
}

#[test]
fn two_diagnostics_of_one_step_are_two_remarks_and_the_same_link_twice_is_not_markable() {
    use crate::accounting::closing::orchestrator::StepResult;
    let p = Period::new(2026, 1).unwrap();
    let report = Link::Report {
        code: "finance.loans".into(),
        params: json!({}),
    };
    // A step as the core keeps it in the table of the closing periods, read back by the core.
    let kept = json!([{
        "code": "finance.overdue", "label": "Прострочені позики", "order": 1,
        "scope": "EVERY_MONTH", "status": "DONE", "movements": 0, "ranAt": null,
        "diagnostics": [
            serde_json::to_value(full("loan_overdue", Some(report.clone()))).unwrap(),
            serde_json::to_value(full("loan_overdue", Some(report))).unwrap(),
            serde_json::to_value(full("staff_over", Some(Link::Document { id: Id::from_u128(1) }))).unwrap(),
            serde_json::to_value(full("staff_over", Some(Link::Document { id: Id::from_u128(2) }))).unwrap(),
        ],
    }]);
    let step: StepResult = crate::accounting::closing::orchestrator::kept_steps(&kept.to_string())
        .unwrap()
        .remove(0);
    let mut out = Vec::new();
    super::closing::remarks_of_steps(p, &[step], &mut out);
    let meta = crate::platform::review::sources::tests::core(super::closing::Closing.meta());
    let done: Vec<_> = out
        .into_iter()
        .map(|r| crate::platform::review::run::finish(&meta, r, &scope(), day(2026, 2, 1)).unwrap())
        .collect();
    let ids: std::collections::BTreeSet<_> = done.iter().map(|r| r.id().clone()).collect();
    assert_eq!(ids.len(), 4, "four remarks, four identities");
    // One link that names no subject: the contract A would hide B.
    assert!(!done[0].markable() && !done[1].markable());
    // a document each: markable
    assert!(done[2].markable() && done[3].markable());
}

#[test]
fn every_field_of_a_diagnostic_of_a_check_of_the_year_is_in_the_remark() {
    let d = full(
        "line2350_mismatch",
        Some(Link::Report {
            code: "statements".into(),
            params: json!({"year": 2026}),
        }),
    );
    let r = super::year_checks::remark_of(day(2026, 12, 31), &d, None);
    assert_carries(
        &r,
        &[
            "line2350_mismatch",
            "Текст діагностики",
            "Причина діагностики",
            "Як виправити діагностику",
            "statements",
            "2026-02-07",
            "tbl_code",
            "123.45",
            "closing.year",
            "2026-12-31",
        ],
    );
    let end = day(2026, 12, 31);
    let a = super::year_checks::remark_of(end, &full("balance_mismatch", None), None);
    let b = super::year_checks::remark_of(end, &full("line2350_mismatch", None), None);
    assert_ne!(a.code(), b.code());
    assert_ne!(
        super::year_checks::remark_of(day(2025, 12, 31), &full("x", None), None).key_value(),
        super::year_checks::remark_of(end, &full("x", None), None).key_value()
    );
}
