//! Reports `inventory.stock_balance` and `inventory.stock_card` with drill-down, and the closing step
//! `inventory.costing_check`.

use crate::common::{Fx, a, fx, fx_with, id_of};
use engine::prelude::*;
use engine::testing::date;
use pretty_assertions::assert_eq;

/// Sugar 10 × 10 + 10 × 12 and salt 20 × 3 at W1; 12 sugar moved to W2 on 10.01 (124.00);
/// 2 sugar sold at W2 on 12.01 (2 × 10 = 20.00).
fn scenario() -> (Fx, Id, Id, Id) {
    let mut f = fx();
    let (w1, w2, sugar, salt) = (f.wh1, f.wh2, f.sugar, f.salt);
    let r1 = f.receipt("2026-01-05", w1, sugar, "10", "100");
    let r2 = f.receipt("2026-01-06", w1, sugar, "10", "120");
    f.receipt("2026-01-05", w1, salt, "20", "60");
    let t = f.transfer("2026-01-10", w1, w2, sugar, "12");
    f.sale("2026-01-12", w2, sugar, "2");
    (f, r1, r2, t)
}

#[test]
fn stock_balance_by_warehouse_and_item() {
    let (mut f, _, _, _) = scenario();
    let r = f.t.report(
        "inventory.stock_balance",
        json!({"org": f.org, "date": "2026-01-31"}),
    );
    assert_eq!(r.title, "Залишки товарів");
    assert_eq!(r.subtitle, "на 31.01.2026");
    assert_eq!(r.rows.len(), 2);
    let w1 = &r.rows[0];
    assert_eq!(w1.cells["name"], "Основний склад");
    assert_eq!(w1.style, RowStyle::Group);
    // Salt 60.00 + sugar 8 × 12 = 96.00 → 156.00.
    assert_eq!(w1.amount_of("amount"), a("156"));
    assert_eq!(w1.children[0].cells["name"], "Сіль");
    assert_eq!(w1.children[0].cells["qty"], "20.000");
    assert_eq!(w1.children[0].cells["price"], "3.0000");
    assert_eq!(w1.children[1].cells["name"], "Цукор");
    assert_eq!(w1.children[1].amount_of("amount"), a("96"));
    assert!(!w1.children[1].cells["unit"].as_str().unwrap().is_empty());
    let w2 = &r.rows[1];
    assert_eq!(w2.cells["name"], "Склад №2");
    // 8 × 10 + 2 × 12 = 104.00 → 10.4000 per unit
    assert_eq!(w2.children[0].amount_of("amount"), a("104"));
    assert_eq!(w2.children[0].cells["price"], "10.4000");
    // 100 + 120 + 60 − 20 = 260.00
    assert_eq!(r.total("amount"), a("260"));
    // drill-down: item → stock card of the year up to the date
    match &w2.children[0].drill["amount"] {
        Drill::Report { code, params } => {
            assert_eq!(code, "inventory.stock_card");
            assert_eq!(params["from"], "2026-01-01");
            assert_eq!(params["to"], "2026-01-31");
            assert_eq!(params["warehouse"], json!(f.wh2));
            assert_eq!(params["item"], json!(f.sugar));
        }
        other => panic!("unexpected drill {other:?}"),
    }
    match &w1.drill["amount"] {
        Drill::Report { code, params } => {
            assert_eq!(code, "inventory.stock_card");
            assert_eq!(params["warehouse"], json!(f.wh1));
            assert!(params.get("item").is_none());
        }
        other => panic!("unexpected drill {other:?}"),
    }
    // filters
    let r = f.t.report(
        "inventory.stock_balance",
        json!({"org": f.org, "date": "2026-01-31", "warehouse": f.wh2}),
    );
    assert_eq!(r.rows.len(), 1);
    assert_eq!(r.total("amount"), a("104"));
    let r = f.t.report(
        "inventory.stock_balance",
        json!({"org": f.org, "date": "2026-01-31", "item": f.salt}),
    );
    assert_eq!(r.total("amount"), a("60"));
    // On an earlier date: before the transfer and the sale.
    let r = f.t.report(
        "inventory.stock_balance",
        json!({"org": f.org, "date": "2026-01-09"}),
    );
    assert_eq!(r.rows.len(), 1);
    assert_eq!(r.total("amount"), a("280"));
}

#[test]
fn stock_balance_by_batch_drills_to_the_batch_document() {
    let (mut f, r1, r2, _) = scenario();
    let r = f.t.report(
        "inventory.stock_balance",
        json!({"org": f.org, "date": "2026-01-31", "warehouse": f.wh2, "byBatch": true}),
    );
    let sugar = &r.rows[0].children[0];
    assert_eq!(sugar.children.len(), 2);
    let (b1, b2) = (&sugar.children[0], &sugar.children[1]);
    assert_eq!(b1.level, 2);
    assert_eq!(
        b1.cells["name"],
        "Тестове надходження ТН-000001 від 05.01.2026"
    );
    // 8 left of the 05.01 batch (80.00), 2 of the 06.01 batch (24.00)
    assert_eq!(
        (b1.amount_of("amount"), b2.amount_of("amount")),
        (a("80"), a("24"))
    );
    assert_eq!(b1.drill["name"], Drill::document(r1));
    assert_eq!(b2.drill["name"], Drill::document(r2));
}

#[test]
fn stock_card_with_running_balance() {
    let (mut f, _, _, t) = scenario();
    let r = f.t.report(
        "inventory.stock_card",
        json!({"org": f.org, "from": "2026-01-01", "to": "2026-01-31",
               "warehouse": f.wh2, "item": f.sugar}),
    );
    assert_eq!(r.title, "Картка складського обліку");
    assert_eq!(r.subtitle, "01.01.2026–31.01.2026, Склад №2, Цукор");
    let keys: Vec<&str> = r.columns.iter().map(|c| c.key.as_str()).collect();
    assert_eq!(
        keys,
        vec![
            "date",
            "document",
            "inQty",
            "inAmount",
            "outQty",
            "outAmount",
            "balQty",
            "balAmount"
        ]
    );
    assert_eq!(r.rows.len(), 4);
    assert_eq!(r.rows[0].cells["document"], "Залишок на початок періоду");
    // The remainder is a state: a zero opening balance reads «0» / «0,00».
    assert_eq!(
        r.rows[0].cells["balQty"],
        json!("0.000"),
        "zero opening balance is shown"
    );
    assert_eq!(r.rows[0].cells["balAmount"], json!("0.00"));
    let tr = &r.rows[1];
    assert_eq!(tr.cells["date"], "2026-01-10");
    assert_eq!(
        tr.cells["document"],
        "Переміщення товарів ПМ-000001 від 10.01.2026"
    );
    assert_eq!(tr.amount_of("inAmount"), a("124"));
    assert_eq!(tr.amount_of("balAmount"), a("124"));
    assert_eq!(tr.drill["document"], Drill::document(t));
    let sale = &r.rows[2];
    assert_eq!(sale.amount_of("outAmount"), a("20"));
    // 124 − 20 = 104.00
    assert_eq!(sale.amount_of("balAmount"), a("104"));
    assert_eq!(r.rows[3].style, RowStyle::Total);
    assert_eq!(r.total("inAmount"), a("124"));
    assert_eq!(r.total("outAmount"), a("20"));
    assert_eq!(r.total("balAmount"), a("104"));
    assert_eq!(r.totals["balQty"], "10.000");

    // The whole W1 from 07.01: opening 40 units (sugar 20 + salt 20) for 280.00.
    let r = f.t.report(
        "inventory.stock_card",
        json!({"org": f.org, "from": "2026-01-07", "to": "2026-01-31", "warehouse": f.wh1}),
    );
    assert!(r.columns.iter().any(|c| c.key == "item"));
    assert_eq!(r.rows[0].amount_of("balAmount"), a("280"));
    assert_eq!(r.rows[1].cells["item"], "Цукор");
    assert_eq!(r.rows[1].amount_of("outAmount"), a("124"));
    // 280 − 124 = 156.00
    assert_eq!(r.total("balAmount"), a("156"));
}

#[test]
fn report_parameter_errors() {
    let (mut f, _, _, _) = scenario();
    let err = f.t.err(
        "report.run",
        json!({"code": "inventory.stock_balance", "params": {"org": f.org}}),
    );
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "date");
    let err = f.t.err(
        "report.run",
        json!({"code": "inventory.stock_card", "params": {"org": f.org, "from": "2026-02-01", "to": "2026-01-01"}}),
    );
    assert_eq!(err.data["messages"][0]["field"], "from");
    let reports = f.t.ok("meta.reports", json!({}));
    let codes: Vec<&str> = reports
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["module"] == "inventory")
        .map(|r| r["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        codes,
        vec![
            "inventory.stock_balance",
            "inventory.stock_card",
            "inventory.writedowns"
        ]
    );
}

fn run_step(f: &mut Fx, period: &str) -> StepOutcome {
    let org = f.org;
    let period: Period = period.parse().unwrap();
    f.t.write(|ctx| {
        let steps = ctx.app().closing_steps().to_vec();
        let step = steps
            .iter()
            .find(|s| s.code() == "inventory.costing_check")
            .unwrap();
        engine::testing::run_closing_step(ctx, step.as_ref(), &org, period)
    })
}

fn codes(o: &StepOutcome) -> Vec<&str> {
    o.diagnostics.iter().map(|d| d.code()).collect()
}

#[test]
fn closing_step_is_registered_and_reports_a_clean_month() {
    let (mut f, _, _, _) = scenario();
    let steps = f.t.ok("meta.closingSteps", json!({}));
    // The steps of the module (the core adds the revaluation of monetary items, `engine::fx`).
    let steps: Vec<Value> = steps
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["module"] != "engine")
        .cloned()
        .collect();
    assert_eq!(
        json!(steps),
        json!([{"code": "inventory.costing_check", "label": "Собівартість і перевірка залишків", "order": 30, "scope": "EVERY_MONTH",
                "module": "inventory", "postsTo": [], "yearProcessors": ["inventory.costing.check"]},
               {"code": "inventory.nrv_writedown", "label": "Уцінка запасів до чистої вартості реалізації",
                "order": 43, "scope": "EVERY_MONTH", "module": "inventory", "postsTo": []}])
    );
    let out = run_step(&mut f, "2026-01");
    assert_eq!(codes(&out), vec!["inventory.costing_ok"]);
    assert_eq!(out.diagnostics[0].severity(), Severity::Info);
    assert!(out.movements.is_empty());
}

#[test]
fn closing_step_finalizes_a_stale_cost() {
    let mut f = fx();
    f.receipt("2026-01-10", f.wh1, f.sugar, "1", "10");
    f.receipt("2026-01-11", f.wh1, f.sugar, "1", "20");
    let s = f.sale("2026-01-20", f.wh1, f.sugar, "1");
    // The policy record is replaced without the engine API, so no recalculation ran.
    let org = f.org;
    f.t.write(|ctx| {
        let mut policy = AccountingPolicy::default();
        policy.inventory_method = InventoryMethod::Average;
        engine::testing::raw(ctx).set_core_info(
            engine::info::ACCOUNTING_POLICY,
            Some(&org),
            engine::testing::date("2026-01-01"),
            &[],
            serde_json::to_value(&policy)?,
        )
    });
    assert_eq!(f.cost(s), a("10"));
    let out = run_step(&mut f, "2026-01");
    // The step writes the final cost without a notice: no path of the program leaves a stale cost,
    // and the rule `inventory.costing.incremental_equals_full` checks for one.
    assert_eq!(codes(&out), vec!["inventory.costing_ok"]);
    // (10 + 20) / 2
    assert_eq!(f.cost(s), a("15"));
    f.assert_verified();
}

/// The same stale cost, refined by the step inside a real closing run (the orchestrator opens the
/// step's scope around `run`). The rows of the costing calculator that the step rewrites on the
/// sales recorders are judged as rows of the calculator `inventory.costing` (its source, registers
/// and accounts), not as rows the step wrote itself (`engine.step_writes_outcome`); the month
/// closes and the refined cost stays.
#[test]
fn closing_run_refines_a_stale_cost_under_the_scope_of_the_calculator() {
    let mut f = fx();
    f.receipt("2026-01-10", f.wh1, f.sugar, "1", "10");
    f.receipt("2026-01-11", f.wh1, f.sugar, "1", "20");
    let s = f.sale("2026-01-20", f.wh1, f.sugar, "1");
    // The policy record is replaced without the engine API, so no recalculation ran.
    let org = f.org;
    f.t.write(|ctx| {
        let mut policy = AccountingPolicy::default();
        policy.inventory_method = InventoryMethod::Average;
        engine::testing::raw(ctx).set_core_info(
            engine::info::ACCOUNTING_POLICY,
            Some(&org),
            engine::testing::date("2026-01-01"),
            &[],
            serde_json::to_value(&policy)?,
        )
    });
    assert_eq!(f.cost(s), a("10"));
    let r = f.t.close_month(json!({"org": f.org, "period": "2026-01"}));
    let step = r["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["code"] == "inventory.costing_check")
        .expect("the step ran")
        .clone();
    assert_eq!(step["status"], "DONE", "{r:#}");
    // The stale cost is refined without a notice (`costing_check`).
    assert_eq!(
        step["diagnostics"][0]["code"], "inventory.costing_ok",
        "{step:#}"
    );
    assert_eq!(r["closed"], true, "{r:#}");
    // (10 + 20) / 2, written by the calculator's source on the sale, not on the closing document
    assert_eq!(f.cost(s), a("15"));
    f.assert_verified();
}

#[test]
fn closing_step_has_nothing_to_correct_after_a_policy_change() {
    let mut f = fx();
    f.receipt("2026-01-10", f.wh1, f.sugar, "1", "10");
    f.receipt("2026-01-11", f.wh1, f.sugar, "1", "20");
    let s = f.sale("2026-01-20", f.wh1, f.sugar, "1");
    // policy.set recalculates the cost itself: (10 + 20) / 2 = 15
    f.policy("2026-01-01", InventoryMethod::Average, false);
    assert_eq!(f.cost(s), a("15"));
    let out = run_step(&mut f, "2026-01");
    assert_eq!(codes(&out), vec!["inventory.costing_ok"]);
}

#[test]
fn closing_step_leaves_negative_stock_and_residue_to_their_checks() {
    let mut f = fx_with(InventoryMethod::Fifo, true);
    f.receipt("2026-01-05", f.wh1, f.sugar, "1", "10");
    f.sale("2026-01-10", f.wh1, f.sugar, "3");
    // Salt: a direct expense at a fixed amount (a movement from another source, not a costing
    // request) takes the whole stock of 2 × 7,00 for 0,00 and leaves 14.00 without quantity (beyond
    // the stock such a movement is rejected).
    f.receipt("2026-01-09", f.wh1, f.salt, "2", "14");
    let org = f.org;
    f.t.post_doc(
        "test_direct_issue",
        org,
        "2026-01-10",
        json!({"warehouse": f.wh1}),
        json!({"goods": [{"item": f.salt, "qty": "2", "amount": "0"}]}),
    );
    let out = run_step(&mut f, "2026-01");
    // The closing prerequisites handle the negative balance (`period_checks`,
    // `engine.negative_stock`), and the core rule `engine.stock_zero_qty_zero_amount` handles the
    // value without quantity; the step repeats neither and does not say «від'ємних залишків немає».
    let codes = codes(&out);
    assert!(!codes.contains(&"inventory.costing_ok"), "{codes:?}");
    assert!(
        codes.iter().all(|c| !c.starts_with("inventory.")),
        "{codes:?}"
    );
}

#[test]
fn negative_stock_the_policy_forbids_is_not_a_clean_month() {
    // A shortage left from when the policy allowed it (otherwise the back-dated issue is rejected):
    // the month ends negative, and the policy now forbids that.
    let mut f = fx_with(InventoryMethod::Fifo, true);
    f.receipt("2026-01-05", f.wh1, f.sugar, "10", "100");
    f.sale("2026-01-20", f.wh1, f.sugar, "10");
    f.sale("2026-01-15", f.wh1, f.sugar, "4");
    f.policy("2026-01-01", InventoryMethod::Fifo, false);
    let out = run_step(&mut f, "2026-01");
    // `period_checks` refuses the month before this step (`engine.negative_stock_blocked`); the
    // step itself does not say «від'ємних залишків немає»
    assert!(!codes(&out).contains(&"inventory.costing_ok"));
}

#[test]
fn closing_step_reports_drafts_and_open_counts_the_ledger_mismatch_is_the_month_end_rule() {
    let (mut f, _, _, _) = scenario();
    // a draft transfer
    let draft = f.t.doc_json(
        "inventory.stock_transfer",
        f.org,
        "2026-01-20",
        json!({"warehouseFrom": f.wh1, "warehouseTo": f.wh2}),
        json!({"goods": [{"item": f.salt, "qty": "1"}]}),
    );
    let draft = id_of(&f.t.save_doc(draft, false));
    // A count with a shortage and a surplus and nothing posted on its basis.
    let count = f.t.doc_json(
        "inventory.count",
        f.org,
        "2026-01-25",
        json!({"warehouse": f.wh1}),
        json!({"goods": [{"item": f.salt, "actualQty": "21"}, {"item": f.sugar, "actualQty": "7"}]}),
    );
    let count = id_of(&f.t.save_doc(count, false));
    // 281 changed without stock movements, as by an entry in an old database (a manual operation
    // and «Залишки по рахунках» now move the stock register).
    let org = f.org;
    f.t.legacy_entry(org, "2026-01-26", "281", [None, None, None], "50");
    let out = run_step(&mut f, "2026-01");
    // The step does not diagnose the stock register against the stock accounts: the month-end rule
    // of the `stock` mirror does (the step «Контрольні перевірки» calls it), one check and one
    // rule.
    assert_eq!(
        codes(&out),
        vec![
            "inventory.inventory_doc_not_posted",
            "inventory.inventory_shortage_open",
            "inventory.inventory_surplus_open"
        ]
    );
    assert_eq!(
        out.diagnostics[0].message,
        "Переміщення товарів ПМ-000002 не проведено"
    );
    assert_eq!(out.diagnostics[0].link, Some(Link::Document { id: draft }));
    assert_eq!(out.diagnostics[1].link, Some(Link::Document { id: count }));
    let r = f.t.ok(
        "integrity.start",
        json!({"org": org, "from": "2026-01-01", "to": "2026-01-31"}),
    );
    assert!(
        r["violations"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|v| v["code"] == "engine.register_matches_ledger_month_end"),
        "{r:#}"
    );
    // Writing the shortage off and taking the surplus in closes the count warnings.
    let w = f.t.ok(
        "doc.new",
        json!({"type": "inventory.stock_writeoff", "org": f.org, "basedOn": count}),
    );
    f.t.save_doc(w, true);
    let s = f.t.ok(
        "doc.new",
        json!({"type": "inventory.stock_surplus", "org": f.org, "basedOn": count}),
    );
    f.t.save_doc(s, true);
    let out = run_step(&mut f, "2026-01");
    assert_eq!(codes(&out), vec!["inventory.inventory_doc_not_posted"]);
}

#[test]
fn closing_step_in_a_locked_month_only_checks() {
    let (mut f, _, _, _) = scenario();
    f.t.set_lock(f.org, Some("2026-01-31"));
    let out = run_step(&mut f, "2026-01");
    assert_eq!(codes(&out), vec!["inventory.costing_ok"]);
    let _ = date("2026-01-31");
}
