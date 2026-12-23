//! Tax invoices of type 11 for the daily totals of retail sales (п. 201.4 ПКУ; п. 12, 14, 17
//! Порядку № 1307) from the retail module's Z-reports (a test double `retail.sales_report` writes
//! the events in the agreed format): one invoice a day for all Z-reports, a separate one for exempt
//! supplies, the adjustment of a return to the sale day's invoice, grouping by store, and the
//! control «Z-звіт без ПН дня».

use crate::common;

use common::{World, amt, id, triples};
use engine::prelude::*;
use engine::testing::amount;
use pretty_assertions::assert_eq;

struct Shop {
    w: World,
    retail: Id,
    contract: Id,
    bandage: Id,
}

fn shop(today: &str) -> Shop {
    let mut w = World::on(today);
    let retail = w.t.catalog(
        "counterparty",
        "Неплатник",
        json!({"kind": "PERSON", "vatPayer": false}),
    );
    let contract = w.t.catalog(
        "contract",
        "Роздрібна торгівля",
        json!({"org": w.org, "counterparty": retail, "kind": "SALE"}),
    );
    let pcs = w.t.unit("pcs");
    let bandage = w.t.catalog(
        "item",
        "Бинт медичний",
        json!({"kind": "GOODS", "unit": pcs, "vatRate": "EXEMPT", "uktzed": "3005",
               "vatBenefitCode": "14060512"}),
    );
    Shop {
        w,
        retail,
        contract,
        bandage,
    }
}

fn z(s: &mut Shop, on: &str, store: &str, goods: Value, returns: Value) -> Id {
    let h = json!({"counterparty": s.retail, "contract": s.contract, "store": store});
    s.w.t.post_doc(
        "retail.sales_report",
        s.w.org,
        on,
        h,
        json!({"goods": goods, "returns": returns}),
    )
}

#[test]
fn one_invoice_of_type_11_per_day_and_a_separate_exempt_one() {
    let mut s = shop("2026-11-30");
    let (sugar, coffee, bandage) = (s.w.sugar, s.w.coffee, s.bandage);
    // Two Z-reports of 10.11: sugar 10 × 12,00 and coffee 5 × 24,00 (with VAT 20 %), bandages 2 ×
    // 50,00 exempt.
    z(
        &mut s,
        "2026-11-10",
        "Магазин 1",
        json!([{"item": sugar, "qty": "10", "price": "12"}]),
        json!([]),
    );
    z(
        &mut s,
        "2026-11-10",
        "Магазин 1",
        json!([{"item": coffee, "qty": "5", "price": "24"},
               {"item": bandage, "qty": "2", "price": "50", "vatRate": "EXEMPT"}]),
        json!([]),
    );
    let r = s.w.generate_posted("2026-11");
    let created = r["created"].as_array().unwrap();
    assert_eq!(created.len(), 2, "{r:#}");
    for d in created {
        assert_eq!(d["header"]["reasonType"], "11");
        assert_eq!(d["date"], "2026-11-10");
        assert_eq!(d["header"]["sourceDocuments"].as_array().unwrap().len(), 2);
    }
    // taxed: (120 + 120) з ПДВ = 200,00 + 40,00; exempt: 100,00 (п. 17 Порядку № 1307)
    let taxed = created
        .iter()
        .find(|d| d["totals"]["vat"] != "0.00")
        .unwrap();
    assert_eq!(taxed["totals"]["total"], "240.00");
    assert_eq!(taxed["totals"]["vat"], "40.00");
    assert_eq!(taxed["tables"]["goods"].as_array().unwrap().len(), 2);
    let exempt = created
        .iter()
        .find(|d| d["totals"]["vat"] == "0.00")
        .unwrap();
    assert_eq!(exempt["totals"]["total"], "100.00");
    assert_eq!(exempt["tables"]["goods"][0]["vatRate"], "EXEMPT");
    // The ПЗ of 40,00 is already on 641 from the Z-reports (retail: Дт 702 Кт 641), so the ПН makes
    // no entries.
    assert_eq!(triples(&s.w.t, id(&taxed["id"])), vec![]);
    // A second run issues nothing.
    let again = s.w.generate("2026-11");
    assert_eq!(again["created"], json!([]), "{again:#}");
    assert_eq!(again["skipped"].as_array().unwrap().len(), 2);
}

#[test]
fn return_of_an_earlier_day_adjusts_the_invoice_of_that_day() {
    let mut s = shop("2026-11-30");
    let sugar = s.w.sugar;
    z(
        &mut s,
        "2026-11-10",
        "Магазин 1",
        json!([{"item": sugar, "qty": "10", "price": "12"}]),
        json!([]),
    );
    z(
        &mut s,
        "2026-11-11",
        "Магазин 1",
        json!([{"item": sugar, "qty": "5", "price": "12"}]),
        json!([]),
    );
    // 12.11: sales 1 × 12,00 and a return of 2 × 12,00 sold on 10.11
    z(
        &mut s,
        "2026-11-12",
        "Магазин 1",
        json!([{"item": sugar, "qty": "1", "price": "12"}]),
        json!([{"item": sugar, "qty": "2", "price": "12", "saleDate": "2026-11-10"}]),
    );
    let r = s.w.generate_posted("2026-11");
    let created = r["created"].as_array().unwrap();
    let invoices: Vec<&Value> = created
        .iter()
        .filter(|d| d["type"] == "vat.tax_invoice")
        .collect();
    let adjustments: Vec<&Value> = created
        .iter()
        .filter(|d| d["type"] == "vat.tax_adjustment")
        .collect();
    // ПН 10.11 (120,00), 11.11 (60,00), 12.11 (12,00); РК −24,00 до ПН від 10.11
    assert_eq!(invoices.len(), 3, "{r:#}");
    let day = |d: &str| invoices.iter().find(|i| i["date"] == d).unwrap();
    assert_eq!(day("2026-11-10")["totals"]["total"], "120.00");
    assert_eq!(day("2026-11-11")["totals"]["total"], "60.00");
    assert_eq!(day("2026-11-12")["totals"]["total"], "12.00");
    assert_eq!(adjustments.len(), 1, "{r:#}");
    let rk = adjustments[0];
    assert_eq!(rk["header"]["taxInvoice"], day("2026-11-10")["id"]);
    assert_eq!(rk["date"], "2026-11-12");
    assert_eq!(rk["totals"]["total"], "24.00");
    assert_eq!(rk["totals"]["vat"], "4.00");
    // The buyer is not a VAT payer, so the supplier registers the decrease itself: Дт 641 Кт 643 on
    // that registration, once the adjusted invoice of 10.11 is registered (Порядок ведення ЄРПН
    // № 1246)
    s.w.register(day("2026-11-10"), "2026-11-11");
    let reg = s.w.submit(rk, "2026-11-13");
    assert_eq!(reg["status"], "REGISTERED", "{reg:#}");
    assert_eq!(
        triples(&s.w.t, id(&rk["id"])),
        vec![("641".into(), "643".into(), amount("4"))]
    );
    let _ = amt(&json!("0"));
}

#[test]
fn grouping_by_store_and_the_control_of_z_reports_without_invoice() {
    let mut s = shop("2026-11-30");
    let sugar = s.w.sugar;
    let mut policy = AccountingPolicy::default();
    // An option of the retail module test double, kept in the section of the test registration
    // module (`common::register_test_types`).
    policy.merge_json("test", json!({"taxInvoiceGrouping": "DAY_STORE"}));
    s.w.t.set_policy(s.w.org, "2026-11-01", &policy);
    z(
        &mut s,
        "2026-11-10",
        "Магазин 1",
        json!([{"item": sugar, "qty": "10", "price": "12"}]),
        json!([]),
    );
    z(
        &mut s,
        "2026-11-10",
        "Магазин 2",
        json!([{"item": sugar, "qty": "5", "price": "12"}]),
        json!([]),
    );
    // The control before the generation: two Z-reports of 10.11 without a tax invoice.
    let org = s.w.org;
    let without = |s: &mut Shop| -> usize {
        s.w.t.write(|ctx| {
            // The rule `vat.retail_daily_invoice`, which the step «Контроль ПДВ» asks for.
            let d = ctx.check_rules(
                &org,
                "2026-11".parse().unwrap(),
                &engine::RuleScope::rules(&["vat.retail_daily_invoice"]),
                engine::Gate::Close,
            )?;
            Ok(d.iter()
                .filter(|d| d.code() == "vat.retail_daily_invoice")
                .count())
        })
    };
    assert_eq!(without(&mut s), 2);
    // day_store: one invoice per store
    let r = s.w.generate_posted("2026-11");
    assert_eq!(r["created"].as_array().unwrap().len(), 2, "{r:#}");
    assert_eq!(without(&mut s), 0);
}
