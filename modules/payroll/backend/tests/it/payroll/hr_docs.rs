//! Personnel documents and catalogs: hire, transfer, dismissal, initial data, employee card.

use engine::prelude::*;
use pretty_assertions::assert_eq;

use super::common::*;

#[test]
fn hire_defines_employment_and_unposting_removes_it() {
    let mut t = app();
    let org = t.org("ТОВ «Кадри»");
    let emp = employee(&mut t, org, "Прийнятий П.", "1", json!({}));
    let mut draft = t.ok("doc.new", json!({"type": "hr.hire", "org": org}));
    assert_eq!(draft["header"]["startDate"], "2026-03-15");
    assert_eq!(draft["header"]["workRate"], "1");
    draft["date"] = json!("2026-03-01");
    draft["header"]["employee"] = json!(emp);
    draft["header"]["startDate"] = json!("2026-03-02");
    draft["header"]["salary"] = json!("30000");
    let hire = t.save_doc(draft, true);
    assert_eq!(hire["number"], "ПР-000001");
    // The order overrides the card salary (1.00): 30 000 for the whole month (2–31 March).
    let doc = calculate(&mut t, org, "2026-03");
    assert_eq!(sum_kind(&t, &doc, emp, "salary"), a("30000.00"));
    // A second hire while employed is rejected.
    let err = t.err(
        "doc.save",
        json!({"doc": t.doc_json("hr.hire", org, "2026-03-10",
            json!({"employee": emp, "startDate": "2026-03-10", "salary": "1000", "workRate": "1"}), json!({})), "post": true}),
    );
    assert_eq!(err.data["messages"][0]["field"], "startDate");
    assert!(err.message.contains("уже працює"), "{}", err.message);
    // Reposting the same hire is fine (its own order is not a conflict).
    t.ok("doc.post", json!({"id": hire["id"]}));
    // Unposting the order removes the employment.
    t.ok("doc.unpost", json!({"id": hire["id"]}));
    let err = t.err("payroll.preview", json!({"org": org, "period": "2026-03"}));
    assert_eq!(err.code, 1006);
}

#[test]
fn transfer_and_dismissal_require_employment() {
    let mut t = app();
    let org = t.org("ТОВ «Накази»");
    let emp = employee(
        &mut t,
        org,
        "Наказовий Н.",
        "20000",
        json!({"hireDate": "2026-02-01"}),
    );
    let err = t.err(
        "doc.save",
        json!({"doc": t.doc_json("hr.transfer", org, "2026-03-01",
            json!({"employee": emp, "effectiveDate": "2026-01-15", "salary": "25000", "workRate": "1"}), json!({})), "post": true}),
    );
    assert!(err.message.contains("не працює"), "{}", err.message);
    let err = t.err(
        "doc.save",
        json!({"doc": t.doc_json("hr.transfer", org, "2026-03-01",
            json!({"employee": emp, "effectiveDate": "2026-03-01", "salary": "0", "workRate": "2"}), json!({})), "post": true}),
    );
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    assert_eq!(fields, vec!["salary", "workRate"]);
    let err = t.err(
        "doc.save",
        json!({"doc": t.doc_json("hr.dismissal", org, "2026-01-30",
            json!({"employee": emp, "dismissalDate": "2026-01-30"}), json!({})), "post": true}),
    );
    assert_eq!(err.data["messages"][0]["field"], "dismissalDate");
    // A vacation after the dismissal date blocks the dismissal.
    vacation(&mut t, org, emp, "2026-03-23", "2026-03-27");
    let err = t.err(
        "doc.save",
        json!({"doc": t.doc_json("hr.dismissal", org, "2026-03-20",
            json!({"employee": emp, "dismissalDate": "2026-03-20"}), json!({})), "post": true}),
    );
    assert!(
        err.message.contains("Після дати звільнення"),
        "{}",
        err.message
    );
}

#[test]
fn part_time_transfer_changes_salary_and_top_up() {
    let mut t = app();
    let org = t.org("ТОВ «Ставка»");
    let emp = veteran(&mut t, org, "Ставковий С.", "12000");
    post_hr(
        &mut t,
        "hr.transfer",
        org,
        "2026-03-01",
        json!({"employee": emp, "effectiveDate": "2026-03-01", "salary": "12000", "workRate": "0.25"}),
    );
    let doc = calculate(&mut t, org, "2026-03");
    // 12 000 × 0.25 = 3 000.00; top-up 8 647 × 0.25 = 2 161.75 < 3 000 → none
    assert_eq!(sum_kind(&t, &doc, emp, "salary"), a("3000.00"));
    assert!(rows(&doc, emp, Some(kind(&t, "min_wage_topup"))).is_empty());
    // The minimum ESV base still applies to the full month: 1 902.34.
    assert_eq!(taxes(&doc, emp)["esv"], "1902.34");
}

#[test]
fn initial_data_validation() {
    let mut t = app();
    let org = t.org("ТОВ «Початкові дані»");
    let emp = veteran(&mut t, org, "Історичний І.", "20000");
    let other_org = t.org("ТОВ «Інша»");
    let stranger = veteran(&mut t, other_org, "Чужий Ч.", "20000");
    let salary = kind(&t, "salary");
    let doc = t.doc_json(
        "payroll.history",
        org,
        "2026-03-01",
        json!({}),
        json!({"rows": [
            {"employee": emp, "period": "2026-03", "kind": salary, "amount": "100"},
            {"employee": emp, "period": "2026-02", "kind": salary, "amount": "0", "excludedDays": 0},
            {"employee": emp, "period": "2026-02", "kind": salary, "amount": "100", "excludedDays": 29},
            {"employee": stranger, "period": "2026-01", "kind": salary, "amount": "100"},
            {"employee": emp, "period": "26-01", "kind": salary, "amount": "100"},
        ]}),
    );
    let err = t.err("doc.save", json!({"doc": doc, "post": true}));
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    assert_eq!(
        fields,
        vec![
            "rows[0].period",
            "rows[1].amount",
            "rows[2].excludedDays",
            "rows[3].employee",
            "rows[4].period"
        ]
    );
    // A valid document holds data from before the start of accounting: no GL entries and no
    // accruals register movements; the averages read the document itself (scenario
    // `payroll/average-initial-data-not-january-turnover`).
    let id = history(
        &mut t,
        org,
        "2026-03-01",
        emp,
        &[("2026-02", "salary", "20000", 3)],
    );
    assert!(t.entries(id).is_empty());
    let movements = t.read(|ctx| ctx.recorder_movements(&id));
    assert!(movements.is_empty());
}

#[test]
fn employee_card_validation() {
    let mut t = app();
    let org = t.org("ТОВ «Картки»");
    let ok = employee(&mut t, org, "  Правильний   Працівник ", "20000", json!({}));
    let item = t.ok("catalog.get", json!({"type": "employee", "id": ok}));
    assert_eq!(item["name"], "Правильний Працівник");
    assert_eq!(item["data"]["expense"]["account"], "92");
    // The percent of the sick pay has no default: 100 % is only for the tenure above eight years
    // (ч. 1 ст. 17 Закону № 1105-XIV).
    assert_eq!(item["data"]["sickPayPercent"], Value::Null);
    let rnokpp = item["data"]["rnokpp"].clone();
    let save = |t: &mut TestApp, data: Value| {
        t.err(
            "catalog.save",
            // A full name, because a single word makes no person card and would be rejected first.
            json!({"type": "employee", "item": {"name": "Тестенко Тест", "data": data}}),
        )
    };
    let err = save(&mut t, json!({"org": org, "rnokpp": "12345"}));
    assert_eq!(err.data["messages"][0]["field"], "data.rnokpp");
    let err = save(&mut t, json!({"org": org, "rnokpp": rnokpp}));
    assert!(
        err.message.contains("уже має основне місце роботи"),
        "{}",
        err.message
    );
    let err = save(
        &mut t,
        json!({"org": org, "rnokpp": next_rnokpp(), "expense": {"account": "361"}}),
    );
    assert_eq!(err.data["messages"][0]["field"], "data.expense.account");
    let err = save(
        &mut t,
        json!({"org": org, "rnokpp": next_rnokpp(), "salary": "-1", "workRate": "0",
               "hireDate": "2026-03-01", "dismissalDate": "2026-02-01"}),
    );
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    // The rules of the core's base card (the dates) run before the payroll ones.
    assert_eq!(
        fields,
        vec!["data.dismissalDate", "data.salary", "data.workRate"]
    );
    // The salary account: a wrong check digit is rejected, a valid one is saved without spaces in
    // upper case.
    let err = save(
        &mut t,
        json!({"org": org, "rnokpp": next_rnokpp(), "iban": "UA433052990000026201234567891"}),
    );
    assert_eq!(err.data["messages"][0]["field"], "data.iban");
    let err = save(
        &mut t,
        json!({"org": org, "rnokpp": next_rnokpp(), "iban": "UA4330529900000262012345678"}),
    );
    assert_eq!(err.data["messages"][0]["field"], "data.iban");
    let with_iban = t.ok(
        "catalog.save",
        json!({"type": "employee", "item": {"name": "З рахунком", "data": {"org": org,
               "rnokpp": next_rnokpp(), "iban": "ua43 3052 9900 0002 6201 2345 6789 0"}}}),
    );
    assert_eq!(with_iban["data"]["iban"], "UA433052990000026201234567890");
    // The same RNOKPP is allowed in another organization.
    let other = t.org("ТОВ «Друга»");
    t.ok(
        "catalog.save",
        json!({"type": "employee", "item": {"name": "Двійник", "data": {"org": other, "rnokpp": rnokpp}}}),
    );
}

#[test]
fn accrual_kind_catalog_is_seeded_and_validated() {
    let mut t = app();
    let list = t.ok("catalog.list", json!({"type": "payroll.accrual_kind"}));
    // 22 standard kinds (with the first-half offset, bonuses by period, hours-based, maternity,
    // civil-law, average pay, severance and нецільова матеріальна допомога) + per diem above the
    // norm + the overtime of the summarized accounting (ст. 61 КЗпП) + the idle time pay (ст. 113
    // КЗпП) + the gig fee of a Дія Сіті resident + the days of a business trip paid by the contract
    // (ч. 5 ст. 121 КЗпП) + the average kept for the military service until 18.07.2022 (ч. 3
    // ст. 119 КЗпП) + the compensation of the delayed wages (Закон № 2050-III) + the average of a
    // forced absence and the difference for a lower-paid work (абз. 2 ч. 2 ст. 7 Закону №
    // 2464-VI) + the pay for the annual break of a gig specialist (ст. 21 Закону № 1667-IX) + the extra pay
    // for the evening hours (ст. 97 КЗпП)
    // + the regular allowance of an order (ст. 97 КЗпП)
    assert_eq!(list["total"], 34);
    let pfu = t.ok(
        "catalog.get",
        json!({"type": "payroll.accrual_kind", "id": kind(&t, "sick_pfu")}),
    );
    assert_eq!(pfu["data"]["debitAccount"], "378");
    assert_eq!(pfu["data"]["creditAccount"], "663");
    assert_eq!(
        pfu["data"]["method$"],
        "Допомога по тимчасовій непрацездатності за рахунок ПФУ (Порядок № 1266)"
    );
    // In додаток Д1, sick pay is category 29 (36 for a person with a disability).
    assert_eq!(pfu["data"]["zoCategory"], "29");
    assert_eq!(pfu["data"]["zoCategoryDisabled"], "36");
    let vac = t.ok(
        "catalog.get",
        json!({"type": "payroll.accrual_kind", "id": kind(&t, "vacation")}),
    );
    assert_eq!(vac["data"]["accrualType"], "10");
    let err = t.err(
        "catalog.save",
        json!({"type": "payroll.accrual_kind", "item": {"name": "Дивний", "data": {"method": "MANUAL", "creditAccount": "631", "debitAccount": "36", "incomeCode": "1a", "zoCategory": "x"}}}),
    );
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    assert_eq!(
        fields,
        vec![
            "data.creditAccount",
            "data.debitAccount",
            "data.incomeCode",
            "data.zoCategory"
        ]
    );
    // A custom manual kind (non-taxable, e.g. material aid within the limit) works in payroll.
    let aid = t.catalog(
        "payroll.accrual_kind",
        "Матеріальна допомога (неоподатковувана)",
        json!({"method": "MANUAL", "creditAccount": "663", "pdfo": false, "militaryLevy": false, "esv": false}),
    );
    let org = t.org("ТОВ «Допомога»");
    let emp = veteran(&mut t, org, "Допоможений Д.", "20000");
    let mut doc = calculate(&mut t, org, "2026-03");
    doc["tables"]["accruals"]
        .as_array_mut()
        .unwrap()
        .push(json!({"employee": emp, "kind": aid, "amount": "1000"}));
    let doc = t.save_doc(doc, true);
    let tx = taxes(&doc, emp);
    // Taxes only on the salary: PDFO 3 600, ВЗ 1 000, ESV 4 400; to pay 21 000 − 4 600 = 16 400.
    assert_eq!(tx["pdfo"], "3600.00");
    assert_eq!(tx["esv"], "4400.00");
    assert_eq!(tx["toPay"], "16400.00");
    assert_eq!(t.net(org, "663", "2026-03-31"), a("-1000.00"));
    assert_eq!(t.net(org, "661", "2026-03-31"), a("-15400.00"));
}

#[test]
fn employees_rpc_shows_status_from_orders() {
    let mut t = app();
    let org = t.org("ТОВ «Стан»");
    let card = veteran(&mut t, org, "Картковий К.", "15000");
    let ordered = employee(&mut t, org, "Наказовий Н.", "1", json!({}));
    let position = t.by_code("position", "accountant");
    post_hr(
        &mut t,
        "hr.hire",
        org,
        "2026-02-02",
        json!({"employee": ordered, "startDate": "2026-02-02", "salary": "18000", "workRate": "1", "position": position}),
    );
    t.post_doc(
        "hr.dismissal",
        org,
        "2026-03-13",
        json!({"employee": ordered, "dismissalDate": "2026-03-13"}),
        json!({}),
    );
    let list = t.ok(
        "payroll.employee.list",
        json!({"org": org, "date": "2026-03-10"}),
    );
    let by_name = |n: &str| {
        list.as_array()
            .unwrap()
            .iter()
            .find(|e| e["name"] == n)
            .unwrap()
            .clone()
    };
    let k = by_name("Картковий К.");
    assert_eq!(k["id"], json!(card));
    assert_eq!(k["employed"], true);
    assert_eq!(k["hireDate"], "2025-01-01");
    assert_eq!(k["salary"], "15000.00");
    let n = by_name("Наказовий Н.");
    assert_eq!(n["employed"], true);
    assert_eq!(n["hireDate"], "2026-02-02");
    assert_eq!(n["dismissalDate"], "2026-03-13");
    assert_eq!(n["salary"], "18000.00");
    assert_eq!(n["position$"], "Бухгалтер");
    // After the dismissal (default date = today 15.03.2026).
    let list = t.ok("payroll.employee.list", json!({"org": org}));
    let n = list
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["name"] == "Наказовий Н.")
        .unwrap();
    assert_eq!(n["employed"], false);
    // March payroll: 2–13 March = 10 working days × 18 000 / 22 = 8 181.82
    let doc = calculate(&mut t, org, "2026-03");
    assert_eq!(sum_kind(&t, &doc, ordered, "salary"), a("8181.82"));
}

/// The code of a position comes from its profession only when the code is blank (`FILLS`, the
/// extension `crate::hr::extensions::position`): a blank code is filled; a user's code is kept, and
/// so is a non-blank malformed value (an object), which the generic field check rejects. Read as
/// text, such a value would count as empty and be replaced with the profession's code.
#[test]
fn the_code_of_a_position_is_filled_from_its_profession_only_when_blank() {
    let mut t = app();
    let prof = t.catalog(
        "hr.profession",
        "Бухгалтер",
        json!({"kpCode": "3433", "edition": "Зміна № 17"}),
    );
    // blank: the code of the profession
    let blank = t.ok(
        "catalog.save",
        json!({"type": "position", "item": {"name": "Бухгалтер", "data": {"profession": prof}}}),
    );
    assert_eq!(blank["data"]["classifierCode"], "3433");
    // Spaces only are blank too.
    let spaces = t.ok(
        "catalog.save",
        json!({"type": "position", "item": {"name": "Бухгалтер 2", "data": {"profession": prof, "classifierCode": "  "}}}),
    );
    assert_eq!(spaces["data"]["classifierCode"], "3433");
    // A malformed non-blank value is not overwritten: the save is rejected on the field.
    let err = t.err(
        "catalog.save",
        json!({"type": "position", "item": {"name": "Бухгалтер 3", "data": {"profession": prof, "classifierCode": {"code": "3433"}}}}),
    );
    assert_eq!(err.code, 1001, "{}", err.message);
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    assert!(fields.contains(&"data.classifierCode"), "{fields:?}");
}
