//! Print forms «Податкова накладна» (`vat.tax_invoice`) and «Розрахунок коригування»
//! (`vat.adjustment`, додаток 2): the forms of наказ Мінфіну № 1307 у редакції наказу № 400 filled
//! with the values of the files J1201016 / J1201216. Every printed cell is compared with the file;
//! also covered are the parties of the reason types, rate codes, multi-page documents, watermarks,
//! determinism and the forms menu. Expected values are computed by hand in the comments.

use crate::common;

use std::time::{Duration, Instant};

use common::print_app_on;
use engine::prelude::*;
use engine::testing::TestApp;
use mod_vat::invoices::documents::tax_adjustment::print::vat_adjustment::LAYOUT as RK_LAYOUT;
use mod_vat::invoices::documents::tax_invoice::print::tax_invoice::LAYOUT as PN_LAYOUT;
use mod_vat::invoices::print::blank;
use pretty_assertions::assert_eq;
use print::testing::{
    assert_text, count, document_source, render_checked, render_document, render_report,
};

struct Fx {
    t: TestApp,
    org: Id,
    buyer: Id,
    contract: Id,
    coffee: Id,
    consulting: Id,
    bandage: Id,
}

fn fx() -> Fx {
    let mut t = print_app_on("2026-03-31");
    let org = t.catalog(
        "organization",
        "ТОВ «Приклад Трейд»",
        json!({
            "fullName": "Товариство з обмеженою відповідальністю «Приклад Трейд»",
            "edrpou": "34554322",
            "ipn": "345543226548",
            "vatPayer": true,
            "taxSystem": "GENERAL",
            "address": "03150, м. Київ, вул. Прикладна, 1, оф. 12",
            "director": "Бондаренко Олег Іванович",
            "directorRnokpp": "3010000010",
            "accountant": "Шевченко Марія Петрівна",
        }),
    );
    // The tax office makes the ЄРПН file possible; the printed form is compared with it.
    let office = t.by_code("tax_office", "2650");
    let mut item = t.ok("catalog.get", json!({"type": "organization", "id": org}));
    item["data"]["taxOffice"] = json!(office);
    t.ok(
        "catalog.save",
        json!({"type": "organization", "item": item}),
    );
    let buyer = t.catalog(
        "counterparty",
        "ТОВ «Альфа-Маркет»",
        json!({"kind": "LEGAL", "fullName": "Товариство з обмеженою відповідальністю «Альфа-Маркет»",
               "edrpou": "41111111", "ipn": "411111126591", "vatPayer": true,
               "address": "02094, м. Київ, вул. Торгова, 10"}),
    );
    let contract = t.catalog(
        "contract",
        "Договір поставки № П-1",
        json!({"org": org, "counterparty": buyer, "kind": "SALE", "number": "П-1",
               "date": "2025-12-15"}),
    );
    let kg = t.unit("kg");
    let pcs = t.unit("pcs");
    let service = t.unit("service");
    let coffee = t.catalog(
        "item",
        "Кава смажена в зернах",
        json!({"kind": "GOODS", "unit": kg, "vatRate": "20", "uktzed": "0901210000"}),
    );
    let consulting = t.catalog(
        "item",
        "Консультаційні послуги з питань інформатизації",
        json!({"kind": "SERVICE", "unit": service, "vatRate": "20", "uktzed": "62.02"}),
    );
    let bandage = t.catalog(
        "item",
        "Бинт медичний стерильний",
        json!({"kind": "GOODS", "unit": pcs, "vatRate": "7", "uktzed": "3005"}),
    );
    Fx {
        t,
        org,
        buyer,
        contract,
        coffee,
        consulting,
        bandage,
    }
}

fn id_of(v: &Value) -> Id {
    Id::parse(v["id"].as_str().unwrap()).unwrap()
}

impl Fx {
    /// A tax invoice on 10.03.2026 to the buyer: rows `(item, qty, price without VAT)`.
    fn invoice_to(
        &mut self,
        buyer: Id,
        contract: Option<Id>,
        header: Value,
        rows: Value,
        post: bool,
    ) -> Id {
        let mut h = json!({"counterparty": buyer, "firstEvent": "SHIPMENT"});
        if let Some(c) = contract {
            h["contract"] = json!(c);
        }
        for (k, v) in header.as_object().unwrap() {
            h[k] = v.clone();
        }
        let doc = self.t.doc_json(
            "vat.tax_invoice",
            self.org,
            "2026-03-10",
            h,
            json!({"goods": rows}),
        );
        id_of(&self.t.save_doc(doc, post))
    }

    /// The standard invoice: coffee 2.5 kg × 400.00, consulting 1 × 1 500.00 (20%),
    /// bandages 10 × 12.50 (7%).
    fn invoice(&mut self, post: bool) -> Id {
        let rows = json!([
            {"item": self.coffee, "qty": "2.5", "price": "400"},
            {"item": self.consulting, "qty": "1", "price": "1500"},
            {"item": self.bandage, "qty": "10", "price": "12.50"},
        ]);
        self.invoice_to(self.buyer, Some(self.contract), json!({}), rows, post)
    }

    /// Tops up the registration limit of СЕА ПДВ: Dt 311 (СЕА) Ct 311 (current).
    fn fund_sea(&mut self, on: &str, sum: &str) {
        let current = self
            .t
            .bank_account(self.org, "Поточний", "UAH", json!({"kind": "CURRENT"}));
        let sea = self
            .t
            .bank_account(self.org, "СЕА ПДВ", "UAH", json!({"kind": "VAT"}));
        let mut op = self.t.doc_json(
            "manual_operation",
            self.org,
            on,
            json!({}),
            // The current account gets the money first: 311 moves the core register `cash`, whose
            // balance is controlled (as in `common::World::fund_sea`).
            json!({"entries": [
                {"dr": "311", "drSub1": current, "cr": "401", "amount": sum},
                {"dr": "311", "drSub1": sea, "cr": "311", "crSub1": current, "amount": sum}
            ]}),
        );
        op["comment"] = json!("Поповнення електронного рахунку ПДВ");
        self.t.save_doc(op, true);
    }

    fn register(&mut self, id: Id, on: &str) {
        let r = self.t.ok("vat.erpn.submit", json!({"id": id, "date": on}));
        assert_eq!(r["status"], "REGISTERED", "{r}");
    }

    /// A tax adjustment of an invoice on 20.03.2026.
    fn adjustment(&mut self, invoice: Id, kind: &str, reason: &str, rows: Value, post: bool) -> Id {
        let doc = self.t.doc_json(
            "vat.tax_adjustment",
            self.org,
            "2026-03-20",
            json!({"taxInvoice": invoice, "kind": kind, "reason": reason,
                   "counterparty": self.buyer, "contract": self.contract}),
            json!({"goods": rows}),
        );
        id_of(&self.t.save_doc(doc, post))
    }
}

/// The header cells of a printed form: `d.v`.
fn v<'a>(d: &'a Value, tag: &str) -> &'a str {
    d["v"][tag]
        .as_str()
        .unwrap_or_else(|| panic!("no cell {tag}"))
}

/// The values of «Розділ А» in the order of the form.
fn section_a(d: &Value) -> Vec<String> {
    d["sectionA"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["value"].as_str().unwrap().to_string())
        .collect()
}

/// The reference line `label` under the form.
fn reference(d: &Value, label: &str) -> String {
    d["reference"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r[0] == label)
        .unwrap_or_else(|| panic!("no reference line {label}"))[1]
        .as_str()
        .unwrap()
        .to_string()
}

/// The printed form of a posted document shows exactly its ЄРПН file: every element of the XML body
/// has a cell with the same value, and every filled cell is in the file.
fn assert_print_is_the_file(f: &mut Fx, id: Id, form: &str) {
    let d = document_source(&f.t, id, None).data;
    let built = f.t.ok(
        "regforms.preview",
        json!({"org": f.org, "form": form, "period": "2026-03", "document": id}),
    );
    let xml = built["files"][0]["xml"]
        .as_str()
        .expect("the file of the document");
    let layout = if form == "J1201016" {
        PN_LAYOUT
    } else {
        RK_LAYOUT
    };
    assert_eq!(
        blank::mismatches(&layout, &d, xml),
        Vec::<String>::new(),
        "{form}"
    );
}

// ---- tax_invoice ----------------------------------------------------------------------------

#[test]
fn tax_invoice_data_is_the_blank_of_order_400() {
    let mut f = fx();
    let id = f.invoice(true);
    let src = document_source(&f.t, id, None);
    assert_eq!(
        src.file_name,
        "Податкова накладна ПН-000001 від 10.03.2026.pdf"
    );
    let d = &src.data;
    assert_eq!(d["frame"]["landscape"], true);
    assert_eq!(
        d["grif"],
        json!([
            "ЗАТВЕРДЖЕНО",
            "Наказ Міністерства фінансів України",
            "31 грудня 2015 року № 1307",
            "(у редакції наказу Міністерства фінансів України",
            "від 09 серпня 2024 року № 400)"
        ])
    );
    // The header cells: dates as in the XML (ddmmyyyy), ПН-000001 → 1
    assert_eq!(v(d, "HFILL"), "10032026");
    assert_eq!(v(d, "HNUM"), "1");
    assert_eq!(v(d, "HNUM1"), "");
    for tag in ["R01G1", "R03G10S", "HORIG1", "HTYPR", "R001G1D", "R002G2S"] {
        assert_eq!(v(d, tag), "", "{tag}");
    }
    assert_eq!(d["frame"]["watermark"], Value::Null);
    assert_eq!(
        d["frame"]["footer"],
        "Податкова накладна № ПН-000001 від 10.03.2026"
    );
    // The parties, with the code of the tax number's source (1: ЄДРПОУ, footnote 5).
    assert_eq!(
        v(d, "HNAMESEL"),
        "Товариство з обмеженою відповідальністю «Приклад Трейд»"
    );
    assert_eq!(v(d, "HKSEL"), "345543226548");
    assert_eq!(v(d, "HTINSEL"), "34554322");
    assert_eq!(v(d, "HKS"), "1");
    assert_eq!(v(d, "HNUM2"), "");
    assert_eq!(
        v(d, "HNAMEBUY"),
        "Товариство з обмеженою відповідальністю «Альфа-Маркет»"
    );
    assert_eq!(v(d, "HKBUY"), "411111126591");
    assert_eq!(v(d, "HTINBUY"), "41111111");
    assert_eq!(v(d, "HKB"), "1");

    // Coffee 2.5 × 400.00 = 1 000.00, VAT 20% 200.00; consulting 1 500.00, VAT 300.00; bandages 10
    // × 12.50 = 125.00, VAT 7% 8.75. Графи 1, 2, 3.1, 3.2.1, 3.2.2, 3.3, 4–11.
    assert_eq!(
        d["numbers"],
        json!([
            "1", "2", "3.1", "3.2.1", "3.2.2", "3.3", "4", "5", "6", "7", "8", "9", "10", "11"
        ])
    );
    assert_eq!(
        d["rows"],
        json!([
            [
                "1",
                "Кава смажена в зернах",
                "0901210000",
                "",
                "",
                "",
                "кг",
                "0301",
                "2,5",
                "400,00",
                "20",
                "",
                "1 000,00",
                "200,00"
            ],
            [
                "2",
                "Консультаційні послуги з питань інформатизації",
                "",
                "",
                "",
                "62.02",
                "послуга",
                "",
                "1",
                "1 500,00",
                "20",
                "",
                "1 500,00",
                "300,00"
            ],
            [
                "3",
                "Бинт медичний стерильний",
                "3005",
                "",
                "",
                "",
                "шт",
                "2009",
                "10",
                "12,50",
                "7",
                "",
                "125,00",
                "8,75"
            ],
        ])
    );
    // I: 2 625.00 + 508.75 = 3 133.75; II: 200 + 300 + 8.75 = 508.75; III (20%) 500.00;
    // IV (7%) 8.75; VI base 20% 1 000 + 1 500 = 2 500.00; VII base 7% 125.00
    assert_eq!(
        section_a(d),
        vec![
            "3 133,75", "508,75", "500,00", "8,75", "", "2 500,00", "125,00", "", "", "", "", ""
        ]
    );
    assert_eq!(
        d["sectionA"][9]["label"],
        "Усього обсяги постачання на митній території України за ставкою 0 % (код ставки 902)"
    );
    // The signatory of the form: the director by default, the same as HBOS / HKBOS.
    assert_eq!(v(d, "HBOS"), "Олег БОНДАРЕНКО");
    assert_eq!(v(d, "HKBOS"), "3010000010");
    // The reference lines under the form.
    assert_eq!(
        reference(d, "Загальна сума коштів з ПДВ"),
        "Три тисячі сто тридцять три гривні 75 копійок, у т. ч. ПДВ: п'ятсот вісім гривень 75 копійок"
    );
    assert_eq!(
        reference(d, "Стан у ЄРПН"),
        "Не подано на реєстрацію в ЄРПН"
    );
    assert_eq!(reference(d, "Номер документа в обліку"), "ПН-000001");
    assert_eq!(
        reference(d, "Договір"),
        "Договір поставки № П-1 від 15.12.2025"
    );
    assert_eq!(reference(d, "Перша подія"), "Відвантаження (постачання)");
    assert_eq!(
        reference(d, "Особа, яка склала податкову накладну"),
        "Керівник"
    );
    // A buyer who is a VAT payer is printed as is, without the line «Покупець за даними обліку».
    assert_eq!(reference(d, "Покупець за даними обліку"), "");
    assert_eq!(reference(d, "Редакція бланка"), "");
    assert_print_is_the_file(&mut f, id, "J1201016");
}

#[test]
fn tax_invoice_pdf_has_the_elements_of_the_blank() {
    let mut f = fx();
    let id = f.invoice(true);
    // VAT 508.75 needs a registration limit of the same amount.
    f.fund_sea("2026-03-15", "508.75");
    f.register(id, "2026-03-20");
    let form = render_document(&f.t, id, Some("vat.tax_invoice"));
    assert!(form.pdf.starts_with(b"%PDF"));
    assert_eq!(form.pages, 1);
    assert_eq!(
        reference(form.data(), "Стан у ЄРПН"),
        "Зареєстровано в ЄРПН 20.03.2026, реєстраційний номер 9000000001"
    );
    assert_text(
        &form.text,
        &[
            "ЗАТВЕРДЖЕНО",
            "31 грудня 2015 року № 1307",
            "від 09 серпня 2024 року № 400)",
            "Зведена податкова накладна",
            "Складена на операції, звільнені від оподаткування",
            "Не підлягає наданню отримувачу (покупцю)",
            "(зазначається відповідний тип причини)",
            "Інформація про операцію з вивезення товарів за межі митної території України:",
            "(відмітка про форвардний контракт)",
            "Податкова накладна",
            "10032026",
            "(дата складання)",
            "(порядковий номер)",
            "Постачальник (продавець)",
            "Товариство з обмеженою відповідальністю «Приклад Трейд»",
            "345543226548",
            "(індивідуальний податковий номер)",
            "34554322",
            "Отримувач (покупець)",
            "411111126591",
            "Розділ А",
            "Загальна сума коштів, що підлягають сплаті, з урахуванням податку на додану вартість",
            "3 133,75",
            "508,75",
            "Усього обсяги постачання за основною ставкою (код ставки 20)",
            "2 500,00",
            "XII",
            "Дані щодо зворотної (заставної) тари",
            "Розділ Б",
            "ознака товару",
            "3.2.1",
            "3.2.2",
            "0901210000",
            "62.02",
            "0301",
            "Кава смажена в зернах",
            "1 000,00",
            "Суми податку на додану вартість, нараховані (сплачені) у зв'язку з постачанням",
            "Посадова (уповноважена) особа / фізична особа",
            "Олег БОНДАРЕНКО",
            "3010000010",
            "Зазначається код ознаки джерела податкового номера",
            "Довідково (не є реквізитами бланка):",
            "Три тисячі сто тридцять три гривні 75 копійок",
            "Зареєстровано в ЄРПН 20.03.2026, реєстраційний номер 9000000001",
            "Сторінка 1 з 1",
        ],
    );
    assert!(!form.text.contains("НЕ ПРОВЕДЕНО"));
    assert_eq!(count(&form.text, "Продавець (постачальник)"), 0);
    let again = render_document(&f.t, id, None);
    assert_eq!(
        form.pdf, again.pdf,
        "the same document gives the same bytes"
    );
}

#[test]
fn non_payer_buyer_is_printed_with_the_conditional_ipn() {
    let mut f = fx();
    let fop = f.t.catalog(
        "counterparty",
        "ФОП Коваль І. П.",
        json!({"kind": "FOP", "fullName": "Фізична особа — підприємець Коваль Ігор Петрович",
               "edrpou": "3111111111", "vatPayer": false}),
    );
    // 3 kg × 100.00 = 300.00, VAT 60.00
    let id = f.invoice_to(
        fop,
        None,
        json!({"reasonType": "02"}),
        json!([{"item": f.coffee, "qty": "3", "price": "100"}]),
        true,
    );
    let form = render_document(&f.t, id, None);
    let d = form.data();
    assert_eq!(v(d, "HORIG1"), "Х");
    assert_eq!(v(d, "HTYPR"), "02");
    assert_eq!(v(d, "HNAMEBUY"), "Неплатник");
    assert_eq!(v(d, "HKBUY"), "100000000000");
    assert_eq!(v(d, "HTINBUY"), "");
    assert_eq!(v(d, "HKB"), "");
    assert_eq!(
        reference(d, "Покупець за даними обліку"),
        "Фізична особа — підприємець Коваль Ігор Петрович, РНОКПП 3111111111"
    );
    assert_text(
        &form.text,
        &[
            "Неплатник",
            "100000000000",
            "Триста шістдесят гривень 00 копійок",
            "Фізична особа — підприємець Коваль Ігор Петрович, РНОКПП 3111111111",
        ],
    );
    assert_print_is_the_file(&mut f, id, "J1201016");
}

#[test]
fn export_and_exempt_supplies_fill_their_cells() {
    let mut f = fx();
    let nonresident = f.t.catalog(
        "counterparty",
        "Kaffee Handel GmbH",
        json!({"kind": "NONRESIDENT", "fullName": "Kaffee Handel GmbH (Німеччина)", "vatPayer": false}),
    );
    let contract = f.t.catalog(
        "contract",
        "Контракт № KH-7",
        json!({"org": f.org, "counterparty": nonresident, "kind": "SALE", "number": "KH-7",
               "date": "2026-01-20", "vatMode": "EXPORT"}),
    );
    // Export at 0%: 100 kg × 350.00 = 35 000.00, no VAT → code 901, Розділ А row IX; the contract
    // and the customs declaration in the table «Інформація про операцію з вивезення».
    let id = f.invoice_to(
        nonresident,
        Some(contract),
        json!({"reasonType": "07", "customsDeclarationNumber": "26UA100026000123A1",
               "customsDeclarationDate": "2026-03-10"}),
        json!([{"item": f.coffee, "qty": "100", "price": "350", "vatRate": "0_export"}]),
        true,
    );
    let form = render_document(&f.t, id, None);
    let d = form.data();
    assert_eq!(v(d, "HNAMEBUY"), "Kaffee Handel GmbH (Німеччина)");
    assert_eq!(v(d, "HKBUY"), "300000000000");
    assert_eq!(v(d, "R001G1D"), "20012026");
    assert_eq!(v(d, "R001G2S"), "KH-7");
    assert_eq!(v(d, "R002G1D"), "10032026");
    assert_eq!(v(d, "R002G2S"), "26UA100026000123A1");
    // графа 8 — 901; no VAT at 0%: графа 11 is blank
    assert_eq!(d["rows"][0][10], "901");
    assert_eq!(d["rows"][0][13], "");
    assert_eq!(d["sectionA"][8]["no"], "IX");
    let a = section_a(d);
    // II: VAT 0.00, and a zero amount is left out of the file and left blank on the form.
    assert_eq!(
        (a[0].as_str(), a[1].as_str(), a[8].as_str()),
        ("35 000,00", "", "35 000,00")
    );
    assert_eq!(v(d, "R03G10S"), "");
    assert_text(
        &form.text,
        &["20012026", "KH-7", "26UA100026000123A1", "07"],
    );
    assert_print_is_the_file(&mut f, id, "J1201016");

    // Exempt supply on the customs territory: 4 × 250.00 = 1 000.00 → code 903, row XI and «Без
    // ПДВ» in «Складена на операції, звільнені від оподаткування» (п. 17 Порядку).
    let id = f.invoice(false);
    let mut doc = f.t.ok("doc.get", json!({"id": id}));
    doc["tables"]["goods"] = json!([{"item": f.bandage, "qty": "4", "price": "250",
                                      "vatRate": "EXEMPT", "benefitCode": "14060512"}]);
    let id = id_of(&f.t.save_doc(doc, true));
    let form = render_document(&f.t, id, None);
    let d = form.data();
    assert_eq!(v(d, "R03G10S"), "Без ПДВ");
    assert_eq!(d["rows"][0][10], "903");
    assert_eq!(d["rows"][0][11], "14060512");
    assert_eq!(d["sectionA"][10]["no"], "XI");
    assert_eq!(section_a(d)[10], "1 000,00");
    assert_eq!(
        reference(d, "Загальна сума коштів з ПДВ"),
        "Одна тисяча гривень 00 копійок, у т. ч. ПДВ: нуль гривень 00 копійок"
    );
    assert_text(
        &form.text,
        &[
            "Усього обсяги операцій, звільнених від оподаткування (код ставки 903)",
            "Без ПДВ",
        ],
    );
    assert_print_is_the_file(&mut f, id, "J1201016");
}

/// Cells filled from the catalogs: графа 3.2.1 «імпорт» (item `imported`), графа 9 «код пільги»
/// (row `benefitCode`, exempt supplies only) and «номер філії» of the seller and of the buyer
/// (`branchCode`, footnote 2). The branch number goes in the party, not after the sequential
/// number, where the form has the code 5, 6, 7 of footnote 1.
#[test]
fn imported_goods_benefit_code_and_branch_numbers_are_printed() {
    let mut f = fx();
    let mut org =
        f.t.ok("catalog.get", json!({"type": "organization", "id": f.org}));
    org["data"]["branchCode"] = json!("12");
    f.t.ok("catalog.save", json!({"type": "organization", "item": org}));
    let mut buyer = f.t.ok(
        "catalog.get",
        json!({"type": "counterparty", "id": f.buyer}),
    );
    buyer["data"]["branchCode"] = json!("3");
    f.t.ok(
        "catalog.save",
        json!({"type": "counterparty", "item": buyer}),
    );
    let mut coffee =
        f.t.ok("catalog.get", json!({"type": "item", "id": f.coffee}));
    coffee["data"]["imported"] = json!(true);
    f.t.ok("catalog.save", json!({"type": "item", "item": coffee}));

    // A benefit code is refused for a taxed row and must be digits.
    let wrong = f.t.doc_json(
        "vat.tax_invoice",
        f.org,
        "2026-03-10",
        json!({"counterparty": f.buyer, "contract": f.contract, "firstEvent": "SHIPMENT"}),
        json!({"goods": [{"item": f.coffee, "qty": "1", "price": "400", "benefitCode": "14060512"}]}),
    );
    let e = f.t.err("doc.save", json!({"doc": wrong, "post": true}));
    assert_eq!(
        e.data["messages"][0]["field"], "goods[0].benefitCode",
        "{e:?}"
    );
    let mut letters = wrong.clone();
    letters["tables"]["goods"][0]["vatRate"] = json!("EXEMPT");
    letters["tables"]["goods"][0]["benefitCode"] = json!("П-1");
    let e = f.t.err("doc.save", json!({"doc": letters, "post": true}));
    assert!(
        e.message.contains("код пільги має містити лише цифри"),
        "{e:?}"
    );

    // Coffee (imported, 20%) 2.5 × 400.00 = 1 000.00, VAT 200.00.
    let id = f.invoice_to(
        f.buyer,
        Some(f.contract),
        json!({}),
        json!([{"item": f.coffee, "qty": "2.5", "price": "400"}]),
        true,
    );
    let form = render_document(&f.t, id, None);
    let d = form.data();
    assert_eq!(v(d, "HNUM2"), "12");
    assert_eq!(v(d, "HFBUY"), "3");
    assert_eq!(v(d, "HNUM1"), "");
    // графа 3.2.1 (cell 3), 3.2.2 (cell 4) and графа 9 (cell 11)
    assert_eq!(d["rows"][0][3], "Х");
    assert_eq!(d["rows"][0][4], "");
    assert_eq!(d["rows"][0][11], "");
    assert_print_is_the_file(&mut f, id, "J1201016");
    // Bandages exempt with the benefit code 14060512: 4 × 250.00 = 1 000.00 — a separate tax
    // invoice (п. 17 Порядку № 1307) marked «Без ПДВ».
    let id = f.invoice_to(
        f.buyer,
        Some(f.contract),
        json!({}),
        json!([{"item": f.bandage, "qty": "4", "price": "250", "vatRate": "EXEMPT",
                "benefitCode": "14060512"}]),
        true,
    );
    let form = render_document(&f.t, id, None);
    let d = form.data();
    assert_eq!(d["rows"][0][3], "");
    assert_eq!(d["rows"][0][10], "903");
    assert_eq!(d["rows"][0][11], "14060512");
    assert_eq!(d["rows"][0][12], "1 000,00");
    assert_eq!(v(d, "R03G10S"), "Без ПДВ");
    assert_text(&form.text, &["14060512", "Без ПДВ"]);
}

#[test]
fn long_tax_invoice_spans_pages_and_repeats_the_table_header() {
    let mut f = fx();
    // 65 rows: 1 kg × (10 + i).00, i = 0..64
    let rows: Vec<Value> = (0..65)
        .map(|i| json!({"item": f.coffee, "qty": "1", "price": format!("{}", 10 + i)}))
        .collect();
    let id = f.invoice_to(f.buyer, Some(f.contract), json!({}), json!(rows), true);
    let form = render_document(&f.t, id, None);
    assert!(form.pages >= 2, "65 rows take {} page(s)", form.pages);
    for (i, page) in form.page_texts.iter().enumerate() {
        assert_text(page, &[&format!("Сторінка {} з {}", i + 1, form.pages)]);
        // Every page with rows of «Розділ Б» repeats its header, with the column-number row.
        if page.contains("Кава смажена в зернах") {
            assert_eq!(
                count(page, "Опис (номенклатура) товарів/послуг продавця"),
                1,
                "table header on page {}",
                i + 1
            );
        }
    }
    // Σ (10 + i), i = 0..64 = 65 × 10 + 64 × 65 / 2 = 650 + 2 080 = 2 730.00; VAT 546.00;
    // total 3 276.00
    assert_text(
        &form.text,
        &[
            "2 730,00",
            "546,00",
            "3 276,00",
            "Три тисячі двісті сімдесят шість гривень 00 копійок",
        ],
    );
    // The statement and the signatory stay together on the last page.
    let last = form.page_texts.last().unwrap();
    assert_text(
        last,
        &[
            "відповідають сумі податкових зобов'язань продавця",
            "Посадова (уповноважена) особа / фізична особа",
        ],
    );
    assert_print_is_the_file(&mut f, id, "J1201016");
}

#[test]
fn draft_and_deleted_tax_invoices_carry_a_watermark() {
    let mut f = fx();
    let id = f.invoice(false);
    let draft = render_document(&f.t, id, None);
    assert_eq!(draft.data()["frame"]["watermark"], "НЕ ПРОВЕДЕНО");
    assert_text(&draft.text, &["НЕ ПРОВЕДЕНО"]);
    f.t.ok("doc.markDeleted", json!({"id": id, "mark": true}));
    let deleted = render_document(&f.t, id, None);
    assert_text(&deleted.text, &["ПОЗНАЧЕНО НА ВИЛУЧЕННЯ"]);
    assert!(!deleted.text.contains("НЕ ПРОВЕДЕНО"));
}

/// A tax invoice dated before 01.10.2024 (the edition of наказ № 400): the program keeps only the
/// current form and says so in the reference lines.
#[test]
fn a_tax_invoice_before_the_edition_of_order_400_says_which_blank_is_printed() {
    let mut f = fx();
    let doc = f.t.doc_json(
        "vat.tax_invoice",
        f.org,
        "2024-09-16",
        json!({"counterparty": f.buyer, "contract": f.contract, "firstEvent": "SHIPMENT"}),
        json!({"goods": [{"item": f.coffee, "qty": "1", "price": "400"}]}),
    );
    let id = id_of(&f.t.save_doc(doc, false));
    let d = document_source(&f.t, id, None).data;
    assert_eq!(d["grif"][4], "від 09 серпня 2024 року № 400)");
    assert_eq!(
        reference(&d, "Редакція бланка"),
        "документ датовано до 01.10.2024: програма друкує його за бланком у редакції наказу Мінфіну від 09.08.2024 № 400, попередньої редакції бланка в програмі немає"
    );
}

#[test]
fn twenty_rows_render_fast() {
    let mut f = fx();
    let rows: Vec<Value> = (0..20)
        .map(|i| json!({"item": f.coffee, "qty": "2", "price": format!("{}", 50 + i)}))
        .collect();
    let id = f.invoice_to(f.buyer, Some(f.contract), json!({}), json!(rows), true);
    // Fonts and lib.typ are parsed by the first render.
    render_document(&f.t, id, None);
    let best = (0..3)
        .map(|_| {
            let start = Instant::now();
            render_checked(document_source(&f.t, id, None));
            start.elapsed()
        })
        .min()
        .unwrap();
    assert!(
        best < Duration::from_millis(300),
        "a 20-row tax invoice took {best:?}"
    );
}

// ---- vat_adjustment -------------------------------------------------------------------------

#[test]
fn decreasing_adjustment_is_the_blank_of_annex_2_and_the_buyer_registers_it() {
    let mut f = fx();
    let invoice = f.invoice(true);
    f.fund_sea("2026-03-15", "508.75");
    f.register(invoice, "2026-03-18");
    // Return of 1 kg of coffee: 1 × 400.00 = 400.00, VAT 80.00.
    let id = f.adjustment(
        invoice,
        "DECREASE",
        "RETURN",
        json!([{"item": f.coffee, "qty": "1", "price": "400"}]),
        true,
    );
    let src = document_source(&f.t, id, None);
    assert_eq!(
        src.file_name,
        "Розрахунок коригування РК-000001 від 20.03.2026.pdf"
    );
    let d = &src.data;
    assert_eq!(d["frame"]["landscape"], true);
    assert_eq!(d["grif"], json!(["Додаток 2", "до податкової накладної"]));
    assert_eq!(v(d, "HFILL"), "20032026");
    assert_eq!(v(d, "HNUM"), "1");
    assert_eq!(v(d, "HPODFILL"), "10032026");
    assert_eq!(v(d, "HPODNUM"), "1");
    // A decrease of a VAT-payer buyer is registered by the buyer (п. 192.1 абз. 5 ПКУ).
    assert_eq!(v(d, "HERPN0"), "");
    assert_eq!(v(d, "HERPN"), "Х");
    assert_eq!(v(d, "HKSEL"), "345543226548");
    assert_eq!(v(d, "HKBUY"), "411111126591");
    // п. 23 Порядку № 1307: row 1 of the invoice (2.5 кг × 400.00 = 1 000.00, VAT 200.00) with
    // «−» and the new row 4 (the invoice has 3 rows): 2.5 − 1 = 1.5 кг × 400.00 = 600.00, VAT
    // 120.00; one group, code 103; графи 1.1, 1.2, 2.1, 2.2, 3, 4.1, 4.2.1, 4.2.2, 4.3, 5–14
    assert_eq!(
        d["numbers"],
        json!([
            "1.1", "1.2", "2.1", "2.2", "3", "4.1", "4.2.1", "4.2.2", "4.3", "5", "6", "7", "8",
            "9", "10", "11", "12", "13", "14"
        ])
    );
    assert_eq!(
        d["rows"],
        json!([
            [
                "1",
                "1",
                "103",
                "1",
                "Кава смажена в зернах",
                "0901210000",
                "",
                "",
                "",
                "кг",
                "0301",
                "-2,5",
                "400,00",
                "",
                "",
                "20",
                "",
                "-1 000,00",
                "-200,00"
            ],
            [
                "2",
                "4",
                "103",
                "1",
                "Кава смажена в зернах",
                "0901210000",
                "",
                "",
                "",
                "кг",
                "0301",
                "1,5",
                "400,00",
                "",
                "",
                "20",
                "",
                "600,00",
                "120,00"
            ],
        ])
    );
    // I VAT −80.00 (all at 20%: II), V base 20% −400.00
    assert_eq!(
        section_a(d),
        vec!["-80,00", "-80,00", "", "", "-400,00", "", "", "", "", ""]
    );
    assert_eq!(
        reference(d, "Загальна сума коригування з ПДВ"),
        "Мінус чотириста вісімдесят гривень 00 копійок, у т. ч. ПДВ: мінус вісімдесят гривень 00 копійок"
    );
    assert_eq!(
        reference(d, "Вид коригування"),
        "Зменшення податкових зобов'язань"
    );
    assert_eq!(reference(d, "Причина коригування"), "Повернення товарів");
    assert_eq!(
        reference(d, "Стан податкової накладної в ЄРПН"),
        "Зареєстровано в ЄРПН 18.03.2026, реєстраційний номер 9000000001"
    );
    assert_eq!(
        reference(d, "Стан розрахунку коригування в ЄРПН"),
        "Не подано на реєстрацію в ЄРПН"
    );
    assert_print_is_the_file(&mut f, id, "J1201216");

    // submitted: waits for the buyer; registered by the buyer on 25.03.2026
    f.t.ok("vat.erpn.submit", json!({"id": id, "date": "2026-03-21"}));
    assert_eq!(
        reference(
            &document_source(&f.t, id, None).data,
            "Стан розрахунку коригування в ЄРПН"
        ),
        "Надіслано покупцю для реєстрації в ЄРПН 21.03.2026"
    );
    f.t.ok(
        "vat.erpn.registerByBuyer",
        json!({"id": id, "date": "2026-03-25"}),
    );
    let form = render_document(&f.t, id, None);
    let erpn = reference(form.data(), "Стан розрахунку коригування в ЄРПН");
    assert!(
        erpn.starts_with("Зареєстровано в ЄРПН 25.03.2026"),
        "{erpn}"
    );
    assert_text(
        &form.text,
        &[
            "Додаток 2",
            "до податкової накладної",
            "Підлягає реєстрації в ЄРПН отримувачем (покупцем)",
            "До зведеної податкової накладної",
            "Розрахунок коригування кількісних і вартісних показників",
            "20032026",
            "10032026",
            "Постачальник (продавець)",
            "34554322",
            "Отримувач (покупець)",
            "Розділ А",
            "Сума коригування податкового зобов'язання та податкового кредиту (-) (+), у тому числі:",
            "-400,00",
            "Розділ Б",
            "Коригування кількості",
            "Коригування вартості",
            "103",
            "-80,00",
            "Інформаційні дані щодо складеної та зареєстрованої в Єдиному реєстрі податкових накладних податкової накладної",
            "(реєстраційний номер розрахунку коригування)",
            "Мінус чотириста вісімдесят гривень 00 копійок",
            &erpn,
            "Посадова (уповноважена) особа / фізична особа",
            "Олег БОНДАРЕНКО",
            "Сторінка 1 з",
        ],
    );
    assert_eq!(
        form.pdf,
        render_document(&f.t, id, Some("vat.adjustment")).pdf,
        "deterministic"
    );
}

#[test]
fn increasing_price_adjustment_fills_the_price_graphs() {
    let mut f = fx();
    let invoice = f.invoice(true);
    // The price of the consultation rises by 100.00: 1 × 100.00, VAT 20.00 — п. 23: row 2 of the
    // invoice (1 × 1 500.00 = 1 500.00 / 300.00) with «−» and the new row 4 (1 × 1 600.00 =
    // 1 600.00 / 320.00); a new service is a new row 5 of its own group.
    let extra = f.t.catalog(
        "item",
        "Налаштування програмного забезпечення",
        json!({"kind": "SERVICE", "unit": f.t.unit("service"), "vatRate": "20", "uktzed": "62.09"}),
    );
    let id = f.adjustment(
        invoice,
        "INCREASE",
        "PRICE",
        json!([
            {"item": f.consulting, "qty": "1", "price": "100"},
            {"item": extra, "qty": "2", "price": "50"},
        ]),
        true,
    );
    let d = document_source(&f.t, id, None).data;
    assert_eq!(v(&d, "HERPN0"), "Х");
    assert_eq!(v(&d, "HERPN"), "");
    // Code 101: графа 9 holds the price (±), графа 10 the quantity.
    assert_eq!(
        d["rows"],
        json!([
            [
                "1",
                "2",
                "101",
                "1",
                "Консультаційні послуги з питань інформатизації",
                "",
                "",
                "",
                "62.02",
                "послуга",
                "",
                "",
                "",
                "-1 500,00",
                "1",
                "20",
                "",
                "-1 500,00",
                "-300,00"
            ],
            [
                "2",
                "4",
                "101",
                "1",
                "Консультаційні послуги з питань інформатизації",
                "",
                "",
                "",
                "62.02",
                "послуга",
                "",
                "",
                "",
                "1 600,00",
                "1",
                "20",
                "",
                "1 600,00",
                "320,00"
            ],
            [
                "3",
                "5",
                "101",
                "2",
                "Налаштування програмного забезпечення",
                "",
                "",
                "",
                "62.09",
                "послуга",
                "",
                "",
                "",
                "50,00",
                "2",
                "20",
                "",
                "100,00",
                "20,00"
            ],
        ])
    );
    // VAT 20 + 20 = 40.00; base 200.00; total 240.00
    let a = section_a(&d);
    assert_eq!((a[0].as_str(), a[4].as_str()), ("40,00", "200,00"));
    assert_eq!(
        reference(&d, "Загальна сума коригування з ПДВ"),
        "Двісті сорок гривень 00 копійок, у т. ч. ПДВ: сорок гривень 00 копійок"
    );
    assert_print_is_the_file(&mut f, id, "J1201216");
}

#[test]
fn long_adjustment_spans_pages_and_draft_has_a_watermark() {
    let mut f = fx();
    // An invoice of 62 rows, 1 kg × 100.00 each: 6 200.00 + VAT 1 240.00.
    let rows: Vec<Value> = (0..62)
        .map(|_| json!({"item": f.coffee, "qty": "1", "price": "100"}))
        .collect();
    let invoice = f.invoice_to(
        f.buyer,
        Some(f.contract),
        json!({}),
        json!(rows.clone()),
        true,
    );
    let id = f.adjustment(invoice, "DECREASE", "RETURN", json!(rows), false);
    let form = render_document(&f.t, id, None);
    assert!(form.pages >= 2, "62 rows take {} page(s)", form.pages);
    for (i, page) in form.page_texts.iter().enumerate() {
        // Every page with rows of «Розділ Б» repeats its header.
        if page.contains("Кава смажена в зернах") {
            assert_eq!(
                count(page, "Коригування кількості"),
                1,
                "header on page {}",
                i + 1
            );
        }
        assert_text(page, &[&format!("Сторінка {} з {}", i + 1, form.pages)]);
    }
    assert_eq!(form.data()["frame"]["watermark"], "НЕ ПРОВЕДЕНО");
    assert_text(
        &form.text,
        &[
            "НЕ ПРОВЕДЕНО",
            // VAT −1 240.00, base −6 200.00; −(6 200.00 + 1 240.00) = −7 440.00 in words
            "-1 240,00",
            "-6 200,00",
            "Мінус сім тисяч чотириста сорок гривень 00 копійок",
        ],
    );
    // The statement and the signatory stay together on one page.
    let signed = form
        .page_texts
        .iter()
        .find(|p| p.contains("Посадова (уповноважена) особа"))
        .expect("the signatory");
    assert_text(
        signed,
        &["які скориговані у зв'язку зі зміною кількісних чи вартісних показників"],
    );
}

#[test]
fn generated_return_adjustment_shows_the_quantity_and_the_price() {
    let mut f = fx();
    // A sale of 25 kg of coffee at 480.00 with VAT: 12 000.00, VAT 2 000.00, base 10 000.00; a
    // return of 10 kg: 4 800.00, VAT 800.00, base 4 000.00 = 10 × 400.00.
    let h = json!({"counterparty": f.buyer, "contract": f.contract});
    f.t.post_doc(
        "test_sale",
        f.org,
        "2026-03-10",
        h.clone(),
        json!({"goods": [{"item": f.coffee, "qty": "25", "price": "480"}]}),
    );
    f.t.post_doc(
        "test_return",
        f.org,
        "2026-03-20",
        h,
        json!({"goods": [{"item": f.coffee, "qty": "10", "price": "480"}]}),
    );
    let out = f.t.ok(
        "vat.taxInvoice.generate",
        json!({"org": f.org, "period": "2026-03", "post": true}),
    );
    let created = out["created"].as_array().unwrap();
    let rk = created
        .iter()
        .find(|d| d["type"] == "vat.tax_adjustment")
        .expect("РК for the return");
    // The РК keeps the quantity of the return; the price 4 000.00 / 10 = 400.00.
    let row = &rk["tables"]["goods"][0];
    assert_eq!(row["qty"], "10.000", "{row}");
    assert_eq!(row["price"], "400.0000", "{row}");
    assert_eq!(row["amount"], "4000.00", "{row}");
    assert_eq!(row["vat"], "800.00", "{row}");
    let id = id_of(rk);
    let d = document_source(&f.t, id, None).data;
    // п. 23: row 1 of the invoice (25 × 400.00 = 10 000.00 / 2 000.00) with «−» and the new row 2
    // (25 − 10 = 15 × 400.00 = 6 000.00 / 1 200.00), code 103, графи 7–8
    assert_eq!(
        d["rows"],
        json!([
            [
                "1",
                "1",
                "103",
                "1",
                "Кава смажена в зернах",
                "0901210000",
                "",
                "",
                "",
                "кг",
                "0301",
                "-25",
                "400,00",
                "",
                "",
                "20",
                "",
                "-10 000,00",
                "-2 000,00"
            ],
            [
                "2",
                "2",
                "103",
                "1",
                "Кава смажена в зернах",
                "0901210000",
                "",
                "",
                "",
                "кг",
                "0301",
                "15",
                "400,00",
                "",
                "",
                "20",
                "",
                "6 000,00",
                "1 200,00"
            ],
        ])
    );
    let form = render_document(&f.t, id, None);
    assert_text(
        &form.text,
        &[
            "-25",
            "400,00",
            "-10 000,00",
            "6 000,00",
            "-4 000,00",
            "-800,00",
        ],
    );
    assert_print_is_the_file(&mut f, id, "J1201216");

    // The control report printed by the generic form: the names keep only their own quotes.
    let report = render_report(
        &f.t,
        "vat.control",
        json!({"org": f.org, "from": "2026-03-01", "to": "2026-03-31"}),
        None,
    );
    assert_text(
        &report.text,
        &["ТОВ «Альфа-Маркет», договір поставки № П-1"],
    );
    assert_eq!(count(&report.text, "««"), 0);
    assert_eq!(count(&report.text, "»»"), 0);
}

#[test]
fn return_adjustment_with_an_amount_only_takes_the_invoice_price() {
    let mut f = fx();
    let invoice = f.invoice(true);
    // A return entered by amount: 1 000.00 of coffee at 400.00 (row 1 of the invoice) is 2.5 kg.
    let id = f.adjustment(
        invoice,
        "DECREASE",
        "RETURN",
        json!([{"item": f.coffee, "amount": "1000", "vat": "200"}]),
        true,
    );
    let row = &document_source(&f.t, id, None).data["rows"][0];
    let cells: Vec<&str> = row
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap())
        .collect();
    // графи 1.2, 7, 8, 13, 14
    assert_eq!(
        (cells[1], cells[11], cells[12], cells[17], cells[18]),
        ("1", "-2,5", "400,00", "-1 000,00", "-200,00")
    );
    // A price adjustment keeps графи 7–8 empty.
    let id = f.adjustment(
        invoice,
        "DECREASE",
        "PRICE",
        json!([{"item": f.coffee, "amount": "1000", "vat": "200"}]),
        false,
    );
    let row = &document_source(&f.t, id, None).data["rows"][0];
    assert_eq!((&row[11], &row[12]), (&json!(""), &json!("")));
}

#[test]
fn composer_rnokpp_comes_from_the_employee_card() {
    let mut f = fx();
    // The chief accountant draws up the documents (policy option vat.invoiceComposer).
    let mut policy = AccountingPolicy::default();
    policy.merge_json("vat", json!({"invoiceComposer": "ACCOUNTANT"}));
    f.t.set_policy(f.org, "2026-01-01", &policy);
    f.t.catalog(
        "employee",
        "Шевченко Марія Петрівна",
        json!({"org": f.org, "rnokpp": "3010000002"}),
    );
    // A namesake in another organization does not count.
    let other =
        f.t.catalog("organization", "ТОВ «Інша»", json!({"edrpou": "34554333"}));
    f.t.catalog(
        "employee",
        "Шевченко Марія Петрівна",
        json!({"org": other, "rnokpp": "3010000099"}),
    );
    let invoice = f.invoice(true);
    let form = render_document(&f.t, invoice, None);
    let d = form.data();
    assert_eq!(v(d, "HBOS"), "Марія ШЕВЧЕНКО");
    assert_eq!(v(d, "HKBOS"), "3010000002");
    assert_eq!(
        reference(d, "Особа, яка склала податкову накладну"),
        "Головний бухгалтер"
    );
    assert_text(&form.text, &["Марія ШЕВЧЕНКО", "3010000002"]);
    assert_eq!(count(&form.text, "3010000099"), 0);
    let id = f.adjustment(
        invoice,
        "DECREASE",
        "RETURN",
        json!([{"item": f.coffee, "qty": "1", "price": "400"}]),
        false,
    );
    let form = render_document(&f.t, id, None);
    assert_eq!(v(form.data(), "HKBOS"), "3010000002");
    assert_text(
        &form.text,
        &[
            "Особа, яка склала розрахунок коригування: Головний бухгалтер",
            "3010000002",
        ],
    );
}

/// The signatory of a draft is printed even when the file cannot be made yet: the chief
/// accountant chosen by the policy without a РНОКПП stops the file (HKBOS), not the print.
#[test]
fn the_print_does_not_stop_where_the_file_does() {
    let mut f = fx();
    let mut policy = AccountingPolicy::default();
    policy.merge_json("vat", json!({"invoiceComposer": "ACCOUNTANT"}));
    f.t.set_policy(f.org, "2026-01-01", &policy);
    let id = f.invoice(true);
    let d = document_source(&f.t, id, None).data;
    assert_eq!(v(&d, "HBOS"), "Марія ШЕВЧЕНКО");
    assert_eq!(v(&d, "HKBOS"), "");
    let e = f.t.err(
        "regforms.preview",
        json!({"org": f.org, "form": "J1201016", "period": "2026-03", "document": id}),
    );
    assert!(e.message.contains("РНОКПП головного бухгалтера"), "{e:?}");
}

// ---- menu of forms ---------------------------------------------------------------------------

#[test]
fn the_forms_are_the_defaults_of_their_documents() {
    let mut f = fx();
    let types = f.t.ok("meta.documentTypes", json!({}));
    let forms_of = |code: &str| {
        types
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["code"] == code)
            .unwrap()["printForms"]
            .clone()
    };
    assert_eq!(
        forms_of("vat.tax_invoice"),
        json!([
            {"code": "vat.tax_invoice", "label": "Податкова накладна", "default": true},
            {"code": "generic_document", "label": "Документ (загальна форма)", "default": false},
        ])
    );
    assert_eq!(
        forms_of("vat.tax_adjustment"),
        json!([
            {"code": "vat.adjustment", "label": "Розрахунок коригування", "default": true},
            {"code": "generic_document", "label": "Документ (загальна форма)", "default": false},
        ])
    );
    let id = f.invoice(true);
    let printed = f.t.ok("print.document", json!({"id": id}));
    assert_eq!(
        printed["fileName"],
        "Податкова накладна ПН-000001 від 10.03.2026.pdf"
    );
    assert_eq!(printed["contentType"], "application/pdf");
    assert_eq!(printed["pages"], 1);
    // The generic form still prints the same document.
    let generic = render_document(&f.t, id, Some("generic_document"));
    assert!(generic.pdf.starts_with(b"%PDF"));
}

#[test]
fn own_use_and_nonresident_services_print_the_parties_of_the_type() {
    let mut f = fx();
    // Type 13, consolidated: the payer is the buyer of its own invoice, with the conditional ІПН
    // 600000000000; «рядок "Податковий номер платника податку або серія (за наявності) та номер
    // паспорта" не заповнюється» (Порядок № 1307, п. 11: the buyer's tax number, HTINBUY / HKB,
    // stays blank)
    let doc = f.t.doc_json(
        "vat.tax_invoice",
        f.org,
        "2026-03-31",
        json!({"reasonType": "13", "consolidated": "1", "firstEvent": "OTHER"}),
        json!({"goods": [{"item": f.coffee, "qty": "2", "price": "300"}]}),
    );
    let own = id_of(&f.t.save_doc(doc, true));
    let d = document_source(&f.t, own, None).data;
    assert_eq!(v(&d, "R01G1"), "1");
    assert_eq!(v(&d, "HTYPR"), "13");
    assert_eq!(v(&d, "HNAMEBUY"), v(&d, "HNAMESEL"));
    // п. 11 Порядку № 1307: «рядок "Податковий номер платника податку …" не заповнюється», і
    // його код теж (п. 4) (не ЄДРПОУ продавця)
    assert_eq!(v(&d, "HTINBUY"), "");
    assert_eq!(v(&d, "HKB"), "");
    assert!(!v(&d, "HTINSEL").is_empty());
    assert_eq!(v(&d, "HKBUY"), "600000000000");
    assert_print_is_the_file(&mut f, own, "J1201016");
    // Type 14: the nonresident is the seller with the conditional ІПН 500000000000 (п. 12), the
    // payer is the buyer.
    let vendor = f.t.catalog(
        "counterparty",
        "Example Software Ltd",
        json!({"kind": "NONRESIDENT", "vatPayer": false, "fullName": "Example Software Ltd"}),
    );
    let ti = f.invoice_to(
        vendor,
        None,
        json!({"reasonType": "14"}),
        json!([{"item": f.consulting, "qty": "1", "price": "42000"}]),
        true,
    );
    let d = document_source(&f.t, ti, None).data;
    assert_eq!(v(&d, "HNAMESEL"), "Example Software Ltd");
    assert_eq!(v(&d, "HKSEL"), "500000000000");
    assert_eq!(v(&d, "HKBUY"), "345543226548");
    assert_print_is_the_file(&mut f, ti, "J1201016");
}
