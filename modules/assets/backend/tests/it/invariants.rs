//! Invariants over the whole life of an asset (proptest through the real documents and the
//! closing step): depreciation reaches exactly cost − residual in accounting and in tax
//! accounting, never goes below the residual value, a repeated closing changes nothing, and
//! disposal clears every balance of the asset.

use crate::common::*;
use engine::prelude::*;
use proptest::prelude::*;

fn method_strategy() -> impl Strategy<Value = (&'static str, u32)> {
    prop_oneof![
        // A fixed asset serves more than a year (НП(С)БО 7 п. 4): 13 months at least.
        (Just("STRAIGHT_LINE"), 13u32..=24),
        (
            Just("REDUCING_BALANCE"),
            prop_oneof![Just(24u32), Just(36u32)]
        ),
        (
            Just("ACCELERATED_REDUCING"),
            prop_oneof![Just(24u32), Just(36u32)]
        ),
        (Just("CUMULATIVE"), prop_oneof![Just(24u32), Just(36u32)]),
    ]
}

/// `default` cases; `PROPTEST_CASES` runs more (a literal `cases` would ignore it).
fn cases(default: u32) -> u32 {
    std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases(10)))]

    #[test]
    fn whole_life_of_an_asset(
        cost_cents in 2_000_001i64..20_000_000,
        residual_pct in 1i64..20,
        (method, life) in method_strategy(),
        tax_method in prop_oneof![Just("STRAIGHT_LINE"), Just("CUMULATIVE")],
        reclose in 0usize..24,
    ) {
        let mut f = fx();
        let cost = Amount::from_scaled(cost_cents);
        let residual = Amount::from_scaled(cost_cents * residual_pct / 100);
        let asset = f.asset("Обладнання", json!({
            "method": method, "usefulLife": life, "residualValue": residual,
            // The lawful tax useful life of group 4.1: max(life, 24) (ПКУ пп. 138.3.3).
            "taxGroup": "4.1", "taxMethod": tax_method, "taxUsefulLife": life.max(24),
        }));
        f.receive("2026-01-05", &[(asset, &cost.to_string(), "20")]);
        f.commission("2026-01-20", &[asset]);
        let first: Period = "2026-02".parse().unwrap();
        let months = life.max(24) + 2;
        let mut prev = Amount::ZERO;
        for k in 0..months {
            let p = first.add_months(k as i32);
            let _ = f.close(&p.to_string());
            let acc = f.accumulated(asset, &p.last_day().to_string());
            prop_assert!(acc >= prev, "accumulated depreciation never decreases");
            prop_assert!(cost - acc >= residual, "book value never below residual");
            let (tax_cost, tax_acc) = f.tax_balance(asset, &p.last_day().to_string());
            prop_assert_eq!(tax_cost, cost);
            prop_assert!(tax_cost - tax_acc >= residual);
            prev = acc;
        }
        let end = first.add_months(months as i32 - 1).last_day().to_string();
        prop_assert_eq!(f.accumulated(asset, &end), cost - residual);
        prop_assert_eq!(f.tax_balance(asset, &end).1, cost - residual);
        // Re-closing any month changes nothing.
        let p = first.add_months((reclose as u32 % months) as i32);
        let _ = f.close(&p.to_string());
        prop_assert_eq!(f.accumulated(asset, &end), cost - residual);
        prop_assert_eq!(f.tax_balance(asset, &end).1, cost - residual);
        // disposal clears the asset
        let after = first.add_months(months as i32).first_day().to_string();
        f.t.post_doc("assets.disposal", f.org, &after, json!({"kind": "LIQUIDATION", "vatExemption": "DISMANTLING_DOC", "exemptionDocDate": "2026-12-31", "exemptionDocNumber": "1"}),
                     json!({"assets": [{"asset": asset}]}));
        prop_assert_eq!(f.asset_net("104", asset, &after), Amount::ZERO);
        prop_assert_eq!(f.accumulated(asset, &after), Amount::ZERO);
        prop_assert_eq!(f.tax_balance(asset, &after), (Amount::ZERO, Amount::ZERO));
        // The residual value went to 976.
        prop_assert_eq!(f.t.net(f.org, "976", &after), residual);
    }
}

/// Reclassification to held for sale in any month of use, a sale some months later: the
/// carrying amount at the reclassification is kept on 286 untouched by the closings, the
/// sale expenses exactly that amount on 943, and accounting and tax expenses over the whole
/// life both equal the cost.
#[expect(
    clippy::too_many_arguments,
    reason = "the generated inputs of the property, one argument each as the proptest names them"
)]
fn held_for_sale(
    cost_cents: i64,
    residual_pct: i64,
    method: &str,
    life: u32,
    held_after: u32,
    wait: u32,
    accrue: bool,
    price_cents: i64,
) -> std::result::Result<(), TestCaseError> {
    let mut f = fx();
    let cost = Amount::from_scaled(cost_cents);
    let residual = Amount::from_scaled(cost_cents * residual_pct / 100);
    let asset = f.asset(
        "Обладнання",
        json!({
            "method": method, "usefulLife": life, "residualValue": residual,
            "taxGroup": "4.1", "taxMethod": "STRAIGHT_LINE", "taxUsefulLife": life.max(24),
        }),
    );
    f.receive("2026-01-05", &[(asset, &cost.to_string(), "20")]);
    f.commission("2026-01-20", &[asset]);
    let first: Period = "2026-02".parse().unwrap();
    let decision = first.add_months(held_after as i32);
    for p in first.through(decision.add_months(-1)) {
        let _ = f.close(&p.to_string());
    }
    let on = format!("{decision}-10");
    let before = f.accumulated(asset, &format!("{decision}-09"));
    let doc = f.t.post_doc(
        "assets.held_for_sale",
        f.org,
        &on,
        json!({"accrueDepreciation": accrue}),
        json!({"assets": [{"asset": asset}]}),
    );
    // The month's depreciation accrued by the reclassification (only when asked for).
    let month: Amount =
        f.t.entries(doc)
            .iter()
            .filter(|e| e.entry.cr == "131" && !e.entry.dr.starts_with("13"))
            .map(|e| e.entry.amount)
            .sum();
    if !accrue {
        prop_assert_eq!(month, Amount::ZERO);
    }
    let held = f.asset_net("286", asset, &on);
    prop_assert_eq!(held, cost - before - month);
    prop_assert!(held >= residual, "never below the residual value");
    prop_assert_eq!(f.asset_net("104", asset, &on), Amount::ZERO);
    prop_assert_eq!(f.accumulated(asset, &on), Amount::ZERO);
    let tax_at_decision = f.tax_balance(asset, &on);
    // The reclassification writes nothing off the tax register, and its month has no differences of
    // the residual value: they wait for the disposal from 286.
    prop_assert_eq!(tax_at_decision.0, cost);
    let d = f.t.ok(
        "assets.taxDifferences.get",
        json!({"org": f.org, "from": format!("{decision}-01"), "to": decision.last_day().to_string()}),
    );
    prop_assert_eq!(&d["disposedBookValue"], "0.00");
    prop_assert_eq!(&d["disposedTaxBookValue"], "0.00");
    // The closings until the sale change nothing.
    let sale_month = decision.add_months(wait as i32);
    for p in decision.through(sale_month) {
        let _ = f.close(&p.to_string());
        let end = p.last_day().to_string();
        prop_assert_eq!(f.asset_net("286", asset, &end), held);
        prop_assert_eq!(f.closing_amount(&p.to_string(), asset), Amount::ZERO);
        prop_assert_eq!(f.tax_balance(asset, &end), tax_at_decision);
    }
    let sold_on = sale_month.last_day().to_string();
    let price = Amount::from_scaled(price_cents);
    let sale = f.t.post_doc(
        "assets.disposal",
        f.org,
        &sold_on,
        json!({"kind": "SALE", "counterparty": f.buyer, "contract": f.sale}),
        json!({"assets": [{"asset": asset, "amount": price, "vatRate": "20"}]}),
    );
    let to_943: Amount =
        f.t.entries(sale)
            .iter()
            .filter(|e| e.entry.dr == "943" && e.entry.cr == "286")
            .map(|e| e.entry.amount)
            .sum();
    prop_assert_eq!(to_943, held);
    prop_assert_eq!(f.asset_net("286", asset, &sold_on), Amount::ZERO);
    prop_assert_eq!(f.tax_balance(asset, &sold_on), (Amount::ZERO, Amount::ZERO));
    // Whole life: depreciation + residual value = cost in accounting and in tax accounting.
    let d = f.t.ok(
        "assets.taxDifferences.get",
        json!({"org": f.org, "from": "2026-01-01", "to": sold_on}),
    );
    let amt = |k: &str| -> Amount { d[k].as_str().unwrap().parse().unwrap() };
    prop_assert_eq!(amt("increase"), cost);
    prop_assert_eq!(amt("decrease"), cost);
    prop_assert_eq!(amt("disposedBookValue"), held);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases(12)))]

    #[test]
    fn held_for_sale_keeps_the_carrying_amount_until_the_sale(
        cost_cents in 2_000_001i64..50_000_000,
        residual_pct in 1i64..20,
        (method, life) in method_strategy(),
        held_after in 0u32..30,
        wait in 0u32..5,
        accrue in any::<bool>(),
        price_cents in 0i64..60_000_000,
    ) {
        held_for_sale(cost_cents, residual_pct, method, life, held_after, wait, accrue, price_cents)?;
    }
}

/// The input that a proptest seed shrank to (`tests/proptest-regressions/invariants.txt`): straight
/// line over 1 month, residual value 1%, held for sale in the first month of use without accruing
/// that month, sold the same month for 23,57. The seed had a cost of 12 000,00 and the method
/// `straight_line`, but the commissioning rejects an object within the cost limit of the accounting
/// policy (20 000,00, an МНМА on 112) and the method codes are `UPPER_SNAKE_CASE`, so the test
/// takes the lowest cost that the generator gives.
#[test]
fn regression_held_for_sale_in_the_first_month_of_a_one_month_life() {
    // The seed had a useful life of 1 month, but under the rules of the lawful estimates the
    // shortest a fixed asset may have is 13 months (НП(С)БО 7 п. 4). The first month of use is the
    // same edge.
    held_for_sale(2_000_001, 1, "STRAIGHT_LINE", 13, 0, 0, false, 2357).unwrap();
}
