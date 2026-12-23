//! Print forms of the inventory module: «Накладна на внутрішнє переміщення», «Акт списання
//! запасів», «Акт оприбуткування лишків», «Інвентаризаційний опис», «Звіряльна відомість
//! результатів інвентаризації» — data, rendering, determinism, multi-page documents and the
//! watermarks of the document state. Expected values are computed by hand in the comments.
//!
//! The scenario (FIFO): «Основний склад» receives 100 kg of sugar at 40.00 (4 000.00) on 01.03,
//! 50 kg at 45.00 (2 250.00) on 05.03 and 20 kg of tea at 150.00 (3 000.00) on 01.03.

use engine::prelude::*;
use engine::testing::TestApp;
use pretty_assertions::assert_eq;
use print::PrintModule;
use print::testing::{assert_text, count, document_source, render_document};

const IBAN_ORG: &str = "UA213223130000026007233566001";

struct Fx {
    t: TestApp,
    org: Id,
    /// The employee record of the materially responsible person of «Основний склад».
    melnyk: Id,
    /// The employee records of the stock count commission: the director, the chief accountant and
    /// the merchandiser.
    commission: [Id; 3],
    main: Id,
    shop: Id,
    sugar: Id,
    tea: Id,
}

fn app() -> TestApp {
    crate::common::builder_with(|b| b.platform(PrintModule), |_app| {}).build()
}

/// An item with an explicit item number.
fn item(t: &mut TestApp, name: &str, code: &str, unit: &str) -> Id {
    let unit = t.unit(unit);
    let v = t.ok(
        "catalog.save",
        json!({"type": "item", "item": {"name": name, "code": code,
               "data": {"kind": "GOODS", "unit": unit, "vatRate": "20"}}}),
    );
    Id::parse(v["id"].as_str().unwrap()).unwrap()
}

fn fx() -> Fx {
    let mut t = app();
    let org = t.catalog(
        "organization",
        "ТОВ «Склад-Сервіс»",
        json!({
            "fullName": "Товариство з обмеженою відповідальністю «Склад-Сервіс»",
            "edrpou": "34554322",
            "ipn": "345543226548",
            "vatPayer": true,
            "taxSystem": "GENERAL",
            "address": "03150, м. Київ, вул. Прикладна, 1",
            "director": "Бондаренко Олег Іванович",
            "accountant": "Шевченко Марія Петрівна",
        }),
    );
    t.catalog(
        "bank_account",
        "Поточний рахунок",
        json!({"org": org, "iban": IBAN_ORG, "bankName": "АТ «Укрексімбанк»", "kind": "CURRENT"}),
    );
    // Materially responsible persons are employee records, not free text.
    let melnyk = t.employee(org, "Мельник Ольга Сергіївна", json!({}));
    let kravchuk = t.employee(org, "Кравчук Денис Олегович", json!({}));
    // Commission members are employee records with their positions.
    let mut member = |name: &str, position: &str| {
        let p = t.catalog("position", position, json!({}));
        t.employee(org, name, json!({"position": p}))
    };
    let commission = [
        member("Бондаренко Олег Іванович", "Директор"),
        member("Шевченко Марія Петрівна", "Головний бухгалтер"),
        member("Ткаченко Андрій Васильович", "Товарознавець"),
    ];
    let main = t.catalog(
        "warehouse",
        "Основний склад",
        json!({"kind": "WHOLESALE", "address": "м. Київ, вул. Складська, 5",
               "responsible": melnyk}),
    );
    let shop = t.catalog(
        "warehouse",
        "Магазин",
        json!({"kind": "RETAIL", "responsible": kravchuk}),
    );
    let sugar = item(&mut t, "Цукор білий", "ЦК-001", "kg");
    let tea = item(&mut t, "Чай чорний", "ЧЙ-002", "kg");
    let mut policy = AccountingPolicy::default();
    policy.inventory_method = InventoryMethod::Fifo;
    t.set_policy(org, "2026-01-01", &policy);
    let mut f = Fx {
        t,
        org,
        melnyk,
        commission,
        main,
        shop,
        sugar,
        tea,
    };
    f.receipt("2026-03-01", f.sugar, "100", "4000");
    f.receipt("2026-03-05", f.sugar, "50", "2250");
    f.receipt("2026-03-01", f.tea, "20", "3000");
    f
}

impl Fx {
    fn receipt(&mut self, on: &str, item: Id, qty: &str, amount: &str) -> Id {
        let (org, main) = (self.org, self.main);
        self.t.post_doc(
            "test_receipt",
            org,
            on,
            json!({"warehouse": main}),
            json!({"goods": [{"item": item, "qty": qty, "amount": amount}]}),
        )
    }

    fn save(&mut self, doc_type: &str, on: &str, header: Value, goods: Value, post: bool) -> Id {
        let doc = self
            .t
            .doc_json(doc_type, self.org, on, header, json!({ "goods": goods }));
        crate::common::id_of(&self.t.save_doc(doc, post))
    }

    /// 10.03: 120 kg of sugar and 5 kg of tea moved to «Магазин».
    fn transfer(&mut self, post: bool) -> Id {
        let (main, shop, sugar, tea) = (self.main, self.shop, self.sugar, self.tea);
        self.save(
            "inventory.stock_transfer",
            "2026-03-10",
            json!({"warehouseFrom": main, "warehouseTo": shop}),
            json!([{"item": sugar, "qty": "120"}, {"item": tea, "qty": "5"}]),
            post,
        )
    }

    /// 31.03: the count of «Основний склад» after the transfer: 27 kg of sugar counted (30 in the
    /// books), 16 kg of tea (15 in the books).
    fn count(&mut self) -> Id {
        self.transfer(true);
        let (main, sugar, tea, melnyk) = (self.main, self.sugar, self.tea, self.melnyk);
        let [director, accountant, merchandiser] = self.commission;
        // The materially responsible person is not a member of the commission (Положення № 879
        // розд. II п. 2.4): she gives the receipt and signs in that capacity.
        let doc = self.t.doc_json(
            "inventory.count",
            self.org,
            "2026-03-31",
            json!({"warehouse": main, "responsible": melnyk}),
            json!({
                "goods": [{"item": sugar, "actualQty": "27"}, {"item": tea, "actualQty": "16"}],
                "commission": [
                    {"employee": director, "chairman": true},
                    {"employee": accountant},
                    {"employee": merchandiser},
                ],
            }),
        );
        crate::common::id_of(&self.t.save_doc(doc, false))
    }

    /// A document «на підставі» the count, saved (and posted) as it is filled.
    fn based_on(&mut self, doc_type: &str, count: Id, edit: impl FnOnce(&mut Value)) -> Id {
        let mut doc = self.t.ok(
            "doc.new",
            json!({"type": doc_type, "org": self.org, "basedOn": count}),
        );
        edit(&mut doc);
        crate::common::id_of(&self.t.save_doc(doc, true))
    }
}

/// Every page with item lines of the long documents (item numbers `Т-0…`) repeats the table header
/// once; every page has the footer «Сторінка X з Y».
fn assert_pages(form: &print::testing::RenderedForm, header: &str) {
    let mut with_lines = 0;
    for (i, page) in form.page_texts.iter().enumerate() {
        if page.contains(LONG_CODE) {
            with_lines += 1;
            assert_eq!(count(page, header), 1, "table header on page {}", i + 1);
        }
        assert_text(page, &[&format!("Сторінка {} з {}", i + 1, form.pages)]);
    }
    assert!(with_lines >= 2, "lines on {with_lines} page(s)");
}

// ---------------------------------------------------------------- transfer_waybill

#[test]
fn transfer_waybill_has_warehouses_cost_and_words() {
    let mut f = fx();
    let id = f.transfer(true);
    let src = document_source(&f.t, id, None);
    assert_eq!(
        src.file_name,
        "Накладна на внутрішнє переміщення ПМ-000001 від 10.03.2026.pdf"
    );
    let d = &src.data;
    assert_eq!(d["title"], "Накладна на внутрішнє переміщення");
    assert_eq!(d["number"], "ПМ-000001");
    assert_eq!(d["date"], "10 березня 2026 р.");
    assert_eq!(d["frame"]["watermark"], Value::Null);
    assert_eq!(d["org"]["code"], "34554322");
    assert_eq!(
        d["from"],
        "Основний склад (м. Київ, вул. Складська, 5), матеріально відповідальна особа — \
         Ольга МЕЛЬНИК"
    );
    assert_eq!(
        d["to"],
        "Магазин, матеріально відповідальна особа — Денис КРАВЧУК"
    );
    // FIFO: sugar 100 × 40.00 + 20 × 45.00 = 4 000.00 + 900.00 = 4 900.00, 4 900 / 120 =
    // 40.8333 per kg; tea 5 × 150.00 = 750.00
    assert_eq!(
        d["lines"]["rows"],
        json!([
            [
                "1",
                "Цукор білий",
                "ЦК-001",
                "кг",
                "120",
                "40,8333",
                "4 900,00"
            ],
            ["2", "Чай чорний", "ЧЙ-002", "кг", "5", "150,00", "750,00"],
        ])
    );
    // 4 900.00 + 750.00 = 5 650.00; 120 + 5 = 125 kg
    assert_eq!(d["totals"], json!([["Усього", "5 650,00"]]));
    assert_eq!(
        d["words"],
        "П'ять тисяч шістсот п'ятдесят гривень 00 копійок"
    );
    assert_eq!(d["totalQty"], "125 (сто двадцять п'ять)");
    assert_eq!(d["count"], 2);
    let s = &d["signatures"];
    assert_eq!(s[0]["role"], "Відпуск дозволив");
    assert_eq!(s[0]["position"], "Директор");
    assert_eq!(s[0]["name"], "Олег БОНДАРЕНКО");
    assert_eq!(s[1]["role"], "Відпустив (здав)");
    assert_eq!(s[1]["name"], "Ольга МЕЛЬНИК");
    assert_eq!(s[2]["role"], "Отримав (прийняв)");
    assert_eq!(s[2]["name"], "Денис КРАВЧУК");

    let form = render_document(&f.t, id, Some("inventory.transfer_waybill"));
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &[
            "Товариство з обмеженою відповідальністю «Склад-Сервіс»",
            "код за ЄДРПОУ 34554322",
            "Накладна на внутрішнє переміщення № ПМ-000001 від 10 березня 2026 р.",
            "Основний склад (м. Київ, вул. Складська, 5)",
            "Кореспонденція рахунків:",
            "Цукор білий",
            "4 900,00",
            "Усього:",
            "5 650,00",
            "П'ять тисяч шістсот п'ятдесят гривень 00 копійок",
            "Відпустив (здав)",
            "Ольга МЕЛЬНИК",
            "Отримав (прийняв)",
            "Денис КРАВЧУК",
            "Сторінка 1 з 1",
        ],
    );
    assert!(!form.text.contains("НЕ ПРОВЕДЕНО"));
    assert_eq!(
        form.pdf,
        render_document(&f.t, id, None).pdf,
        "deterministic"
    );
}

#[test]
fn transfer_draft_prints_the_estimate_with_a_watermark() {
    let mut f = fx();
    let id = f.transfer(false);
    let form = render_document(&f.t, id, None);
    // A draft's estimate is the same FIFO cost: 4 900.00 + 750.00.
    assert_eq!(form.data()["totals"], json!([["Усього", "5 650,00"]]));
    assert_eq!(form.data()["frame"]["watermark"], "НЕ ПРОВЕДЕНО");
    assert_text(&form.text, &["НЕ ПРОВЕДЕНО"]);
    f.t.ok("doc.markDeleted", json!({"id": id, "mark": true}));
    let deleted = render_document(&f.t, id, None);
    assert_text(&deleted.text, &["ПОЗНАЧЕНО НА ВИЛУЧЕННЯ"]);
}

#[test]
fn back_dated_receipts_change_the_printed_cost_of_a_posted_transfer() {
    let mut f = fx();
    let id = f.transfer(true);
    // A receipt of 10 kg at 30.00 on 28.02 comes first in FIFO: 10 × 30 + 100 × 40 + 10 × 45 =
    // 300 + 4 000 + 450 = 4 750.00 for the 120 kg of sugar.
    f.receipt("2026-02-28", f.sugar, "10", "300");
    let d = document_source(&f.t, id, None).data;
    assert_eq!(d["lines"]["rows"][0][6], "4 750,00");
    assert_eq!(d["totals"], json!([["Усього", "5 500,00"]]));
}

// ---------------------------------------------------------------- inventory_list

#[test]
fn inventory_list_has_book_and_counted_values_and_totals_in_words() {
    let mut f = fx();
    let id = f.count();
    let src = document_source(&f.t, id, None);
    assert_eq!(
        src.file_name,
        "Інвентаризаційний опис ІН-000001 від 31.03.2026.pdf"
    );
    let d = &src.data;
    assert_eq!(d["title"], "Інвентаризаційний опис");
    assert_eq!(d["subtitle"], "товарно-матеріальних цінностей");
    // An inventory count is never posted: no watermark.
    assert_eq!(d["frame"]["watermark"], Value::Null);
    assert_eq!(
        d["warehouse"],
        "Основний склад (м. Київ, вул. Складська, 5)"
    );
    assert_eq!(d["responsible"], "Ольга МЕЛЬНИК");
    assert_eq!(d["asOf"], "31.03.2026");
    // The books after the transfer: sugar 150 − 120 = 30 kg, the rest of the 45.00 batch: 30 × 45 =
    // 1 350.00; tea 20 − 5 = 15 kg × 150 = 2 250.00. Counted: sugar 27 kg → 1 350.00 − 3 × 45.00 =
    // 1 215.00; tea 16 kg → 2 250 + 150 = 2 400.00.
    assert_eq!(
        d["lines"]["rows"],
        json!([
            [
                "1",
                "Цукор білий",
                "ЦК-001",
                "кг",
                "45,00",
                "27",
                "1 215,00",
                "30",
                "1 350,00"
            ],
            [
                "2",
                "Чай чорний",
                "ЧЙ-002",
                "кг",
                "150,00",
                "16",
                "2 400,00",
                "15",
                "2 250,00"
            ],
            // 27 + 16 = 43; 1 215 + 2 400 = 3 615.00; 30 + 15 = 45; 1 350 + 2 250 = 3 600.00
            ["", "Разом", "", "", "", "43", "3 615,00", "45", "3 600,00"],
        ])
    );
    assert_eq!(d["lines"]["boldRows"], json!([2]));
    assert_eq!(
        d["groups"],
        json!([
            "",
            "",
            "",
            "",
            "",
            "Фактична наявність",
            "Фактична наявність",
            "За даними бухгалтерського обліку",
            "За даними бухгалтерського обліку"
        ])
    );
    assert_eq!(
        d["summary"],
        json!([
            ["а) кількість порядкових номерів", "2 (два)"],
            ["б) загальна кількість одиниць, фактично", "43 (сорок три)"],
            [
                "в) на суму, фактично",
                "3 615,00 грн (Три тисячі шістсот п'ятнадцять гривень 00 копійок)"
            ],
        ])
    );
    // The responsible person is not a member of the commission; the positions come from the
    // employee records as of the count date.
    let c = &d["commission"];
    assert_eq!(c.as_array().unwrap().len(), 3);
    assert_eq!(c[0]["role"], "Голова комісії");
    assert_eq!(c[0]["position"], "Директор");
    assert_eq!(c[0]["name"], "Олег БОНДАРЕНКО");
    assert_eq!(c[1]["role"], "Член комісії");
    assert_eq!(c[1]["position"], "Головний бухгалтер");
    assert_eq!(c[1]["name"], "Марія ШЕВЧЕНКО");
    assert_eq!(c[2]["position"], "Товарознавець");
    assert_eq!(c[2]["name"], "Андрій ТКАЧЕНКО");
    assert_eq!(d["responsibleSignature"][0]["name"], "Ольга МЕЛЬНИК");
    assert_eq!(d["checked"][0]["name"], "Марія ШЕВЧЕНКО");

    let form = render_document(&f.t, id, None);
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &[
            "Інвентаризаційний опис № ІН-000001 від 31 березня 2026 р.",
            "товарно-матеріальних цінностей",
            "код за ЄДРПОУ 34554322",
            "Розписка",
            "До початку проведення інвентаризації всі видаткові та прибуткові",
            "Фактична наявність",
            "За даними бухгалтерського обліку",
            "Цукор білий",
            "1 215,00",
            "3 615,00",
            "Разом за описом:",
            "2 (два)",
            "43 (сорок три)",
            "Три тисячі шістсот п'ятнадцять гривень 00 копійок",
            "Голова комісії",
            "Олег БОНДАРЕНКО",
            "Член комісії",
            "Товарознавець",
            "з № 1 до № 2",
            "Матеріально відповідальна особа",
            "Ольга МЕЛЬНИК",
            "Зазначені в цьому описі дані та підрахунки перевірив:",
            "Головний бухгалтер",
            "Сторінка 1 з 1",
        ],
    );
    assert!(!form.text.contains("НЕ ПРОВЕДЕНО"));
    assert_eq!(
        form.pdf,
        render_document(&f.t, id, None).pdf,
        "deterministic"
    );

    f.t.ok("doc.markDeleted", json!({"id": id, "mark": true}));
    let deleted = render_document(&f.t, id, None);
    assert_text(&deleted.text, &["ПОЗНАЧЕНО НА ВИЛУЧЕННЯ"]);
}

// ---------------------------------------------------------------- count_comparison

#[test]
fn count_comparison_lists_only_differences() {
    let mut f = fx();
    let id = f.count();
    let src = document_source(&f.t, id, Some("inventory.count_comparison"));
    assert_eq!(
        src.file_name,
        "Звіряльна відомість результатів інвентаризації ІН-000001 від 31.03.2026.pdf"
    );
    let d = &src.data;
    assert_eq!(d["frame"]["landscape"], true);
    assert_eq!(d["list"], "№ ІН-000001 від 31.03.2026");
    // The groups name what is measured, and each sub-column has its unit in its own header, so
    // quantities are not labelled as hryvnias.
    assert_eq!(
        d["groups"],
        json!([
            "",
            "",
            "",
            "",
            "",
            "",
            "За даними бухгалтерського обліку",
            "За даними бухгалтерського обліку",
            "Фактична наявність",
            "Фактична наявність",
            "Результати інвентаризації: лишок",
            "Результати інвентаризації: лишок",
            "Результати інвентаризації: нестача",
            "Результати інвентаризації: нестача"
        ])
    );
    assert_eq!(
        d["lines"]["header"],
        json!([
            "№ з/п",
            "№ за описом",
            "Найменування",
            "Номенкл. номер",
            "Од. вим.",
            "Ціна, грн",
            "к-сть",
            "сума, грн",
            "к-сть",
            "сума, грн",
            "к-сть",
            "сума, грн",
            "к-сть",
            "сума, грн"
        ])
    );
    // sugar: 3 kg short × 45.00 = 135.00; tea: 1 kg surplus × 150.00 = 150.00
    assert_eq!(
        d["lines"]["rows"],
        json!([
            [
                "1",
                "1",
                "Цукор білий",
                "ЦК-001",
                "кг",
                "45,00",
                "30",
                "1 350,00",
                "27",
                "1 215,00",
                "",
                "",
                "3",
                "135,00"
            ],
            [
                "2",
                "2",
                "Чай чорний",
                "ЧЙ-002",
                "кг",
                "150,00",
                "15",
                "2 250,00",
                "16",
                "2 400,00",
                "1",
                "150,00",
                "",
                ""
            ],
            [
                "",
                "",
                "Разом",
                "",
                "",
                "",
                "",
                "3 600,00",
                "",
                "3 615,00",
                "",
                "150,00",
                "",
                "135,00"
            ],
        ])
    );
    assert_eq!(
        d["summary"],
        json!([
            [
                "Лишки на суму",
                "150,00 грн (Сто п'ятдесят гривень 00 копійок)"
            ],
            [
                "Нестачі на суму",
                "135,00 грн (Сто тридцять п'ять гривень 00 копійок)"
            ],
        ])
    );
    assert_eq!(d["signatures"][1]["name"], "Марія ШЕВЧЕНКО");
    assert_eq!(d["signatures"][2]["name"], "Ольга МЕЛЬНИК");

    let form = render_document(&f.t, id, Some("inventory.count_comparison"));
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &[
            "Звіряльна відомість результатів інвентаризації № ІН-000001 від 31 березня 2026 р.",
            "За даними бухгалтерського обліку",
            "Фактична наявність",
            "Результати інвентаризації: лишок",
            "Результати інвентаризації: нестача",
            "сума, грн",
            "135,00",
            "Сто п'ятдесят гривень 00 копійок",
            "Сто тридцять п'ять гривень 00 копійок",
            "Відомість склав",
            "Перевірив",
            "Сторінка 1 з 1",
        ],
    );
    for wrong in [
        "обліку, грн",
        "наявність, грн",
        "лишок, грн",
        "нестача, грн",
    ] {
        assert_eq!(count(&form.text, wrong), 0, "{wrong}\n{}", form.text);
    }
    assert_eq!(count(&form.text, "сума, грн"), 4, "{}", form.text);
    assert_eq!(
        form.pdf,
        render_document(&f.t, id, Some("inventory.count_comparison")).pdf
    );
}

#[test]
fn count_without_differences_says_so() {
    let mut f = fx();
    let (main, sugar) = (f.main, f.sugar);
    // The books on 31.03: 150 kg of sugar (no transfer).
    let id = f.save(
        "inventory.count",
        "2026-03-31",
        json!({"warehouse": main}),
        json!([{"item": sugar, "actualQty": "150"}]),
        false,
    );
    let form = render_document(&f.t, id, Some("inventory.count_comparison"));
    assert_eq!(form.data()["hasLines"], false);
    assert_text(
        &form.text,
        &[
            "Розбіжностей між фактичною наявністю цінностей і даними бухгалтерського обліку не виявлено.",
            "Лишки на суму:",
            "0,00 грн (Нуль гривень 00 копійок)",
        ],
    );
    // If the count names no responsible person, the warehouse's one is used; the commission gets
    // blank places for the chairman and two members.
    let list = render_document(&f.t, id, None);
    assert_eq!(list.data()["responsible"], "Ольга МЕЛЬНИК");
    let c = &list.data()["commission"];
    assert_eq!(c[0]["name"], "");
    assert_eq!(c.as_array().unwrap().len(), 3);
}

// ---------------------------------------------------------------- writeoff_act

#[test]
fn writeoff_act_on_the_basis_of_a_count() {
    let mut f = fx();
    let count = f.count();
    let person = f.t.counterparty("Мельник Ольга Сергіївна");
    let id = f.based_on("inventory.stock_writeoff", count, |doc| {
        doc["header"]["culpablePerson"] = json!(person);
        doc["header"]["recoveryAmount"] = json!("180");
        doc["comment"] = json!("Нестача понад норми природного убутку");
    });
    let src = document_source(&f.t, id, None);
    assert_eq!(
        src.file_name,
        "Акт списання запасів СП-000001 від 31.03.2026.pdf"
    );
    let d = &src.data;
    assert_eq!(d["title"], "Акт списання запасів");
    assert_eq!(d["approval"]["position"], "Директор");
    assert_eq!(d["approval"]["name"], "Олег БОНДАРЕНКО");
    assert_eq!(d["reason"], "Нестача за результатами інвентаризації");
    assert_eq!(
        d["basis"],
        "Інвентаризаційний опис № ІН-000001 від 31.03.2026"
    );
    assert_eq!(d["responsible"], "Ольга МЕЛЬНИК");
    assert_eq!(
        d["opening"],
        "Комісія у складі: голова комісії — директор Олег БОНДАРЕНКО; члени комісії: \
         головний бухгалтер Марія ШЕВЧЕНКО, товарознавець Андрій ТКАЧЕНКО, призначена наказом \
         (розпорядженням) № ______ від «____» ____________ 20____ р., у присутності матеріально \
         відповідальної особи Ольга МЕЛЬНИК склала цей акт про те, що наведені нижче запаси \
         підлягають списанню."
    );
    // The 3 kg short of sugar at the cost of the 45.00 batch: 135.00 to 947.
    assert_eq!(
        d["lines"]["rows"],
        json!([[
            "1",
            "Цукор білий",
            "ЦК-001",
            "кг",
            "3",
            "45,00",
            "135,00",
            "947",
            "Нестачі і втрати"
        ]])
    );
    assert_eq!(d["totals"], json!([["Усього", "135,00"]]));
    assert_eq!(d["words"], "Сто тридцять п'ять гривень 00 копійок");
    assert_eq!(d["recovery"]["person"], "Мельник Ольга Сергіївна");
    assert_eq!(
        d["recovery"]["amount"],
        "180,00 грн (Сто вісімдесят гривень 00 копійок)"
    );
    assert_eq!(d["conclusion"], "Нестача понад норми природного убутку");
    let s = d["signatures"].as_array().unwrap();
    // Chairman, two members, the responsible person.
    assert_eq!(s.len(), 4);
    assert_eq!(s[3]["role"], "Матеріально відповідальна особа");
    assert_eq!(s[3]["name"], "Ольга МЕЛЬНИК");

    let form = render_document(&f.t, id, None);
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &[
            "ЗАТВЕРДЖУЮ",
            "Директор ТОВ «Склад-Сервіс»",
            "Акт списання запасів № СП-000001 від 31 березня 2026 р.",
            "Нестача за результатами інвентаризації",
            "Інвентаризаційний опис № ІН-000001 від 31.03.2026",
            "Нестачі і втрати",
            "Усього:",
            "135,00",
            "Сто тридцять п'ять гривень 00 копійок",
            "Відшкодування збитку винною особою",
            "180,00 грн (Сто вісімдесят гривень 00 копійок)",
            "Висновок комісії:",
            "Голова комісії",
            "Член комісії",
            "Матеріально відповідальна особа",
            "Сторінка 1 з 1",
        ],
    );
    assert_eq!(
        form.pdf,
        render_document(&f.t, id, None).pdf,
        "deterministic"
    );
}

#[test]
fn writeoff_draft_by_hand_has_a_watermark_and_blank_commission() {
    let mut f = fx();
    let (main, tea) = (f.main, f.tea);
    let id = f.save(
        "inventory.stock_writeoff",
        "2026-03-20",
        json!({"warehouse": main, "reason": "ADMIN"}),
        json!([{"item": tea, "qty": "2"}]),
        false,
    );
    let form = render_document(&f.t, id, None);
    let d = form.data();
    assert_eq!(d["frame"]["watermark"], "НЕ ПРОВЕДЕНО");
    assert_eq!(d["basis"], "");
    assert_eq!(d["reason"], "Використання на адміністративні потреби");
    // estimate: 2 kg × 150.00 = 300.00 to 92
    assert_eq!(d["lines"]["rows"][0][6], "300,00");
    assert_eq!(d["lines"]["rows"][0][7], "92");
    assert_eq!(d["recovery"], Value::Null);
    assert_eq!(d["signatures"][0]["name"], "");
    // The responsible person of the warehouse.
    assert_eq!(d["signatures"][3]["name"], "Ольга МЕЛЬНИК");
    assert_text(
        &form.text,
        &["НЕ ПРОВЕДЕНО", "300,00", "Триста гривень 00 копійок"],
    );
}

// ---------------------------------------------------------------- surplus_act

#[test]
fn surplus_act_on_the_basis_of_a_count() {
    let mut f = fx();
    let count = f.count();
    let id = f.based_on("inventory.stock_surplus", count, |_| {});
    let src = document_source(&f.t, id, None);
    assert_eq!(
        src.file_name,
        "Акт оприбуткування лишків ОП-000001 від 31.03.2026.pdf"
    );
    let d = &src.data;
    assert_eq!(d["title"], "Акт оприбуткування лишків");
    assert_eq!(
        d["basis"],
        "Інвентаризаційний опис № ІН-000001 від 31.03.2026"
    );
    // The surplus of 1 kg of tea at the count's unit cost 150.00.
    assert_eq!(
        d["lines"]["rows"],
        json!([["1", "Чай чорний", "ЧЙ-002", "кг", "1", "150,00", "150,00"]])
    );
    assert_eq!(d["totals"], json!([["Усього", "150,00"]]));
    assert_eq!(d["words"], "Сто п'ятдесят гривень 00 копійок");
    // The correspondence from the entries (`print::correspondence`), the income item apart.
    assert_eq!(
        d["accounts"],
        "Дт 281 «Товари на складі» — Кт 719 «Інші доходи від операційної діяльності» — 150,00 грн"
    );
    assert_eq!(d["incomeItem"], "Оприбуткування лишків");
    assert!(
        d["opening"]
            .as_str()
            .unwrap()
            .ends_with("склала цей акт про те, що під час інвентаризації виявлено лишки наведених нижче запасів, які підлягають оприбуткуванню за обліковою ціною або оцінкою можливого використання на дату складання акта.")
    );
    assert_eq!(
        d["signatures"][3]["role"],
        "Цінності прийняв на відповідальне зберігання"
    );

    let form = render_document(&f.t, id, None);
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &[
            "ЗАТВЕРДЖУЮ",
            "Акт оприбуткування лишків № ОП-000001 від 31 березня 2026 р.",
            "Чай чорний",
            "Усього:",
            "150,00",
            "Сто п'ятдесят гривень 00 копійок",
            "Кореспонденція рахунків:",
            "Голова комісії",
            "Цінності прийняв на відповідальне зберігання",
            "Сторінка 1 з 1",
        ],
    );
    assert_eq!(
        form.pdf,
        render_document(&f.t, id, None).pdf,
        "deterministic"
    );
}

#[test]
fn surplus_draft_has_a_watermark() {
    let mut f = fx();
    let (main, sugar) = (f.main, f.sugar);
    // 2.5 kg × 41.20 = 103.00
    let id = f.save(
        "inventory.stock_surplus",
        "2026-03-20",
        json!({"warehouse": main}),
        json!([{"item": sugar, "qty": "2.5", "price": "41.2"}]),
        false,
    );
    let form = render_document(&f.t, id, None);
    assert_eq!(form.data()["frame"]["watermark"], "НЕ ПРОВЕДЕНО");
    assert_eq!(
        form.data()["lines"]["rows"][0],
        json!(["1", "Цукор білий", "ЦК-001", "кг", "2,5", "41,20", "103,00"])
    );
    assert_text(&form.text, &["НЕ ПРОВЕДЕНО", "Сто три гривні 00 копійок"]);
    assert_eq!(form.data()["basis"], "");
    assert!(
        form.data()["opening"]
            .as_str()
            .unwrap()
            .contains("склала цей акт про те, що виявлено лишки")
    );
}

// ---------------------------------------------------------------- long documents

const LONG: usize = 65;
const LONG_ITEM: &str = "Товар для довгого документа";
const LONG_CODE: &str = "Т-0";

/// 65 goods, 10 pieces each at 10.00 + i per piece on «Основний склад».
fn many(f: &mut Fx) -> Vec<Id> {
    let items: Vec<Id> = (0..LONG)
        .map(|i| {
            item(
                &mut f.t,
                &format!("{LONG_ITEM} № {:02}", i + 1),
                &format!("Т-{:03}", i + 1),
                "pcs",
            )
        })
        .collect();
    let goods: Vec<Value> = items
        .iter()
        .enumerate()
        .map(|(i, it)| json!({"item": it, "qty": "10", "amount": format!("{}", 10 * (10 + i))}))
        .collect();
    let (org, main) = (f.org, f.main);
    f.t.post_doc(
        "test_receipt",
        org,
        "2026-03-02",
        json!({"warehouse": main}),
        json!({ "goods": goods }),
    );
    items
}

/// Σ (10 + i), i = 0..64 = 65 × 10 + 64 × 65 / 2 = 650 + 2 080 = 2 730.
const LONG_UNIT_SUM: &str = "2 730,00";

#[test]
fn long_transfer_writeoff_and_surplus_span_pages() {
    let mut f = fx();
    let items = many(&mut f);
    let one: Vec<Value> = items
        .iter()
        .map(|i| json!({"item": i, "qty": "1"}))
        .collect();
    let (main, shop) = (f.main, f.shop);
    let transfer = f.save(
        "inventory.stock_transfer",
        "2026-03-15",
        json!({"warehouseFrom": main, "warehouseTo": shop}),
        json!(one),
        true,
    );
    let form = render_document(&f.t, transfer, None);
    assert!(form.pages >= 2, "{} page(s)", form.pages);
    assert_pages(&form, "Найменування");
    // One piece of each at 10 + i: Σ = 2 730.00.
    assert_text(
        &form.text,
        &[
            LONG_UNIT_SUM,
            "Дві тисячі сімсот тридцять гривень 00 копійок",
        ],
    );
    let last = form.page_texts.last().unwrap();
    assert_text(last, &["Усього:", "Отримав (прийняв)"]);

    let writeoff = f.save(
        "inventory.stock_writeoff",
        "2026-03-16",
        json!({"warehouse": main, "reason": "SPOILAGE"}),
        json!(one),
        true,
    );
    let form = render_document(&f.t, writeoff, None);
    assert!(form.pages >= 2, "{} page(s)", form.pages);
    assert_pages(&form, "Стаття витрат");
    assert_text(&form.text, &[LONG_UNIT_SUM]);
    let last = form.page_texts.last().unwrap();
    assert_text(last, &["Усього:", "Матеріально відповідальна особа"]);

    let priced: Vec<Value> = items
        .iter()
        .enumerate()
        .map(|(i, it)| json!({"item": it, "qty": "1", "price": format!("{}", 10 + i)}))
        .collect();
    let surplus = f.save(
        "inventory.stock_surplus",
        "2026-03-17",
        json!({"warehouse": main}),
        json!(priced),
        true,
    );
    let form = render_document(&f.t, surplus, None);
    assert!(form.pages >= 2, "{} page(s)", form.pages);
    assert_pages(&form, "Найменування");
    assert_text(&form.text, &[LONG_UNIT_SUM]);
}

#[test]
fn long_inventory_list_and_comparison_span_pages() {
    let mut f = fx();
    let items = many(&mut f);
    // Odd lines: 9 counted (1 short), even lines: 11 (1 surplus).
    let rows: Vec<Value> = items
        .iter()
        .enumerate()
        .map(|(i, it)| json!({"item": it, "actualQty": if i % 2 == 0 { "9" } else { "11" }}))
        .collect();
    let (main, melnyk) = (f.main, f.melnyk);
    let id = f.save(
        "inventory.count",
        "2026-03-31",
        json!({"warehouse": main, "responsible": melnyk}),
        json!(rows),
        false,
    );
    let list = render_document(&f.t, id, None);
    assert!(list.pages >= 2, "{} page(s)", list.pages);
    assert_pages(&list, "За даними бухгалтерського обліку");
    // 33 lines × 9 + 32 × 11 = 297 + 352 = 649 pieces counted; 65 lines
    assert_text(
        &list.text,
        &[
            "65 (шістдесят п'ять)",
            "649 (шістсот сорок дев'ять)",
            "з № 1 до № 65",
        ],
    );
    let last = list.page_texts.last().unwrap();
    assert_text(
        last,
        &["Зазначені в цьому описі дані та підрахунки перевірив"],
    );

    let cmp = render_document(&f.t, id, Some("inventory.count_comparison"));
    assert!(cmp.pages >= 2, "{} page(s)", cmp.pages);
    assert_pages(&cmp, "Результати інвентаризації: нестача");
    // shortages: lines 1, 3, …, 65 (i = 0, 2, …, 64) at 10 + i: 33 × 10 + 2 × (0 + 1 + … + 32)
    // = 330 + 2 × 528 = 1 386.00; surpluses: i = 1, 3, …, 63: 32 × 10 + (1 + 3 + … + 63) =
    // 320 + 1 024 = 1 344.00
    let d = cmp.data();
    assert_eq!(
        d["summary"],
        json!([
            [
                "Лишки на суму",
                "1 344,00 грн (Одна тисяча триста сорок чотири гривні 00 копійок)"
            ],
            [
                "Нестачі на суму",
                "1 386,00 грн (Одна тисяча триста вісімдесят шість гривень 00 копійок)"
            ],
        ])
    );
}

// ---------------------------------------------------------------- menus and RPC

#[test]
fn forms_are_in_the_print_menus_with_their_defaults() {
    let mut t = app();
    let types = t.ok("meta.documentTypes", json!({}));
    let forms = |code: &str| {
        types
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["code"] == code)
            .unwrap()["printForms"]
            .clone()
    };
    let generic =
        json!({"code": "generic_document", "label": "Документ (загальна форма)", "default": false});
    assert_eq!(
        forms("inventory.stock_transfer"),
        json!([{"code": "inventory.transfer_waybill", "label": "Накладна на внутрішнє переміщення",
                "default": true}, generic])
    );
    assert_eq!(
        forms("inventory.stock_writeoff"),
        json!([{"code": "inventory.writeoff_act", "label": "Акт списання запасів", "default": true},
               generic])
    );
    assert_eq!(
        forms("inventory.stock_surplus"),
        json!([{"code": "inventory.surplus_act", "label": "Акт оприбуткування лишків", "default": true},
               generic])
    );
    assert_eq!(
        forms("inventory.count"),
        json!([
            {"code": "inventory.list", "label": "Інвентаризаційний опис", "default": true},
            {"code": "inventory.count_comparison",
             "label": "Звіряльна відомість результатів інвентаризації", "default": false},
            generic,
        ])
    );
}

#[test]
fn rpc_prints_the_comparison_and_rejects_foreign_forms() {
    let mut f = fx();
    let id = f.count();
    let printed = f.t.ok(
        "print.document",
        json!({"id": id, "form": "inventory.count_comparison"}),
    );
    assert_eq!(
        printed["fileName"],
        "Звіряльна відомість результатів інвентаризації ІН-000001 від 31.03.2026.pdf"
    );
    assert_eq!(printed["contentType"], "application/pdf");
    assert_eq!(printed["pages"], 1);
    // A form of another document type.
    let err = f.t.err(
        "print.document",
        json!({"id": id, "form": "inventory.transfer_waybill"}),
    );
    assert_eq!(err.code, 1004);
}

#[test]
fn employee_cards_give_positions_of_the_commission() {
    // The employee cards of the core (`engine::people`) with their positions.
    let mut t = crate::common::builder_with(|b| b.platform(PrintModule), |_app| {}).build();
    let org = t.org("ТОВ «Склад»");
    let storekeeper = t.catalog("position", "Комірник", json!({}));
    let economist = t.catalog("position", "Економіст", json!({}));
    let melnyk = t.employee(
        org,
        "Мельник Ольга Сергіївна",
        json!({"position": storekeeper}),
    );
    let lytvyn = t.employee(org, "Литвин Ірина Павлівна", json!({"position": economist}));
    let wh = t.warehouse("Склад");
    let sugar = t.goods("Цукор");
    let doc = t.doc_json(
        "inventory.count",
        org,
        "2026-03-31",
        json!({"warehouse": wh, "responsible": melnyk}),
        json!({"goods": [{"item": sugar, "actualQty": "0"}],
               "commission": [{"employee": lytvyn}]}),
    );
    let id = crate::common::id_of(&t.save_doc(doc, false));
    let d = document_source(&t, id, None).data;
    let c = &d["commission"];
    assert_eq!(c[0]["role"], "Голова комісії");
    assert_eq!(c[0]["position"], "Економіст");
    assert_eq!(c[0]["name"], "Ірина ЛИТВИН");
    // A commission of one member leaves blank places to sign by hand.
    assert_eq!(c.as_array().unwrap().len(), 3);
    assert_eq!(c[1]["position"], "");
    assert_eq!(c[1]["name"], "");
    assert_eq!(d["responsibleSignature"][0]["position"], "Комірник");
}
