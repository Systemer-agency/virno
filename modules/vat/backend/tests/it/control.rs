//! Closing step `vat.control` and the reports `vat.control`, `vat.first_event`,
//! `vat.register_out`, `vat.register_in` with drill-down.

use crate::common;

use common::{World, amt, id};
use engine::prelude::*;
use engine::testing::{TestFields, amount};
use pretty_assertions::assert_eq;

fn run_step(w: &mut World, period: &str) -> StepOutcome {
    let org = w.org;
    let period: Period = period.parse().unwrap();
    w.t.write(|ctx| {
        let steps = ctx.app().closing_steps().to_vec();
        let step = steps.iter().find(|s| s.code() == "vat.control").unwrap();
        assert_eq!(step.order(), 50);
        assert_eq!(step.scope(), StepScope::EveryMonth);
        engine::testing::run_closing_step(ctx, step.as_ref(), &org, period)
    })
}

fn codes(out: &StepOutcome) -> Vec<(Severity, String)> {
    out.diagnostics
        .iter()
        .map(|d| (d.severity(), d.code().to_string()))
        .collect()
}

/// Prepayment 500, shipment 1200, return 120, payment 700 under one contract.
fn scenario(w: &mut World) {
    w.pay("2026-03-02", "500");
    w.sell("2026-03-10", &[(w.sugar, "10", "120")]);
    w.return_goods("2026-03-20", &[(w.sugar, "1", "120")]);
    // S = 1080, P = 1200: the 120 above the net shipments is an advance again
    w.pay("2026-03-25", "700");
}

#[test]
fn controls_hold_after_generation_and_registration() {
    let mut w = World::new();
    scenario(&mut w);
    let r = w.generate_posted("2026-03");
    let docs = r["created"].as_array().unwrap().clone();
    // Invoices 500, 700, 120 (advance after the return) and an adjustment −120.
    let totals: Vec<(String, String)> = docs
        .iter()
        .map(|d| {
            (
                d["type"].as_str().unwrap().to_string(),
                d["totals"]["total"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        totals,
        vec![
            ("vat.tax_invoice".into(), "500.00".into()),
            ("vat.tax_invoice".into(), "700.00".into()),
            ("vat.tax_adjustment".into(), "120.00".into()),
            ("vat.tax_invoice".into(), "120.00".into()),
        ]
    );
    // 643 before the buyer registers the РК: advance 500 → Дт 643 83.33; the sale
    // offsets it, 200 × 500 / 1200 = 83.33 Кт 643 (the rest 116.67 Кт 641); return Дт 643 Кт 704
    // 20.00; the payment 700 closes the debt 580, the advance 120 → Дт 643 116.67 × 120 / 700 =
    // 20.00; 643 = 83.33 − 83.33 + 20 + 20 = 40.00 = VAT of the advance 120 + РК awaiting the buyer
    assert_eq!(w.net("643", "2026-03-31"), amount("40"));
    // Nothing is wrong, the documents are just waiting for registration (today is 15.03).
    let out = run_step(&mut w, "2026-03");
    assert!(!out.skipped);
    assert!(out.movements.is_empty());
    assert!(
        out.diagnostics
            .iter()
            .all(|d| d.severity() == Severity::Info),
        "{:?}",
        out.diagnostics
    );
    assert_eq!(
        codes(&out)
            .iter()
            .filter(|(_, c)| c == "vat.registration_pending")
            .count(),
        4
    );
    // ΣНакл for the ПН: 83.33 + 116.67 + 20.00 = 220.00
    w.fund_sea("2026-03-30", "220");
    for d in &docs {
        let r = w.submit(d, "2026-03-31");
        if d["type"] == "vat.tax_adjustment" {
            assert_eq!(r["status"], "AWAITING_BUYER");
        } else {
            assert_eq!(r["status"], "REGISTERED", "{r}");
        }
    }
    // The РК still waits for the buyer: its 20.00 stays on Dt 643 and is expected there.
    let rep = w.t.report(
        "vat.control",
        json!({"org": w.org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert_eq!(rep.rows[0].amount_of("vat643"), amount("40"));
    assert_eq!(rep.rows[0].amount_of("awaitingBuyer"), amount("20"));
    assert_eq!(rep.rows[0].amount_of("expected643"), amount("40"));
    assert_eq!(rep.rows[0].style, RowStyle::Normal);
    let rk = docs
        .iter()
        .find(|d| d["type"] == "vat.tax_adjustment")
        .unwrap();
    w.t.ok(
        "vat.erpn.registerByBuyer",
        json!({"id": rk["id"], "date": "2026-03-31"}),
    );
    // registered: Dt 641 Ct 643 20.00 → 643 = 20.00, the VAT of the advance only
    assert_eq!(w.net("643", "2026-03-31"), amount("20"));
    let out = run_step(&mut w, "2026-03");
    assert_eq!(
        codes(&out),
        vec![(Severity::Info, "vat.control_ok".to_string())]
    );
    assert_eq!(
        out.diagnostics[0].message,
        "ПДВ, березень 2026: контрольні співвідношення виконуються"
    );

    // The control report: one contract, everything matches.
    let rep = w.t.report(
        "vat.control",
        json!({"org": w.org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert_eq!(rep.rows.len(), 1);
    let row = &rep.rows[0];
    assert_eq!(row.style, RowStyle::Normal);
    // The buyer's name keeps only its own quotes; «Договір №N» is not wrapped in «».
    let contract =
        w.t.ok("catalog.get", json!({"type": "contract", "id": w.sale}))["name"]
            .as_str()
            .unwrap()
            .replacen("Договір", "договір", 1);
    assert_eq!(
        row.cells.get_str("contract").unwrap(),
        format!("ТОВ «Покупець», {contract}")
    );
    // Shipments 1200 − 120 = 1080; payments 500 + 700 = 1200.
    assert_eq!(row.amount_of("shipments"), amount("1080"));
    assert_eq!(row.amount_of("payments"), amount("1200"));
    // First event 500 + 700 + 120 = 1320, decrease 120.
    assert_eq!(row.amount_of("firstEvent"), amount("1320"));
    assert_eq!(row.amount_of("issued"), amount("1320"));
    assert!(row.cells.get("difference").is_none());
    assert_eq!(row.amount_of("decrease"), amount("120"));
    assert_eq!(row.amount_of("decreased"), amount("120"));
    assert_eq!(row.amount_of("vat643"), amount("20"));
    // A balance at the end of the range: a state, its zero shown.
    assert_eq!(row.cells["awaitingBuyer"], json!("0.00"));
    assert_eq!(row.amount_of("expected643"), amount("20"));
    assert_eq!(rep.total("firstEvent"), amount("1320"));
    // drill: first event → vat_first_event of the contract → documents
    let Drill::Report { code, params } = &row.drill["firstEvent"] else {
        panic!("report drill expected")
    };
    assert_eq!(code, "vat.first_event");
    assert_eq!(params["contract"], json!(w.sale));
    let fe = w.t.report("vat.first_event", params.clone());
    assert_eq!(fe.rows.len(), 1);
    let steps = &fe.rows[0].children;
    let deltas: Vec<Amount> = steps.iter().map(|r| r.amount_of("delta")).collect();
    assert_eq!(
        deltas,
        vec![amount("500"), amount("700"), amount("-120"), amount("120")]
    );
    assert_eq!(fe.rows[0].amount_of("delta"), amount("1200"));
    assert_eq!(steps[2].cells["events"], "Повернення (потрібен РК)");
    assert_eq!(steps[1].amount_of("cover"), amount("1200"));
    assert!(matches!(steps[0].drill["document"], Drill::Document { .. }));
    // drill: 643 → account card with the contract analytics
    let Drill::Report { code, params } = &row.drill["vat643"] else {
        panic!()
    };
    assert_eq!(code, "account_card");
    assert_eq!(params["account"], "643");
    assert_eq!(params["sub2"], json!(w.sale));
    w.t.report("account_card", params.clone());

    // The register of issued documents.
    let reg = w.t.report(
        "vat.register_out",
        json!({"org": w.org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert_eq!(reg.rows.len(), 4);
    let kinds: Vec<&str> = reg
        .rows
        .iter()
        .map(|r| r.cells["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, vec!["ПН", "ПН", "РК (зменшення)", "ПН"]);
    assert_eq!(reg.rows[2].amount_of("total"), amount("-120"));
    assert_eq!(reg.rows[2].cells["status"], "Зареєстровано");
    assert_eq!(reg.rows[0].cells["status"], "Зареєстровано");
    assert_eq!(reg.rows[0].cells["deadline"], "2026-04-05");
    // 500 + 700 − 120 + 120 = 1200; VAT 83.33 + 116.67 − 20 + 20 = 200
    assert_eq!(reg.total("total"), amount("1200"));
    assert_eq!(reg.total("vat"), amount("200"));
    assert!(matches!(
        reg.rows[0].drill["number"],
        Drill::Document { .. }
    ));
    let only = w.t.report(
        "vat.register_out",
        json!({"org": w.org, "from": "2026-03-01", "to": "2026-03-31", "counterparty": w.supplier}),
    );
    assert!(only.rows.is_empty());
}

#[test]
fn mismatches_are_diagnosed() {
    let mut w = World::on("2026-05-01");
    // A shipment without a tax invoice.
    w.sell("2026-03-10", &[(w.sugar, "10", "120")]);
    let out = run_step(&mut w, "2026-03");
    let first = out
        .diagnostics
        .iter()
        .find(|d| d.code() == "vat.invoices_cover_first_event")
        .unwrap();
    // A warning (the escalation after the deadline is not introduced).
    assert_eq!(first.severity(), Severity::Warning);
    let contract =
        w.t.ok("catalog.get", json!({"type": "contract", "id": w.sale}))["name"]
            .as_str()
            .unwrap()
            .to_string();
    // After the comma, «Договір №N» is printed as «договір №N», and the buyer's name keeps only its
    // own quotes.
    assert!(contract.starts_with("Договір №"), "{contract}");
    let contract = contract.replacen("Договір", "договір", 1);
    assert_eq!(
        first.message,
        format!(
            "ПДВ, березень 2026: за ТОВ «Покупець», {contract} перша подія 1\u{a0}200,00\u{a0}грн, податкові накладні складено на 0,00\u{a0}грн: не складено податкові накладні на 1\u{a0}200,00\u{a0}грн"
        )
    );
    // The registration deadline of the 10.03 shipment (under martial law, the 5th of April).
    assert_eq!(first.deadline, None);
    assert!(
        first.cause.as_deref().is_some_and(|c| c
            .starts_with("Не складено податкові накладні на першу подію")
            && c.ends_with("(05.04.2026)")),
        "{:?}",
        first.cause
    );
    assert!(matches!(&first.link, Some(Link::Report { code, .. }) if code == "vat.control"));
    // The sale without an advance books its liability Дт 702 Кт 641 itself, so 643 stays at 0 as
    // expected and there is no 643 balance finding; the missing invoice is the finding above.
    assert_eq!(w.net("643", "2026-03-31"), Amount::ZERO);
    assert_eq!(w.net("641", "2026-03-31"), amount("-200"));
    assert!(
        out.diagnostics
            .iter()
            .all(|d| d.code() != "vat.pending_liabilities_match_643"),
        "{:?}",
        out.diagnostics
    );
    // The control report marks the row.
    let rep = w.t.report(
        "vat.control",
        json!({"org": w.org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert_eq!(rep.rows[0].style, RowStyle::Group);
    assert_eq!(rep.rows[0].amount_of("difference"), amount("1200"));
}

/// An advance refund without its adjustment (the state before the adjustment): the refund's VAT
/// legally stays on Дт 643 (ПКУ пп. 192.1.1, останній абзац), so there is no 643 balance finding;
/// the only reminder is `vat.adjustments_cover_decreases`, every month until the adjustment is
/// drawn up.
#[test]
fn refund_without_adjustment_reminds_every_month() {
    let mut w = World::on("2026-05-31");
    // Advance 1 200,00: Дт 643 Кт 641 1 200 × 20 / 120 = 200,00; its tax invoice.
    w.pay("2026-03-03", "1200");
    w.generate_posted("2026-03");
    w.refund("2026-03-10", "1200");
    assert_eq!(w.net("643", "2026-04-30"), amount("200"));
    let reminder = |out: &StepOutcome| -> String {
        assert!(
            out.diagnostics
                .iter()
                .all(|d| d.code() != "vat.pending_liabilities_match_643"),
            "{:?}",
            out.diagnostics
        );
        let d = out
            .diagnostics
            .iter()
            .find(|d| d.code() == "vat.adjustments_cover_decreases")
            .unwrap_or_else(|| panic!("{:?}", out.diagnostics));
        assert_eq!(d.severity(), Severity::Warning);
        d.message.clone()
    };
    for (period, label) in [("2026-03", "березень"), ("2026-04", "квітень")] {
        let out = run_step(&mut w, period);
        let message = reminder(&out);
        assert!(
            message.starts_with(&format!("ПДВ, {label} 2026: за ТОВ «Покупець»,")),
            "{message}"
        );
        assert!(
            message.ends_with(
                " перша подія зменшилася на 1\u{a0}200,00\u{a0}грн (повернення оплати 10.03.2026), розрахунки коригування на зменшення — 0,00\u{a0}грн: податкові зобов'язання 200,00\u{a0}грн лишаються в декларації, доки РК не зареєстровано в ЄРПН (пп. 192.1.1 ПКУ, останній абзац); РК не реєструється пізніше 1095 днів з дати ПН (п. 192.1 абз. 2 ПКУ)"
            ),
            "{message}"
        );
    }
    // The refund's adjustment (dated 10.03): nothing to remind of, 643 waits for the buyer.
    let r = w.generate_posted("2026-03");
    assert_eq!(r["created"][0]["type"], "vat.tax_adjustment", "{r:#}");
    let out = run_step(&mut w, "2026-04");
    assert!(
        out.diagnostics
            .iter()
            .all(|d| d.code() != "vat.adjustments_cover_decreases"
                && d.code() != "vat.pending_liabilities_match_643"),
        "{:?}",
        out.diagnostics
    );
}

#[test]
fn document_state_diagnostics() {
    let mut w = World::on("2026-05-01");
    // overdue: 02.03 → deadline 05.04; today 01.05 → 26 days, 5% × 200 = 10.00
    let overdue = w.invoice("2026-03-02", &[(w.sugar, "10", "100")]);
    // a draft
    let draft = w.t.save_doc(
        w.t.doc_json(
            "vat.tax_invoice",
            w.org,
            "2026-03-03",
            json!({"counterparty": w.buyer, "contract": w.sale}),
            json!({"goods": [{"item": w.sugar, "qty": "1", "price": "1"}]}),
        ),
        false,
    );
    // registered: unposting is refused …
    let unposted = w.invoice("2026-03-04", &[(w.sugar, "1", "100")]);
    w.fund_sea("2026-03-04", "40");
    assert_eq!(w.submit(&unposted, "2026-03-05")["status"], "REGISTERED");
    let err = w.t.err("doc.unpost", json!({"id": unposted["id"]}));
    assert_eq!(err.code, 1006);
    assert!(
        err.message.contains("зареєстровано в ЄРПН"),
        "{}",
        err.message
    );
    let err = w.t.err(
        "doc.markDeleted",
        json!({"id": unposted["id"], "mark": true}),
    );
    assert_eq!(err.code, 1006);
    // … but a database may still hold one unposted before the rule existed
    let unposted_id = id(&unposted["id"]);
    engine::testing::unguarded(|| {
        w.t.conn.execute_batch(&format!(
            "DELETE FROM led_core_gl_entries WHERE recorder_id = '{unposted_id}';
             DELETE FROM led_core_reg_movements WHERE recorder_id = '{unposted_id}';
             UPDATE pri_core_documents SET status = 'DRAFT' WHERE id = '{unposted_id}';"
        ))
    })
    .unwrap();
    // suspended
    let risky = w.t.catalog(
        "counterparty",
        "ТОВ «Ризик»",
        json!({"kind": "LEGAL", "edrpou": "40000909", "ipn": "400009090009", "vatPayer": true, "risky": true}),
    );
    let suspended = w.t.save_doc(
        w.t.doc_json(
            "vat.tax_invoice",
            w.org,
            "2026-03-05",
            json!({"counterparty": risky, "firstEvent": "OTHER"}),
            json!({"goods": [{"item": w.sugar, "qty": "1", "price": "100"}]}),
        ),
        true,
    );
    w.submit(&suspended, "2026-03-06");
    // Tax credit at risk: a purchase without a registered incoming invoice.
    w.buy("2026-03-07", &[(w.sugar, "1", "120")]);

    let out = run_step(&mut w, "2026-03");
    let find = |code: &str| {
        out.diagnostics
            .iter()
            .find(|d| d.code() == code)
            .unwrap_or_else(|| panic!("{code}: {:?}", out.diagnostics))
            .clone()
    };
    // The rule `vat.registration_in_term` warns with a penalty forecast; under martial law the rate
    // and its paragraph come from п. 90 підрозд. 2 розд. XX ПКУ.
    let d = find("vat.registration_in_term");
    assert_eq!(d.severity(), Severity::Warning);
    assert_eq!(d.deadline, None);
    assert_eq!(
        d.message,
        "Податкова накладна ПН-000001 від 02.03.2026 не зареєстрована: строк минув 05.04.2026 (прострочення 26 дн.), прогноз штрафу за п. 90 підрозд. 2 розд. XX ПКУ на сьогодні: 10,00\u{a0}грн"
    );
    assert_eq!(
        d.cause.as_deref(),
        Some("Документ не зареєстровано в ЄРПН у граничний строк п. 201.10 ПКУ")
    );
    assert_eq!(
        d.link,
        Some(Link::Document {
            id: id(&overdue["id"])
        })
    );
    let d = find("vat.invoice_not_posted");
    assert_eq!(
        d.link,
        Some(Link::Document {
            id: id(&draft["id"])
        })
    );
    let d = find("vat.registered_is_posted");
    assert_eq!(d.severity(), Severity::Error);
    assert_eq!(
        d.link,
        Some(Link::Document {
            id: id(&unposted["id"])
        })
    );
    let d = find("vat.registration_suspended");
    assert!(d.cause.unwrap().contains("ризиковості"));
    let d = find("vat.credit_at_risk");
    assert!(d.message.contains(
        "перша подія закупівель 120,00\u{a0}грн, зареєстровано вхідних ПН на 0,00\u{a0}грн"
    ));
}

#[test]
fn step_is_skipped_without_vat_activity() {
    let mut w = World::new();
    w.sell("2026-03-10", &[(w.sugar, "1", "120")]);
    let out = run_step(&mut w, "2026-01");
    assert!(out.skipped);
    assert!(out.diagnostics.is_empty());
}

#[test]
fn register_of_incoming_invoices() {
    let mut w = World::new();
    w.buy("2026-03-03", &[(w.sugar, "10", "120")]);
    let doc = w.t.doc_json(
        "vat.incoming_tax_invoice",
        w.org,
        "2026-03-06",
        json!({"counterparty": w.supplier, "contract": w.purchase, "supplierNumber": "123",
               "supplierDate": "2026-03-03", "registrationDate": "2026-03-04"}),
        json!({"goods": [{"item": w.sugar, "qty": "10", "price": "100"}]}),
    );
    let inc = w.t.save_doc(doc, true);
    let rep = w.t.report(
        "vat.register_in",
        json!({"org": w.org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert_eq!(rep.rows.len(), 1);
    let row = &rep.rows[0];
    assert_eq!(row.cells["supplierNumber"], "123");
    assert_eq!(row.cells["supplierDate"], "2026-03-03");
    assert_eq!(row.cells["registrationDate"], "2026-03-04");
    assert_eq!(row.cells["counterparty"], "ТОВ «Постачальник»");
    assert_eq!(row.amount_of("base"), amount("1000"));
    assert_eq!(row.amount_of("vat"), amount("200"));
    assert_eq!(rep.total("total"), amount("1200"));
    assert_eq!(row.drill["vat"], Drill::document(id(&inc["id"])));
    // The credit is no longer at risk.
    let out = run_step(&mut w, "2026-03");
    assert!(
        out.diagnostics
            .iter()
            .all(|d| d.code() != "vat.credit_at_risk")
    );
    // The first event report of purchases.
    let fe = w.t.report(
        "vat.first_event",
        json!({"org": w.org, "from": "2026-03-01", "to": "2026-03-31", "direction": "IN"}),
    );
    assert_eq!(fe.total("delta"), amount("1200"));
    let _ = amt;
}

#[test]
fn report_params_are_validated() {
    let mut w = World::new();
    for code in [
        "vat.register_out",
        "vat.register_in",
        "vat.control",
        "vat.first_event",
    ] {
        let err = w.t.err(
            "report.run",
            json!({"code": code, "params": {"from": "2026-03-01", "to": "2026-03-31"}}),
        );
        assert_eq!(err.code, 1001, "{code}");
        assert_eq!(err.data["messages"][0]["field"], "org");
        let err = w.t.err(
            "report.run",
            json!({"code": code, "params": {"org": w.org, "from": "2026-03-31", "to": "2026-03-01"}}),
        );
        assert_eq!(err.data["messages"][0]["field"], "from", "{code}");
    }
}
