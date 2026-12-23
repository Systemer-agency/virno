//! Tests the forms that are always available, `generic_document`, `generic_report` and
//! `accounting_note`: data with hand-computed values, rendering, determinism, multi-page documents
//! with repeated table headers, watermarks.

use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};
use engine::{ReportMeta, ReportResult};
use kernel::Decimal;
use pretty_assertions::assert_eq;
use print::PrintModule;
use print::testing::{
    assert_numbers_whole, assert_text, broken_numbers, count, document_source, normalize,
    pdf_title, render_checked, render_document, render_report, report_source, run_of, text_runs,
};

/// A test document type with a counterparty, an enum, a date and a table of lines; it posts
/// Dt 281 Ct 631 for every line.
fn delivery_type() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new("test_delivery", "Доставка", "Доставки", "test")
            .number_prefix("ДС-")
            .field(FieldMeta::reference("counterparty", "Перевізник", "counterparty").required())
            .field(FieldMeta::enumeration(
                "mode",
                "Спосіб",
                &[("road", "Автомобільний"), ("rail", "Залізничний")],
            ))
            .field(FieldMeta::date("due", "Строк доставки"))
            .field(FieldMeta::boolean("urgent", "Термінова"))
            .table(TableMeta::new(
                "lines",
                "Вантажі",
                vec![
                    FieldMeta::reference("item", "Номенклатура", "item"),
                    FieldMeta::qty("qty", "Кількість"),
                    FieldMeta::price("price", "Ціна"),
                    FieldMeta::amount("amount", "Сума"),
                    FieldMeta::string("note", "Примітка"),
                ],
            )),
        |_ctx, doc| {
            let mut set = MovementSet::new();
            for row in doc.rows("lines") {
                set.entry(
                    GlEntry::new("281", "631", row.get_amount("amount")?)
                        .content("Доставка вантажу"),
                );
            }
            Ok(set)
        },
    )
    .with_recalc(|_ctx, doc| {
        let mut total = Amount::ZERO;
        for row in doc.rows_mut("lines") {
            let sum = row.get_price("price")? * row.get_qty("qty")?;
            row.put("amount", sum);
            total += sum;
        }
        doc.totals.put("total", total);
        Ok(())
    })
}

/// A test act whose service rows split their «Аналітика» block («Розподілити рядок», the appendix
/// «Розподіл рядків»); it posts nothing.
fn split_act_type() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new("test_split_act", "Акт послуг", "Акти послуг", "test")
            .number_prefix("АП-")
            .table(TableMeta::new(
                "services",
                "Послуги",
                vec![
                    FieldMeta::reference("item", "Номенклатура", "item"),
                    FieldMeta::amount("amount", "Сума"),
                    FieldMeta::new("analytics", "Аналітика", engine::meta::FieldKind::Analytics)
                        .split(),
                ],
            )),
        |_ctx, _doc| Ok(MovementSet::new()),
    )
}

/// A draft act of one row of services 10 000,00 split 1 : 2 (3 333,33 and 6 666,67).
pub(crate) fn split_act(t: &mut TestApp, f: &Fx) -> Id {
    let split = json!({"share": "WEIGHT", "parts": [
        {"analytics": {}, "value": "1"},
        {"analytics": {}, "value": "2"},
    ]});
    let doc = t.doc_json(
        "test_split_act",
        f.org,
        "2026-03-16",
        json!({}),
        json!({"services": [{"item": f.item, "amount": "10000.00", "split": split}]}),
    );
    id_of(&t.save_doc(doc, false))
}

/// A test statement like the balance (form № 1-м): a centered line code, the line name indented
/// by its level, an amount; and the year as an integer parameter.
struct TestStatement;

impl Report for TestStatement {
    fn meta(&self) -> ReportMeta {
        ReportMeta::new("test_statement", "Тестовий баланс", "test")
            .param(FieldMeta::reference("org", "Організація", "organization"))
            .param(FieldMeta::int("year", "Рік"))
    }

    fn run(&self, _ctx: &ReadCtx<'_>, _params: &Value) -> Result<ReportResult> {
        let mut r = ReportResult::new(
            "Тестовий баланс",
            "на 31.12.2025",
            vec![
                Column::new("line", "Код рядка", "string"),
                Column::new("label", "Стаття", "string"),
                Column::new("end", "На кінець звітного періоду", "amount"),
            ],
        );
        let row = |level: u32, line: &str, label: &str, amount: &str| {
            ReportRow::new(level)
                .cell("line", line)
                .cell("label", label)
                .amount("end", amount.parse().unwrap())
        };
        r.rows = vec![
            row(0, "1010", "Основні засоби", "216000"),
            row(1, "1011", "первісна вартість", "480000"),
            row(2, "105", "105 Транспортні засоби", "480000"),
            row(1, "1012", "знос", "-264000"),
        ];
        Ok(r)
    }
}

/// A test register in the journal-order form (наказ № 356): the account column without a group,
/// then `credits` columns and «Усього» under the group «З кредиту рахунку 30 в дебет рахунків».
struct TestRegister {
    credits: usize,
}

impl Report for TestRegister {
    fn meta(&self) -> ReportMeta {
        ReportMeta::new(
            &format!("test_register_{}", self.credits),
            "Тестовий журнал",
            "test",
        )
        .param(FieldMeta::reference("org", "Організація", "organization"))
    }

    fn run(&self, _ctx: &ReadCtx<'_>, _params: &Value) -> Result<ReportResult> {
        let group = "З кредиту рахунку 30 в дебет рахунків";
        let mut columns = vec![Column::new("row", "Дата", "string")];
        for i in 0..self.credits {
            columns.push(
                Column::new(&format!("cr_{i}"), &format!("{}", 10 + i), "amount").group(group),
            );
        }
        columns.push(Column::new("crTotal", "Усього", "amount").group(group));
        let mut r = ReportResult::new("Журнал 1", "за березень 2025 р.", columns);
        let mut row = ReportRow::new(0).cell("row", "03.03.2025");
        for i in 0..self.credits {
            row = row.amount(&format!("cr_{i}"), Amount::from_int(1000));
        }
        r.rows
            .push(row.amount("crTotal", Amount::from_int(1000 * self.credits as i64)));
        r.totals
            .put("crTotal", Amount::from_int(1000 * self.credits as i64));
        Ok(r)
    }
}

pub(crate) fn app() -> TestApp {
    TestApp::builder()
        .platform(PrintModule)
        .configure(|app| {
            app.document(delivery_type());
            app.document(split_act_type());
            app.report(TestStatement);
            app.report(TestRegister { credits: 3 });
            app.report(TestRegister { credits: 18 });
        })
        .build()
}

pub(crate) struct Fx {
    pub(crate) org: Id,
    carrier: Id,
    item: Id,
}

pub(crate) fn fx(t: &mut TestApp) -> Fx {
    let org = t.catalog(
        "organization",
        "ТОВ «Друк»",
        json!({"fullName": "Товариство з обмеженою відповідальністю «Друк»", "edrpou": "12345678",
               "ipn": "123456789012", "vatPayer": true, "taxSystem": "GENERAL",
               "address": "01001, м. Київ, вул. Хрещатик, 1",
               "director": "Петренко Петро Петрович", "accountant": "Коваль Ганна Іванівна"}),
    );
    let carrier = t.catalog(
        "counterparty",
        "ФОП Мельник",
        json!({"kind": "FOP", "fullName": "ФОП Мельник Іван Петрович", "edrpou": "2345678901",
               "iban": "UA213223130000026007233566001", "address": "м. Львів"}),
    );
    let item = t.goods("Цукор");
    Fx { org, carrier, item }
}

fn id_of(v: &Value) -> Id {
    Id::parse(v["id"].as_str().unwrap()).unwrap()
}

pub(crate) fn delivery(t: &mut TestApp, f: &Fx, lines: usize, post: bool) -> Id {
    let rows: Vec<Value> = (0..lines)
        .map(|i| json!({"item": f.item, "qty": "2", "price": format!("{}.25", 10 + i), "note": "крихке"}))
        .collect();
    let doc = t.doc_json(
        "test_delivery",
        f.org,
        "2026-03-15",
        json!({"counterparty": f.carrier, "mode": "rail", "due": "2026-03-20", "urgent": true}),
        json!({"lines": rows}),
    );
    id_of(&t.save_doc(doc, post))
}

/// Accounts of the postings are printed with their names.
const DT_281: &str = "281 Товари на складі";
const CT_631: &str = "631 Розрахунки з вітчизняними постачальниками";
const CT_631_TEST: &str =
    "631 Розрахунки з вітчизняними постачальниками: ТОВ «Тестовий контрагент»; Договір №2";

#[test]
fn generic_document_prints_header_fields_tables_and_postings() {
    let mut t = app();
    let f = fx(&mut t);
    let id = delivery(&mut t, &f, 2, true);
    let src = document_source(&t, id, None);
    assert_eq!(src.file_name, "Доставка ДС-000001 від 15.03.2026.pdf");
    let d = &src.data;
    assert_eq!(d["title"], "Доставка");
    assert_eq!(d["number"], "ДС-000001");
    assert_eq!(d["date"], "15 березня 2026 р.");
    assert_eq!(d["frame"]["watermark"], Value::Null);
    // The organization and the carrier with their details; other fields as their display values.
    assert_eq!(d["parties"][0][0], "Організація");
    assert_eq!(d["parties"][0][1]["code"], "12345678");
    assert_eq!(d["parties"][1][0], "Перевізник");
    assert_eq!(d["parties"][1][1]["codeLabel"], "РНОКПП");
    assert_eq!(d["parties"][1][1]["bank"], "АТ «Укрексімбанк»");
    assert_eq!(
        d["fields"],
        json!([
            ["Спосіб", "Залізничний"],
            ["Строк доставки", "20.03.2026"],
            ["Термінова", "Так"]
        ])
    );
    // lines: 2 × 10.25 = 20.50 and 2 × 11.25 = 22.50
    let table = &d["tables"][0]["table"];
    assert_eq!(d["tables"][0]["label"], "Вантажі");
    assert_eq!(
        table["header"],
        json!(["№", "Номенклатура", "Кількість", "Ціна", "Сума", "Примітка"])
    );
    assert_eq!(
        table["rows"],
        json!([
            ["1", "Цукор", "2", "10,25", "20,50", "крихке"],
            ["2", "Цукор", "2", "11,25", "22,50", "крихке"],
        ])
    );
    // Total 20.50 + 22.50 = 43.00.
    assert_eq!(d["totals"], json!([["Усього", "43,00"]]));
    assert_eq!(d["words"], "Сорок три гривні 00 копійок");
    assert_eq!(d["entriesTitle"], "Бухгалтерські проводки");
    assert_eq!(
        d["entries"]["rows"],
        json!([
            ["1", DT_281, CT_631, "20,50", "Доставка вантажу"],
            ["2", DT_281, CT_631, "22,50", "Доставка вантажу"],
            ["", "Разом", "", "43,00", ""],
        ])
    );
    assert_eq!(d["signatures"][0]["name"], "Петро ПЕТРЕНКО");
    assert_eq!(d["signatures"][1]["name"], "Ганна КОВАЛЬ");

    let form = render_checked(src);
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &[
            "Доставка № ДС-000001 від 15 березня 2026 р.",
            "Товариство з обмеженою відповідальністю «Друк»",
            "код за ЄДРПОУ 12345678, ІПН 123456789012, платник ПДВ",
            "ФОП Мельник Іван Петрович",
            "РНОКПП 2345678901, не є платником ПДВ",
            "Залізничний",
            "Вантажі",
            "22,50",
            "Усього:",
            "43,00",
            "Сорок три гривні 00 копійок",
            "Відповідальний за здійснення господарської операції",
            "Петро ПЕТРЕНКО",
            "Бухгалтерські проводки",
            "Доставка вантажу",
            "281 Товари на складі",
        ],
    );
    // The tab title of the browser's PDF viewer: the caption of the form.
    assert_eq!(
        pdf_title(&form.pdf).as_deref(),
        Some("Доставка № ДС-000001 від 15.03.2026")
    );
    let again = render_document(&t, id, None);
    assert_eq!(form.pdf, again.pdf, "deterministic");
}

#[test]
fn long_documents_repeat_the_table_header_on_every_page() {
    let mut t = app();
    let f = fx(&mut t);
    let id = delivery(&mut t, &f, 65, true);
    let form = render_document(&t, id, Some("generic_document"));
    assert!(form.pages >= 2, "{} page(s)", form.pages);
    let mut pages_with_lines = 0;
    for (i, page) in form.page_texts.iter().enumerate() {
        assert_text(page, &[&format!("Сторінка {} з {}", i + 1, form.pages)]);
        if page.contains("крихке") {
            pages_with_lines += 1;
            assert_eq!(
                count(page, "Примітка"),
                1,
                "header of the lines on page {}",
                i + 1
            );
        }
    }
    assert!(pages_with_lines >= 2);
    // Σ 2 × (10.25 + i), i = 0..64 = 2 × (65 × 10.25 + 64 × 65 / 2) = 2 × (666.25 + 2080) = 5492.50
    assert_text(
        &form.text,
        &[
            "5 492,50",
            "П'ять тисяч чотириста дев'яносто дві гривні 50 копійок",
        ],
    );
}

#[test]
fn drafts_print_a_watermark_and_planned_postings() {
    let mut t = app();
    let f = fx(&mut t);
    let id = delivery(&mut t, &f, 1, false);
    let form = render_document(&t, id, None);
    assert_eq!(form.data()["frame"]["watermark"], "НЕ ПРОВЕДЕНО");
    assert_eq!(
        form.data()["entriesTitle"],
        "Бухгалтерські проводки (після проведення)"
    );
    // 2 × 10.25 = 20.50: the entry the posting would make
    assert_eq!(
        form.data()["entries"]["rows"][0],
        json!(["1", DT_281, CT_631, "20,50", "Доставка вантажу"])
    );
    assert_text(&form.text, &["НЕ ПРОВЕДЕНО", "(після проведення)"]);

    t.ok("doc.markDeleted", json!({"id": id, "mark": true}));
    let deleted = render_document(&t, id, None);
    assert_text(&deleted.text, &["ПОЗНАЧЕНО НА ВИЛУЧЕННЯ"]);
}

#[test]
fn accounting_note_of_a_manual_operation_and_opening_balances() {
    let mut t = app();
    let f = fx(&mut t);
    let manual = t.manual(
        f.org,
        "2026-03-10",
        &[("281", "631", "1200.50"), ("644", "631", "240.10")],
    );
    let src = document_source(&t, manual, None);
    assert_eq!(
        src.file_name,
        "Бухгалтерська довідка РО-000001 від 10.03.2026.pdf"
    );
    let d = &src.data;
    assert_eq!(d["title"], "Бухгалтерська довідка");
    assert_eq!(d["operation"], "Ручна операція");
    assert_eq!(
        d["entries"]["rows"],
        json!([
            // The register subconto that the test harness fills (stage 2 of the manual operation);
            // a debit of a stock account takes one unit (no amount without quantity on an empty
            // stock), so the note has a quantity column.
            [
                "1",
                format!("{DT_281}: Тестовий товар; Тестовий склад"),
                CT_631_TEST,
                "1",
                "1 200,50",
                ""
            ],
            ["2", "644 Податковий кредит", CT_631_TEST, "", "240,10", ""],
            ["", "Разом", "", "", "1 440,60", ""],
        ])
    );
    // 1200.50 + 240.10 = 1440.60
    assert_eq!(d["total"], "1 440,60");
    assert_eq!(d["words"], "Одна тисяча чотириста сорок гривень 60 копійок");
    assert_eq!(d["signatures"][1]["name"], "Ганна КОВАЛЬ");
    let form = render_checked(src);
    assert_text(
        &form.text,
        &[
            "Товариство з обмеженою відповідальністю «Друк», ЄДРПОУ 12345678",
            "Бухгалтерська довідка № РО-000001 від 10 березня 2026 р.",
            "Сума проводок:",
            "Одна тисяча чотириста сорок гривень 60 копійок",
            "Склав",
            "Перевірив",
            "Головний бухгалтер",
        ],
    );

    let opening = t.opening(
        f.org,
        "2025-12-31",
        &[("311", "5000", ""), ("401", "", "5000")],
    );
    let d = document_source(&t, opening, None).data;
    assert_eq!(d["operation"], "Введення залишків");
    // Dt 311 Ct 00 5 000.00 and Dt 00 Ct 401 5 000.00
    let rows = d["entries"]["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    // The accounts with their names, the auxiliary account 00 too.
    let sides: Vec<(&str, &str)> = rows[..2]
        .iter()
        .map(|r| (r[1].as_str().unwrap(), r[2].as_str().unwrap()))
        .collect();
    let opening_00 = "00 Допоміжний рахунок (введення залишків)";
    // 311 keeps its bank account (the register `cash` of the core mirrors it)
    assert!(
        sides.contains(&(
            "311 Поточні рахунки в національній валюті: Тестовий рахунок",
            opening_00
        )),
        "{sides:?}"
    );
    assert!(sides.contains(&(opening_00, "401 Статутний капітал")));
    assert_eq!(rows[2], json!(["", "Разом", "", "10 000,00", ""]));
    assert_eq!(d["words"], "Десять тисяч гривень 00 копійок");
}

#[test]
fn generic_report_prints_params_hierarchy_and_totals() {
    let mut t = app();
    let f = fx(&mut t);
    // The bank account the payment comes from has money (311 moves the core register `cash`); the
    // opening is before the period, so the turnovers stay 1 500 + 700.
    t.opening(
        f.org,
        "2025-12-31",
        &[("311", "1000", ""), ("401", "", "1000")],
    );
    t.manual(
        f.org,
        "2026-02-10",
        &[("281", "631", "1500"), ("631", "311", "700")],
    );
    let params = json!({"org": f.org, "from": "2026-01-01", "to": "2026-03-31"});
    let src = report_source(&t, "trial_balance", params.clone(), None);
    assert_eq!(
        src.file_name,
        "Оборотно-сальдова відомість ТОВ «Друк», 01.01.2026–31.03.2026.pdf"
    );
    let d = &src.data;
    assert_eq!(d["title"], "Оборотно-сальдова відомість");
    // 8 columns: landscape
    assert_eq!(d["landscape"], true);
    assert_eq!(d["frame"]["landscape"], true);
    assert_eq!(d["org"]["code"], "12345678");
    // The parameters passed (the organization is printed above the title).
    assert_eq!(
        d["params"],
        json!([
            ["Початок періоду", "01.01.2026"],
            ["Кінець періоду", "31.03.2026"]
        ])
    );
    let table = &d["table"];
    let rows = table["rows"].as_array().unwrap();
    // Group 28 (bold) with the child 281 (level 1); 281: turnover Dt 1500.00.
    let i28 = rows.iter().position(|r| r[0] == "28").unwrap();
    assert_eq!(rows[i28 + 1][0], "281");
    assert_eq!(rows[i28 + 1][4], "1 500,00");
    assert!(table["boldRows"].as_array().unwrap().contains(&json!(i28)));
    assert_eq!(table["levels"][i28 + 1], 1);
    // totals: turnovers 1500 + 700 = 2200.00 on both sides
    let last = rows.last().unwrap();
    assert_eq!(last[0], "Разом");
    assert_eq!(last[4], "2 200,00");
    assert_eq!(last[5], "2 200,00");

    let form = render_report(&t, "trial_balance", params, None);
    assert_text(
        &form.text,
        &[
            "Товариство з обмеженою відповідальністю «Друк», ЄДРПОУ 12345678",
            "Оборотно-сальдова відомість",
            "Початок періоду:",
            "01.01.2026",
            "Товари на складі",
            "2 200,00",
            "Сторінка 1 з 1",
        ],
    );
    // The PDF title is the caption of the report, as in the footer.
    let title = pdf_title(&form.pdf).expect("the report PDF has a title");
    assert!(title.starts_with("Оборотно-сальдова відомість"), "{title}");
    assert_eq!(Some(title.as_str()), d["frame"]["title"].as_str());
    // A report with few columns stays portrait.
    let card = report_source(
        &t,
        "account_analysis",
        json!({"org": f.org, "from": "2026-01-01", "to": "2026-03-31", "account": "631"}),
        None,
    );
    assert_eq!(card.data["landscape"], false);
}

#[test]
fn every_document_and_report_has_generic_forms() {
    let mut t = app();
    let types = t.ok("meta.documentTypes", json!({}));
    for ty in types.as_array().unwrap() {
        assert_eq!(ty["printable"], true, "{}", ty["code"]);
        let forms = ty["printForms"].as_array().unwrap();
        assert_eq!(forms.last().unwrap()["code"], "generic_document");
    }
    let manual = types
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["code"] == "manual_operation")
        .unwrap();
    assert_eq!(
        manual["printForms"],
        json!([
            {"code": "accounting_note", "label": "Бухгалтерська довідка", "default": true},
            {"code": "generic_document", "label": "Документ (загальна форма)", "default": false},
        ])
    );
    let reports = t.ok("meta.reports", json!({}));
    for r in reports.as_array().unwrap() {
        let forms = r["printForms"].as_array().unwrap();
        assert_eq!(
            forms.last().unwrap(),
            &json!({"code": "generic_report", "label": "Звіт (загальна форма)",
                    "default": forms.len() == 1}),
            "{}",
            r["code"]
        );
    }
    // The registers of the journal-order form print their own forms by default.
    let forms_of = |code: &str| {
        reports
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["code"] == code)
            .unwrap()["printForms"][0]
            .clone()
    };
    for code in ["register_356", "journal_order"] {
        assert_eq!(
            forms_of(code),
            json!({"code": "accounting_register_356", "label": "Регістр обліку (наказ № 356)",
                   "default": true})
        );
    }
    assert_eq!(forms_of("general_ledger")["code"], "general_ledger_book");
}

/// Two runs on one baseline (within a quarter of a point).
#[track_caller]
fn same_line(a: &print::testing::TextRun, b: &print::testing::TextRun) {
    assert!(
        (a.y - b.y).abs() < Decimal::new(25, 2),
        "«{}» at y = {} and «{}» at y = {} are not on one line",
        a.text,
        a.y,
        b.text,
        b.y
    );
}

#[test]
fn signatures_of_one_row_share_their_lines() {
    let mut t = app();
    let f = fx(&mut t);
    let id = delivery(&mut t, &f, 1, true);
    let form = render_document(&t, id, None);
    let runs = &text_runs(&form.pdf)[0];
    // The left role takes two lines and the right one fits on one: the signature lines stay level.
    let left_role = run_of(runs, "Відповідальний за здійснення господарської");
    let right_role = run_of(runs, "Відповідальний за правильність її оформлення");
    assert!(
        right_role.y > left_role.y + Decimal::from(5),
        "the right role is level with the 2nd line"
    );
    same_line(run_of(runs, "Директор"), run_of(runs, "Головний бухгалтер"));
    same_line(run_of(runs, "Петро ПЕТРЕНКО"), run_of(runs, "Ганна КОВАЛЬ"));
    let captions: Vec<_> = runs.iter().filter(|r| r.text == "посада").collect();
    assert_eq!(captions.len(), 2);
    same_line(captions[0], captions[1]);
}

/// A document of an individual entrepreneur is not signed «Директор»: a ФОП signs personally,
/// in the status «Фізична особа — підприємець» (ЦКУ ст. 50; Закон № 996-XIV, ст. 9).
#[test]
fn an_entrepreneur_signs_as_an_individual_entrepreneur_not_a_director() {
    let mut t = app();
    let mut f = fx(&mut t);
    f.org = t.catalog(
        "organization",
        "ФОП Левченко",
        json!({"kind": "FOP", "edrpou": "3111111116", "vatPayer": false, "taxSystem": "SINGLE_3",
               "address": "м. Київ", "director": "Левченко Ірина Петрівна"}),
    );
    let id = delivery(&mut t, &f, 1, true);
    let src = document_source(&t, id, None);
    let sig = &src.data["signatures"][0];
    assert_eq!(sig["position"], "Фізична особа — підприємець");
    assert_eq!(sig["name"], "Ірина ЛЕВЧЕНКО");
    let form = render_document(&t, id, None);
    assert_text(
        &form.text,
        &["Фізична особа — підприємець", "Ірина ЛЕВЧЕНКО"],
    );
    assert_eq!(count(&form.text, "Директор"), 0, "{}", form.text);
}

#[test]
fn a_chess_sheet_too_wide_is_split_into_parts_and_amounts_stay_whole() {
    let mut t = app();
    let f = fx(&mut t);
    // Dt 331 from 24 accounts × 432 000.00
    const CREDITS: [&str; 24] = [
        "443", "161", "162", "163", "164", "184", "191", "193", "332", "333", "334", "335", "351",
        "352", "411", "412", "413", "414", "421", "422", "423", "424", "425", "442",
    ];
    let entries: Vec<(&str, &str, &str)> = CREDITS.iter().map(|c| ("331", *c, "432000")).collect();
    t.manual(f.org, "2026-02-10", &entries);
    let params = json!({"org": f.org, "from": "2026-01-01", "to": "2026-03-31",
                        "showSubaccounts": true});
    let src = report_source(&t, "chess_sheet", params.clone(), None);
    let table = &src.data["table"];
    // Дт \ Кт, 24 accounts, Разом: 26 columns, landscape
    assert_eq!(table["header"].as_array().unwrap().len(), 26);
    assert_eq!(src.data["frame"]["landscape"], true);
    // 5 pt: «10 368 000,00» = 8 × 0.556 + 3 × 0.278 + …; the 25 amount columns take 25 × 12 mm,
    // more than 262 mm, so the table is split, and each part repeats the account column
    let parts = table["parts"].as_array().expect("a split table");
    assert!(parts.len() >= 2, "{} part(s)", parts.len());
    assert_eq!(table["size"], 65);
    for (i, p) in parts.iter().enumerate() {
        assert_eq!(p["header"][0], "Дт \\ Кт");
        assert_eq!(p["rows"][0][0], "331");
        assert!(p["caption"].as_str().unwrap().starts_with(&format!(
            "Частина {} з {}",
            i + 1,
            parts.len()
        )));
    }
    // All columns are printed once.
    let printed: usize = parts
        .iter()
        .map(|p| p["header"].as_array().unwrap().len() - 1)
        .sum();
    assert_eq!(printed, 25);
    assert_eq!(
        parts.last().unwrap()["header"]
            .as_array()
            .unwrap()
            .last()
            .unwrap(),
        "Разом"
    );

    let form = render_checked(src);
    assert_numbers_whole(&form.pdf);
    // Every amount is on one line: 432 000.00 per cell, 24 × 432 000.00 = 10 368 000.00 in total.
    let lines: Vec<String> = form
        .page_texts
        .iter()
        .flat_map(|p| p.lines().map(normalize).collect::<Vec<_>>())
        .collect();
    for amount in ["432 000,00", "10 368 000,00"] {
        assert!(
            lines.iter().filter(|l| l.as_str() == amount).count() >= 2,
            "«{amount}» is not printed whole: {lines:?}"
        );
    }
    assert!(!lines.iter().any(|l| l == "000,00" || l == "432"));
    assert_text(&form.text, &["Частина 1 з", "Частина 2 з"]);
    assert_eq!(form.pdf, render_report(&t, "chess_sheet", params, None).pdf);
}

#[test]
fn statement_lines_indent_the_name_not_the_code_and_the_year_is_not_grouped() {
    let mut t = app();
    let f = fx(&mut t);
    let params = json!({"org": f.org, "year": 2025});
    let src = report_source(&t, "test_statement", params, None);
    let d = &src.data;
    assert_eq!(d["params"], json!([["Рік", "2025"]]));
    let table = &d["table"];
    // The code is centered (as on the official form), the name takes the indent.
    assert_eq!(table["aligns"], json!(["center", "left", "right"]));
    assert_eq!(table["levels"], json!([0, 1, 2, 1]));
    let form = render_checked(src);
    assert_text(&form.text, &["Рік:", "2025"]);
    assert!(!normalize(&form.text).contains("2 025"));
    let runs = &text_runs(&form.pdf)[0];
    // Every code stays on the line of its row.
    same_line(run_of(runs, "1011"), run_of(runs, "первісна вартість"));
    same_line(run_of(runs, "105"), run_of(runs, "105 Транспортні засоби"));
    same_line(run_of(runs, "1012"), run_of(runs, "знос"));
    // 3 mm (8.50 pt) per level: level 1 and level 2 against level 0
    let base = run_of(runs, "Основні засоби").x;
    let indent = |text: &str| run_of(runs, text).x - base;
    let near = |a: Decimal, b: &str| (a - b.parse::<Decimal>().unwrap()).abs() < Decimal::new(3, 1);
    assert!(
        near(indent("первісна вартість"), "8.50"),
        "{}",
        indent("первісна вартість")
    );
    assert!(near(indent("105 Транспортні засоби"), "17.01"));
    // The codes are not indented: centered in their column.
    let code_x = |text: &str| run_of(runs, text).x;
    assert!(near(code_x("1010") - code_x("1011"), "0"));
}

/// Paragraphs with amounts and dates at every position of a line.
const RUNNING_TEXT_TYP: &str = r#"#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)
#for p in d.paras [#p #parbreak()]
"#;

/// The same without the page frame of `lib.typ`.
const PLAIN_TEXT_TYP: &str = r#"#let d = json("/data.json")
#set text(font: "Liberation Sans", size: 9pt, lang: "uk")
#set page(paper: "a4", margin: (left: 20mm, right: 15mm, top: 15mm, bottom: 17mm))
#for p in d.paras [#p #parbreak()]
"#;

#[test]
fn numbers_and_dates_are_not_broken_in_running_text() {
    let paras: Vec<String> = (0..90)
        .flat_map(|i| {
            let m = "м".repeat(i);
            [
                format!("{m} на суму 40 600,00 грн, у т. ч. ПДВ 6 766,67 грн"),
                format!("{m} від 31 грудня 2024 р., разом 1 234 567,89"),
            ]
        })
        .collect();
    let data = json!({"frame": print::data::report_frame("Текст", "", false), "paras": paras});
    // Without the rules of `form` lines break inside the amounts and before «р.»: the check sees
    // it.
    let plain = render_checked(PrintSource::new(PLAIN_TEXT_TYP, data.clone(), "Без правил"));
    let broken = broken_numbers(&plain.pdf);
    assert!(
        broken
            .iter()
            .any(|b| b.contains("40\" / \"600,00") || b.contains("6\" / \"766,67")),
        "{broken:#?}"
    );
    assert!(
        broken.iter().any(|b| b.contains("2024\" / \"р.")),
        "{broken:#?}"
    );
    assert!(
        broken.iter().any(|b| b.contains("\" / \"грн")),
        "{broken:#?}"
    );

    let form = render_checked(PrintSource::new(RUNNING_TEXT_TYP, data, "Текст"));
    assert_numbers_whole(&form.pdf);
    for needle in [
        "40 600,00 грн",
        "6 766,67 грн",
        "31 грудня 2024 р.",
        "1 234 567,89",
    ] {
        assert_eq!(count(&form.text, needle), 90, "{needle}");
    }
}

#[test]
fn registers_print_a_two_tier_header_and_wide_ones_go_on_a3() {
    let mut t = app();
    let f = fx(&mut t);
    let params = json!({"org": f.org});
    let src = report_source(&t, "test_register_3", params.clone(), None);
    let table = &src.data["table"];
    // The date spans both tiers, and the 4 amount columns share one group cell.
    assert_eq!(
        table["groups"],
        json!([[null, 1], ["З кредиту рахунку 30 в дебет рахунків", 4]])
    );
    assert!(src.data["frame"].get("paper").is_none());
    let form = render_checked(src);
    assert_text(
        &form.text,
        &[
            "З кредиту рахунку 30 в дебет рахунків",
            "Дата",
            "Усього",
            "3 000,00",
        ],
    );
    assert_eq!(
        count(&form.text, "З кредиту рахунку 30 в дебет рахунків"),
        1
    );
    // 20 columns with a group header: A3 landscape, 6 pt (наказ № 356, п. 16)
    let wide = report_source(&t, "test_register_18", params, None);
    assert_eq!(wide.data["frame"]["paper"], "a3");
    assert_eq!(wide.data["frame"]["landscape"], true);
    assert!(wide.data["table"].get("parts").is_none());
    let form = render_checked(wide);
    assert_numbers_whole(&form.pdf);
    assert_text(&form.text, &["18 000,00"]);
}

/// A stored total that does not read (a damaged document) is an error naming the
/// total, not a form printed without its VAT line or its total.
#[test]
fn a_damaged_total_is_an_error_not_a_form_without_it() {
    let mut t = app();
    let f = fx(&mut t);
    let id = delivery(&mut t, &f, 1, true);
    for (key, label) in [("vat", "ПДВ"), ("total", "Усього")] {
        let path = format!("$.totals.{key}");
        let changed = engine::testing::unguarded(|| {
            t.conn.execute(
                "UPDATE pri_core_documents SET body = json_set(body, ?2, 'зламано') WHERE id = ?1",
                [id.to_string().as_str(), path.as_str()],
            )
        })
        .unwrap();
        assert_eq!(changed, 1);
        let err = t.read(|ctx| {
            Ok(ctx
                .print_document_source(&id, None)
                .map(|_| ())
                .map_err(|e| e.to_string()))
        });
        let err = err.expect_err("a damaged total is printed silently");
        assert!(
            err.contains(&format!("пошкоджений підсумок «{label}»")),
            "{err}"
        );
    }
}
