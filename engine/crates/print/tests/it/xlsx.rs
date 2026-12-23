//! Tests XLSX export of reports. The workbook is unzipped and its XML inspected: outline levels of
//! the grouped rows with the symbols above the children (`summaryBelow="0"`), the merged two-tier
//! header, frozen panes, number formats, conditional formatting, the strings of the title and of
//! «Разом». Then `print.reportXlsx` is tested end to end.

use base64::Engine as _;
use engine::prelude::*;
use engine::report::CellStyle;
use engine::testing::TestApp;
use print::PrintModule;
use print::xlsx::{CONTENT_TYPE, MAX_LEVEL, Requisites, report_to_xlsx};

/// The text of a file of the workbook.
fn part(bytes: &[u8], name: &str) -> String {
    let mut zip = engine::platform::zip::read_zip(bytes, engine::platform::zip::Limits::XLSX)
        .expect("a zip archive");
    let part = zip
        .part(name)
        .expect("a readable part")
        .unwrap_or_else(|| panic!("no {name} in the workbook"));
    String::from_utf8(part).expect("utf-8")
}

/// `<row r="N" …>` element of the sheet.
fn row_tag(sheet: &str, n: u32) -> String {
    let start = sheet
        .find(&format!("<row r=\"{n}\""))
        .unwrap_or_else(|| panic!("no row {n} in {sheet}"));
    let end = sheet[start..].find('>').unwrap_or(0) + start;
    sheet[start..=end].to_string()
}

fn sample() -> ReportResult {
    let mut r = ReportResult::new(
        "Обороти з покупцями",
        "01.01.2025–30.06.2025",
        vec![
            Column::new("row", "Рахунок / Покупець", "string"),
            Column::new("m1_c1", "Оборот Дт", "amount").group("I квартал 2025"),
            Column::new("m2_c1", "Оборот Кт", "amount").group("I квартал 2025"),
            Column::new("m1", "Оборот Дт", "amount").group("Разом"),
            Column::new("m2", "Оборот Кт", "amount").group("Разом"),
            Column::new("date", "Дата", "date"),
        ],
    );
    let mut alfa = ReportRow::new(2)
        .cell("row", "ТОВ «Альфа»")
        .amount("m1_c1", Amount::from_int(1200))
        .amount("m2_c1", Amount::from_int(-100))
        .amount("m1", Amount::from_int(1200))
        .cell("date", "2025-02-10");
    alfa.cell_formats
        .insert("m2_c1".into(), CellStyle::Negative);
    let beta = ReportRow::new(2)
        .cell("row", "ТОВ «Бета»")
        .amount("m1", Amount::from_int(300));
    let sub = ReportRow::new(1)
        .style(RowStyle::Group)
        .cell("row", "361 Розрахунки з вітчизняними покупцями")
        .amount("m1", Amount::from_int(1500))
        .child(alfa)
        .child(beta);
    let mut top = ReportRow::new(0)
        .style(RowStyle::Group)
        .cell("row", "36 Розрахунки з покупцями")
        .amount("m1", Amount::from_int(1500))
        .child(sub);
    top.format = Some(CellStyle::Highlight);
    r.rows.push(top);
    r.totals.put("m1", Amount::from_int(1500));
    r
}

fn requisites() -> Requisites {
    Requisites {
        org_name: "ТОВ «Приклад Трейд»".into(),
        code: "30000015".into(),
        code_caption: "код ЄДРПОУ".into(),
        generated_at: "05.11.2026 10:42".into(),
        prepared_by: None,
        chief_accountant: Some(kernel::SignatoryName::of("Бондаренко Олена Іванівна")),
        signatures: true,
    }
}

#[test]
fn rows_are_grouped_with_the_symbols_above_and_the_header_is_merged() {
    let bytes = report_to_xlsx(&sample(), &requisites()).unwrap();
    let sheet = part(&bytes, "xl/worksheets/sheet1.xml");
    // rows: 1 title, 2 subtitle, 3 enterprise, 4 generated, 5 blank, 6–7 header, 8 «36», 9 «361»,
    // 10 Альфа, 11 Бета, 12 totals
    assert!(
        !row_tag(&sheet, 8).contains("outlineLevel"),
        "{}",
        row_tag(&sheet, 8)
    );
    assert!(
        row_tag(&sheet, 9).contains("outlineLevel=\"1\""),
        "{}",
        row_tag(&sheet, 9)
    );
    assert!(
        row_tag(&sheet, 10).contains("outlineLevel=\"2\""),
        "{}",
        row_tag(&sheet, 10)
    );
    assert!(row_tag(&sheet, 11).contains("outlineLevel=\"2\""));
    assert!(!row_tag(&sheet, 12).contains("outlineLevel"));
    assert!(
        sheet.contains("summaryBelow=\"0\""),
        "group symbols above the children"
    );
    // Two-tier header: the quarter over two columns, a column without a group over both tiers.
    assert!(sheet.contains("<mergeCell ref=\"B6:C6\"/>"), "{sheet}");
    assert!(sheet.contains("<mergeCell ref=\"D6:E6\"/>"), "{sheet}");
    assert!(sheet.contains("<mergeCell ref=\"A6:A7\"/>"), "{sheet}");
    assert!(sheet.contains("<mergeCell ref=\"F6:F7\"/>"), "{sheet}");
    // Frozen under the header and after the first column.
    assert!(sheet.contains("topLeftCell=\"B8\""), "{sheet}");
    // Numbers are numbers: the amount of Альфа in B10, the date as a serial number in F10.
    assert!(sheet.contains("<c r=\"B10\" s="), "{sheet}");
    assert!(sheet.contains("<v>1200</v>"), "{sheet}");
    assert!(sheet.contains("<v>-100</v>"), "{sheet}");
    assert!(
        sheet.contains("<v>45698</v>"),
        "10.02.2025 = 45698: {sheet}"
    );
    assert!(
        sheet.contains("<pageSetup") && sheet.contains("fitToHeight=\"0\""),
        "{sheet}"
    );
    let strings = part(&bytes, "xl/sharedStrings.xml");
    for s in [
        "Обороти з покупцями",
        "Разом",
        "I квартал 2025",
        "Підприємство: ТОВ «Приклад Трейд», код ЄДРПОУ 30000015",
        "Сформовано: 05.11.2026 10:42",
        "Головний бухгалтер ____________ Олена БОНДАРЕНКО",
        "Склав: ____________ ____________",
    ] {
        assert!(strings.contains(s), "no «{s}» in {strings}");
    }
    let styles = part(&bytes, "xl/styles.xml");
    assert!(styles.contains("#,##0.00;[Red]-#,##0.00"), "{styles}");
    assert!(styles.contains("dd.mm.yyyy"), "{styles}");
    // CellStyle: red text of a negative cell, light yellow fill of a highlighted row
    assert!(styles.contains("FFFF0000"), "{styles}");
    assert!(styles.contains("FFFFF2CC"), "{styles}");
    let props = part(&bytes, "docProps/core.xml");
    assert!(
        props.contains("<dc:title>Обороти з покупцями</dc:title>"),
        "{props}"
    );
}

#[test]
fn a_one_tier_header_has_no_merged_cells_and_too_deep_trees_fail() {
    let mut r = ReportResult::new("ОСВ", "", vec![Column::new("a", "Рахунок", "string")]);
    r.rows.push(ReportRow::new(0).cell("a", "361"));
    let bytes = report_to_xlsx(&r, &Requisites::default()).unwrap();
    let sheet = part(&bytes, "xl/worksheets/sheet1.xml");
    assert!(!sheet.contains("mergeCell"), "{sheet}");
    assert!(!sheet.contains("outlineLevel"), "{sheet}");
    // 9 levels: deeper than Excel groups rows
    let mut row = ReportRow::new(MAX_LEVEL + 1).cell("a", "x");
    for level in (0..=MAX_LEVEL).rev() {
        row = ReportRow::new(level).cell("a", "g").child(row);
    }
    let mut deep = ReportResult::new("Глибоко", "", vec![Column::new("a", "А", "string")]);
    deep.rows.push(row);
    let err = report_to_xlsx(&deep, &Requisites::default()).unwrap_err();
    assert_eq!(err.code(), 1006);
    assert!(err.to_string().contains("7 рівнів"), "{err}");
}

#[test]
fn any_report_is_exported_by_print_report_xlsx() {
    let mut t = TestApp::builder().platform(PrintModule).build();
    let org = t.org("ТОВ «Вивантаження»");
    t.manual(
        org,
        "2026-01-15",
        &[("281", "631", "1000"), ("361", "702", "250")],
    );
    let r = t.ok(
        "print.reportXlsx",
        json!({"code": "trial_balance", "params": {"org": org, "from": "2026-01-01", "to": "2026-01-31"}}),
    );
    assert_eq!(r["contentType"], CONTENT_TYPE);
    assert_eq!(r["fileName"], "trial_balance_2026-01-31.xlsx");
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(r["base64"].as_str().unwrap())
        .unwrap();
    assert!(r["rows"].as_u64().unwrap() >= 4, "{r}");
    let strings = part(&bytes, "xl/sharedStrings.xml");
    assert!(strings.contains("Оборотно-сальдова відомість"), "{strings}");
    assert!(
        strings.contains("Підприємство: ТОВ «Вивантаження»"),
        "{strings}"
    );
    // The trial balance is not a register with signatures.
    assert!(!strings.contains("Головний бухгалтер"), "{strings}");
    let sheet = part(&bytes, "xl/worksheets/sheet1.xml");
    assert!(
        sheet.contains("outlineLevel=\"1\""),
        "sub-accounts under synthetic accounts"
    );
    assert!(
        sheet.contains("<v>1250</v>"),
        "the total of turnovers: {sheet}"
    );
    assert_eq!(
        t.err("print.reportXlsx", json!({"code": "nope"})).code,
        1004
    );
}

/// A sorted report is exported in screen order: the client sends the index paths of the rows in its
/// order (`rowOrder`), and the workbook follows them. Paths that name other rows (the data changed
/// since the report was shown) leave the server's order.
#[test]
fn the_xlsx_follows_the_order_of_the_screen() {
    let mut t = TestApp::builder().platform(PrintModule).build();
    let org = t.org("ТОВ «Порядок рядків»");
    t.manual(
        org,
        "2026-01-15",
        &[("281", "631", "1000"), ("361", "702", "250")],
    );
    let params = json!({"org": org, "from": "2026-01-01", "to": "2026-01-31"});
    let run = t.ok(
        "report.run",
        json!({"code": "trial_balance", "params": params}),
    );
    let rows = run["rows"].as_array().expect("rows").clone();
    assert!(rows.len() >= 3, "{run}");
    // The screen: the top rows backwards, the children of each in the order of the server.
    let mut order = Vec::new();
    for i in (0..rows.len()).rev() {
        order.push(i.to_string());
        let kids = rows[i]["children"].as_array().map_or(0, Vec::len);
        for k in 0..kids {
            order.push(format!("{i}/{k}"));
        }
    }
    let first_label = |r: &Value| {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(r["base64"].as_str().unwrap())
            .unwrap();
        let strings = part(&bytes, "xl/sharedStrings.xml");
        // The accounts in the order of their first appearance in the strings of the sheet.
        ["281", "361", "631", "702"]
            .iter()
            .filter_map(|a| strings.find(&format!("<t>{a}")).map(|at| (at, *a)))
            .min()
            .map(|(_, a)| a.to_string())
    };
    let as_formed = t.ok(
        "print.reportXlsx",
        json!({"code": "trial_balance", "params": params}),
    );
    let sorted = t.ok(
        "print.reportXlsx",
        json!({"code": "trial_balance", "params": params, "rowOrder": order}),
    );
    assert_eq!(first_label(&as_formed).as_deref(), Some("281"));
    assert_eq!(first_label(&sorted).as_deref(), Some("702"));
    // An order of other rows: the server's order is kept.
    let stale = t.ok(
        "print.reportXlsx",
        json!({"code": "trial_balance", "params": params, "rowOrder": ["1", "0"]}),
    );
    assert_eq!(first_label(&stale).as_deref(), Some("281"));
    // A row named twice (the count of the rows kept): the order of the server, no row lost.
    let mut twice = order.clone();
    let last = twice.len() - 1;
    twice[last] = twice[0].clone();
    let doubled = t.ok(
        "print.reportXlsx",
        json!({"code": "trial_balance", "params": params, "rowOrder": twice}),
    );
    assert_eq!(first_label(&doubled).as_deref(), Some("281"));
    assert_eq!(doubled["rows"], as_formed["rows"], "{doubled}");
    // Not a list of paths: an input error (1001) on the field, and the server keeps running (a
    // number in the list is a path written as a number, which livr `string` accepts).
    for bad in [json!("0"), json!([["0"]]), json!([""]), json!({"0": 1})] {
        let e = t.err(
            "print.reportXlsx",
            json!({"code": "trial_balance", "params": params, "rowOrder": bad}),
        );
        assert_eq!(e.code, 1001, "{bad}: {} {}", e.message, e.data);
        assert!(e.data.to_string().contains("rowOrder"), "{bad}: {}", e.data);
    }
}

/// For any report, a run of a saved variant (`{variant}`) names the file after the variant; a
/// variant of another report does not.
#[test]
fn the_xlsx_of_a_variant_is_named_by_the_variant() {
    let mut t = TestApp::builder().platform(PrintModule).build();
    let org = t.org("ТОВ «Назва файлу»");
    t.manual(org, "2026-01-15", &[("281", "631", "1000")]);
    let params = t.ok(
        "report.variant.save",
        json!({"kind": "PARAMS", "report": "trial_balance", "name": "ОСВ за січень",
               "spec": {"params": {}}}),
    );
    let other = t.ok(
        "report.variant.save",
        json!({"kind": "PARAMS", "report": "chess_sheet", "name": "Шахова за січень",
               "spec": {"params": {}}}),
    );
    let run = |t: &mut TestApp, code: &str, variant: &Value| {
        t.ok(
            "print.reportXlsx",
            json!({"code": code, "params": {"org": org, "from": "2026-01-01", "to": "2026-01-31",
                                            "variant": variant["id"]}}),
        )["fileName"]
            .clone()
    };
    assert_eq!(
        run(&mut t, "trial_balance", &params),
        "ОСВ_за_січень_2026-01-31.xlsx"
    );
    assert_eq!(
        run(&mut t, "trial_balance", &other),
        "trial_balance_2026-01-31.xlsx"
    );
}
