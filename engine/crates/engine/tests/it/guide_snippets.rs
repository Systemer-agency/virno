//! Compile-and-run check of the short snippets in the engine guide that are not part
//! of the full example module (`guide_example.rs`). Every section below mirrors a section of the
//! guide; when the API changes, this file fails to compile and the guide must be updated too.

use engine::prelude::*;
use engine::testing::TestFields;
use engine::testing::{FnDocument, TestApp, amount, date};
use pretty_assertions::assert_eq;
use rust_decimal_macros::dec;

/// Values and JSON: kernel types, rounding helpers and the `Fields` accessors.
#[test]
fn values_and_fields() {
    // 5.00 × 41.2500 = 206.25
    let usd =
        kernel::FxRate::entered(kernel::Currency::USD, "41.25".parse::<Rate>().unwrap()).unwrap();
    assert_eq!(
        usd.convert(kernel::CurAmount::new(
            Amount::from_int(5),
            kernel::Currency::USD
        )),
        Ok(amount("206.25"))
    );
    assert_eq!("12,5".parse::<Amount>().unwrap(), amount("12.50"));
    // 100.00 × 0.18 = 18.00
    assert_eq!(Amount::from_int(100).mul_dec(dec!(0.18)), amount("18.00"));
    // Allocating 100.00 by 1:1:1 gives 33.33 ×3 = 99.99; the 0.01 remainder goes to the largest
    // weight (the first of equal weights).
    let parts = Amount::allocate(Amount::from_int(100), &[dec!(1), dec!(1), dec!(1)]).unwrap();
    assert_eq!(parts.iter().copied().sum::<Amount>(), Amount::from_int(100));
    // 120.00 incl. 20% VAT → VAT = 120 × 20/120 = 20.00; on net 100.00 → 20.00
    assert_eq!(
        kernel::vat_from_gross(amount("120.00"), dec!(0.20)),
        amount("20.00")
    );
    assert_eq!(
        kernel::vat_on_net(amount("100.00"), dec!(0.20)),
        amount("20.00")
    );
    // 2 of a 4-unit layer worth 10.00 → 5.00
    assert_eq!(
        Qty::from_int(2).share_of(Qty::from_int(4), amount("10.00")),
        amount("5.00")
    );
    // The VAT rates on a date come from the `vat_rates` norm list (`engine::vat::VatRates`).
    let rates = engine::testing::vat_rates_on(date("2026-03-01"));
    assert_eq!(rates.fraction("20"), Some(dec!(0.20)));
    assert_eq!(rates.fraction("exempt"), None);

    let cp = Id::new();
    let mut header: Row = json!({"counterparty": cp, "due": "2026-03-31"})
        .as_object()
        .unwrap()
        .clone();
    let mut row: Row = json!({"qty": "2", "price": "10,25", "vatIncluded": true})
        .as_object()
        .unwrap()
        .clone();
    let got: Id = header.req_id("counterparty", "Контрагент").unwrap();
    assert_eq!(got, cp);
    let qty = row.get_qty("qty").unwrap();
    let price = row.opt_price("price").unwrap();
    let due = header.get_date("due").unwrap();
    let flag = row.get_bool("vatIncluded").unwrap();
    // 10.2500 × 2.000 = 20.50
    row.put("amount", price.unwrap_or_default() * qty);
    assert_eq!(row["amount"], "20.50");
    assert_eq!(due, Some(date("2026-03-31")));
    assert!(flag);
    header.put("counterparty", "");
    assert_eq!(
        header
            .req_id("counterparty", "Контрагент")
            .unwrap_err()
            .code(),
        1001
    );
}

/// Catalogs: declarative types, lookups by code and programmatic creation.
#[test]
fn catalogs() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.catalog(
                CatalogTypeMeta::new("test_desk", "Каса", "Каси")
                    .org_scoped()
                    .fields(vec![
                        FieldMeta::reference("currency", "Валюта", "currency"),
                        FieldMeta::amount("limit", "Ліміт залишку"),
                    ]),
            );
        })
        .build();
    let org = t.org("ТОВ «Тест»");
    let uah = t.currency("UAH");
    let created = t.write(|ctx| {
        let vat = ctx.require_catalog_by_code("tax", "vat")?;
        let fees = ctx.require_catalog_by_code("expense_item", "bank_fees")?;
        assert_eq!(vat.data.get_str("account").unwrap(), "641");
        assert_eq!(fees.code, "bank_fees");
        ctx.create_catalog_item(
            "test_desk",
            "",
            "Основна каса",
            json!({"org": org, "currency": uah, "limit": "1000"}),
        )
    });
    assert_eq!(created.code, "00001");
    assert_eq!(created.org, Some(org));
    let saved = t.write(|ctx| {
        ctx.save_catalog_item(
            "test_desk",
            CatalogItemInput {
                id: Some(created.id),
                name: Some("Головна каса".into()),
                data: json!({"org": org, "currency": uah}).as_object().cloned(),
                ..Default::default()
            },
        )
    });
    assert_eq!(saved.code, "00001");
    t.read(|ctx| {
        assert_eq!(ctx.catalog_item(&created.id)?.name, "Головна каса");
        assert_eq!(
            ctx.catalog_item_of("test_desk", &created.id)?.org,
            Some(org)
        );
        assert_eq!(
            ctx.catalog_item_of("item", &created.id).unwrap_err().code(),
            1004
        );
        assert_eq!(ctx.catalog_items("test_desk", Some(&org))?.len(), 1);
        assert_eq!(ctx.repr(&created.id.to_string())?, "Головна каса");
        assert_eq!(ctx.names().get(&created.id.to_string()), "Головна каса");
        Ok(())
    });
}

/// Document lifecycle through `WriteCtx`, subconto fields and system documents.
#[test]
fn document_lifecycle_methods() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(
                FnDocument::new(
                    DocumentTypeMeta::new("test_fee", "Комісія", "Комісії", "test")
                        .number_prefix("КМ-")
                        .field(FieldMeta::amount("amount", "Сума").required())
                        .table(TableMeta::new(
                            "lines",
                            "Рядки",
                            vec![
                                FieldMeta::account("dr", "Дт"),
                                FieldMeta::subconto("drSub1", "Субконто Дт 1", "dr", 1),
                            ],
                        )),
                    |_ctx, doc| {
                        let mut set = MovementSet::new();
                        set.entry(GlEntry::new("92", "471", doc.header.get_amount("amount")?));
                        Ok(set)
                    },
                )
                .with_recalc(|_ctx, doc| {
                    let a = doc.header.get_amount("amount")?;
                    doc.totals.put("total", a);
                    Ok(())
                }),
            );
            m.document(FnDocument::new(
                DocumentTypeMeta::new("test_closing", "Закриття", "Закриття", "test").system(),
                |_ctx, _doc| Ok(MovementSet::new()),
            ));
        })
        .build();
    let org = t.org("ТОВ «Тест»");
    let meta = t.ok("meta.documentTypes", json!({}));
    let fee = meta
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["code"] == "test_fee")
        .unwrap()
        .clone();
    assert_eq!(
        fee["tables"][0]["fields"][1]["subcontoOf"],
        json!({"accountField": "dr", "index": 1})
    );
    let id = t.write(|ctx| {
        let mut doc = ctx.new_document("test_fee", &org, None)?;
        assert_eq!(doc.version, 0);
        doc.date = date("2026-03-10");
        doc.header.put("amount", amount("15.00"));
        let doc = ctx.recalc_document(doc)?;
        assert_eq!(doc.totals.get_amount("total")?, amount("15.00"));
        let doc = ctx.save_document(doc, false)?;
        assert_eq!(doc.number, "КМ-000001");
        let doc = ctx.post_document(&doc.id)?;
        assert!(doc.is_posted());
        let doc = ctx.unpost_document(&doc.id)?;
        let copy = ctx.copy_document(&doc.id)?;
        assert_ne!(copy.id, doc.id);
        ctx.post_document(&doc.id)?;
        let repost =
            engine::testing::raw(ctx).repost_range(&org, date("2026-03-01"), date("2026-03-31"))?;
        assert_eq!(repost.reposted, 1);
        let doc = ctx.mark_document_deleted(&doc.id, true)?;
        assert!(doc.deletion_mark && !doc.is_posted());
        Ok(doc.id)
    });
    assert!(t.entries(id).is_empty());
    // System documents: created by the module itself, protected from the generic RPC.
    let sys = t.write(|ctx| {
        let mut d = Document::new("test_closing", org, Period::new(2026, 3)?.last_day());
        d.seq = i64::MAX - 1000 + 70;
        ctx.save_document(d, true)
    });
    assert_eq!(t.err("doc.unpost", json!({"id": sys.id})).code, 1006);
}

/// MovementSet builders and virtual tables.
#[test]
fn movements_and_virtual_tables() {
    // The module that writes the information register declares it, and a document of that module
    // writes its records (`engine.info_written_by_owner`; a record of a register that no module
    // declares is rejected, D11).
    let mut t = TestApp::builder()
        .configure(|m| {
            m.register(
                engine::InfoRegisterDef::new(
                    "employee_hr",
                    "Кадрові дані працівника",
                    engine::Overlap::Exclusive,
                    engine::typed::DataClass::ClosingInput,
                )
                .org_scoped()
                .dim("employee", "Працівник", None)
                .value(FieldMeta::string("position", "Посада")),
            );
            m.document(FnDocument::new(
                DocumentTypeMeta::new("test_hr_order", "Кадровий наказ", "Кадрові накази", "test"),
                |_ctx, _doc| Ok(MovementSet::new()),
            ));
        })
        .build();
    let org = t.org("ТОВ «Тест»");
    let cp = t.counterparty("Покупець");
    let contract = t.contract(org, engine::typed::Ref::new(cp), "SALE");
    let wh = t.warehouse("Основний");
    let item = t.goods("Цукор");
    t.set_rate("USD", "2026-03-01", "41.25");
    let gross = amount("120.00");
    let vat = amount("20.00");
    let qty = Qty::from_int(2);
    let mut set = MovementSet::new();
    set.entry(
        GlEntry::new("361", "702", gross)
            .dr_subs([cp, contract])
            .cr_subs([item])
            .content("Реалізація"),
    );
    set.entry(
        GlEntry::new("281", "631", amount("80.00"))
            .dr_subs([item, wh])
            .cr_subs([cp, contract])
            .dr_qty(qty),
    );
    // 10.00 USD × 41.25 = 412.50 UAH
    set.entry(
        GlEntry::new("312", "311", amount("412.50")).dr_cur(kernel::CurAmount::new(
            amount("10.00"),
            kernel::Currency::USD,
        )),
    );
    set.movement(
        RegMovement::receipt("settlements")
            .dim("counterparty", cp)
            .dim("contract", contract)
            .dim("side", "CUSTOMER")
            .amount("amount", gross)
            .amount("curAmount", gross)
            .amount("vatAmount", vat),
    );
    set.movement(
        RegMovement::receipt("stock")
            .dim("warehouse", wh)
            .dim("item", item)
            .dim("batch", Id::new())
            .qty("qty", qty)
            .amount("amount", amount("80.00")),
    );
    set.cost(
        CostingRequest::new(
            engine::typed::Ref::new(wh),
            engine::typed::Ref::new(item),
            Qty::from_int(1),
            "902",
        )
        .dr_subs([item])
        .content("Собівартість"),
    );
    // A recorder is always an existing document (foreign key of the movement tables).
    let doc = t
        .write(|ctx| {
            ctx.save_document(
                Document::new("manual_operation", org, date("2026-03-10")),
                false,
            )
        })
        .id;
    let rec = engine::testing::recorder(
        engine::typed::AnyDocRef(doc),
        org,
        Moment::new(date("2026-03-10"), 1),
    );
    t.write(|ctx| engine::testing::raw(ctx).write_movements(&rec, "primary", set.clone()));
    // An information record of the register `employee_hr` of the module, by its order.
    let mut hr = MovementSet::new();
    hr.info(InfoWrite {
        register: "employee_hr".into(),
        org: Some(org),
        period: date("2026-03-10"),
        dims: vec![cp.to_string()],
        value: json!({"position": "Менеджер"}),
    });
    let order = t
        .write(|ctx| {
            ctx.save_document(
                Document::new("test_hr_order", org, date("2026-03-10")),
                false,
            )
        })
        .id;
    let order = engine::testing::recorder(
        engine::typed::AnyDocRef(order),
        org,
        Moment::new(date("2026-03-10"), 2),
    );
    t.write(|ctx| engine::testing::raw(ctx).write_movements(&order, "primary", hr));

    let at = MomentBound::end_of_day(date("2026-03-31"));
    t.read(|ctx| {
        let f = DimFilter::new()
            .eq("warehouse", wh)
            .is_in("item", [item])
            .eq_opt("batch", None::<Id>);
        assert!(f.conds().len() >= 2);
        let rows: Vec<RegRow> = ctx.balance(
            "stock",
            &org,
            at,
            &DimFilter::new().eq("warehouse", wh),
            &["item", "batch"],
        )?;
        assert_eq!(rows[0].qty("qty")?, qty);
        assert_eq!(rows[0].amount("amount")?, amount("80.00"));
        assert_eq!(rows[0].dim_id("item").unwrap(), Some(item));
        let total: RegRow = ctx.balance_total(
            "settlements",
            &org,
            at,
            &DimFilter::new().eq("counterparty", cp),
        )?;
        assert_eq!(total.amount("amount")?, gross);
        let turns = ctx.turnovers(
            "settlements",
            &org,
            date("2026-03-01"),
            date("2026-03-31"),
            &DimFilter::new(),
            &["contract"],
            Periodicity::Month,
        )?;
        assert_eq!(turns[0].receipt.amount("amount")?, gross);
        assert_eq!(turns[0].net_amount("amount")?, gross);
        let list = ctx.movements(
            &MovementQuery::new("stock", org)
                .after(MomentBound::start_of_day(date("2026-03-01")))
                .source("primary"),
        )?;
        assert_eq!(list.len(), 1);
        let info = ctx.slice_last(
            "employee_hr",
            Some(&org),
            date("2026-03-31"),
            &[&cp.to_string()],
        )?;
        assert_eq!(info.unwrap().value["position"], "Менеджер");
        let q = AccountQuery::new("36").by_subconto(1).sub(0, cp);
        let rows: Vec<AccBalanceRow> = ctx.account_balance(&org, &q, at)?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].net(), gross);
        let net: Amount = ctx.account_net(&org, &AccountQuery::new("631"), at)?;
        assert_eq!(net, amount("-80.00"));
        let turns = ctx.account_turnovers(&org, &q, date("2026-03-01"), date("2026-03-31"))?;
        assert_eq!(turns.len(), 1);
        let corr = ctx.corr_turnovers(&org, "311", date("2026-03-01"), date("2026-03-31"))?;
        assert_eq!(corr.len(), 1);
        let entries = ctx.gl_entries(&EntryQuery {
            org: Some(org),
            from: Some(date("2026-03-01")),
            to: Some(date("2026-03-31")),
            account: Some("361".into()),
            ..Default::default()
        })?;
        assert_eq!(entries.len(), 1);
        // Calculator API: stored costing requests.
        let reqs = ctx.costing_requests(
            &org,
            Some(&engine::document::Loc::one(wh)),
            Some(engine::typed::AnyItemRef(item)),
            Some(MomentBound::Before(Moment::start_of(date("2026-03-01")))),
        )?;
        assert_eq!(reqs.len(), 1);
        assert_eq!(ctx.recorder_costing_requests(&doc)?.len(), 1);
        Ok(())
    });
    // `.line(n)` replacement of one line's derived movements
    t.write(|ctx| {
        engine::testing::raw(ctx).delete_movements(&doc, Some("primary"), Some(2))?;
        engine::testing::raw(ctx).delete_gl_entries(&doc, Some("primary"), Some(3))?;
        let chart = ctx.chart()?;
        let e = GlEntry::new("312", "311", amount("41.25"))
            .dr_cur(kernel::CurAmount::new(
                amount("1.00"),
                kernel::Currency::USD,
            ))
            .line(3);
        engine::testing::raw(ctx).insert_gl_entry(&rec, "primary", &e, &chart)?;
        engine::testing::raw(ctx).run_calculators()
    });
    assert_eq!(t.net(org, "312", "2026-03-31"), amount("41.25"));
    // GL rules: non-leaf accounts are rejected with 1001
    let err = t
        .try_write(|ctx| {
            let mut s = MovementSet::new();
            s.entry(GlEntry::new("36", "702", gross));
            engine::testing::raw(ctx).write_movements(&rec, "primary", s)
        })
        .unwrap_err();
    assert_eq!(err.code(), 1001);
}

/// Closing orchestration helpers: replace_movements, dry_run, savepoint, period lock.
#[test]
fn closing_helpers() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Тест»");
    let doc = t
        .write(|ctx| {
            ctx.save_document(
                Document::new("manual_operation", org, date("2026-03-31")),
                false,
            )
        })
        .id;
    // The recorder of a closing step is a posted document (the closing document); a draft with rows
    // is refused at the commit (`engine.unposted_has_no_movements`).
    engine::testing::unguarded(|| {
        t.conn.execute(
            "UPDATE pri_core_documents SET status = 'POSTED' WHERE id = ?1",
            [doc.to_string()],
        )
    })
    .expect("posted");
    let rec = engine::testing::recorder(
        engine::typed::AnyDocRef(doc),
        org,
        Moment::end_of(date("2026-03-31")),
    );
    let step_set = |sum: &str| {
        let mut s = MovementSet::new();
        s.entry(GlEntry::new("92", "471", amount(sum)));
        s
    };
    t.write(|ctx| {
        engine::testing::raw(ctx).replace_movements(&rec, "close_step", step_set("10.00"))
    });
    t.write(|ctx| {
        engine::testing::raw(ctx).replace_movements(&rec, "close_step", step_set("7.00"))
    });
    assert_eq!(t.net(org, "92", "2026-03-31"), amount("7.00"));
    // dry_run rolls back everything written inside
    let previewed = t.write(|ctx| {
        ctx.probe(|c| {
            engine::testing::raw(c).replace_movements(&rec, "close_step", step_set("99.00"))?;
            c.account_net(
                &org,
                &AccountQuery::new("92"),
                MomentBound::end_of_day(date("2026-03-31")),
            )
        })
    });
    assert_eq!(previewed, amount("99.00"));
    assert_eq!(t.net(org, "92", "2026-03-31"), amount("7.00"));
    // Savepoint isolates a failing step.
    let failed = t.write(|ctx| {
        Ok(ctx
            .savepoint(|c| {
                engine::testing::raw(c).replace_movements(&rec, "close_step", step_set("1.00"))?;
                Err::<(), _>(Error::business("Крок не виконано"))
            })
            .is_err())
    });
    assert!(failed);
    assert_eq!(t.net(org, "92", "2026-03-31"), amount("7.00"));
    t.write(|ctx| {
        engine::testing::raw(ctx).set_period_lock(&org, Some(Period::new(2026, 3)?.last_day()))
    });
    t.read(|ctx| {
        assert_eq!(ctx.lock_date(&org)?, Some(date("2026-03-31")));
        assert_eq!(
            ctx.check_period_open(&org, date("2026-03-15"))
                .unwrap_err()
                .code(),
            1002
        );
        ctx.check_period_open(&org, date("2026-04-01"))
    });
    assert!(StepScope::YearEnd.applies_to(Period::new(2026, 12).unwrap()));
    assert!(!StepScope::QuarterEnd.applies_to(Period::new(2026, 2).unwrap()));
}

/// RPC with a closure handler, seeders, the chart, params/rates/policy/calendar.
#[test]
fn rpc_seeders_chart_params() {
    let mut t = TestApp::builder()
        .configure_core(|m| {
            m.rpc_typed(
                "test.echo",
                "Повертає параметр; {text}",
                engine::usecase::Access::Public,
                |_ctx, p: serde_json::Map<String, Value>| {
                    if p.get_str("text").unwrap().trim().is_empty() {
                        return Err(Error::field("text", "Текст не може бути порожнім"));
                    }
                    Ok(json!({"text": p.get_str("text").unwrap()}))
                },
            );
            m.rpc(
                "test.raw",
                "Сирий JSON",
                engine::usecase::Access::Public,
                |_ctx, params: Value| {
                    let p = engine::fields::as_object(params)?;
                    Ok(json!({"keys": p.len()}))
                },
            );
        })
        .configure(|m| {
            // A module declares its parameters before it seeds them (D11).
            const PARAMS: &[engine::norms::NormDef] = &[engine::norms::keys::def(
                "test_rate",
                "Тестова ставка",
                engine::norms::NormKind::Decimal,
                None,
            )];
            m.norms(PARAMS);
            // Its built-in versions: a data file of the module (`norm_data!`), here its text.
            m.norm_data(engine::norms::NormData {
                file: "test/norms/test.yaml",
                text: "test_rate:\n  - from: 2026-01-01\n    value: \"0.25\"\n    article: \"Тестова норма\"\n",
            });
            m.seed(engine::app::Seed::run("test.params", |ctx| {
                engine::testing::raw(ctx).upsert_account(&Account {
                    code: "3111".into(),
                    name: "Поточний рахунок у ПриватБанку".into(),
                    kind: AccountKind::Active,
                    parent_code: Some("311".into()),
                    quantitative: false,
                    currency: false,
                    off_balance: false,
                    subconto: vec!["bank_account".into(), "cash_flow_item".into()],
                })
            }));
        })
        .build();
    assert_eq!(
        t.ok("test.echo", json!({"text": "Так"})),
        json!({"text": "Так"})
    );
    assert_eq!(t.err("test.echo", json!({"text": " "})).code, 1001);
    assert_eq!(t.err("test.echo", json!([1])).code, -32602);
    assert_eq!(
        t.ok("test.raw", json!({"a": 1, "b": 2})),
        json!({"keys": 2})
    );
    let org = t.org("ТОВ «Тест»");
    t.set_rate("USD", "2026-03-01", "41.25");
    t.read(|ctx| {
        let chart = ctx.chart()?;
        assert!(!chart.is_leaf("311"));
        assert!(chart.is_leaf("3111"));
        assert_eq!(chart.top_level("3111"), "31");
        assert!(chart.subtree("36").iter().any(|a| a.code == "361"));
        assert!(chart.leaves("31").iter().any(|a| a.code == "3111"));
        assert_eq!(ctx.account("643")?.unwrap().kind, AccountKind::Active);
        assert_eq!(
            engine::testing::norm(ctx, "test_rate", date("2026-06-01"))?,
            dec!(0.25)
        );
        assert_eq!(
            engine::testing::norm(ctx, "min_wage", date("2026-06-01"))?,
            dec!(8647.00)
        );
        assert_eq!(ctx.rate("UAH", date("2026-03-02"))?, Rate::from_int(1));
        // 2.00 USD × 41.25 = 82.50
        assert_eq!(
            ctx.to_uah("USD", amount("2.00"), date("2026-03-02"))?,
            amount("82.50")
        );
        assert_eq!(
            ctx.rate("EUR", date("2026-03-02")).unwrap_err().code(),
            1006
        );
        let policy = ctx.policy(&org, date("2026-03-02"))?;
        assert_eq!(policy.inventory_method, InventoryMethod::Fifo);
        assert!(!policy.allow_negative_stock);
        Ok(())
    });
    // March 2026: 22 weekdays (31 days − 4 Saturdays − 5 Sundays); 8 March (Sunday) moves no
    // day off under martial law (ч. 6 ст. 6 Закону № 2136-IX)
    let cal = engine::calendar::NormCalendar::builtin();
    assert_eq!(cal.working_days(Period::new(2026, 3).unwrap()), 22);
    assert!(cal.is_working_day(date("2026-03-09")));
    assert_eq!(
        engine::calendar::calendar_days_between(date("2026-03-01"), date("2026-03-31")),
        31
    );
}

/// Error constructors and their JSON-RPC codes.
#[test]
fn error_codes() {
    assert_eq!(Error::validation("x").code(), 1001);
    assert_eq!(Error::field("goods[0].qty", "x").code(), 1001);
    assert!(Error::check(vec![]).is_ok());
    assert_eq!(
        Error::check(vec![FieldError::new("a", "x")])
            .unwrap_err()
            .code(),
        1001
    );
    assert_eq!(Error::not_found("document", Id::new(), "x").code(), 1004);
    assert_eq!(Error::conflict("x").code(), 1005);
    assert_eq!(Error::business("x").code(), 1006);
    assert_eq!(Error::internal("x").code(), -32603);
}

/// TestApp helpers used in the guide.
#[test]
fn test_app_helpers() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Тест»");
    t.opening(org, "2025-12-31", &[("311", "1000", "")]);
    let id = t.manual(org, "2026-03-10", &[("92", "311", "40.00")]);
    assert_eq!(
        t.entry_triples(id),
        vec![("92".into(), "311".into(), amount("40.00"))]
    );
    // 1000.00 − 40.00 = 960.00
    assert_eq!(t.net(org, "311", "2026-03-31"), amount("960.00"));
    let tb = t.trial_balance(org, "2026-01-01", "2026-03-31");
    assert_eq!(tb.total("closeDr"), tb.total("closeCr"));
    assert_eq!(t.err("doc.post", json!({"id": Id::new()})).code, 1004);
    assert!(t.changes.iter().any(|c| c.entity == "DOCUMENT"));
    t.set_lock(org, Some("2026-03-31"));
    assert_eq!(t.err("doc.unpost", json!({"id": id})).code, 1002);
    assert_eq!(t.doc(id).doc_type, "manual_operation");
}
