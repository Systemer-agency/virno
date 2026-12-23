//! «Розрахунково-платіжна відомість», «Розрахункові листки», «Платіжна відомість».

use engine::prelude::*;
use engine::testing::TestFields;
use pretty_assertions::assert_eq;
use print::testing::{
    assert_text, count, document_source, render_document, render_report, report_source,
};

use super::common::*;

struct Fx {
    org: Id,
    bank: Id,
    a: Id,
    b: Id,
    feb_payment: Id,
}

/// Коваленко Ірина Петрівна (№ 0001, менеджер, 20 000 since 2025) and Петренко Андрій
/// Васильович (№ 0002, водій, 15 000, hired on 09.03.2026 by an order). February is paid on
/// 05.03.2026: Коваленко 20 000 − 18% − 5% = 15 400,00.
fn fx(t: &mut TestApp) -> Fx {
    let org = org(t);
    let bank = bank(t, org, "1000000");
    let manager = position(
        t,
        "Менеджер (управитель) з адміністративної діяльності",
        "1231",
    );
    let driver = position(t, "Водій автотранспортних засобів", "8322");
    let a = employee(
        t,
        org,
        "0001",
        "Коваленко Ірина Петрівна",
        "3010000001",
        "20000",
        json!({"hireDate": "2025-01-01", "position": manager,
               "iban": "UA433052990000026201234567890"}),
    );
    let b = employee(
        t,
        org,
        "0002",
        "Петренко Андрій Васильович",
        "3010000002",
        "15000",
        json!({"position": driver}),
    );
    t.post_doc(
        "hr.hire",
        org,
        "2026-03-06",
        json!({"employee": b, "startDate": "2026-03-09", "position": driver, "salary": "15000",
               "workRate": "1"}),
        json!({}),
    );
    let feb = t.ok(
        "payroll.calculate",
        json!({"org": org, "period": "2026-02", "post": true}),
    );
    let mut pay = t.ok(
        "doc.new",
        json!({"type": "payroll.salary_payment", "org": org, "basedOn": feb["id"]}),
    );
    pay["date"] = json!("2026-03-05");
    pay["header"]["bankAccount"] = json!(bank);
    let feb_payment = id_of(&t.save_doc(pay, true));
    Fx {
        org,
        bank,
        a,
        b,
        feb_payment,
    }
}

fn march(t: &mut TestApp, f: &Fx, post: bool) -> Id {
    let doc = t.ok(
        "payroll.calculate",
        json!({"org": f.org, "period": "2026-03", "post": post}),
    );
    id_of(&doc)
}

#[test]
fn payroll_sheet_of_the_first_half_pays_the_advance() {
    let mut t = app();
    let f = fx(&mut t);
    let adv = t.ok(
        "payroll.calculate",
        json!({"org": f.org, "period": "2026-04", "firstHalf": true, "post": true}),
    );
    assert_eq!(adv["type"], "payroll.salary_advance");
    let src = document_source(&t, id_of(&adv), None);
    let d = &src.data;
    assert_eq!(d["caption"], "за квітень 2026 р. (перша половина місяця)");
    // April 2026: 22 working days, 11 of them on 1–15 April.
    // Коваленко: 20 000 × 11 / 22 = 10 000,00; PDFO 18% 1 800,00, military levy 5% 500,00,
    // to pay 7 700,00. Петренко: 15 000 × 11 / 22 = 7 500,00; PDFO 1 350,00, military levy
    // 375,00, to pay 5 775,00. The sheet pays 7 700,00 + 5 775,00 = 13 475,00: the column
    // «до виплати», not «аванс … до розрахунку».
    let row = |i: usize, col: usize| d["rows"][i][col].clone();
    assert_eq!(row(0, 2), "Коваленко Ірина Петрівна");
    assert_eq!(row(0, 5), "11");
    assert_eq!(row(0, 11), "10 000,00");
    assert_eq!(row(0, 14), "");
    assert_eq!(row(0, 15), "2 300,00");
    assert_eq!(row(0, 16), "");
    assert_eq!(row(0, 17), "7 700,00");
    assert_eq!(row(1, 11), "7 500,00");
    assert_eq!(row(1, 16), "");
    assert_eq!(row(1, 17), "5 775,00");
    assert_eq!(d["totals"][16], "");
    assert_eq!(d["totals"][17], "13 475,00");
    assert_eq!(d["toPay"], "13 475,00");
    assert_eq!(
        d["words"],
        "Тринадцять тисяч чотириста сімдесят п'ять гривень 00 копійок"
    );
    let form = render_document(&t, id_of(&adv), None);
    assert_text(
        &form.text,
        &[
            "РОЗРАХУНКОВО-ПЛАТІЖНА ВІДОМІСТЬ",
            "13 475,00",
            "Тринадцять тисяч чотириста сімдесят п'ять гривень 00 копійок",
        ],
    );
}

#[test]
fn payroll_sheet_of_the_month() {
    let mut t = app();
    let f = fx(&mut t);
    let id = march(&mut t, &f, true);
    let src = document_source(&t, id, None);
    assert_eq!(
        src.file_name,
        "Розрахунково-платіжна відомість НЗ-000002 від 31.03.2026.pdf"
    );
    let d = &src.data;
    assert_eq!(d["frame"]["landscape"], true);
    assert_eq!(d["caption"], "за березень 2026 р.");
    assert_eq!(d["org"]["code"], EDRPOU);
    // Коваленко: 22 of 22 working days, 20 000; PDFO 18% 3 600, military levy 5% 1 000,
    // to pay 15 400, ESV 22% 4 400.
    // Петренко: 9–31 March, 17 of 22 working days: 15 000 × 17 / 22 = 11 590,91; PDFO
    // 2 086,36 (11 590,91 × 18% = 2 086,3638); military levy 579,55 (579,5455); to pay
    // 11 590,91 − 2 086,36 − 579,55 = 8 925,00; ESV 22% = 2 550,00 (2 550,0002).
    assert_eq!(
        d["rows"],
        json!([
            [
                "1",
                "0001",
                "Коваленко Ірина Петрівна",
                "Менеджер (управитель) з адміністративної діяльності",
                "20 000,00",
                "22",
                "20 000,00",
                "",
                "",
                "",
                "",
                "20 000,00",
                "3 600,00",
                "1 000,00",
                "",
                "4 600,00",
                "",
                "15 400,00",
                "4 400,00"
            ],
            [
                "2",
                "0002",
                "Петренко Андрій Васильович",
                "Водій автотранспортних засобів",
                "15 000,00",
                "17",
                "11 590,91",
                "",
                "",
                "",
                "",
                "11 590,91",
                "2 086,36",
                "579,55",
                "",
                "2 665,91",
                "",
                "8 925,00",
                "2 550,00"
            ],
        ])
    );
    assert_eq!(
        d["rows"][0].as_array().unwrap().len(),
        mod_payroll::payroll::documents::payroll_accrual::print::payroll_sheet::SHEET_COLUMNS
    );
    // totals: 31 590,91 accrued, 5 686,36 + 1 579,55 = 7 265,91 withheld, 24 325,00 to pay,
    // ESV 6 950,00
    assert_eq!(
        d["totals"],
        json!([
            "",
            "",
            "Разом",
            "працівників: 2",
            "",
            "",
            "31 590,91",
            "",
            "",
            "",
            "",
            "31 590,91",
            "5 686,36",
            "1 579,55",
            "",
            "7 265,91",
            "",
            "24 325,00",
            "6 950,00"
        ])
    );
    assert_eq!(d["toPay"], "24 325,00");
    assert_eq!(
        d["words"],
        "Двадцять чотири тисячі триста двадцять п'ять гривень 00 копійок"
    );
    assert_eq!(d["signatures"][0]["name"], "Олег БОНДАРЕНКО");
    assert_eq!(d["signatures"][1]["name"], "Марія ШЕВЧЕНКО");

    let form = render_document(&t, id, None);
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &[
            "РОЗРАХУНКОВО-ПЛАТІЖНА ВІДОМІСТЬ",
            "за березень 2026 р.",
            ORG_FULL,
            EDRPOU,
            "НЗ-000002",
            "Нараховано, грн",
            "Утримано, грн",
            "Коваленко Ірина Петрівна",
            "11 590,91",
            "24 325,00",
            "Двадцять чотири тисячі триста двадцять п'ять гривень 00 копійок",
            "Олег БОНДАРЕНКО",
            "Марія ШЕВЧЕНКО",
        ],
    );
    assert_eq!(form.pdf, render_document(&t, id, None).pdf);

    // The report prints the same sheet from the posted documents.
    let r = report_source(
        &t,
        "payroll.sheet",
        json!({"org": f.org, "from": "2026-03-01", "to": "2026-03-31"}),
        None,
    );
    assert_eq!(r.data["rows"], d["rows"]);
    assert_eq!(r.data["number"], "");
    assert_eq!(
        r.file_name,
        "Розрахунково-платіжна відомість за березень 2026 р..pdf"
    );
    // The caption continues the title in the footer, without a comma.
    assert_eq!(
        r.data["frame"]["footer"],
        "Розрахунково-платіжна відомість за березень 2026 р."
    );
    let range = render_report(
        &t,
        "payroll.sheet",
        json!({"org": f.org, "from": "2026-01-01", "to": "2026-03-31"}),
        None,
    );
    assert_eq!(
        range.data()["frame"]["footer"],
        "Розрахунково-платіжна відомість за період з 01.01.2026 по 31.03.2026"
    );
    assert_text(
        &range.text,
        &["Розрахунково-платіжна відомість за період з 01.01.2026 по 31.03.2026"],
    );
    assert!(!range.text.contains("відомість, за"));
    // filtered by an employee
    let only = render_report(
        &t,
        "payroll.sheet",
        json!({"org": f.org, "from": "2026-03-01", "to": "2026-03-31", "employee": f.b}),
        Some("payroll.sheet"),
    );
    assert_eq!(only.data()["rows"].as_array().unwrap().len(), 1);
    assert_eq!(only.data()["toPay"], "8 925,00");
    let _ = f.a;
}

/// Vacation pay accrued by its own order in the month is on the month's sheet: in the column of
/// amounts paid before the payroll and in the month's withholdings.
#[test]
fn payroll_sheet_includes_the_separate_accruals_of_the_month() {
    let mut t = app();
    let f = fx(&mut t);
    history(&mut t, f.org, f.a, "2025-03", "2026-02", "20000");
    // February was also accrued by the payroll, so the initial data for 02.2026 doubles it, and the
    // average is (11 × 20 000 + 40 000) / 365 = 260 000 / 365 = 712,328767… (712,33 in the
    // document)
    t.post_doc(
        "hr.vacation",
        f.org,
        "2026-03-10",
        json!({"employee": f.a, "vacationKind": "ANNUAL", "startDate": "2026-03-16",
               "endDate": "2026-03-22"}),
        json!({}),
    );
    let id = march(&mut t, &f, true);
    let d = document_source(&t, id, None).data;
    let a = &d["rows"][0];
    // salary: 17 of 22 working days (16–20 March is the vacation): 20 000 × 17 / 22 = 15 454,55
    assert_eq!(a[5], "17");
    assert_eq!(a[6], "15 454,55");
    // Vacation pay: 260 000 / 365 × 7 = 4 986,301… → 4 986,30 (it was 7 × 712,33 = 4 986,31);
    // accrued in all 20 440,85.
    assert_eq!(a[8], "4 986,30");
    assert_eq!(a[11], "20 440,85");
    // The month's PDFO, 18% of 20 440,85, is 3 679,35, and the military levy 5% is 1 022,04. The
    // order withheld 897,53 and 249,32 and pays 4 986,30 − 897,53 − 249,32 = 3 839,45 before the
    // vacation; the payroll pays 20 440,85 − 3 679,35 − 1 022,04 − 3 839,45 = 11 900,01.
    assert_eq!(a[12], "3 679,35");
    assert_eq!(a[13], "1 022,04");
    assert_eq!(a[14], "");
    assert_eq!(a[16], "3 839,45");
    assert_eq!(a[17], "11 900,01");
}

#[test]
fn payslips_of_the_payroll_and_of_the_report() {
    let mut t = app();
    let f = fx(&mut t);
    let id = march(&mut t, &f, true);
    let src = document_source(&t, id, Some("payroll.payslip"));
    assert_eq!(
        src.file_name,
        "Розрахункові листки НЗ-000002 від 31.03.2026.pdf"
    );
    let d = &src.data;
    assert_eq!(d["period"], "за березень 2026 р.");
    let slips = d["slips"].as_array().unwrap();
    assert_eq!(slips.len(), 2);
    // Коваленко: owed 15 400 for February on 1 March, paid on 5 March; March 20 000 − 4 600
    let a = &slips[0];
    assert_eq!(a["employee"]["name"], "Коваленко Ірина Петрівна");
    assert_eq!(a["employee"]["tabNumber"], "0001");
    assert_eq!(a["employee"]["salary"], "20 000,00");
    assert_eq!(a["opening"], "15 400,00");
    // Every row shows its calculation from the stored explanation.
    assert_eq!(
        a["accrued"],
        json!([[
            "Оплата за окладом",
            "22",
            "20 000,00",
            "20 000,00 × 1 × 22 дн. / 22 дн. = 20 000,00"
        ]])
    );
    assert_eq!(a["accruedTotal"], "20 000,00");
    assert_eq!(
        a["withheld"],
        json!([
            [
                "ПДФО",
                "3 600,00",
                // No application, but 20 000,00 is above the limit 4 660,00: the reason is the
                // limit (пп. 169.4.1 before пп. 169.2.2 ПКУ).
                "20 000,00 × 18 % = 3 600,00; пільгу не застосовано: дохід 20 000,00 перевищує граничний 4 660,00"
            ],
            ["Військовий збір", "1 000,00", "20 000,00 × 5 % = 1 000,00"]
        ])
    );
    assert_eq!(a["withheldTotal"], "4 600,00");
    assert_eq!(
        a["paid"],
        json!([["Виплата зарплати ВЗП-000001 від 05.03.2026", "15 400,00"]])
    );
    // 15 400 + 20 000 − 4 600 − 15 400 = 15 400
    assert_eq!(a["closing"], "15 400,00");
    assert_eq!(
        a["info"],
        json!([
            ["Податкова соціальна пільга", "0,00", ""],
            [
                "ЄСВ, нарахований роботодавцем (не утримується)",
                "4 400,00",
                "20 000,00 × 22 % = 4 400,00"
            ],
        ])
    );
    // Петренко: hired on 9 March; 11 590,91 − 2 665,91 = 8 925,00
    let b = &slips[1];
    assert_eq!(b["opening"], "0,00");
    assert_eq!(
        b["accrued"],
        json!([[
            "Оплата за окладом (09.03.2026 – 31.03.2026)",
            "17",
            "11 590,91",
            // 15 000 × 17 / 22 = 11 590,909… → 11 590,91
            "15 000,00 × 1 × 17 дн. / 22 дн. = 11 590,91"
        ]])
    );
    assert_eq!(b["paid"], json!([]));
    assert_eq!(b["closing"], "8 925,00");

    let form = render_document(&t, id, Some("payroll.payslip"));
    assert_eq!(form.pages, 1);
    assert_eq!(count(&form.text, "РОЗРАХУНКОВИЙ ЛИСТОК"), 2);
    assert_text(
        &form.text,
        &[
            "Коваленко Ірина Петрівна",
            "Табельний № 0001",
            "Заборгованість на початок місяця: 15 400,00 грн",
            "Виплата зарплати ВЗП-000001 від 05.03.2026",
            "Заборгованість на кінець місяця (до виплати): 8 925,00 грн",
            // A row's calculation, under its name.
            "20 000,00 × 1 × 22 дн. / 22 дн. = 20 000,00",
            "15 000,00 × 1 × 17 дн. / 22 дн. = 11 590,91",
            EDRPOU,
        ],
    );
    assert_eq!(
        form.pdf,
        render_document(&t, id, Some("payroll.payslip")).pdf
    );

    // The report prints one payslip with the same numbers.
    let params = json!({"org": f.org, "period": "2026-03", "employee": f.a});
    let r = render_report(&t, "payroll.payslip", params, None);
    assert_eq!(
        r.source.file_name,
        "Розрахунковий листок Коваленко Ірина Петрівна березень 2026 р..pdf"
    );
    assert_eq!(r.data()["slips"], json!([a.clone()]));
    assert_eq!(r.pages, 1);

    // Report cells name the payroll's stored explanations only in a build that presents them (the
    // Enterprise module `explanations`); the open build names none (`report.run`,
    // `ReportResult::without_explanations`).
    let rep = t.report(
        "payroll.payslip",
        json!({"org": f.org, "period": "2026-03", "employee": f.a}),
    );
    let named: Vec<String> = rep
        .rows
        .iter()
        .flat_map(|r| std::iter::once(r).chain(r.children.iter()))
        .filter(|r| !r.explain.is_empty())
        .map(|r| r.cells.get_str("name").unwrap_or_default())
        .collect();
    assert!(named.is_empty(), "{named:?}");
}

#[test]
fn payslips_of_a_draft_payroll_include_its_amounts_and_the_watermark() {
    let mut t = app();
    let f = fx(&mut t);
    let id = march(&mut t, &f, false);
    let form = render_document(&t, id, Some("payroll.payslip"));
    let d = form.data();
    assert_eq!(d["frame"]["watermark"], "НЕ ПРОВЕДЕНО");
    // The ledger has 15 400 − 15 400 = 0 at the end of March; the draft adds 15 400 to pay.
    assert_eq!(d["slips"][0]["closing"], "15 400,00");
    assert_eq!(d["slips"][1]["closing"], "8 925,00");
    assert_text(&form.text, &["НЕ ПРОВЕДЕНО"]);
    let sheet = render_document(&t, id, None);
    assert_text(&sheet.text, &["НЕ ПРОВЕДЕНО"]);
}

#[test]
fn payment_sheet_by_bank_and_by_cash() {
    let mut t = app();
    let f = fx(&mut t);
    let src = document_source(&t, f.feb_payment, None);
    assert_eq!(
        src.file_name,
        "Платіжна відомість ВЗП-000001 від 05.03.2026.pdf"
    );
    let d = &src.data;
    assert_eq!(d["cash"], false);
    assert_eq!(
        d["subtitle"],
        "на перерахування заробітної плати на поточні рахунки працівників за лютий 2026 р."
    );
    assert_eq!(d["holder"], "Поточний рахунок");
    assert_eq!(
        d["holderLine"],
        "IBAN UA213223130000026007233566001 у АТ «Укрексімбанк»"
    );
    assert_eq!(
        d["basedOn"],
        "Нарахування зарплати НЗ-000001 від 28.02.2026"
    );
    // A bank transfer register: every employee's РНОКПП and account instead of the position and the
    // signature column.
    assert_eq!(
        d["lines"]["header"],
        json!([
            "№ з/п",
            "Табельний номер",
            "Прізвище, ім'я, по батькові",
            "РНОКПП",
            "Номер рахунку (IBAN)",
            "Сума, грн"
        ])
    );
    assert_eq!(
        d["lines"]["rows"],
        json!([
            [
                "1",
                "0001",
                "Коваленко Ірина Петрівна",
                "3010000001",
                "UA433052990000026201234567890",
                "15 400,00"
            ],
            ["", "", "Разом", "", "", "15 400,00"],
        ])
    );
    assert_eq!(d["total"], "15 400,00");
    assert_eq!(d["words"], "П'ятнадцять тисяч чотириста гривень 00 копійок");
    // The payment is approved by the head, checked by the chief accountant.
    assert_eq!(
        d["signatures"],
        json!([
            {"role": "Керівник", "position": "Директор", "name": "Олег БОНДАРЕНКО"},
            {"role": "Перевірив", "position": "Головний бухгалтер", "name": "Марія ШЕВЧЕНКО"},
            {"role": "Відомість склав", "position": "Бухгалтер", "name": ""},
        ])
    );
    let form = render_document(&t, f.feb_payment, None);
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &[
            "Платіжна відомість № ВЗП-000001 від 5 березня 2026 р.",
            ORG_FULL,
            "Номер рахунку",
            "UA433052990000026201234567890",
            "3010000001",
            "15 400,00",
            "П'ятнадцять тисяч чотириста гривень 00 копійок",
            "Керівник",
            "Олег БОНДАРЕНКО",
            "Марія ШЕВЧЕНКО",
        ],
    );
    assert!(!form.text.contains("Примітка"));
    assert!(!form.text.contains("Підпис про одержання"));
    assert_eq!(form.pdf, render_document(&t, f.feb_payment, None).pdf);

    // A cash payment: the approval of the head, the column to sign and the cashier's remarks.
    let desk = t.catalog("cash_desk", "Основна каса", json!({"org": f.org}));
    let doc = t.doc_json(
        "payroll.salary_payment",
        f.org,
        "2026-03-20",
        json!({"method": "CASH", "cashDesk": desk, "period": "2026-03"}),
        json!({"payments": [
            {"employee": f.a, "account": "661", "amount": "5000"},
            {"employee": f.b, "account": "661", "amount": "3000"},
            {"employee": f.a, "account": "663", "amount": "250.50"},
        ]}),
    );
    let cash = id_of(&t.save_doc(doc, false));
    let form = render_document(&t, cash, None);
    let d = form.data();
    assert_eq!(d["cash"], true);
    assert_eq!(d["holder"], "Основна каса");
    // One line per employee: 5 000 + 250,50 = 5 250,50; 8 250,50 in all.
    assert_eq!(
        d["lines"]["rows"][0],
        json!([
            "1",
            "0001",
            "Коваленко Ірина Петрівна",
            "Менеджер (управитель) з адміністративної діяльності",
            "5 250,50",
            ""
        ])
    );
    assert_eq!(d["lines"]["rows"][1][4], "3 000,00");
    assert_eq!(
        d["lines"]["rows"][2],
        json!(["", "", "Разом", "", "8 250,50", ""])
    );
    assert_eq!(d["signatures"][0]["position"], "Касир");
    assert_eq!(d["total"], "8 250,50");
    assert_text(
        &form.text,
        &[
            "НЕ ПРОВЕДЕНО",
            "До каси для оплати в строк",
            "Вісім тисяч двісті п'ятдесят гривень 50 копійок",
            "Підпис про одержання",
            "депоновано",
            "Касир",
        ],
    );
    let _ = f.bank;
}

#[test]
fn long_sheets_repeat_the_table_header() {
    let mut t = app();
    let org = org(&mut t);
    let bank = bank(&mut t, org, "10000000");
    let mut ids = Vec::new();
    for i in 0..60 {
        ids.push(employee(
            &mut t,
            org,
            &format!("{:04}", i + 1),
            &format!("Працівник{i:02} Тестовий Іванович"),
            &format!("{:010}", 3_100_000_000u64 + i),
            "10000",
            json!({"hireDate": "2025-01-01"}),
        ));
    }
    let doc = t.ok(
        "payroll.calculate",
        json!({"org": org, "period": "2026-03", "post": true}),
    );
    let id = id_of(&doc);
    let sheet = render_document(&t, id, None);
    assert!(sheet.pages >= 2, "pages: {}", sheet.pages);
    for (i, page) in sheet.page_texts.iter().enumerate() {
        assert_text(page, &[&format!("Сторінка {} з {}", i + 1, sheet.pages)]);
        if page.contains("Тестовий") {
            assert_eq!(count(page, "по батькові, посада"), 1, "page {}", i + 1);
            assert_eq!(count(page, "Нараховано, грн"), 1, "page {}", i + 1);
        }
    }
    // 60 × 10 000 × (1 − 0,23) = 462 000,00
    assert_eq!(sheet.data()["toPay"], "462 000,00");

    // Three payslips or so on a page, none split between pages.
    let slips = render_document(&t, id, Some("payroll.payslip"));
    assert!(slips.pages >= 15, "pages: {}", slips.pages);
    assert_eq!(count(&slips.text, "РОЗРАХУНКОВИЙ ЛИСТОК"), 60);
    for page in &slips.page_texts {
        assert_eq!(
            count(page, "РОЗРАХУНКОВИЙ ЛИСТОК"),
            count(page, "Заборгованість на кінець місяця")
        );
    }

    let mut pay = t.ok(
        "doc.new",
        json!({"type": "payroll.salary_payment", "org": org, "basedOn": id}),
    );
    pay["date"] = json!("2026-03-31");
    pay["header"]["bankAccount"] = json!(bank);
    let pay = id_of(&t.save_doc(pay, true));
    let sheet = render_document(&t, pay, None);
    assert!(sheet.pages >= 2, "pages: {}", sheet.pages);
    for page in sheet.page_texts.iter().filter(|p| p.contains("Тестовий")) {
        assert_eq!(count(page, "Табельний номер"), 1);
    }
    assert_eq!(sheet.data()["total"], "462 000,00");

    // The salary project register: the table header on every page, the employees without a card
    // account named under the table.
    let register = render_document(&t, pay, Some("payroll.bank_register"));
    assert!(register.pages >= 2, "pages: {}", register.pages);
    for (i, page) in register.page_texts.iter().enumerate() {
        assert_text(page, &[&format!("Сторінка {} з {}", i + 1, register.pages)]);
        if page.contains("Тестовий") {
            assert_eq!(count(page, "Номер картрахунку"), 1, "page {}", i + 1);
        }
    }
    assert_eq!(register.data()["total"], "462 000,00");
    assert_eq!(register.data()["count"], 60);
    let _ = ids;
}

#[test]
fn bank_register_of_the_salary_project() {
    let mut t = app();
    let f = fx(&mut t);
    // The salary project contract on the bank account card.
    let mut account = t.ok("catalog.get", json!({"type": "bank_account", "id": f.bank}));
    account["data"]["salaryProjectNumber"] = json!("ЗП-17");
    account["data"]["salaryProjectDate"] = json!("2025-12-01");
    t.ok(
        "catalog.save",
        json!({"type": "bank_account", "item": account}),
    );
    let src = document_source(&t, f.feb_payment, Some("payroll.bank_register"));
    assert_eq!(
        src.file_name,
        "Реєстр зарплатного проєкту ВЗП-000001 від 05.03.2026.pdf"
    );
    let d = &src.data;
    assert_eq!(
        d["title"],
        "Реєстр на зарахування коштів на картрахунки працівників"
    );
    assert_eq!(d["subtitle"], "заробітна плата за лютий 2026 р.");
    assert_eq!(d["account"], "IBAN UA213223130000026007233566001");
    assert_eq!(d["bank"], "АТ «Укрексімбанк», МФО 322313");
    assert_eq!(d["contract"], "№ ЗП-17 від 01.12.2025");
    assert_eq!(d["missing"], "");
    assert_eq!(
        d["lines"]["rows"],
        json!([
            [
                "1",
                "Коваленко Ірина Петрівна",
                "3010000001",
                "UA433052990000026201234567890",
                "15 400,00"
            ],
            ["", "Разом", "", "", "15 400,00"],
        ])
    );
    assert_eq!(d["words"], "П'ятнадцять тисяч чотириста гривень 00 копійок");
    let form = render_document(&t, f.feb_payment, Some("payroll.bank_register"));
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &[
            "Реєстр на зарахування коштів на картрахунки працівників № ВЗП-000001 від 5 березня 2026 р.",
            ORG_FULL,
            "Договір зарплатного проєкту",
            "№ ЗП-17 від 01.12.2025",
            "UA433052990000026201234567890",
            "Усього за реєстром",
            "Олег БОНДАРЕНКО",
            "Марія ШЕВЧЕНКО",
            "Реєстр прийняв",
            "Працівник банку",
        ],
    );
    assert_eq!(
        form.pdf,
        render_document(&t, f.feb_payment, Some("payroll.bank_register")).pdf
    );
}
