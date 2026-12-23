//! Golden tests XML-1, XML-2, XML-3, XML-3a: the module's documents → the DPS files that `regforms`
//! builds, byte for byte equal to the samples of `engine/crates/regforms/xsd` (except the program
//! signature `SOFTWARE`), valid against the XSD, with DPS file names.

use crate::common;

use std::path::{Path, PathBuf};

use common::{World, id};
use engine::prelude::*;
use engine::testing::TestApp;
use pretty_assertions::assert_eq;

fn sample_path(folder: &str, file: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../engine/crates/regforms/xsd")
        .join(folder)
        .join(file)
}

fn sample(folder: &str, file: &str) -> (String, Vec<u8>) {
    let bytes = std::fs::read(sample_path(folder, file)).unwrap();
    (regforms::xml::decode(&bytes).unwrap().0, bytes)
}

/// The XML with the samples' signature instead of the program version.
fn as_sample(xml: &str) -> String {
    let start = xml.find("<SOFTWARE>").expect("SOFTWARE");
    let end = xml.find("</SOFTWARE>").expect("/SOFTWARE");
    format!(
        "{}<SOFTWARE>chekchek (sample){}",
        &xml[..start],
        &xml[end..]
    )
}

/// The organization of the samples: ТОВ «Приклад Трейд», ЄДРПОУ 12345678, ІПН 123456789012,
/// ДПІ 2650.
fn sample_org(t: &mut TestApp, org: Id) {
    let office = t.by_code("tax_office", "2650");
    let mut item = t.ok("catalog.get", json!({"type": "organization", "id": org}));
    item["name"] = json!("ТОВ «Приклад Трейд»");
    let data = item["data"].as_object_mut().unwrap();
    for (k, v) in [
        (
            "fullName",
            "ТОВАРИСТВО З ОБМЕЖЕНОЮ ВІДПОВІДАЛЬНІСТЮ \"ПРИКЛАД ТРЕЙД\"",
        ),
        ("edrpou", "12345678"),
        ("ipn", "123456789012"),
        ("address", "м. Київ, вул. Прикладна, буд. 1"),
        ("zip", "01001"),
        ("directorName", "Іван ПЕТРЕНКО"),
        ("directorRnokpp", "1234567890"),
        ("accountantName", "Олена ШЕВЧУК"),
        ("accountantRnokpp", "2345678901"),
    ] {
        data.insert(k.into(), json!(v));
    }
    data.insert("taxOffice".into(), json!(office));
    t.ok(
        "catalog.save",
        json!({"type": "organization", "item": item}),
    );
}

/// The buyer of the samples: ТОВ «Покупець Плюс», ЄДРПОУ 87654321, ІПН 987654321098.
fn sample_buyer(t: &mut TestApp, buyer: Id) {
    let mut item = t.ok("catalog.get", json!({"type": "counterparty", "id": buyer}));
    let data = item["data"].as_object_mut().unwrap();
    for (k, v) in [
        ("fullName", "ТОВ \"ПОКУПЕЦЬ ПЛЮС\""),
        ("edrpou", "87654321"),
        ("ipn", "987654321098"),
    ] {
        data.insert(k.into(), json!(v));
    }
    t.ok(
        "catalog.save",
        json!({"type": "counterparty", "item": item}),
    );
}

pub(crate) struct Paper {
    pub(crate) w: World,
    pub(crate) paper: Id,
    pub(crate) delivery: Id,
}

/// The world of XML-1 and XML-2: А4 paper (УКТЗЕД 4802569000, шт 2009) and the delivery service
/// (ДКПП 49.41.1, unit «послуга», which КСПОВО does not have).
pub(crate) fn paper_world(today: &str) -> Paper {
    let mut w = World::with_regforms(today);
    sample_org(&mut w.t, w.org);
    sample_buyer(&mut w.t, w.buyer);
    let pcs = w.t.unit("pcs");
    let paper = w.t.catalog(
        "item",
        "Папір офісний А4, 500 арк.",
        json!({"kind": "GOODS", "unit": pcs, "vatRate": "20", "uktzed": "4802569000"}),
    );
    let service_unit =
        w.t.catalog("unit", "послуга", json!({"fullName": "послуга"}));
    let delivery = w.t.catalog(
        "item",
        "Послуги з доставки товару",
        json!({"kind": "SERVICE", "unit": service_unit, "vatRate": "20", "dkpp": "49.41.1"}),
    );
    Paper { w, paper, delivery }
}

/// ПН № 15 від 15.10.2026: 10 шт паперу × 120,00 і доставка 500,00, ПДВ 20 %.
pub(crate) fn invoice_15(p: &mut Paper) -> Value {
    let doc = p.w.t.doc_json(
        "vat.tax_invoice",
        p.w.org,
        "2026-10-15",
        json!({"counterparty": p.w.buyer, "contract": p.w.sale, "firstEvent": "SHIPMENT",
               "serialNumber": 15}),
        json!({"goods": [
            {"item": p.paper, "qty": "10", "price": "120"},
            {"item": p.delivery, "qty": "1", "price": "500"}
        ]}),
    );
    p.w.t.save_doc(doc, true)
}

fn build(t: &mut TestApp, org: Id, form: &str, period: &str, doc: Option<&Value>) -> Value {
    let mut params = json!({"org": org, "form": form, "period": period});
    if let Some(d) = doc {
        params["document"] = d["id"].clone();
    }
    t.ok("regforms.preview", params)
}

#[test]
fn xml1_tax_invoice_is_the_sample() {
    let mut p = paper_world("2026-10-15");
    let ti = invoice_15(&mut p);
    // 10 × 120,00 = 1 200,00 + ПДВ 240,00; 500,00 + ПДВ 100,00 → 2 040,00
    assert_eq!(ti["totals"]["total"], "2040.00");
    let b = build(&mut p.w.t, p.w.org, "J1201016", "2026-10", Some(&ti));
    assert_eq!(b["ok"], true, "{:#}", b["issues"]);
    let f = &b["files"][0];
    assert_eq!(
        f["fileName"],
        "26500012345678J1201016100000001511020262650.xml"
    );
    let (text, bytes) = sample("J1201016", "sample.xml");
    let xml = as_sample(f["xml"].as_str().unwrap());
    assert_eq!(xml, text);
    assert_eq!(regforms::cp1251::encode(&xml), bytes);
}

#[test]
fn xml2_adjustment_on_return_is_the_sample() {
    let mut p = paper_world("2026-10-20");
    let ti = invoice_15(&mut p);
    // РК № 21 of 20.10.2026: a return of 2 шт of paper; −2 × 120,00 = −240,00, VAT −48,00. In
    // розділ Б, under п. 23 Порядку № 1307: row 1 of the ПН with the «−» sign (−10 × 120,00) and a
    // new row 3 (8 × 120,00).
    let doc = p.w.t.doc_json(
        "vat.tax_adjustment",
        p.w.org,
        "2026-10-20",
        json!({"taxInvoice": ti["id"], "kind": "DECREASE", "reason": "RETURN", "serialNumber": 21}),
        json!({"goods": [{"item": p.paper, "qty": "2", "price": "120"}]}),
    );
    let rk = p.w.t.save_doc(doc, true);
    assert_eq!(rk["totals"]["vat"], "48.00");
    assert_eq!(rk["tables"]["goods"][0]["invoiceLine"], 1);
    let b = build(&mut p.w.t, p.w.org, "J1201216", "2026-10", Some(&rk));
    assert_eq!(b["ok"], true, "{:#}", b["issues"]);
    let f = &b["files"][0];
    assert_eq!(
        f["fileName"],
        "26500012345678J1201216100000002111020262650.xml"
    );
    let (text, bytes) = sample("J1201216", "sample.xml");
    let xml = as_sample(f["xml"].as_str().unwrap());
    assert_eq!(xml, text);
    assert_eq!(regforms::cp1251::encode(&xml), bytes);
}

/// A supplier VAT payer with its ІПН and a purchase contract.
fn supplier(w: &mut World, name: &str, edrpou: &str, ipn: &str) -> (Id, Id) {
    let s = common::vat_payer(&mut w.t, name, edrpou, ipn);
    let c = w.t.contract(w.org, engine::typed::Ref::new(s), "PURCHASE");
    (s, c)
}

/// A purchase (first event of the tax credit) and the registered incoming tax invoice of it.
fn incoming(
    w: &mut World,
    (s, c): (Id, Id),
    supplier_date: &str,
    on: &str,
    number: &str,
    base: &str,
) -> Value {
    let base_amount: Amount = base.parse().unwrap();
    let gross = base_amount
        + mod_vat::model::rates::vat_on(
            &engine::testing::vat_rates_on(kernel::date!(2026, 1, 1)),
            base_amount,
            "20",
        );
    w.t.post_doc(
        "test_purchase",
        w.org,
        supplier_date,
        json!({"counterparty": s, "contract": c}),
        json!({"goods": [{"item": w.sugar, "qty": "1", "price": gross.to_string()}]}),
    );
    let doc = w.t.doc_json(
        "vat.incoming_tax_invoice",
        w.org,
        on,
        json!({"counterparty": s, "contract": c, "supplierNumber": number,
               "supplierDate": supplier_date, "registrationDate": on}),
        json!({"goods": [{"description": "Товари", "amount": base, "vatRate": "20", "uktzed": "1701"}]}),
    );
    w.t.save_doc(doc, true)
}

/// The data of October 2026 on 10.11.2026.
pub(crate) fn october_world(today: &str) -> World {
    let mut w = World::with_regforms(today);
    sample_org(&mut w.t, w.org);
    sample_buyer(&mut w.t, w.buyer);
    // вересень: вхідна ПН з ПДВ 1 500,00 без ПЗ → р. 19 = р. 21 = 1 500
    let third = supplier(&mut w, "ТОВ «Третій»", "33333333", "333333333333");
    incoming(&mut w, third, "2026-09-10", "2026-09-10", "3", "7500");
    // ліміт СЕА для реєстрації ПН жовтня
    w.fund_sea("2026-10-01", "30000");
    // The October ПН at 20 %: 100 123,45 / 20 024,69, registered. A ПН keyed in by hand makes no
    // entries; the ПЗ of the shipment is Дт 702 Кт 641: 100 123,45 × 20 % = 20 024,69
    w.shipment_vat("2026-10-05", "20024.69");
    let doc = w.t.doc_json(
        "vat.tax_invoice",
        w.org,
        "2026-10-05",
        json!({"counterparty": w.buyer, "contract": w.sale, "firstEvent": "SHIPMENT"}),
        json!({"goods": [{"item": w.sugar, "amount": "100123.45", "vatRate": "20"}]}),
    );
    let ti = w.t.save_doc(doc, true);
    assert_eq!(ti["totals"]["vat"], "20024.69");
    assert_eq!(w.submit(&ti, "2026-10-06")["status"], "REGISTERED");
    // РК постачальника (наш) на повернення −240,00 / −48,00, зареєстрований покупцем у жовтні
    let doc = w.t.doc_json(
        "vat.tax_adjustment",
        w.org,
        "2026-10-20",
        json!({"taxInvoice": ti["id"], "kind": "DECREASE", "reason": "RETURN"}),
        json!({"goods": [{"item": w.sugar, "qty": "2", "price": "120"}]}),
    );
    let rk = w.t.save_doc(doc, true);
    assert_eq!(w.submit(&rk, "2026-10-21")["status"], "AWAITING_BUYER");
    w.t.ok(
        "vat.erpn.registerByBuyer",
        json!({"id": rk["id"], "date": "2026-10-23"}),
    );
    // вхідні ПН жовтня: 111111111111 (ПН за 10.2026) і 222222222222 (ПН за 09.2026)
    let first = supplier(&mut w, "ТОВ «Перший»", "11111111", "111111111111");
    incoming(&mut w, first, "2026-10-12", "2026-10-12", "11", "45000.30");
    let second = supplier(&mut w, "ТОВ «Другий»", "22222222", "222222222222");
    incoming(&mut w, second, "2026-09-25", "2026-10-14", "22", "15000.10");
    // імпорт за МД: база 10 000,00, ПДВ 2 000,00
    w.t.post_doc(
        "test_customs",
        w.org,
        "2026-10-16",
        json!({"rate": "20", "base": "10000", "vat": "2000"}),
        json!({}),
    );
    w
}

#[test]
fn xml3_vat_return_of_october_is_the_sample() {
    let mut w = october_world("2026-11-10");
    let d = w.t.ok(
        "vat.declaration.get",
        json!({"org": w.org, "period": "2026-10"}),
    );
    // Line 9 = 20 025 − 48 = 19 977; line 17 = 12 000 + 2 000 + 1 500 = 15 500; line 18 = 19 977 −
    // 15 500 = 4 477.
    assert_eq!(d["liabilities"], "19977.00");
    // `credit` is the ПК of the period without line 16 (the contract of earlier versions); line 17
    // = 15 500
    assert_eq!(d["credit"], "14000.00");
    assert_eq!(d["carriedIn"], "1500.00");
    assert_eq!(d["payable"], "4477.00");
    assert_eq!(d["annexes"], json!(["D1"]));
    assert_eq!(d["dps"]["ok"], true, "{:#}", d["dps"]["issues"]);
    let b = build(&mut w.t, w.org, "J0200126", "2026-10", None);
    assert_eq!(b["ok"], true, "{:#}", b["issues"]);
    let files = b["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(
        files[0]["fileName"],
        "26500012345678J0200126100000000111020262650.xml"
    );
    assert_eq!(
        files[1]["fileName"],
        "26500012345678J0200526100000000111020262650.xml"
    );
    let (text, bytes) = sample("J0200126", "sample.xml");
    let xml = as_sample(files[0]["xml"].as_str().unwrap());
    assert_eq!(xml, text);
    assert_eq!(regforms::cp1251::encode(&xml), bytes);
    let (text, bytes) = sample("J0200126", "sample-J0200526.xml");
    let xml = as_sample(files[1]["xml"].as_str().unwrap());
    assert_eq!(xml, text);
    assert_eq!(regforms::cp1251::encode(&xml), bytes);
}

#[test]
fn xml3a_negative_value_within_the_sea_amount() {
    // Line 9 = 5 000, line 17 = 8 000, the amount of п. 200¹.3 at the time of filing 1 200 → line
    // 19 = 3 000; 19.1: графа 3 = 1 200, Б = 1 800; line 20 = line 20.3 = 1 200; line 21 = 3 000.
    let mut w = World::with_regforms("2026-11-10");
    sample_org(&mut w.t, w.org);
    w.fund_sea("2026-10-01", "5000");
    // A ПН keyed in by hand makes no entries; the ПЗ of the shipment is Дт 702 Кт 641: 25 000,00 ×
    // 20 % = 5 000,00 (line 9)
    w.shipment_vat("2026-10-05", "5000");
    let doc = w.t.doc_json(
        "vat.tax_invoice",
        w.org,
        "2026-10-05",
        json!({"counterparty": w.buyer, "contract": w.sale, "firstEvent": "SHIPMENT"}),
        json!({"goods": [{"item": w.sugar, "amount": "25000", "vatRate": "20"}]}),
    );
    let ti = w.t.save_doc(doc, true);
    w.submit(&ti, "2026-10-06");
    let s = supplier(&mut w, "ТОВ «Перший»", "11111111", "111111111111");
    incoming(&mut w, s, "2026-10-12", "2026-10-12", "1", "40000");
    let d = w.t.ok(
        "vat.declaration.get",
        json!({"org": w.org, "period": "2026-10", "seaAmount": "1200"}),
    );
    let line = |code: &str| {
        d["lines"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["code"] == code)
            .unwrap()
            .clone()
    };
    assert_eq!(line("9")["vat"], "5000.00");
    assert_eq!(line("17")["vat"], "8000.00");
    assert_eq!(line("19")["vat"], "3000.00");
    assert_eq!(line("19.1")["base"], "1200.00");
    assert_eq!(line("19.1")["vat"], "1800.00");
    assert_eq!(line("20")["vat"], "1200.00");
    assert_eq!(line("20.3")["vat"], "1200.00");
    assert_eq!(line("21")["vat"], "3000.00");
    assert_eq!(line("18")["vat"], "0.00");
    assert_eq!(d["annexes"], json!(["D1", "D2"]));
    let b = w.t.ok(
        "regforms.preview",
        json!({"org": w.org, "form": "J0200126", "period": "2026-10", "params": {"seaAmount": "1200"}}),
    );
    assert_eq!(b["ok"], true, "{:#}", b["issues"]);
    let files = b["files"].as_array().unwrap();
    let forms: Vec<&str> = files.iter().map(|f| f["form"].as_str().unwrap()).collect();
    assert_eq!(forms, ["J0200126", "J0200526", "J0215226"]);
    let main = files[0]["xml"].as_str().unwrap();
    for part in [
        "<R190GB>3000</R190GB>",
        "<R191G3>1200</R191G3>",
        "<R191GB>1800</R191GB>",
        "<R200GB>1200</R200GB>",
        "<R203GB>1200</R203GB>",
        "<R210GB>3000</R210GB>",
        "<HD1>1</HD1>",
        "<HD2>1</HD2>",
    ] {
        assert!(main.contains(part), "{part}: {main}");
    }
    assert!(!main.contains("<R180GB>"), "{main}");
    // The next month carries 3 000 into line 16.1.
    let n = w.t.ok(
        "vat.declaration.get",
        json!({"org": w.org, "period": "2026-11"}),
    );
    assert_eq!(n["carriedIn"], "3000.00");
    let _ = id(&ti["id"]);
}

#[test]
fn export_of_the_package_goes_to_the_journal() {
    let mut w = october_world("2026-11-10");
    let e = w.t.ok(
        "regforms.export",
        json!({"org": w.org, "form": "J0200126", "period": "2026-10"}),
    );
    assert_eq!(
        e["fileName"],
        "26500012345678J0200126100000000111020262650.zip"
    );
    assert_eq!(e["submissions"].as_array().unwrap().len(), 2);
    // A second «звітний» return for the same period is rejected (п. 50.1 ПКУ).
    let err = w.t.err(
        "regforms.export",
        json!({"org": w.org, "form": "J0200126", "period": "2026-10"}),
    );
    assert_eq!(err.code, 1006, "{}", err.message);
}

#[test]
fn breakdown_of_the_lines_drills_down_to_documents() {
    let mut w = october_world("2026-11-10");
    let r = w.t.report(
        "vat.declaration_lines",
        json!({"org": w.org, "from": "2026-10-01", "to": "2026-10-31"}),
    );
    let rows = serde_json::to_value(&r.rows).unwrap();
    let rows = rows.as_array().unwrap();
    let pos = |code: &str| {
        rows.iter()
            .position(|r| r["cells"]["line"] == code)
            .unwrap_or_else(|| panic!("line {code}: {rows:#?}"))
    };
    // Line 10.1: 60 000 / 12 000; with kopecks 60 000,40 / 12 000,08, two incoming ПН.
    let i = pos("10.1");
    assert_eq!(rows[i]["cells"]["base"], "60000.00");
    assert_eq!(rows[i]["cells"]["exactBase"], "60000.40");
    assert_eq!(rows[i]["cells"]["exactVat"], "12000.08");
    assert_eq!(rows[i + 1]["level"], 1);
    assert_eq!(rows[i + 2]["level"], 1);
    assert!(
        rows[i + 1]["drill"]["label"].is_object(),
        "{:#}",
        rows[i + 1]
    );
    // р. 7.1: РК −240,00 / −48,00; р. 11.1: МД 10 000 / 2 000
    assert_eq!(rows[pos("7.1")]["cells"]["vat"], "-48.00");
    assert_eq!(rows[pos("11.1")]["cells"]["base"], "10000.00");
    assert_eq!(rows[pos("18")]["cells"]["vat"], "4477.00");
}

/// When the chief accountant is chosen to draw up tax invoices (policy `vat.invoiceComposer`) but
/// the organization card has no РНОКПП for them, the file is not built with the director as
/// `HBOS`/`HKBOS` instead (Порядок № 1307: the person who drew up the invoice and that person's
/// РНОКПП), and the printed copy names the accountant, leaving the РНОКПП to be filled in by hand.
#[test]
fn chosen_accountant_without_rnokpp_stops_the_file() {
    let mut p = paper_world("2026-10-15");
    let mut item = p.w.t.ok(
        "catalog.get",
        json!({"type": "organization", "id": p.w.org}),
    );
    item["data"]["accountantRnokpp"] = json!("");
    p.w.t.ok(
        "catalog.save",
        json!({"type": "organization", "item": item}),
    );
    let mut policy = AccountingPolicy::default();
    policy.merge_json("vat", json!({"invoiceComposer": "ACCOUNTANT"}));
    p.w.t.set_policy(p.w.org, "2026-10-01", &policy);
    let ti = invoice_15(&mut p);
    let err = p.w.t.err(
        "regforms.preview",
        json!({"org": p.w.org, "form": "J1201016", "period": "2026-10", "document": ti["id"]}),
    );
    assert_eq!(err.code, 1006, "{}", err.message);
    assert!(
        err.message
            .contains("не заповнено РНОКПП головного бухгалтера"),
        "{}",
        err.message
    );
    // With the РНОКПП in the card the accountant signs the file.
    let mut item = p.w.t.ok(
        "catalog.get",
        json!({"type": "organization", "id": p.w.org}),
    );
    item["data"]["accountantRnokpp"] = json!("2345678901");
    p.w.t.ok(
        "catalog.save",
        json!({"type": "organization", "item": item}),
    );
    let b = build(&mut p.w.t, p.w.org, "J1201016", "2026-10", Some(&ti));
    assert_eq!(b["ok"], true, "{:#}", b["issues"]);
    let xml = b["files"][0]["xml"].as_str().unwrap();
    assert!(xml.contains("<HBOS>Олена ШЕВЧУК</HBOS>"), "{xml}");
    assert!(xml.contains("<HKBOS>2345678901</HKBOS>"), "{xml}");
}
