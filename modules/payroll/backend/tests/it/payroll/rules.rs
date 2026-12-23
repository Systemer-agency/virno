//! Commit rules that the public API cannot violate: the calculation itself writes the rows they
//! check. So these tests take a posted document, change either the data the rule reads (a
//! back-dated norm added) or the recorder's movements as the rule sees them, and run the rule (the
//! violation cases of the rules' metadata).

use engine::prelude::*;
use engine::{CheckCtx, Invariant, RecorderData};
use mod_payroll::payroll::rules::action_month::EsvBaseByActionMonth;
use mod_payroll::payroll::rules::sick_days::SickLeaveEmployerDays;
use pretty_assertions::assert_eq;

use super::common::*;

/// The data of a posted recorder as the rules see it.
fn recorder(t: &TestApp, id: Id) -> RecorderData {
    t.read(|ctx| {
        let doc = ctx.document(&id)?;
        let mut entries = ctx.gl_entries(&EntryQuery {
            recorder: Some(id),
            ..Default::default()
        })?;
        entries.sort_by_key(|e| (e.moment, e.line_no));
        Ok(RecorderData {
            id,
            org: doc.org,
            doc_type: doc.doc_type.clone(),
            date: doc.date,
            entries,
            movements: ctx.recorder_movements(&id)?,
        })
    })
}

/// The messages a document rule reports for the data.
fn findings(t: &TestApp, rule: &dyn Invariant, data: &RecorderData) -> Vec<String> {
    t.read(|ctx| {
        let check = CheckCtx::new(*ctx)?;
        let mut out = Vec::new();
        rule.check_document(&check, data, &mut out)?;
        Ok(out.into_iter().map(|f| f.message).collect())
    })
}

/// March 2026: a sick leave 02.03–11.03 (an illness: the first five days at the employer's
/// expense) and the payroll of the month.
fn payroll_with_sick_leave(t: &mut TestApp) -> Id {
    let org = t.org("ТОВ «Лікарняні»");
    let emp = veteran(t, org, "Хворенко Харитон Хомович", "20000");
    t.save_doc(
        t.doc_json(
            "payroll.sick_leave",
            org,
            "2026-03-12",
            json!({"employee": emp, "startDate": "2026-03-02", "endDate": "2026-03-11",
                   "certificate": "ЕЛН-1", "cause": "ILLNESS"}),
            json!({}),
        ),
        true,
    );
    doc_id(&calculate_post(t, org, "2026-03"))
}

#[test]
fn a_posted_payroll_satisfies_the_commit_rules_of_wave_9() {
    let mut t = app();
    let id = payroll_with_sick_leave(&mut t);
    let data = recorder(&t, id);
    for rule in [
        &SickLeaveEmployerDays as &dyn Invariant,
        &EsvBaseByActionMonth,
    ] {
        assert_eq!(
            findings(&t, rule, &data),
            Vec::<String>::new(),
            "{}",
            rule.code()
        );
    }
}

#[test]
fn sick_pay_beyond_the_employer_days_is_rolled_back() {
    let mut t = app();
    let id = payroll_with_sick_leave(&mut t);
    // The payroll accrued 5 days at the employer's expense, but the employer days read on the first
    // day of the leave are now 3 (a back-dated norm): 5 > 3.
    t.ok(
        "norms.versions.set",
        json!({"code": "payroll.sick_employer_days", "validFrom": "2026-01-01", "value": "3",
               "status": "ENACTED"}),
    );
    let found = findings(&t, &SickLeaveEmployerDays, &recorder(&t, id));
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("оплачено 5 дн. лікарняного") && found[0].contains("не більше 3"),
        "{}",
        found[0]
    );
}

#[test]
fn an_esv_base_in_another_month_is_rolled_back() {
    let mut t = app();
    let id = payroll_with_sick_leave(&mut t);
    let mut data = recorder(&t, id);
    // March's ESV base (March wages and sick pay) is written for April, a month without accruals:
    // April is «без доходу», March is «не нараховано».
    let mut moved = 0;
    for m in data
        .movements
        .iter_mut()
        .filter(|m| m.register == "payroll.taxes" && m.row.dim("tax") == Some("ESV"))
    {
        for (name, value) in m.row.dims.iter_mut() {
            if name == "actionPeriod" {
                *value = Some("2026-04".to_string());
                moved += 1;
            }
        }
    }
    assert_eq!(moved, 1);
    let found = findings(&t, &EsvBaseByActionMonth, &data);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("база ЄСВ за квітень 2026") && found[0].contains("без доходу"),
        "{}",
        found[0]
    );
}
