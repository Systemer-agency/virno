//! Payroll integrity rules: the mirror of `payroll.settlements` on 661 / 663, and turnover
//! registers that must equal the entries of their document. A module document writes both in one
//! posting, so the public API cannot produce a violation. These tests take the movements of a
//! posted document, drop one and run the rule (the violation cases of the rules' metadata), or post
//! a stub document that writes an entry on 661 without its movement.

use engine::prelude::*;
use engine::testing::TestFields;
use engine::{CheckCtx, Invariant, RecorderData};
use mod_payroll::payroll::registers::{
    payroll_accruals::AccrualsMatchLedger, payroll_deductions::DeductionsMatchLedger,
    payroll_taxes::TaxesMatchLedger,
};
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

/// March 2026: a salary of 10 000,00, an alimony of a quarter of the earnings.
fn payroll_with_alimony(t: &mut TestApp) -> (Id, Id, Id) {
    let org = t.org("ТОВ «Розрахунки»");
    let emp = veteran(t, org, "Коваль Андрій Степанович", "10000");
    let recipient = t.counterparty("Коваль Ірина Іванівна");
    t.post_doc(
        "payroll.deduction_order",
        org,
        "2026-03-01",
        json!({"employee": emp, "kind": "ALIMONY_SHARE", "method": "SHARE", "share": "0.25",
               "recipient": recipient, "startDate": "2026-03-01", "basis": "Рішення суду № 1"}),
        json!({}),
    );
    let doc = calculate_post(t, org, "2026-03");
    (org, emp, doc_id(&doc))
}

#[test]
fn a_posted_payroll_satisfies_its_turnover_rules() {
    let mut t = app();
    let (_, _, id) = payroll_with_alimony(&mut t);
    let data = recorder(&t, id);
    for rule in [
        &AccrualsMatchLedger as &dyn Invariant,
        &TaxesMatchLedger,
        &DeductionsMatchLedger,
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
fn an_accrual_without_its_entry_is_rolled_back() {
    let mut t = app();
    let (_, _, id) = payroll_with_alimony(&mut t);
    let mut data = recorder(&t, id);
    // The salary of the month is in the register, its entry Дт 92 Кт 661 10 000,00 is gone.
    let salary = data
        .entries
        .iter()
        .position(|e| e.entry.cr == "661" && e.entry.amount == a("10000"))
        .expect("the salary entry");
    data.entries.remove(salary);
    let found = findings(&t, &AccrualsMatchLedger, &data);
    assert_eq!(found.len(), 1, "{found:?}");
    // Register 10 000,00, credit 661 0,00: the difference 10 000,00.
    assert!(found[0].contains("регістр 10 000,00"), "{}", found[0]);
    assert!(found[0].contains("різниця 10 000,00"), "{}", found[0]);
}

#[test]
fn a_tax_without_its_entry_is_rolled_back() {
    let mut t = app();
    let (_, _, id) = payroll_with_alimony(&mut t);
    let mut data = recorder(&t, id);
    // The PDFO 10 000 × 18 % = 1 800,00 of the register without its entry Дт 661 Кт 641.
    data.entries.retain(|e| e.entry.cr != "641");
    let found = findings(&t, &TaxesMatchLedger, &data);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("Податок: ПДФО"), "{}", found[0]);
    assert!(found[0].contains("регістр 1 800,00"), "{}", found[0]);
}

#[test]
fn a_deduction_without_its_entry_is_rolled_back() {
    let mut t = app();
    let (_, _, id) = payroll_with_alimony(&mut t);
    let mut data = recorder(&t, id);
    // The alimony: (10 000 − 1 800 − 500) × 25 % = 7 700 × 25 % = 1 925,00 withheld, Дт 661 Кт 685.
    let before = data.entries.len();
    data.entries.retain(|e| e.entry.cr != "685");
    assert_eq!(data.entries.len(), before - 1);
    let found = findings(&t, &DeductionsMatchLedger, &data);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("регістр 1 925,00"), "{}", found[0]);
}

#[test]
fn an_entry_on_661_without_its_settlement_movement_is_rolled_back() {
    let mut t = TestApp::builder()
        .module(mod_payroll::PayrollModule)
        .today(date("2026-03-15"))
        .configure(|app| {
            app.document(
                engine::testing::FnDocument::new(
                    DocumentTypeMeta::new("test_wages", "Тест", "Тести", "test")
                        .field(FieldMeta::reference("employee", "Працівник", "employee"))
                        .field(FieldMeta::boolean("moved", "З рухом регістру"))
                        .moves(&["payroll.settlements"]),
                    |ctx, doc| {
                        let chart = ctx.chart()?;
                        let employee = doc.header.req_id("employee", "Працівник")?;
                        let mut set = MovementSet::new();
                        let e = GlEntry::new("92", "661", a("1000"))
                            .cr_by_kind(&chart, [("employee", employee)]);
                        if doc.header.get_bool("moved").unwrap() {
                            mod_payroll::payroll::registers::payroll_settlements::push(
                                &mut set, &chart, e,
                            );
                        } else {
                            set.entry(e);
                        }
                        Ok(set)
                    },
                )
                .checked(),
            );
        })
        .build();
    let org = t.org("ТОВ «Тест»");
    let emp = veteran(&mut t, org, "Коваль Андрій Степанович", "10000");
    let doc = t.doc_json(
        "test_wages",
        org,
        "2026-03-10",
        json!({"employee": emp}),
        json!({}),
    );
    let err = t
        .call("doc.save", json!({"doc": doc, "post": true}))
        .unwrap_err();
    assert_eq!(err.code, 1008, "{}", err.message);
    let codes: Vec<&str> = err.data["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["code"].as_str().unwrap())
        .collect();
    assert_eq!(codes, vec!["payroll.settlements_match_ledger"]);
    // Register 0,00, Кт 661 1 000,00: the register is Кт − Дт, the difference 0 − 1 000 = −1 000.
    let d = &err.data["violations"][0]["details"];
    assert_eq!(d["registerAmount"], "0.00");
    assert_eq!(d["ledgerAmount"], "1000.00");
    // With the movement the document is posted.
    let doc = t.doc_json(
        "test_wages",
        org,
        "2026-03-10",
        json!({"employee": emp, "moved": true}),
        json!({}),
    );
    t.ok("doc.save", json!({"doc": doc, "post": true}));
}
