//! Closing step `assets.depreciation`: every method on hand-computed numbers, start and stop of
//! depreciation, accounting vs tax depreciation, repeated closing, opening balances, diagnostics.

use crate::common::*;
use engine::prelude::*;
use pretty_assertions::assert_eq;

#[test]
fn straight_line_starts_next_month_and_stops_at_the_end_of_life() {
    let mut f = fx();
    // 36 000 / 24 months = 1 500.00 per month (accounting);
    // tax: 36 000 / 60 months = 600.00 per month.
    let asset = f.acquire(
        "Сервер",
        json!({"usefulLife": 24, "taxUsefulLife": 60}),
        "36000",
        "2026-01-12",
        "2026-01-20",
    );
    let jan = f.close("2026-01");
    assert!(jan.skipped, "nothing in the month of commissioning");
    assert_eq!(f.closing_entries("2026-01"), vec![]);

    let _ = f.close("2026-02");
    assert_eq!(
        f.closing_entries("2026-02"),
        vec![tr("92", "131", "1500.00")]
    );
    assert_eq!(f.closing_tax("2026-02", asset), a("600.00"));
    let e = &f.t.entries(f.closing_id("2026-02").unwrap())[0];
    assert_eq!(e.source, "assets.depreciation");
    // The entry says who wrote it in the words of the closing step, not by its code.
    assert_eq!(
        f.t.app.document_source_label(&e.source),
        "Нарахування амортизації"
    );
    assert_eq!(
        e.entry.cr_sub[0].as_deref(),
        Some(asset.to_string().as_str())
    );
    let depreciation_item = f.t.by_code("expense_item", "depreciation");
    assert_eq!(
        e.entry.dr_sub[0].as_deref(),
        Some(depreciation_item.to_string().as_str())
    );
    assert_eq!(
        e.entry.content,
        "Амортизація «Сервер» (інв. № 0001) за лютий 2026"
    );

    // Feb 2026 … Jan 2028 = 24 months → 36 000.00
    f.close_range("2026-03", "2028-01");
    assert_eq!(f.accumulated(asset, "2028-01-31"), a("36000.00"));
    assert_eq!(f.asset_net("104", asset, "2028-01-31"), a("36000.00"));
    // 24 × 600 = 14 400.00 tax
    assert_eq!(
        f.tax_balance(asset, "2028-01-31"),
        (a("36000.00"), a("14400.00"))
    );

    // Fully depreciated in accounting: no entry, tax continues (useful life 60 months).
    let _ = f.close("2028-02");
    assert_eq!(f.closing_entries("2028-02"), vec![]);
    assert_eq!(f.closing_tax("2028-02", asset), a("600.00"));
}

#[test]
fn straight_line_stops_at_residual_value() {
    let mut f = fx();
    // (30 000 − 6 000) / 24 = 1 000.00 per month; tax (30 000 − 6 000) / 60 = 400.00
    let asset = f.acquire(
        "Верстат",
        json!({"usefulLife": 24, "residualValue": "6000"}),
        "30000",
        "2026-01-05",
        "2026-01-05",
    );
    f.close_range("2026-02", "2028-02");
    // 24 × 1 000 = 24 000; the 25th month adds nothing: the book value 6 000 equals the residual
    // value.
    assert_eq!(f.accumulated(asset, "2028-02-29"), a("24000.00"));
    assert_eq!(f.closing_amount("2028-01", asset), a("1000.00"));
    assert_eq!(f.closing_amount("2028-02", asset), Amount::ZERO);
    // 25 × 400 = 10 000 tax
    assert_eq!(f.tax_balance(asset, "2028-02-29").1, a("10000.00"));
}

#[test]
fn straight_line_rounding_is_cumulative() {
    let mut f = fx();
    // 25 000 / 36 = 694.444…: cumulative 694.44, 1 388.89, 2 083.33
    // → 694.44, 694.45, 694.44 per month.
    // Tax 25 000 / 60 = 416.666…: 416.67, 833.33, 1 250.00 → 416.67, 416.66, 416.67.
    let asset = f.acquire("Принтер", json!({}), "25000", "2026-01-05", "2026-01-05");
    f.close_range("2026-02", "2026-04");
    assert_eq!(f.closing_amount("2026-02", asset), a("694.44"));
    assert_eq!(f.closing_amount("2026-03", asset), a("694.45"));
    assert_eq!(f.closing_amount("2026-04", asset), a("694.44"));
    assert_eq!(f.closing_tax("2026-02", asset), a("416.67"));
    assert_eq!(f.closing_tax("2026-03", asset), a("416.66"));
    assert_eq!(f.closing_tax("2026-04", asset), a("416.67"));
    assert_eq!(f.accumulated(asset, "2026-04-30"), a("2083.33"));
}

#[test]
fn reducing_balance_method_by_hand() {
    let mut f = fx();
    // Years of use (12-month blocks from the first month of depreciation).
    f.set_assets_policy("2026-01-01", json!({"yearBasis": "USAGE"}));
    // Cost 32 000, residual 2 000, 4 years: rate = 1 − (2 000 / 32 000)^(1/4) = 1 − 0.5 = 50%. Year
    // 1: 32 000 × 50% = 16 000 → 1 333.33 / 1 333.34 / 1 333.33 … Year 2: 16 000 × 50% = 8 000 →
    // month 13: 16 000 + 8 000/12 = 16 666.67 → 666.67. Tax: straight line (32 000 − 2 000) / 60 =
    // 500.00 per month.
    let asset = f.acquire(
        "Екскаватор",
        json!({"method": "REDUCING_BALANCE", "usefulLife": 48, "residualValue": "2000",
               "taxMethod": "STRAIGHT_LINE"}),
        "32000",
        "2026-01-15",
        "2026-01-15",
    );
    f.close_range("2026-02", "2027-02");
    assert_eq!(f.closing_amount("2026-02", asset), a("1333.33"));
    assert_eq!(f.closing_amount("2026-03", asset), a("1333.34"));
    assert_eq!(f.closing_amount("2026-04", asset), a("1333.33"));
    assert_eq!(f.accumulated(asset, "2027-01-31"), a("16000.00"));
    assert_eq!(f.closing_amount("2027-02", asset), a("666.67"));
    assert_eq!(f.closing_tax("2026-02", asset), a("500.00"));
    assert_eq!(f.closing_tax("2027-02", asset), a("500.00"));
    // 13 × 500 = 6 500
    assert_eq!(f.tax_balance(asset, "2027-02-28").1, a("6500.00"));
}

#[test]
fn accelerated_reducing_method_by_hand() {
    let mut f = fx();
    f.set_assets_policy("2026-01-01", json!({"yearBasis": "USAGE"}));
    // Cost 50 000, 5 years, rate 2/5 = 40%: year 1 = 20 000 → 1 666.67 / 1 666.66 / 1 666.67; year
    // 2 = (50 000 − 20 000) × 40% = 12 000 → 1 000.00 per month. Tax: straight line 50 000 / 60 =
    // 833.333…: 833.33, 833.34, 833.33.
    let asset = f.acquire(
        "Автомобіль",
        json!({"account": "105", "taxGroup": "5", "method": "ACCELERATED_REDUCING",
               "usefulLife": 60, "taxMethod": "STRAIGHT_LINE"}),
        "50000",
        "2026-01-10",
        "2026-01-12",
    );
    f.close_range("2026-02", "2027-02");
    assert_eq!(f.closing_amount("2026-02", asset), a("1666.67"));
    assert_eq!(f.closing_amount("2026-03", asset), a("1666.66"));
    assert_eq!(f.closing_amount("2026-04", asset), a("1666.67"));
    assert_eq!(f.accumulated(asset, "2027-01-31"), a("20000.00"));
    assert_eq!(f.closing_amount("2027-02", asset), a("1000.00"));
    assert_eq!(f.closing_tax("2026-02", asset), a("833.33"));
    assert_eq!(f.closing_tax("2026-03", asset), a("833.34"));
    assert_eq!(f.closing_tax("2026-04", asset), a("833.33"));
    assert_eq!(
        f.closing_entries("2026-02"),
        vec![tr("92", "131", "1666.67")],
        "account 105 still depreciates through 131"
    );
}

#[test]
fn reducing_balance_by_reporting_years() {
    // 100 000, residual 10 000, 5 years, commissioned 15.06.2026 (амортизація з
    // липня). Rate 1 − 0.1^(1/5) = 0.36904266. July–December: 36 904.27 / 12 per month;
    // January 2027 from the book value on 01.01.2027: 81 547.87 × 0.36904266 / 12 = 2 507.89.
    let mut f = fx();
    let asset = f.acquire(
        "Прес",
        json!({"method": "REDUCING_BALANCE", "usefulLife": 60, "residualValue": "10000",
               "taxMethod": "STRAIGHT_LINE", "taxResidualValue": "10000"}),
        "100000",
        "2026-06-10",
        "2026-06-15",
    );
    f.close_range("2026-06", "2027-01");
    assert_eq!(f.closing_amount("2026-06", asset), Amount::ZERO);
    assert_eq!(f.closing_amount("2026-07", asset), a("3075.36"));
    assert_eq!(f.accumulated(asset, "2026-12-31"), a("18452.13"));
    assert_eq!(f.closing_amount("2027-01", asset), a("2507.89"));
    // Tax: straight line (100 000 − 10 000) / 60 = 1 500.00, unaffected.
    assert_eq!(f.closing_tax("2027-01", asset), a("1500.00"));
}

#[test]
fn reducing_balance_by_years_of_use_on_request() {
    // The same asset with `assets.yearBasis = usage`: January 2027 is still the first year of use,
    // 3 075.36.
    let mut f = fx();
    f.set_assets_policy("2026-01-01", json!({"yearBasis": "USAGE"}));
    let asset = f.acquire(
        "Прес",
        json!({"method": "REDUCING_BALANCE", "usefulLife": 60, "residualValue": "10000",
               "taxMethod": "STRAIGHT_LINE", "taxResidualValue": "10000"}),
        "100000",
        "2026-06-10",
        "2026-06-15",
    );
    f.close_range("2026-06", "2027-01");
    assert_eq!(f.closing_amount("2027-01", asset), a("3075.36"));
}

#[test]
fn cumulative_method_by_hand() {
    let mut f = fx();
    // 45 000 over 5 years, sum of years 15: year 1 = 45 000 × 5/15 = 15 000 → 1 250.00 per
    // month; year 2 = 45 000 × 4/15 = 12 000 → 1 000.00 per month. Tax uses the same method.
    let asset = f.acquire(
        "Лінія пакування",
        json!({"method": "CUMULATIVE", "usefulLife": 60, "expense": {"account": "23"}}),
        "45000",
        "2026-01-10",
        "2026-01-10",
    );
    f.close_range("2026-02", "2027-02");
    assert_eq!(f.closing_amount("2026-02", asset), a("1250.00"));
    assert_eq!(f.closing_amount("2027-01", asset), a("1250.00"));
    assert_eq!(f.closing_amount("2027-02", asset), a("1000.00"));
    assert_eq!(f.closing_tax("2026-02", asset), a("1250.00"));
    assert_eq!(f.closing_tax("2027-02", asset), a("1000.00"));
    // 12 × 1 250 + 1 000 = 16 000
    assert_eq!(f.accumulated(asset, "2027-02-28"), a("16000.00"));
    assert_eq!(
        f.closing_entries("2026-02"),
        vec![tr("23", "131", "1250.00")]
    );
}

#[test]
fn cumulative_method_with_residual_value_by_hand() {
    let mut f = fx();
    // (33 000 − 3 000) = 30 000 over 3 years, sum 6: 15 000, 10 000, 5 000.
    // Year 2: 10 000 / 12 = 833.333…: month 13 → 833.33, month 14 → 833.34.
    let asset = f.acquire(
        "Холодильна камера",
        json!({"method": "CUMULATIVE", "usefulLife": 36, "residualValue": "3000",
               "taxMethod": "STRAIGHT_LINE", "taxUsefulLife": 60}),
        "33000",
        "2026-01-10",
        "2026-01-10",
    );
    f.close_range("2026-02", "2027-03");
    assert_eq!(f.accumulated(asset, "2027-01-31"), a("15000.00"));
    assert_eq!(f.closing_amount("2027-02", asset), a("833.33"));
    assert_eq!(f.closing_amount("2027-03", asset), a("833.34"));
    // Tax: (33 000 − 3 000) / 60 = 500.00; the residual value is the accounting one (ПКУ
    // пп. 138.3.1).
    assert_eq!(f.closing_tax("2026-02", asset), a("500.00"));
}

#[test]
fn production_method_by_hand() {
    let mut f = fx();
    // (100 000 − 10 000) / 90 000 units = 1.00 per unit.
    // Tax: the straight-line method of the card (the accountant's choice; the production method is
    // allowed from 23.05.2020) — (100 000 − 10 000) / 60 = 1 500.00 per month.
    let asset = f.acquire(
        "Прес",
        json!({"method": "PRODUCTION", "residualValue": "10000", "expectedOutput": "90000",
               "taxMethod": "STRAIGHT_LINE", "usefulLife": 60}),
        "100000",
        "2026-01-10",
        "2026-01-20",
    );
    // Output on the day of commissioning is not counted (НП(С)БО 7 п. 29 абз. 3: from the next
    // day); later output in the month of commissioning is counted (scenario
    // `assets/production-method-commissioning-month`).
    let doc = f.t.doc_json(
        "assets.output",
        f.org,
        "2026-01-20",
        json!({}),
        json!({"assets": [{"asset": asset, "qty": "100"}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.code, 1001);
    assert!(
        err.message.contains("враховується з наступного дня"),
        "{}",
        err.message
    );

    f.output("2026-02-27", asset, "1500");
    let feb = f.close("2026-02");
    assert_eq!(f.closing_amount("2026-02", asset), a("1500.00"));
    assert_eq!(f.closing_tax("2026-02", asset), a("1500.00"));
    assert!(
        feb.diagnostics
            .iter()
            .all(|d| d.code() != "assets.production_no_output")
    );

    // 2 250.5 units × 1.00 = 2 250.50
    f.output("2026-03-31", asset, "2250.5");
    let _ = f.close("2026-03");
    assert_eq!(f.closing_amount("2026-03", asset), a("2250.50"));

    // No output in April: nothing in accounting, a warning; tax still 1 500.00.
    let apr = f.close("2026-04");
    assert_eq!(f.closing_amount("2026-04", asset), Amount::ZERO);
    assert_eq!(f.closing_tax("2026-04", asset), a("1500.00"));
    let w = apr
        .diagnostics
        .iter()
        .find(|d| d.code() == "assets.production_no_output")
        .expect("warning");
    assert_eq!(w.severity(), Severity::Warning);
    assert_eq!(
        w.message,
        "«Прес» (інв. № 0001): за квітень 2026 не введено виробіток, амортизацію виробничим методом не нараховано"
    );

    // Output beyond the expected total is capped: 90 000 − 3 750.50 = 86 249.50
    f.output("2026-05-15", asset, "100000");
    let _ = f.close("2026-05");
    assert_eq!(f.closing_amount("2026-05", asset), a("86249.50"));
    assert_eq!(f.accumulated(asset, "2026-05-31"), a("90000.00"));
    // Fully depreciated: no more accounting depreciation and no warning
    let jun = f.close("2026-06");
    assert_eq!(f.closing_amount("2026-06", asset), Amount::ZERO);
    assert!(
        jun.diagnostics
            .iter()
            .all(|d| d.code() != "assets.production_no_output")
    );
}

#[test]
fn output_document_requires_production_method_and_asset_in_use() {
    let mut f = fx();
    let line = f.acquire("Лінія", json!({}), "30000", "2026-01-05", "2026-01-05");
    let doc = f.t.doc_json(
        "assets.output",
        f.org,
        "2026-02-10",
        json!({}),
        json!({"assets": [{"asset": line, "qty": "10"}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.data["messages"][0]["field"], "assets[0].asset");
    assert!(
        err.message
            .contains("виробіток вводиться лише для виробничого методу")
    );

    let press = f.asset(
        "Прес",
        json!({"method": "PRODUCTION", "expectedOutput": "1000", "taxMethod": "STRAIGHT_LINE", "usefulLife": 60}),
    );
    let doc = f.t.doc_json(
        "assets.output",
        f.org,
        "2026-02-10",
        json!({}),
        json!({"assets": [{"asset": press, "qty": "0"}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.data["messages"][0]["field"], "assets[0].qty");
    let doc = f.t.doc_json(
        "assets.output",
        f.org,
        "2026-02-10",
        json!({}),
        json!({"assets": [{"asset": press, "qty": "5"}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert!(
        err.message.contains("не перебуває в експлуатації"),
        "{}",
        err.message
    );
}

#[test]
fn several_assets_and_summary_diagnostic() {
    let mut f = fx();
    // 36 000 / 36 = 1 000 (tax 600) and 24 000 / 24 = 1 000 (tax 24 000 / 48 = 500: the accounting
    // 24 months are shorter than the minimum of group 6, ПКУ пп. 138.3.3).
    let a1 = f.acquire("Сервер", json!({}), "36000", "2026-01-05", "2026-01-05");
    let a2 = f.acquire(
        "Стелаж",
        json!({"account": "106", "taxGroup": "6", "usefulLife": 24, "taxUsefulLife": 48,
               "expense": {"account": "93"}}),
        "24000",
        "2026-01-05",
        "2026-01-06",
    );
    let out = f.close("2026-02");
    assert_eq!(
        f.closing_entries("2026-02"),
        vec![tr("92", "131", "1000.00"), tr("93", "131", "1000.00")]
    );
    assert_eq!(f.closing_tax("2026-02", a1), a("600.00"));
    assert_eq!(f.closing_tax("2026-02", a2), a("500.00"));
    let info = out
        .diagnostics
        .iter()
        .find(|d| d.code() == "assets.depreciation_accrued")
        .unwrap();
    assert_eq!(info.severity(), Severity::Info);
    assert_eq!(
        info.message,
        "Нараховано амортизацію за лютий 2026: 2 об'єкти, 2 000,00 грн (податкова — 1 100,00 грн)"
    );
    assert!(!out.skipped);
}

#[test]
fn repeated_closing_replaces_movements() {
    let mut f = fx();
    let asset = f.acquire("Сервер", json!({}), "36000", "2026-01-05", "2026-01-05");
    let _ = f.close("2026-02");
    let _ = f.close("2026-02");
    let _ = f.close("2026-02");
    assert_eq!(
        f.closing_entries("2026-02"),
        vec![tr("92", "131", "1000.00")]
    );
    assert_eq!(f.accumulated(asset, "2026-02-28"), a("1000.00"));
    assert_eq!(f.tax_balance(asset, "2026-02-28").1, a("600.00"));
    // Closing March and then re-closing February does not change anything.
    let _ = f.close("2026-03");
    let _ = f.close("2026-02");
    assert_eq!(f.accumulated(asset, "2026-03-31"), a("2000.00"));
    assert_eq!(f.tax_balance(asset, "2026-03-31").1, a("1200.00"));
}

#[test]
fn skipped_month_is_caught_up() {
    let mut f = fx();
    let asset = f.acquire("Сервер", json!({}), "36000", "2026-01-05", "2026-01-05");
    let _ = f.close("2026-02");
    // March not closed; April catches up: planned after 3 months 3 000 − 1 000 = 2 000.
    let _ = f.close("2026-04");
    assert_eq!(f.closing_amount("2026-04", asset), a("2000.00"));
    assert_eq!(f.closing_tax("2026-04", asset), a("1200.00"));
}

#[test]
fn intangible_asset_uses_154_and_133() {
    let mut f = fx();
    // 24 000 / 24 months = 1 000.00; tax group НМА 5 (not less than 2 years) 24 months.
    let asset = f.asset(
        "Програмний комплекс",
        json!({"account": "125", "taxGroup": "NMA5", "usefulLife": 24, "taxUsefulLife": 24}),
    );
    let receipt = f.receive("2026-01-10", &[(asset, "24000", "20")]);
    assert_eq!(
        f.t.entry_triples(receipt),
        vec![tr("154", "631", "24000.00"), tr("644", "631", "4800.00")]
    );
    let c = f.commission("2026-01-15", &[asset]);
    assert_eq!(f.t.entry_triples(c), vec![tr("125", "154", "24000.00")]);
    let _ = f.close("2026-02");
    assert_eq!(
        f.closing_entries("2026-02"),
        vec![tr("92", "133", "1000.00")]
    );
    assert_eq!(f.closing_tax("2026-02", asset), a("1000.00"));
    let e = &f.t.entries(f.closing_id("2026-02").unwrap())[0];
    assert!(
        e.entry
            .content
            .starts_with("Амортизація НМА «Програмний комплекс»")
    );
}

#[test]
fn opening_balances_continue_depreciation() {
    let mut f = fx();
    // Commissioned 15.06.2025, depreciation from July 2025: by 31.12.2025 six months were
    // accrued: 6 × 1 000 = 6 000 (accounting), 6 × 600 = 3 600 (tax).
    let asset = f.asset("Сервер", json!({}));
    let opening = f.t.post_doc(
        "assets.opening",
        f.org,
        "2025-12-31",
        json!({}),
        json!({"assets": [{"asset": asset, "commissionedOn": "2025-06-15", "cost": "36000",
                            "accumulated": "6000", "taxAccumulated": "3600"}]}),
    );
    assert_eq!(
        f.t.entry_triples(opening),
        vec![tr("104", "00", "36000.00"), tr("00", "131", "6000.00")]
    );
    assert_eq!(
        f.tax_balance(asset, "2025-12-31"),
        (a("36000.00"), a("3600.00"))
    );
    assert_eq!(f.in_use(asset, "2025-12-31"), 1);
    // January 2026 is month 7: planned 7 000 − 6 000 = 1 000; tax 4 200 − 3 600 = 600.
    let _ = f.close("2026-01");
    assert_eq!(f.closing_amount("2026-01", asset), a("1000.00"));
    assert_eq!(f.closing_tax("2026-01", asset), a("600.00"));
}

#[test]
fn opening_balances_behind_the_plan_are_not_caught_up() {
    let mut f = fx();
    // Only 5 000 is entered for 6 months of use. The accumulated depreciation in the opening
    // balances is a historical fact: January gets 36 000 / 36 = 1 000, not 7 000 − 5 000 = 2 000.
    let asset = f.asset("Сервер", json!({}));
    f.t.post_doc(
        "assets.opening",
        f.org,
        "2025-12-31",
        json!({}),
        json!({"assets": [{"asset": asset, "commissionedOn": "2025-06-15", "cost": "36000",
                            "accumulated": "5000", "taxCost": "36000", "taxAccumulated": "3600"}]}),
    );
    let _ = f.close("2026-01");
    assert_eq!(f.closing_amount("2026-01", asset), a("1000.00"));
}

#[test]
fn opening_balances_of_production_method_carry_output() {
    let mut f = fx();
    // (50 000 − 0) / 10 000 units = 5.00 per unit; 2 000 units used → 10 000 accrued.
    // February 2026: 500 units → cumulative 2 500 × 5 = 12 500 − 10 000 = 2 500.
    let asset = f.asset(
        "Комбайн",
        json!({"method": "PRODUCTION", "expectedOutput": "10000", "taxMethod": "STRAIGHT_LINE", "usefulLife": 60}),
    );
    f.t.post_doc(
        "assets.opening",
        f.org,
        "2026-01-31",
        json!({}),
        json!({"assets": [{"asset": asset, "commissionedOn": "2025-05-10", "cost": "50000",
                            "accumulated": "10000", "taxAccumulated": "6666.67", "output": "2000"}]}),
    );
    f.output("2026-02-20", asset, "500");
    let _ = f.close("2026-02");
    assert_eq!(f.closing_amount("2026-02", asset), a("2500.00"));
    // tax: month 9 (Jun 2025 … Feb 2026), planned 50 000 × 9 / 60 = 7 500 − 6 666.67 = 833.33
    assert_eq!(f.closing_tax("2026-02", asset), a("833.33"));
}

#[test]
fn opening_document_validation() {
    let mut f = fx();
    let asset = f.asset("Сервер", json!({}));
    let doc = f.t.doc_json(
        "assets.opening",
        f.org,
        "2025-12-31",
        json!({}),
        json!({"assets": [{"asset": asset, "commissionedOn": "2026-01-15", "cost": "1000",
                            "accumulated": "2000", "taxCost": "1000", "taxAccumulated": "-1", "output": "5"}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.code, 1001);
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    assert_eq!(
        fields,
        vec![
            "assets[0].accumulated",
            "assets[0].taxAccumulated",
            "assets[0].commissionedOn"
        ]
    );
    // Output for a non-production asset.
    let doc = f.t.doc_json(
        "assets.opening",
        f.org,
        "2025-12-31",
        json!({}),
        json!({"assets": [{"asset": asset, "commissionedOn": "2025-01-15", "cost": "30000", "output": "5"}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.data["messages"][0]["field"], "assets[0].output");
    // twice in use
    f.t.post_doc(
        "assets.opening",
        f.org,
        "2025-12-31",
        json!({}),
        json!({"assets": [{"asset": asset, "commissionedOn": "2025-01-15", "cost": "30000"}]}),
    );
    let doc = f.t.doc_json(
        "assets.opening",
        f.org,
        "2025-12-31",
        json!({}),
        json!({"assets": [{"asset": asset, "commissionedOn": "2025-01-15", "cost": "30000"}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert!(err.message.contains("уже обліковується в експлуатації"));
}

#[test]
fn diagnostics_for_capital_investments_and_unregistered_balances() {
    let mut f = fx();
    let laptop = f.asset("Ноутбук", json!({}));
    f.receive("2026-02-10", &[(laptop, "36000", "20")]);
    // Asset balance entered by the generic opening document: not registered as in use.
    let press = f.asset("Прес старий", json!({}));
    f.t.post_doc(
        "opening_balance",
        f.org,
        "2025-12-31",
        json!({}),
        json!({"accounts": [{"account": "104", "sub1": press, "dr": "50000"}]}),
    );
    let out = f.close("2026-02");
    assert!(!out.skipped);
    assert!(out.movements.is_empty());
    let capital = out
        .diagnostics
        .iter()
        .find(|d| d.code() == "assets.capital_not_commissioned")
        .unwrap();
    assert_eq!(capital.severity(), Severity::Warning);
    assert_eq!(
        capital.message,
        "На рахунку 152 обліковується 36 000,00 грн за «Ноутбук», не введених в експлуатацію"
    );
    assert_eq!(
        capital.link,
        Some(Link::Catalog {
            catalog_type: "fixed_asset".into(),
            id: laptop
        })
    );
    let unregistered = out
        .diagnostics
        .iter()
        .find(|d| d.code() == "assets.card_register_ledger_agree")
        .unwrap();
    assert_eq!(
        unregistered.message,
        "«Прес старий» має залишок 50 000,00 грн на рахунку 104, але не обліковується як введений в експлуатацію; амортизація не нараховується"
    );
    assert!(
        unregistered
            .fix
            .as_deref()
            .unwrap()
            .contains("Введення залишків необоротних активів")
    );
    // The preview of the step shows the same finding of the rule, under the rule code from the
    // registry (`Diagnostic::of_registered_finding`).
    let preview = f.t.ok(
        "assets.depreciation.preview",
        json!({"org": f.org, "period": "2026-02"}),
    );
    let shown = preview["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["code"] == "assets.card_register_ledger_agree")
        .unwrap();
    assert_eq!(shown["message"], unregistered.message.as_str());
    assert_eq!(shown["severity"], "WARNING");
}

#[test]
fn invalid_card_gives_an_error_diagnostic_and_other_assets_are_depreciated() {
    let mut f = fx();
    let good = f.acquire("Сервер", json!({}), "36000", "2026-01-05", "2026-01-05");
    let bad = f.acquire("Верстат", json!({}), "30000", "2026-01-05", "2026-01-05");
    // Damage the stored card bypassing validation (e.g. data imported by a script).
    engine::testing::unguarded(|| {
        f.t.conn.execute(
            "UPDATE pri_core_catalog_items SET data = json_remove(data, '$.usefulLife', '$.taxUsefulLife') WHERE id = ?1",
            [bad.to_string()],
        )
    })
    .unwrap();
    let out = f.close("2026-02");
    assert_eq!(f.closing_amount("2026-02", good), a("1000.00"));
    assert_eq!(f.closing_amount("2026-02", bad), Amount::ZERO);
    let e = out
        .diagnostics
        .iter()
        .find(|d| d.code() == "assets.card_invalid")
        .unwrap();
    assert_eq!(e.severity(), Severity::Error);
    assert!(e.message.starts_with("Амортизацію «Верстат» не нараховано: Картка необоротного активу «Верстат» заповнена некоректно"), "{}", e.message);
    assert!(out.has_errors());
}

/// The step writes each of its entries with the asset card in the first subconto of the credit; a
/// repeated closing subtracts them per asset. A step entry without it means a damaged database: the
/// calculation fails and names the entry instead of skipping it (skipping would count the step's
/// own amount as accumulated depreciation).
#[test]
fn an_entry_of_the_step_without_its_asset_fails_the_repeated_closing() {
    let mut f = fx();
    let asset = f.acquire("Сервер", json!({}), "36000", "2026-01-05", "2026-01-05");
    let _ = f.close("2026-02");
    assert_eq!(f.closing_amount("2026-02", asset), a("1000.00"));
    let changed = engine::testing::unguarded(|| {
        f.t.conn.execute(
            "UPDATE led_core_gl_entries SET cr_sub1 = 'зіпсовано' WHERE source = 'assets.depreciation'",
            [],
        )
    })
    .unwrap();
    assert!(changed > 0);
    let err = f.t.err(
        "assets.depreciation.preview",
        json!({"org": f.org, "period": "2026-02"}),
    );
    let text = format!("{} {}", err.message, err.data);
    assert!(
        text.contains("проводка кроку амортизації")
            && text.contains(
                "без картки необоротного активу в першій аналітиці кредиту («зіпсовано»)"
            ),
        "{text}"
    );
}

#[test]
fn unposting_commissioning_removes_the_asset_from_depreciation() {
    let mut f = fx();
    let asset = f.asset("Сервер", json!({}));
    f.receive("2026-01-05", &[(asset, "36000", "20")]);
    let c = f.commission("2026-01-10", &[asset]);
    let _ = f.close("2026-02");
    assert_eq!(f.closing_amount("2026-02", asset), a("1000.00"));
    f.t.ok("doc.unpost", json!({"id": c}));
    let out = f.close("2026-02");
    assert_eq!(f.closing_amount("2026-02", asset), Amount::ZERO);
    assert!(
        out.diagnostics
            .iter()
            .any(|d| d.code() == "assets.capital_not_commissioned")
    );
    assert_eq!(f.asset_net("152", asset, "2026-02-28"), a("36000.00"));
}

/// A card in a database written before the rule for its tax estimates (the tax term for Дія Сіті):
/// it is stored bypassing validation with the field `field` = `old` (JSON text). The next closing
/// rejects the card until it is saved again. Saving corrects the tax estimates from the first month
/// not yet depreciated and keeps the old ones in the history for the months closed before; those
/// months are reclosed by the old ones, with no error (a closed month that cannot be reclosed after
/// the fix would block every backdated correction and fail the dry run of `integrity.start`).
fn old_card_is_fixed_by_saving_it_and_earlier_months_still_reclose(
    field: &str,
    old: &str,
    code: &str,
) {
    let mut f = fx();
    let press = f.acquire(
        "Прес",
        json!({"usefulLife": 60, "residualValue": "12000"}),
        "120000",
        "2026-01-05",
        "2026-01-10",
    );
    f.close_range("2026-02", "2026-03");
    // (120 000 − 12 000) / 60
    assert_eq!(f.closing_tax("2026-03", press), a("1800.00"));
    let path = format!("$.{field}");
    engine::testing::unguarded(|| {
        f.t.conn.execute(
            "UPDATE pri_core_catalog_items SET data = json_set(data, ?2, json(?3)) WHERE id = ?1",
            rusqlite::params![press.to_string(), path, old],
        )
    })
    .unwrap();
    let apr = f.close("2026-04");
    assert!(
        apr.diagnostics.iter().any(|d| d.code() == code),
        "{:?}",
        apr.diagnostics
    );
    assert!(apr.has_errors());
    // The accountant clears the field, as the rejection message of the card says (a value stored
    // before the rule counts as typed by hand), and saves the card: from April the tax estimate
    // follows the rule.
    let item =
        f.t.ok("catalog.get", json!({"type": "fixed_asset", "id": press}));
    let mut data = item["data"].clone();
    data[field] = serde_json::Value::Null;
    f.t.ok(
        "catalog.save",
        json!({"type": "fixed_asset", "item": {"id": press, "name": item["name"], "data": data}}),
    );
    let apr = f.close("2026-04");
    assert!(!apr.has_errors(), "{:?}", apr.diagnostics);
    // (120 000 − 3 600 − 12 000) / (60 − 2)
    assert_eq!(f.closing_tax("2026-04", press), a("1800.00"));
    // A backdated correction reopens March: its revision is the old one, kept as history.
    let mar = f.close("2026-03");
    assert!(!mar.has_errors(), "{:?}", mar.diagnostics);
    assert_eq!(f.closing_amount("2026-03", press), a("1800.00"));
}

#[test]
fn old_card_with_another_tax_residual_value_earlier_months_still_reclose() {
    old_card_is_fixed_by_saving_it_and_earlier_months_still_reclose(
        "taxResidualValue",
        "\"0.00\"",
        "assets.tax_residual_not_lawful",
    );
}

#[test]
fn old_card_with_a_tax_term_below_the_minimum_earlier_months_still_reclose() {
    old_card_is_fixed_by_saving_it_and_earlier_months_still_reclose(
        "taxUsefulLife",
        "48",
        "assets.asset_tax_term_below_minimum",
    );
}

/// A card in a database written before the rule for the tax residual value, whose tax depreciation
/// was accrued with its own tax residual value (0 instead of the accounting 12 000): February and
/// March got 120 000 / 60 = 2 000,00 instead of 1 800,00 (stored bypassing the rules, as earlier
/// versions did). The accountant saves the card: from April the tax depreciation is the monthly
/// amount of the plan by the lawful estimates, (120 000 − 12 000) / 60 = 1 800,00. The program does
/// not catch up the 400,00 accrued above the plan in the months closed before; the accountant
/// corrects those periods by hand (ПКУ п. 50.1). A provisional decision, as with the opening
/// balances («місячна сума за планом», no catch-up). Variant (б), the rest over the rest of the
/// term, would give (120 000 − 4 000 − 12 000) / 58 = 1 793,10.
#[test]
fn old_card_corrected_takes_the_monthly_amount_of_the_plan_without_catching_up() {
    let mut f = fx();
    let press = f.acquire(
        "Прес",
        json!({"usefulLife": 60, "residualValue": "12000"}),
        "120000",
        "2026-01-05",
        "2026-01-10",
    );
    f.close_range("2026-02", "2026-03");
    let scaled = a("2000.00").try_to_scaled().unwrap();
    let closings: Vec<String> = ["2026-02", "2026-03"]
        .iter()
        .map(|p| f.closing_id(p).unwrap().to_string())
        .collect();
    engine::testing::unguarded(|| {
        f.t.conn.execute(
            "UPDATE pri_core_catalog_items SET data = json_set(data, '$.taxResidualValue', '0.00') WHERE id = ?1",
            rusqlite::params![press.to_string()],
        )?;
        for c in &closings {
            f.t.conn.execute(
                "UPDATE led_core_reg_movements SET r2 = ?3
                  WHERE register = 'assets.tax_depreciation' AND recorder_id = ?1 AND d1 = ?2 AND r2 > 0",
                rusqlite::params![c, press.to_string(), scaled],
            )?;
        }
        Ok::<_, rusqlite::Error>(())
    })
    .unwrap();
    // A database of an earlier version keeps its derived totals in step with its movements (an
    // upgrade rebuilds them), so the monthly totals of the tax register follow the edit.
    engine::storage::tiers::rebuild_all(&f.t.app, &mut f.t.conn).unwrap();
    // 2 × 2 000 accrued by the old card
    assert_eq!(f.tax_balance(press, "2026-03-31").1, a("4000.00"));
    // The accountant clears the tax residual value, as the rejection message of the card says (a
    // value stored by an earlier version counts as typed by hand).
    let item =
        f.t.ok("catalog.get", json!({"type": "fixed_asset", "id": press}));
    let mut data = item["data"].clone();
    data["taxResidualValue"] = serde_json::Value::Null;
    let saved = f.t.ok(
        "catalog.save",
        json!({"type": "fixed_asset", "item": {"id": press, "name": item["name"], "data": data}}),
    );
    // The accountant is told that the closed months are not recalculated (ПКУ п. 50.1).
    let warnings = saved["warnings"].to_string();
    assert!(warnings.contains("п. 50.1 ПКУ"), "{warnings}");
    let apr = f.close("2026-04");
    assert!(!apr.has_errors(), "{:?}", apr.diagnostics);
    // The plan by the lawful estimates: (120 000 − 12 000) × 3 / 60 − (120 000 − 12 000) × 2 / 60.
    assert_eq!(f.closing_tax("2026-04", press), a("1800.00"));
    let _ = f.close("2026-05");
    assert_eq!(f.closing_tax("2026-05", press), a("1800.00"));
    // 4 000 + 2 × 1 800: the 400 above the plan stays (no catch-up).
    assert_eq!(f.tax_balance(press, "2026-05-31").1, a("7600.00"));
}

/// The advice that comes with the correction: «якщо декларацію ще не подано — відкрийте ці місяці,
/// запишіть картку знову й закрийте їх повторно». The old card (tax residual value 0 instead of
/// 12 000) accrued 120 000 / 60 = 2 000,00 in February and March; once saved, it is corrected from
/// April. The accountant reopens March and saves the card again with no change: the correction
/// moves to March, and March and April are closed by the lawful plan, (120 000 − 12 000) / 60 =
/// 1 800,00 each, with no catch-up of February's 200,00.
#[test]
fn old_card_corrected_then_a_month_reopened_the_correction_moves_to_it() {
    let mut f = fx();
    let press = f.acquire(
        "Прес",
        json!({"usefulLife": 60, "residualValue": "12000"}),
        "120000",
        "2026-01-05",
        "2026-01-10",
    );
    f.close_range("2026-02", "2026-03");
    let scaled = a("2000.00").try_to_scaled().unwrap();
    let closings: Vec<String> = ["2026-02", "2026-03"]
        .iter()
        .map(|p| f.closing_id(p).unwrap().to_string())
        .collect();
    engine::testing::unguarded(|| {
        f.t.conn.execute(
            "UPDATE pri_core_catalog_items SET data = json_set(data, '$.taxResidualValue', '0.00') WHERE id = ?1",
            rusqlite::params![press.to_string()],
        )?;
        for c in &closings {
            f.t.conn.execute(
                "UPDATE led_core_reg_movements SET r2 = ?3
                  WHERE register = 'assets.tax_depreciation' AND recorder_id = ?1 AND d1 = ?2 AND r2 > 0",
                rusqlite::params![c, press.to_string(), scaled],
            )?;
        }
        Ok::<_, rusqlite::Error>(())
    })
    .unwrap();
    // A database of an earlier version keeps its derived totals in step with its movements (an
    // upgrade rebuilds them), so the monthly totals of the tax register follow the edit.
    engine::storage::tiers::rebuild_all(&f.t.app, &mut f.t.conn).unwrap();
    // The accountant clears the tax residual value, as the rejection message of the card says (a
    // value stored by an earlier version counts as typed by hand).
    let save = |f: &mut Fx| {
        let item =
            f.t.ok("catalog.get", json!({"type": "fixed_asset", "id": press}));
        let mut data = item["data"].clone();
        data["taxResidualValue"] = serde_json::Value::Null;
        f.t.ok(
            "catalog.save",
            json!({"type": "fixed_asset", "item": {"id": press, "name": item["name"], "data": data}}),
        )
    };
    let saved = save(&mut f);
    assert_eq!(
        saved["data"]["estimateHistory"][1]["validFrom"],
        "2026-04-01"
    );
    f.reopen("2026-03");
    // 2 000 of February only
    assert_eq!(f.tax_balance(press, "2026-03-31").1, a("2000.00"));
    let saved = save(&mut f);
    assert_eq!(
        saved["data"]["estimateHistory"][1]["validFrom"],
        "2026-03-01"
    );
    let mar = f.close("2026-03");
    assert!(!mar.has_errors(), "{:?}", mar.diagnostics);
    assert_eq!(f.closing_tax("2026-03", press), a("1800.00"));
    let _ = f.close("2026-04");
    assert_eq!(f.closing_tax("2026-04", press), a("1800.00"));
    // 2 000 + 2 × 1 800
    assert_eq!(f.tax_balance(press, "2026-04-30").1, a("5600.00"));
}

/// The asset reports name a card that cannot be read (a damaged database): a list, movement or
/// sheet without the asset would silently show a wrong total.
#[test]
fn a_damaged_card_is_the_error_of_the_reports_not_a_missing_row() {
    let mut f = fx();
    f.acquire("Сервер", json!({}), "36000", "2026-01-05", "2026-01-05");
    let bad = f.acquire("Верстат", json!({}), "30000", "2026-01-05", "2026-01-05");
    let _ = f.close("2026-02");
    let run = |f: &mut crate::common::Fx, code: &str, params: Value| {
        f.t.call("report.run", json!({"code": code, "params": params}))
    };
    let (month, day) = (
        json!({"org": f.org, "from": "2026-02-01", "to": "2026-02-28"}),
        json!({"org": f.org, "date": "2026-02-28"}),
    );
    let reports = [
        ("assets.list", day),
        ("assets.movement", month.clone()),
        ("assets.depreciation_sheet", month),
    ];
    for (code, params) in &reports {
        assert!(run(&mut f, code, params.clone()).is_ok(), "{code}");
    }
    engine::testing::unguarded(|| {
        f.t.conn.execute(
            "UPDATE pri_core_catalog_items SET data = json_remove(data, '$.usefulLife', '$.taxUsefulLife') WHERE id = ?1",
            [bad.to_string()],
        )
    })
    .unwrap();
    for (code, params) in reports {
        let err = run(&mut f, code, params).expect_err(code);
        let text = format!("{} {}", err.message, err.data);
        assert!(text.contains("«Верстат»"), "{code}: {text}");
    }
}
