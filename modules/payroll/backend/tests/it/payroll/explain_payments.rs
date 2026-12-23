//! Payment explanations: the traces of the rows that «Заповнити» fills in `payroll.salary_payment`
//! (rule `payroll.payment_due`, origin `FILL`) and of a row changed by hand («не відтворюється»).

use engine::explain::Lookup;
use engine::prelude::*;
use pretty_assertions::assert_eq;

use super::common::*;

/// Looks up `subject` in the current version of a document.
fn lookup(t: &TestApp, doc: &Value, subject: &str) -> Lookup {
    let id = doc_id(doc);
    let version = doc["version"].as_i64().expect("version");
    t.read(|ctx| ctx.explanation(&id, version, subject))
}

#[test]
fn the_rows_of_a_filled_payment_are_explained() {
    let mut t = app_on("2026-04-07");
    let org = t.org("ТОВ «Виплата з поясненням»");
    let bank = funded_bank_account(&mut t, org, "100000");
    // Net 20 000 − 3 600 − 1 000 = 15 400,00 and 10 000 − 1 800 − 500 = 7 700,00.
    let bondar = veteran(&mut t, org, "Бондар Олег Іванович", "20000");
    let savchuk = veteran(&mut t, org, "Савчук Ірина Олегівна", "10000");
    let payroll = calculate_post(&mut t, org, "2026-03");
    // The first payment for March: Savchuk 5 000,00, entered by hand (the fill gives 7 700,00).
    let first = t.save_doc(
        json!({"type": "payroll.salary_payment", "org": org, "date": "2026-04-03",
               "header": {"period": "2026-03", "method": "BANK", "bankAccount": bank},
               "tables": {"payments": [{"employee": savchuk, "account": "661", "amount": "5000"}]}}),
        true,
    );
    match lookup(&t, &first, "field:payments/0/amount") {
        Lookup::NotReproduced { item, .. } => {
            assert_eq!(item.rule, "payroll.payment_due");
            assert_eq!(item.result.to_string(), "7700.00");
        }
        other => panic!("a row changed by hand: {other:?}"),
    }
    // «Заповнити» for March: Bondar 15 400,00, Savchuk 7 700 − 5 000 = 2 700,00
    let filled = t.ok(
        "payroll.salaryPayment.fill",
        json!({"doc": {"type": "payroll.salary_payment", "org": org, "date": "2026-04-05",
                       "header": {"period": "2026-03", "method": "BANK", "bankAccount": bank}}}),
    );
    let rows = filled["tables"]["payments"].as_array().unwrap().clone();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["employee"], json!(bondar));
    assert_eq!(rows[1]["amount"], "2700.00");
    let saved = t.save_doc(
        json!({"type": "payroll.salary_payment", "org": org, "date": "2026-04-05",
               "header": {"period": "2026-03", "method": "BANK", "bankAccount": bank},
               "tables": {"payments": rows}}),
        true,
    );
    let Lookup::Explained { trace, .. } = lookup(&t, &saved, "field:payments/0/amount") else {
        panic!("Bondar's row is not explained");
    };
    assert_eq!(trace.rule(), "payroll.payment_due");
    assert_eq!(trace.result().to_string(), "15400.00");
    assert_eq!(trace.formula_text(), "due");
    assert_eq!(
        trace.child("due").map(|c| c.rule()),
        Some("payroll.net_pay")
    );
    let Lookup::Explained { trace, .. } = lookup(&t, &saved, "field:payments/1/amount") else {
        panic!("Savchuk's row is not explained");
    };
    assert_eq!(trace.result().to_string(), "2700.00");
    assert_eq!(trace.formula_text(), "due − paidBefore");
    assert!(trace.reason("PAYMENT_PAID_BEFORE").is_some());
    assert!(trace.verify().is_ok());
    println!("The rest of the month:\n{}", trace.to_json());
    let rule = t.read(|ctx| Ok(ctx.app().calc_rule("payroll.payment_due").cloned()));
    println!(
        "In one line: {}",
        engine::explain::text::line(&trace, rule.as_ref())
    );
    let _ = payroll;
}
