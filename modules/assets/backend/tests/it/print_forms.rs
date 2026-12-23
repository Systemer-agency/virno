//! Print forms of the module: ОЗ-1 (`assets.oz1`, commissioning), ОЗ-3 (`assets.oz3`, liquidation), the act
//! of transfer to the buyer (`assets.sale_act`, sale) and the inventory card ОЗ-6 (`assets.card`,
//! from the report `assets.card`): data, rendering, multi-page documents, watermarks of the
//! document state, determinism. Expected values are computed by hand in the comments.

use crate::common::*;
use engine::prelude::*;
use pretty_assertions::assert_eq;
use print::testing::{
    assert_text, count, document_source, render_checked, render_document, render_report,
    report_source,
};

/// Card data: «Сервер Dell PowerEdge T150», account 104, straight line 36 months, tax group 4
/// with 60 months (the defaults of `card_data`), serial number SN-48213.
fn server(f: &mut Fx) -> Id {
    f.asset(
        "Сервер Dell PowerEdge T150",
        json!({"serialNumber": "SN-48213"}),
    )
}

/// A low-value asset (112, tax group 11): no useful life, depreciated 100% at commissioning.
fn printer(f: &mut Fx) -> Id {
    f.asset(
        "Принтер лазерний",
        json!({"account": "112", "usefulLife": null, "taxUsefulLife": null, "taxGroup": "11"}),
    )
}

/// The card `name` of `catalog_type` for the organization, created once (the place of use and the
/// materially responsible person are references).
fn card(f: &mut Fx, catalog_type: &str, name: &str, data: Value) -> Id {
    let found = f.t.ok(
        "catalog.list",
        json!({"type": catalog_type, "org": f.org, "search": name}),
    );
    match found["items"].as_array().and_then(|i| i.first()) {
        Some(item) => id_of(&item["id"]),
        None => {
            let org = f.org;
            let mut data = data;
            data["org"] = json!(org);
            if catalog_type == "employee" {
                f.t.employee(org, name, data)
            } else {
                f.t.catalog(catalog_type, name, data)
            }
        }
    }
}

/// Commissioning in «Бухгалтерія» with the materially responsible person Коваленко Ігор
/// Петрович (an employee record without a position).
fn commission(f: &mut Fx, on: &str, assets: &[Id], post: bool) -> Id {
    let koval = card(f, "employee", "Коваленко Ігор Петрович", json!({}));
    commission_to(f, on, assets, Some(koval), post)
}

/// Commissioning in «Бухгалтерія» with the materially responsible person `responsible`.
fn commission_to(f: &mut Fx, on: &str, assets: &[Id], responsible: Option<Id>, post: bool) -> Id {
    let place = card(f, "division", "Бухгалтерія", json!({"kind": "ADMIN"}));
    let rows: Vec<Value> = assets.iter().map(|a| json!({"asset": a})).collect();
    let doc = f.t.doc_json(
        "assets.commissioning",
        f.org,
        on,
        json!({"location": place, "responsible": responsible}),
        json!({"assets": rows}),
    );
    id_of(&f.t.save_doc(doc, post)["id"])
}

/// Server 48 000.00 and printer 12 000.00 received on 10.01.2026 and commissioned on 15.01.2026.
fn commissioned(post: bool) -> (Fx, Id, Id, Id) {
    let mut f = print_fx();
    let s = server(&mut f);
    let p = printer(&mut f);
    f.receive("2026-01-10", &[(s, "48000", "20"), (p, "12000", "20")]);
    let id = commission(&mut f, "2026-01-15", &[s, p], post);
    (f, id, s, p)
}

#[test]
fn oz1_data_has_requisites_objects_tax_data_totals_and_words() {
    let (f, id, _, _) = commissioned(true);
    let src = document_source(&f.t, id, None);
    assert_eq!(
        src.file_name,
        "Акт приймання-передачі (внутрішнього переміщення) основних засобів ВЕ-000001 від 15.01.2026.pdf"
    );
    let d = &src.data;
    assert_eq!(
        d["formRef"],
        // наказ Мінстату № 352 втратив чинність (наказ Держстату від 22.10.2021 № 266, п. 2)
        json!(["Форма № ОЗ-1", "(за зразком типової форми)"])
    );
    assert_eq!(d["date"], "15 січня 2026 р.");
    assert_eq!(
        d["what"],
        "приймання-передачі (внутрішнього переміщення) основних засобів"
    );
    assert_eq!(d["frame"]["watermark"], Value::Null);
    assert_eq!(
        d["frame"]["footer"],
        "Акт приймання-передачі (внутрішнього переміщення) основних засобів № ВЕ-000001 від 15.01.2026"
    );
    assert_eq!(d["org"]["code"], "34554322");
    assert_eq!(
        d["org"]["fullName"],
        "Товариство з обмеженою відповідальністю «Основа»"
    );
    assert_eq!(
        d["approve"],
        json!({"position": "Директор", "name": "Олег БОНДАРЕНКО"})
    );
    // Наказ Мінстату № 352: an act is drawn up for every object (a group act only for identical
    // objects of the same value), so the server and the printer get separate acts.
    let acts = d["acts"].as_array().unwrap();
    assert_eq!(acts.len(), 2);
    let (server, printer) = (&acts[0], &acts[1]);
    assert_eq!(server["number"], "ВЕ-000001/1");
    assert_eq!(printer["number"], "ВЕ-000001/2");
    assert_eq!(
        server["info"],
        json!([
            ["Вид операції", "Введення в експлуатацію"],
            ["Дата введення в експлуатацію", "15.01.2026"],
            ["Місце експлуатації (підрозділ)", "Бухгалтерія"],
            // The employee record: the name comes from its person card, and there is no position on
            // it.
            ["Матеріально відповідальна особа", "Ігор КОВАЛЕНКО"],
            ["Підстава", ""],
        ])
    );
    assert_eq!(
        server["objects"]["header"],
        json!([
            "№ з/п",
            "Найменування об'єкта",
            "Інвентарний номер",
            "Заводський номер",
            "Рахунок, субрахунок",
            "Первісна вартість, грн"
        ])
    );
    assert_eq!(server["objects"]["numbers"], true);
    // costs: the balances of 152 / 153 by the receipt (48 000 and 12 000)
    assert_eq!(
        server["objects"]["rows"],
        json!([
            [
                "1",
                "Сервер Dell PowerEdge T150",
                "0001",
                "SN-48213",
                "104",
                "48 000,00"
            ],
            ["", "Разом", "", "", "", "48 000,00"],
        ])
    );
    assert_eq!(
        printer["objects"]["rows"],
        json!([
            ["2", "Принтер лазерний", "0002", "", "112", "12 000,00"],
            ["", "Разом", "", "", "", "12 000,00"],
        ])
    );
    assert_eq!(server["objects"]["boldRows"], json!([1]));
    // The printer is a low-value asset: no useful life and residual value, 100% by the default
    // policy.
    assert_eq!(
        server["accounting"]["rows"],
        json!([["1", "0001", "Прямолінійний", "36", "0,00"]])
    );
    assert_eq!(
        printer["accounting"]["rows"],
        json!([["2", "0002", "100 % у першому місяці використання", "—", "—"]])
    );
    assert_eq!(
        server["tax"]["rows"],
        json!([[
            "1",
            "0001",
            "Група 4 — машини та обладнання",
            "Прямолінійний",
            "60",
            "0,00"
        ]])
    );
    assert_eq!(
        printer["tax"]["rows"],
        json!([[
            "2",
            "0002",
            "Група 11 — малоцінні необоротні матеріальні активи",
            "100 % у першому місяці використання",
            "—",
            "—"
        ]])
    );
    assert_eq!(server["count"], 1);
    assert_eq!(
        server["totals"],
        json!([["Разом первісна вартість", "48 000,00"]])
    );
    assert_eq!(server["words"], "Сорок вісім тисяч гривень 00 копійок");
    assert_eq!(printer["words"], "Дванадцять тисяч гривень 00 копійок");
    assert_eq!(
        server["conclusion"],
        "Висновок комісії: об'єкт відповідає технічним умовам, укомплектований, придатний до використання за призначенням і введений в експлуатацію з 15.01.2026."
    );
    assert!(
        printer["intro"]
            .as_str()
            .unwrap()
            .contains("малоцінних необоротних матеріальних активів")
    );
    assert_eq!(server["handover"][1]["role"], "Об'єкти прийняв");
    // No employee cards and neither the director nor the chief accountant, so the position line is
    // blank.
    assert_eq!(server["handover"][1]["position"], "");
    assert_eq!(server["handover"][1]["name"], "Ігор КОВАЛЕНКО");
    assert_eq!(
        server["handover"][1]["note"],
        "(матеріально відповідальна особа)"
    );
    assert_eq!(server["chiefAccountant"][0]["name"], "Марія ШЕВЧЕНКО");
    assert_eq!(server["commission"].as_array().unwrap().len(), 3);
}

#[test]
fn oz1_is_the_default_form_of_commissioning_and_renders_deterministically() {
    let (mut f, id, _, _) = commissioned(true);
    let forms = f.t.ok("print.form.list", json!({"document": id}));
    // No intangible assets in the document: НА-1 does not apply.
    assert_eq!(
        forms,
        json!([
            {"code": "assets.oz1", "label": "Акт приймання-передачі (внутрішнього переміщення) необоротних активів", "default": true},
            {"code": "generic_document", "label": "Документ (загальна форма)", "default": false},
        ])
    );
    let form = render_document(&f.t, id, None);
    assert_eq!(form.source.data["acts"][0]["number"], "ВЕ-000001/1");
    // One act per object, each on its own page.
    assert_eq!(form.pages, 2);
    assert_text(
        &form.page_texts[0],
        &[
            "Форма № ОЗ-1",
            "(за зразком типової форми)",
            "Товариство з обмеженою відповідальністю «Основа»",
            "Ідентифікаційний код за ЄДРПОУ:",
            "34554322",
            "ЗАТВЕРДЖУЮ",
            "Олег БОНДАРЕНКО",
            "АКТ № ВЕ-000001/1",
            "приймання-передачі (внутрішнього переміщення) основних засобів",
            "від 15 січня 2026 р.",
            "Введення в експлуатацію",
            "Бухгалтерія",
            "Сервер Dell PowerEdge T150",
            "SN-48213",
            "48 000,00",
            "Група 4 — машини та обладнання",
            "Разом первісна вартість:",
            "Сорок вісім тисяч гривень 00 копійок",
            "Голова комісії",
            "Член комісії",
            "Об'єкти здав",
            "Ігор КОВАЛЕНКО",
            "Головний бухгалтер",
            "Марія ШЕВЧЕНКО",
            "Сторінка 1 з 2",
        ],
    );
    assert!(!form.page_texts[0].contains("Принтер лазерний"));
    assert_text(
        &form.page_texts[1],
        &[
            "Форма № ОЗ-1",
            "АКТ № ВЕ-000001/2",
            "Принтер лазерний",
            "Дванадцять тисяч гривень 00 копійок",
            "Сторінка 2 з 2",
        ],
    );
    assert!(!form.text.contains("НЕ ПРОВЕДЕНО"));
    assert_eq!(form.pdf, render_document(&f.t, id, Some("assets.oz1")).pdf);
}

#[test]
fn oz1_prints_the_position_of_the_responsible_person_from_the_employee_card() {
    // ст. 9 Закону № 996-XIV: the positions of the persons who sign. The person is the employee
    // record; its card gives «Комірник» and the name from the person card.
    let mut f = print_fx();
    let storekeeper = f.t.catalog("position", "Комірник", json!({}));
    let economist = f.t.catalog("position", "Економіст", json!({}));
    let koval = card(
        &mut f,
        "employee",
        "Коваленко Ігор Петрович",
        json!({"position": storekeeper}),
    );
    // A namesake with other initials is another record.
    card(
        &mut f,
        "employee",
        "Коваленко Ірина Павлівна",
        json!({"position": economist}),
    );
    let s = server(&mut f);
    f.receive("2026-01-10", &[(s, "48000", "20")]);
    let id = commission_to(&mut f, "2026-01-15", &[s], Some(koval), true);
    let form = render_document(&f.t, id, Some("assets.oz1"));
    // One object: one act with the document number.
    assert_eq!(form.source.data["acts"][0]["number"], "ВЕ-000001");
    let accepted = &form.source.data["acts"][0]["handover"][1];
    assert_eq!(accepted["role"], "Об'єкти прийняв");
    assert_eq!(accepted["position"], "Комірник");
    assert_eq!(accepted["name"], "Ігор КОВАЛЕНКО");
    assert_eq!(accepted["note"], "(матеріально відповідальна особа)");
    assert_eq!(
        form.source.data["acts"][0]["info"][3],
        json!([
            "Матеріально відповідальна особа",
            "Ігор КОВАЛЕНКО, комірник"
        ])
    );
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &[
            "Об'єкти прийняв",
            "Комірник",
            "Ігор КОВАЛЕНКО",
            "(матеріально відповідальна особа)",
        ],
    );
    assert!(!form.text.contains("Економіст"));
}

#[test]
fn oz1_without_a_responsible_person_leaves_blank_lines() {
    // No person is named: the line of the details and the signature stay blank, to be filled in by
    // hand (no name is guessed from a text).
    let mut f = print_fx();
    let s = server(&mut f);
    f.receive("2026-01-10", &[(s, "48000", "20")]);
    let id = commission_to(&mut f, "2026-01-15", &[s], None, false);
    let d = document_source(&f.t, id, Some("assets.oz1")).data;
    assert_eq!(
        d["acts"][0]["info"][3],
        json!(["Матеріально відповідальна особа", ""])
    );
    assert_eq!(d["acts"][0]["handover"][1]["position"], "");
    assert_eq!(d["acts"][0]["handover"][1]["name"], "");
}

#[test]
fn oz1_of_a_draft_has_the_watermark() {
    let (f, id, _, _) = commissioned(false);
    let src = document_source(&f.t, id, Some("assets.oz1"));
    assert_eq!(src.data["frame"]["watermark"], "НЕ ПРОВЕДЕНО");
    // A draft shows the costs recalculated on saving: the balances of 152 and 153.
    assert_eq!(
        src.data["acts"][0]["totals"],
        json!([["Разом первісна вартість", "48 000,00"]])
    );
    assert_eq!(
        src.data["acts"][1]["totals"],
        json!([["Разом первісна вартість", "12 000,00"]])
    );
    let form = render_checked(src);
    assert_text(&form.text, &["НЕ ПРОВЕДЕНО", "АКТ № ВЕ-000001/1"]);
}

/// `n` identical assets «Стелаж складський» of 21 000.00 each (above the threshold 20 000.00),
/// received and commissioned on 15.01.2026; returns the commissioning.
fn many(f: &mut Fx, n: usize) -> (Vec<Id>, Id) {
    let assets: Vec<Id> = (0..n)
        .map(|_| f.asset("Стелаж складський", json!({})))
        .collect();
    let rows: Vec<(Id, &str, &str)> = assets.iter().map(|a| (*a, "21000", "20")).collect();
    f.receive("2026-01-10", &rows);
    let id = commission(f, "2026-01-15", &assets, true);
    (assets, id)
}

#[test]
fn oz1_of_sixty_identical_objects_is_one_act_over_several_pages() {
    let mut f = print_fx();
    let (_, id) = many(&mut f, 60);
    let form = render_document(&f.t, id, None);
    assert!(form.pages >= 2, "{} pages", form.pages);
    // Identical objects of the same value: one act (Наказ Мінстату № 352).
    let acts = form.source.data["acts"].as_array().unwrap();
    assert_eq!(acts.len(), 1);
    assert_eq!(acts[0]["number"], "ВЕ-000001");
    assert_eq!(acts[0]["count"], 60);
    // 60 × 21 000.00 = 1 260 000.00
    assert_eq!(
        acts[0]["totals"],
        json!([["Разом первісна вартість", "1 260 000,00"]])
    );
    assert_eq!(
        acts[0]["words"],
        "Один мільйон двісті шістдесят тисяч гривень 00 копійок"
    );
    let mut with_rows = 0;
    for (i, page) in form.page_texts.iter().enumerate() {
        // The table of objects (names) has its header on every page that it continues onto.
        if count(page, "Стелаж складський") > 0 {
            with_rows += 1;
            assert_eq!(count(page, "Первісна вартість, грн"), 1, "page {}", i + 1);
        }
        assert_text(page, &[&format!("Сторінка {} з {}", i + 1, form.pages)]);
    }
    assert!(with_rows >= 2);
    assert_text(&form.text, &["Стелаж складський", "1 260 000,00"]);
}

#[test]
fn intangible_assets_are_printed_on_na1_and_not_on_oz1() {
    // наказ Мінфіну від 22.11.2004 № 732: НА-1 for an object of intellectual property in
    // the intangible assets; ОЗ-1 is for fixed assets only
    let mut f = print_fx();
    let soft = f.asset(
        "Програма обліку (ліцензія)",
        json!({"account": "127", "taxGroup": "NMA5", "usefulLife": 24, "taxUsefulLife": 24,
               "legalTermMonths": 24, "description": "Ліцензійний договір № Л-15"}),
    );
    let s = server(&mut f);
    f.receive("2026-01-10", &[(soft, "48000", "20"), (s, "48000", "20")]);
    let only_soft = commission(&mut f, "2026-01-15", &[soft], true);
    let forms = f.t.ok("print.form.list", json!({"document": only_soft}));
    assert_eq!(forms[0]["code"], "assets.na1");
    assert_eq!(forms[0]["default"], true);
    assert!(
        forms
            .as_array()
            .unwrap()
            .iter()
            .all(|x| x["code"] != "assets.oz1")
    );
    let err = f.t.err(
        "print.document",
        json!({"id": only_soft, "form": "assets.oz1"}),
    );
    assert_eq!(err.code, 1004);
    let form = render_document(&f.t, only_soft, None);
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &[
            "Типова форма № НА-1",
            "Затверджено наказом Міністерства фінансів України",
            "від 22 листопада 2004 р. № 732",
            "АКТ № ВЕ-000001",
            "введення в господарський оборот об'єкта права інтелектуальної власності у складі нематеріальних активів",
            "Програма обліку (ліцензія)",
            "127",
            "48 000,00",
            "Строк дії права за правовстановлюючим документом",
            "24 міс.",
            "Група (п. 138.3.4 Податкового кодексу України)",
            "Сорок вісім тисяч гривень 00 копійок",
            "форма № НА-2",
        ],
    );
    assert!(!form.text.contains("ОЗ-1"));
    assert!(!form.text.contains("основних засобів"));
    // A mixed document: ОЗ-1 (the default) for the server, НА-1 for the licence.
    let soft2 = f.asset(
        "Ліцензія САПР",
        json!({"account": "127", "taxGroup": "NMA5", "usefulLife": 24, "taxUsefulLife": 24}),
    );
    f.receive("2026-01-20", &[(soft2, "30000", "20")]);
    let mixed = commission(&mut f, "2026-01-25", &[s, soft2], true);
    let forms = f.t.ok("print.form.list", json!({"document": mixed}));
    assert_eq!(forms[0]["code"], "assets.oz1");
    assert_eq!(forms[0]["default"], true);
    assert_eq!(forms[1]["code"], "assets.na1");
    let oz1 = document_source(&f.t, mixed, Some("assets.oz1")).data;
    assert_eq!(oz1["acts"].as_array().unwrap().len(), 1);
    assert_eq!(
        oz1["acts"][0]["objects"]["rows"][0][1],
        "Сервер Dell PowerEdge T150"
    );
    let na1 = document_source(&f.t, mixed, Some("assets.na1")).data;
    assert_eq!(na1["acts"].as_array().unwrap().len(), 1);
    assert_eq!(na1["acts"][0]["objects"]["rows"][0][1], "Ліцензія САПР");
    // The inventory card of an intangible asset is НА-2, not ОЗ-6.
    let org = f.org;
    let card = render_report(
        &f.t,
        "assets.card",
        json!({"org": org, "asset": soft, "date": "2026-01-31"}),
        None,
    );
    assert_text(
        &card.text,
        &[
            "Типова форма № НА-2",
            "Інвентарна картка № 0001 обліку об'єкта права інтелектуальної власності у складі нематеріальних активів",
            "Введення в господарський оборот",
            "Група (п. 138.3.4 ПКУ)",
        ],
    );
    assert!(!card.text.contains("ОЗ-6"));
    assert!(!card.text.contains("обліку основних засобів"));
}

// ---- disposal ------------------------------------------------------------------------------

/// «Верстат токарний» (104, 36 000.00, 36 months; tax 60 months) commissioned on 15.01.2026,
/// depreciation closed for February–`closed`.
fn lathe(f: &mut Fx, closed: &str) -> Id {
    let a = f.acquire(
        "Верстат токарний",
        json!({"serialNumber": "ТВ-16-0457"}),
        "36000",
        "2026-01-10",
        "2026-01-15",
    );
    f.close_range("2026-02", closed);
    a
}

fn liquidate(f: &mut Fx, on: &str, assets: &[Id], post: bool) -> Id {
    let rows: Vec<Value> = assets.iter().map(|a| json!({"asset": a})).collect();
    let doc = f.t.doc_json(
        "assets.disposal",
        f.org,
        on,
        json!({"kind": "LIQUIDATION", "reason": "Фізичний знос, ремонт економічно недоцільний"}),
        json!({"assets": rows}),
    );
    id_of(&f.t.save_doc(doc, post)["id"])
}

#[test]
fn oz3_data_has_the_values_written_off_and_the_words() {
    let mut f = print_fx();
    let a = lathe(&mut f, "2026-04");
    let id = liquidate(&mut f, "2026-05-20", &[a], true);
    let src = document_source(&f.t, id, None);
    assert_eq!(
        src.file_name,
        "Акт на списання основних засобів ВНА-000001 від 20.05.2026.pdf"
    );
    let d = &src.data;
    assert_eq!(d["formRef"][0], "Форма № ОЗ-3");
    assert_eq!(d["what"], "на списання основних засобів");
    assert_eq!(d["number"], "ВНА-000001");
    assert_eq!(d["date"], "20 травня 2026 р.");
    assert_eq!(
        d["info"],
        json!([
            ["Вид вибуття", "Ліквідація"],
            [
                "Підстава (причина) списання",
                "Фізичний знос, ремонт економічно недоцільний"
            ],
            [
                "Рахунок списання залишкової вартості",
                "976 Списання необоротних активів"
            ],
            ["Документ-підстава", ""],
        ])
    );
    // 36 000 / 36 = 1 000.00 a month: February–April closed (3 000.00) and May accrued by the
    // disposal (1 000.00) → 4 000.00 written off, residual 36 000 − 4 000 = 32 000.00.
    assert_eq!(
        d["objects"]["rows"],
        json!([
            [
                "1",
                "Верстат токарний, зав. № ТВ-16-0457",
                "0001",
                "15.01.2026",
                "104",
                "36 000,00",
                "4 000,00",
                "32 000,00"
            ],
            [
                "",
                "Разом",
                "",
                "",
                "",
                "36 000,00",
                "4 000,00",
                "32 000,00"
            ],
        ])
    );
    assert_eq!(
        d["totals"],
        json!([
            ["Первісна вартість", "36 000,00"],
            ["Сума зносу", "4 000,00"],
            ["Залишкова вартість", "32 000,00"]
        ])
    );
    assert_eq!(
        d["monthNote"],
        "У сумі зносу враховано амортизацію за місяць вибуття: 1 000,00 грн."
    );
    assert_eq!(d["words"], "Тридцять дві тисячі гривень 00 копійок");
    assert_eq!(
        d["conclusion"],
        "Висновок комісії: об'єкти непридатні для подальшого використання, відновлення їх економічно недоцільне; об'єкти підлягають списанню з балансу та ліквідації (розбиранню, демонтажу). Причина списання: Фізичний знос, ремонт економічно недоцільний."
    );
    assert_eq!(d["accounting"][0]["name"], "Марія ШЕВЧЕНКО");

    let form = render_document(&f.t, id, None);
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &[
            "Форма № ОЗ-3",
            "ЗАТВЕРДЖУЮ",
            "АКТ № ВНА-000001",
            "на списання основних засобів",
            "від 20 травня 2026 р.",
            "код за ЄДРПОУ:",
            "34554322",
            "Фізичний знос, ремонт економічно недоцільний",
            "976 Списання необоротних активів",
            "Верстат токарний",
            "15.01.2026",
            "32 000,00",
            "Залишкова вартість, що списується:",
            "Тридцять дві тисячі гривень 00 копійок",
            "Надійшло від списання",
            "Оприбутковано за прибутковим ордером",
            "Голова комісії",
            "Матеріально відповідальна особа",
            "Марія ШЕВЧЕНКО",
        ],
    );
    assert_eq!(form.pdf, render_document(&f.t, id, Some("assets.oz3")).pdf);
}

#[test]
fn oz3_of_a_draft_shows_the_planned_write_off_and_the_watermark() {
    let mut f = print_fx();
    let a = lathe(&mut f, "2026-04");
    let id = liquidate(&mut f, "2026-05-20", &[a], false);
    let form = render_document(&f.t, id, None);
    // The draft is printed with the entries that `post` would make: the same 4 000.00 / 32 000.00.
    assert_eq!(form.source.data["frame"]["watermark"], "НЕ ПРОВЕДЕНО");
    assert_eq!(
        form.source.data["totals"][2],
        json!(["Залишкова вартість", "32 000,00"])
    );
    assert_text(&form.text, &["НЕ ПРОВЕДЕНО", "32 000,00"]);
}

#[test]
fn oz3_of_sixty_objects_takes_several_pages_with_the_header_repeated() {
    let mut f = print_fx();
    let (assets, _) = many(&mut f, 60);
    // Liquidated in February: one month of depreciation 21 000 / 36 = 583.33 each.
    let id = liquidate(&mut f, "2026-02-27", &assets, true);
    let form = render_document(&f.t, id, None);
    assert!(form.pages >= 2, "{} pages", form.pages);
    // 60 × 583.33 = 34 999.80 written off; residual 1 260 000 − 34 999.80 = 1 225 000.20
    assert_eq!(
        form.source.data["totals"],
        json!([
            ["Первісна вартість", "1 260 000,00"],
            ["Сума зносу", "34 999,80"],
            ["Залишкова вартість", "1 225 000,20"]
        ])
    );
    for (i, page) in form.page_texts.iter().enumerate() {
        if count(page, "Стелаж складський") > 0 {
            assert_eq!(count(page, "Залишкова вартість, грн"), 1, "page {}", i + 1);
        }
    }
}

// ---- sale ----------------------------------------------------------------------------------

/// The lathe (closed February–September: 8 000.00) sold on 15.10.2026 for 30 000.00 + VAT 20%.
fn sold(post: bool) -> (Fx, Id, Id) {
    let mut f = print_fx();
    let a = lathe(&mut f, "2026-09");
    let doc = f.t.doc_json(
        "assets.disposal",
        f.org,
        "2026-10-15",
        json!({"kind": "SALE", "counterparty": f.buyer, "contract": f.sale,
               "reason": "Договір купівлі-продажу № КП-7"}),
        json!({"assets": [{"asset": a, "amount": "30000", "vatRate": "20"}]}),
    );
    let id = id_of(&f.t.save_doc(doc, post)["id"]);
    (f, id, a)
}

#[test]
fn sale_act_data_has_the_parties_prices_vat_and_words() {
    let (f, id, _) = sold(true);
    let src = document_source(&f.t, id, Some("assets.sale_act"));
    assert_eq!(
        src.file_name,
        "Акт приймання-передачі основних засобів ВНА-000001 від 15.10.2026.pdf"
    );
    let d = &src.data;
    assert_eq!(d["title"], "Акт приймання-передачі основних засобів");
    assert_eq!(d["number"], "ВНА-000001");
    assert_eq!(d["date"], "15 жовтня 2026 р.");
    assert_eq!(d["seller"]["code"], "34554322");
    assert_eq!(d["seller"]["iban"], ORG_IBAN);
    assert_eq!(d["seller"]["bank"], "АТ «Укрексімбанк»");
    assert_eq!(d["buyer"]["code"], "41111111");
    assert_eq!(d["buyer"]["iban"], BUYER_IBAN);
    assert_eq!(d["buyer"]["bank"], "АТ КБ «ПриватБанк»");
    assert_eq!(
        d["contract"],
        "Договір купівлі-продажу № КП-7 від 20.09.2026"
    );
    assert_eq!(
        d["intro"],
        "ТОВ «Основа» (далі — Продавець) передав, а ТОВ «Авто-Лайн» (далі — Покупець) прийняв такі об'єкти основних засобів:"
    );
    assert_eq!(
        d["lines"]["rows"],
        json!([[
            "1",
            "Верстат токарний",
            "0001",
            "ТВ-16-0457",
            "шт.",
            "1",
            "30 000,00",
            "30 000,00"
        ]])
    );
    // 30 000.00 × 20% = 6 000.00; total 36 000.00
    assert_eq!(
        d["totals"],
        json!([
            ["Разом без ПДВ", "30 000,00"],
            ["ПДВ 20%", "6 000,00"],
            ["Усього з ПДВ", "36 000,00"]
        ])
    );
    assert_eq!(d["words"], "Тридцять шість тисяч гривень 00 копійок");
    assert_eq!(d["vatWords"], "у т. ч. ПДВ: шість тисяч гривень 00 копійок");
    assert_eq!(d["signatures"][0]["role"], "Від Продавця*");
    assert_eq!(d["signatures"][0]["name"], "Олег БОНДАРЕНКО");
    assert_eq!(d["signatures"][2]["name"], "Марія ШЕВЧЕНКО");
}

#[test]
fn a_sale_prints_the_transfer_act_by_default_and_renders_deterministically() {
    let (mut f, id, _) = sold(true);
    let forms = f.t.ok("print.form.list", json!({"document": id}));
    assert_eq!(
        forms,
        json!([
            {"code": "assets.sale_act", "label": "Акт приймання-передачі ОЗ покупцю", "default": true},
            {"code": "generic_document", "label": "Документ (загальна форма)", "default": false},
        ])
    );
    // A sold asset is not written off by ОЗ-3 (the form does not apply to a sale): the act to the
    // buyer becomes the default form.
    let default = render_document(&f.t, id, None);
    let form = render_document(&f.t, id, Some("assets.sale_act"));
    assert_eq!(default.pdf, form.pdf);
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &[
            "Акт приймання-передачі основних засобів № ВНА-000001 від 15 жовтня 2026 р.",
            "Продавець:",
            "Товариство з обмеженою відповідальністю «Основа»",
            "код за ЄДРПОУ 34554322, ІПН 345543226548, платник ПДВ",
            "Покупець:",
            "Товариство з обмеженою відповідальністю «Авто-Лайн»",
            "код за ЄДРПОУ 41111111",
            "Договір купівлі-продажу № КП-7 від 20.09.2026",
            "Верстат токарний",
            "Разом без ПДВ:",
            "ПДВ 20%:",
            "Усього з ПДВ:",
            "36 000,00",
            "Тридцять шість тисяч гривень 00 копійок",
            "у т. ч. ПДВ: шість тисяч гривень 00 копійок",
            "Від Продавця*",
            "Від Покупця",
            "за довіреністю №",
            "Сторінка 1 з 1",
        ],
    );
    assert_eq!(
        form.pdf,
        render_document(&f.t, id, Some("assets.sale_act")).pdf
    );
}

#[test]
fn sale_act_of_a_draft_has_the_watermark_and_needs_a_sale() {
    let (mut f, id, _) = sold(false);
    let form = render_document(&f.t, id, Some("assets.sale_act"));
    assert_text(&form.text, &["НЕ ПРОВЕДЕНО", "36 000,00"]);

    let a = f.acquire(
        "Шафа металева",
        json!({}),
        "24000",
        "2026-01-10",
        "2026-01-15",
    );
    let liquidation = liquidate(&mut f, "2026-02-20", &[a], false);
    // A liquidation has ОЗ-3 and no act to a buyer, and the act requested explicitly is refused
    // with the form to print instead.
    let forms = f.t.ok("print.form.list", json!({"document": liquidation}));
    assert_eq!(
        forms,
        json!([
            {"code": "assets.oz3", "label": "Акт списання необоротних активів", "default": true},
            {"code": "generic_document", "label": "Документ (загальна форма)", "default": false},
        ])
    );
    let e = f.t.err(
        "print.document",
        json!({"id": liquidation, "form": "assets.sale_act"}),
    );
    assert_eq!(e.code, 1004, "{e:?}");
    assert!(
        e.message.starts_with(
            "Друкована форма «Акт приймання-передачі ОЗ покупцю» не застосовується до документа «Вибуття необоротних активів» № ВНА-"
        ),
        "{e:?}"
    );
    assert!(
        e.message
            .ends_with("Для нього призначено: «Акт списання необоротних активів»"),
        "{e:?}"
    );
    // And a sale rejects ОЗ-3 the same way.
    let (mut f, sale, _) = sold(false);
    let e =
        f.t.err("print.document", json!({"id": sale, "form": "assets.oz3"}));
    assert_eq!(e.code, 1004, "{e:?}");
    assert!(
        e.message
            .ends_with("Для нього призначено: «Акт приймання-передачі ОЗ покупцю»"),
        "{e:?}"
    );
}

#[test]
fn sale_act_of_sixty_objects_takes_several_pages_with_the_header_repeated() {
    let mut f = print_fx();
    let (assets, _) = many(&mut f, 60);
    let rows: Vec<Value> = assets
        .iter()
        .map(|a| json!({"asset": a, "amount": "20000", "vatRate": "20"}))
        .collect();
    let doc = f.t.doc_json(
        "assets.disposal",
        f.org,
        "2026-02-27",
        json!({"kind": "SALE", "counterparty": f.buyer, "contract": f.sale}),
        json!({"assets": rows}),
    );
    let id = id_of(&f.t.save_doc(doc, true)["id"]);
    let form = render_document(&f.t, id, None);
    assert!(form.pages >= 2, "{} pages", form.pages);
    // 60 × 20 000.00 = 1 200 000.00; VAT 240 000.00; total 1 440 000.00.
    assert_eq!(
        form.source.data["totals"],
        json!([
            ["Разом без ПДВ", "1 200 000,00"],
            ["ПДВ 20%", "240 000,00"],
            ["Усього з ПДВ", "1 440 000,00"]
        ])
    );
    assert_eq!(
        form.source.data["words"],
        "Один мільйон чотириста сорок тисяч гривень 00 копійок"
    );
    for (i, page) in form.page_texts.iter().enumerate() {
        if count(page, "Стелаж складський") > 0 {
            assert_eq!(count(page, "Ціна без ПДВ, грн"), 1, "page {}", i + 1);
        }
    }
}

// ---- inventory card ------------------------------------------------------------------------

#[test]
fn asset_card_report_lists_the_history_of_the_asset() {
    let mut f = print_fx();
    let a = lathe(&mut f, "2026-04");
    let id = liquidate(&mut f, "2026-05-20", &[a], true);
    let r = f.t.report(
        "assets.card",
        json!({"org": f.org, "asset": a, "date": "2026-05-31"}),
    );
    assert_eq!(r.title, "Картка необоротного активу");
    assert_eq!(r.subtitle, "«Верстат токарний» (інв. № 0001) на 31.05.2026");
    let rows: Vec<(String, String, String, String, String)> = r
        .rows
        .iter()
        .map(|row| {
            let s = |k: &str| match row.cells.get(k) {
                Some(Value::String(s)) => s.clone(),
                Some(v) => v.to_string(),
                None => String::new(),
            };
            (
                s("operation"),
                s("cost"),
                s("depreciation"),
                s("bookValue"),
                s("tax"),
            )
        })
        .collect();
    let row = |op: &str, c: &str, d: &str, b: &str, t: &str| {
        (
            op.to_string(),
            c.to_string(),
            d.to_string(),
            b.to_string(),
            t.to_string(),
        )
    };
    // Accounting 36 000 / 36 = 1 000.00 a month, tax 36 000 / 60 = 600.00 a month; the liquidation
    // accrues May and writes off the cost, 4 000.00 and the tax 2 400.00 (zero amounts are blank
    // cells).
    assert_eq!(
        rows,
        vec![
            row("Введення в експлуатацію", "36000.00", "", "36000.00", ""),
            row(
                "Амортизація за лютий 2026 р.",
                "",
                "1000.00",
                "35000.00",
                "600.00"
            ),
            row(
                "Амортизація за березень 2026 р.",
                "",
                "1000.00",
                "34000.00",
                "600.00"
            ),
            row(
                "Амортизація за квітень 2026 р.",
                "",
                "1000.00",
                "33000.00",
                "600.00"
            ),
            row(
                "Амортизація за місяць вибуття (травень 2026 р.)",
                "",
                "1000.00",
                "32000.00",
                "600.00"
            ),
            row(
                "Вибуття: ліквідація",
                "-36000.00",
                "-4000.00",
                "",
                "-2400.00"
            ),
        ]
    );
    assert_eq!(r.rows[5].drill["document"], Drill::document(id));
    assert_eq!(r.totals.get_amount("bookValue").unwrap(), Amount::ZERO);
}

#[test]
fn inventory_card_data_and_pdf() {
    let mut f = print_fx();
    let a = lathe(&mut f, "2026-04");
    let params = json!({"org": f.org, "asset": a, "date": "2026-04-30"});
    let forms = f.t.ok("print.form.list", json!({"report": "assets.card"}));
    assert_eq!(
        forms[0],
        json!({"code": "assets.card", "label": "Інвентарна картка ОЗ / НМА", "default": true})
    );
    let src = report_source(&f.t, "assets.card", params.clone(), None);
    assert_eq!(
        src.file_name,
        "Інвентарна картка 0001 Верстат токарний на 30.04.2026.pdf"
    );
    let d = &src.data;
    assert_eq!(d["formRef"][0], "Форма № ОЗ-6");
    assert_eq!(
        d["title"],
        "Інвентарна картка № 0001 обліку основних засобів"
    );
    assert_eq!(d["subtitle"], "станом на 30 квітня 2026 р.");
    assert_eq!(d["opened"], "15 січня 2026 р.");
    assert_eq!(d["object"][1], json!(["Інвентарний номер", "0001"]));
    assert_eq!(d["object"][2], json!(["Заводський номер", "ТВ-16-0457"]));
    assert_eq!(
        d["object"][4],
        json!(["Рахунок обліку", "104 Машини та обладнання"])
    );
    assert_eq!(
        d["object"][5],
        json!(["Рахунок зносу", "131 Знос основних засобів"])
    );
    assert_eq!(
        d["use"][1],
        json!([
            "Документ про введення в експлуатацію",
            "Введення в експлуатацію необоротних активів ВЕ-000001 від 15.01.2026"
        ])
    );
    assert_eq!(
        d["use"][4],
        json!(["Стан об'єкта на дату картки", "В експлуатації"])
    );
    // February–April
    assert_eq!(
        d["use"][5],
        json!(["Місяців нарахування амортизації на дату", "3"])
    );
    // 12 / 36 × 100% = 33.33%; (36 000 − 0) / 36 = 1 000.00
    assert_eq!(
        d["depreciation"],
        json!([
            ["Метод амортизації", "Прямолінійний"],
            ["Строк корисного використання, міс.", "36"],
            ["Ліквідаційна вартість, грн", "0,00"],
            ["Річна норма амортизації", "33,33%"],
            ["Сума амортизації за місяць, грн", "1 000,00"],
        ])
    );
    assert_eq!(
        d["tax"][0],
        json!(["Група (п. 138.3.3 ПКУ)", "Група 4 — машини та обладнання"])
    );
    // Accumulated 3 × 1 000 = 3 000.00, tax 3 × 600 = 1 800.00.
    assert_eq!(
        d["values"]["rows"],
        json!([
            ["Первісна вартість", "36 000,00", "36 000,00"],
            [
                "Сума зносу (накопичена амортизація)",
                "3 000,00",
                "1 800,00"
            ],
            ["Залишкова вартість", "33 000,00", "34 200,00"],
        ])
    );
    assert_eq!(
        d["moves"]["rows"],
        json!([
            [
                "15.01.2026",
                "ВЕ-000001",
                "Введення в експлуатацію",
                "36 000,00",
                "",
                "36 000,00",
                ""
            ],
            [
                "28.02.2026",
                "000001",
                "Амортизація за лютий 2026 р.",
                "",
                "1 000,00",
                "35 000,00",
                "600,00"
            ],
            [
                "31.03.2026",
                "000002",
                "Амортизація за березень 2026 р.",
                "",
                "1 000,00",
                "34 000,00",
                "600,00"
            ],
            [
                "30.04.2026",
                "000003",
                "Амортизація за квітень 2026 р.",
                "",
                "1 000,00",
                "33 000,00",
                "600,00"
            ],
            [
                "",
                "",
                "Сальдо на дату картки",
                "36 000,00",
                "3 000,00",
                "33 000,00",
                "1 800,00"
            ],
        ])
    );
    assert_eq!(d["disposal"], json!([]));
    assert_eq!(d["signatures"][1]["name"], "Марія ШЕВЧЕНКО");

    let form = render_report(&f.t, "assets.card", params.clone(), None);
    assert_text(
        &form.text,
        &[
            "Форма № ОЗ-6",
            "Товариство з обмеженою відповідальністю «Основа», ЄДРПОУ 34554322",
            "Інвентарна картка № 0001 обліку основних засобів",
            "станом на 30 квітня 2026 р.",
            "Дата відкриття картки: 15 січня 2026 р.",
            "Верстат токарний",
            "104 Машини та обладнання",
            "Прямолінійний",
            "33,33%",
            "Група 4 — машини та обладнання",
            "33 000,00",
            "34 200,00",
            "Рух об'єкта",
            "Амортизація за квітень 2026 р.",
            "Сальдо на дату картки",
            "Картку склав",
            "Марія ШЕВЧЕНКО",
        ],
    );
    assert_eq!(
        form.pdf,
        render_report(&f.t, "assets.card", params, None).pdf
    );
}

#[test]
fn inventory_card_of_a_disposed_asset_shows_the_disposal() {
    let (f, _, a) = sold(true);
    let src = report_source(
        &f.t,
        "assets.card",
        json!({"org": f.org, "asset": a, "date": "2026-12-31"}),
        Some("assets.card"),
    );
    let d = &src.data;
    assert_eq!(
        d["use"][4],
        json!(["Стан об'єкта на дату картки", "Вибув 15.10.2026"])
    );
    assert_eq!(
        d["disposal"],
        json!([
            ["Дата вибуття", "15.10.2026"],
            [
                "Документ",
                "Вибуття необоротних активів ВНА-000001 від 15.10.2026"
            ],
            ["Вид вибуття", "Продаж"],
        ])
    );
    let rows = d["moves"]["rows"].as_array().unwrap();
    // Commissioning, February–September (8), October accrued by the sale, the sale, balance.
    assert_eq!(rows.len(), 12);
    // The sale writes off the cost 36 000.00 and 9 000.00 of depreciation (Dt 286 then 943 Ct 286
    // cancel out in the carrying amount); tax 9 × 600 = 5 400.00.
    assert_eq!(
        rows[10],
        json!([
            "15.10.2026",
            "ВНА-000001",
            "Вибуття: продаж",
            "-36 000,00",
            "-9 000,00",
            "0,00",
            "-5 400,00"
        ])
    );
    assert_eq!(
        rows[11],
        json!([
            "",
            "",
            "Сальдо на дату картки",
            "0,00",
            "0,00",
            "0,00",
            "0,00"
        ])
    );
    let form = render_checked(src);
    assert_text(
        &form.text,
        &["7. Вибуття об'єкта", "Вибув 15.10.2026", "Продаж"],
    );
}

#[test]
fn inventory_card_of_a_long_history_takes_several_pages_with_the_header_repeated() {
    let mut f = print_fx();
    // 60 months (accounting and tax): 36 000 / 60 = 600.00 a month, February 2026 – January 2031
    let a = f.acquire(
        "Верстат фрезерний",
        json!({"usefulLife": 60}),
        "36000",
        "2026-01-10",
        "2026-01-15",
    );
    f.close_range("2026-02", "2031-01");
    let params = json!({"org": f.org, "asset": a, "date": "2031-01-31"});
    let form = render_report(&f.t, "assets.card", params, None);
    // Commissioning + 60 accruals + the balance line.
    assert_eq!(
        form.source.data["moves"]["rows"].as_array().unwrap().len(),
        62
    );
    assert!(form.pages >= 2, "{} pages", form.pages);
    let mut with_rows = 0;
    for (i, page) in form.page_texts.iter().enumerate() {
        if count(page, "Амортизація за") > 0 {
            with_rows += 1;
            assert_eq!(
                count(page, "Амортизація (податковий облік), грн"),
                1,
                "page {}",
                i + 1
            );
        }
    }
    assert!(with_rows >= 2);
    assert_text(
        &form.text,
        &["Амортизація за січень 2031 р.", "Сальдо на дату картки"],
    );
    // Fully depreciated after 60 months: 60 × 600.00 = 36 000.00 in both ledgers.
    assert_eq!(
        form.source.data["values"]["rows"][2],
        json!(["Залишкова вартість", "0,00", "0,00"])
    );
}
