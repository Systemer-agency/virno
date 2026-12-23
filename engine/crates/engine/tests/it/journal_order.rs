//! Registers of the journal-order form on the common builder: `journal_order`, `register_356`,
//! `general_ledger`, `register_report` and the subconto filter of `entries_journal`. Numbers are
//! computed by hand from each test's entries.
//!
//! Norms: наказ МФУ від 29.12.2000 № 356 «Методичні рекомендації по застосуванню регістрів
//! бухгалтерського обліку» — п. 7 (аналітика = синтетика), п. 9 (сторно), п. 10–12 (Головна книга),
//! п. 22 (сальдо на кінець), прикінцеві положення (підсумок горизонтально = вертикально).

use engine::prelude::*;
use engine::report::{GeneralLedger, JournalOrder, Register356, RegisterReport};
use engine::testing::{FnDocument, TestApp, amount};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

/// A stock movement: receipt (`sign` = 1) or expense of a warehouse × item.
fn stock_doc() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new("test_stock", "Рух товарів", "Рухи товарів", "test")
            .field(FieldMeta::reference("warehouse", "Склад", "warehouse"))
            .field(FieldMeta::reference("item", "Номенклатура", "item"))
            .field(FieldMeta::qty("qty", "Кількість"))
            .field(FieldMeta::amount("amount", "Сума"))
            .field(FieldMeta::int("sign", "Знак")),
        |_, doc| {
            let h = &doc.header;
            let (wh, item) = (h.req_id("warehouse", "")?, h.req_id("item", "")?);
            let (qty, sum) = (h.get_qty("qty")?, h.get_amount("amount")?);
            let receipt = h.get_i64("sign")? > 0;
            let mut set = MovementSet::new();
            let m = if receipt {
                RegMovement::receipt("stock")
            } else {
                RegMovement::expense("stock")
            };
            set.movement(
                m.dim("warehouse", wh)
                    .dim("item", item)
                    .qty("qty", qty)
                    .amount("amount", sum),
            );
            Ok(set)
        },
    )
}

struct Demo {
    t: TestApp,
    org: Id,
    alfa: Id,
    beta: Id,
    supplier: Id,
}

impl Demo {
    fn report(&mut self, code: &str, extra: Value) -> ReportResult {
        let mut params = json!({"org": self.org, "from": "2026-03-01", "to": "2026-03-31"});
        for (k, v) in extra.as_object().unwrap() {
            params[k] = v.clone();
        }
        run(&mut self.t, code, params)
    }
}

/// Runs a report through `report.run` when the engine registers it, else directly.
fn run(t: &mut TestApp, code: &str, params: Value) -> ReportResult {
    let registered = t.read(|ctx| Ok(ctx.app().report(code).is_ok()));
    if registered {
        return t.report(code, params);
    }
    t.read(|ctx| match code {
        "journal_order" => JournalOrder.run(ctx, &params),
        "register_356" => Register356.run(ctx, &params),
        "general_ledger" => GeneralLedger.run(ctx, &params),
        "register_report" => RegisterReport.run(ctx, &params),
        other => ctx.app().report(other)?.run(ctx, &params),
    })
}

fn run_err(t: &mut TestApp, code: &str, params: Value) -> Vec<(String, String)> {
    let r = t.read(|ctx| {
        let res = match code {
            "journal_order" => JournalOrder.run(ctx, &params),
            "register_356" => Register356.run(ctx, &params),
            "general_ledger" => GeneralLedger.run(ctx, &params),
            "register_report" => RegisterReport.run(ctx, &params),
            other => ctx.app().report(other)?.run(ctx, &params),
        };
        Ok(res)
    });
    match r {
        Err(Error::Validation { messages }) => messages
            .into_iter()
            .map(|m| (m.field.clone(), m.message.clone()))
            .collect(),
        other => panic!("expected a validation error, got {other:?}"),
    }
}

/// The entries of the test (March 2026 unless stated):
/// * 10.02: Дт 301 Кт 401 20 000 (opening cash), Дт 361 Альфа Кт 701 5 000 (opening debt);
/// * 03.03: Дт 361 Альфа Кт 701 12 000; 06.03: Дт 361 Бета Кт 701 6 000;
/// * 05.03: Дт 311 Кт 361 Альфа 10 000; 07.03: Дт 311 Кт 361 Бета 6 000;
/// * 10.03: Дт 301 Кт 311 1 000; 12.03: Дт 283 Кт 631 Постачальник 3 000;
/// * 14.03: Дт 631 Постачальник Кт 311 2 000; 20.03: Дт 902 Кт 283 −100 (red storno; Кт 281 ручною операцією не проводиться).
fn demo() -> Demo {
    let mut t = TestApp::builder()
        .configure(|app| {
            app.document(stock_doc());
        })
        .build();
    let org = t.org("ТОВ «Регістри»");
    let alfa = t.counterparty("Альфа");
    let beta = t.counterparty("Бета");
    let supplier = t.counterparty("Постачальник");
    let ops: &[(&str, Value)] = &[
        (
            "2026-02-10",
            json!([{"dr": "301", "cr": "401", "amount": "20000"},
                   {"dr": "361", "drSub1": alfa, "cr": "701", "amount": "5000"}]),
        ),
        (
            "2026-03-03",
            json!([{"dr": "361", "drSub1": alfa, "cr": "701", "amount": "12000"}]),
        ),
        (
            "2026-03-05",
            json!([{"dr": "311", "cr": "361", "crSub1": alfa, "amount": "10000"}]),
        ),
        (
            "2026-03-06",
            json!([{"dr": "361", "drSub1": beta, "cr": "701", "amount": "6000"}]),
        ),
        (
            "2026-03-07",
            json!([{"dr": "311", "cr": "361", "crSub1": beta, "amount": "6000"}]),
        ),
        (
            "2026-03-10",
            json!([{"dr": "301", "cr": "311", "amount": "1000"}]),
        ),
        (
            "2026-03-12",
            json!([{"dr": "283", "cr": "631", "crSub1": supplier, "amount": "3000"}]),
        ),
        (
            "2026-03-14",
            json!([{"dr": "631", "drSub1": supplier, "cr": "311", "amount": "2000"}]),
        ),
        (
            "2026-03-20",
            json!([{"dr": "902", "cr": "283", "amount": "-100"}]),
        ),
    ];
    for (date, entries) in ops {
        let mut doc = t.doc_json(
            "manual_operation",
            org,
            date,
            json!({}),
            json!({"entries": entries}),
        );
        doc["comment"] = json!("Тестова операція");
        t.save_doc(doc, true);
    }
    Demo {
        t,
        org,
        alfa,
        beta,
        supplier,
    }
}

fn cell(row: &ReportRow, key: &str) -> Amount {
    row.amount_of(key)
}

fn row<'a>(r: &'a ReportResult, name: &str) -> &'a ReportRow {
    r.all_rows()
        .into_iter()
        .find(|x| {
            x.cells.get("rowName").and_then(Value::as_str) == Some(name)
                || x.cells.get("row").and_then(Value::as_str) == Some(name)
        })
        .unwrap_or_else(|| panic!("row «{name}» in {:#?}", r.rows))
}

fn keys(r: &ReportResult) -> Vec<&str> {
    r.columns.iter().map(|c| c.key.as_str()).collect()
}

#[test]
fn journal_3_matrix_rows_are_debits_columns_are_credits_and_both_ways_sum_up() {
    let mut d = demo();
    let zh3 = d.report("register_356", json!({"form": "ZH3_1"}));
    assert_eq!(zh3.title, "Журнал 3, розділ I");
    assert!(
        zh3.subtitle
            // наказ № 356 у ред. від 06.11.2023, п. 27: 18 (крім 184), 34, 36, 37, 38, 51, 62, 63, 68
            .contains("за кредитом рахунків 181, 182, 183, 34, 36, 37, 38, 51, 62, 63, 68")
    );
    assert!(zh3.subtitle.contains("Наказ Мінфіну № 356, п. 27"));
    // columns: only the credited accounts with turnovers (36 and 63), then «Усього»
    assert_eq!(
        keys(&zh3),
        vec!["row", "rowName", "cr_36", "cr_63", "crTotal"]
    );
    let c36 = &zh3.columns[2];
    assert_eq!(c36.group.as_deref(), Some("Кредит рахунків"));
    assert!(c36.hint.as_deref().unwrap().starts_with("36 «"));
    assert_eq!(zh3.columns[0].label, "Дебет рахунків");
    // Дт 31 Кт 36: 10 000 + 6 000; Дт 28 Кт 63: 3 000
    let r31 = row(&zh3, "31");
    assert_eq!(cell(r31, "cr_36"), amount("16000"));
    assert_eq!(cell(r31, "crTotal"), amount("16000"));
    assert_eq!(cell(row(&zh3, "28"), "cr_63"), amount("3000"));
    assert_eq!(zh3.total("cr_36"), amount("16000"));
    assert_eq!(zh3.total("cr_63"), amount("3000"));
    // Horizontal = vertical (прикінцеві положення наказу № 356).
    let by_rows: Amount = zh3.rows.iter().map(|r| cell(r, "crTotal")).sum();
    let by_cols = zh3.total("cr_36") + zh3.total("cr_63");
    assert_eq!(by_rows, zh3.total("crTotal"));
    assert_eq!(by_cols, zh3.total("crTotal"));
    // The cell drills to the entries of exactly that correspondence.
    let Some(Drill::Report { code, params }) = r31.drill.get("cr_36") else {
        panic!("drill of the cell");
    };
    assert_eq!(code, "entries_journal");
    assert_eq!(params["dr"], json!("31"));
    assert_eq!(params["cr"], json!("36"));
    let journal = run(&mut d.t, code, params.clone());
    assert_eq!(journal.rows.len(), 2);
    assert_eq!(journal.total("amount"), amount("16000"));
}

#[test]
fn statement_3_1_by_counterparties_agrees_with_journal_3_and_the_trial_balance() {
    let mut d = demo();
    let v31 = d.report("register_356", json!({"form": "V3_1"}));
    assert_eq!(v31.columns[0].key, "rowName");
    assert_eq!(v31.columns[0].label, "Контрагенти");
    let alfa = row(&v31, "Альфа");
    // Opening 5 000 (10.02), debit 12 000, credit 10 000, closing 7 000 (п. 22).
    assert_eq!(cell(alfa, "openDr"), amount("5000"));
    assert_eq!(cell(alfa, "dr_70"), amount("12000"));
    assert_eq!(cell(alfa, "cr_31"), amount("10000"));
    assert_eq!(cell(alfa, "closeDr"), amount("7000"));
    let beta = row(&v31, "Бета");
    assert_eq!(cell(beta, "drTotal"), amount("6000"));
    assert_eq!(cell(beta, "crTotal"), amount("6000"));
    assert_eq!(cell(beta, "closeDr"), Amount::ZERO);
    // п. 29.1: the statement total goes to column 36 of Журнал 3.
    let zh3 = d.report("register_356", json!({"form": "ZH3_1"}));
    assert_eq!(v31.total("crTotal"), zh3.total("cr_36"));
    // п. 7: analytics = synthetics on the last day of the month
    let tb = run(
        &mut d.t,
        "trial_balance",
        json!({"org": d.org, "from": "2026-03-01", "to": "2026-03-31", "account": "36"}),
    );
    assert_eq!(v31.total("closeDr"), tb.total("closeDr"));
    assert_eq!(v31.total("openDr"), tb.total("openDr"));
    // Drilling into «Бета × Кт 36 в Дт 31» returns only the entries of Бета.
    let Some(Drill::Report { code, params }) = beta.drill.get("cr_31") else {
        panic!("drill");
    };
    assert_eq!(params["sub1"], json!(d.beta));
    assert_eq!(params["sub1$"], json!("Бета"));
    let journal = run(&mut d.t, code, params.clone());
    assert_eq!(journal.rows.len(), 1);
    assert_eq!(journal.total("amount"), amount("6000"));
    // The name opens the account card of the counterparty.
    let Some(Drill::Report { code, params }) = alfa.drill.get("rowName") else {
        panic!("drill of the name");
    };
    assert_eq!(code, "account_card");
    assert_eq!(params["sub1"], json!(d.alfa));
}

#[test]
fn statement_3_3_with_documents_lists_the_documents_of_each_supplier() {
    let mut d = demo();
    let r = d.report(
        "journal_order",
        json!({"account": "63", "side": "BOTH", "rows": "SUBCONTO", "withDocuments": true}),
    );
    let s = row(&r, "Постачальник");
    assert_eq!(s.style, RowStyle::Group);
    assert_eq!(cell(s, "cr_28"), amount("3000"));
    assert_eq!(cell(s, "dr_31"), amount("2000"));
    assert_eq!(cell(s, "closeCr"), amount("1000"));
    assert_eq!(s.children.len(), 2);
    let doc = &s.children[0];
    assert!(matches!(
        doc.drill.get("rowName"),
        Some(Drill::Document { .. })
    ));
    // Document rows have no balance of their own.
    assert!(doc.cells.get("closeCr").is_none());
    let _ = d.supplier;
}

#[test]
fn journal_order_of_a_cash_account_goes_by_days_with_balances_in_rows() {
    let mut d = demo();
    // Default rows for 31: by days; the journal-order is the credit side.
    let r = d.report("journal_order", json!({"account": "311"}));
    assert!(r.title.starts_with("Журнал-ордер за рахунком 311 «"));
    assert_eq!(
        r.columns
            .iter()
            .find(|c| c.key == "cr_30")
            .unwrap()
            .group
            .as_deref(),
        Some("З кредиту рахунку 311 в дебет рахунків")
    );
    assert_eq!(r.rows[0].cells["rowName"], json!("Сальдо на початок"));
    assert_eq!(cell(row(&r, "10.03.2026"), "cr_30"), amount("1000"));
    assert_eq!(cell(row(&r, "14.03.2026"), "cr_63"), amount("2000"));
    // The rows close the register as on paper; there is no separate totals line (it would repeat
    // them).
    assert_eq!(
        cell(row(&r, "Обороти за період"), "crTotal"),
        amount("3000")
    );
    assert!(r.totals.is_empty());
    // 0 + 16 000 − 3 000
    let last = r.rows.last().unwrap();
    assert_eq!(last.cells["rowName"], json!("Сальдо на кінець"));
    assert_eq!(cell(last, "balDr"), amount("13000"));
    // The debit side (відомість): from 36 with the sub-account level of the columns.
    let v = d.report(
        "journal_order",
        json!({"account": "311", "side": "DEBIT", "rows": "NONE", "corrLevel": "SUBACCOUNT"}),
    );
    assert_eq!(
        keys(&v),
        vec!["rowName", "balDr", "balCr", "dr_361", "drTotal"]
    );
    assert_eq!(
        cell(row(&v, "Обороти за період"), "dr_361"),
        amount("16000")
    );
}

#[test]
fn cash_statement_1_1_balance_is_opening_plus_debit_minus_credit() {
    let mut d = demo();
    let v = d.report("register_356", json!({"form": "V1_1", "rows": "MONTH"}));
    assert_eq!(v.title, "Відомість 1.1");
    // п. 22: 20 000 + 1 000 − 0
    assert_eq!(cell(row(&v, "Сальдо на початок"), "balDr"), amount("20000"));
    assert_eq!(cell(row(&v, "Обороти за період"), "dr_31"), amount("1000"));
    assert_eq!(cell(row(&v, "Сальдо на кінець"), "balDr"), amount("21000"));
    assert_eq!(cell(row(&v, "Березень 2026"), "dr_31"), amount("1000"));
    // Журнал 1: a section per account, rows by days
    let zh1 = d.report("register_356", json!({"form": "ZH1"}));
    let s31 = row(&zh1, "31");
    assert_eq!(s31.style, RowStyle::Group);
    assert_eq!(cell(s31, "crTotal"), amount("3000"));
    assert_eq!(s31.children.len(), 2);
    assert_eq!(zh1.total("crTotal"), amount("3000"));
}

#[test]
fn general_ledger_shows_every_month_with_journal_captions_and_agrees_with_the_trial_balance() {
    let mut d = demo();
    let gl = run(
        &mut d.t,
        "general_ledger",
        json!({"org": d.org, "from": "2026-01-01", "to": "2026-12-31", "account": "361"}),
    );
    assert!(gl.title.starts_with("Головна книга за рахунком 36 «"));
    // Opening line + 12 months.
    assert_eq!(gl.rows.len(), 13);
    assert_eq!(gl.rows[0].cells["rowName"], json!("Сальдо на 01.01.2026"));
    let feb = row(&gl, "Лютий 2026");
    assert_eq!(cell(feb, "dr_70"), amount("5000"));
    assert_eq!(cell(feb, "closeDr"), amount("5000"));
    let mar = row(&gl, "Березень 2026");
    assert_eq!(cell(mar, "dr_70"), amount("18000"));
    assert_eq!(cell(mar, "crTotal"), amount("16000"));
    assert_eq!(cell(mar, "closeDr"), amount("7000"));
    let dec = row(&gl, "Грудень 2026");
    assert_eq!(cell(dec, "closeDr"), amount("7000"));
    let c70 = gl.columns.iter().find(|c| c.key == "dr_70").unwrap();
    assert_eq!(c70.group.as_deref(), Some("Обороти за дебетом"));
    assert!(c70.hint.as_deref().unwrap().ends_with("за Журналом № 6"));
    assert_eq!(
        gl.columns
            .iter()
            .find(|c| c.key == "closeDr")
            .unwrap()
            .group
            .as_deref(),
        Some("Залишок")
    );
    // The credit turnover of March opens the journal-order of the month.
    let Some(Drill::Report { code, params }) = mar.drill.get("crTotal") else {
        panic!("drill");
    };
    assert_eq!(code, "journal_order");
    assert_eq!(params["from"], json!("2026-03-01"));
    assert_eq!(params["to"], json!("2026-03-31"));
    // = ОСВ for the year
    let tb = run(
        &mut d.t,
        "trial_balance",
        json!({"org": d.org, "from": "2026-01-01", "to": "2026-12-31", "account": "36"}),
    );
    assert_eq!(gl.total("drTotal"), tb.total("turnDr"));
    assert_eq!(gl.total("crTotal"), tb.total("turnCr"));
    assert_eq!(gl.total("closeDr"), tb.total("closeDr"));
    // п. 12: within a calendar year
    let err = run_err(
        &mut d.t,
        "general_ledger",
        json!({"org": d.org, "from": "2025-12-01", "to": "2026-01-31", "account": "36"}),
    );
    assert_eq!(
        err,
        vec![(
            "to".to_string(),
            "Головна книга ведеться в межах календарного року (наказ № 356, п. 12)".to_string()
        )]
    );
}

#[test]
fn red_storno_keeps_its_sign_in_the_journal_cells() {
    let mut d = demo();
    // Дт 902 Кт 283 −100 (п. 9): Журнал 5, розділ III, Кт 28 × Дт 90
    let zh5 = d.report("register_356", json!({"form": "ZH5_3"}));
    assert_eq!(cell(row(&zh5, "90"), "cr_28"), amount("-100"));
    assert_eq!(zh5.total("cr_28"), amount("-100"));
}

#[test]
fn entries_journal_filters_by_the_subconto_of_the_account_side() {
    let mut d = demo();
    let all = d.report(
        "entries_journal",
        json!({"account": "361", "dr": "311", "cr": "361"}),
    );
    assert_eq!(all.total("amount"), amount("16000"));
    let alfa = d.report(
        "entries_journal",
        json!({"account": "361", "dr": "311", "cr": "361", "sub1": d.alfa}),
    );
    assert_eq!(alfa.rows.len(), 1);
    assert_eq!(alfa.total("amount"), amount("10000"));
    assert!(alfa.subtitle.ends_with("; Альфа"));
    let err = d.t.err(
        "report.run",
        json!({"code": "entries_journal", "params":
            {"org": d.org, "from": "2026-03-01", "to": "2026-03-31", "sub1": d.alfa}}),
    );
    assert_eq!(err.code, 1001);
    assert!(
        err.data
            .to_string()
            .contains("Аналітика задається разом з рахунком")
    );
}

#[test]
fn register_report_balances_and_turnovers_by_dimensions_drill_to_movements() {
    let mut d = demo();
    let wh = d.t.warehouse("Основний склад");
    let tea = d.t.goods("Чай");
    let coffee = d.t.goods("Кава");
    for (date, item, qty, sum, sign) in [
        ("2026-02-20", tea, "10", "1000", 1),
        ("2026-03-02", tea, "5", "500", 1),
        ("2026-03-03", coffee, "4", "800", 1),
        ("2026-03-15", tea, "3", "300", -1),
    ] {
        d.t.post_doc(
            "test_stock",
            d.org,
            date,
            json!({"warehouse": wh, "item": item, "qty": qty, "amount": sum, "sign": sign}),
            json!({}),
        );
    }
    let r = d.report("register_report", json!({"register": "stock"}));
    assert_eq!(r.title, "Регістр «Товари на складах»");
    // default: balances and turnovers, grouped by the first dimension (Склад)
    assert_eq!(r.columns[0].label, "Склад");
    let w = row(&r, "Основний склад");
    assert_eq!(cell(w, "amountOpen"), amount("1000"));
    assert_eq!(cell(w, "amountIn"), amount("1300"));
    assert_eq!(cell(w, "amountOut"), amount("300"));
    assert_eq!(cell(w, "amountClose"), amount("2000"));
    assert_eq!(
        r.columns
            .iter()
            .find(|c| c.key == "qtyIn")
            .unwrap()
            .group
            .as_deref(),
        Some("Кількість")
    );
    // Drill of the warehouse: the next dimension (Номенклатура) under the warehouse filter.
    let Some(Drill::Report { code, params }) = w.drill.get("row") else {
        panic!("drill");
    };
    assert_eq!(code, "register_report");
    assert_eq!(params["group1"], json!("warehouse"));
    assert_eq!(params["value1"], json!(wh));
    assert_eq!(params["value1$"], json!("Основний склад"));
    assert_eq!(params["group2"], json!("item"));
    let by_item = run(&mut d.t, code, params.clone());
    assert!(by_item.subtitle.contains("Склад: Основний склад"));
    // The values of a drill are named once, in the subtitle: the client adds the hidden filters
    // `valueN$` to the breadcrumb itself (no «Регістр «…»: Основний склад: Основний склад»).
    assert_eq!(by_item.title, "Регістр «Товари на складах»");
    let t = row(&by_item, "Чай");
    assert_eq!(cell(t, "amountClose"), amount("1200"));
    // Amounts drill to the movements, a movement to its document.
    let Some(Drill::Report { code, params }) = t.drill.get("amountIn") else {
        panic!("drill");
    };
    let moves = run(&mut d.t, code, params.clone());
    assert_eq!(moves.title, "Рухи регістру «Товари на складах»");
    for value in ["Склад: Основний склад", "Номенклатура: Чай"] {
        assert!(moves.subtitle.contains(value), "{}", moves.subtitle);
    }
    assert_eq!(params["value1$"], json!("Основний склад"));
    assert_eq!(params["value2$"], json!("Чай"));
    assert_eq!(moves.rows.len(), 2);
    assert_eq!(moves.rows[0].cells["source"], json!("Документ"));
    assert_eq!(moves.total("amount"), amount("200"));
    assert!(matches!(
        moves.rows[0].drill.get("document"),
        Some(Drill::Document { .. })
    ));
    // By months: a period level above the groups.
    let m = d.report(
        "register_report",
        json!({"register": "stock", "mode": "TURNOVERS", "periodicity": "MONTH",
               "group1": "item", "from": "2026-02-01"}),
    );
    assert_eq!(m.rows.len(), 2);
    assert_eq!(m.rows[1].cells["row"], json!("Березень 2026"));
    assert_eq!(m.rows[1].children.len(), 2);
    assert_eq!(m.total("amountIn"), amount("2300"));
}

#[test]
fn register_report_explains_wrong_modes_and_dimensions() {
    let mut d = demo();
    let base = |extra: Value| {
        let mut p = json!({"org": d.org, "from": "2026-03-01", "to": "2026-03-31"});
        for (k, v) in extra.as_object().unwrap() {
            p[k] = v.clone();
        }
        p
    };
    let err = run_err(
        &mut d.t,
        "register_report",
        base(json!({"register": "vat_events", "mode": "BALANCE_TURNOVERS"})),
    );
    assert_eq!(err[0].0, "mode");
    assert!(
        err[0]
            .1
            .contains("регістр оборотів, у нього немає залишків")
    );
    let err = run_err(
        &mut d.t,
        "register_report",
        base(json!({"register": "stock", "group1": "employee"})),
    );
    assert_eq!(err[0].0, "group1");
    assert!(
        err[0]
            .1
            .ends_with("Допустимі виміри: Склад, Номенклатура, Партія")
    );
}

#[test]
fn corr_turnovers_by_periods_and_documents_sum_up_to_the_plain_query() {
    let d = demo();
    let (from, to) = (
        kernel::parse_date("2026-02-01").unwrap(),
        kernel::parse_date("2026-03-31").unwrap(),
    );
    let org = d.org;
    let sum =
        |rows: &[CorrDetailRow]| -> std::collections::BTreeMap<(String, String), (Amount, Amount)> {
            let mut m = std::collections::BTreeMap::new();
            for r in rows {
                let e: &mut (Amount, Amount) =
                    m.entry((r.account.clone(), r.corr.clone())).or_default();
                e.0 += r.dr;
                e.1 += r.cr;
            }
            m
        };
    let plain =
        d.t.read(|ctx| ctx.corr_turnovers_by_subconto(&org, &CorrQuery::new("36", from, to)));
    let by_month = d.t.read(|ctx| {
        ctx.corr_turnovers_by_subconto(
            &org,
            &CorrQuery::new("36", from, to).periodicity(Periodicity::Month),
        )
    });
    let by_day_doc = d.t.read(|ctx| {
        ctx.corr_turnovers_by_subconto(
            &org,
            &CorrQuery::new("36", from, to)
                .periodicity(Periodicity::Day)
                .by_recorder(),
        )
    });
    assert!(
        plain
            .iter()
            .all(|r| r.period.is_none() && r.recorder.is_none())
    );
    assert_eq!(sum(&by_month), sum(&plain));
    assert_eq!(sum(&by_day_doc), sum(&plain));
    // February and March are separate; every row of the day query names its document.
    let months: std::collections::BTreeSet<_> = by_month.iter().filter_map(|r| r.period).collect();
    assert_eq!(months.len(), 2);
    assert!(
        by_month
            .iter()
            .all(|r| r.period.unwrap().format("%d").to_string() == "01")
    );
    assert!(by_day_doc.iter().all(|r| r.recorder.is_some()));
    assert_eq!(by_day_doc.len(), 5);
}

/// Every register drill that opens another register runs: it passes the parameters in the form the
/// target accepts (enum values in UPPER_SNAKE; otherwise «Журнал-ордер» opened from an account row
/// rejects `side: "credit"`).
#[test]
fn drills_between_the_registers_run() {
    fn walk(rows: &[ReportRow], out: &mut Vec<(String, Value)>) {
        for r in rows {
            for d in r.drill.values() {
                if let Drill::Report { code, params } = d {
                    out.push((code.clone(), params.clone()));
                }
            }
            walk(&r.children, out);
        }
    }
    let mut d = demo();
    let mut drills = Vec::new();
    for form in ["ZH1", "ZH3_1", "V1_1", "V3_1"] {
        walk(
            &d.report("register_356", json!({"form": form})).rows,
            &mut drills,
        );
    }
    for (account, side, rows) in [
        ("36", "CREDIT", "SUBACCOUNT"),
        ("63", "BOTH", "SUBCONTO"),
        ("31", "DEBIT", "SUBACCOUNT"),
    ] {
        let r = d.report(
            "journal_order",
            json!({"account": account, "side": side, "rows": rows}),
        );
        walk(&r.rows, &mut drills);
    }
    let registers = [
        "journal_order",
        "register_356",
        "general_ledger",
        "register_report",
    ];
    let followed: Vec<_> = drills
        .into_iter()
        .filter(|(c, _)| registers.contains(&c.as_str()))
        .collect();
    assert!(!followed.is_empty(), "the registers drill to each other");
    for (code, params) in followed {
        let r = run(&mut d.t, &code, params.clone());
        assert!(!r.title.is_empty(), "{code} {params}");
    }
}
