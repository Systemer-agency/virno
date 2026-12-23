//! Reports `assets.list`, `assets.depreciation_sheet` with drill-down, module RPC methods and metadata.

use crate::common::*;
use engine::prelude::*;
use pretty_assertions::assert_eq;

/// Server (104, 36 000, 1 000 / 600 per month, commissioned 15.01), chair (112, 6 000, 100% at
/// commissioning 20.01), laptop received 10.03 (25 000 on 152, not commissioned);
/// February and March closed.
struct Scene {
    f: Fx,
    server: Id,
    chair: Id,
    laptop: Id,
    server_commissioning: Id,
}

fn scene() -> Scene {
    let mut f = fx();
    let server = f.asset("Сервер", json!({}));
    let chair = f.asset(
        "Крісло",
        json!({"account": "112", "taxGroup": "11", "usefulLife": null, "taxUsefulLife": null}),
    );
    let laptop = f.asset("Ноутбук", json!({}));
    f.receive(
        "2026-01-05",
        &[(server, "36000", "20"), (chair, "6000", "20")],
    );
    let server_commissioning = f.commission("2026-01-15", &[server]);
    f.commission("2026-01-20", &[chair]);
    f.receive("2026-03-10", &[(laptop, "25000", "20")]);
    f.close_range("2026-02", "2026-03");
    Scene {
        f,
        server,
        chair,
        laptop,
        server_commissioning,
    }
}

#[test]
fn asset_list_on_a_date() {
    let mut s = scene();
    let org = s.f.org;
    let r =
        s.f.t
            .report("assets.list", json!({"org": org, "date": "2026-03-31"}));
    assert_eq!(r.title, "Відомість необоротних активів");
    assert_eq!(r.subtitle, "на 31.03.2026");
    let groups: Vec<&str> = r
        .rows
        .iter()
        .map(|g| g.cells["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        groups,
        vec![
            "104 Машини та обладнання",
            "112 Малоцінні необоротні матеріальні активи",
            "152 Придбання (виготовлення) основних засобів (не введені в експлуатацію)",
        ]
    );
    // 104: cost 36 000, depreciation 2 × 1 000, book 34 000; tax 2 × 600 = 1 200, book 34 800
    let g = &r.rows[0];
    assert_eq!(g.style, RowStyle::Group);
    assert_eq!(g.amount_of("cost"), a("36000.00"));
    assert_eq!(g.amount_of("depreciation"), a("2000.00"));
    assert_eq!(g.amount_of("bookValue"), a("34000.00"));
    assert_eq!(g.amount_of("taxDepreciation"), a("1200.00"));
    assert_eq!(g.amount_of("taxBookValue"), a("34800.00"));
    let server = &g.children[0];
    assert_eq!(server.cells["name"], "Сервер");
    assert_eq!(server.cells["inventoryNumber"], "0001");
    assert_eq!(server.cells["commissionedOn"], "2026-01-15");
    assert_eq!(server.cells["method"], "Прямолінійний");
    assert_eq!(server.cells["usefulLife"], 36);
    assert_eq!(
        server.drill["cost"],
        Drill::report(
            "account_card",
            json!({"org": org, "from": "2026-01-01", "to": "2026-03-31", "account": "104", "sub1": s.server})
        )
    );
    assert_eq!(
        server.drill["depreciation"],
        Drill::report(
            "account_card",
            json!({"org": org, "from": "2026-01-01", "to": "2026-03-31", "account": "131", "sub1": s.server})
        )
    );
    // The name leads to the asset itself, the date to the commissioning.
    assert_eq!(
        server.drill["name"],
        Drill::report(
            "assets.card",
            json!({"org": org, "asset": s.server, "date": "2026-03-31"})
        )
    );
    assert_eq!(
        server.drill["commissionedOn"],
        Drill::document(s.server_commissioning)
    );
    // МНМА: fully depreciated at commissioning, book value is empty (zero)
    let chair = &r.rows[1].children[0];
    assert_eq!(chair.amount_of("cost"), a("6000.00"));
    assert_eq!(chair.amount_of("depreciation"), a("6000.00"));
    assert!(chair.cells.get("bookValue").is_none());
    assert_eq!(chair.cells["method"], "Одноразово при введенні / вибутті");
    // capital investments
    let laptop = &r.rows[2].children[0];
    assert_eq!(laptop.amount_of("cost"), a("25000.00"));
    assert!(laptop.cells.get("commissionedOn").is_none());
    assert!(
        matches!(&laptop.drill["cost"], Drill::Report { params, .. } if params["account"] == "152")
    );
    // totals: 36 000 + 6 000 + 25 000 = 67 000; depreciation 8 000; book 59 000;
    // tax cost 42 000, tax depreciation 7 200, tax book 34 800
    assert_eq!(r.total("cost"), a("67000.00"));
    assert_eq!(r.total("depreciation"), a("8000.00"));
    assert_eq!(r.total("bookValue"), a("59000.00"));
    assert_eq!(r.total("taxCost"), a("42000.00"));
    assert_eq!(r.total("taxDepreciation"), a("7200.00"));
    assert_eq!(r.total("taxBookValue"), a("34800.00"));
    // The drill-down really works: the account card shows the cost.
    let card = s.f.t.report(
        "account_card",
        json!({"org": org, "from": "2026-01-01", "to": "2026-03-31", "account": "104", "sub1": s.server}),
    );
    let debit: Amount = card
        .all_rows()
        .iter()
        .filter(|row| row.cells.get("recorder").is_some())
        .map(|row| row.amount_of("debit"))
        .sum();
    assert_eq!(debit, a("36000.00"), "commissioning Dt 104 Ct 152");

    // account filter
    let r = s.f.t.report(
        "assets.list",
        json!({"org": org, "date": "2026-03-31", "account": "11"}),
    );
    assert_eq!(r.rows.len(), 1);
    assert_eq!(r.total("cost"), a("6000.00"));
    // A date before everything: empty.
    let r =
        s.f.t
            .report("assets.list", json!({"org": org, "date": "2025-12-31"}));
    assert!(r.rows.is_empty());
    let _ = (s.chair, s.laptop);
}

#[test]
fn depreciation_sheet_by_expense_account_asset_and_document() {
    let mut s = scene();
    let org = s.f.org;
    let r = s.f.t.report(
        "assets.depreciation_sheet",
        json!({"org": org, "from": "2026-01-01", "to": "2026-03-31"}),
    );
    assert_eq!(r.title, "Відомість нарахування амортизації");
    assert_eq!(r.subtitle, "01.01.2026–31.03.2026");
    assert_eq!(r.rows.len(), 1);
    let g = &r.rows[0];
    assert_eq!(g.cells["name"], "92 Адміністративні витрати");
    // Accounting 2 000 + 6 000 = 8 000; tax 1 200 + 6 000 = 7 200; difference 800.
    assert_eq!(g.amount_of("accounting"), a("8000.00"));
    assert_eq!(g.amount_of("tax"), a("7200.00"));
    assert_eq!(g.amount_of("difference"), a("800.00"));
    assert_eq!(g.amount_of("closeBook"), a("34000.00"));
    let server = &g.children[0];
    assert_eq!(server.cells["name"], "Сервер");
    assert_eq!(server.amount_of("accounting"), a("2000.00"));
    assert_eq!(server.amount_of("tax"), a("1200.00"));
    assert_eq!(server.amount_of("difference"), a("800.00"));
    assert!(
        server.cells.get("openBook").is_none(),
        "not received on 01.01"
    );
    assert_eq!(server.amount_of("closeBook"), a("34000.00"));
    assert_eq!(server.children.len(), 2);
    let feb = &server.children[0];
    assert!(
        feb.cells["name"]
            .as_str()
            .unwrap()
            .starts_with("Закриття місяця (тест)")
    );
    assert!(
        feb.cells["name"]
            .as_str()
            .unwrap()
            .ends_with("від 28.02.2026")
    );
    assert_eq!(feb.amount_of("accounting"), a("1000.00"));
    assert_eq!(feb.amount_of("tax"), a("600.00"));
    assert_eq!(
        feb.drill["accounting"],
        Drill::document(s.f.closing_id("2026-02").unwrap())
    );
    let chair = &g.children[1];
    assert_eq!(chair.amount_of("accounting"), a("6000.00"));
    assert_eq!(chair.amount_of("tax"), a("6000.00"));
    assert!(chair.cells.get("difference").is_none());
    assert!(
        chair.children[0].cells["name"]
            .as_str()
            .unwrap()
            .starts_with("Введення в експлуатацію необоротних активів ВЕ-000002")
    );
    assert_eq!(r.total("accounting"), a("8000.00"));
    assert_eq!(r.total("tax"), a("7200.00"));
    // March only, one asset
    let r = s.f.t.report(
        "assets.depreciation_sheet",
        json!({"org": org, "from": "2026-03-01", "to": "2026-03-31", "asset": s.server}),
    );
    assert_eq!(r.total("accounting"), a("1000.00"));
    assert_eq!(r.rows[0].children.len(), 1);
    // Open book value on 01.03: 36 000 − 1 000 = 35 000.
    assert_eq!(r.rows[0].children[0].amount_of("openBook"), a("35000.00"));
    // bad range
    let err = s.f.t.err(
        "report.run",
        json!({"code": "assets.depreciation_sheet", "params": {"org": org, "from": "2026-03-31", "to": "2026-03-01"}}),
    );
    assert_eq!(err.code, 1001);
}

#[test]
fn depreciation_preview_does_not_write() {
    let mut s = scene();
    let org = s.f.org;
    let p = s.f.t.ok(
        "assets.depreciation.preview",
        json!({"org": org, "period": "2026-04"}),
    );
    assert_eq!(p["period"], "2026-04");
    let rows = p["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["asset"], json!(s.server));
    assert_eq!(rows[0]["asset$"], "Сервер");
    assert_eq!(rows[0]["monthsUsed"], 3);
    assert_eq!(rows[0]["accumulatedBefore"], "2000.00");
    assert_eq!(rows[0]["accounting"], "1000.00");
    assert_eq!(rows[0]["tax"], "600.00");
    assert_eq!(p["totals"]["accounting"], "1000.00");
    assert_eq!(p["totals"]["tax"], "600.00");
    let codes: Vec<&str> = p["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["code"].as_str().unwrap())
        .collect();
    assert!(codes.contains(&"assets.capital_not_commissioned"));
    assert!(codes.contains(&"assets.depreciation_accrued"));
    assert_eq!(
        s.f.accumulated(s.server, "2026-04-30"),
        a("2000.00"),
        "nothing written"
    );
    // Preview of an already closed month shows what a repeated closing would write.
    let p = s.f.t.ok(
        "assets.depreciation.preview",
        json!({"org": org, "period": "2026-03"}),
    );
    assert_eq!(p["rows"][0]["accounting"], "1000.00");
    assert_eq!(p["rows"][0]["accumulatedBefore"], "1000.00");
    let err = s.f.t.err(
        "assets.depreciation.preview",
        json!({"org": Id::new(), "period": "2026-03"}),
    );
    assert_eq!(err.code, 1004);
    let err = s.f.t.err(
        "assets.depreciation.preview",
        json!({"org": org, "period": "березень"}),
    );
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "period");
}

#[test]
fn asset_card_state() {
    let mut s = scene();
    let c = s.f.t.ok(
        "assets.card.get",
        json!({"asset": s.server, "date": "2026-03-31"}),
    );
    assert_eq!(c["status"], "IN_USE");
    assert_eq!(c["status$"], "В експлуатації");
    assert_eq!(c["commissionedOn"], "2026-01-15");
    assert_eq!(c["commissionedBy"], json!(s.server_commissioning));
    assert_eq!(c["monthsUsed"], 2);
    assert_eq!(c["cost"], "36000.00");
    assert_eq!(c["accumulated"], "2000.00");
    assert_eq!(c["bookValue"], "34000.00");
    assert_eq!(c["depreciationAccount"], "131");
    assert_eq!(c["tax"]["group"], "4");
    assert_eq!(c["tax"]["usefulLife"], 60);
    assert_eq!(c["tax"]["cost"], "36000.00");
    assert_eq!(c["tax"]["accumulated"], "1200.00");
    assert_eq!(c["tax"]["bookValue"], "34800.00");
    let c = s.f.t.ok(
        "assets.card.get",
        json!({"asset": s.laptop, "date": "2026-03-31"}),
    );
    assert_eq!(c["status"], "NOT_COMMISSIONED");
    assert_eq!(c["capitalInvestments"], "25000.00");
    let liquidation = s.f.t.post_doc(
        "assets.disposal",
        s.f.org,
        "2026-04-02",
        json!({"kind": "LIQUIDATION"}),
        json!({"assets": [{"asset": s.server}]}),
    );
    let c = s.f.t.ok(
        "assets.card.get",
        json!({"asset": s.server, "date": "2026-04-30"}),
    );
    assert_eq!(c["status"], "DISPOSED");
    assert_eq!(c["disposedOn"], "2026-04-02");
    assert_eq!(c["disposedBy"], json!(liquidation));
    assert_eq!(c["cost"], "0.00");
    let err = s.f.t.err("assets.card.get", json!({"asset": Id::new()}));
    assert_eq!(err.code, 1004);
}

#[test]
fn asset_schedule() {
    let mut s = scene();
    let r = s.f.t.ok(
        "assets.depreciationSchedule.get",
        json!({"asset": s.server, "date": "2026-03-31"}),
    );
    assert_eq!(r["planned"], false);
    let rows = r["rows"].as_array().unwrap();
    // max(36, 60) months from February 2026
    assert_eq!(rows.len(), 60);
    assert_eq!(rows[0]["period"], "2026-02");
    assert_eq!(rows[0]["accounting"], "1000.00");
    assert_eq!(rows[0]["tax"], "600.00");
    assert_eq!(rows[35]["period"], "2029-01");
    assert_eq!(rows[35]["accountingAccumulated"], "36000.00");
    assert_eq!(rows[35]["bookValue"], "0.00");
    assert_eq!(rows[36]["accounting"], "0.00");
    assert_eq!(rows[36]["tax"], "600.00");
    assert_eq!(rows[59]["taxAccumulated"], "36000.00");
    assert_eq!(rows[59]["taxBookValue"], "0.00");
    // Not commissioned yet: a plan from the next month with the capital investments.
    let r = s.f.t.ok(
        "assets.depreciationSchedule.get",
        json!({"asset": s.laptop, "date": "2026-03-31"}),
    );
    assert_eq!(r["planned"], true);
    assert_eq!(r["rows"][0]["period"], "2026-04");
    // 25 000 / 36 = 694.444… → 694.44
    assert_eq!(r["rows"][0]["accounting"], "694.44");
    assert_eq!(r["rows"][1]["accounting"], "694.45");
    // A disposed asset has no schedule.
    s.f.t.post_doc(
        "assets.disposal",
        s.f.org,
        "2026-04-02",
        json!({"kind": "LIQUIDATION"}),
        json!({"assets": [{"asset": s.server}]}),
    );
    let err = s.f.t.err(
        "assets.depreciationSchedule.get",
        json!({"asset": s.server, "date": "2026-04-30"}),
    );
    assert_eq!(
        err.message,
        "«Сервер» (інв. № 0001) вибув 02.04.2026; графік амортизації складається лише для об'єктів в експлуатації"
    );
    // МНМА have no schedule
    let err =
        s.f.t
            .err("assets.depreciationSchedule.get", json!({"asset": s.chair}));
    assert_eq!(err.code, 1006);
    assert!(err.message.contains("графік амортизації не складається"));
}

#[test]
fn tax_differences_for_profit_tax() {
    let mut s = scene();
    let org = s.f.org;
    s.f.t.post_doc(
        "assets.disposal",
        org,
        "2026-04-10",
        json!({"kind": "SALE", "counterparty": s.f.buyer, "contract": s.f.sale}),
        json!({"assets": [{"asset": s.server, "amount": "30000", "vatRate": "20"}]}),
    );
    // April: accounting depreciation 1 000 (month of sale), tax 600;
    // residual values: accounting 36 000 − 3 000 = 33 000, tax 36 000 − 1 800 = 34 200.
    // increase = 1 000 + 33 000 = 34 000; decrease = 600 + 34 200 = 34 800; net −800.
    let d = s.f.t.ok(
        "assets.taxDifferences.get",
        json!({"org": org, "from": "2026-04-01", "to": "2026-04-30"}),
    );
    assert_eq!(d["accountingDepreciation"], "1000.00");
    assert_eq!(d["taxDepreciation"], "600.00");
    assert_eq!(d["disposedBookValue"], "33000.00");
    assert_eq!(d["disposedTaxBookValue"], "34200.00");
    assert_eq!(d["increase"], "34000.00");
    assert_eq!(d["decrease"], "34800.00");
    assert_eq!(d["net"], "-800.00");
    assert_eq!(d["rows"][0]["asset$"], "Сервер");
    // Whole life of the server Feb … Apr: 3 000 + 33 000 = 36 000 both ways (accounting 3 × 1 000,
    // tax 3 × 600 + 34 200); the chair (group 11) is no fixed asset of ПКУ пп. 14.1.138 and makes
    // no differences.
    let d = s.f.t.ok(
        "assets.taxDifferences.get",
        json!({"org": org, "from": "2026-01-01", "to": "2026-04-30"}),
    );
    assert_eq!(d["accountingDepreciation"], "3000.00");
    assert_eq!(d["taxDepreciation"], "1800.00");
    assert_eq!(d["increase"], "36000.00");
    assert_eq!(d["decrease"], "36000.00");
    assert_eq!(d["net"], "0.00");
    // The same through the Rust API used by profit tax.
    let td = s.f.t.read(|ctx| {
        mod_assets::queries::tax_differences::tax_differences(
            ctx,
            &org,
            engine::testing::date("2026-04-01"),
            engine::testing::date("2026-04-30"),
        )
    });
    assert_eq!(td.net, a("-800.00"));
    assert_eq!(td.rows.len(), 1);
    let err = s.f.t.err(
        "assets.taxDifferences.get",
        json!({"org": org, "from": "2026-04-30", "to": "2026-04-01"}),
    );
    assert_eq!(err.code, 1001);
}

#[test]
fn metadata_of_documents_reports_registers_and_methods() {
    let mut t = app();
    let docs = t.ok("meta.documentTypes", json!({}));
    let find = |code: &str| {
        docs.as_array()
            .unwrap()
            .iter()
            .find(|d| d["code"] == code)
            .unwrap_or_else(|| panic!("{code}"))
            .clone()
    };
    let expected = [
        ("assets.receipt", "Надходження необоротних активів", "НА-"),
        (
            "assets.commissioning",
            "Введення в експлуатацію необоротних активів",
            "ВЕ-",
        ),
        (
            "assets.held_for_sale",
            "Переведення до утримуваних для продажу",
            "УП-",
        ),
        ("assets.disposal", "Вибуття необоротних активів", "ВНА-"),
        ("assets.output", "Виробіток необоротних активів", "ВР-"),
        (
            "assets.opening",
            "Введення залишків необоротних активів",
            "ЗНА-",
        ),
    ];
    for (code, label, prefix) in expected {
        let d = find(code);
        assert_eq!(d["label"], label);
        assert_eq!(d["module"], "assets");
        assert_eq!(d["numberPrefix"], prefix);
        assert_eq!(d["postable"], true);
        assert!(!d["tables"].as_array().unwrap().is_empty());
    }
    assert_eq!(
        find("assets.commissioning")["basedOn"],
        json!(["assets.receipt"])
    );
    assert_eq!(
        find("assets.disposal")["basedOn"],
        json!([
            "assets.commissioning",
            "assets.opening",
            "assets.held_for_sale"
        ])
    );
    assert_eq!(
        find("assets.held_for_sale")["basedOn"],
        json!(["assets.commissioning", "assets.opening"])
    );
    let disposal = find("assets.disposal");
    let kind = disposal["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "kind")
        .unwrap()
        .clone();
    assert_eq!(
        kind["enumValues"],
        json!([{"value": "SALE", "label": "Продаж"}, {"value": "LIQUIDATION", "label": "Ліквідація"}])
    );
    let reports = t.ok("meta.reports", json!({}));
    let codes: Vec<&str> = reports
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["module"] == "assets")
        .map(|r| r["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        codes,
        vec![
            "assets.list",
            "assets.depreciation_sheet",
            "assets.card",
            "assets.movement"
        ]
    );
    let regs = t.ok("meta.registers", json!({}));
    let tax = regs
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["code"] == "assets.tax_depreciation")
        .unwrap()
        .to_string();
    assert!(tax.contains("Податкова амортизація"));
    assert!(tax.contains("operation"));
    let methods = t.ok("rpc.discover", json!({}));
    let names: Vec<&str> = methods["methods"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .filter(|n| n.starts_with("assets."))
        .collect();
    assert_eq!(
        names.len(),
        5,
        "assets.depreciation.preview, assets.card.get, assets.depreciationSchedule.get, assets.taxDifferences.get, assets.taxBase.list: {names:?}"
    );
}
