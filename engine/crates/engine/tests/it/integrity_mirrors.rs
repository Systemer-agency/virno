//! The declarative ledger mirror: a register's declaration yields its rules, the register side of
//! the entries the accountant types, and the month-end rule; `build` checks the declarations. A
//! program defect that the public API cannot produce (an entry without its movement, a movement
//! dated differently from its entry, an entry without its required subconto) is written here by a
//! stub document or behind the engine's back (`engine::testing::unguarded`). The legal operations
//! are accounting scenarios.

use engine::invariants::mirror::From;
use engine::prelude::*;
use engine::testing::TestFields;
use engine::testing::{FnDocument, TestApp};
use engine::{Allow, Basis, EntryPolicy, Measure, Mirror, RuleDecl};
use pretty_assertions::assert_eq;

/// The rule for the test mirror's register (a third-party module: `test`).
const TEST_RULE: RuleDecl = RuleDecl {
    code: "test.claims_match_ledger",
    label: "Претензії відповідають рахунку 374",
    norm: "Закон № 996-XIV ст. 9 ч. 3 абз. 2",
    meta: |m| {
        m.norm(Basis::verified(
            "Закон № 996-XIV",
            "ст. 9 ч. 3 абз. 2",
            2026,
            4,
            1,
        ))
    },
};

/// A register of claims per counterparty, mirrored on 374 «Розрахунки за претензіями»: the SDK
/// path of a module (`m.register(..).mirror(Mirror::on(...))`).
fn claims() -> Mirror {
    Mirror::on("test_claims", &["374"])
        .dim("counterparty", From::Subconto("counterparty"))
        .res("amount", Measure::Amount, TEST_RULE)
        .entry_policy(EntryPolicy {
            opening: Allow::Any,
            manual: Allow::DebitOnly,
            money_doc: Allow::None,
            suggest: &["test_rows"],
            hint: "",
        })
}

/// `test_rows` writes the entries and movements of its header `case`: a stub module document whose
/// posting is checked like a real one.
fn app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.register(
                RegisterDef::balance("test_claims", "Претензії")
                    .dim("counterparty", "Контрагент", Some("counterparty"))
                    .resource("amount", "Сума", ResourceKind::Amount),
            )
            .mirror(claims());
            m.document(
                FnDocument::new(
                    DocumentTypeMeta::new("test_rows", "Операція", "Операції", "test")
                        .moves(&["accountable", "stock"])
                        .field(FieldMeta::string("case", "Випадок"))
                        .field(FieldMeta::reference("employee", "Працівник", "employee"))
                        .field(FieldMeta::reference("item", "Номенклатура", "item"))
                        .field(FieldMeta::reference("warehouse", "Склад", "warehouse")),
                    |ctx, doc| {
                        let id = |f: &str| doc.header.get_id(f).ok().flatten();
                        // 471 carries its part as a required analytic: the vacation pay, with the
                        // expense item «Заробітна плата» on subconto 2.
                        let pay_part = || -> Result<[String; 2]> {
                            let item = engine::kinds::ExpenseItem::SALARY
                                .find(ctx)?
                                .expect("the predefined «Заробітна плата»");
                            Ok([String::new(), item.to_string()])
                        };
                        let mut set = MovementSet::new();
                        match doc.header.get_str("case").unwrap().as_str() {
                            // Money issued under a report without the movement of `accountable`.
                            "accountable" => {
                                let e = id("employee").unwrap();
                                set.entry(
                                    GlEntry::new("372", "471", Amount::from_int(500))
                                        .dr_subs([e.to_string()])
                                        .cr_subs(pay_part()?),
                                );
                            }
                            // The same with its movement.
                            "accountableMoved" => {
                                let e = id("employee").unwrap();
                                set.entry(
                                    GlEntry::new("372", "471", Amount::from_int(500))
                                        .dr_subs([e.to_string()])
                                        .cr_subs(pay_part()?),
                                );
                                set.movement(engine::accountable::movement(
                                    1,
                                    e,
                                    Amount::from_int(500),
                                ));
                            }
                            // A debt of other debtors without the counterparty (І291 рах. 37).
                            "noCounterparty" => {
                                set.entry(GlEntry::new("377", "685", Amount::from_int(300)));
                            }
                            // A stock receipt: 2 kg, 100.00; `stockApril` dates the movement
                            // 02.04.2026 regardless of the document date.
                            "stock" | "stockApril" => {
                                let (wh, item) = (id("warehouse").unwrap(), id("item").unwrap());
                                let mut m = RegMovement::receipt("stock")
                                    .dim("warehouse", wh)
                                    .dim("item", item)
                                    .dim("batch", doc.id)
                                    .qty("qty", Qty::from_int(2))
                                    .amount("amount", Amount::from_int(100));
                                if doc.header.get_str("case").unwrap() == "stockApril" {
                                    let april = Date::from_ymd_opt(2026, 4, 2).unwrap();
                                    m = m.at(Moment::new(april, 1));
                                }
                                set.movement(m);
                                set.entry(
                                    GlEntry::new("281", "719", Amount::from_int(100))
                                        .dr_subs([item.to_string(), wh.to_string()])
                                        .dr_qty(Qty::from_int(2)),
                                );
                            }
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

    /// Posts «Ручна операція» as the accountant types it (no test filling of the subconto).
    fn manual(&mut self, date: &str, rows: Value) -> Result<Value, engine::testing::RpcError> {
        let mut doc = self.t.doc_json(
            "manual_operation",
            self.org,
            date,
            json!({}),
            json!({ "entries": rows }),
        );
        doc["comment"] = json!("Бухгалтерська довідка");
        self.t.call("doc.save", json!({"doc": doc, "post": true}))
    }

    fn check(&mut self) -> Value {
        self.t.ok("integrity.start", json!({}))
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

fn rule_codes(list: &Value) -> Vec<String> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|v| {
            v["code"]
                .as_str()
                .or(v["rule"].as_str())
                .unwrap()
                .to_string()
        })
        .collect()
}

// --- the mirror of 372 ------------------------------------------------------------------------

#[test]
fn an_entry_on_372_without_its_accountable_movement_is_rolled_back() {
    let mut f = fx();
    let e = f.t.employee(f.org, "Коваль Андрій Степанович", json!({}));
    let err = f
        .post("2026-03-10", json!({"case": "accountable", "employee": e}))
        .unwrap_err();
    assert_eq!(err.code, 1008, "{}", err.message);
    assert_eq!(codes(&err), vec!["engine.accountable_matches_ledger"]);
    let d = &err.data["violations"][0]["details"];
    // Register 0, Дт 372 500.00: difference 0 − 500 = −500.
    assert_eq!(d["registerAmount"], "0.00");
    assert_eq!(d["ledgerAmount"], "500.00");
    assert_eq!(d["key"]["employee"], json!(e));
    // With the movement the document is posted.
    f.post(
        "2026-03-10",
        json!({"case": "accountableMoved", "employee": e}),
    )
    .expect("posted");
}

// --- the SDK path: a mirror of a module ---------------------------------------------------------

#[test]
fn a_module_mirror_gives_the_side_of_a_manual_entry() {
    let mut f = fx();
    let cp = f.t.counterparty("ТОВ «Постачальник»");
    // A claim against the supplier: Дт 374 Кт 631; the module's register follows the debit.
    let op = f
        .manual(
            "2026-03-10",
            json!([{"dr": "374", "drSub1": cp, "cr": "92", "amount": 1200}]),
        )
        .expect("posted");
    let id = op["id"].as_str().unwrap().to_string();
    let moves = f.t.ok("doc.movements.get", json!({"id": id}));
    let regs = moves["registers"].as_array().cloned().unwrap_or_default();
    let claim = regs
        .iter()
        .find(|m| m["register"] == "test_claims")
        .expect("the movement of the module register");
    let row = &claim["rows"][0];
    assert_eq!(row["sign"], 1);
    assert_eq!(row["counterparty"], json!(cp));
    assert_eq!(row["amount"], "1200.00");
    // The required subconto of the key: 1001 for the field.
    let err = f
        .manual(
            "2026-03-11",
            json!([{"dr": "374", "cr": "92", "amount": 100}]),
        )
        .unwrap_err();
    assert_eq!(err.code, 1001, "{}", err.message);
    assert!(
        err.message.contains("вкажіть контрагента"),
        "{}",
        err.message
    );
    // The policy: no credit in a manual operation, the text names the module and the document.
    let err = f
        .manual(
            "2026-03-12",
            json!([{"dr": "92", "cr": "374", "crSub1": cp, "amount": 100}]),
        )
        .unwrap_err();
    assert_eq!(err.code, 1001, "{}", err.message);
    assert!(
        err.message.contains("веде модуль") && err.message.contains("«Операція»"),
        "{}",
        err.message
    );
    // The declaration's rule is in the catalogue, with its module.
    let rules = f.t.ok("meta.invariants", json!({}));
    let rule = rules
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["code"] == "test.claims_match_ledger")
        .expect("the derived rule");
    assert_eq!(rule["owner"], "test");
    assert_eq!(rule["area"], "mirror");
    assert_eq!(rule["registers"], json!(["test_claims"]));
    // The manual operation declares the register it may move.
    let all = f.t.ok("meta.documentTypes", json!({}));
    let meta = all
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["code"] == "manual_operation")
        .expect("manual_operation");
    let related: Vec<&str> = meta["related"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["code"].as_str())
        .collect();
    assert!(related.contains(&"test_claims"), "{related:?}");
    assert!(related.contains(&"accountable"), "{related:?}");
}

// --- the mirrors at the end of every month ----------------------------------------------------

#[test]
fn a_register_that_differs_from_its_accounts_at_the_month_end_is_found() {
    let mut f = fx();
    let wh = f.t.warehouse("Основний склад");
    let item = f.t.goods("Цукор");
    f.post(
        "2026-03-10",
        json!({"case": "stock", "warehouse": wh, "item": item}),
    )
    .expect("posted");
    assert!(rule_codes(&f.check()["violations"]).is_empty());
    // A program that dates the movement in April: the document agrees with its entries (the commit
    // passes), but the end of March does not. It is written through the write API, so the monthly
    // totals that the month-end rule reads (`drv_core_reg_totals`) hold the movement in April.
    let other = f.t.goods("Борошно");
    f.post(
        "2026-03-12",
        json!({"case": "stockApril", "warehouse": wh, "item": other}),
    )
    .expect("posted");
    let r = f.check();
    let found: Vec<&Value> = r["violations"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["code"] == "engine.register_matches_ledger_month_end")
        .collect();
    // 31.03, «Борошно»: the register 0,00 (amount) and 0 (quantity), 281: 100,00 and 2
    assert_eq!(found.len(), 2, "{r:#}");
    let d = &found[0]["details"];
    assert_eq!(d["date"], "2026-03-31");
    assert_eq!(d["register"], "stock");
    assert_eq!(d["registerAmount"], "0.00");
    assert_eq!(d["ledgerAmount"], "100.00");
    assert!(
        found[0]["message"]
            .as_str()
            .unwrap()
            .starts_with("На кінець 31.03.2026"),
        "{}",
        found[0]["message"]
    );
}

/// The «Звірка регістрів з рахунками» report (`integrity.reconciliation.get`): the register against
/// its accounts, by key, at a date, with the difference that a defect leaves.
#[test]
fn the_reconciliation_shows_the_register_against_its_accounts_by_key() {
    let mut f = fx();
    let wh = f.t.warehouse("Основний склад");
    let item = f.t.goods("Цукор");
    let doc = f
        .post(
            "2026-03-10",
            json!({"case": "stock", "warehouse": wh, "item": item}),
        )
        .expect("posted");
    let org = f.org;
    let rows_of = |r: &Value| -> Vec<Value> {
        r["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["register"] == "stock")
            .cloned()
            .collect()
    };
    // 31.03: the register and 281 agree (100,00 and 2)
    let r = f.t.ok(
        "integrity.reconciliation.get",
        json!({"org": org, "date": "2026-03-31"}),
    );
    assert_eq!(r["ok"], true, "{r:#}");
    let stock = rows_of(&r);
    assert_eq!(stock.len(), 2, "{r:#}");
    assert_eq!(stock[0]["resource"], "amount");
    assert_eq!(stock[0]["registerValue"], "100.00");
    assert_eq!(stock[0]["ledgerValue"], "100.00");
    assert_eq!(stock[0]["difference"], "0.00");
    assert!(
        stock[0]["accounts"]
            .as_array()
            .unwrap()
            .contains(&json!("281")),
        "{r:#}"
    );
    assert!(stock[0]["key"].as_str().unwrap().contains("Цукор"), "{r:#}");
    assert_eq!(stock[1]["resource"], "qty");
    // only the differences: none
    let r = f.t.ok(
        "integrity.reconciliation.get",
        json!({"org": org, "date": "2026-03-31", "differencesOnly": true}),
    );
    assert!(r["rows"].as_array().unwrap().is_empty(), "{r:#}");
    // The movement dated in April behind the engine's back: on 31.03 the register is short.
    let id = doc["id"].as_str().unwrap().to_string();
    engine::testing::unguarded(|| {
        f.t.conn.execute(
            "UPDATE led_core_reg_movements SET date = '2026-04-02' WHERE recorder_id = ?1",
            [id.as_str()],
        )
    })
    .unwrap();
    let r = f.t.ok(
        "integrity.reconciliation.get",
        json!({"org": org, "date": "2026-03-31", "differencesOnly": true}),
    );
    assert_eq!(r["ok"], false, "{r:#}");
    let stock = rows_of(&r);
    assert_eq!(stock.len(), 2, "{r:#}");
    assert_eq!(
        (
            &stock[0]["registerValue"],
            &stock[0]["ledgerValue"],
            &stock[0]["difference"]
        ),
        (&json!("0.00"), &json!("100.00"), &json!("-100.00")),
        "{r:#}"
    );
    // The report shows the same: register → resource → key.
    let rep = f.t.ok(
        "report.run",
        json!({"code": "register_reconciliation", "params": {"org": org, "to": "2026-03-31", "differencesOnly": true}}),
    );
    assert_eq!(rep["totals"]["differences"], 2, "{rep:#}");
    // On 30.04 they agree again.
    let r = f.t.ok(
        "integrity.reconciliation.get",
        json!({"org": org, "date": "2026-04-30", "differencesOnly": true}),
    );
    assert!(rows_of(&r).is_empty(), "{r:#}");
    // The input is validated, with all field errors together (1001).
    let err =
        f.t.call("integrity.reconciliation.get", json!({"date": "31.03"}))
            .unwrap_err();
    assert_eq!(err.code, 1001, "{}", err.message);
}

// --- the required analytics ---------------------------------------------------------------------

#[test]
fn an_entry_without_its_required_subconto_is_found() {
    // A program that writes Дт 377 Кт 685 without the counterparty (Інструкція № 291 рах. 37, 68):
    // a defect of the program, 1008, one violation per side.
    let mut f = fx();
    let err = f
        .post("2026-03-10", json!({"case": "noCounterparty"}))
        .unwrap_err();
    assert_eq!(err.code, 1008, "{}", err.message);
    let sides: Vec<(String, String)> = err.data["violations"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["code"] == "engine.entry_required_subconto")
        .map(|v| {
            (
                v["details"]["account"].as_str().unwrap().to_string(),
                v["details"]["kind"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        sides,
        [
            ("377".to_string(), "counterparty".to_string()),
            ("685".to_string(), "counterparty".to_string())
        ]
    );
}

#[test]
fn a_manual_entry_without_its_required_subconto_is_an_error_of_the_field() {
    let mut f = fx();
    let err = f
        .manual(
            "2026-03-10",
            json!([{"dr": "377", "cr": "685", "amount": 300}]),
        )
        .unwrap_err();
    // The accountant's side: 1001 on the fields before anything is written.
    assert_eq!(err.code, 1001, "{}", err.message);
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["field"].as_str())
        .collect();
    // 377 and 685 require the counterparty (І291 рах. 37, 68); the contract is not required here.
    assert_eq!(fields, ["entries[0].drSub1", "entries[0].crSub1"]);
}

// --- the checks of the declarations at `build` ------------------------------------------------

fn build_err(f: &dyn Fn(&mut ModuleBuilder<'_>)) -> String {
    TestApp::builder().configure(f).build_error()
}

fn claims_register<'a>(m: &'a mut ModuleBuilder<'_>) -> engine::app::RegDecl<'a> {
    m.register(
        RegisterDef::balance("test_claims", "Претензії")
            .dim("counterparty", "Контрагент", Some("counterparty"))
            .dim("contract", "Договір", Some("contract"))
            .resource("amount", "Сума", ResourceKind::Amount),
    )
}

#[test]
fn the_declarations_are_checked_by_build() {
    // A module takes over 361 from the core settlements without `refines`.
    let err = build_err(&|b| {
        claims_register(b).mirror(
            Mirror::on("test_claims", &["361"])
                .dim("counterparty", From::Subconto("counterparty"))
                .res("amount", Measure::Amount, TEST_RULE),
        );
    });
    assert!(err.contains("kept by the mirror of `settlements`"), "{err}");
    // Not every leaf account carries the key: 374 has no contract.
    let err = build_err(&|b| {
        claims_register(b).mirror(
            Mirror::on("test_claims", &["374"])
                .dim("counterparty", From::Subconto("counterparty"))
                .dim("contract", From::Subconto("contract"))
                .res("amount", Measure::Amount, TEST_RULE),
        );
    });
    assert!(
        err.contains("account 374 has no subconto `contract` of the key"),
        "{err}"
    );
    // A suggested document that is not registered.
    let err = build_err(&|b| {
        claims_register(b).mirror(claims().entry_policy(EntryPolicy {
            suggest: &["no_such_document"],
            ..EntryPolicy::ANY
        }));
    });
    assert!(
        err.contains("suggested document `no_such_document` is not registered"),
        "{err}"
    );
    // An overlap that refines the core mirror is allowed.
    let err = TestApp::builder()
        .configure(|b| {
            claims_register(b).mirror(
                Mirror::on("test_claims", &["3611"])
                    .dim("counterparty", From::Subconto("counterparty"))
                    .dim("contract", From::Subconto("contract"))
                    .res("amount", Measure::Amount, TEST_RULE)
                    .refines(&["settlements"]),
            );
        })
        .try_build()
        .err()
        .map(|e| e.to_string())
        .unwrap_or_default();
    // 3611 is not in the standard chart: the only problem is that one
    assert!(
        err.contains("account 3611 is not in the standard chart") && !err.contains("kept by"),
        "{err}"
    );
}

#[test]
fn a_mirror_of_one_source_shares_its_accounts_and_has_no_typed_side() {
    // Template Т1.1: only the entries of the source are compared, so the mirror may share 361 with
    // the core settlements (the source partitions the entries).
    let t = TestApp::builder()
        .configure(|m| {
            claims_register(m).mirror(
                Mirror::on("test_claims", &["361"])
                    .sign(-1)
                    .source("test_claims")
                    .res("amount", Measure::Amount, TEST_RULE),
            );
        })
        .build();
    let m = t
        .app
        .mirrors()
        .iter()
        .find(|m| m.register == "test_claims")
        .expect("declared");
    assert!(!m.has_typed_side());
    assert_eq!(m.rules()[0].base.part, Some("test_claims"));
    // A typed side on 361 is still the core settlements.
    let accounts = t.read(engine::register_side::RegisterAccounts::of_chart);
    assert_eq!(
        accounts.mirror("361").map(|ms| ms.register()),
        Some("settlements")
    );
}

#[test]
fn a_guarded_account_is_checked_by_build() {
    // A guarded account kept by another mirror would make its typed side ambiguous.
    let err = build_err(&|b| {
        claims_register(b).mirror(claims().guards(&["361"]));
    });
    assert!(
        err.contains("guarded account 361 is kept by the mirror of `settlements`"),
        "{err}"
    );
    // A mirror of one source has no typed side to guard.
    let err = build_err(&|b| {
        claims_register(b).mirror(claims().source("test_claims").guards(&["375"]));
    });
    assert!(err.contains("guards no account"), "{err}");
}

#[test]
fn the_core_mirrors_keep_their_rules_and_order() {
    let t = TestApp::new();
    let registers: Vec<&str> = t.app.mirrors().iter().map(|m| m.register).collect();
    assert_eq!(registers, ["settlements", "cash", "stock", "accountable"]);
    // Every compared resource has its rule in the catalogue.
    let rules: Vec<String> = t
        .app
        .mirrors()
        .iter()
        .flat_map(|m| m.rules())
        .map(|r| r.base.code.to_string())
        .collect();
    assert_eq!(
        rules,
        [
            "engine.settlements_match_ledger",
            "engine.settlements_currency_matches_ledger",
            "engine.cash_matches_ledger",
            "engine.cash_currency_matches_ledger",
            "engine.stock_matches_ledger",
            "engine.stock_qty_matches_ledger",
            "engine.accountable_matches_ledger",
        ]
    );
    for code in &rules {
        assert!(t.app.rule_registry().position(code).is_some(), "{code}");
    }
}

// --- two declarations of one register, each with its own key filter ---------------------------

/// The rule of the second declaration of `test_claims` (on 375).
const TEST_RULE_375: RuleDecl = RuleDecl {
    code: "test.damages_match_ledger",
    label: "Відшкодування збитків відповідають рахунку 375",
    norm: "Закон № 996-XIV ст. 9 ч. 3 абз. 2",
    meta: TEST_RULE.meta,
};

/// Whether the name of the counterparty in a key value starts with `prefix`.
fn named(ctx: &ReadCtx<'_>, value: Option<&str>, prefix: &str) -> Result<bool> {
    let Some(id) = value.and_then(|v| Id::parse(v).ok()) else {
        return Ok(false);
    };
    Ok(ctx
        .catalog_item_opt(&id)?
        .is_some_and(|c| c.name.starts_with(prefix)))
}

fn claims_of_a(ctx: &ReadCtx<'_>, value: Option<&str>) -> Result<bool> {
    named(ctx, value, "А")
}

fn damages_of_b(ctx: &ReadCtx<'_>, value: Option<&str>) -> Result<bool> {
    named(ctx, value, "Б")
}

/// `test_claims` is declared twice, as `finance.debt` is (the borrower and the lender): claims of
/// the counterparties «А…» on 374, damages of the counterparties «Б…» on 375. The groups do not
/// tell the movements apart; only the declarations' filters do.
fn two_filters_app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            claims_register(m)
                .mirror(
                    Mirror::on("test_claims", &["374"])
                        .dim("counterparty", From::Subconto("counterparty"))
                        .res("amount", Measure::Amount, TEST_RULE)
                        .filter("counterparty", claims_of_a),
                )
                .mirror(
                    Mirror::on("test_claims", &["375"])
                        .dim("counterparty", From::Subconto("counterparty"))
                        .res("amount", Measure::Amount, TEST_RULE_375)
                        .filter("counterparty", damages_of_b),
                );
            m.document(FnDocument::new(
                DocumentTypeMeta::new("test_claims_doc", "Претензії", "Претензії", "test")
                    .moves(&["test_claims"])
                    .field(FieldMeta::reference("a", "Контрагент А", "counterparty"))
                    .field(FieldMeta::reference("b", "Контрагент Б", "counterparty")),
                |_ctx, doc| {
                    let mut set = MovementSet::new();
                    for (field, account, amount) in [("a", "374", 100), ("b", "375", 200)] {
                        let cp = doc.header.get_id(field)?.expect("counterparty");
                        set.entry(
                            GlEntry::new(account, "719", Amount::from_int(amount))
                                .dr_subs([cp.to_string()]),
                        );
                        set.movement(
                            RegMovement::receipt("test_claims")
                                .dim("counterparty", cp)
                                .amount("amount", Amount::from_int(amount)),
                        );
                    }
                    Ok(set)
                },
            ));
        })
        .build()
}

#[test]
fn two_declarations_of_one_register_keep_their_own_filters() {
    // A filter's memo must be per filter, not per register: otherwise a value that one declaration
    // accepts is accepted by the other, and the movements of the claims of «А» are compared with
    // 375 (at posting and at month end).
    let mut t = two_filters_app();
    let org = t.org("ТОВ «Тест»");
    t.set_policy(org, "2026-01-01", &AccountingPolicy::default());
    let a = t.counterparty("АТ «Альфа»");
    let b = t.counterparty("Бета ТОВ");
    let doc = t.doc_json(
        "test_claims_doc",
        org,
        "2026-03-10",
        json!({"a": a, "b": b}),
        json!({}),
    );
    t.call("doc.save", json!({"doc": doc, "post": true}))
        .expect("posted: each declaration compares only its own keys");
    let r = t.ok("integrity.start", json!({}));
    let none = Vec::new();
    let found: Vec<&Value> = r["violations"]
        .as_array()
        .unwrap_or(&none)
        .iter()
        .chain(r["findings"].as_array().unwrap_or(&none))
        .filter(|v| {
            let code = v["code"].as_str().or(v["rule"].as_str()).unwrap_or("");
            code.starts_with("test.") || code == "engine.register_matches_ledger_month_end"
        })
        .collect();
    assert!(found.is_empty(), "{found:#?}");
}
