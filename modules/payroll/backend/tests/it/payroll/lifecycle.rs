//! Metadata, document lifecycle, validation and RPC contract of the payroll document.

use engine::prelude::*;
use pretty_assertions::assert_eq;

use super::common::*;

#[test]
fn metadata_is_complete_and_ukrainian() {
    let mut t = app();
    let docs = t.ok("meta.documentTypes", json!({}));
    let ours: Vec<(&str, &str)> = docs
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["module"] == "payroll")
        .map(|d| (d["code"].as_str().unwrap(), d["label"].as_str().unwrap()))
        .collect();
    assert_eq!(
        ours,
        vec![
            ("payroll.accrual", "Нарахування зарплати"),
            ("payroll.salary_payment", "Виплата зарплати"),
            ("hr.hire", "Прийняття на роботу"),
            ("hr.transfer", "Кадрове переведення"),
            ("hr.dismissal", "Звільнення"),
            ("hr.vacation", "Відпустка"),
            ("payroll.sick_leave", "Тимчасова непрацездатність"),
            ("payroll.history", "Початкові дані для середнього заробітку"),
            (
                "payroll.salary_advance",
                "Нарахування за першу половину місяця"
            ),
            ("hr.time_sheet", "Табель обліку використання робочого часу"),
            (
                "payroll.maternity_leave",
                "Відпустка у зв'язку з вагітністю та пологами"
            ),
            ("payroll.average_payment", "Оплата за середнім заробітком"),
            ("payroll.extra_work", "Робота понад норму"),
            ("hr.suspension", "Призупинення дії трудового договору"),
            (
                "hr.suspension_renewal",
                "Відновлення дії трудового договору"
            ),
            ("hr.military_call_up", "Призов на військову службу"),
            ("hr.vacation_compensation", "Компенсація відпустки"),
            (
                "payroll.indexation_base",
                "Встановлення базового місяця індексації"
            ),
            ("payroll.deduction_order", "Утримання з працівника"),
            ("payroll.gph_act", "Акт виконаних робіт (ЦПД, гіг-контракт)"),
            // the full HR records
            ("hr.shift_roster", "Графік змінності"),
            ("hr.staff_schedule", "Штатний розпис"),
            ("hr.vacation_opening", "Введення залишків відпусток"),
            ("hr.salary_change", "Зміна окладів"),
            ("hr.allowance_order", "Призначення / припинення доплати"),
            ("hr.vacation_schedule", "Графік відпусток"),
            ("hr.tck_notice", "Повідомлення до ТЦК"),
            // Ф5 and the military registration
            ("hr.disciplinary_action", "Дисциплінарне стягнення"),
            (
                "hr.disciplinary_removal",
                "Зняття дисциплінарного стягнення"
            ),
            ("hr.incentive_order", "Заохочення"),
            ("hr.business_trip", "Відрядження"),
            ("hr.military_reconciliation", "Звіряння військового обліку"),
            ("hr.reservation", "Бронювання працівника"),
            // The preferential income before the start of accounting.
            (
                "payroll.diia_limit_opening",
                "Дохід спеціалістів Дія Сіті до початку обліку (ліміт 240 000 €)"
            ),
        ]
    );
    let accrual = docs
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["code"] == "payroll.accrual")
        .unwrap();
    let tables: Vec<&str> = accrual["tables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(tables, vec!["accruals", "taxes", "esv", "deductions"]);
    assert_eq!(accrual["numberPrefix"], "НЗ-");
    let payment = docs
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["code"] == "payroll.salary_payment")
        .unwrap();
    assert_eq!(
        payment["basedOn"],
        json!([
            "payroll.accrual",
            "payroll.salary_advance",
            "hr.vacation",
            "hr.dismissal",
            "hr.vacation_compensation",
            "payroll.gph_act"
        ])
    );
    let cats = t.ok("meta.catalogTypes", json!({}));
    let employee = cats
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["code"] == "employee")
        .unwrap();
    assert_eq!(employee["label"], "Працівник");
    assert_eq!(employee["orgScoped"], true);
    // The core's base card (`engine::people`), extended by the module.
    assert_eq!(employee["module"], "engine");
    let names: Vec<&str> = employee["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    // The kind of employment sits next to the person; the terms, pay, taxes and accounts follow the
    // core's dates in the order of filling in.
    assert_eq!(
        names[..12],
        [
            "org",
            "person",
            "rnokpp",
            "employmentType",
            "mainRecord",
            "division",
            "position",
            "hireDate",
            "dismissalDate",
            "contractKind",
            "contractEnd",
            "probationEnd"
        ]
    );
    let facet = |name: &str| {
        employee["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["name"] == name)
            .and_then(|f| f["facet"].as_str())
            .map(str::to_string)
    };
    assert_eq!(facet("employmentType"), None);
    assert_eq!(facet("probationEnd").as_deref(), Some("Строки"));
    assert_eq!(facet("salary").as_deref(), Some("Оплата праці"));
    assert_eq!(facet("iban").as_deref(), Some("Розрахунки"));
    assert_eq!(facet("expense").as_deref(), Some("Облік"));
    for code in ["position", "payroll.accrual_kind", "payroll.gph_contract"] {
        assert!(cats.as_array().unwrap().iter().any(|c| c["code"] == code));
    }
    let regs = t.ok("meta.registers", json!({}));
    for code in ["payroll.accruals", "payroll.taxes", "payroll.deductions"] {
        assert!(
            regs.as_array().unwrap().iter().any(|r| r["code"] == code),
            "{code}"
        );
    }
    let methods = t.ok("rpc.discover", json!({}));
    for name in [
        "payroll.calculate",
        "payroll.preview",
        "payroll.payslip.get",
        "payroll.headcount.get",
        "payroll.vacationBalance.get",
    ] {
        assert!(
            methods["methods"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["name"] == name),
            "{name}"
        );
    }
    // Seeded parameters and the PFU counterparty.
    let params = t.ok("norms.versions.list", json!({"code": "martial_law"}));
    assert_eq!(params[0]["value"], "1");
    let pfu = t.ok(
        "catalog.get",
        json!({"type": "counterparty", "id": t.by_code("counterparty", "pfu")}),
    );
    assert_eq!(pfu["name"], "Пенсійний фонд України");
    let positions = t.ok("catalog.list", json!({"type": "position"}));
    assert_eq!(positions["total"], 5);
}

#[test]
fn new_draft_and_calculate_reuse_the_month_document() {
    let mut t = app();
    let org = t.org("ТОВ «Чернетки»");
    let emp = veteran(&mut t, org, "Чорновий Ч.", "20000");
    let draft = t.ok("doc.new", json!({"type": "payroll.accrual", "org": org}));
    assert_eq!(draft["header"]["period"], "2026-03");
    assert_eq!(draft["date"], "2026-03-31");
    let saved = t.ok(
        "payroll.calculate",
        json!({"org": org, "period": "2026-02"}),
    );
    assert_eq!(saved["status"], "DRAFT");
    assert_eq!(saved["number"], "НЗ-000001");
    assert_eq!(saved["date"], "2026-02-28");
    assert_eq!(saved["header"]["period"], "2026-02");
    // February: 20 working days, full salary
    assert_eq!(rows(&saved, emp, None)[0]["normDays"], 20);
    let again = t.ok(
        "payroll.calculate",
        json!({"org": org, "period": "2026-02", "post": true}),
    );
    assert_eq!(again["id"], saved["id"]);
    assert_eq!(again["number"], "НЗ-000001");
    assert_eq!(again["status"], "POSTED");
    assert!(
        t.changes
            .iter()
            .any(|c| c.entity == "DOCUMENT" && c.action == "POSTED")
    );
    // movements of the document
    let mv = t.ok("doc.movements.get", json!({"id": again["id"]}));
    assert_eq!(mv["gl"].as_array().unwrap().len(), 4);
    let regs: Vec<&str> = mv["registers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["register"].as_str().unwrap())
        .collect();
    assert!(regs.contains(&"payroll.accruals"));
    assert!(regs.contains(&"payroll.taxes"));
    // Unposting removes everything; the deletion mark keeps the document out of the next
    // calculation.
    t.ok("doc.unpost", json!({"id": again["id"]}));
    assert_eq!(t.net(org, "661", "2026-02-28"), Amount::ZERO);
    t.ok("doc.markDeleted", json!({"id": again["id"], "mark": true}));
    let fresh = calculate(&mut t, org, "2026-02");
    assert_ne!(fresh["id"], again["id"]);
    assert_eq!(fresh["version"], 0);
}

#[test]
fn one_posted_payroll_per_month_and_period_checks() {
    let mut t = app();
    let org = t.org("ТОВ «Дублікат»");
    let emp = veteran(&mut t, org, "Дубльований Д.", "20000");
    calculate_post(&mut t, org, "2026-03");
    let salary = kind(&t, "salary");
    let manual = |period: &str, date: &str| {
        json!({"type": "payroll.accrual", "org": org, "date": date,
               "header": {"period": period},
               "tables": {"accruals": [{"employee": emp, "kind": salary, "amount": "100"}]}})
    };
    let err = t.err(
        "doc.save",
        json!({"doc": manual("2026-03", "2026-03-31"), "post": true}),
    );
    assert_eq!(err.code, 1006);
    assert!(err.message.contains("уже проведено"), "{}", err.message);
    let err = t.err(
        "doc.save",
        json!({"doc": manual("2026-04", "2026-03-31"), "post": true}),
    );
    assert_eq!(err.data["messages"][0]["field"], "date");
    let err = t.err(
        "doc.save",
        json!({"doc": manual("2026-4", "2026-04-30"), "post": true}),
    );
    assert_eq!(err.data["messages"][0]["field"], "period");
    let err = t.err("payroll.preview", json!({"org": org, "period": "березень"}));
    assert_eq!(err.data["messages"][0]["field"], "period");
    let err = t.err(
        "payroll.preview",
        json!({"org": Id::new(), "period": "2026-03"}),
    );
    assert_eq!(err.data["messages"][0]["field"], "org");
    // A missing param: a field error.
    let err = t.err("payroll.preview", json!({"org": org}));
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "period");
}

#[test]
fn row_validation() {
    let mut t = app();
    let org = t.org("ТОВ «Рядки»");
    let other = t.org("ТОВ «Чужа»");
    let emp = veteran(&mut t, org, "Свій С.", "20000");
    let stranger = veteran(&mut t, other, "Чужий Ч.", "20000");
    let bonus = kind(&t, "bonus");
    let doc = json!({"type": "payroll.accrual", "org": org, "date": "2026-03-31",
    "header": {"period": "2026-03"},
    "tables": {"accruals": [
        {"employee": emp, "kind": bonus, "amount": "0"},
        {"employee": stranger, "kind": bonus, "amount": "100"},
        {"employee": emp, "kind": bonus, "amount": "100", "actionPeriod": "03.2026"},
        {"employee": emp, "kind": bonus, "amount": "100", "days": -1},
    ]}});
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
            "accruals[0].amount",
            "accruals[1].employee",
            "accruals[2].actionPeriod",
            "accruals[3].days"
        ]
    );
    // empty document
    let err = t.err(
        "doc.save",
        json!({"doc": {"type": "payroll.accrual", "org": org, "date": "2026-03-31",
                        "header": {"period": "2026-03"}, "tables": {"accruals": []}}, "post": true}),
    );
    assert_eq!(err.data["messages"][0]["field"], "accruals");
}

#[test]
fn locked_period_cannot_be_recalculated() {
    let mut t = app();
    let org = t.org("ТОВ «Закритий період»");
    veteran(&mut t, org, "Закритий З.", "20000");
    let feb = calculate_post(&mut t, org, "2026-02");
    t.set_lock(org, Some("2026-02-28"));
    let err = t.err(
        "payroll.calculate",
        json!({"org": org, "period": "2026-02", "post": true}),
    );
    assert_eq!(err.code, 1002);
    let err = t.err("doc.unpost", json!({"id": feb["id"]}));
    assert_eq!(err.code, 1002);
    // A dry calculation is still possible (nothing is written).
    let preview = calculate(&mut t, org, "2026-02");
    assert_eq!(preview["id"], feb["id"]);
    // Repost of the open period works.
    calculate_post(&mut t, org, "2026-03");
    let r = t.ok(
        "doc.repost",
        json!({"org": org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert_eq!(r["reposted"], 1);
    assert_eq!(r["errors"], json!([]));
}

/// A share that is not a fraction stays as typed through the fill (which runs before validation)
/// and is reported as an error of its own field. A draft with it is rejected, never stored (1001);
/// a posting reports it together with the errors of the other fields (the posting probe
/// recalculates without the rejected values).
#[test]
fn a_malformed_share_of_an_order_is_reported_with_the_other_fields() {
    let mut t = app();
    let org = t.org("ТОВ «Частка»");
    let emp = veteran(&mut t, org, "Частка Ч.", "10000");
    let recipient = t.counterparty("Отримувач О.");
    let order = |start: &str| {
        json!({"type": "payroll.deduction_order", "org": org, "date": "2026-03-01",
        "header": {"employee": emp, "kind": "ALIMONY_SHARE", "method": "SHARE", "share": "1//3",
                   "recipient": recipient, "startDate": start, "basis": "Рішення суду № 1"}})
    };
    let fields = |err: &engine::testing::RpcError| -> Vec<String> {
        err.data["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["field"].as_str().unwrap().to_string())
            .collect()
    };
    let err = t.err(
        "doc.save",
        json!({"doc": order("2026-03-01"), "post": false}),
    );
    assert_eq!(err.code, 1001);
    assert_eq!(fields(&err), vec!["share"]);
    let err = t.err("doc.save", json!({"doc": order("березень"), "post": true}));
    assert_eq!(err.code, 1001);
    let got = fields(&err);
    assert!(got.contains(&"share".to_string()), "{got:?}");
    assert!(got.contains(&"startDate".to_string()), "{got:?}");
}
