//! General ledger: opening balances, account balances with sub-account prefixes and subconto, trial
//! balance correctness, basic reports and the drill-down chain. All expected numbers are computed
//! by hand in the comments.

use engine::prelude::*;
use engine::testing::{TestApp, amount, date};
use engine::{AccountQuery, ReportResult};
use pretty_assertions::assert_eq;

struct Fixture {
    t: TestApp,
    org: Id,
    cp_a: Id,
    cp_b: Id,
    cp_c: Id,
    sale_doc: Id,
}

fn entry(dr: &str, cr: &str, amount: &str) -> Value {
    json!({"dr": dr, "cr": cr, "amount": amount})
}

fn manual(t: &mut TestApp, org: Id, date: &str, entries: Vec<Value>) -> Id {
    let mut doc = t.doc_json(
        "manual_operation",
        org,
        date,
        json!({}),
        json!({"entries": entries}),
    );
    doc["comment"] = json!("Операція");
    let v = t.save_doc(doc, true);
    Id::parse(v["id"].as_str().unwrap()).unwrap()
}

/// Opening balances on 31.12.2025:
///   311 Dt 50 000; 281 Dt 30 000 (100 pcs); 361 Dt 12 000 (A); 361 Ct 2 000 (B);
///   631 Ct 20 000 (C); 401 Ct 60 000; 441 Ct 10 000.   Dt = Ct = 92 000.
/// Q1 2026:
///   10.01 Dt 631(C) Ct 311 15 000
///   05.02 Dt 361(A) Ct 702 24 000; Dt 702 Ct 643 4 000
///   20.02 Dt 311 Ct 361(A) 20 000
///   03.03 Dt 92 Ct 311 1 500
fn fixture() -> Fixture {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Облік»");
    let cp_a = t.counterparty("Альфа");
    let cp_b = t.counterparty("Бета");
    let cp_c = t.counterparty("Гамма");
    // A stock balance names the item and the warehouse (it moves the stock register).
    let goods = t.goods("Товар");
    let wh = t.warehouse("Основний склад");
    // Settlements on the «Розрахунки з контрагентами» tab: the manual operations move the same
    // register, so the opening debts are in it too.
    let (ka, kb, kc) = (
        t.contract_of(org, engine::typed::Ref::new(cp_a)),
        t.contract_of(org, engine::typed::Ref::new(cp_b)),
        t.contract_of(org, engine::typed::Ref::new(cp_c)),
    );
    // Money on the «Грошові кошти» tab: 311 moves the core's `cash` register, and the manual
    // operations below pay from the same test bank account.
    let bank = t.test_holder(org, "bank_account");
    t.post_doc(
        "opening_balance",
        org,
        "2025-12-31",
        json!({}),
        json!({"cash": [{"kind": "BANK", "bankAccount": bank, "amount": "50000"}],
        "accounts": [
            {"account": "281", "dr": "30000", "qty": "100", "sub1": goods, "sub2": wh},
            {"account": "401", "cr": "60000"},
            {"account": "441", "cr": "10000"},
        ], "settlements": [
            {"counterparty": cp_a, "contract": ka, "side": "CUSTOMER", "amount": "12000", "account": "361"},
            {"counterparty": cp_b, "contract": kb, "side": "CUSTOMER", "amount": "-2000", "account": "361"},
            {"counterparty": cp_c, "contract": kc, "side": "SUPPLIER", "amount": "20000", "account": "631"},
        ]}),
    );
    manual(
        &mut t,
        org,
        "2026-01-10",
        vec![json!({"dr": "631", "drSub1": cp_c, "cr": "311", "amount": "15000"})],
    );
    let sale_doc = manual(
        &mut t,
        org,
        "2026-02-05",
        vec![
            json!({"dr": "361", "drSub1": cp_a, "cr": "702", "amount": "24000"}),
            entry("702", "643", "4000"),
        ],
    );
    manual(
        &mut t,
        org,
        "2026-02-20",
        vec![json!({"dr": "311", "cr": "361", "crSub1": cp_a, "amount": "20000"})],
    );
    manual(&mut t, org, "2026-03-03", vec![entry("92", "311", "1500")]);
    Fixture {
        t,
        org,
        cp_a,
        cp_b,
        cp_c,
        sale_doc,
    }
}

fn cell(r: &ReportResult, account: &str, key: &str) -> Amount {
    r.find_row("account", account)
        .unwrap_or_else(|| panic!("row {account} not found"))
        .amount_of(key)
}

#[test]
fn opening_balance_posts_through_account_00() {
    let f = fixture();
    let (t, org) = (&f.t, f.org);
    let doc = t.read(|ctx| {
        ctx.first_document(&DocFilter {
            types: Some(vec!["opening_balance".into()]),
            ..Default::default()
        })
    });
    let doc = &doc.expect("the opening balance");
    assert_eq!(doc.totals.get_amount("dr").unwrap(), amount("92000.00"));
    assert_eq!(doc.totals.get_amount("cr").unwrap(), amount("92000.00"));
    assert_eq!(doc.totals.get_amount("difference").unwrap(), Amount::ZERO);
    let entries = t.entries(doc.id);
    assert_eq!(entries.len(), 7);
    assert!(
        entries
            .iter()
            .all(|e| e.entry.dr == "00" || e.entry.cr == "00")
    );
    let stock = entries.iter().find(|e| e.entry.dr == "281").unwrap();
    assert_eq!(stock.entry.dr_qty, Some(Qty::from_int(100)));
    // account 00 is balanced
    assert_eq!(t.net(org, "00", "2025-12-31"), Amount::ZERO);
    assert_eq!(t.net(org, "311", "2025-12-31"), amount("50000.00"));
    assert_eq!(t.net(org, "36", "2025-12-31"), amount("10000.00"));
}

#[test]
fn account_balance_by_prefix_and_subconto() {
    let f = fixture();
    let t = &f.t;
    let end = MomentBound::end_of_day(date("2026-03-31"));
    // "36" includes 361: active-passive account expanded by subconto: A Dt 16 000, B Ct 2 000
    let rows = t.read(|ctx| ctx.account_balance(&f.org, &AccountQuery::new("36"), end));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].account, "361");
    assert_eq!(
        (rows[0].dr, rows[0].cr),
        (amount("16000.00"), amount("2000.00"))
    );
    let by_cp =
        t.read(|ctx| ctx.account_balance(&f.org, &AccountQuery::new("36").by_subconto(1), end));
    let pairs: Vec<(Option<String>, Amount, Amount)> = by_cp
        .iter()
        .map(|r| (r.sub[0].clone(), r.dr, r.cr))
        .collect();
    let mut expected = vec![
        (Some(f.cp_a.to_string()), amount("16000.00"), Amount::ZERO),
        (Some(f.cp_b.to_string()), Amount::ZERO, amount("2000.00")),
    ];
    expected.sort();
    let mut pairs_sorted = pairs.clone();
    pairs_sorted.sort();
    assert_eq!(pairs_sorted, expected);
    // filter by subconto
    let only_a =
        t.read(|ctx| ctx.account_net(&f.org, &AccountQuery::new("361").sub(0, f.cp_a), end));
    assert_eq!(only_a, amount("16000.00"));
    // Passive account collapsed: 631 C: −20 000 + 15 000 = Ct 5 000.
    let r631 = t.read(|ctx| ctx.account_balance(&f.org, &AccountQuery::new("63"), end));
    assert_eq!((r631[0].dr, r631[0].cr), (Amount::ZERO, amount("5000.00")));
    // Balance before a date (start of day) excludes that day's entries.
    let before = t.read(|ctx| {
        ctx.account_net(
            &f.org,
            &AccountQuery::new("311"),
            MomentBound::start_of_day(date("2026-02-20")),
        )
    });
    // 50 000 − 15 000 = 35 000
    assert_eq!(before, amount("35000.00"));
    // quantities on 281
    let q = t.read(|ctx| ctx.account_balance(&f.org, &AccountQuery::new("28"), end));
    assert_eq!(q[0].qty, Qty::from_int(100));
    // turnovers and corresponding accounts
    let turns = t.read(|ctx| {
        ctx.account_turnovers(
            &f.org,
            &AccountQuery::new("31"),
            date("2026-01-01"),
            date("2026-03-31"),
        )
    });
    assert_eq!(
        (turns[0].dr, turns[0].cr),
        (amount("20000.00"), amount("16500.00"))
    );
    let corr =
        t.read(|ctx| ctx.corr_turnovers(&f.org, "311", date("2026-01-01"), date("2026-03-31")));
    let corr: Vec<(String, Amount, Amount)> =
        corr.into_iter().map(|c| (c.corr, c.dr, c.cr)).collect();
    assert_eq!(
        corr,
        vec![
            ("361".into(), amount("20000.00"), Amount::ZERO),
            ("631".into(), Amount::ZERO, amount("15000.00")),
            ("92".into(), Amount::ZERO, amount("1500.00")),
        ]
    );
}

#[test]
fn trial_balance_is_correct_and_balanced() {
    let mut f = fixture();
    let org = f.org;
    let tb = f.t.trial_balance(org, "2026-01-01", "2026-03-31");
    // totals: opening 92 000 / 92 000, turnovers 64 500 / 64 500, closing 101 000 / 101 000
    assert_eq!(tb.total("openDr"), amount("92000.00"));
    assert_eq!(tb.total("openCr"), amount("92000.00"));
    assert_eq!(tb.total("turnDr"), amount("64500.00"));
    assert_eq!(tb.total("turnCr"), amount("64500.00"));
    assert_eq!(tb.total("closeDr"), amount("101000.00"));
    assert_eq!(tb.total("closeCr"), amount("101000.00"));
    // per account rows
    assert_eq!(cell(&tb, "311", "openDr"), amount("50000.00"));
    assert_eq!(cell(&tb, "311", "turnDr"), amount("20000.00"));
    assert_eq!(cell(&tb, "311", "turnCr"), amount("16500.00"));
    assert_eq!(cell(&tb, "311", "closeDr"), amount("53500.00"));
    assert_eq!(cell(&tb, "361", "openDr"), amount("12000.00"));
    assert_eq!(cell(&tb, "361", "openCr"), amount("2000.00"));
    assert_eq!(cell(&tb, "361", "closeDr"), amount("16000.00"));
    assert_eq!(cell(&tb, "361", "closeCr"), amount("2000.00"));
    assert_eq!(cell(&tb, "631", "closeCr"), amount("5000.00"));
    assert_eq!(cell(&tb, "702", "closeCr"), amount("20000.00"));
    assert_eq!(cell(&tb, "643", "closeCr"), amount("4000.00"));
    assert_eq!(cell(&tb, "92", "closeDr"), amount("1500.00"));
    // Synthetic rows aggregate sub-accounts and are groups.
    let r36 = tb.find_row("account", "36").unwrap();
    assert_eq!(r36.style, RowStyle::Group);
    assert_eq!(r36.level, 0);
    assert_eq!(r36.children[0].cells["account"], "361");
    assert_eq!(r36.children[0].level, 1);
    assert_eq!(r36.amount_of("closeDr"), amount("16000.00"));
    // Account 00 is balanced and has no turnovers in the period, so it is not shown.
    assert!(tb.find_row("account", "00").is_none());
    // The opening period alone: 00 had equal turnovers.
    let dec = f.t.trial_balance(org, "2025-12-01", "2025-12-31");
    assert_eq!(cell(&dec, "00", "turnDr"), amount("92000.00"));
    assert_eq!(cell(&dec, "00", "turnCr"), amount("92000.00"));
    assert_eq!(cell(&dec, "00", "closeDr"), Amount::ZERO);
    assert_eq!(dec.total("closeDr"), dec.total("closeCr"));
    // Every row: closing net = opening net + turnovers.
    for r in tb.all_rows() {
        let open = r.amount_of("openDr") - r.amount_of("openCr");
        let turn = r.amount_of("turnDr") - r.amount_of("turnCr");
        let close = r.amount_of("closeDr") - r.amount_of("closeCr");
        assert_eq!(close, open + turn, "row {:?}", r.cells);
    }
}

#[test]
fn trial_balance_by_subconto_and_by_account() {
    let mut f = fixture();
    let org = f.org;
    let tb = f.t.report(
        "trial_balance",
        json!({"org": org, "from": "2026-01-01", "to": "2026-03-31", "account": "36", "bySubconto": 1}),
    );
    assert_eq!(tb.title, "Оборотно-сальдова відомість за рахунком 36");
    let r361 = tb.find_row("account", "361").unwrap();
    assert_eq!(r361.children.len(), 2);
    let a = r361
        .children
        .iter()
        .find(|r| r.cells["name"] == "Альфа")
        .unwrap();
    // Альфа: opening Dt 12 000, Dt 24 000, Ct 20 000, closing Dt 16 000
    assert_eq!(a.amount_of("openDr"), amount("12000.00"));
    assert_eq!(a.amount_of("turnDr"), amount("24000.00"));
    assert_eq!(a.amount_of("turnCr"), amount("20000.00"));
    assert_eq!(a.amount_of("closeDr"), amount("16000.00"));
    assert_eq!(a.cells["subconto"], json!(f.cp_a));
    let b = r361
        .children
        .iter()
        .find(|r| r.cells["name"] == "Бета")
        .unwrap();
    assert_eq!(b.amount_of("closeCr"), amount("2000.00"));
    assert_eq!(tb.total("closeDr"), amount("16000.00"));
    assert_eq!(tb.total("closeCr"), amount("2000.00"));
    // The subconto drill carries the subconto filter.
    match &a.drill["closeDr"] {
        Drill::Report { code, params } => {
            assert_eq!(code, "account_card");
            assert_eq!(params["account"], "361");
            assert_eq!(params["sub1"], json!(f.cp_a));
        }
        other => panic!("unexpected drill {other:?}"),
    }
    // Without sub-accounts the group row has no children.
    let flat = f.t.report(
        "trial_balance",
        json!({"org": org, "from": "2026-01-01", "to": "2026-03-31", "showSubaccounts": false}),
    );
    let r36 = flat.find_row("account", "36").unwrap();
    assert!(r36.children.is_empty());
    assert_eq!(r36.amount_of("closeDr"), amount("16000.00"));
    assert!(flat.find_row("account", "361").is_none());
}

#[test]
fn drill_down_chain_trial_balance_to_card_to_document() {
    let mut f = fixture();
    let tb = f.t.trial_balance(f.org, "2026-01-01", "2026-03-31");
    let drill = tb.find_row("account", "361").unwrap().drill["turnDr"].clone();
    let Drill::Report { code, params } = drill else {
        panic!("report drill expected")
    };
    assert_eq!(code, "account_card");
    let card = f.t.report(&code, params);
    assert_eq!(
        card.title,
        "Картка рахунку 361 «Розрахунки з вітчизняними покупцями»"
    );
    // Opening 10 000 Dt (12 000 − 2 000), +24 000 → 34 000, −20 000 → 14 000.
    assert_eq!(card.rows[0].amount_of("balDr"), amount("10000.00"));
    assert_eq!(card.rows[1].amount_of("debit"), amount("24000.00"));
    assert_eq!(card.rows[1].amount_of("balDr"), amount("34000.00"));
    assert_eq!(card.rows[2].amount_of("credit"), amount("20000.00"));
    assert_eq!(card.rows[2].amount_of("balDr"), amount("14000.00"));
    assert_eq!(card.total("debit"), amount("24000.00"));
    assert_eq!(card.total("credit"), amount("20000.00"));
    assert_eq!(card.total("closeDr"), amount("14000.00"));
    let Drill::Document { id } = card.rows[1].drill["debit"].clone() else {
        panic!("document drill expected")
    };
    assert_eq!(id, f.sale_doc);
    // the document opens
    let doc = f.t.ok("doc.get", json!({"id": id}));
    assert_eq!(doc["type"], "manual_operation");
    // The card filtered by counterparty: 12 000 + 24 000 − 20 000 = 16 000.
    let card_a = f.t.report(
        "account_card",
        json!({"org": f.org, "from": "2026-01-01", "to": "2026-03-31", "account": "361", "sub1": f.cp_a}),
    );
    assert_eq!(card_a.total("openDr"), amount("12000.00"));
    assert_eq!(card_a.total("closeDr"), amount("16000.00"));
    let card_b = f.t.report(
        "account_card",
        json!({"org": f.org, "from": "2026-01-01", "to": "2026-03-31", "account": "361", "sub1": f.cp_b}),
    );
    assert_eq!(card_b.total("openCr"), amount("2000.00"));
    assert_eq!(card_b.total("debit"), Amount::ZERO);
}

#[test]
fn account_analysis_and_entries_journal() {
    let mut f = fixture();
    let org = f.org;
    let an = f.t.report(
        "account_analysis",
        json!({"org": org, "from": "2026-01-01", "to": "2026-03-31", "account": "311"}),
    );
    assert_eq!(an.total("openDr"), amount("50000.00"));
    assert_eq!(an.total("debit"), amount("20000.00"));
    assert_eq!(an.total("credit"), amount("16500.00"));
    assert_eq!(an.total("closeDr"), amount("53500.00"));
    let r361 = an.find_row("corr", "361").unwrap();
    assert_eq!(r361.amount_of("debit"), amount("20000.00"));
    let r631 = an.find_row("corr", "631").unwrap();
    assert_eq!(r631.amount_of("credit"), amount("15000.00"));
    // Analysis → journal of the corresponding entries.
    let Drill::Report { code, params } = r631.drill["credit"].clone() else {
        panic!()
    };
    assert_eq!(code, "entries_journal");
    assert_eq!(params["dr"], "631");
    assert_eq!(params["cr"], "311");
    let j = f.t.report(&code, params);
    assert_eq!(j.rows.len(), 1);
    assert_eq!(j.total("amount"), amount("15000.00"));
    // The counterparty and the contract of the supplier (631 needs the contract since stage 2).
    assert!(
        j.rows[0].cells["drSub"]
            .as_str()
            .unwrap()
            .starts_with("Гамма; Договір"),
        "{}",
        j.rows[0].cells["drSub"]
    );
    // Journal of everything in the quarter: 5 entries, 64 500.
    let all = f.t.report(
        "entries_journal",
        json!({"org": org, "from": "2026-01-01", "to": "2026-03-31"}),
    );
    assert_eq!(all.rows.len(), 5);
    assert_eq!(all.total("amount"), amount("64500.00"));
    // By account on either side: 702 appears in two entries (Ct 24 000, Dt 4 000).
    let j702 = f.t.report(
        "entries_journal",
        json!({"org": org, "from": "2026-01-01", "to": "2026-03-31", "account": "70"}),
    );
    assert_eq!(j702.rows.len(), 2);
    let by_doc = f.t.report(
        "entries_journal",
        json!({"org": org, "from": "2026-01-01", "to": "2026-03-31", "document": f.sale_doc}),
    );
    assert_eq!(by_doc.rows.len(), 2);
}

#[test]
fn chess_sheet_matrix() {
    let mut f = fixture();
    let chess = f.t.report(
        "chess_sheet",
        json!({"org": f.org, "from": "2026-01-01", "to": "2026-03-31"}),
    );
    let row = |acc: &str| chess.find_row("account", acc).unwrap().clone();
    assert_eq!(row("31").amount_of("c36"), amount("20000.00"));
    assert_eq!(row("36").amount_of("c70"), amount("24000.00"));
    assert_eq!(row("63").amount_of("c31"), amount("15000.00"));
    assert_eq!(row("70").amount_of("c64"), amount("4000.00"));
    assert_eq!(row("92").amount_of("c31"), amount("1500.00"));
    assert_eq!(row("92").amount_of("total"), amount("1500.00"));
    assert_eq!(chess.total("c31"), amount("16500.00"));
    assert_eq!(chess.total("total"), amount("64500.00"));
    assert!(
        chess
            .columns
            .iter()
            .any(|c| c.key == "c64" && c.label == "64")
    );
    let detailed = f.t.report(
        "chess_sheet",
        json!({"org": f.org, "from": "2026-01-01", "to": "2026-03-31", "showSubaccounts": true}),
    );
    assert_eq!(
        detailed
            .find_row("account", "361")
            .unwrap()
            .amount_of("c702"),
        amount("24000.00")
    );
}

#[test]
fn subconto_analysis_by_counterparty() {
    let mut f = fixture();
    let r = f.t.report(
        "subconto_analysis",
        json!({"org": f.org, "from": "2026-01-01", "to": "2026-03-31", "kind": "counterparty"}),
    );
    let names: Vec<&str> = r
        .rows
        .iter()
        .map(|r| r.cells["subconto"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["Альфа", "Бета", "Гамма"]);
    let a = &r.rows[0];
    assert_eq!(a.amount_of("openDr"), amount("12000.00"));
    assert_eq!(a.amount_of("closeDr"), amount("16000.00"));
    assert_eq!(a.children[0].cells["account"], "361");
    let c = &r.rows[2];
    assert_eq!(c.amount_of("openCr"), amount("20000.00"));
    assert_eq!(c.amount_of("turnDr"), amount("15000.00"));
    assert_eq!(c.amount_of("closeCr"), amount("5000.00"));
    assert_eq!(c.children[0].cells["account"], "631");
    let one = f.t.report(
        "subconto_analysis",
        json!({"org": f.org, "from": "2026-01-01", "to": "2026-03-31", "kind": "counterparty", "value": f.cp_c}),
    );
    assert_eq!(one.rows.len(), 1);
    assert_eq!(one.total("closeCr"), amount("5000.00"));
    let err = f.t.err(
        "report.run",
        json!({"code": "subconto_analysis", "params": {"org": f.org, "from": "2026-01-01", "to": "2026-03-31", "kind": "planet"}}),
    );
    assert_eq!(err.code, 1001);
}

#[test]
fn document_movements_report_and_rpc() {
    let mut f = fixture();
    let r = f.t.report("document_movements", json!({"id": f.sale_doc}));
    assert_eq!(r.rows[0].cells["kind"], "Бухгалтерські проводки");
    assert_eq!(r.rows[0].children.len(), 2);
    assert_eq!(r.total("amount"), amount("28000.00"));
    // Drill-downs sit on visible columns only (the report has no date/document columns).
    let columns: Vec<&str> = r.columns.iter().map(|c| c.key.as_str()).collect();
    for row in &r.rows[0].children {
        assert!(!row.drill.is_empty());
        for key in row.drill.keys() {
            assert!(
                columns.contains(&key.as_str()),
                "drill on hidden cell {key}"
            );
        }
    }
    let m = f.t.ok("doc.movements.get", json!({"id": f.sale_doc}));
    assert_eq!(m["gl"].as_array().unwrap().len(), 2);
    assert_eq!(m["gl"][0]["dr"], "361");
    assert_eq!(m["gl"][0]["cr$"], "Дохід від реалізації товарів");
    assert_eq!(m["gl"][0]["drSub$"][0], json!("Альфа"));
    assert_eq!(m["gl"][0]["amount"], "24000.00");
    assert_eq!(m["gl"][0]["lineNo"], 1);
    assert_eq!(m["gl"][0]["source"], "primary");
    // Дт 361 moves the settlements register (stage 2 of the manual operation)
    let regs = serde_json::to_string(&m["registers"]).unwrap();
    assert!(regs.contains("settlements"), "{regs}");
}

#[test]
fn report_errors() {
    let mut f = fixture();
    // An unknown report is an error of the field `code` with the list to choose from (api-gaps
    // п. 3).
    let err = f.t.err("report.run", json!({"code": "nope", "params": {}}));
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "code");
    let err = f.t.err("report.run", json!({"code": "trial_balance", "params": {"org": f.org, "from": "2026-03-01", "to": "2026-01-01"}}));
    assert_eq!(err.code, 1001);
    assert_eq!(err.message, "Початок періоду пізніший за кінець");
    let err = f.t.err("report.run", json!({"code": "account_card", "params": {"org": f.org, "from": "2026-01-01", "to": "2026-01-31"}}));
    assert_eq!(err.message, "Не заповнено поле «Рахунок»");
    let err = f.t.err("report.run", json!({"code": "account_card", "params": {"org": f.org, "from": "2026-01-01", "to": "2026-01-31", "account": "999"}}));
    assert_eq!(err.message, "Рахунок «999» відсутній у плані рахунків");
}

#[test]
fn manual_operation_rules() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ");
    let bank = t.test_holder(org, "bank_account");
    // Money to pay from: 311 moves the core's `cash` register, whose balance is controlled.
    t.opening(org, "2025-12-31", &[("311", "10000", "")]);
    // no comment
    let doc = t.doc_json(
        "manual_operation",
        org,
        "2026-03-01",
        json!({}),
        json!({"entries": [entry("92", "311", "10")]}),
    );
    let err = t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.data["messages"][0]["field"], "comment");
    // synthetic account with sub-accounts
    let mut doc = t.doc_json(
        "manual_operation",
        org,
        "2026-03-01",
        json!({}),
        json!({"entries": [entry("36", "702", "10")]}),
    );
    doc["comment"] = json!("x");
    let err = t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.data["messages"][0]["field"], "entries[0].dr");
    assert!(err.message.contains("має субрахунки"));
    // off-balance with balance account
    let mut doc = t.doc_json(
        "manual_operation",
        org,
        "2026-03-01",
        json!({}),
        json!({"entries": [{"dr": "01", "cr": "311", "amount": "10", "crSub1": bank}]}),
    );
    doc["comment"] = json!("x");
    let err = t.err("doc.save", json!({"doc": doc, "post": true}));
    assert!(err.message.contains("забалансовий"), "{}", err.message);
    // Quantity goes to the quantity side, currency to the currency side.
    let usd = t.currency("USD");
    let mut doc = t.doc_json(
        "manual_operation",
        org,
        "2026-03-01",
        json!({}),
        json!({"entries": [
            {"dr": "281", "cr": "631", "amount": "100", "qty": "5"},
            {"dr": "312", "cr": "311", "amount": "4100", "currency": usd, "curAmount": "100"}
        ]}),
    );
    doc["comment"] = json!("Перевірка");
    let saved = t.save_doc(doc, true);
    assert_eq!(saved["totals"]["amount"], "4200.00");
    let id = Id::parse(saved["id"].as_str().unwrap()).unwrap();
    let e = t.entries(id);
    assert_eq!(e[0].entry.dr_qty, Some(Qty::from_int(5)));
    assert_eq!(e[0].entry.cr_qty, None);
    assert_eq!(e[1].entry.dr_currency_code().as_deref(), Some("USD"));
    assert_eq!(e[1].entry.cr_currency_code(), None);
    let bal = t.read(|ctx| {
        ctx.account_balance(
            &org,
            &AccountQuery::new("312").by_currency(),
            MomentBound::end_of_day(date("2026-03-01")),
        )
    });
    assert_eq!(bal[0].currency.as_deref(), Some("USD"));
    assert_eq!(bal[0].cur().map(|c| c.amount()), Some(amount("100.00")));
    assert_eq!(bal[0].dr, amount("4100.00"));
}

/// A balance not broken down by currency has no currency amount: 100 USD and 100 EUR on 312 are not
/// «200». Broken down by currency, every row has its own amount, and totalling them is an error,
/// not a sum.
#[test]
fn balance_in_currency_only_by_currency() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ");
    let (usd, eur) = (t.currency("USD"), t.currency("EUR"));
    let (usd_acc, eur_acc) = (
        t.bank_account(org, "Рахунок USD", "USD", json!({})),
        t.bank_account(org, "Рахунок EUR", "EUR", json!({})),
    );
    let mut doc = t.doc_json(
        "manual_operation",
        org,
        "2026-03-01",
        json!({}),
        json!({"entries": [
            {"dr": "312", "drSub1": usd_acc, "cr": "46", "amount": "4100", "currency": usd, "curAmount": "100"},
            {"dr": "312", "drSub1": eur_acc, "cr": "46", "amount": "4500", "currency": eur, "curAmount": "100"}
        ]}),
    );
    doc["comment"] = json!("Дві валюти на одному рахунку");
    t.save_doc(doc, true);
    let at = MomentBound::end_of_day(date("2026-03-01"));
    let (from, to) = (date("2026-03-01"), date("2026-03-01"));
    let flat = t.read(|ctx| ctx.account_balance(&org, &AccountQuery::new("312"), at));
    assert_eq!(flat.len(), 1);
    assert_eq!(flat[0].dr, amount("8600.00"));
    assert_eq!((flat[0].currency.clone(), flat[0].cur()), (None, None));
    assert_eq!(AccBalanceRow::cur_total(&flat), Ok(None));
    let turns = t.read(|ctx| ctx.account_turnovers(&org, &AccountQuery::new("312"), from, to));
    assert_eq!((turns[0].cur_debit(), turns[0].cur_credit()), (None, None));
    let by = t.read(|ctx| ctx.account_balance(&org, &AccountQuery::new("312").by_currency(), at));
    let cur: Vec<String> = by
        .iter()
        .filter_map(|r| r.cur().map(|c| c.format_ua()))
        .collect();
    assert_eq!(cur.len(), 2, "{cur:?}");
    let err = AccBalanceRow::cur_total(&by).unwrap_err().to_string();
    assert!(err.contains("Не можна додати суми"), "{err}");
}

/// The receivables of one key (account × debtor × contract) in two currencies are two debts, each
/// aged over the debits of its own currency (`settlements::aging`); the debtor has the type of the
/// account's analytics (an employee on 372, never a counterparty). The numbers are those of the
/// former scenario `closing/doubtful-debts-aging-two-currencies`: 1 000 USD × 41 on 15.06, 500 EUR
/// × 45 on 10.12, 200 EUR × 45 returned on 20.12 → 1 000 USD = 41 000,00 from 15.06 (199 days) and
/// 300 EUR = 13 500,00 from 10.12 (21 days), not «1 300» of a mixed currency.
#[test]
fn aging_of_one_key_by_currency_and_typed_debtor() {
    use engine::settlements::aging::{Debtor, aged_receivables};
    let mut t = TestApp::new();
    let org = t.org("ТОВ");
    let (usd, eur) = (t.currency("USD"), t.currency("EUR"));
    let emp = t.employee(org, "Коваль Андрій", json!({}));
    let post = |t: &mut TestApp, day: &str, entry: Value| {
        let mut doc = t.doc_json(
            "manual_operation",
            org,
            day,
            json!({}),
            json!({"entries": [entry]}),
        );
        doc["comment"] = json!("Підзвітні суми у двох валютах");
        t.save_doc(doc, true);
    };
    post(
        &mut t,
        "2026-06-15",
        json!({"dr": "372", "drSub1": emp, "cr": "46", "amount": "41000", "currency": usd, "curAmount": "1000"}),
    );
    post(
        &mut t,
        "2026-12-10",
        json!({"dr": "372", "drSub1": emp, "cr": "46", "amount": "22500", "currency": eur, "curAmount": "500"}),
    );
    post(
        &mut t,
        "2026-12-20",
        json!({"dr": "46", "cr": "372", "crSub1": emp, "amount": "9000", "currency": eur, "curAmount": "200"}),
    );
    type Aged = (Amount, Vec<(String, i64, Amount)>);
    let mut got: Vec<Aged> = t
        .read(|ctx| aged_receivables(ctx, &org, &["372".to_string()], date("2026-12-31")))
        .into_iter()
        .map(|r| {
            assert_eq!(r.debtor, Debtor::Employee(engine::typed::Ref::new(emp)));
            assert_eq!(r.debtor.counterparty(), None);
            let parts = r
                .parts
                .iter()
                .map(|p| (p.since.to_string(), p.days, p.amount))
                .collect();
            (r.balance, parts)
        })
        .collect();
    got.sort_by_key(|g| g.0);
    assert_eq!(
        got,
        vec![
            (
                amount("13500"),
                vec![("2026-12-10".into(), 21, amount("13500"))]
            ),
            (
                amount("41000"),
                vec![("2026-06-15".into(), 199, amount("41000"))]
            ),
        ]
    );
}

/// A debtor of another kind of analytics (a sub-account of 377 kept by «Підрозділи», as a module
/// adds a kind to an account) is an item of its catalog: every kind in the chart is one the
/// application registers, and each holds an object (`engine.subconto_matches_kind`). A stored value
/// that is not an id means a damaged database: the aging names it by its analytics and account
/// instead of silently leaving it out of the reserve as a receivable «without a debtor». A damaged
/// counterparty on 361 is named the same way, by its analytics label and account, not «аналітика
/// рахунку розрахунків».
#[test]
fn a_damaged_debtor_of_any_kind_is_named_by_its_analytics_and_account() {
    use engine::settlements::aging::{Debtor, aged_receivables};
    let mut t = TestApp::new();
    let org = t.org("ТОВ");
    let cp = t.counterparty("Покупець");
    let shop = t.catalog("division", "Цех № 1", json!({"org": org}));
    let mut sub = t.read(|ctx| ctx.account("377")).expect("377 in the chart");
    sub.code = "3779".into();
    sub.name = "Розрахунки з цехами".into();
    sub.parent_code = Some("377".into());
    sub.currency = false;
    sub.subconto = vec!["division".into()];
    t.write(|c| engine::testing::raw(c).upsert_account(&sub));
    manual(
        &mut t,
        org,
        "2026-06-15",
        vec![
            json!({"dr": "3779", "drSub1": shop, "cr": "46", "amount": "1000"}),
            json!({"dr": "361", "drSub1": cp, "cr": "46", "amount": "500"}),
        ],
    );
    let at = date("2026-12-31");
    let aged = |t: &TestApp, account: &str| {
        t.read(|ctx| Ok(aged_receivables(ctx, &org, &[account.to_string()], at)))
    };
    let debtors = |r: Result<Vec<engine::settlements::aging::Receivable>>| {
        r.unwrap()
            .into_iter()
            .map(|r| (r.debtor, r.balance))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        debtors(aged(&t, "3779")),
        vec![(
            Debtor::Other {
                kind: "division".into(),
                id: shop
            },
            amount("1000")
        )]
    );
    assert_eq!(
        debtors(aged(&t, "361")),
        vec![(
            Debtor::Counterparty(engine::typed::Ref::new(cp)),
            amount("500")
        )]
    );
    // The database is damaged past the writer: the debtor of both entries is not an id.
    t.write(|ctx| {
        engine::testing::unguarded(|| {
            ctx.test_conn().execute_batch(
                "UPDATE led_core_gl_entries SET dr_sub1 = 'ЗЛАМАНО' WHERE dr_account IN ('3779', '361')",
            )
        })?;
        Ok(())
    });
    engine::storage::tiers::rebuild_all(&t.app, &mut t.conn).unwrap();
    for (account, analytics) in [("3779", "Підрозділи"), ("361", "Контрагенти")]
    {
        let err = aged(&t, account)
            .expect_err("a damaged debtor is no receivable without one")
            .to_string();
        assert!(
            err.contains(&format!(
                "некоректний ідентифікатор «ЗЛАМАНО» (аналітика «{analytics}» рахунку {account})"
            )),
            "{err}"
        );
    }
}

#[test]
fn opening_balance_register_tabs() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ");
    let wh = t.warehouse("Основний склад");
    let sugar = t.goods("Цукор");
    let cp = t.counterparty("Покупець");
    let sup = t.counterparty("Постачальник");
    let contract = t.contract(org, engine::typed::Ref::new(cp), "SALE");
    let id = t.post_doc(
        "opening_balance",
        org,
        "2025-12-31",
        json!({}),
        json!({
            "stock": [{"warehouse": wh, "item": sugar, "qty": "10", "amount": "250"}],
            "settlements": [
                {"counterparty": cp, "contract": contract, "side": "CUSTOMER", "amount": "1200"},
                {"counterparty": sup, "side": "SUPPLIER", "amount": "-300"}
            ]
        }),
    );
    let triples = t.entry_triples(id);
    assert_eq!(
        triples,
        vec![
            ("281".into(), "00".into(), amount("250.00")),
            ("361".into(), "00".into(), amount("1200.00")),
            ("371".into(), "00".into(), amount("300.00")),
        ]
    );
    let end = MomentBound::end_of_day(date("2025-12-31"));
    let stock = t.read(|ctx| {
        ctx.balance(
            "stock",
            &org,
            end,
            &DimFilter::new().eq("item", sugar),
            &["warehouse", "batch"],
        )
    });
    assert_eq!(stock.len(), 1);
    assert_eq!(stock[0].qty("qty").unwrap(), Qty::from_int(10));
    assert_eq!(stock[0].amount("amount").unwrap(), amount("250.00"));
    assert_eq!(
        stock[0].dim_id("batch").unwrap(),
        Some(id),
        "the opening document is the batch"
    );
    let st = t.read(|ctx| {
        ctx.balance(
            "settlements",
            &org,
            end,
            &DimFilter::new(),
            &["counterparty", "side"],
        )
    });
    let cust = st
        .iter()
        .find(|r| r.dim("side") == Some("CUSTOMER"))
        .unwrap();
    assert_eq!(cust.amount("amount").unwrap(), amount("1200.00"));
    let supp = st
        .iter()
        .find(|r| r.dim("side") == Some("SUPPLIER"))
        .unwrap();
    // An advance paid to a supplier is a negative balance.
    assert_eq!(supp.amount("amount").unwrap(), amount("-300.00"));
    // A contract of another counterparty is rejected.
    let other = t.contract(org, engine::typed::Ref::new(sup), "PURCHASE");
    let doc = t.doc_json(
        "opening_balance",
        org,
        "2025-12-31",
        json!({}),
        json!({"settlements": [{"counterparty": cp, "contract": other, "side": "CUSTOMER", "amount": "1"}]}),
    );
    let err = t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.data["messages"][0]["field"], "settlements[0].contract");
    // empty document
    let doc = t.doc_json("opening_balance", org, "2025-12-31", json!({}), json!({}));
    let err = t.err("doc.save", json!({"doc": doc, "post": true}));
    assert!(err.message.contains("не містить жодного рядка"));
    // A row with both sides.
    let doc = t.doc_json(
        "opening_balance",
        org,
        "2025-12-31",
        json!({}),
        json!({"accounts": [{"account": "311", "dr": "1", "cr": "1"}]}),
    );
    let err = t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.data["messages"][0]["field"], "accounts[0].dr");
}

#[test]
fn opening_settlements_with_vat_record_the_first_event() {
    // ПКУ п. 187.1: the VAT of an opening debt was charged on the shipment of the previous
    // period, the VAT of an opening advance on its payment; the opening document records that
    // state in `vat_events` so that paying the debt does not raise a second tax invoice. A debt
    // is a past shipment even without VAT in it, so it is always recorded.
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Залишки»");
    let buyer = t.counterparty("Покупець");
    let sale = t.contract(org, engine::typed::Ref::new(buyer), "SALE");
    let supplier = t.counterparty("Постачальник");
    let purchase = t.contract(org, engine::typed::Ref::new(supplier), "PURCHASE");
    let foreign = t.catalog(
        "counterparty",
        "Coffee Import GmbH",
        json!({"kind": "NONRESIDENT"}),
    );
    // The mode of a contract with a nonresident buyer is chosen, the export decides
    let export = t.catalog(
        "contract",
        "Контракт E-1",
        json!({"org": org, "counterparty": foreign, "kind": "SALE", "vatMode": "EXPORT"}),
    );
    let id = t.post_doc(
        "opening_balance",
        org,
        "2025-12-31",
        json!({}),
        json!({"settlements": [
            // 1 200.00 incl. VAT 20% = 200.00 (1 200 × 20 / 120)
            {"counterparty": buyer, "contract": sale, "side": "CUSTOMER", "amount": "1200",
             "vatAmount": "200"},
            // An advance received 107.00 incl. VAT 7% = 7.00 (107 × 7 / 107).
            {"counterparty": buyer, "contract": sale, "side": "CUSTOMER", "amount": "-107",
             "vatAmount": "7"},
            // We owe 600.00 incl. VAT 100.00.
            {"counterparty": supplier, "contract": purchase, "side": "SUPPLIER", "amount": "600",
             "vatAmount": "100"},
            // An issued advance of 1 000.00 with VAT 150.00: no standard rate gives that share.
            {"counterparty": supplier, "contract": purchase, "side": "SUPPLIER", "amount": "-1000",
             "vatAmount": "150"},
            // A debt without VAT (a supplier that is not a VAT payer, an exempt supply): the
            // shipment still happened before the opening date (ПКУ п. 198.2), so it is an event.
            {"counterparty": supplier, "contract": purchase, "side": "SUPPLIER", "amount": "50"},
            // An advance without VAT was not a first event with tax: no event.
            {"counterparty": supplier, "contract": purchase, "side": "SUPPLIER", "amount": "-30"},
            // An export contract without VAT: its payments are never a first event (п. 187.1,
            // 187.11 ПКУ), so there is no event.
            {"counterparty": foreign, "contract": export, "side": "CUSTOMER", "amount": "500"}
        ]}),
    );
    let events = t.read(|ctx| ctx.movements(&MovementQuery::new("vat_events", org)));
    let got: Vec<(String, String, Amount, Amount, i64, Option<String>)> = events
        .iter()
        .map(|m| {
            assert_eq!(m.recorder_id, id);
            assert_eq!(m.sign, 1);
            (
                m.row.dim("direction").unwrap().to_string(),
                m.row.dim("event").unwrap().to_string(),
                m.row.amount("amountWithVat").unwrap(),
                m.row.amount("vatAmount").unwrap(),
                m.row.int("rateBp").unwrap(),
                m.attrs
                    .as_ref()
                    .and_then(|a| a["vatRate"].as_str())
                    .map(str::to_string),
            )
        })
        .collect();
    assert_eq!(
        got,
        vec![
            (
                "OUT".into(),
                "SHIPMENT".into(),
                amount("1200.00"),
                amount("200.00"),
                2000,
                Some("20".into())
            ),
            (
                "OUT".into(),
                "PAYMENT".into(),
                amount("107.00"),
                amount("7.00"),
                700,
                Some("7".into())
            ),
            (
                "IN".into(),
                "SHIPMENT".into(),
                amount("600.00"),
                amount("100.00"),
                2000,
                Some("20".into())
            ),
            (
                "IN".into(),
                "PAYMENT".into(),
                amount("1000.00"),
                amount("150.00"),
                0,
                None
            ),
            (
                "IN".into(),
                "SHIPMENT".into(),
                amount("50.00"),
                amount("0.00"),
                0,
                None
            ),
        ]
    );

    // An organization that is not a VAT payer records no events.
    let non_payer = t.catalog(
        "organization",
        "ФОП Неплатник",
        json!({"edrpou": "3000000999", "taxSystem": "SINGLE_3", "vatPayer": false}),
    );
    let contract = t.contract(non_payer, engine::typed::Ref::new(buyer), "SALE");
    t.post_doc(
        "opening_balance",
        non_payer,
        "2025-12-31",
        json!({}),
        json!({"settlements": [{"counterparty": buyer, "contract": contract, "side": "CUSTOMER",
                                "amount": "1200", "vatAmount": "200"}]}),
    );
    let none = t.read(|ctx| ctx.movements(&MovementQuery::new("vat_events", non_payer)));
    assert!(none.is_empty());
}

#[test]
fn off_balance_accounts_are_single_sided_and_outside_totals() {
    use engine::testing::FnDocument;
    let mut t = TestApp::builder()
        .configure(|app| {
            app.document(FnDocument::new(
                DocumentTypeMeta::new("test_rent_in", "Оренда ОЗ", "Оренда ОЗ", "test")
                    .field(FieldMeta::amount("amount", "Вартість").required()),
                |_, doc| {
                    let mut set = MovementSet::new();
                    set.entry(
                        GlEntry::debit_only("01", doc.header.get_amount("amount")?)
                            .content("Отримано в оренду"),
                    );
                    Ok(set)
                },
            ));
        })
        .build();
    let org = t.org("ТОВ");
    t.manual(org, "2026-01-15", &[("92", "685", "300")]);
    let id = t.post_doc(
        "test_rent_in",
        org,
        "2026-01-10",
        json!({"amount": "50000"}),
        json!({}),
    );
    assert_eq!(
        t.entry_triples(id),
        vec![("01".into(), "".into(), amount("50000.00"))]
    );
    let tb = t.trial_balance(org, "2026-01-01", "2026-01-31");
    // Balance totals contain only the balance-sheet entry: 300 / 300.
    assert_eq!(tb.total("turnDr"), amount("300.00"));
    assert_eq!(tb.total("turnCr"), amount("300.00"));
    let r01 = tb.rows.last().unwrap();
    assert_eq!(r01.cells["account"], "01");
    assert_eq!(r01.amount_of("turnDr"), amount("50000.00"));
    assert_eq!(r01.amount_of("closeDr"), amount("50000.00"));
    let card = t.report(
        "account_card",
        json!({"org": org, "from": "2026-01-01", "to": "2026-01-31", "account": "01"}),
    );
    assert_eq!(card.total("closeDr"), amount("50000.00"));
    assert_eq!(card.rows[1].cells["cr"], "");
}

#[test]
fn an_opening_debt_of_a_nonresident_bears_vat_by_the_mode_of_the_contract() {
    // The contract's mode decides, not the buyer's residence: goods handed over in Ukraine under an
    // ordinary-mode contract bear VAT as for a resident (1 200.00 × 20 / 120 = 200.00), and an
    // export contract none (0 %, пп. 195.1.1 ПКУ).
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Залишки»");
    let foreign = t.catalog(
        "counterparty",
        "Baltic Trade OÜ",
        json!({"kind": "NONRESIDENT"}),
    );
    let plain = t.catalog(
        "contract",
        "Договір BT-1",
        json!({"org": org, "counterparty": foreign, "kind": "SALE", "vatMode": "INCLUDED"}),
    );
    let export = t.catalog(
        "contract",
        "Контракт E-1",
        json!({"org": org, "counterparty": foreign, "kind": "SALE", "vatMode": "EXPORT"}),
    );
    let vat = |t: &TestApp, contract: Id| {
        t.read(|ctx| {
            engine::opening::debt_vat_default(
                ctx,
                &engine::opening::OpeningDebt {
                    org_vat_payer: true,
                    counterparty: &foreign,
                    contract: Some(&contract),
                    side: "CUSTOMER",
                    currency: None,
                    amount: amount("1200"),
                    on: date("2025-12-31"),
                },
            )
        })
    };
    assert_eq!(vat(&t, plain), amount("200"));
    assert_eq!(vat(&t, export), Amount::ZERO);
}
