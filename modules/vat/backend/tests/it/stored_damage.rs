//! A damaged stored value read by the XML of ПН/РК, the simulator of ЄРПН and the generator of tax
//! invoices is an error naming the field, not a silent «none» (the strict reads of stored values).
//! Damaged text and flag fields of the cards and rows (an object or a list in a text field, a flag
//! that is neither «так» nor «ні») are errors of the core's typed reading, not a blank text or
//! `false`.

use engine::prelude::Id;
use serde_json::{Value, json};

use crate::common::World;
use crate::golden_xml::{Paper, invoice_15, paper_world};

fn raw(w: &mut World, sql: &str, params: &[&dyn rusqlite::ToSql]) -> usize {
    engine::testing::unguarded(|| w.t.conn.execute(sql, params)).unwrap()
}

fn break_doc(w: &mut World, doc: &str, path: &str, value_sql: &str) {
    let sql = format!(
        "UPDATE pri_core_documents SET body = json_set(body, ?2, {value_sql}) WHERE id = ?1"
    );
    assert_eq!(raw(w, &sql, &[&doc, &path]), 1, "{doc} {path}");
}

fn break_card(w: &mut World, card: Id, path: &str, value_sql: &str) {
    let sql = format!(
        "UPDATE pri_core_catalog_items SET data = json_set(data, ?2, {value_sql}) WHERE id = ?1"
    );
    assert_eq!(
        raw(w, &sql, &[&card.to_string(), &path]),
        1,
        "{card} {path}"
    );
}

/// The call is refused and its text names `needle` (the field, the damaged value).
#[track_caller]
fn refused(w: &mut World, method: &str, params: Value, needle: &str) {
    match w.t.call(method, params) {
        Ok(v) => panic!("{method}: a damaged stored value was read silently: {v:#}"),
        Err(e) => assert!(e.message.contains(needle), "{method}: {}", e.message),
    }
}

/// The ids of the database's tax invoices.
fn tax_invoices(w: &World) -> Vec<String> {
    engine::testing::unguarded(|| {
        let mut st =
            w.t.conn
                .prepare("SELECT id FROM pri_core_documents WHERE type = 'vat.tax_invoice'")?;
        let ids = st
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok::<_, rusqlite::Error>(ids)
    })
    .unwrap()
}

fn id_str(v: &Value) -> String {
    v["id"].as_str().unwrap().to_string()
}

#[track_caller]
fn xml(p: &mut Paper, form: &str, doc: &Value, needle: &str) {
    let params = json!({"org": p.w.org, "form": form, "period": "2026-10", "document": doc["id"]});
    refused(&mut p.w, "regforms.preview", params, needle);
}

fn rk(p: &mut Paper) -> Value {
    let ti = invoice_15(p);
    let doc = p.w.t.doc_json(
        "vat.tax_adjustment",
        p.w.org,
        "2026-10-20",
        json!({"taxInvoice": ti["id"], "kind": "DECREASE", "reason": "RETURN", "serialNumber": 21}),
        json!({"goods": [{"item": p.paper, "qty": "2", "price": "120"}]}),
    );
    p.w.t.save_doc(doc, true)
}

#[test]
fn xml_of_a_tax_invoice_refuses_a_damaged_kind_of_the_buyer() {
    let mut p = paper_world("2026-10-15");
    let ti = invoice_15(&mut p);
    let b = p.w.buyer;
    break_card(&mut p.w, b, "$.kind", "'ЗЛАМАНО'");
    xml(&mut p, "J1201016", &ti, "«ЗЛАМАНО»");
}

#[test]
fn xml_of_a_tax_invoice_refuses_a_damaged_rate_of_a_row() {
    let mut p = paper_world("2026-10-15");
    let ti = invoice_15(&mut p);
    break_doc(
        &mut p.w,
        &id_str(&ti),
        "$.tables.goods[0].vatRate",
        "'зламано'",
    );
    xml(&mut p, "J1201016", &ti, "Поле «Ставка ПДВ»");
}

#[test]
fn xml_of_an_adjustment_refuses_a_damaged_line_of_the_invoice() {
    let mut p = paper_world("2026-10-20");
    let r = rk(&mut p);
    break_doc(
        &mut p.w,
        &id_str(&r),
        "$.tables.goods[0].invoiceLine",
        "'x'",
    );
    // The field's label, not its key `invoiceLine`.
    xml(
        &mut p,
        "J1201216",
        &r,
        "Поле «№ рядка ПН, що коригується»: очікується ціле число",
    );
}

#[test]
fn xml_of_an_adjustment_refuses_a_damaged_rate_of_a_row() {
    let mut p = paper_world("2026-10-20");
    let r = rk(&mut p);
    break_doc(
        &mut p.w,
        &id_str(&r),
        "$.tables.goods[0].vatRate",
        "'зламано'",
    );
    xml(&mut p, "J1201216", &r, "Поле «Ставка ПДВ»");
}

#[test]
fn erpn_refuses_a_damaged_reason_type() {
    let mut w = World::on("2026-03-31");
    let ti = w.invoice("2026-03-10", &[(w.sugar, "1", "1000")]);
    w.fund_sea("2026-03-10", "200");
    break_doc(&mut w, &id_str(&ti), "$.header.reasonType", "'ZZ'");
    let p = json!({"id": ti["id"], "date": "2026-03-11"});
    refused(&mut w, "vat.erpn.submit", p, "«ZZ»");
}

#[test]
fn erpn_refuses_a_damaged_consolidated_code() {
    let mut w = World::on("2026-03-31");
    let ti = w.invoice("2026-03-10", &[(w.sugar, "1", "1000")]);
    w.fund_sea("2026-03-10", "200");
    break_doc(&mut w, &id_str(&ti), "$.header.consolidated", "'ZZ'");
    let p = json!({"id": ti["id"], "date": "2026-03-11"});
    refused(
        &mut w,
        "vat.erpn.submit",
        p,
        "Поле «Зведена податкова накладна»",
    );
}

#[test]
fn generator_refuses_a_damaged_contract_dimension() {
    let mut w = World::new();
    w.sell("2026-03-05", &[(w.sugar, "1", "120")]);
    let n = raw(
        &mut w,
        "UPDATE led_core_reg_movements SET d2 = 'x' WHERE register = 'vat_events'",
        &[],
    );
    assert!(n > 0);
    let p = json!({"org": w.org, "period": "2026-03"});
    refused(&mut w, "vat.taxInvoice.generate", p, "ідентифікатор «x»");
}

#[test]
fn generator_refuses_a_damaged_counterparty_dimension() {
    let mut w = World::new();
    w.sell("2026-03-05", &[(w.sugar, "1", "120")]);
    let n = raw(
        &mut w,
        "UPDATE led_core_reg_movements SET d1 = 'x' WHERE register = 'vat_events'",
        &[],
    );
    assert!(n > 0);
    let p = json!({"org": w.org, "period": "2026-03"});
    refused(&mut w, "vat.taxInvoice.generate", p, "ідентифікатор «x»");
}

#[test]
fn generator_refuses_a_damaged_reason_of_an_existing_invoice() {
    let mut w = World::new();
    w.sell("2026-03-05", &[(w.sugar, "1", "120")]);
    w.generate("2026-03");
    let ids = tax_invoices(&w);
    assert!(!ids.is_empty());
    for id in &ids {
        break_doc(&mut w, id, "$.header.reasonType", "'ZZ'");
    }
    w.sell("2026-03-06", &[(w.sugar, "1", "120")]);
    let p = json!({"org": w.org, "period": "2026-03"});
    refused(&mut w, "vat.taxInvoice.generate", p, "«ZZ»");
}

#[test]
fn generator_refuses_a_damaged_total_of_an_existing_invoice() {
    let mut w = World::new();
    w.sell("2026-03-05", &[(w.sugar, "1", "120")]);
    w.generate("2026-03");
    let ids = tax_invoices(&w);
    for id in &ids {
        break_doc(&mut w, id, "$.totals.total", "'зламано'");
    }
    w.return_goods("2026-03-07", &[(w.sugar, "1", "120")]);
    let p = json!({"org": w.org, "period": "2026-03"});
    refused(&mut w, "vat.taxInvoice.generate", p, "«зламано»");
}

/// A damaged «Ризиковий платник» flag of the buyer: the submission to ЄРПН is rejected, not
/// registered as for a buyer who is not risky (п. 9 Порядку № 1165: registration for a risky one is
/// suspended).
#[test]
fn erpn_refuses_a_damaged_risky_mark_of_the_buyer() {
    let mut w = World::on("2026-03-31");
    let ti = w.invoice("2026-03-10", &[(w.sugar, "1", "1000")]);
    w.fund_sea("2026-03-10", "200");
    let b = w.buyer;
    break_card(&mut w, b, "$.risky", "'зламано'");
    let p = json!({"id": ti["id"], "date": "2026-03-11"});
    refused(
        &mut w,
        "vat.erpn.submit",
        p,
        "Поле «Ризиковий платник»: очікується «так» або «ні», а не «зламано»",
    );
}

/// An object in the full name of the organization: no XML without the name of the seller.
#[test]
fn xml_of_a_tax_invoice_refuses_an_object_in_the_full_name_of_the_organization() {
    let mut p = paper_world("2026-10-15");
    let ti = invoice_15(&mut p);
    let org = p.w.org;
    break_card(&mut p.w, org, "$.fullName", "json('{\"a\": 1}')");
    xml(
        &mut p,
        "J1201016",
        &ti,
        "Поле «Повне найменування»: очікується текст, а не об'єкт",
    );
}

/// A list in the ІПН of the buyer: no XML without the ІПН of the buyer.
#[test]
fn xml_of_a_tax_invoice_refuses_a_list_in_the_ipn_of_the_buyer() {
    let mut p = paper_world("2026-10-15");
    let ti = invoice_15(&mut p);
    let b = p.w.buyer;
    break_card(&mut p.w, b, "$.ipn", "json('[\"1\"]')");
    xml(
        &mut p,
        "J1201016",
        &ti,
        "Поле «ІПН платника ПДВ»: очікується текст, а не список",
    );
}

/// An object in the УКТЗЕД of a row of the tax invoice: no XML without the code of the goods.
#[test]
fn xml_of_a_tax_invoice_refuses_an_object_in_the_uktzed_of_a_row() {
    let mut p = paper_world("2026-10-15");
    let ti = invoice_15(&mut p);
    break_doc(
        &mut p.w,
        &id_str(&ti),
        "$.tables.goods[0].uktzed",
        "json('{\"a\": 1}')",
    );
    xml(
        &mut p,
        "J1201016",
        &ti,
        "Поле «Код УКТ ЗЕД / ДКПП»: очікується текст",
    );
}

/// A list in the description of a row of the tax invoice that an adjustment corrects: the rows of
/// розділ Б take the descriptive fields of the invoice row (`groups::DESCRIPTIVE`), so the
/// adjustment XML is rejected, not drawn up with графа 3 blank.
#[test]
fn xml_of_an_adjustment_refuses_a_list_in_the_description_of_the_invoice_row() {
    let mut p = paper_world("2026-10-20");
    let r = rk(&mut p);
    let ti = r["header"]["taxInvoice"].as_str().unwrap().to_string();
    break_doc(
        &mut p.w,
        &ti,
        "$.tables.goods[0].description",
        "json('[\"x\"]')",
    );
    xml(
        &mut p,
        "J1201216",
        &r,
        "Поле «Опис товару / послуги»: очікується текст, а не список",
    );
}
