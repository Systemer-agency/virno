//! Module behaviour that the accounting scenarios cannot express or that needs stand-ins for other
//! modules: the cash book with another module's document and the shared numbering of cash orders,
//! the exchange difference at settlement against the `settlements` register and the settlement
//! split, and the module policy.
//!
//! Expected numbers are computed by hand in the comments.

use crate::common::*;
use engine::prelude::*;
use engine::testing::{FnDocument, TestApp, date};
use mod_cash::CashModule;
use pretty_assertions::assert_eq;

/// A stand-in for the mod-retail Z-report: the day's cash proceeds at the shop's cash desk (Дт 301
/// [каса, стаття] Кт 702, `cash` +), with the receipt order number that the document reserved in
/// `cashOrderNumber`.
fn z_report(m: &mut ModuleBuilder<'_>) {
    m.document(FnDocument::new(
        DocumentTypeMeta::new(
            "retail.sales_report",
            "Звіт про роздрібні продажі",
            "Звіти про роздрібні продажі",
            "test",
        )
        .number_prefix("ЗР-")
        .field(FieldMeta::reference("cashDesk", "Каса", "cash_desk").required())
        .field(FieldMeta::amount("salesCash", "Готівка").required())
        .field(FieldMeta::string("cashOrderNumber", "Номер ПКО")),
        |ctx, doc| {
            let desk = doc.header.req_id("cashDesk", "Каса")?;
            let a = doc.header.get_amount("salesCash")?;
            let cfi = ctx.require_catalog_by_code("cash_flow_item", "customer_receipts")?;
            let mut set = MovementSet::new();
            set.entry(
                GlEntry::new("301", "702", a)
                    .dr_subs([desk, cfi.id])
                    .content("Роздрібна виручка"),
            );
            set.movement(
                RegMovement::receipt("cash")
                    .dim("kind", "CASH")
                    .dim("account", desk)
                    .dim("currency", "UAH")
                    .amount("amount", a)
                    .amount("curAmount", a),
            );
            Ok(set)
        },
    ));
}

fn retail_fx() -> Fx {
    let mut t = TestApp::builder()
        .module(CashModule)
        .configure(|m| {
            stubs(m);
            z_report(m);
        })
        .build();
    let org = t.org("ТОВ «Тест»");
    Fx::with(t, org)
}

#[test]
fn cash_book_shows_every_cash_movement_with_one_receipt_order_numbering() {
    let mut f = retail_fx();
    f.open_money("0", "1000.00");
    // ПКО-000001 is a cash order of the module.
    f.post(
        "cash.receipt",
        "2026-03-02",
        json!({"operation": "OTHER", "corrAccount": "719", "amount": "100"}),
    );
    // The Z-report reserves the next receipt order number from the same sequence.
    let reserved = f.t.ok(
        "cash.orderNumber.reserve",
        json!({"org": f.org, "date": "2026-03-02", "kind": "RECEIPT"}),
    );
    assert_eq!(reserved["number"], "ПКО-000002");
    assert_eq!(reserved["field"], "cashOrderNumber");
    let (org, cash) = (f.org, f.cash);
    let z = f.t.post_doc(
        "retail.sales_report",
        org,
        "2026-03-02",
        json!({"cashDesk": cash, "salesCash": "2500", "cashOrderNumber": reserved["number"]}),
        json!({}),
    );
    // The next cash order continues the numbering.
    let next = f.post_json(
        "cash.receipt",
        "2026-03-03",
        json!({"operation": "OTHER", "corrAccount": "719", "amount": "50"}),
    );
    assert_eq!(next["number"], "ПКО-000003");
    let r = f.t.report(
        "cash.book",
        json!({"org": f.org, "cashDesk": f.cash, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    // 1 000,00 + 100,00 + 2 500,00 + 50,00 = 3 650,00
    assert_eq!(r.total("opening"), a("1000.00"));
    assert_eq!(r.total("receipt"), a("2650.00"));
    assert_eq!(r.total("closing"), a("3650.00"));
    assert_eq!(r.total("receiptDocs"), a("3"));
    let row = r.find_row("number", "ПКО-000002").expect("Z-report row");
    assert_eq!(row.cells["document"], "Звіт про роздрібні продажі");
    assert_eq!(row.cells["corrAccount"], "702");
    assert_eq!(row.cells["receipt"], "2500.00");
    let numbers: Vec<String> = r
        .all_rows()
        .into_iter()
        .filter_map(|r| r.cells.get("number").and_then(Value::as_str))
        .map(str::to_string)
        .collect();
    assert_eq!(numbers, vec!["ПКО-000001", "ПКО-000002", "ПКО-000003"]);
    // Drill-down from the row opens the Z-report.
    assert!(
        serde_json::to_string(&row.drill)
            .unwrap()
            .contains(&z.to_string())
    );
    // The numbering is per year.
    let n2027 = f.t.ok(
        "cash.orderNumber.reserve",
        json!({"org": f.org, "date": "2027-01-05", "kind": "EXPENSE"}),
    );
    assert_eq!(n2027["number"], "ВКО-000001");
    let err = f.t.err(
        "cash.orderNumber.reserve",
        json!({"org": f.org, "date": "2026-03-02", "kind": "check"}),
    );
    assert_eq!(err.code, 1001);
}

struct Usd {
    f: Fx,
    usd_acc: Id,
    usd: Id,
}

/// A hryvnia account with 500 000,00, a USD account with 10 000 USD at 41,30.
fn usd_fx() -> Usd {
    let mut f = Fx::new();
    let usd = f.t.currency("USD");
    let usd_acc = f.t.catalog(
        "bank_account",
        "Валютний рахунок USD",
        json!({"org": f.org, "iban": USD_IBAN, "currency": usd}),
    );
    f.t.set_rate("USD", "2026-02-01", "41.0000");
    f.t.set_rate("USD", "2026-04-15", "41.3000");
    f.t.set_rate("USD", "2026-05-20", "41.4000");
    let (org, bank) = (f.org, f.bank);
    f.t.post_doc(
        "opening_balance",
        org,
        "2026-02-28",
        json!({}),
        json!({"cash": [
            {"kind": "BANK", "bankAccount": bank, "amount": "500000"},
            {"kind": "BANK", "bankAccount": usd_acc, "currency": usd, "curAmount": "10000", "amount": "410000"}
        ]}),
    );
    Usd { f, usd_acc, usd }
}

fn usd_contract(f: &mut Fx, cp: Id, kind: &str, usd: Id) -> Id {
    f.t.catalog(
        "contract",
        &format!("Договір {kind} USD"),
        json!({"org": f.org, "counterparty": cp, "kind": kind, "currency": usd, "vatMode": "NONE"}),
    )
}

#[test]
fn supplier_payment_books_the_exchange_difference_of_the_settled_debt() {
    let mut u = usd_fx();
    let (org, supplier, usd) = (u.f.org, u.f.supplier, u.usd);
    let contract = usd_contract(&mut u.f, supplier, "PURCHASE", usd);
    // 15.04: goods 2 500 USD at 41,30 = 103 250,00 (Кт 631)
    u.f.t.post_doc(
        "trade.purchase_receipt",
        org,
        "2026-04-15",
        json!({"counterparty": supplier, "contract": contract, "amount": "103250", "curAmount": "2500"}),
        json!({}),
    );
    // 20.05: paid 2 500 USD at 41,40 = 103 500,00 → loss 250,00 on the date of the payment
    // (П(С)БО 21 п. 8), not at the end of the month
    let pay = u.f.post_json(
        "cash.bank_payment",
        "2026-05-20",
        json!({"bankAccount": u.usd_acc, "operation": "SUPPLIER_PAYMENT", "counterparty": supplier,
               "contract": contract, "amount": "2500", "purpose": "Payment under contract"}),
    );
    assert_eq!(pay["totals"]["fxDifference"], "-250.00");
    let pid = id(&pay["id"]);
    // НП(С)БО 21 п. 8: the 2 500 USD written off the account (10 000 USD at
    // 410 000,00) are brought from their book value 102 500,00 to the rate of the day
    assert_eq!(
        triples(&u.f.t, pid),
        // The money difference is the calculator's `fx_money`, written after the posting.
        vec![
            tr("631", "312", "103500.00"),
            tr("312", "714", "1000.00"),
            tr("945", "631", "250.00")
        ]
    );
    // The debt difference (945 / 631) comes after the money difference from `fx_money`.
    let fx = &u.f.t.entries(pid)[2].entry;
    assert_eq!(fx.cr_sub[0], Some(supplier.to_string()));
    assert_eq!(fx.cr_sub[1], Some(contract.to_string()));
    assert_eq!(fx.cr_cur_amount(), Some(Amount::ZERO));
    assert_eq!(
        fx.dr_sub[0],
        Some(u.f.id_of("expense_item", "fx_loss").to_string())
    );
    // 631 is settled in hryvnias and in currency on 20.05
    assert_eq!(u.f.t.net(org, "631", "2026-05-20"), Amount::ZERO);
    // The register follows the ledger: amount 0, currency 0.
    let reg = |res: &str| {
        u.f.reg(
            "settlements",
            DimFilter::new()
                .eq("counterparty", supplier)
                .eq("contract", contract),
            res,
            "2026-05-20",
        )
    };
    assert_eq!(reg("amount"), Amount::ZERO);
    assert_eq!(reg("curAmount"), Amount::ZERO);
    // The closing step finds no difference between the ledger and the register.
    let out = u.f.t.write(|ctx| {
        let steps = ctx.app().closing_steps().to_vec();
        let step = steps.iter().find(|s| s.code() == "cash.control").unwrap();
        engine::testing::run_closing_step(ctx, step.as_ref(), &org, "2026-05".parse().unwrap())
    });
    assert!(
        out.diagnostics
            .iter()
            .all(|d| !d.code().starts_with("settlements_")),
        "{:?}",
        out.diagnostics
    );
}

#[test]
fn partial_payment_and_customer_gain() {
    let mut u = usd_fx();
    let (org, supplier, customer, usd) = (u.f.org, u.f.supplier, u.f.customer, u.usd);
    let purchase = usd_contract(&mut u.f, supplier, "PURCHASE", usd);
    let sale = usd_contract(&mut u.f, customer, "SALE", usd);
    u.f.t.post_doc(
        "trade.purchase_receipt",
        org,
        "2026-04-15",
        json!({"counterparty": supplier, "contract": purchase, "amount": "103250", "curAmount": "2500"}),
        json!({}),
    );
    // 1 000 USD of 2 500: book value 103 250,00 × 1 000 / 2 500 = 41 300,00; paid 41 400,00
    // → loss 100,00
    let pay = u.f.post(
        "cash.bank_payment",
        "2026-05-20",
        json!({"bankAccount": u.usd_acc, "operation": "SUPPLIER_PAYMENT", "counterparty": supplier,
               "contract": purchase, "amount": "1000", "purpose": "Partial payment"}),
    );
    // The 1 000 USD written off the account at 41,00 are worth 41 400,00: gain 400,00.
    assert_eq!(
        triples(&u.f.t, pay),
        vec![
            tr("631", "312", "41400.00"),
            tr("312", "714", "400.00"),
            tr("945", "631", "100.00")
        ]
    );
    // The rest: 1 500 USD at 61 950,00 = 41,30 each.
    let rest = u.f.t.read(|ctx| {
        ctx.account_balance(
            &org,
            &AccountQuery::new("631").by_currency(),
            MomentBound::end_of_day(date("2026-05-20")),
        )
    });
    assert_eq!(rest[0].net(), a("-61950.00"));
    assert_eq!(rest[0].cur().map(|c| c.amount()), Some(a("-1500.00")));

    // customer: 1 000 USD sold on 15.04 at 41,30 (Дт 361 41 300,00), paid 20.05 at 41,40
    // → gain 100,00: Дт 361 Кт 714
    u.f.t.post_doc(
        "trade.sales_invoice",
        org,
        "2026-04-15",
        json!({"counterparty": customer, "contract": sale, "amount": "41300", "curAmount": "1000"}),
        json!({}),
    );
    // 1 200 USD: 1 000 settle the debt, 200 are an advance (681) without a difference
    let receipt = u.f.post(
        "cash.bank_receipt",
        "2026-05-20",
        json!({"bankAccount": u.usd_acc, "operation": "CUSTOMER_PAYMENT", "counterparty": customer,
               "contract": sale, "amount": "1200"}),
    );
    assert_eq!(
        triples(&u.f.t, receipt),
        vec![
            tr("312", "361", "41400.00"),
            tr("312", "681", "8280.00"),
            tr("361", "714", "100.00"),
        ]
    );
    assert_eq!(u.f.t.net(org, "361", "2026-05-20"), Amount::ZERO);
    // Advances are non-monetary items (П(С)БО 21 п. 5): 681 keeps 200 × 41,40.
    assert_eq!(u.f.t.net(org, "681", "2026-05-20"), a("-8280.00"));
}

/// П(С)БО 21 п. 8: the exchange difference is recognized on the balance date «а також» on the date
/// of the operation. The payment books it itself; the policy has no «only at the month end» option.
#[test]
fn fx_at_settlement_is_not_left_to_the_month_end() {
    let mut u = usd_fx();
    let (org, supplier, usd) = (u.f.org, u.f.supplier, u.usd);
    let contract = usd_contract(&mut u.f, supplier, "PURCHASE", usd);
    u.f.t.post_doc(
        "trade.purchase_receipt",
        org,
        "2026-04-15",
        json!({"counterparty": supplier, "contract": contract, "amount": "103250", "curAmount": "2500"}),
        json!({}),
    );
    let pay = u.f.post(
        "cash.bank_payment",
        "2026-05-20",
        json!({"bankAccount": u.usd_acc, "operation": "SUPPLIER_PAYMENT", "counterparty": supplier,
               "contract": contract, "amount": "2500", "purpose": "Payment"}),
    );
    let entries = triples(&u.f.t, pay);
    assert!(
        entries.contains(&tr("631", "312", "103500.00")),
        "{entries:?}"
    );
    // 103 250,00 − 103 500,00: the loss is booked by the payment itself
    assert!(entries.contains(&tr("945", "631", "250.00")), "{entries:?}");
}

#[test]
fn advance_from_a_nonresident_is_not_a_first_event() {
    let mut u = usd_fx();
    // The fixture's organization is a VAT payer.
    let org = u.f.org;
    let buyer = u.f.t.catalog(
        "counterparty",
        "Coffee Import GmbH",
        json!({"kind": "NONRESIDENT"}),
    );
    let usd = u.usd;
    let export = u.f.t.catalog(
        "contract",
        "Експортний контракт EXP-1",
        json!({"org": org, "counterparty": buyer, "kind": "SALE", "currency": usd, "vatMode": "EXPORT"}),
    );
    // The cash part: 1 000 USD at 41,30 → Дт 312 Кт 681 41 300,00, no vat_events (п. 187.1 ПКУ: for
    // export, the date of the customs declaration)
    let saved = u.f.post_json(
        "cash.bank_receipt",
        "2026-04-15",
        json!({"bankAccount": u.usd_acc, "operation": "CUSTOMER_PAYMENT", "counterparty": buyer,
               "contract": export, "amount": "1000"}),
    );
    assert_eq!(saved["header"]["vatRate"], "0_export");
    assert!(saved["header"].get("vatAmount").is_none_or(|v| v == "0.00"));
    let pid = id(&saved["id"]);
    assert_eq!(triples(&u.f.t, pid), vec![tr("312", "681", "41300.00")]);
    assert!(u.f.movements(pid, "vat_events").is_empty());
    // A VAT-paying domestic customer: the advance is the first event.
    let (cp, sale) = (u.f.customer, u.f.sale);
    let domestic = u.f.post(
        "cash.bank_receipt",
        "2026-04-15",
        json!({"operation": "CUSTOMER_PAYMENT", "counterparty": cp, "contract": sale, "amount": "1200"}),
    );
    let ev = u.f.movements(domestic, "vat_events");
    assert_eq!(ev.len(), 1);
    assert_eq!(ev[0].row.amount("vatAmount").unwrap(), a("200.00"));
}
