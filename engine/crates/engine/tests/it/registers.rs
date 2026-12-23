//! Registers, virtual tables, negative balance control, calculators and costing requests.

use engine::testing::TestFields;
use std::sync::{Arc, Mutex};

use engine::prelude::*;
use engine::testing::{FnDocument, TestApp, amount, date};
use engine::{MovementQuery, Periodicity, ResValue};
use pretty_assertions::assert_eq;

/// Records every calculator call: (org, keys, from).
type Calls = Arc<Mutex<Vec<(Id, Vec<DimKey>, Moment)>>>;

/// `mirror` calculator: for every primary `stock` movement of the dirty keys from `from`, writes a
/// derived movement of the same quantity into the test register `shadow`, recorded on the same
/// document with the same line number.
struct Mirror {
    calls: Calls,
}

impl Calculator for Mirror {
    fn code(&self) -> &str {
        "mirror"
    }

    fn watches(&self) -> &[&str] {
        &["stock"]
    }

    fn writes(&self) -> Writes {
        Writes {
            registers: &["shadow"],
            ..Writes::NOTHING
        }
    }

    fn recalc(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        keys: &[DimKey],
        from: Moment,
    ) -> Result<()> {
        self.calls.lock().unwrap().push((*org, keys.to_vec(), from));
        for key in keys {
            let (Some(wh), Some(item)) = (key.dim(0), key.dim(1)) else {
                continue;
            };
            let filter = DimFilter::new().eq("warehouse", wh).eq("item", item);
            // Drop previous derived rows of the key from `from`.
            let old = tx.movements(
                &MovementQuery::new("shadow", *org)
                    .filter(filter.clone())
                    .after(MomentBound::Before(from))
                    .source("mirror"),
            )?;
            for m in old {
                tx.delete_movements(&m.recorder_id, Some(m.line_no))?;
            }
            let primary = tx.movements(
                &MovementQuery::new("stock", *org)
                    .filter(filter)
                    .after(MomentBound::Before(from))
                    .source("primary"),
            )?;
            for m in primary {
                let rec = m.recorder();
                let mv = RegMovement::new("shadow", m.sign)
                    .dim("warehouse", wh)
                    .dim("item", item)
                    .qty("qty", m.row.qty("qty")?)
                    .line(m.line_no);
                tx.insert_movement(&rec, &mv)?;
            }
        }
        Ok(())
    }
}

/// `test_cost` calculator: values every costing request at 10.00 per unit (12.00 when the
/// organization's policy on the request date is the average method), writes derived stock
/// expense and the entry Dt `dr_account` Ct `cr_account`.
struct FlatCost;

impl Calculator for FlatCost {
    fn code(&self) -> &str {
        "test_cost"
    }

    fn watches(&self) -> &[&str] {
        &["stock"]
    }

    fn writes(&self) -> Writes {
        Writes {
            registers: &["stock"],
            request_accounts: true,
            ..Writes::NOTHING
        }
    }

    /// The calculator reads the accounting policy for the valuation method.
    fn reads(&self) -> Reads {
        Reads {
            info: &["accounting_policy"],
            ..Reads::NOTHING
        }
    }

    fn recalc(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        _keys: &[DimKey],
        from: Moment,
    ) -> Result<()> {
        let requests = tx.costing_requests(org, None, None, Some(MomentBound::Before(from)))?;
        for r in requests {
            tx.delete_movements(&r.recorder_id, Some(r.request.line_no))?;
            tx.delete_gl_entries(&r.recorder_id, Some(r.request.line_no))?;
            let unit = match tx.policy(org, r.moment.date)?.inventory_method {
                InventoryMethod::Average => 12,
                InventoryMethod::Fifo => 10,
            };
            let cost = Amount::from_int(unit).mul_dec(r.request.qty.decimal());
            let rec = r.recorder();
            let mut set = MovementSet::new();
            set.movement(
                RegMovement::expense("stock")
                    .dim("warehouse", r.request.location.encode())
                    .dim("item", r.request.item)
                    .qty("qty", r.request.qty)
                    .amount("amount", cost)
                    .line(r.request.line_no),
            );
            set.entry(
                GlEntry::new(&r.request.dr_account, &r.request.cr_account, cost)
                    .dr_subs(
                        r.request
                            .dr_sub
                            .iter()
                            .map(|s| s.clone().unwrap_or_default()),
                    )
                    .cr_subs([r.request.item.to_string(), r.request.location.encode()])
                    .cr_qty(r.request.qty)
                    .content(r.request.content.clone())
                    .line(r.request.line_no),
            );
            tx.write_movements(&rec, set)?;
        }
        Ok(())
    }
}

fn stock_docs(m: &mut ModuleBuilder<'_>) {
    m.register(
        RegisterDef::balance("shadow", "Тіньовий")
            .dim("warehouse", "Склад", Some("warehouse"))
            .dim("item", "Номенклатура", Some("item"))
            .resource("qty", "Кількість", ResourceKind::Qty),
    );
    let header = || {
        vec![
            FieldMeta::reference("warehouse", "Склад", "warehouse").required(),
            FieldMeta::reference("item", "Номенклатура", "item").required(),
            FieldMeta::qty("qty", "Кількість").required(),
        ]
    };
    m.document(FnDocument::new(
        DocumentTypeMeta::new("test_receipt", "Надходження", "Надходження", "test")
            .fields(header())
            .field(FieldMeta::amount("amount", "Сума")),
        |_, doc| {
            let h = &doc.header;
            let (wh, item, qty, sum) = (
                h.req_id("warehouse", "")?,
                h.req_id("item", "")?,
                h.get_qty("qty")?,
                h.get_amount("amount")?,
            );
            let mut set = MovementSet::new();
            set.movement(
                RegMovement::receipt("stock")
                    .dim("warehouse", wh)
                    .dim("item", item)
                    .dim("batch", doc.id)
                    .qty("qty", qty)
                    .amount("amount", sum),
            );
            set.entry(
                GlEntry::new("281", "631", sum)
                    .dr_subs([item, wh])
                    .dr_qty(qty),
            );
            Ok(set)
        },
    ));
    m.document(FnDocument::new(
        DocumentTypeMeta::new("test_issue", "Видача", "Видачі", "test").fields(header()),
        |_, doc| {
            let h = &doc.header;
            let mut set = MovementSet::new();
            set.movement(
                RegMovement::expense("stock")
                    .dim("warehouse", h.req_id("warehouse", "")?)
                    .dim("item", h.req_id("item", "")?)
                    .qty("qty", h.get_qty("qty")?),
            );
            Ok(set)
        },
    ));
    m.document(FnDocument::new(
        DocumentTypeMeta::new(
            "test_sale_cost",
            "Реалізація зі списанням",
            "Реалізації",
            "test",
        )
        .fields(header()),
        |_, doc| {
            let h = &doc.header;
            let item = h.req_id("item", "")?;
            let mut set = MovementSet::new();
            set.cost(
                CostingRequest::new(
                    engine::typed::Ref::new(h.req_id("warehouse", "")?),
                    engine::typed::Ref::new(item),
                    h.get_qty("qty")?,
                    "902",
                )
                .dr_subs([item])
                .content("Собівартість"),
            );
            Ok(set)
        },
    ));
    m.document(FnDocument::new(
        DocumentTypeMeta::new("test_pay", "Оплата", "Оплати", "test")
            .field(FieldMeta::string("account", "Рахунок").required())
            .field(FieldMeta::string("currency", "Валюта"))
            .field(FieldMeta::amount("amount", "Сума").required())
            .field(FieldMeta::amount("curAmount", "Сума у валюті")),
        |_, doc| {
            let h = &doc.header;
            let a = h.get_amount("amount")?;
            let currency = h
                .opt_str("currency")
                .unwrap()
                .unwrap_or_else(|| "UAH".into());
            let cur = h.opt_amount("curAmount")?.unwrap_or(a);
            let mv = if a.is_negative() {
                RegMovement::receipt("cash")
                    .amount("amount", -a)
                    .amount("curAmount", -cur)
            } else {
                RegMovement::expense("cash")
                    .amount("amount", a)
                    .amount("curAmount", cur)
            };
            let mut set = MovementSet::new();
            set.movement(
                mv.dim("kind", "BANK")
                    .dim("account", h.get_str("account").unwrap())
                    .dim("currency", currency),
            );
            Ok(set)
        },
    ));
}

fn stock_app(calls: Option<Calls>) -> TestApp {
    TestApp::builder()
        .configure(move |m| {
            stock_docs(m);
            if let Some(c) = &calls {
                m.calculator(Mirror { calls: c.clone() });
            }
        })
        .build()
}

fn post(
    t: &mut TestApp,
    doc_type: &str,
    org: Id,
    on: &str,
    header: Value,
) -> std::result::Result<Id, engine::testing::RpcError> {
    let doc = t.doc_json(doc_type, org, on, header, json!({}));
    t.call("doc.save", json!({"doc": doc, "post": true}))
        .map(|v| Id::parse(v["id"].as_str().unwrap()).unwrap())
}

#[test]
fn balance_turnovers_and_movements() {
    let mut t = stock_app(None);
    let org = t.org("ТОВ");
    let wh1 = t.warehouse("Склад 1");
    let wh2 = t.warehouse("Склад 2");
    let sugar = t.goods("Цукор");
    let salt = t.goods("Сіль");
    // 01.02: +10 sugar wh1 (250.00); 15.02: +4 salt wh1 (40.00); 01.03: +6 sugar wh2 (180.00);
    // 10.03: −3 sugar wh1
    post(
        &mut t,
        "test_receipt",
        org,
        "2026-02-01",
        json!({"warehouse": wh1, "item": sugar, "qty": "10", "amount": "250"}),
    )
    .unwrap();
    post(
        &mut t,
        "test_receipt",
        org,
        "2026-02-15",
        json!({"warehouse": wh1, "item": salt, "qty": "4", "amount": "40"}),
    )
    .unwrap();
    post(
        &mut t,
        "test_receipt",
        org,
        "2026-03-01",
        json!({"warehouse": wh2, "item": sugar, "qty": "6", "amount": "180"}),
    )
    .unwrap();
    post(
        &mut t,
        "test_issue",
        org,
        "2026-03-10",
        json!({"warehouse": wh1, "item": sugar, "qty": "3"}),
    )
    .unwrap();

    let end = MomentBound::end_of_day(date("2026-03-31"));
    // Total by item: sugar 10 + 6 − 3 = 13 (amount 430.00, the issue carried no amount), salt 4.
    let by_item = t.read(|ctx| ctx.balance("stock", &org, end, &DimFilter::new(), &["item"]));
    let sugar_row = by_item
        .iter()
        .find(|r| r.dim_id("item").unwrap() == Some(sugar))
        .unwrap();
    assert_eq!(sugar_row.qty("qty").unwrap(), Qty::from_int(13));
    assert_eq!(sugar_row.amount("amount").unwrap(), amount("430.00"));
    let salt_row = by_item
        .iter()
        .find(|r| r.dim_id("item").unwrap() == Some(salt))
        .unwrap();
    assert_eq!(salt_row.qty("qty").unwrap(), Qty::from_int(4));
    // Filter + bound before a day.
    let feb = t.read(|ctx| {
        ctx.balance_total(
            "stock",
            &org,
            MomentBound::start_of_day(date("2026-03-01")),
            &DimFilter::new().eq("item", sugar),
        )
    });
    assert_eq!(feb.qty("qty").unwrap(), Qty::from_int(10));
    let in_list = t.read(|ctx| {
        ctx.balance(
            "stock",
            &org,
            end,
            &DimFilter::new().is_in("warehouse", [wh2]),
            &[],
        )
    });
    assert_eq!(in_list[0].qty("qty").unwrap(), Qty::from_int(6));
    // empty filter result
    let none = t
        .read(|ctx| ctx.balance_total("stock", &org, end, &DimFilter::new().eq("item", Id::new())));
    assert_eq!(none.qty("qty").unwrap(), Qty::ZERO);
    // Monthly turnovers of sugar: Feb +10; Mar +6 −3.
    let turns = t.read(|ctx| {
        ctx.turnovers(
            "stock",
            &org,
            date("2026-01-01"),
            date("2026-03-31"),
            &DimFilter::new().eq("item", sugar),
            &[],
            Periodicity::Month,
        )
    });
    assert_eq!(turns.len(), 2);
    assert_eq!(turns[0].period, Some(date("2026-02-01")));
    assert_eq!(turns[0].receipt.qty("qty").unwrap(), Qty::from_int(10));
    assert_eq!(turns[1].receipt.qty("qty").unwrap(), Qty::from_int(6));
    assert_eq!(turns[1].expense.qty("qty").unwrap(), Qty::from_int(3));
    assert_eq!(turns[1].net_qty("qty").unwrap(), Qty::from_int(3));
    let by_wh = t.read(|ctx| {
        ctx.turnovers(
            "stock",
            &org,
            date("2026-03-01"),
            date("2026-03-31"),
            &DimFilter::new(),
            &["warehouse"],
            Periodicity::None,
        )
    });
    assert_eq!(by_wh.len(), 2);
    // Individual movements in moment order.
    let list = t.read(|ctx| {
        ctx.movements(&MovementQuery::new("stock", org).filter(DimFilter::new().eq("item", sugar)))
    });
    let qtys: Vec<(i8, Qty)> = list
        .iter()
        .map(|m| (m.sign, m.row.qty("qty").unwrap()))
        .collect();
    assert_eq!(
        qtys,
        vec![
            (1, Qty::from_int(10)),
            (1, Qty::from_int(6)),
            (-1, Qty::from_int(3))
        ]
    );
    let after = t.read(|ctx| {
        ctx.movements(
            &MovementQuery::new("stock", org)
                .after(MomentBound::end_of_day(date("2026-02-28")))
                .through(MomentBound::end_of_day(date("2026-03-05"))),
        )
    });
    assert_eq!(after.len(), 1);
    // Register movements appear in doc.movements.get with display names.
    let m = t.ok("doc.movements.get", json!({"id": list[0].recorder_id}));
    assert_eq!(m["registers"][0]["register"], "stock");
    assert_eq!(m["registers"][0]["rows"][0]["item$"], "Цукор");
    assert_eq!(m["registers"][0]["rows"][0]["qty"], "10.000");
    assert_eq!(m["gl"][0]["qty"], "10.000");
}

#[test]
fn negative_stock_is_rejected_unless_policy_allows() {
    let mut t = stock_app(None);
    let org = t.org("ТОВ");
    let wh = t.retail_warehouse("Основний");
    let sugar = t.goods("Цукор");
    post(
        &mut t,
        "test_receipt",
        org,
        "2026-03-01",
        json!({"warehouse": wh, "item": sugar, "qty": "10", "amount": "100"}),
    )
    .unwrap();
    post(
        &mut t,
        "test_issue",
        org,
        "2026-03-05",
        json!({"warehouse": wh, "item": sugar, "qty": "4"}),
    )
    .unwrap();
    // 10 − 4 − 7 = −1
    let err = post(
        &mut t,
        "test_issue",
        org,
        "2026-03-06",
        json!({"warehouse": wh, "item": sugar, "qty": "7"}),
    )
    .unwrap_err();
    assert_eq!(err.code, 1003);
    assert_eq!(
        err.message,
        "Недостатньо залишку (Товари на складах): Склад: Основний; Номенклатура: Цукор — Кількість після документа: -1"
    );
    assert_eq!(err.data["register"], "stock");
    assert_eq!(err.data["shortages"][0]["dims"]["item"], json!(sugar));
    // Nothing was saved.
    assert_eq!(t.ok("doc.list", json!({"org": org}))["total"], 2);
    // A back-dated issue before the receipt goes negative at its own moment.
    let err = post(
        &mut t,
        "test_issue",
        org,
        "2026-02-28",
        json!({"warehouse": wh, "item": sugar, "qty": "1"}),
    )
    .unwrap_err();
    assert_eq!(err.code, 1003);
    // Exactly the remaining quantity is fine.
    post(
        &mut t,
        "test_issue",
        org,
        "2026-03-06",
        json!({"warehouse": wh, "item": sugar, "qty": "6"}),
    )
    .unwrap();
    // Policy allowing negative stock from March.
    let policy = {
        let mut p = AccountingPolicy::default();
        p.allow_negative_stock = true;
        p
    };
    t.set_policy(org, "2026-03-01", &policy);
    post(
        &mut t,
        "test_issue",
        org,
        "2026-03-07",
        json!({"warehouse": wh, "item": sugar, "qty": "5"}),
    )
    .unwrap();
    let bal = t.read(|ctx| {
        ctx.balance_total(
            "stock",
            &org,
            MomentBound::end_of_day(date("2026-03-31")),
            &DimFilter::new(),
        )
    });
    assert_eq!(bal.qty("qty").unwrap(), Qty::from_int(-5));
    // The policy lifts the control only on a retail warehouse; a wholesale one stays controlled.
    let wholesale = t.warehouse("Оптовий");
    let err = post(
        &mut t,
        "test_issue",
        org,
        "2026-03-08",
        json!({"warehouse": wholesale, "item": sugar, "qty": "1"}),
    )
    .unwrap_err();
    assert_eq!(err.code, 1003);
    assert_eq!(err.data["register"], "stock");
}

#[test]
fn negative_cash_is_always_controlled() {
    let mut t = stock_app(None);
    let org = t.org("ТОВ");
    // Receipt of 100 (negative expense = receipt in the test document), then pay 150.
    post(
        &mut t,
        "test_pay",
        org,
        "2026-03-01",
        json!({"account": "00000000-0000-7000-8000-0000000000a1", "amount": "-100"}),
    )
    .unwrap();
    let policy = {
        let mut p = AccountingPolicy::default();
        p.allow_negative_stock = true;
        p
    };
    t.set_policy(org, "2026-03-01", &policy);
    let err = post(
        &mut t,
        "test_pay",
        org,
        "2026-03-02",
        json!({"account": "00000000-0000-7000-8000-0000000000a1", "amount": "150"}),
    )
    .unwrap_err();
    assert_eq!(err.code, 1003);
    assert!(err.message.contains("Грошові кошти"), "{}", err.message);
    assert!(
        err.message
            .contains("Рахунок / каса: 00000000-0000-7000-8000-0000000000a1"),
        "{}",
        err.message
    );
    // Another account has its own balance.
    let err = post(
        &mut t,
        "test_pay",
        org,
        "2026-03-02",
        json!({"account": "00000000-0000-7000-8000-0000000000a2", "amount": "1"}),
    )
    .unwrap_err();
    assert_eq!(err.code, 1003);
    // The control is on the amount in the account currency: a USD account with 100 USD (4 100 UAH)
    // may pay 100 USD valued at 4 200 UAH, although the UAH amount goes negative.
    post(
        &mut t,
        "test_pay",
        org,
        "2026-03-01",
        json!({"account": "00000000-0000-7000-8000-0000000000c1", "currency": "USD", "amount": "-4100", "curAmount": "-100"}),
    )
    .unwrap();
    post(
        &mut t,
        "test_pay",
        org,
        "2026-03-03",
        json!({"account": "00000000-0000-7000-8000-0000000000c1", "currency": "USD", "amount": "4200", "curAmount": "100"}),
    )
    .unwrap();
}

#[test]
fn calculator_receives_dirty_keys_and_derived_movements_follow_the_recorder() {
    let calls: Calls = Arc::new(Mutex::new(Vec::new()));
    let mut t = stock_app(Some(calls.clone()));
    let org = t.org("ТОВ");
    let wh = t.warehouse("Склад");
    let sugar = t.goods("Цукор");
    let salt = t.goods("Сіль");
    let r1 = post(
        &mut t,
        "test_receipt",
        org,
        "2026-03-01",
        json!({"warehouse": wh, "item": sugar, "qty": "10", "amount": "100"}),
    )
    .unwrap();
    {
        let c = calls.lock().unwrap();
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].0, org);
        assert_eq!(c[0].1.len(), 1);
        assert_eq!(c[0].1[0].register, "stock");
        assert_eq!(c[0].1[0].dim(0), Some(wh.to_string().as_str()));
        assert_eq!(c[0].1[0].dim(1), Some(sugar.to_string().as_str()));
        assert_eq!(c[0].2.date, date("2026-03-01"));
    }
    let shadow = |t: &TestApp| {
        t.read(|ctx| {
            ctx.balance_total(
                "shadow",
                &org,
                MomentBound::end_of_day(date("2026-12-31")),
                &DimFilter::new(),
            )
        })
        .qty("qty")
        .unwrap()
    };
    assert_eq!(shadow(&t), Qty::from_int(10));
    let i1 = post(
        &mut t,
        "test_issue",
        org,
        "2026-03-05",
        json!({"warehouse": wh, "item": sugar, "qty": "4"}),
    )
    .unwrap();
    assert_eq!(shadow(&t), Qty::from_int(6));
    // Derived movements are recorded on the issuing document.
    let derived = t.read(|ctx| ctx.recorder_movements(&i1));
    assert!(
        derived
            .iter()
            .any(|m| m.register == "shadow" && m.source == "mirror")
    );

    // Moving the receipt to an earlier date marks data dirty from the earlier of the old and new
    // moments.
    calls.lock().unwrap().clear();
    let mut doc = t.ok("doc.get", json!({"id": r1}));
    doc["date"] = json!("2026-02-20");
    t.save_doc(doc, false);
    {
        let c = calls.lock().unwrap();
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].2.date, date("2026-02-20"));
    }
    assert_eq!(shadow(&t), Qty::from_int(6));

    // Changing the item of the receipt makes both the old and the new key dirty.
    let mut doc = t.ok("doc.get", json!({"id": r1}));
    doc["header"]["item"] = json!(salt);
    // The receipt was the only sugar for the later issue of 4: moving it to salt is rejected.
    let err = t.err("doc.save", json!({"doc": doc.clone(), "post": false}));
    assert_eq!(err.code, 1003);
    assert!(err.message.contains("Видача"), "{}", err.message);
    // With another sugar receipt covering the issue, the change goes through.
    post(
        &mut t,
        "test_receipt",
        org,
        "2026-03-02",
        json!({"warehouse": wh, "item": sugar, "qty": "4", "amount": "40"}),
    )
    .unwrap();
    calls.lock().unwrap().clear();
    t.save_doc(doc, false);
    {
        let c = calls.lock().unwrap();
        let mut items: Vec<String> = c[0]
            .1
            .iter()
            .map(|k| k.dim(1).unwrap().to_string())
            .collect();
        items.sort();
        let mut expected = vec![sugar.to_string(), salt.to_string()];
        expected.sort();
        assert_eq!(items, expected);
    }
    // Unposting deletes the recorder's derived movements and recalculates the key.
    t.ok("doc.unpost", json!({"id": i1}));
    assert!(t.read(|ctx| ctx.recorder_movements(&i1)).is_empty());
    // 10 salt + 4 sugar
    assert_eq!(shadow(&t), Qty::from_int(14));
}

#[test]
fn costing_requests_are_stored_and_valued_by_the_calculator() {
    let mut t = TestApp::builder()
        .configure(|m| {
            stock_docs(m);
            m.calculator(FlatCost);
        })
        .build();
    let org = t.org("ТОВ");
    let wh = t.warehouse("Склад");
    let sugar = t.goods("Цукор");
    post(
        &mut t,
        "test_receipt",
        org,
        "2026-03-01",
        json!({"warehouse": wh, "item": sugar, "qty": "10", "amount": "100"}),
    )
    .unwrap();
    let sale = post(
        &mut t,
        "test_sale_cost",
        org,
        "2026-03-05",
        json!({"warehouse": wh, "item": sugar, "qty": "3"}),
    )
    .unwrap();
    let reqs = t.read(|ctx| ctx.recorder_costing_requests(&sale));
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].request.qty, Qty::from_int(3));
    assert_eq!(reqs[0].request.dr_account, "902");
    assert_eq!(reqs[0].request.cr_account, "281");
    assert_eq!(reqs[0].request.line_no, 1);
    // derived: 3 × 10.00 = 30.00
    let e = t.entries(sale);
    assert_eq!(e.len(), 1);
    assert_eq!(
        (
            e[0].entry.dr.as_str(),
            e[0].entry.cr.as_str(),
            e[0].entry.amount
        ),
        ("902", "281", amount("30.00"))
    );
    assert_eq!(e[0].source, "test_cost");
    assert_eq!(t.net(org, "281", "2026-03-31"), amount("70.00"));
    let stock = t.read(|ctx| {
        ctx.balance_total(
            "stock",
            &org,
            MomentBound::end_of_day(date("2026-03-31")),
            &DimFilter::new(),
        )
    });
    assert_eq!(stock.qty("qty").unwrap(), Qty::from_int(7));
    // Negative control sees the derived write-off: selling 8 more is rejected.
    let err = post(
        &mut t,
        "test_sale_cost",
        org,
        "2026-03-06",
        json!({"warehouse": wh, "item": sugar, "qty": "8"}),
    )
    .unwrap_err();
    assert_eq!(err.code, 1003);
    // Repost keeps exactly one derived set.
    t.ok("doc.post", json!({"id": sale}));
    assert_eq!(t.entries(sale).len(), 1);
    // Unpost removes requests and derived movements.
    t.ok("doc.unpost", json!({"id": sale}));
    assert!(
        t.read(|ctx| ctx.recorder_costing_requests(&sale))
            .is_empty()
    );
    assert!(t.entries(sale).is_empty());
    assert_eq!(t.net(org, "281", "2026-03-31"), amount("100.00"));
}

#[test]
fn register_definitions_are_validated_on_insert() {
    let mut t = stock_app(None);
    let org = t.org("ТОВ");
    let doc_id = post(
        &mut t,
        "test_pay",
        org,
        "2026-03-01",
        json!({"account": "a", "amount": "-1"}),
    )
    .unwrap();
    let rec = engine::testing::recorder(
        engine::typed::AnyDocRef(doc_id),
        org,
        Moment::new(date("2026-03-01"), 1),
    );
    let err = t
        .try_write(|ctx| {
            engine::testing::raw(ctx).insert_movement(
                &rec,
                "x",
                &RegMovement::receipt("stock").dim("color", "red"),
            )
        })
        .unwrap_err();
    assert!(err.to_string().contains("невідомий вимір «color»"));
    let err = t
        .try_write(|ctx| {
            engine::testing::raw(ctx).insert_movement(
                &rec,
                "x",
                &RegMovement::receipt("stock").amount("qty", Amount::ZERO),
            )
        })
        .unwrap_err();
    assert!(err.to_string().contains("має інший тип"));
    let err = t
        .try_write(|ctx| {
            engine::testing::raw(ctx).insert_movement(&rec, "x", &RegMovement::receipt("nope"))
        })
        .unwrap_err();
    assert!(err.to_string().contains("не зареєстровано"));
    let err = t
        .try_write(|ctx| {
            engine::testing::raw(ctx).insert_movement(&rec, "x", &RegMovement::new("stock", 0))
        })
        .unwrap_err();
    assert!(err.to_string().contains("+1 або −1"));
}

#[test]
fn shared_registers_are_registered() {
    let mut t = TestApp::new();
    let regs = t.ok("meta.registers", json!({}));
    let codes: Vec<&str> = regs
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        codes,
        vec![
            "stock",
            "settlements",
            "cash",
            "money_nature",
            "vat_events",
            "accountable"
        ]
    );
    assert_eq!(regs[0]["controlNegative"], true);
    assert_eq!(regs[0]["negativePolicyFlag"], "allowNegativeStock");
    assert_eq!(regs[3]["kind"], "TURNOVER");
}

/// The information register `hr` of the tests: the HR data of an employee.
fn declare_hr(m: &mut ModuleBuilder<'_>) {
    m.register(
        engine::InfoRegisterDef::new(
            "hr",
            "Кадрові дані (тест)",
            engine::Overlap::Exclusive,
            engine::typed::DataClass::ClosingInput,
        )
        .org_scoped()
        .dim("employee", "Працівник", None)
        .value(FieldMeta::string("salary", "Оклад")),
    );
}

#[test]
fn info_registers_slice_last() {
    // A record of a register that no module declares is not written (D11).
    let mut t = TestApp::builder().configure(declare_hr).build();
    let org = t.org("ТОВ");
    t.write(|ctx| {
        ctx.set_info(
            "hr",
            Some(&org),
            date("2026-01-01"),
            &["emp1"],
            json!({"salary": "10000"}),
            None,
        )?;
        ctx.set_info(
            "hr",
            Some(&org),
            date("2026-03-01"),
            &["emp1"],
            json!({"salary": "12000"}),
            None,
        )?;
        ctx.set_info(
            "hr",
            Some(&org),
            date("2026-02-01"),
            &["emp2"],
            json!({"salary": "9000"}),
            None,
        )?;
        // This replaces the record of the same key and period.
        ctx.set_info(
            "hr",
            Some(&org),
            date("2026-03-01"),
            &["emp1"],
            json!({"salary": "12500"}),
            None,
        )
    });
    let at = |d: &str, emp: &str| {
        t.read(|ctx| ctx.slice_last("hr", Some(&org), date(d), &[emp]))
            .map(|r| r.value["salary"].clone())
    };
    assert_eq!(at("2025-12-31", "emp1"), None);
    assert_eq!(at("2026-02-15", "emp1"), Some(json!("10000")));
    assert_eq!(at("2026-03-01", "emp1"), Some(json!("12500")));
    assert_eq!(at("2026-03-01", "emp2"), Some(json!("9000")));
    let hist = t.read(|ctx| ctx.info_history("hr", Some(&org), &["emp1"]));
    assert_eq!(hist.len(), 2);
    let all = t.read(|ctx| ctx.info_history("hr", Some(&org), &[]));
    assert_eq!(all.len(), 3);
    // Another organization sees nothing.
    let other = t.org("Інша");
    assert!(
        t.read(|ctx| ctx.slice_last("hr", Some(&other), date("2026-12-31"), &[]))
            .is_none()
    );
}

#[test]
fn documents_can_write_info_records_that_follow_posting() {
    let mut t = TestApp::builder()
        .configure(|m| {
            declare_hr(m);
            m.document(FnDocument::new(
                DocumentTypeMeta::new("test_hire", "Прийом", "Прийоми", "test")
                    .field(FieldMeta::amount("salary", "Оклад")),
                |ctx, doc| {
                    let mut set = MovementSet::new();
                    set.info(InfoWrite {
                        register: "hr".into(),
                        org: Some(ctx.org()),
                        period: ctx.date(),
                        dims: vec!["emp".into()],
                        value: json!({"salary": doc.header.get_amount("salary")?}),
                    });
                    Ok(set)
                },
            ));
        })
        .build();
    let org = t.org("ТОВ");
    let id = t.post_doc(
        "test_hire",
        org,
        "2026-03-01",
        json!({"salary": "15000"}),
        json!({}),
    );
    let rec = t
        .read(|ctx| ctx.slice_last("hr", Some(&org), date("2026-03-31"), &["emp"]))
        .unwrap();
    assert_eq!(rec.value["salary"], "15000.00");
    assert_eq!(rec.recorder, Some(id));
    t.ok("doc.unpost", json!({"id": id}));
    assert!(
        t.read(|ctx| ctx.slice_last("hr", Some(&org), date("2026-03-31"), &["emp"]))
            .is_none()
    );
}

/// Two documents writing the record of the register `hr` of the employee `emp` from their
/// `effectiveDate`, the register declared with `overlap`.
fn hr_orders(overlap: engine::Overlap) -> TestApp {
    TestApp::builder()
        .configure(move |m| {
            m.register(
                engine::InfoRegisterDef::new(
                    "hr",
                    "Кадрові дані (тест)",
                    overlap,
                    engine::typed::DataClass::ClosingInput,
                )
                .org_scoped()
                .dim("employee", "Працівник", None)
                .value(FieldMeta::string("salary", "Оклад")),
            );
            m.document(FnDocument::new(
                DocumentTypeMeta::new("test_order", "Наказ", "Накази", "test")
                    .field(FieldMeta::date("effectiveDate", "Діє з"))
                    .field(FieldMeta::amount("salary", "Оклад")),
                |ctx, doc| {
                    let mut set = MovementSet::new();
                    set.info(InfoWrite {
                        register: "hr".into(),
                        org: Some(ctx.org()),
                        period: doc.header.get_date("effectiveDate")?.unwrap_or(ctx.date()),
                        dims: vec!["emp".into()],
                        value: json!({"salary": doc.header.get_amount("salary")?}),
                    });
                    Ok(set)
                },
            ));
        })
        .build()
}

/// An April order with the key of the March order's record (the same employee, effective from
/// 01.03) does not silently remove that record: an exclusive register rejects it (1006
/// INFO_KEY_TAKEN, «На 01.03.2026 уже діє …»). The March order keeps its record, and reposting it
/// does not conflict with itself.
#[test]
fn an_exclusive_register_refuses_the_key_of_another_document() {
    let mut t = hr_orders(engine::Overlap::Exclusive);
    let org = t.org("ТОВ");
    let march = t.post_doc(
        "test_order",
        org,
        "2026-03-01",
        json!({"effectiveDate": "2026-03-01", "salary": "15000"}),
        json!({}),
    );
    let err = t.err(
        "doc.save",
        json!({"doc": {"type": "test_order", "org": org, "date": "2026-04-10",
            "header": {"effectiveDate": "2026-03-01", "salary": "18000"}}, "post": true}),
    );
    assert_eq!(err.code, 1006, "{}", err.message);
    assert!(
        err.message.contains("На 01.03.2026 уже діє"),
        "{}",
        err.message
    );
    assert_eq!(err.data["kind"], "INFO_KEY_TAKEN");
    let rec = t
        .read(|ctx| ctx.slice_last("hr", Some(&org), date("2026-03-31"), &["emp"]))
        .unwrap();
    assert_eq!(rec.value["salary"], "15000.00");
    assert_eq!(rec.recorder, Some(march));
    // The March order itself writes its key again.
    t.ok("doc.post", json!({"id": march}));
    // The journal seals the record with the document rows, the repost check sees it.
    let check = t.ok(
        "integrity.repost.start",
        json!({"org": org, "from": "2026-03-01", "to": "2026-04-30"}),
    );
    assert_eq!(check["ok"], true, "{check}");
}

/// A register where a later document legally supersedes an earlier one keeps both records: a read
/// takes the later document, and unposting it brings the earlier one back.
#[test]
fn a_superseding_register_keeps_both_records_and_reads_the_later() {
    let mut t = hr_orders(engine::Overlap::SupersededByLater);
    let org = t.org("ТОВ");
    let march = t.post_doc(
        "test_order",
        org,
        "2026-03-01",
        json!({"effectiveDate": "2026-03-01", "salary": "15000"}),
        json!({}),
    );
    let april = t.post_doc(
        "test_order",
        org,
        "2026-04-10",
        json!({"effectiveDate": "2026-03-01", "salary": "18000"}),
        json!({}),
    );
    let at = |t: &mut TestApp| {
        t.read(|ctx| ctx.slice_last("hr", Some(&org), date("2026-03-31"), &["emp"]))
            .unwrap()
    };
    let rec = at(&mut t);
    assert_eq!(
        (rec.value["salary"].clone(), rec.recorder),
        (json!("18000.00"), Some(april))
    );
    t.ok("doc.unpost", json!({"id": april}));
    let rec = at(&mut t);
    assert_eq!(
        (rec.value["salary"].clone(), rec.recorder),
        (json!("15000.00"), Some(march))
    );
}

/// Every read of the records applies the same «the later document supersedes» order. With two
/// records under one key and date (the March record of the April order and that of the March
/// order), the last record of the key, the slice of the reports' query API and the history all
/// agree on the record of the later document.
#[test]
fn every_reading_takes_the_later_document_of_one_key_and_date() {
    use engine::platform::ledger::query::{
        Cond, Expr, KeyVal, Limits, Op, Param, QueryPlan, Relation,
    };
    let mut t = hr_orders(engine::Overlap::SupersededByLater);
    let org = t.org("ТОВ");
    // The later one first by its id: the order is by the documents, not by the rows.
    let april = t.post_doc(
        "test_order",
        org,
        "2026-04-10",
        json!({"effectiveDate": "2026-03-01", "salary": "18000"}),
        json!({}),
    );
    let march = t.post_doc(
        "test_order",
        org,
        "2026-03-01",
        json!({"effectiveDate": "2026-03-01", "salary": "15000"}),
        json!({}),
    );
    assert_ne!(march, april);
    let last = t
        .read(|ctx| ctx.slice_last("hr", Some(&org), date("2026-03-31"), &["emp"]))
        .unwrap();
    let slice = QueryPlan {
        keys: vec![Expr::Col("recorder_id")],
        ..QueryPlan::new(Relation::InfoSlice {
            register: "hr".into(),
            partition: vec!["d1"],
            base: vec![
                Cond::Cmp {
                    expr: Expr::Col("org_id"),
                    op: Op::Eq,
                    value: Param::Text(org.to_string()),
                },
                Cond::Cmp {
                    expr: Expr::Col("period"),
                    op: Op::Le,
                    value: Param::Date(date("2026-03-31")),
                },
            ],
        })
    };
    let rows = t.read(|ctx| {
        ctx.query(
            &slice,
            Limits {
                deadline: std::time::Instant::now() + std::time::Duration::from_secs(5),
                max_rows: 10,
            },
        )
        .map_err(|e| Error::internal(format!("{e:?}")))
    });
    let history = t.read(|ctx| ctx.info_history("hr", Some(&org), &["emp"]));
    let of_history = history
        .iter()
        .rfind(|r| r.period == date("2026-03-01"))
        .and_then(|r| r.recorder);
    assert_eq!(last.recorder, Some(april), "the last record of the key");
    assert_eq!(
        rows.iter().map(|r| r.keys[0].clone()).collect::<Vec<_>>(),
        vec![KeyVal::Text(april.to_string())],
        "the slice of the query API"
    );
    assert_eq!(
        of_history,
        Some(april),
        "the last of the date in the history"
    );
}

#[test]
fn savepoint_and_dry_run() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ");
    let before = t.read(|ctx| ctx.catalog_items("counterparty", None)).len();
    let result: Result<()> = t.write(|ctx| {
        let r = ctx.savepoint(|c| {
            c.create_catalog_item("counterparty", "", "Тимчасовий", json!({"kind": "LEGAL"}))?;
            Err(Error::business("стоп"))
        });
        Ok(r)
    });
    assert!(result.is_err());
    assert_eq!(
        t.read(|ctx| ctx.catalog_items("counterparty", None)).len(),
        before
    );
    let seen = t.write(|ctx| {
        ctx.probe(|c| {
            c.create_catalog_item("counterparty", "", "Прев'ю", json!({"kind": "LEGAL"}))?;
            Ok(c.catalog_items("counterparty", None)?.len())
        })
    });
    assert_eq!(seen, before + 1);
    assert_eq!(
        t.read(|ctx| ctx.catalog_items("counterparty", None)).len(),
        before
    );
    let _ = org;
}

fn cost_app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            stock_docs(m);
            m.calculator(FlatCost);
        })
        .build()
}

fn costing_total(t: &TestApp, doc: Id) -> Amount {
    t.entries(doc)
        .iter()
        .filter(|e| e.source == "test_cost")
        .map(|e| e.entry.amount)
        .sum()
}

#[test]
fn policy_cannot_change_inside_the_closed_period() {
    let mut t = cost_app();
    let org = t.org("ТОВ");
    let wh = t.warehouse("Склад");
    let sugar = t.goods("Цукор");
    post(
        &mut t,
        "test_receipt",
        org,
        "2026-03-01",
        json!({"warehouse": wh, "item": sugar, "qty": "10", "amount": "100"}),
    )
    .unwrap();
    let march = post(
        &mut t,
        "test_sale_cost",
        org,
        "2026-03-05",
        json!({"warehouse": wh, "item": sugar, "qty": "3"}),
    )
    .unwrap();
    let april = post(
        &mut t,
        "test_sale_cost",
        org,
        "2026-04-10",
        json!({"warehouse": wh, "item": sugar, "qty": "2"}),
    )
    .unwrap();
    // FIFO in the test calculator: 10.00 per unit → 3 × 10 and 2 × 10
    assert_eq!(costing_total(&t, march), amount("30.00"));
    assert_eq!(costing_total(&t, april), amount("20.00"));
    t.set_lock(org, Some("2026-03-31"));
    // The average method from March would revalue the closed March sale: refused.
    let err = t.err(
        "policy.set",
        json!({"org": org, "validFrom": "2026-03-01", "policy": {"inventoryMethod": "AVERAGE"}}),
    );
    assert_eq!(err.code, 1002);
    assert_eq!(err.data["lockDate"], "2026-03-31");
    // The lock date itself is closed too; negative stock may not be allowed retroactively either.
    let err = t.err(
        "policy.set",
        json!({"org": org, "validFrom": "2026-01-01", "policy": {"allowNegativeStock": true}}),
    );
    assert_eq!(err.code, 1002);
    assert_eq!(costing_total(&t, march), amount("30.00"));
    assert_eq!(
        t.ok("policy.get", json!({"org": org, "date": "2026-03-05"}))["inventoryMethod"],
        "FIFO"
    );
    // The change applies from the first open month and revalues only the open period: April 2 ×
    // 12.00 = 24.00, March stays 30.00.
    t.ok(
        "policy.set",
        json!({"org": org, "validFrom": "2026-04-01", "policy": {"inventoryMethod": "AVERAGE"}}),
    );
    assert_eq!(costing_total(&t, march), amount("30.00"));
    assert_eq!(costing_total(&t, april), amount("24.00"));
}

#[test]
fn unposting_a_receipt_that_paid_for_later_payments_is_rejected() {
    let mut t = stock_app(None);
    let org = t.org("ТОВ");
    // 01.03: +100.00 on the account a1; 05.03: −60.00
    let receipt = post(
        &mut t,
        "test_pay",
        org,
        "2026-03-01",
        json!({"account": "00000000-0000-7000-8000-0000000000a1", "amount": "-100"}),
    )
    .unwrap();
    let payment = post(
        &mut t,
        "test_pay",
        org,
        "2026-03-05",
        json!({"account": "00000000-0000-7000-8000-0000000000a1", "amount": "60"}),
    )
    .unwrap();
    let err = t.err("doc.unpost", json!({"id": receipt}));
    assert_eq!(err.code, 1003);
    // Without the receipt the balance after the payment would be 0 − 60.00.
    let s = &err.data["shortages"][0];
    assert_eq!(s["balance"], "-60.00");
    assert_eq!(s["document"]["id"], json!(payment));
    assert_eq!(s["document"]["date"], "2026-03-05");
    assert_eq!(
        err.message,
        "Недостатньо залишку (Грошові кошти): Вид: Банківський рахунок; Рахунок / каса: 00000000-0000-7000-8000-0000000000a1; Валюта: UAH — Сума у валюті рахунку після документа «Оплата 000002 від 05.03.2026»: -60,00"
    );
    // Nothing changed.
    assert!(t.doc(receipt).is_posted());
    assert_eq!(t.read(|ctx| ctx.recorder_movements(&receipt)).len(), 1);
    // The deletion mark unposts first, so the same control applies.
    assert_eq!(
        t.err("doc.markDeleted", json!({"id": receipt, "mark": true}))
            .code,
        1003
    );
    // Reducing the receipt below the payment: 50.00 − 60.00.
    let mut doc = t.ok("doc.get", json!({"id": receipt}));
    doc["header"]["amount"] = json!("-50");
    let err = t.err("doc.save", json!({"doc": doc}));
    assert_eq!(err.code, 1003);
    assert_eq!(err.data["shortages"][0]["balance"], "-10.00");
    // Reducing it to exactly the payment is fine: 60.00 − 60.00 = 0.
    doc["header"]["amount"] = json!("-60");
    t.save_doc(doc, false);
    // Once the payment is gone the receipt may go too.
    t.ok("doc.unpost", json!({"id": payment}));
    t.ok("doc.unpost", json!({"id": receipt}));
    t.ok("doc.markDeleted", json!({"id": receipt, "mark": true}));
}

#[test]
fn reducing_or_moving_a_receipt_past_its_issue_is_rejected() {
    let mut t = stock_app(None);
    let org = t.org("ТОВ");
    let wh = t.warehouse("Склад");
    let sugar = t.goods("Цукор");
    let receipt = post(
        &mut t,
        "test_receipt",
        org,
        "2026-03-01",
        json!({"warehouse": wh, "item": sugar, "qty": "10", "amount": "100"}),
    )
    .unwrap();
    let issue = post(
        &mut t,
        "test_issue",
        org,
        "2026-03-05",
        json!({"warehouse": wh, "item": sugar, "qty": "8"}),
    )
    .unwrap();
    let edit = |t: &mut TestApp, change: &dyn Fn(&mut Value)| {
        let mut doc = t.ok("doc.get", json!({"id": receipt}));
        change(&mut doc);
        t.call("doc.save", json!({"doc": doc}))
    };
    // 5 − 8 = −3 after the issue
    let err = edit(&mut t, &|d| d["header"]["qty"] = json!("5")).unwrap_err();
    assert_eq!(err.code, 1003);
    assert_eq!(err.data["shortages"][0]["balance"], "-3.000");
    assert_eq!(err.data["shortages"][0]["document"]["id"], json!(issue));
    // Moved after the issue: 0 − 8 = −8 at 05.03.
    let err = edit(&mut t, &|d| d["date"] = json!("2026-03-10")).unwrap_err();
    assert_eq!(err.code, 1003);
    assert_eq!(err.data["shortages"][0]["balance"], "-8.000");
    // Moved to another warehouse: the old key loses its goods.
    let other = t.warehouse("Інший");
    let err = edit(&mut t, &|d| d["header"]["warehouse"] = json!(other)).unwrap_err();
    assert_eq!(err.code, 1003);
    // Larger, earlier, unchanged and exactly sufficient reposts all succeed.
    edit(&mut t, &|d| d["header"]["qty"] = json!("12")).unwrap();
    edit(&mut t, &|d| d["date"] = json!("2026-02-20")).unwrap();
    edit(&mut t, &|_| {}).unwrap();
    t.ok("doc.post", json!({"id": receipt}));
    edit(&mut t, &|d| d["header"]["qty"] = json!("8")).unwrap();
    let bal = t.read(|ctx| {
        ctx.balance_total(
            "stock",
            &org,
            MomentBound::end_of_day(date("2026-03-31")),
            &DimFilter::new().eq("item", sugar),
        )
    });
    assert_eq!(bal.qty("qty").unwrap(), Qty::ZERO);
}

#[test]
fn a_backdated_issue_may_not_take_what_a_later_issue_spent() {
    let mut t = stock_app(None);
    let org = t.org("ТОВ");
    let wh = t.warehouse("Склад");
    let sugar = t.goods("Цукор");
    let item = |qty: &str| json!({"warehouse": wh, "item": sugar, "qty": qty, "amount": "1"});
    // An issue has no amount (the type has no such field: суворе введення).
    let issue = |qty: &str| json!({"warehouse": wh, "item": sugar, "qty": qty});
    post(&mut t, "test_receipt", org, "2026-03-01", item("10")).unwrap();
    let later = post(&mut t, "test_issue", org, "2026-03-20", issue("10")).unwrap();
    // Covered at its own date (10 − 4 = 6), but after the issue of 20.03 the balance would be 10 −
    // 4 − 10 = −4, so it is rejected and the later document is named.
    let err = post(&mut t, "test_issue", org, "2026-03-10", issue("4")).unwrap_err();
    assert_eq!(err.code, 1003);
    let s = &err.data["shortages"][0];
    assert_eq!(s["balance"], "-4.000");
    assert_eq!(s["document"]["id"], json!(later));
    assert_eq!(s["document"]["date"], "2026-03-20");
    assert_eq!(
        err.message,
        "Недостатньо залишку (Товари на складах): Склад: Склад; Номенклатура: Цукор — Кількість після документа «Видача 000001 від 20.03.2026»: -4"
    );
    // Nothing was saved.
    assert_eq!(t.ok("doc.list", json!({"org": org}))["total"], 2);
    // A receipt before the later issue covers it: 10 − 4 + 5 − 10 = 1.
    post(&mut t, "test_receipt", org, "2026-03-15", item("5")).unwrap();
    let early = post(&mut t, "test_issue", org, "2026-03-10", issue("4")).unwrap();
    // Reposting unchanged and a smaller quantity are fine, a larger one is not: 10 − 6 + 5 − 10.
    let edit = |t: &mut TestApp, qty: &str| {
        let mut doc = t.ok("doc.get", json!({"id": early}));
        doc["header"]["qty"] = json!(qty);
        t.call("doc.save", json!({"doc": doc, "post": true}))
    };
    edit(&mut t, "4").unwrap();
    t.ok("doc.post", json!({"id": early}));
    let err = edit(&mut t, "6").unwrap_err();
    assert_eq!(err.code, 1003);
    assert_eq!(err.data["shortages"][0]["balance"], "-1.000");
    assert_eq!(err.data["shortages"][0]["document"]["id"], json!(later));
    edit(&mut t, "3").unwrap();
    // Moving the issue later than the receipt of 15.03 is fine as well.
    let mut doc = t.ok("doc.get", json!({"id": early}));
    doc["date"] = json!("2026-03-16");
    t.save_doc(doc, true);
    // The range reposts without errors.
    let r = t.ok(
        "doc.repost",
        json!({"org": org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert_eq!(r["errors"], json!([]));
}

#[test]
fn a_backdated_payment_may_not_spend_money_a_later_payment_spent() {
    let mut t = stock_app(None);
    let org = t.org("ТОВ");
    // 01.03: +100.00; 10.03: −100.00
    post(
        &mut t,
        "test_pay",
        org,
        "2026-03-01",
        json!({"account": "00000000-0000-7000-8000-0000000000a1", "amount": "-100"}),
    )
    .unwrap();
    let later = post(
        &mut t,
        "test_pay",
        org,
        "2026-03-10",
        json!({"account": "00000000-0000-7000-8000-0000000000a1", "amount": "100"}),
    )
    .unwrap();
    // 05.03: 100.00 − 10.00 = 90.00 at its date, but 10.03: −10.00. The policy that allows
    // negative stock does not apply to money.
    t.set_policy(org, "2026-03-01", &{
        let mut p = AccountingPolicy::default();
        p.allow_negative_stock = true;
        p
    });
    let err = post(
        &mut t,
        "test_pay",
        org,
        "2026-03-05",
        json!({"account": "00000000-0000-7000-8000-0000000000a1", "amount": "10"}),
    )
    .unwrap_err();
    assert_eq!(err.code, 1003);
    assert_eq!(err.data["register"], "cash");
    assert_eq!(
        err.message,
        "Недостатньо залишку (Грошові кошти): Вид: Банківський рахунок; Рахунок / каса: 00000000-0000-7000-8000-0000000000a1; Валюта: UAH — Сума у валюті рахунку після документа «Оплата 000002 від 10.03.2026»: -10,00"
    );
    assert_eq!(err.data["shortages"][0]["document"]["id"], json!(later));
}

#[test]
fn removing_a_receipt_reports_only_shortages_it_causes() {
    let mut t = stock_app(None);
    let org = t.org("ТОВ");
    let wh = t.retail_warehouse("Склад");
    let sugar = t.goods("Цукор");
    let item = |qty: &str| json!({"warehouse": wh, "item": sugar, "qty": qty, "amount": "1"});
    // An issue has no amount (the type has no such field: суворе введення).
    let issue = |qty: &str| json!({"warehouse": wh, "item": sugar, "qty": qty});
    let allow = |t: &mut TestApp, on: bool| {
        t.set_policy(org, "2026-03-01", &{
            let mut p = AccountingPolicy::default();
            p.allow_negative_stock = on;
            p
        })
    };
    post(&mut t, "test_receipt", org, "2026-03-01", item("10")).unwrap();
    post(&mut t, "test_issue", org, "2026-03-20", issue("10")).unwrap();
    // A shortage left from the time the policy allowed it: −4 after the issue of 20.03.
    allow(&mut t, true);
    post(&mut t, "test_issue", org, "2026-03-10", issue("4")).unwrap();
    allow(&mut t, false);
    // A receipt after the shortage reduces it: −4 + 3 = −1.
    let late = post(&mut t, "test_receipt", org, "2026-03-25", item("3")).unwrap();
    // Removing it does not make any document short that was covered before: allowed.
    t.ok("doc.unpost", json!({"id": late}));
    // A receipt that covered part of the shortage cannot go: after the issue of 10 on 20.03 the
    // balance would fall from −2 to −4.
    let middle = post(&mut t, "test_receipt", org, "2026-03-15", item("2")).unwrap();
    let err = t.err("doc.unpost", json!({"id": middle}));
    assert_eq!(err.code, 1003);
    assert_eq!(err.data["shortages"][0]["balance"], "-4.000");
    // Reposting the range does not fail on the shortage nobody made deeper.
    let r = t.ok(
        "doc.repost",
        json!({"org": org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert_eq!(r["errors"], json!([]));
}

#[test]
fn negative_spans_list_every_interval_below_zero_within_the_period() {
    let mut t = stock_app(None);
    let org = t.org("ТОВ");
    let wh = t.retail_warehouse("Склад");
    let sugar = t.goods("Цукор");
    let salt = t.goods("Сіль");
    let of =
        |item: Id, qty: &str| json!({"warehouse": wh, "item": item, "qty": qty, "amount": "1"});
    // An issue has no amount (the type has no such field: суворе введення).
    let issue_of = |item: Id, qty: &str| json!({"warehouse": wh, "item": item, "qty": qty});
    t.set_policy(org, "2026-02-01", &{
        let mut p = AccountingPolicy::default();
        p.allow_negative_stock = true;
        p
    });
    // salt: −1 from 20.02 (before the period) to 05.03
    post(&mut t, "test_issue", org, "2026-02-20", issue_of(salt, "1")).unwrap();
    post(&mut t, "test_receipt", org, "2026-03-06", of(salt, "1")).unwrap();
    // sugar: −10 from 10.03, −12 from 12.03, back to 0 on 20.03; −1 again from 28.03
    let first = post(
        &mut t,
        "test_issue",
        org,
        "2026-03-10",
        issue_of(sugar, "10"),
    )
    .unwrap();
    post(
        &mut t,
        "test_issue",
        org,
        "2026-03-12",
        issue_of(sugar, "2"),
    )
    .unwrap();
    post(&mut t, "test_receipt", org, "2026-03-20", of(sugar, "12")).unwrap();
    let again = post(
        &mut t,
        "test_issue",
        org,
        "2026-03-28",
        issue_of(sugar, "1"),
    )
    .unwrap();
    // A dip and recovery on one day: 15.03 for item «Рис».
    let rice = t.goods("Рис");
    post(&mut t, "test_issue", org, "2026-03-15", issue_of(rice, "1")).unwrap();
    post(&mut t, "test_receipt", org, "2026-03-15", of(rice, "1")).unwrap();
    let spans =
        t.read(|ctx| ctx.negative_spans("stock", &org, date("2026-03-01"), date("2026-03-31")));
    let shown: Vec<(String, String, Option<String>, String, String)> = spans
        .iter()
        .map(|s| {
            (
                s.key.clone(),
                s.from.to_string(),
                s.until.map(|d| d.to_string()),
                match &s.min {
                    ResValue::Qty(q) => q.to_string(),
                    other => format!("{other:?}"),
                },
                s.min_date.to_string(),
            )
        })
        .collect();
    let mut expected = vec![
        (
            "Склад: Склад; Номенклатура: Сіль".to_string(),
            "2026-03-01".to_string(),
            Some("2026-03-05".to_string()),
            "-1.000".to_string(),
            "2026-03-01".to_string(),
        ),
        (
            "Склад: Склад; Номенклатура: Цукор".to_string(),
            "2026-03-10".to_string(),
            Some("2026-03-19".to_string()),
            "-12.000".to_string(),
            "2026-03-12".to_string(),
        ),
        (
            "Склад: Склад; Номенклатура: Цукор".to_string(),
            "2026-03-28".to_string(),
            None,
            "-1.000".to_string(),
            "2026-03-28".to_string(),
        ),
        (
            "Склад: Склад; Номенклатура: Рис".to_string(),
            "2026-03-15".to_string(),
            Some("2026-03-15".to_string()),
            "-1.000".to_string(),
            "2026-03-15".to_string(),
        ),
    ];
    let mut shown = shown;
    shown.sort();
    expected.sort();
    assert_eq!(shown, expected);
    let doc_of = |from: &str| {
        spans
            .iter()
            .find(|s| s.key.ends_with("Цукор") && s.from.to_string() == from)
            .and_then(|s| s.document.as_ref().map(|d| d.id))
    };
    assert_eq!(doc_of("2026-03-10"), Some(first));
    assert_eq!(doc_of("2026-03-28"), Some(again));
    // Negative before the period: no document.
    assert!(
        spans
            .iter()
            .find(|s| s.key.ends_with("Сіль"))
            .unwrap()
            .document
            .is_none()
    );
    // A register without the control has no spans.
    assert!(
        t.read(|ctx| ctx.negative_spans("shadow", &org, date("2026-03-01"), date("2026-03-31")))
            .is_empty()
    );
}

#[test]
fn removal_is_allowed_where_the_policy_allows_negative_stock() {
    let mut t = stock_app(None);
    let org = t.org("ТОВ");
    let wh = t.retail_warehouse("Склад");
    let sugar = t.goods("Цукор");
    let item = |qty: &str| json!({"warehouse": wh, "item": sugar, "qty": qty, "amount": "1"});
    // An issue has no amount (the type has no such field: суворе введення).
    let issue = |qty: &str| json!({"warehouse": wh, "item": sugar, "qty": qty});
    let receipt = post(&mut t, "test_receipt", org, "2026-03-01", item("10")).unwrap();
    post(&mut t, "test_issue", org, "2026-04-05", issue("6")).unwrap();
    // Negative stock is allowed from April: the April issue may lose its goods.
    t.set_policy(org, "2026-04-01", &{
        let mut p = AccountingPolicy::default();
        p.allow_negative_stock = true;
        p
    });
    t.ok("doc.unpost", json!({"id": receipt}));
    let bal = t.read(|ctx| {
        ctx.balance_total(
            "stock",
            &org,
            MomentBound::end_of_day(date("2026-04-30")),
            &DimFilter::new(),
        )
    });
    assert_eq!(bal.qty("qty").unwrap(), Qty::from_int(-6));
    // But not where it is forbidden: a March issue after a March receipt.
    let receipt = post(&mut t, "test_receipt", org, "2026-03-02", item("5")).unwrap();
    post(&mut t, "test_issue", org, "2026-03-03", issue("5")).unwrap();
    assert_eq!(t.err("doc.unpost", json!({"id": receipt})).code, 1003);
}

#[test]
fn a_rolled_back_savepoint_keeps_the_dirty_keys_collected_before_it() {
    let calls: Calls = Arc::new(Mutex::new(Vec::new()));
    let mut t = stock_app(Some(calls.clone()));
    let org = t.org("ТОВ");
    let wh = t.warehouse("Склад");
    let sugar = t.goods("Цукор");
    let shadow = |t: &TestApp| {
        t.read(|ctx| {
            ctx.balance_total(
                "shadow",
                &org,
                MomentBound::end_of_day(date("2026-12-31")),
                &DimFilter::new(),
            )
        })
        .qty("qty")
        .unwrap()
    };
    for (on, failing) in [("2026-03-01", "savepoint"), ("2026-03-02", "dry_run")] {
        t.write(|ctx| {
            let doc = ctx.save_document(Document::new("test_receipt", org, date(on)), false)?;
            // Primary movements written outside the savepoint: their key is dirty.
            let mut set = MovementSet::new();
            set.movement(
                RegMovement::receipt("stock")
                    .dim("warehouse", wh)
                    .dim("item", sugar)
                    .qty("qty", Qty::from_int(5)),
            );
            let rec =
                engine::testing::recorder(engine::typed::AnyDocRef(doc.id), org, doc.moment());
            engine::testing::raw(ctx).write_movements(&rec, "primary", set)?;
            // A nested operation runs the calculators and fails: its writes are undone, the derived
            // movements of the outer write must still be computed later.
            let failed: Result<()> = if failing == "savepoint" {
                ctx.savepoint(|c| {
                    engine::testing::raw(c).run_calculators()?;
                    Err(Error::business("збій"))
                })
            } else {
                ctx.probe(|c| engine::testing::raw(c).run_calculators())
            };
            assert!(failing == "dry_run" || failed.is_err());
            Ok(())
        });
    }
    // The harness ran the calculators at the end of each write: 5 + 5 derived units.
    assert_eq!(shadow(&t), Qty::from_int(10));
}

/// The names used by negative balance control are checked when the application is built: a typo in
/// a dimension or a resource stops the start, instead of giving a control that never runs (or a
/// balance read as zero).
#[test]
fn a_control_of_an_undeclared_name_refuses_the_build() {
    let err = TestApp::builder()
        .configure(|m| {
            m.register(
                RegisterDef::balance("test_tank", "Тестовий резервуар")
                    .dim("warehouse", "Склад", Some("warehouse"))
                    .resource("qty", "Кількість", ResourceKind::Qty)
                    .resource("rateBp", "Ставка", ResourceKind::Int)
                    .control_negative(&["warehous"], &["qtty", "rateBp"]),
            );
        })
        .try_build()
        .err()
        .map(|e| e.to_string())
        .unwrap_or_default();
    for problem in [
        "register `test_tank`: control_negative names unknown dimension `warehous`",
        "register `test_tank`: control_negative names unknown resource `qtty`",
        "register `test_tank`: control_negative of resource `rateBp`, an integer",
    ] {
        assert!(err.contains(problem), "{problem} — {err}");
    }
}
