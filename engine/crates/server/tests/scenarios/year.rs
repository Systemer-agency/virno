//! A year of all modules, closed by `closing.year.close`: the balance sheet balances and the result
//! is on 44. Every number is computed by hand.
//!
//! | Operation | Entries |
//! |---|---|
//! | Opening 31.12.2025 | Дт 311 100 000; Кт 401 100 000 |
//! | 10.01 purchase 10 × 60 | Дт 281 500, Дт 644 100, Кт 631 600 |
//! | 12.01 purchase 10 × 72 | Дт 281 600, Дт 644 120, Кт 631 720 |
//! | 15.01 asset 36 000 + VAT | Дт 152 36 000, Дт 644 7 200, Кт 631 43 200 |
//! | 20.01 commissioning | Дт 104 Кт 152 36 000 |
//! | 20.01 sale 15 × 120 | Дт 361 Кт 702 1 800, Дт 702 Кт 643 300; FIFO cost Дт 902 Кт 281 800 |
//! | payroll January–May | Дт 92 Кт 661 10 000, Дт 92 Кт 651 2 200, Дт 661 Кт 641 1 800, Дт 661 Кт 642 500 |
//! | payroll June–October | Дт 92 Кт 661 10 139.78, Дт 92 Кт 651 2 230.75, Дт 661 Кт 641 1 825.16, Дт 661 Кт 642 506.99 |
//! | payroll November–December | Дт 92 Кт 661 10 252.93, Дт 92 Кт 651 2 255.64, Дт 661 Кт 641 1 845.53, Дт 661 Кт 642 512.65 |
//! | 05.02 customer pays 1 800 | Дт 311 Кт 361 1 800 |
//! | 06.02 / 07.02 suppliers paid | Дт 631 Кт 311 1 320 and 43 200 |
//! | depreciation Feb–Dec | Дт 92 Кт 131 1 000 × 11 = 11 000 |
//!
//! Indexation from June (Закон № 1282-XII, ч. 1 ст. 4; Порядок № 1078): hired on 01.01.2026, so the
//! base month is January 2026 (also the month of the budget law); CPI February–April 101.0 × 101.7
//! × 101.4 = 104.155 → 104.2 % > 103 %, the April index is published in May → from June 3 328.00 ×
//! 4.2 % = 139.776 → 139.78. June–October: 10 139.78; ПДФО 18 % = 1 825.1604 → 1 825.16; ВЗ 5 % =
//! 506.989 → 506.99; ЄСВ 22 % = 2 230.7516 → 2 230.75. CPI May–September 100.9 × 99.9 × 100.3 ×
//! 100.1 × 102.1 = 103.3 % > 103 % (the CPI of September: Держстат, stat.gov.ua), published in
//! October → from November the indices of both exceedances are multiplied (Порядок № 1078, додаток
//! 1 п. 2): 1.042 × 1.033 × 100 − 100 = 7.6386 → 7.6 %, 3 328.00 × 7.6 % = 252.928 → 252.93:
//! 10 252.93; ПДФО 1 845.5274 → 1 845.53; ВЗ 512.6465 → 512.65; ЄСВ 2 255.6446 → 2 255.64.
//!
//! Result: revenue 1 500 − cost 800 − payroll (12 200 × 5 + 12 370.53 × 5 + 12 508.57 × 2 =
//! 147 869.79) − depreciation 11 000 = −158 169.79 (a loss, so no profit tax), closed by Дт 442 Кт
//! 79.

use engine::prelude::*;
use pretty_assertions::assert_eq;

use crate::common::*;

#[test]
fn a_year_of_all_modules_closes_and_the_balance_sheet_balances() {
    let mut w = World::new("2027-01-15");
    w.open("100000");
    let org = w.org;
    w.t.catalog(
        "employee",
        "Петренко Петро Петрович",
        json!({"org": org, "rnokpp": "3000000202", "salary": "10000", "expense": {"account": "92"},
               "hireDate": "2026-01-01"}),
    );
    let vendor = w.t.catalog(
        "counterparty",
        "ТОВ «Техніка»",
        json!({"kind": "LEGAL", "edrpou": "43000002", "ipn": "430000020001", "vatPayer": true}),
    );
    let vendor_contract =
        w.t.contract(org, engine::typed::Ref::new(vendor), "PURCHASE");
    let laptop = w.t.catalog(
        "fixed_asset",
        "Сервер",
        json!({"org": org, "inventoryNumber": "0001", "account": "104", "expense": {"account": "92"},
               "method": "STRAIGHT_LINE", "usefulLife": 36, "taxGroup": "4",
               "taxUsefulLife": 60}),
    );

    w.buy("2026-01-10", "10", "60");
    w.buy("2026-01-12", "10", "72");
    w.t.post_doc(
        "assets.receipt",
        org,
        "2026-01-15",
        json!({"counterparty": vendor, "contract": vendor_contract}),
        json!({"assets": [{"asset": laptop, "amount": "36000", "vatRate": "20"}]}),
    );
    w.t.post_doc(
        "assets.commissioning",
        org,
        "2026-01-20",
        json!({}),
        json!({"assets": [{"asset": laptop}]}),
    );
    w.sell("2026-01-20", "15", "120");
    w.receive_payment("2026-02-05", "1800");
    let (supplier, purchase) = (w.supplier, w.purchase);
    w.pay_supplier("2026-02-06", supplier, purchase, "1320");
    w.pay_supplier("2026-02-07", vendor, vendor_contract, "43200");
    for month in 1..=12 {
        let doc = w.t.ok(
            "payroll.calculate",
            json!({"org": org, "period": format!("2026-{month:02}"), "post": true}),
        );
        // The salary 10 000 and, from June, the indexation 139.78, from November 252.93.
        let total = match month {
            11.. => "10252.93",
            6.. => "10139.78",
            _ => "10000.00",
        };
        assert_eq!(doc["totals"]["total"], total, "month {month}");
    }

    let r =
        w.t.ok("closing.year.close", json!({"org": org, "year": 2026}));
    assert_eq!(r["closed"], true, "{r:#}");
    let months = r["months"].as_array().unwrap();
    assert_eq!(months.len(), 12);
    assert!(months.iter().all(|m| m["closed"] == true));
    let checks: Vec<&str> = r["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["code"].as_str().unwrap())
        .collect();
    assert!(checks.contains(&"statements.balance_ok"), "{checks:?}");
    assert!(checks.contains(&"statements.line2350_ok"), "{checks:?}");
    let status =
        w.t.ok("closing.month.list", json!({"org": org, "year": 2026}));
    assert!(
        status["months"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["status"] == "CLOSED")
    );
    assert_eq!(
        w.t.ok("period.lock.get", json!({"org": org}))["lockDate"],
        "2026-12-31"
    );

    // Ledger at the end of the year.
    for acc in ["70", "79", "90", "92", "98"] {
        assert_eq!(w.net(acc, "2026-12-31"), Amount::ZERO, "{acc}");
    }
    // 1 500 − 800 − 11 000 − 121 204.76 (10 000 × 5 + 10 139.78 × 5 + 10 252.93 × 2) −
    // 26 665.03 (2 200 × 5 + 2 230.75 × 5 + 2 255.64 × 2)
    assert_eq!(w.net("442", "2026-12-31"), a("158169.79"));
    assert_eq!(w.net("441", "2026-12-31"), Amount::ZERO);
    assert_eq!(w.net("131", "2026-12-31"), a("-11000.00"));
    assert_eq!(w.net("281", "2026-12-31"), a("300.00"));
    // 100 000 + 1 800 − 1 320 − 43 200 = 57 280.00
    assert_eq!(w.net("311", "2026-12-31"), a("57280.00"));
    assert_eq!(w.bank_balance("2026-12-31"), a("57280.00"));
    // The payroll liabilities (nothing is paid): net 7 700 × 5 + 7 807.63 × 5 (10 139.78 − 1 825.16
    // − 506.99) + 7 894.75 × 2 (10 252.93 − 1 845.53 − 512.65) = 93 327.65; ВЗ 500 × 5 + 506.99 ×
    // 5 + 512.65 × 2 = 6 060.25; ЄСВ 2 200 × 5 + 2 230.75 × 5 + 2 255.64 × 2 = 26 665.03; ПДФО 1 800
    // × 5 + 1 825.16 × 5 + 1 845.53 × 2 = 21 816.86.
    assert_eq!(w.net("661", "2026-12-31"), a("-93327.65"));
    assert_eq!(w.net("642", "2026-12-31"), a("-6060.25"));
    assert_eq!(w.net("651", "2026-12-31"), a("-26665.03"));
    let pdfo = w.t.by_code("tax", "pdfo");
    assert_eq!(w.net_sub("641", pdfo, "2026-12-31"), a("-21816.86"));
    // VAT: credit waiting for incoming invoices 100 + 120 + 7 200; the liability of a sale
    // without a tax invoice, 300, is on 641 since the shipment, 643 has none
    assert_eq!(w.net("644", "2026-12-31"), a("7420.00"));
    assert_eq!(w.net("643", "2026-12-31"), a("0.00"));
    let tb = w.t.trial_balance(org, "2026-01-01", "2026-12-31");
    assert_eq!(tb.total("closeDr"), tb.total("closeCr"));

    // Balance sheet at 31.12.2026. Assets: fixed 36 000 − 11 000 = 25 000; goods 300; money 57 280;
    // other current (644 7 420) → 90 000.00. Equity and liabilities: 100 000 − 158 169.79 =
    // −58 169.79; 93 327.65 + 21 816.86 + 6 060.25 + 26 665.03 = 147 869.79; the liability of a
    // sale without a tax invoice, 300, has been on the credit of 641 (ПДВ) since the shipment: a
    // debt to the budget, not another current liability (1690 is empty) and not a reduction of 1190
    // → 90 000.00.
    let bs = w.t.report(
        "statements.balance_sheet",
        json!({"org": org, "date": "2026-12-31"}),
    );
    assert_eq!(line_value(&bs, "1300", "end"), a("90000.00"));
    assert_eq!(line_value(&bs, "1900", "end"), a("90000.00"));
    assert_eq!(line_value(&bs, "1190", "end"), a("7420.00"));
    assert_eq!(line_value(&bs, "1690", "end"), a("0.00"));
    assert_eq!(line_value(&bs, "1400", "end"), a("100000.00"));
    assert_eq!(line_value(&bs, "1420", "end"), a("-158169.79"));
    assert_eq!(line_value(&bs, "1495", "end"), a("-58169.79"));
    let is = w.t.report(
        "statements.income_statement",
        json!({"org": org, "from": "2026-01-01", "to": "2026-12-31"}),
    );
    // Net income 1 500.00; cost of sales 800.00.
    assert_eq!(line_value(&is, "2000", "current"), a("1500.00"));
    assert_eq!(line_value(&is, "2050", "current"), a("800.00"));
}
