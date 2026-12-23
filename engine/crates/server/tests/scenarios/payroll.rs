//! Payroll + cash + closing: the monthly accrual, the payment of wages based on it, the
//! payment of the withheld and accrued taxes, and the closing that requires the payroll.

use engine::prelude::*;
use pretty_assertions::assert_eq;

use crate::common::*;

fn sorted(mut v: Vec<(String, String, Amount)>) -> Vec<(String, String, Amount)> {
    v.sort();
    v
}

#[test]
fn accrual_payment_and_taxes_payment() {
    let mut w = World::new("2026-04-30");
    w.open("100000");
    let org = w.org;
    let emp = w.t.catalog(
        "employee",
        "Іваненко Іван Іванович",
        json!({"org": org, "rnokpp": "3000000101", "salary": "20000", "expense": {"account": "92"},
               "hireDate": "2025-01-01"}),
    );

    // March 2026: 22 weekdays worked of 22 → 20 000.00
    // ПДФО 18% = 3 600.00, ВЗ 5% = 1 000.00, ЄСВ 22% = 4 400.00
    let accrual = w.t.ok(
        "payroll.calculate",
        json!({"org": org, "period": "2026-03", "post": true}),
    );
    assert_eq!(accrual["status"], "POSTED");
    let accrual_id = id(&accrual["id"]);
    assert_eq!(
        sorted(w.entries_of(accrual_id, "primary")),
        vec![
            tr("661", "641", "3600.00"),
            tr("661", "642", "1000.00"),
            tr("92", "651", "4400.00"),
            tr("92", "661", "20000.00"),
        ]
    );
    // To pay: 20 000 − 3 600 − 1 000 = 15 400.00.
    assert_eq!(w.net_sub("661", emp, "2026-03-31"), a("-15400.00"));

    // Wages are paid by bank «на підставі» the accrual.
    let mut pay = w.t.ok(
        "doc.new",
        json!({"type": "payroll.salary_payment", "org": org, "basedOn": accrual_id}),
    );
    assert_eq!(pay["tables"]["payments"][0]["amount"], "15400.00");
    pay["date"] = json!("2026-04-05");
    pay["header"]["bankAccount"] = json!(w.bank);
    let pay = w.t.save_doc(pay, true);
    let pay_id = id(&pay["id"]);
    assert_eq!(
        w.entries_of(pay_id, "primary"),
        vec![tr("661", "311", "15400.00")]
    );

    // `mod-cash` pays the taxes with the tax as the subconto. The PDFO has no default payee (the
    // accounts of the districts of Kyiv), so the accountant enters it on the card of the tax (test
    // details here); the military levy and the ЄСВ use the city accounts that the program seeds.
    let pdfo_card = w.t.by_code("tax", "pdfo");
    w.t.ok(
        "catalog.save",
        json!({"type": "tax", "item": {"id": pdfo_card, "name": "ПДФО", "data": {
            "account": "641", "budgetCode": "11010100", "payeeName": "Тестовий отримувач ПДФО",
            "payeeCode": "49990010", "payeeIban": "UA378999980000000000000000101"}}}),
    );
    let pdfo = w.pay_tax("2026-04-07", "pdfo", "3600");
    let levy = w.pay_tax("2026-04-07", "military_levy", "1000");
    let esv = w.pay_tax("2026-04-07", "esv", "4400");
    assert_eq!(
        w.entries_of(pdfo, "primary"),
        vec![tr("641", "311", "3600.00")]
    );
    assert_eq!(
        w.entries_of(levy, "primary"),
        vec![tr("642", "311", "1000.00")]
    );
    assert_eq!(
        w.entries_of(esv, "primary"),
        vec![tr("651", "311", "4400.00")]
    );

    let pdfo_tax = w.t.by_code("tax", "pdfo");
    assert_eq!(w.net_sub("641", pdfo_tax, "2026-04-30"), Amount::ZERO);
    for acc in ["661", "642", "651"] {
        assert_eq!(w.net(acc, "2026-04-30"), Amount::ZERO, "{acc}");
    }
    // 100 000 − 15 400 − 3 600 − 1 000 − 4 400 = 75 600.00
    assert_eq!(w.bank_balance("2026-04-30"), a("75600.00"));
    assert_eq!(w.net("311", "2026-04-30"), a("75600.00"));

    // The quarterly tax report shows the individual with income code 101.
    let rep = w.t.report(
        "payroll.tax_report",
        json!({"org": org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert_eq!(rep.total("income"), a("20000.00"));
    assert_eq!(rep.total("pdfo"), a("3600.00"));

    // Closing March: the payroll is there; 92 (20 000 + 4 400) is closed to 791.
    let march = w.close("2026-03");
    assert_eq!(step(&march, "payroll.check")["status"], "DONE");
    assert_eq!(w.net("92", "2026-03-31"), Amount::ZERO);
    assert_eq!(w.net("791", "2026-03-31"), a("24400.00"));

    // April cannot be closed without its payroll: the step stops the closing.
    let april = w.t.close_month(json!({"org": org, "period": "2026-04"}));
    assert_eq!(april["closed"], false);
    let check = step(&april, "payroll.check");
    assert_eq!(check["status"], "ERROR");
    assert_eq!(check["diagnostics"][0]["code"], "payroll.month_accrued");
    // The month stays open, and nothing of the attempt remains on the ledger.
    assert_eq!(w.net("791", "2026-04-30"), a("24400.00"));
    w.t.ok(
        "payroll.calculate",
        json!({"org": org, "period": "2026-04", "post": true}),
    );
    w.close("2026-04");
    // April: another 20 000 + 4 400 = 24 400 → 48 800.00 on 791
    assert_eq!(w.net("791", "2026-04-30"), a("48800.00"));
}
