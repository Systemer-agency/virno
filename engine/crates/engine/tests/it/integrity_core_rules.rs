//! The core rules. A program defect that the public API cannot produce is written here through the
//! write API (a stub document, a harness write) or behind the engine's back
//! (`engine::testing::unguarded`), and the rule must stop the commit (1008 for `BUG`, 1002 / 1001
//! for `BUSINESS`) or be reported by `integrity.start`. The rules' legal operations are accounting
//! scenarios.

use engine::PeriodKey;
use engine::prelude::*;
use engine::testing::TestFields;
use engine::testing::{FnDocument, TestApp};
use pretty_assertions::assert_eq;

/// `test_rows` writes the entries and movements of its header `case`: a stub module document whose
/// posting is checked like a real one.
fn app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.document(
                FnDocument::new(
                    DocumentTypeMeta::new("test_rows", "Операція", "Операції", "test")
                        .moves(&["stock", "cash", "settlements"])
                        .field(FieldMeta::string("case", "Випадок"))
                        .field(FieldMeta::reference("item", "Номенклатура", "item"))
                        .field(FieldMeta::reference("warehouse", "Склад", "warehouse"))
                        .field(FieldMeta::reference(
                            "counterparty",
                            "Контрагент",
                            "counterparty",
                        ))
                        .field(FieldMeta::reference("contract", "Договір", "contract"))
                        .field(FieldMeta::reference("bank", "Рахунок", "bank_account")),
                    |_ctx, doc| {
                        let id = |f: &str| doc.header.get_id(f).ok().flatten();
                        let mut set = MovementSet::new();
                        match doc.header.get_str("case").unwrap().as_str() {
                            // 2 kg in the register, 1 kg in the entry, 100.00 in both
                            "stockQty" => {
                                let (wh, item) = (id("warehouse").unwrap(), id("item").unwrap());
                                set.movement(
                                    RegMovement::receipt("stock")
                                        .dim("warehouse", wh)
                                        .dim("item", item)
                                        .dim("batch", doc.id)
                                        .qty("qty", Qty::from_int(2))
                                        .amount("amount", Amount::from_int(100)),
                                );
                                set.entry(
                                    GlEntry::new("281", "719", Amount::from_int(100))
                                        .dr_subs([item.to_string(), wh.to_string()])
                                        .dr_qty(Qty::from_int(1)),
                                );
                            }
                            // 500.00 of money that does not say what it is: the register and the
                            // entry agree, and only the nature is missing. A module cannot do this,
                            // because the constructor takes the nature; the test's raw movement
                            // stands for a path that forgot it.
                            "cashWithoutNature" => {
                                let bank = id("bank").unwrap();
                                set.movement(
                                    RegMovement::receipt("cash")
                                        .dim("kind", "BANK")
                                        .dim("account", bank)
                                        .dim("currency", "UAH")
                                        .amount("amount", Amount::from_int(500))
                                        .amount("curAmount", Amount::from_int(500)),
                                );
                                set.entry(
                                    GlEntry::new("311", "719", Amount::from_int(500))
                                        .dr_subs([bank.to_string()]),
                                );
                            }
                            // 100 USD in the register, 90 USD in the entry, 4 100.00 in both
                            "cashCurrency" => {
                                let bank = id("bank").unwrap();
                                // The money with its nature: only the currency rule is broken.
                                set.regs.extend(
                                    engine::cash::CashMove::of(
                                        engine::cash::HolderKind::Bank,
                                        Some(engine::cash::HolderRef::new(bank)),
                                        kernel::Currency::USD,
                                        engine::cash::MoneyNature::OtherIncome,
                                    )
                                    .valued(
                                        kernel::Valued::new(
                                            kernel::CurAmount::new(
                                                Amount::from_int(100),
                                                kernel::Currency::USD,
                                            ),
                                            Amount::from_int(4100),
                                        )
                                        .unwrap(),
                                    )
                                    .unwrap()
                                    .movements(),
                                );
                                set.entry(
                                    GlEntry::new("312", "719", Amount::from_int(4100))
                                        .dr_subs([bank.to_string()])
                                        .dr_cur(kernel::CurAmount::new(
                                            Amount::from_int(90),
                                            kernel::Currency::USD,
                                        )),
                                );
                            }
                            // A debt of 100 USD in the register, 90 USD on 362, 4 100.00 in both.
                            "settlementsCurrency" => {
                                let (cp, c) =
                                    (id("counterparty").unwrap(), id("contract").unwrap());
                                set.movement(
                                    RegMovement::receipt("settlements")
                                        .dim("counterparty", cp)
                                        .dim("contract", c)
                                        .dim("side", "CUSTOMER")
                                        .amount("amount", Amount::from_int(4100))
                                        .amount("curAmount", Amount::from_int(100)),
                                );
                                set.entry(
                                    GlEntry::new("362", "719", Amount::from_int(4100))
                                        .dr_subs([cp.to_string(), c.to_string()])
                                        .dr_cur(kernel::CurAmount::new(
                                            Amount::from_int(90),
                                            kernel::Currency::USD,
                                        )),
                                );
                            }
                            // A side on a currency bank account (312) without its currency code;
                            // the register moves the account currency, 0 of it.
                            "currencyMissing" => {
                                let bank = id("bank").unwrap();
                                set.movement(
                                    RegMovement::receipt("cash")
                                        .dim("kind", "BANK")
                                        .dim("account", bank)
                                        .dim("currency", "USD")
                                        .amount("amount", Amount::from_int(4100))
                                        .amount("curAmount", Amount::ZERO),
                                );
                                set.entry(
                                    GlEntry::new("312", "719", Amount::from_int(4100))
                                        .dr_subs([bank.to_string()]),
                                );
                            }
                            // A module document that moves the auxiliary account 00 of the opening
                            // balances without being declared an opening.
                            "on00" => {
                                set.entry(GlEntry::new("00", "471", Amount::from_int(700)));
                            }
                            // An expense without a register.
                            _ => {
                                set.entry(GlEntry::new("92", "471", Amount::from_int(500)));
                            }
                        }
                        Ok(set)
                    },
                )
                .checked(),
            );
        })
        .build()
}

struct Fx {
    t: TestApp,
    org: Id,
}

fn fx() -> Fx {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    // The policy applies from the start, so `engine.policy_from_first_document` has nothing to
    // report.
    t.set_policy(org, "2026-01-01", &AccountingPolicy::default());
    Fx { t, org }
}

impl Fx {
    fn post(&mut self, date: &str, header: Value) -> Result<Value, engine::testing::RpcError> {
        let doc = self
            .t
            .doc_json("test_rows", self.org, date, header, json!({}));
        self.t.call("doc.save", json!({"doc": doc, "post": true}))
    }

    fn posted(&mut self, date: &str, header: Value) -> Id {
        let doc = self.post(date, header).expect("posted");
        Id::parse(doc["id"].as_str().unwrap()).unwrap()
    }

    fn violation_codes(&mut self) -> Vec<String> {
        let r = self.t.ok("integrity.start", json!({}));
        r["violations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["code"].as_str().unwrap().to_string())
            .collect()
    }

    fn recorder(&self, id: Id, date: &str) -> Recorder {
        engine::testing::recorder(
            engine::typed::AnyDocRef(id),
            self.org,
            Moment::new(engine::testing::date(date), 1),
        )
    }
}

fn codes(err: &engine::testing::RpcError) -> Vec<String> {
    err.data["violations"]
        .as_array()
        .map(|vs| {
            vs.iter()
                .map(|v| v["code"].as_str().unwrap().to_string())
                .collect()
        })
        .unwrap_or_default()
}

// --- the quantity and the currency of the mirrors -------------------------------------------

#[test]
fn a_quantity_of_the_register_other_than_of_the_entries_is_rolled_back() {
    let mut f = fx();
    let wh = f.t.warehouse("Основний склад");
    let item = f.t.goods("Цукор");
    let err = f
        .post(
            "2026-03-10",
            json!({"case": "stockQty", "warehouse": wh, "item": item}),
        )
        .unwrap_err();
    assert_eq!(err.code, 1008, "{}", err.message);
    // The amounts agree (100.00 = 100.00): only the quantity rule is broken.
    assert_eq!(codes(&err), vec!["engine.stock_qty_matches_ledger"]);
    let d = &err.data["violations"][0]["details"];
    // Register 2, entries 1, difference 2 − 1 = 1.
    assert_eq!(d["resource"], "qty");
    assert_eq!(d["registerAmount"], "2.000");
    assert_eq!(d["ledgerAmount"], "1.000");
    assert_eq!(d["difference"], "1.000");
    assert_eq!(d["key"]["item"], json!(item));
}

/// `engine.cash_has_nature`: money moved without a record of its nature is rolled back, because a
/// single tax payer's income book would not see it.
#[test]
fn money_without_its_nature_is_rolled_back() {
    let mut f = fx();
    let bank =
        f.t.bank_account(f.org, "Поточний рахунок", "UAH", json!({}));
    let err = f
        .post(
            "2026-03-10",
            json!({"case": "cashWithoutNature", "bank": bank}),
        )
        .unwrap_err();
    assert_eq!(err.code, 1008, "{}", err.message);
    assert_eq!(codes(&err), vec!["engine.cash_has_nature"]);
    let d = &err.data["violations"][0]["details"];
    assert_eq!(d["cash"], "500.00");
    assert_eq!(d["natures"], "0.00");
}

#[test]
fn a_currency_amount_of_the_cash_register_other_than_of_the_entries_is_rolled_back() {
    let mut f = fx();
    let bank =
        f.t.bank_account(f.org, "Рахунок у доларах", "USD", json!({}));
    let err = f
        .post("2026-03-10", json!({"case": "cashCurrency", "bank": bank}))
        .unwrap_err();
    assert_eq!(err.code, 1008, "{}", err.message);
    assert_eq!(codes(&err), vec!["engine.cash_currency_matches_ledger"]);
    let d = &err.data["violations"][0]["details"];
    // 100.00 USD in the register, 90.00 USD on 312: difference 10.00
    assert_eq!(d["key"]["currency"], "USD");
    assert_eq!(d["registerAmount"], "100.00");
    assert_eq!(d["ledgerAmount"], "90.00");
    assert_eq!(d["difference"], "10.00");
}

#[test]
fn a_currency_amount_of_the_settlements_other_than_on_362_is_rolled_back() {
    let mut f = fx();
    let cp = f.t.counterparty("Buyer Ltd.");
    let usd = f.t.currency("USD");
    let c = f.t.catalog(
        "contract",
        "Export contract",
        json!({"org": f.org, "counterparty": cp, "kind": "SALE", "currency": usd}),
    );
    let err = f
        .post(
            "2026-03-10",
            json!({"case": "settlementsCurrency", "counterparty": cp, "contract": c}),
        )
        .unwrap_err();
    assert_eq!(err.code, 1008, "{}", err.message);
    assert_eq!(
        codes(&err),
        vec!["engine.settlements_currency_matches_ledger"]
    );
    let d = &err.data["violations"][0]["details"];
    assert_eq!(d["registerAmount"], "100.00");
    assert_eq!(d["ledgerAmount"], "90.00");
}

// --- the life cycle and the organization of the rows ------------------------------------------

#[test]
fn an_entry_of_another_organization_on_a_document_is_rolled_back() {
    let mut f = fx();
    let other = f.t.org("ТОВ «Інша»");
    let doc = f.posted("2026-03-10", json!({"case": "plain"}));
    let base = f.recorder(doc, "2026-03-10");
    let rec = engine::testing::recorder(engine::typed::AnyDocRef(base.id()), other, base.moment());
    let err =
        f.t.try_write(|ctx| {
            let chart = ctx.chart()?;
            engine::testing::raw(ctx).insert_gl_entry(
                &rec,
                "primary",
                &GlEntry::new("92", "471", Amount::from_int(1)).line(9),
                &chart,
            )?;
            Ok(())
        })
        .unwrap_err();
    assert_eq!(err.code(), 1008, "{err}");
    let Error::Integrity { violations } = err else {
        panic!("not an integrity error");
    };
    assert_eq!(violations[0].code, "engine.entry_org_is_recorder_org");
    assert_eq!(violations[0].details["org"], json!(other));
}

#[test]
fn a_draft_with_entries_is_reported_by_the_full_check() {
    let mut f = fx();
    let doc = f.posted("2026-03-10", json!({"case": "plain"}));
    assert!(f.violation_codes().is_empty());
    engine::testing::unguarded(|| {
        f.t.conn.execute(
            "UPDATE pri_core_documents SET status = 'DRAFT' WHERE id = ?1",
            [doc.to_string()],
        )
    })
    .unwrap();
    assert_eq!(
        f.violation_codes(),
        vec!["engine.unposted_has_no_movements"]
    );
    let r = f.t.ok("integrity.start", json!({}));
    let v = &r["violations"][0];
    assert_eq!(v["document"], json!(doc));
    // Дт 92 Кт 471: one entry
    assert_eq!(v["details"]["entries"], 1);
}

/// A draft left with rows is a defect that the commit stops (1008), not a finding that a manual
/// check turns up later; the draft itself (unposted, without rows) commits.
#[test]
fn a_write_that_leaves_a_draft_with_rows_is_refused() {
    let mut f = fx();
    let doc = f.posted("2026-03-10", json!({"case": "plain"}));
    f.t.ok("doc.unpost", json!({"id": doc}));
    assert!(f.violation_codes().is_empty());
    let rec = f.recorder(doc, "2026-03-10");
    let err =
        f.t.try_write(|ctx| {
            let chart = ctx.chart()?;
            engine::testing::raw(ctx).insert_gl_entry(
                &rec,
                "primary",
                &GlEntry::new("92", "471", Amount::from_int(1)).line(9),
                &chart,
            )?;
            Ok(())
        })
        .unwrap_err();
    let Error::Integrity { violations } = err else {
        panic!("expected 1008, got {err:?}");
    };
    let codes: Vec<&str> = violations.iter().map(|v| v.code.as_str()).collect();
    assert_eq!(codes, vec!["engine.unposted_has_no_movements"]);
    assert!(f.violation_codes().is_empty());
}

// --- the subconto of the entries ----------------------------------------------------------------

#[test]
fn a_subconto_of_another_catalog_is_rolled_back() {
    let mut f = fx();
    let doc = f.posted("2026-03-10", json!({"case": "plain"}));
    let wh = f.t.warehouse("Основний склад");
    let rec = f.recorder(doc, "2026-03-10");
    // A warehouse where 685 keeps counterparties.
    let err =
        f.t.try_write(|ctx| {
            let chart = ctx.chart()?;
            engine::testing::raw(ctx).insert_gl_entry(
                &rec,
                "primary",
                &GlEntry::new("92", "685", Amount::from_int(1))
                    .cr_subs([wh.to_string()])
                    .line(9),
                &chart,
            )?;
            Ok(())
        })
        .unwrap_err();
    let Error::Integrity { violations } = err else {
        panic!("not an integrity error: {err}");
    };
    assert_eq!(violations[0].code, "engine.entry_subconto_type");
    assert_eq!(violations[0].details["kind"], "counterparty");
    assert_eq!(violations[0].details["found"], "warehouse");
}

#[test]
fn a_contract_of_another_organization_or_counterparty_is_rolled_back() {
    let mut f = fx();
    let other = f.t.org("ТОВ «Інша»");
    let bank = f.t.counterparty("АТ «Банк»");
    let landlord = f.t.counterparty("ТОВ «Орендодавець»");
    let theirs = f.t.contract(other, engine::typed::Ref::new(bank), "OTHER");
    let landlords =
        f.t.contract(f.org, engine::typed::Ref::new(landlord), "OTHER");
    let doc = f.posted("2026-03-10", json!({"case": "plain"}));
    let rec = f.recorder(doc, "2026-03-10");
    for (contract, rule) in [
        (theirs, "engine.entry_subconto_same_org"),
        (landlords, "engine.entry_subconto_same_org"),
    ] {
        let err =
            f.t.try_write(|ctx| {
                let chart = ctx.chart()?;
                // A bank loan under the contract.
                engine::testing::raw(ctx).insert_gl_entry(
                    &rec,
                    "primary",
                    &GlEntry::new("92", "601", Amount::from_int(1))
                        .cr_subs([bank.to_string(), contract.to_string()])
                        .line(9),
                    &chart,
                )?;
                Ok(())
            })
            .unwrap_err();
        let Error::Integrity { violations } = err else {
            panic!("not an integrity error: {err}");
        };
        assert!(violations.iter().all(|v| v.code == rule), "{violations:#?}");
        if contract == landlords {
            // The landlord's contract used on the bank's side.
            assert_eq!(
                violations[0].details["contractCounterparty"],
                json!(landlord.to_string())
            );
        } else {
            // The other organization's contract (with the bank as its counterparty).
            assert_eq!(violations[0].details["itemOrg"], json!(other));
        }
    }
}

// --- the books as a whole -------------------------------------------------------------------------

#[test]
fn a_one_sided_balance_entry_breaks_the_trial_balance() {
    let mut f = fx();
    let doc = f.posted("2026-03-10", json!({"case": "plain"}));
    assert!(f.violation_codes().is_empty());
    // Дт 92 500.00 without its credit, behind the engine
    engine::testing::unguarded(|| {
        f.t.conn.execute(
            "UPDATE led_core_gl_entries SET cr_account = NULL WHERE recorder_id = ?1",
            [doc.to_string()],
        )
    })
    .unwrap();
    let r = f.t.ok("integrity.start", json!({}));
    let v = r["violations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["code"] == "engine.trial_balance_balanced")
        .unwrap_or_else(|| panic!("{r:#}"))
        .clone();
    // debit 500.00, credit 0.00
    assert_eq!(v["details"]["debitTurnover"], "500.00");
    assert_eq!(v["details"]["creditTurnover"], "0.00");
}

#[test]
fn an_edited_operation_breaks_the_audit_chain() {
    let mut f = fx();
    f.posted("2026-03-10", json!({"case": "plain"}));
    assert!(f.violation_codes().is_empty());
    // Another program edits the file: without the trigger of the journal.
    engine::testing::unguarded(|| {
        f.t.conn.execute_batch(
            "DROP TRIGGER pri_core_audit_operations__trg_set_once; DROP TRIGGER pri_core_audit_operations__trg_fixed;
             UPDATE pri_core_audit_operations SET title = title || ' (змінено)' WHERE id = (SELECT MAX(id) FROM pri_core_audit_operations);",
        )
    })
    .unwrap();
    // The edited operation breaks the chain; the guards dropped for it are found too.
    assert_eq!(
        f.violation_codes(),
        vec![
            "engine.audit_chain_intact",
            "engine.schema_guards_match",
            "engine.schema_guards_match"
        ]
    );
}

#[test]
fn a_version_without_its_history_is_reported() {
    let mut f = fx();
    let doc = f.posted("2026-03-10", json!({"case": "plain"}));
    engine::testing::unguarded(|| {
        f.t.conn.execute(
            "UPDATE pri_core_documents SET version = version + 1 WHERE id = ?1",
            [doc.to_string()],
        )
    })
    .unwrap();
    let r = f.t.ok("integrity.start", json!({}));
    let v = r["violations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["code"] == "engine.document_history_consistent")
        .unwrap_or_else(|| panic!("{r:#}"))
        .clone();
    assert_eq!(v["document"], json!(doc));
}

// --- the period lock of the write API -------------------------------------------------------------

/// The period lock's line covers every column of the classes `closing_input` and `protected` in the
/// declaration of the books: a rewrite of a row in locked March that changes only its text
/// (`content`, protected) or only its function account (`origin_account`, closing_input) is
/// rejected (1002); writing the same row again is not.
#[test]
fn a_rewrite_of_a_locked_row_that_changes_only_its_text_or_function_account_is_refused() {
    let mut f = fx();
    let doc = f.posted("2026-03-10", json!({"case": "plain"}));
    f.t.set_lock(f.org, Some("2026-03-31"));
    let rec = f.recorder(doc, "2026-03-10");
    let rewrite = |f: &mut Fx, entry: GlEntry| {
        f.t.try_write(|ctx| {
            let chart = ctx.chart()?;
            engine::testing::raw(ctx).delete_gl_entries(&doc, None, None)?;
            engine::testing::raw(ctx).insert_gl_entry(&rec, "primary", &entry, &chart)?;
            Ok(())
        })
    };
    let same = GlEntry::new("92", "471", Amount::from_int(500)).line(1);
    rewrite(&mut f, same.clone()).expect("the same row again");
    for (what, entry) in [
        ("the text", same.clone().content("Інший текст проводки")),
        (
            "the function account",
            same.clone().origin("93", [None, None, None]),
        ),
    ] {
        let err = rewrite(&mut f, entry).unwrap_err();
        assert_eq!(err.code(), 1002, "{what}: {err}");
    }
}

#[test]
fn the_write_api_does_not_change_a_locked_period_outside_the_closing_run() {
    let mut f = fx();
    let doc = f.posted("2026-03-10", json!({"case": "plain"}));
    f.t.set_lock(f.org, Some("2026-03-31"));
    let rec = f.recorder(doc, "2026-03-10");
    // A new entry dated in the locked March: 1002 with the text of a closed period.
    let err =
        f.t.try_write(|ctx| {
            let chart = ctx.chart()?;
            engine::testing::raw(ctx).insert_gl_entry(
                &rec,
                "primary",
                &GlEntry::new("92", "471", Amount::from_int(1)).line(9),
                &chart,
            )?;
            Ok(())
        })
        .unwrap_err();
    assert_eq!(err.code(), 1002, "{err}");
    assert!(
        err.to_string()
            .starts_with("Період закрито: дата заборони змін 31.03.2026"),
        "{err}"
    );
    // Deleting the entries of the locked March: 1002 at the commit.
    let err =
        f.t.try_write(|ctx| {
            engine::testing::raw(ctx).delete_gl_entries(&doc, None, None)?;
            Ok(())
        })
        .unwrap_err();
    assert_eq!(err.code(), 1002, "{err}");
    // Writing the same rows again (recomputing the document) changes nothing, so it is allowed.
    f.t.try_write(|ctx| {
        let chart = ctx.chart()?;
        engine::testing::raw(ctx).delete_gl_entries(&doc, None, None)?;
        engine::testing::raw(ctx).insert_gl_entry(
            &rec,
            "primary",
            &GlEntry::new("92", "471", Amount::from_int(500)).line(1),
            &chart,
        )?;
        Ok(())
    })
    .expect("an unchanged rewrite");
    // The closing run of March may rewrite it (an explicit operation of the locked period).
    let org = f.org;
    f.t.try_write(|ctx| {
        engine::testing::with_period_key(
            ctx,
            PeriodKey::closing_run(org, engine::testing::date("2026-03-01")),
            |ctx| {
                assert_eq!(
                    ctx.lock_date(&org)?,
                    Some(engine::testing::date("2026-02-28"))
                );
                let chart = ctx.chart()?;
                engine::testing::raw(ctx).insert_gl_entry(
                    &rec,
                    "primary",
                    &GlEntry::new("92", "471", Amount::from_int(1)).line(9),
                    &chart,
                )?;
                Ok(())
            },
        )?;
        // The key is gone after the run.
        assert_eq!(
            ctx.lock_date(&org)?,
            Some(engine::testing::date("2026-03-31"))
        );
        Ok(())
    })
    .expect("the closing run");
    assert_eq!(f.t.net(f.org, "92", "2026-03-31"), Amount::from_int(501));
}

// --- the frozen attributes of the chart -----------------------------------------------------------

#[test]
fn an_account_with_entries_keeps_its_attributes() {
    let mut f = fx();
    f.posted("2026-03-10", json!({"case": "plain"}));
    let mut account = f.t.read(|ctx| ctx.account("92")).unwrap();
    // Appending a subconto kind keeps the meaning of the entries.
    account.subconto.push("division".into());
    f.t.try_write(|ctx| engine::testing::raw(ctx).upsert_account(&account))
        .expect("an appended subconto");
    account.quantitative = true;
    let err =
        f.t.try_write(|ctx| engine::testing::raw(ctx).upsert_account(&account))
            .unwrap_err();
    assert_eq!(err.code(), 1001, "{err}");
    assert!(
        err.to_string()
            .contains("Рахунок 92 «Адміністративні витрати» має проводки: не можна змінити кількісний облік (ні → так)"),
        "{err}"
    );
}

// --- the form of the entries, the chart, the documents -------------------------------

#[test]
fn a_currency_money_side_without_its_currency_is_rolled_back() {
    let mut f = fx();
    let bank =
        f.t.bank_account(f.org, "Рахунок у доларах", "USD", json!({}));
    let err = f
        .post(
            "2026-03-10",
            json!({"case": "currencyMissing", "bank": bank}),
        )
        .unwrap_err();
    assert_eq!(err.code, 1008, "{}", err.message);
    let violations = err.data["violations"].as_array().unwrap();
    let v = violations
        .iter()
        .find(|v| v["code"] == "engine.entry_currency_on_currency_account")
        .unwrap_or_else(|| panic!("{err:?}"));
    assert!(
        v["message"]
            .as_str()
            .unwrap()
            .contains("Дт 312 — валюту на валютному рахунку грошей не вказано"),
        "{err:?}"
    );
}

#[test]
fn a_leaf_with_entries_gets_no_sub_account() {
    let mut f = fx();
    f.posted("2026-03-10", json!({"case": "plain"}));
    let parent = f.t.read(|ctx| ctx.account("92")).unwrap();
    let mut sub = parent.clone();
    sub.code = "921".into();
    sub.name = "Адміністративні витрати офісу".into();
    sub.parent_code = Some("92".into());
    let err =
        f.t.try_write(|ctx| engine::testing::raw(ctx).upsert_account(&sub))
            .unwrap_err();
    assert_eq!(err.code(), 1001, "{err}");
    assert!(
        err.to_string()
            .contains("Рахунок 92 не має субрахунків і вже має проводки: субрахунок 921 до нього додати не можна"),
        "{err}"
    );
    // A leaf without entries gets a subaccount.
    let mut free = f.t.read(|ctx| ctx.account("93")).unwrap();
    free.code = "931".into();
    free.parent_code = Some("93".into());
    f.t.try_write(|ctx| engine::testing::raw(ctx).upsert_account(&free))
        .expect("a leaf without entries");
}

#[test]
fn a_posted_document_cannot_be_deleted() {
    let mut f = fx();
    let doc = f.posted("2026-03-10", json!({"case": "plain"}));
    // The trigger refuses it even past the write API of the platform.
    let err = engine::testing::unguarded(|| {
        f.t.conn.execute_batch(&format!(
            "PRAGMA foreign_keys = OFF; DELETE FROM pri_core_documents WHERE id = '{doc}';"
        ))
    })
    .unwrap_err();
    assert!(
        err.to_string()
            .contains("Проведений документ не можна видалити"),
        "{err}"
    );
    engine::testing::unguarded(|| f.t.conn.execute_batch("PRAGMA foreign_keys = ON;")).unwrap();
    // Another program drops the trigger and removes the document with its rows.
    engine::testing::unguarded(|| {
        f.t.conn.execute_batch(&format!(
            "PRAGMA foreign_keys = OFF; DROP TRIGGER pri_core_documents__trg_no_delete_when;
             DELETE FROM pri_core_documents WHERE id = '{doc}'; PRAGMA foreign_keys = ON;"
        ))
    })
    .unwrap();
    // The history left without its document, and the guard dropped from the schema.
    let codes = f.violation_codes();
    assert_eq!(
        codes
            .iter()
            .filter(|c| *c == "engine.no_physical_delete")
            .count(),
        1,
        "{codes:?}"
    );
    assert!(
        codes.iter().any(|c| c == "engine.schema_guards_match"),
        "{codes:?}"
    );
}

// --- rewriting only the changed rows --------------------

#[test]
fn a_repost_with_the_same_rows_rewrites_only_what_changed() {
    let mut f = fx();
    let doc = f.posted("2026-03-10", json!({"case": "plain"}));
    let moment = f.t.read(|r| r.recorder_entries(&doc))[0].moment;
    let rec = f.recorder(doc, "2026-03-10").at(moment);
    let set = |rows: &[(&str, i64)]| {
        let mut s = MovementSet::new();
        for (dr, amount) in rows {
            s.entry(GlEntry::new(dr, "471", Amount::from_int(*amount)));
        }
        s
    };
    let ids = |f: &mut Fx| -> Vec<(i64, i64, String)> {
        f.t.read(|r| r.recorder_entries(&doc))
            .into_iter()
            .map(|e| (e.line_no, e.id, e.entry.dr.into()))
            .collect()
    };
    let before = ids(&mut f);
    // The same row and a new one: only line 2 is written, and line 1 keeps its row.
    let r = f.t.write(|ctx| {
        engine::testing::raw(ctx).replace_changed(&rec, "primary", set(&[("92", 500), ("93", 200)]))
    });
    assert_eq!(r.entries, [2]);
    let after = ids(&mut f);
    assert_eq!(after[0], before[0], "line 1 is not rewritten");
    assert_eq!(after[1].2, "93");
    // The same result again rewrites nothing.
    let r = f.t.write(|ctx| {
        engine::testing::raw(ctx).replace_changed(&rec, "primary", set(&[("92", 500), ("93", 200)]))
    });
    assert!(r.is_empty(), "{r:?}");
    assert_eq!(ids(&mut f), after);
    // Line 2 is gone, line 1 changes its amount.
    let r = f.t.write(|ctx| {
        engine::testing::raw(ctx).replace_changed(&rec, "primary", set(&[("92", 600)]))
    });
    assert_eq!(r.entries, [1, 2]);
    let rows = f.t.read(|r| r.recorder_entries(&doc));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].entry.amount, Amount::from_int(600));
    assert!(f.violation_codes().is_empty());
}

#[test]
fn a_line_of_a_movement_is_one_of_its_register() {
    // Table rows keep their numbers in every register they move: line 1 of `stock` and line 1 of
    // `settlements` are two different lines, so the one that changes is rewritten and the other
    // stays (`movement_line_unchanged` compares within one register).
    let mut f = fx();
    let doc = f.posted("2026-03-10", json!({"case": "plain"}));
    let moment = f.t.read(|r| r.recorder_entries(&doc))[0].moment;
    let rec = f.recorder(doc, "2026-03-10").at(moment);
    let (wh, item) = (f.t.warehouse("Основний склад"), f.t.goods("Цукор"));
    let cp = f.t.counterparty("Покупець");
    let c = f.t.contract(f.org, engine::typed::Ref::new(cp), "SALE");
    let set = |debt: i64| {
        let mut s = MovementSet::new();
        s.movement(
            RegMovement::receipt("stock")
                .line(1)
                .dim("warehouse", wh)
                .dim("item", item)
                .dim("batch", doc)
                .qty("qty", Qty::from_int(1))
                .amount("amount", Amount::from_int(100)),
        );
        s.entry(
            GlEntry::new("281", "719", Amount::from_int(100))
                .dr_subs([item.to_string(), wh.to_string()])
                .dr_qty(Qty::from_int(1)),
        );
        s.movement(
            RegMovement::receipt("settlements")
                .line(1)
                .dim("counterparty", cp)
                .dim("contract", c)
                .dim("side", "CUSTOMER")
                .amount("amount", Amount::from_int(debt))
                .amount("curAmount", Amount::from_int(debt)),
        );
        s.entry(
            GlEntry::new("361", "719", Amount::from_int(debt))
                .dr_subs([cp.to_string(), c.to_string()]),
        );
        s
    };
    let moves = |f: &mut Fx| -> Vec<(String, i64, i64)> {
        let mut v: Vec<_> =
            f.t.read(|r| r.recorder_movements(&doc))
                .into_iter()
                .map(|m| (m.register, m.line_no, m.id))
                .collect();
        v.sort();
        v
    };
    f.t.write(|ctx| engine::testing::raw(ctx).replace_changed(&rec, "primary", set(100)));
    let before = moves(&mut f);
    assert_eq!(before.len(), 2, "{before:?}");
    // The debt changes, the stock does not.
    let r =
        f.t.write(|ctx| engine::testing::raw(ctx).replace_changed(&rec, "primary", set(150)));
    assert_eq!(r.movements, [1]);
    let after = moves(&mut f);
    assert_eq!(after.len(), 2, "the line 1 of stock stays: {after:?}");
    let stock = |v: &[(String, i64, i64)]| v.iter().find(|m| m.0 == "stock").cloned();
    assert_eq!(
        stock(&after),
        stock(&before),
        "the line 1 of stock is not rewritten"
    );
    let debt =
        f.t.read(|r| r.recorder_movements(&doc))
            .into_iter()
            .find(|m| m.register == "settlements")
            .expect("the settlements line");
    assert_eq!(debt.row.amount("amount").unwrap(), Amount::from_int(150));
}

// --- an opening of currency settlements has the currency amount ------------------------------

#[test]
fn an_opening_of_currency_settlements_without_the_currency_amount_is_a_defect() {
    // `engine.opening_settlements_currency_amount` (`Cm·Bug`): «Введення залишків» and the wizard
    // reject a row of a currency contract without its currency amount (accounting scenarios), so a
    // stub opening writes the defect: a debt of 41 000,00 грн under a USD contract with 0 USD, as
    // earlier versions wrote a row without the currency amount on 681 / 371.
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(
                FnDocument::new(
                    DocumentTypeMeta::new("test_opening", "Залишки", "Залишки", "test")
                        .moves(&["settlements"])
                        .field(FieldMeta::reference(
                            "counterparty",
                            "Контрагент",
                            "counterparty",
                        ))
                        .field(FieldMeta::reference("contract", "Договір", "contract"))
                        .field(FieldMeta::amount("cur", "Сума у валюті")),
                    |_ctx, doc| {
                        let id = |f: &str| doc.header.get_id(f).ok().flatten().unwrap();
                        let (cp, c) = (id("counterparty"), id("contract"));
                        let cur = doc.header.get_amount("cur").unwrap_or(Amount::ZERO);
                        let mut set = MovementSet::new();
                        set.movement(
                            RegMovement::receipt("settlements")
                                .dim("counterparty", cp)
                                .dim("contract", c)
                                .dim("side", "CUSTOMER")
                                .amount("amount", Amount::from_int(41000))
                                .amount("curAmount", cur),
                        );
                        // The contract is in USD, so 361 keeps the amount in the currency (a
                        // domestic buyer under a currency contract); the defect under test is the
                        // register's (0 USD, or the hryvnias as USD).
                        set.entry(
                            GlEntry::new("361", "00", Amount::from_int(41000))
                                .dr_subs([cp.to_string(), c.to_string()])
                                .dr_cur(kernel::CurAmount::new(cur, kernel::Currency::USD)),
                        );
                        Ok(set)
                    },
                )
                .checked(),
            )
            .legal_path("engine.opening_account_only_opening_docs");
        })
        .build();
    let org = t.org("ТОВ «Тест»");
    t.set_policy(org, "2026-01-01", &AccountingPolicy::default());
    let cp = t.counterparty("Buyer Ltd.");
    let usd = t.currency("USD");
    let c = t.catalog(
        "contract",
        "Export contract",
        json!({"org": org, "counterparty": cp, "kind": "SALE", "currency": usd}),
    );
    let doc = t.doc_json(
        "test_opening",
        org,
        "2025-12-31",
        json!({"counterparty": cp, "contract": c}),
        json!({}),
    );
    let err = t
        .call("doc.save", json!({"doc": doc, "post": true}))
        .unwrap_err();
    assert_eq!(err.code, 1008, "{}", err.message);
    assert!(
        codes(&err).contains(&"engine.opening_settlements_currency_amount".to_string()),
        "{:?}",
        codes(&err)
    );
    let v = err.data["violations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["code"] == "engine.opening_settlements_currency_amount")
        .unwrap();
    assert_eq!(v["details"]["currency"], "USD");
    assert_eq!(v["details"]["amount"], "41000.00");
    // The other signature of the defect: the hryvnias taken as the currency amount (41 000,00 USD
    // at the rate 41,00), as earlier versions wrote a «Розрахунки» row without a currency amount.
    t.set_rate("USD", "2025-12-31", "41.00");
    let doc = t.doc_json(
        "test_opening",
        org,
        "2025-12-31",
        json!({"counterparty": cp, "contract": c, "cur": "41000"}),
        json!({}),
    );
    let err = t
        .call("doc.save", json!({"doc": doc, "post": true}))
        .unwrap_err();
    assert!(
        codes(&err).contains(&"engine.opening_settlements_currency_amount".to_string()),
        "{:?}",
        codes(&err)
    );
    // 1 000,00 USD × 41,00 = 41 000,00 is legal
    let doc = t.doc_json(
        "test_opening",
        org,
        "2025-12-31",
        json!({"counterparty": cp, "contract": c, "cur": "1000"}),
        json!({}),
    );
    t.call("doc.save", json!({"doc": doc, "post": true}))
        .expect("an opening with its amount in the currency is posted");
}

// --- the account 00 only by the openings (`engine.opening_account_only_opening_docs`) ---------

#[test]
fn a_module_document_that_moves_00_is_refused() {
    // `Cm·Bus`: a document of a module that is not declared an opening
    // (`app.legal_path`) and moves 00 is not posted; the legal openings are accounting scenarios
    // (scenario `engine-core/invariants/opening-account-only-opening-docs`, scenario
    // `retail/opening-and-price-setting`, scenario
    // `assets/unregistered-balance-then-asset-opening`)
    let mut f = fx();
    let err = f.post("2026-03-10", json!({"case": "on00"})).unwrap_err();
    assert_eq!(err.code, 1001, "{}", err.message);
    assert!(
        err.message.contains("допоміжний рахунок 00"),
        "{}",
        err.message
    );
}

// --- an exchange of currency books its result only (`engine.currency_exchange_net`) ---

/// A stub of «Продаж валюти» (`Cap::CurrencyExchange`) that posts the gross form (the proceeds on
/// 711 and the book value on 942, through the transit account 333) is a program defect (НП(С)БО 15
/// п. 6.8, НП(С)БО 16 п. 9.6): the commit is rolled back with 1008. The module's own document posts
/// the difference (`mod-cash`).
#[test]
fn a_currency_exchange_with_both_income_and_expense_is_rolled_back() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(
                FnDocument::new(
                    DocumentTypeMeta::new(
                        "test_exchange",
                        "Продаж валюти",
                        "Продажі валюти",
                        "test",
                    )
                    .writes_entries()
                    .capability(engine::caps::Cap::CurrencyExchange),
                    |_ctx, _doc| {
                        let mut set = MovementSet::new();
                        // The proceeds 41 600,00 to 711 and the book value 41 600,00 to 942.
                        set.entry(GlEntry::new("333", "711", Amount::from_int(41600)));
                        set.entry(GlEntry::new("942", "333", Amount::from_int(41600)));
                        Ok(set)
                    },
                )
                .checked(),
            );
        })
        .build();
    let org = t.org("ТОВ «Тест»");
    t.set_policy(org, "2026-01-01", &AccountingPolicy::default());
    let doc = t.doc_json("test_exchange", org, "2026-03-10", json!({}), json!({}));
    let err = t
        .call("doc.save", json!({"doc": doc, "post": true}))
        .unwrap_err();
    assert_eq!(err.code, 1008, "{}", err.message);
    assert_eq!(codes(&err), vec!["engine.currency_exchange_net"]);
    let v = &err.data["violations"][0];
    assert!(
        v["message"].as_str().unwrap().contains(
            "Обмін валюти проведено не різницею: і дохід 41 600,00 грн, і витрати 41 600,00 грн"
        ),
        "{v:#}"
    );
    assert_eq!(v["details"]["on711"], "41600.00", "{v:#}");
    assert_eq!(v["details"]["on942"], "41600.00", "{v:#}");
}

/// `engine.fx_difference_by_calculator`: a posting that books a currency item's exchange difference
/// itself, such as a nonresident fee paid from 685 with Дт 945 Кт 685 in hryvnias only, is rolled
/// back (the calculator `fx_settlement` books the difference); the same payment without it posts.
#[test]
fn an_exchange_difference_in_a_posting_is_rolled_back() {
    let usd = kernel::Currency::USD;
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(
                FnDocument::new(
                    DocumentTypeMeta::new(
                        "test_fee_payment",
                        "Оплата винагороди",
                        "Оплати",
                        "test",
                    )
                    .writes_entries()
                    .field(FieldMeta::string("case", "Випадок"))
                    .field(FieldMeta::reference(
                        "counterparty",
                        "Контрагент",
                        "counterparty",
                    )),
                    move |_ctx, doc| {
                        let mut set = MovementSet::new();
                        let Some(cp) = doc.header.get_id("counterparty")? else {
                            return Ok(set);
                        };
                        // 100 USD of a fee owed at 4 100,00 paid at 41,50: 4 150,00
                        set.entry(
                            GlEntry::new("685", "92", Amount::from_int(4150))
                                .dr_subs([cp])
                                .dr_cur(kernel::CurAmount::new(Amount::from_int(100), usd)),
                        );
                        if doc.header.get_str("case").unwrap() == "withDifference" {
                            set.entry(
                                GlEntry::new("945", "685", Amount::from_int(50))
                                    .cr_subs([cp])
                                    .cr_cur(kernel::CurAmount::zero(usd))
                                    .content("Курсова різниця при погашенні заборгованості в USD"),
                            );
                        }
                        Ok(set)
                    },
                )
                .checked(),
            );
        })
        .build();
    let org = t.org("ТОВ «Тест»");
    t.set_policy(org, "2026-01-01", &AccountingPolicy::default());
    let cp = t.counterparty("Nonresident Fees Ltd.");
    let doc = t.doc_json(
        "test_fee_payment",
        org,
        "2026-03-10",
        json!({"case": "withDifference", "counterparty": cp}),
        json!({}),
    );
    let err = t
        .call("doc.save", json!({"doc": doc, "post": true}))
        .unwrap_err();
    assert_eq!(err.code, 1008, "{}", err.message);
    assert_eq!(codes(&err), vec!["engine.fx_difference_by_calculator"]);
    let v = &err.data["violations"][0];
    assert!(
        v["message"]
            .as_str()
            .unwrap()
            .contains("Курсову різницю Дт 945 Кт 685 50,00 грн записало джерело «primary»"),
        "{v:#}"
    );
    assert_eq!(v["details"]["item"], "685", "{v:#}");
    // The same payment without the difference posts: the rule sees no exchange difference.
    let doc = t.doc_json(
        "test_fee_payment",
        org,
        "2026-03-10",
        json!({"case": "plain", "counterparty": cp}),
        json!({}),
    );
    t.ok("doc.save", json!({"doc": doc, "post": true}));
}
