//! The rules of the module that the public API cannot break:
//! a defect of a document is imitated by a row written on its behalf through the write API.

use crate::common::*;
use engine::prelude::*;
use pretty_assertions::assert_eq;

/// The violations and findings of `integrity.start` of a rule.
fn of_rule(f: &mut Fx, code: &str) -> Vec<Value> {
    let r = f.t.ok("integrity.start", json!({}));
    r["violations"]
        .as_array()
        .into_iter()
        .chain(r["findings"].as_array())
        .flatten()
        .filter(|v| v["code"] == code || v["rule"] == code)
        .cloned()
        .collect()
}

/// The violation case of `assets.disposal_clears_balances`: the liquidation of the server (cost
/// 36 000,00, accumulated 2 000,00) writes off both (Дт 131 Кт 104 2 000,00, Дт 976 Кт 104
/// 34 000,00), and the rule is silent. A posting of the same document that left 1 000,00 on 104 (a
/// program defect) is a violation with the rule's outcome.
#[test]
fn a_disposal_that_leaves_the_cost_of_the_asset_is_reported() {
    let mut f = fx();
    let asset = f.acquire("Сервер", json!({}), "36000", "2026-01-05", "2026-01-15");
    f.close_range("2026-02", "2026-03");
    let id = f.t.post_doc(
        "assets.disposal",
        f.org,
        "2026-04-05",
        json!({"kind": "LIQUIDATION", "accrueDepreciation": false, "reason": "Акт списання №3"}),
        json!({"assets": [{"asset": asset}]}),
    );
    assert!(of_rule(&mut f, "assets.disposal_clears_balances").is_empty());
    let org = f.org;
    f.t.write(|ctx| {
        let doc = ctx.document(&id)?;
        let recorder = engine::testing::recorder(engine::typed::AnyDocRef(id), org, doc.moment());
        let chart = ctx.read().chart()?;
        engine::testing::raw(ctx).insert_gl_entry(
            &recorder,
            "test_defect",
            &GlEntry::new("104", "976", Amount::from_int(1000)).dr_subs([asset]),
            &chart,
        )?;
        Ok(())
    });
    let found = of_rule(&mut f, "assets.disposal_clears_balances");
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(
        found[0]["message"]
            .as_str()
            .unwrap()
            .contains("після документа вибуття має залишки: первісна вартість 1 000,00 грн"),
        "{found:#?}"
    );
}

/// The violation case of `assets.held_for_sale_tax_frozen`: the server (cost 36 000,00, 2 × 600,00
/// of tax depreciation) is reclassified as held for sale on 10.04.2026 without April's depreciation
/// (Дт 286 Кт 104 34 000,00). The register keeps the tax cost and tax depreciation and takes
/// 34 000,00 as the second sum, and the rule is silent, also after the sale. A May tax depreciation
/// written for it (a program defect: closing depreciates only assets in use) is a violation.
#[test]
fn a_tax_depreciation_of_an_asset_held_for_sale_is_reported() {
    use engine::typed::RegisterRecord;
    use mod_assets::registers::{TaxOp, TaxRecord};
    let mut f = fx();
    let asset = f.acquire("Сервер", json!({}), "36000", "2026-01-05", "2026-01-15");
    f.close_range("2026-02", "2026-03");
    let id = f.t.post_doc(
        "assets.held_for_sale",
        f.org,
        "2026-04-10",
        json!({"accrueDepreciation": false}),
        json!({"assets": [{"asset": asset}]}),
    );
    f.close_range("2026-04", "2026-05");
    assert!(of_rule(&mut f, "assets.held_for_sale_tax_frozen").is_empty());
    let org = f.org;
    f.t.write(|ctx| {
        let on = kernel::parse_date("2026-05-31").unwrap();
        let recorder = engine::testing::recorder(
            engine::typed::AnyDocRef(id),
            org,
            kernel::Moment::end_of(on),
        );
        engine::testing::raw(ctx).insert_movement(
            &recorder,
            "test_defect",
            &TaxRecord::accrual(
                engine::typed::Ref::new(asset),
                TaxOp::Accrual,
                Amount::from_int(600),
            )
            .receipt(),
        )?;
        Ok(())
    });
    let found = of_rule(&mut f, "assets.held_for_sale_tax_frozen");
    assert_eq!(found.len(), 1, "{found:#?}");
    let message = found[0]["message"].as_str().unwrap();
    assert!(
        message.contains("рухів після переведення 1")
            && message.contains("34 000,00 грн замість перенесених на 286 34 000,00 грн"),
        "{found:#?}"
    );
}

/// The legal path of `assets.held_for_sale_tax_frozen`: the sale from 286 takes out both sums,
/// leaving nothing for this rule or for `assets.disposal_clears_balances`.
#[test]
fn the_sale_from_286_leaves_no_second_sum() {
    let mut f = fx();
    let asset = f.acquire("Сервер", json!({}), "36000", "2026-01-05", "2026-01-15");
    f.close_range("2026-02", "2026-03");
    f.t.post_doc(
        "assets.held_for_sale",
        f.org,
        "2026-04-10",
        json!({"accrueDepreciation": false}),
        json!({"assets": [{"asset": asset}]}),
    );
    f.t.post_doc(
        "assets.disposal",
        f.org,
        "2026-06-05",
        json!({"kind": "LIQUIDATION", "reason": "Акт списання №4", "vatExemption": "DISMANTLING_DOC", "exemptionDocDate": "2026-12-31", "exemptionDocNumber": "1"}),
        json!({"assets": [{"asset": asset}]}),
    );
    assert!(of_rule(&mut f, "assets.held_for_sale_tax_frozen").is_empty());
    assert!(of_rule(&mut f, "assets.disposal_clears_balances").is_empty());
}
