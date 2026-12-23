//! «Купівля валюти» and «Продаж валюти»: НБУ rate, exchange difference, commission.

use crate::common::*;
use engine::prelude::*;
use pretty_assertions::assert_eq;

struct Cx {
    f: Fx,
    usd_acc: Id,
}

fn setup() -> Cx {
    let mut f = Fx::new();
    let usd = f.t.currency("USD");
    let usd_acc = f.t.catalog(
        "bank_account",
        "Валютний рахунок USD",
        json!({"org": f.org, "iban": USD_IBAN, "currency": usd}),
    );
    f.t.set_rate("USD", "2026-03-01", "41.0000");
    f.open_money("50000.00", "0");
    Cx { f, usd_acc }
}

fn purchase(cx: &Cx, header: Value) -> Value {
    let mut h = json!({"bankAccount": cx.f.bank, "currencyAccount": cx.usd_acc});
    for (k, v) in header.as_object().unwrap() {
        h[k] = v.clone();
    }
    cx.f.t.doc_json(
        "cash.currency_purchase",
        cx.f.org,
        "2026-03-10",
        h,
        json!({}),
    )
}

#[test]
fn purchase_above_the_nbu_rate_is_an_expense() {
    let mut cx = setup();
    let doc = purchase(
        &cx,
        json!({"currencyAmount": "1000", "commercialRate": "41.5", "commission": "100"}),
    );
    let saved = cx.f.t.save_doc(doc, true);
    // 1000 × 41.5000 = 41500.00 UAH paid; 1000 × 41.0000 = 41000.00 at the НБУ rate;
    // difference 41500.00 − 41000.00 = 500.00 → Дт 942 (Інструкція № 291)
    assert_eq!(saved["header"]["uahAmount"], "41500.00");
    assert_eq!(saved["header"]["nbuRate"], "41.0000");
    assert_eq!(saved["header"]["nbuAmount"], "41000.00");
    assert_eq!(saved["header"]["difference"], "500.00");
    // Total charged: 41500.00 + 100.00 commission = 41600.00.
    assert_eq!(saved["totals"]["total"], "41600.00");
    assert_eq!(saved["number"], "КВ-000001");
    let pid = id(&saved["id"]);
    assert_eq!(
        triples(&cx.f.t, pid),
        vec![
            tr("333", "311", "41500.00"),
            tr("312", "333", "41000.00"),
            tr("942", "333", "500.00"),
            tr("92", "311", "100.00"),
        ]
    );
    let e = cx.f.t.entries(pid);
    // Contents are printed as is (generic_document): amounts «1 000,00», rates «41,5000».
    assert_eq!(
        e[0].entry.content,
        "Перераховано на купівлю 1 000,00 USD за курсом 41,5000"
    );
    assert_eq!(
        e[1].entry.content,
        "Зараховано 1 000,00 USD за курсом НБУ 41,0000"
    );
    assert_eq!(e[1].entry.dr_currency_code().as_deref(), Some("USD"));
    assert_eq!(e[1].entry.dr_cur_amount(), Some(a("1000.00")));
    assert_eq!(e[1].entry.dr_sub[0], Some(cx.usd_acc.to_string()));
    assert_eq!(
        e[2].entry.dr_sub[0],
        Some(cx.f.id_of("expense_item", "currency_purchase").to_string())
    );
    // 333 is closed
    assert_eq!(cx.f.t.net(cx.f.org, "333", "2026-03-31"), a("0.00"));
    // Hryvnia account: 50000.00 − 41500.00 − 100.00 = 8400.00.
    assert_eq!(
        cx.f.cash_balance("BANK", cx.f.bank, "2026-03-31"),
        a("8400.00")
    );
    // Currency account: 1000.00 USD worth 41000.00 UAH.
    assert_eq!(
        cx.f.cash_balance("BANK", cx.usd_acc, "2026-03-31"),
        a("1000.00")
    );
    let uah = cx.f.reg(
        "cash",
        DimFilter::new().eq("account", cx.usd_acc),
        "amount",
        "2026-03-31",
    );
    assert_eq!(uah, a("41000.00"));
}

#[test]
fn purchase_below_the_nbu_rate_is_income() {
    let mut cx = setup();
    let saved = cx.f.t.save_doc(
        purchase(
            &cx,
            json!({"currencyAmount": "500", "commercialRate": "40.6"}),
        ),
        true,
    );
    // 500 × 40.6000 = 20300.00; 500 × 41.0000 = 20500.00; gain 200.00 → Кт 711 «Дохід від
    // купівлі-продажу іноземної валюти» (Інструкція 291; not 714, which is the
    // operating exchange difference of П(С)БО 21)
    assert_eq!(saved["header"]["difference"], "-200.00");
    let pid = id(&saved["id"]);
    assert_eq!(
        triples(&cx.f.t, pid),
        vec![
            tr("333", "311", "20300.00"),
            tr("312", "333", "20500.00"),
            tr("333", "711", "200.00"),
        ]
    );
    let entries = cx.f.t.entries(pid);
    assert_eq!(
        entries[2].entry.cr_sub[0],
        Some(cx.f.id_of("income_item", "currency_sale").to_string())
    );
    // Every entry on 333 carries the cash-flow item «Купівля і продаж валюти».
    let exchange =
        cx.f.id_of("cash_flow_item", "currency_exchange")
            .to_string();
    assert_eq!(entries[0].entry.dr_sub[0], Some(exchange.clone()));
    assert_eq!(entries[1].entry.cr_sub[0], Some(exchange.clone()));
    assert_eq!(entries[2].entry.dr_sub[0], Some(exchange));
    assert_eq!(cx.f.t.net(cx.f.org, "333", "2026-03-31"), a("0.00"));
}

#[test]
fn purchase_at_the_nbu_rate_has_no_difference() {
    let mut cx = setup();
    let saved = cx.f.t.save_doc(
        purchase(&cx, json!({"currencyAmount": "10", "commercialRate": "41"})),
        true,
    );
    assert_eq!(
        triples(&cx.f.t, id(&saved["id"])),
        vec![tr("333", "311", "410.00"), tr("312", "333", "410.00")]
    );
}

#[test]
fn currency_amount_is_derived_from_the_hryvnia_amount() {
    let mut cx = setup();
    let r = cx.f.t.ok(
        "doc.recalculate",
        json!({"doc": purchase(&cx, json!({"uahAmount": "41500", "commercialRate": "41.5"}))}),
    );
    // 41500.00 / 41.5000 = 1000.00
    assert_eq!(r["header"]["currencyAmount"], "1000.00");
    assert_eq!(r["header"]["difference"], "500.00");
}

#[test]
fn draft_defaults_pick_the_accounts() {
    let mut cx = setup();
    let d = cx.f.t.ok(
        "doc.new",
        json!({"type": "cash.currency_purchase", "org": cx.f.org}),
    );
    assert_eq!(d["header"]["bankAccount"], json!(cx.f.bank));
    assert_eq!(d["header"]["currencyAccount"], json!(cx.usd_acc));
    assert_eq!(
        d["header"]["expenseItem"],
        json!(cx.f.id_of("expense_item", "currency_purchase"))
    );
}

#[test]
fn purchase_validation() {
    let mut cx = setup();
    // swapped accounts
    let mut doc = purchase(&cx, json!({"currencyAmount": "10", "commercialRate": "41"}));
    doc["header"]["bankAccount"] = json!(cx.usd_acc);
    doc["header"]["currencyAccount"] = json!(cx.f.bank);
    let err = cx.f.t.err("doc.save", json!({"doc": doc, "post": true}));
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    assert!(
        fields.contains(&"bankAccount") && fields.contains(&"currencyAccount"),
        "{fields:?}"
    );
    // No НБУ rate before 03-01.
    let mut doc = purchase(&cx, json!({"currencyAmount": "10", "commercialRate": "41"}));
    doc["date"] = json!("2026-02-27");
    let err = cx.f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert!(err.message.contains("Курс НБУ USD"), "{}", err.message);
    // zero amounts
    let err = cx.f.t.err(
        "doc.save",
        json!({"doc": purchase(&cx, json!({"currencyAmount": "0", "commercialRate": "0"})), "post": true}),
    );
    assert!(err.message.contains("Сума валюти"), "{}", err.message);
    // Not enough hryvnias: 2000 × 41 = 82000.00 > 50000.00.
    let err = cx.f.t.err(
        "doc.save",
        json!({"doc": purchase(&cx, json!({"currencyAmount": "2000", "commercialRate": "41"})), "post": true}),
    );
    assert_eq!(err.code, 1003);
    assert!(err.message.contains("Поточний рахунок"), "{}", err.message);
    // 50000.00 − 82000.00 = −32000.00
    assert!(err.message.contains("-32 000,00"), "{}", err.message);
}

#[test]
fn currency_account_pays_at_the_rate_of_the_payment_date() {
    let mut cx = setup();
    cx.f.t.save_doc(
        purchase(
            &cx,
            json!({"currencyAmount": "1000", "commercialRate": "41"}),
        ),
        true,
    );
    cx.f.t.set_rate("USD", "2026-03-20", "42.0000");
    let fee = cx.f.post(
        "cash.bank_payment",
        "2026-03-20",
        json!({"bankAccount": cx.usd_acc, "operation": "BANK_FEE", "amount": "5.00"}),
    );
    // 5.00 USD × 42.0000 = 210.00 UAH; their book value 41 000,00 × 5 / 1 000 = 205,00 is brought
    // to the day's rate: gain 5,00
    assert_eq!(
        triples(&cx.f.t, fee),
        vec![tr("92", "312", "210.00"), tr("312", "714", "5.00")]
    );
    let e = &cx.f.t.entries(fee)[0].entry;
    assert_eq!(e.cr_currency_code().as_deref(), Some("USD"));
    assert_eq!(e.cr_cur_amount(), Some(a("5.00")));
    // 1000.00 − 5.00 = 995.00 USD
    assert_eq!(
        cx.f.cash_balance("BANK", cx.usd_acc, "2026-03-31"),
        a("995.00")
    );
}

// ---- «Продаж валюти» ----------------------------------------------------------------------

/// [`setup`] plus 2000.00 USD on the currency account bought at 41.0000 (82000.00 UAH).
fn sale_setup() -> Cx {
    let cx = setup();
    let mut cx = cx;
    let usd = cx.f.t.currency("USD");
    cx.f.t.post_doc(
        "opening_balance",
        cx.f.org,
        "2026-02-28",
        json!({}),
        json!({"cash": [{"kind": "BANK", "bankAccount": cx.usd_acc, "currency": usd,
                         "amount": "82000.00", "curAmount": "2000.00"}]}),
    );
    cx
}

fn sale(cx: &Cx, on: &str, header: Value) -> Value {
    let mut h = json!({"bankAccount": cx.f.bank, "currencyAccount": cx.usd_acc});
    for (k, v) in header.as_object().unwrap() {
        h[k] = v.clone();
    }
    cx.f.t
        .doc_json("cash.currency_sale", cx.f.org, on, h, json!({}))
}

fn usd_on_account(cx: &Cx) -> (Amount, Amount) {
    let uah = cx.f.reg(
        "cash",
        DimFilter::new().eq("account", cx.usd_acc),
        "amount",
        "2026-03-31",
    );
    (cx.f.cash_balance("BANK", cx.usd_acc, "2026-03-31"), uah)
}

#[test]
fn sale_above_the_nbu_rate_books_income_and_cost_of_currency() {
    let mut cx = sale_setup();
    let saved = cx.f.t.save_doc(
        sale(
            &cx,
            "2026-03-10",
            json!({"currencyAmount": "1000", "commercialRate": "41.5", "commission": "50"}),
        ),
        true,
    );
    // Proceeds 1000 × 41.5000 = 41500.00; book value 1000 × 41.0000 = 41000.00; result 41500.00 −
    // 41000.00 = 500.00.
    assert_eq!(saved["number"], "ПРВ-000001");
    assert_eq!(saved["header"]["uahAmount"], "41500.00");
    assert_eq!(saved["header"]["nbuRate"], "41.0000");
    assert_eq!(saved["header"]["nbuAmount"], "41000.00");
    assert_eq!(saved["header"]["difference"], "500.00");
    assert_eq!(saved["totals"]["total"], "41500.00");
    let sid = id(&saved["id"]);
    // The bank's hryvnias close 334, only the difference is income.
    assert_eq!(
        triples(&cx.f.t, sid),
        vec![
            tr("334", "312", "41000.00"),
            tr("311", "334", "41500.00"),
            tr("334", "711", "500.00"),
            tr("92", "311", "50.00"),
        ]
    );
    let e = cx.f.t.entries(sid);
    assert_eq!(
        e[0].entry.content,
        "Перераховано на продаж 1 000,00 USD за курсом НБУ 41,0000"
    );
    assert_eq!(
        e[1].entry.content,
        "Зараховано від продажу 1 000,00 USD за курсом 41,5000"
    );
    // The currency leaves 312 and passes through 334 in USD.
    assert_eq!(e[0].entry.cr_currency_code().as_deref(), Some("USD"));
    assert_eq!(e[0].entry.cr_cur_amount(), Some(a("1000.00")));
    assert_eq!(e[0].entry.dr_cur_amount(), Some(a("1000.00")));
    assert_eq!(e[0].entry.cr_sub[0], Some(cx.usd_acc.to_string()));
    assert_eq!(
        e[0].entry.cr_sub[1],
        Some(
            cx.f.id_of("cash_flow_item", "currency_exchange")
                .to_string()
        )
    );
    assert_eq!(e[1].entry.dr_sub[0], Some(cx.f.bank.to_string()));
    // The currency leaves 334 with the bank's hryvnias.
    assert_eq!(e[1].entry.cr_cur_amount(), Some(a("1000.00")));
    assert_eq!(
        e[2].entry.cr_sub[0],
        Some(cx.f.id_of("income_item", "currency_sale").to_string())
    );
    // The result is hryvnias only in the currency of 334 (no revaluation of the transit).
    assert_eq!(e[2].entry.dr_cur_amount(), Some(a("0.00")));
    // 334 is closed in hryvnias and in currency
    assert_eq!(cx.f.t.net(cx.f.org, "334", "2026-03-31"), a("0.00"));
    // Only the difference 41500.00 − 41000.00 = 500.00 is income; 942 is not touched.
    assert_eq!(cx.f.t.net(cx.f.org, "711", "2026-03-31"), a("-500.00"));
    assert_eq!(cx.f.t.net(cx.f.org, "942", "2026-03-31"), a("0.00"));
    // Hryvnia account: 50000.00 + 41500.00 − 50.00 = 91450.00.
    assert_eq!(
        cx.f.cash_balance("BANK", cx.f.bank, "2026-03-31"),
        a("91450.00")
    );
    assert_eq!(cx.f.t.net(cx.f.org, "311", "2026-03-31"), a("91450.00"));
    // Currency account: 2000 − 1000 = 1000.00 USD, 82000.00 − 41000.00 = 41000.00 UAH.
    assert_eq!(usd_on_account(&cx), (a("1000.00"), a("41000.00")));
    assert_eq!(cx.f.t.net(cx.f.org, "312", "2026-03-31"), a("41000.00"));
}

#[test]
fn sale_below_the_nbu_rate_has_a_loss() {
    let mut cx = sale_setup();
    let saved = cx.f.t.save_doc(
        sale(
            &cx,
            "2026-03-10",
            json!({"currencyAmount": "500", "commercialRate": "40.6"}),
        ),
        true,
    );
    // 500 × 40.6000 = 20300.00 proceeds; 500 × 41.0000 = 20500.00 book value; −200.00
    assert_eq!(saved["header"]["difference"], "-200.00");
    assert_eq!(
        triples(&cx.f.t, id(&saved["id"])),
        vec![
            tr("334", "312", "20500.00"),
            tr("311", "334", "20300.00"),
            // 20500.00 − 20300.00: only the negative difference.
            tr("942", "334", "200.00"),
        ]
    );
    assert_eq!(cx.f.t.net(cx.f.org, "334", "2026-03-31"), a("0.00"));
}

#[test]
fn sold_currency_leaves_at_the_nbu_rate_of_the_sale_date() {
    let mut cx = sale_setup();
    cx.f.t.set_rate("USD", "2026-03-15", "42.0000");
    let saved = cx.f.t.save_doc(
        sale(
            &cx,
            "2026-03-20",
            json!({"currencyAmount": "1000", "commercialRate": "42.3"}),
        ),
        true,
    );
    // Book value 1000 × 42.0000 = 42000.00; proceeds 1000 × 42.3000 = 42300.00.
    assert_eq!(saved["header"]["nbuAmount"], "42000.00");
    assert_eq!(saved["header"]["difference"], "300.00");
    // НП(С)БО 21 п. 8: the sold 1000 USD are first brought from their book value 82000.00 × 1000 /
    // 2000 = 41000.00 to the НБУ rate of the sale date (gain 1000.00). The difference comes from
    // the calculator's `fx_money`, so the entries are compared regardless of order.
    let mut got = triples(&cx.f.t, id(&saved["id"]));
    got.sort();
    let mut want = vec![
        tr("334", "312", "42000.00"),
        tr("311", "334", "42300.00"),
        tr("334", "711", "300.00"),
        tr("312", "714", "1000.00"),
    ];
    want.sort();
    assert_eq!(got, want);
    // 1000 USD left, 82000.00 + 1000.00 − 42000.00 = 41000.00 UAH (at its book rate 41.0000)
    // until the month-end revaluation brings it to 1000 × 42.0000 = 42000.00
    assert_eq!(usd_on_account(&cx), (a("1000.00"), a("41000.00")));
}

#[test]
fn sale_currency_amount_is_derived_and_defaults_are_filled() {
    let mut cx = sale_setup();
    let r = cx.f.t.ok(
        "doc.recalculate",
        json!({"doc": sale(&cx, "2026-03-10", json!({"uahAmount": "20750", "commercialRate": "41.5"}))}),
    );
    // 20750.00 / 41.5000 = 500.00 USD; book value 500 × 41 = 20500.00; result 250.00
    assert_eq!(r["header"]["currencyAmount"], "500.00");
    assert_eq!(r["header"]["nbuAmount"], "20500.00");
    assert_eq!(r["header"]["difference"], "250.00");
    let d = cx.f.t.ok(
        "doc.new",
        json!({"type": "cash.currency_sale", "org": cx.f.org}),
    );
    assert_eq!(d["header"]["currencyAccount"], json!(cx.usd_acc));
    assert_eq!(d["header"]["bankAccount"], json!(cx.f.bank));
    assert_eq!(
        d["header"]["incomeItem"],
        json!(cx.f.id_of("income_item", "currency_sale"))
    );
    assert_eq!(
        d["header"]["expenseItem"],
        json!(cx.f.id_of("expense_item", "currency_sale_cost"))
    );
    assert_eq!(
        d["header"]["feeExpenseItem"],
        json!(cx.f.id_of("expense_item", "bank_fees"))
    );
}

#[test]
fn sale_validation() {
    let mut cx = sale_setup();
    let fields = |err: &engine::testing::RpcError| -> Vec<String> {
        err.data["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["field"].as_str().unwrap().to_string())
            .collect()
    };
    // swapped accounts
    let mut doc = sale(
        &cx,
        "2026-03-10",
        json!({"currencyAmount": "10", "commercialRate": "41"}),
    );
    doc["header"]["bankAccount"] = json!(cx.usd_acc);
    doc["header"]["currencyAccount"] = json!(cx.f.bank);
    let err = cx.f.t.err("doc.save", json!({"doc": doc, "post": true}));
    let f = fields(&err);
    assert!(
        f.contains(&"bankAccount".to_string()) && f.contains(&"currencyAccount".to_string()),
        "{f:?}"
    );
    // No НБУ rate before 03-01.
    let err = cx.f.t.err(
        "doc.save",
        json!({"doc": sale(&cx, "2026-02-27", json!({"currencyAmount": "10", "commercialRate": "41"})), "post": true}),
    );
    assert!(err.message.contains("Курс НБУ USD"), "{}", err.message);
    // zero amounts
    let err = cx.f.t.err(
        "doc.save",
        json!({"doc": sale(&cx, "2026-03-10", json!({"currencyAmount": "0", "commercialRate": "0"})), "post": true}),
    );
    let f = fields(&err);
    assert!(
        f.contains(&"currencyAmount".to_string()) && f.contains(&"commercialRate".to_string()),
        "{f:?}"
    );
    // Commission above the proceeds: 10 × 41 = 410.00 < 500.00.
    let err = cx.f.t.err(
        "doc.save",
        json!({"doc": sale(&cx, "2026-03-10", json!({"currencyAmount": "10", "commercialRate": "41", "commission": "500"})), "post": true}),
    );
    assert!(
        err.message.contains("перевищує суму зарахування"),
        "{}",
        err.message
    );
    // Not enough currency: 2000.00 − 2500.00 = −500.00 USD.
    let err = cx.f.t.err(
        "doc.save",
        json!({"doc": sale(&cx, "2026-03-10", json!({"currencyAmount": "2500", "commercialRate": "41"})), "post": true}),
    );
    assert_eq!(err.code, 1003);
    assert!(err.message.contains("-500,00"), "{}", err.message);
}

#[test]
fn unposting_a_sale_restores_the_currency() {
    let mut cx = sale_setup();
    let saved = cx.f.t.save_doc(
        sale(
            &cx,
            "2026-03-10",
            json!({"currencyAmount": "1000", "commercialRate": "41.5"}),
        ),
        true,
    );
    let sid = id(&saved["id"]);
    cx.f.t.ok("doc.unpost", json!({"id": sid}));
    assert!(cx.f.t.entries(sid).is_empty());
    assert_eq!(usd_on_account(&cx), (a("2000.00"), a("82000.00")));
    assert_eq!(
        cx.f.cash_balance("BANK", cx.f.bank, "2026-03-31"),
        a("50000.00")
    );
}

/// A database that stored 949, a value `cash.currencyPurchaseLossAccount` no longer offers: the
/// purchase posts the loss on 942, and `policy.get` (what the form shows) reads 942 too, not 949.
#[test]
fn a_stored_retired_loss_account_reads_as_942_in_the_posting_and_the_form() {
    let mut cx = setup();
    let org = cx.f.org;
    let from = chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
    cx.f.t.write(|ctx| {
        engine::testing::raw(ctx).set_core_info(
            engine::info::ACCOUNTING_POLICY,
            Some(&org),
            from,
            &[],
            json!({"cash": {"currencyPurchaseLossAccount": "949"}}),
        )
    });
    let doc = purchase(
        &cx,
        json!({"currencyAmount": "1000", "commercialRate": "41.5", "commission": "100"}),
    );
    let saved = cx.f.t.save_doc(doc, true);
    let pid = id(&saved["id"]);
    // 1000 × (41.5000 − 41.0000) = 500.00 → Дт 942 (Інструкція № 291, рах. 94)
    assert!(
        triples(&cx.f.t, pid).contains(&tr("942", "333", "500.00")),
        "{:?}",
        triples(&cx.f.t, pid)
    );
    let read =
        cx.f.t
            .ok("policy.get", json!({"org": org, "date": "2026-03-31"}));
    assert_eq!(read["cash"]["currencyPurchaseLossAccount"], "942", "{read}");
}

/// Money on an account whose currency card in an old database has a code outside ISO 4217 (saved
/// before the catalog checked it) is not posted. The document amount is read in the currency of its
/// account, and the error names the card in the catalog «Валюти» to fix (the posting plan rejects
/// it too, `Holder::iso_currency`).
#[test]
fn money_of_an_account_in_a_currency_outside_iso_4217_is_not_posted() {
    let mut f = Fx::new();
    f.t.ok(
        "catalog.save",
        json!({"type": "currency", "item": {"code": "PLN", "name": "Злотий", "data": {"numericCode": "985"}}}),
    );
    let pln = f.t.currency("PLN");
    let pln_acc = f.t.catalog(
        "bank_account",
        "Рахунок у злотих",
        json!({"org": f.org, "iban": USD_IBAN, "currency": pln}),
    );
    f.t.set_rate("PLN", "2026-03-01", "10.5000");
    let changed = engine::testing::unguarded(|| {
        f.t.conn.execute(
            "UPDATE pri_core_catalog_items SET code = 'ЗЛТ' WHERE type = 'currency' AND code = 'PLN'",
            [],
        )
    })
    .unwrap();
    assert_eq!(changed, 1);
    let err = f.post_err(
        "cash.bank_payment",
        "2026-03-10",
        json!({"bankAccount": pln_acc, "operation": "BANK_FEE", "amount": "5.00"}),
    );
    let text = format!("{} {}", err.message, err.data);
    assert!(
        text.contains("Код валюти «ЗЛТ» має складатися з трьох латинських літер (ISO 4217)")
            && text.contains("виправте код валюти «Злотий» у довіднику «Валюти»"),
        "{text}"
    );
}

/// A three-letter Latin code that is not on the ISO 4217 list («XYZ» in an old database) is not a
/// currency either: money on its account is not posted, as with «ЗЛТ» above (the check is against
/// the list, not for «three Latin letters»).
#[test]
fn money_of_an_account_in_three_latin_letters_off_the_iso_list_is_not_posted() {
    let mut f = Fx::new();
    f.t.ok(
        "catalog.save",
        json!({"type": "currency", "item": {"code": "PLN", "name": "Злотий", "data": {"numericCode": "985"}}}),
    );
    let pln = f.t.currency("PLN");
    let pln_acc = f.t.catalog(
        "bank_account",
        "Рахунок у злотих",
        json!({"org": f.org, "iban": USD_IBAN, "currency": pln}),
    );
    f.t.set_rate("PLN", "2026-03-01", "10.5000");
    let changed = engine::testing::unguarded(|| {
        f.t.conn.execute(
            "UPDATE pri_core_catalog_items SET code = 'XYZ' WHERE type = 'currency' AND code = 'PLN'",
            [],
        )
    })
    .unwrap();
    assert_eq!(changed, 1);
    let err = f.post_err(
        "cash.bank_payment",
        "2026-03-10",
        json!({"bankAccount": pln_acc, "operation": "BANK_FEE", "amount": "5.00"}),
    );
    let text = format!("{} {}", err.message, err.data);
    assert!(
        text.contains("Код валюти «XYZ» відсутній у переліку валют ISO 4217"),
        "{text}"
    );
}

/// A withdrawn currency (the kuna HRK, ISO 4217 List Three, withdrawn 01.2023) is valid for its
/// time: a payment in January 2023 is posted at its rate. After the month of withdrawal it is not:
/// НБУ has no rate, and the February payment is rejected with an error that names the month.
#[test]
fn money_in_a_withdrawn_currency_is_posted_only_up_to_its_withdrawal() {
    let mut f = Fx::new();
    // A card in an old database, saved before the kuna was withdrawn (the catalog now accepts only
    // current List One codes): another currency's card renamed in the database.
    f.t.ok(
        "catalog.save",
        json!({"type": "currency", "item": {"code": "PLN", "name": "Куна", "data": {"numericCode": "985"}}}),
    );
    let hrk = f.t.currency("PLN");
    let changed = engine::testing::unguarded(|| {
        f.t.conn.execute(
            "UPDATE pri_core_catalog_items SET code = 'HRK' WHERE type = 'currency' AND code = 'PLN'",
            [],
        )
    })
    .unwrap();
    assert_eq!(changed, 1);
    let hrk_acc = f.t.catalog(
        "bank_account",
        "Рахунок у кунах",
        json!({"org": f.org, "iban": USD_IBAN, "currency": hrk}),
    );
    f.t.set_rate("HRK", "2023-01-02", "5.0000");
    f.post(
        "cash.bank_receipt",
        "2023-01-10",
        json!({"bankAccount": hrk_acc, "operation": "OTHER", "corrAccount": "719", "amount": "20.00"}),
    );
    f.post(
        "cash.bank_payment",
        "2023-01-20",
        json!({"bankAccount": hrk_acc, "operation": "BANK_FEE", "amount": "5.00"}),
    );
    let err = f.post_err(
        "cash.bank_payment",
        "2023-02-01",
        json!({"bankAccount": hrk_acc, "operation": "BANK_FEE", "amount": "5.00"}),
    );
    let text = format!("{} {}", err.message, err.data);
    assert!(
        text.contains("Валюту «HRK» вилучено з обігу в 01.2023"),
        "{text}"
    );
    // Month-end revaluation of the 15,00 kuna left on the account: January is revalued at the rate
    // of its last day. February has no rate, so its closing is rejected with an error that names
    // the month of withdrawal, instead of revaluing at the last rate of 2023-01.
    let r = f.t.close_month(json!({"org": f.org, "period": "2023-01"}));
    assert_eq!(r["closed"], true, "{r:#}");
    let r = f.t.close_month(json!({"org": f.org, "period": "2023-02"}));
    assert_eq!(r["closed"], false, "{r:#}");
    assert_eq!(r["notices"][0]["field"], "fx_revaluation", "{r:#}");
    let text = r["error"].as_str().unwrap_or_default();
    assert!(
        text.contains("Валюту «HRK» вилучено з обігу в 01.2023")
            && text.contains("курсу НБУ на 28.02.2023 немає"),
        "{r:#}"
    );
}
