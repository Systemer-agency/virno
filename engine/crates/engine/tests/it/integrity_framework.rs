//! The framework of the v2 rules of the books, with test-only rules. A stub document and a rule
//! with a movable limit can produce what the public API cannot through real documents (every
//! document of the application keeps its registers equal to its entries).
//!
//! * a `Warn` rule records a finding without blocking; reposting refreshes it, unposting clears it;
//! * a `Commit` rule blocks a new violation (1008), a `Business` rule with 1001;
//! * differential: an old violation does not block a write that does not make it worse;
//! * a module's business rule blocks only when its own document was written;
//! * `legal_effective`, the rule set of a closed period, the index, `meta.invariants`,
//!   `check_rules` for a closing step, and the checks of the declarations.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use engine::invariants::{DateRange, FindingFilter, Gate, Outcome, RuleScope};
use engine::prelude::*;
use engine::testing::{FnDocument, TestApp, date};
use engine::{Area, Basis, CheckCtx, Finding, Invariant, InvariantKind, RecorderData, RuleMeta};
use pretty_assertions::assert_eq;

/// A rule: a document entry larger than the limit. The key is the debit account, the magnitude is
/// the excess.
struct BigEntries {
    code: &'static str,
    limit: Arc<Mutex<Amount>>,
    outcome: Outcome,
    gate: Gate,
    effective: DateRange,
    since: &'static str,
    registers: &'static [&'static str],
    accounts: &'static [&'static str],
    runs: Arc<AtomicUsize>,
}

impl BigEntries {
    fn new(code: &'static str, limit: &Arc<Mutex<Amount>>) -> Self {
        BigEntries {
            code,
            limit: limit.clone(),
            outcome: Outcome::Bug,
            gate: Gate::Commit,
            effective: DateRange::OPEN,
            since: "0.6.0",
            registers: &[],
            accounts: &[],
            runs: Arc::new(AtomicUsize::new(0)),
        }
    }
}

impl Invariant for BigEntries {
    fn code(&self) -> &str {
        self.code
    }
    fn label(&self) -> &str {
        "Тестове правило: проводка не більша за межу"
    }
    fn norm(&self) -> &str {
        "Тестова норма, п. 1"
    }
    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("Тестова норма", "п. 1"))
            .area("test")
            .outcome(self.outcome)
            .gate(self.gate)
            .effective(self.effective)
            .since(self.since)
            .registers(self.registers)
            .accounts(self.accounts)
    }
    fn check_document(
        &self,
        _ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        self.runs.fetch_add(1, Ordering::SeqCst);
        let limit = *self.limit.lock().unwrap();
        for e in &doc.entries {
            if e.entry.amount > limit {
                let excess = e.entry.amount - limit;
                out.push(
                    Finding::new(format!(
                        "Проводка Дт {} на {} більша за межу {}",
                        e.entry.dr, e.entry.amount, limit
                    ))
                    .key(json!({"account": e.entry.dr}))
                    .magnitude(excess.decimal())
                    .field("amount")
                    .details(json!({"amount": e.entry.amount, "limit": limit})),
                );
            }
        }
        Ok(())
    }
}

/// A test module with its own code (it owns its rules and document types).
struct Plugin {
    code: &'static str,
    register: Box<dyn Fn(&mut ModuleBuilder<'_>)>,
}

impl Module for Plugin {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new(self.code, self.code)
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        (self.register)(m)
    }
}

/// `<code>`: one entry Дт 949 Кт 719 for the header amount (a stub checked by the rules), a
/// document type of `module`.
fn note(code: &str, module: &str) -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new(code, "Довідка", "Довідки", module)
            .writes_entries()
            .field(FieldMeta::amount("amount", "Сума")),
        |_ctx, doc| {
            let amount = doc.header.get_amount("amount")?;
            let mut set = MovementSet::new();
            set.entry(GlEntry::new("949", "719", amount));
            Ok(set)
        },
    )
    .checked()
}

fn limit(v: i64) -> Arc<Mutex<Amount>> {
    Arc::new(Mutex::new(Amount::from_int(v)))
}

fn set_limit(l: &Arc<Mutex<Amount>>, v: i64) {
    *l.lock().unwrap() = Amount::from_int(v);
}

/// Posts a `note` of `amount` on `day` (`2026-03-dd`); the result of `doc.save`.
fn post(t: &mut TestApp, ty: &str, org: Id, day: &str, amount: i64) -> Result<Value> {
    let doc = t.doc_json(
        ty,
        org,
        day,
        json!({"amount": amount.to_string()}),
        json!({}),
    );
    t.call("doc.save", json!({"doc": doc, "post": true}))
        .map_err(|e| Error::internal(format!("{} {}: {}", e.code, e.message, e.data)))
}

/// An organization with its accounting policy from the start of the year, so the core rule
/// `engine.policy_from_first_document` has nothing to report and a test's checks see only what the
/// test creates.
fn org_with_policy(t: &mut TestApp) -> Id {
    let org = t.org("ТОВ «Тест»");
    t.set_policy(org, "2026-01-01", &AccountingPolicy::default());
    org
}

fn id_of(v: &Value) -> Id {
    Id::parse(v["id"].as_str().unwrap()).unwrap()
}

/// Saves a stored document again with another amount (reposting it).
fn repost(
    t: &mut TestApp,
    id: Id,
    amount: i64,
) -> std::result::Result<Value, engine::testing::RpcError> {
    let mut doc = t.ok("doc.get", json!({"id": id}));
    doc["header"]["amount"] = json!(amount.to_string());
    t.call("doc.save", json!({"doc": doc, "post": true}))
}

fn findings(t: &TestApp, recorder: Id) -> Vec<engine::invariants::StoredFinding> {
    t.read(|ctx| {
        ctx.integrity_findings(&FindingFilter {
            recorder: Some(recorder),
            ..Default::default()
        })
    })
}

#[test]
fn a_settlement_entry_without_its_register_movement_is_rolled_back() {
    // A stub sale that books the customer's debt on 361 but forgets the «Розрахунки з
    // контрагентами» movement: the core rule blocks it before the commit.
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(
                FnDocument::new(
                    DocumentTypeMeta::new("test_sale", "Продаж", "Продажі", "test")
                        .writes_entries()
                        .field(FieldMeta::reference(
                            "counterparty",
                            "Контрагент",
                            "counterparty",
                        ))
                        .field(FieldMeta::reference("contract", "Договір", "contract")),
                    |_ctx, doc| {
                        let cp = doc.header.req_id("counterparty", "Контрагент")?;
                        let contract = doc.header.req_id("contract", "Договір")?;
                        let mut set = MovementSet::new();
                        set.entry(
                            GlEntry::new("361", "702", Amount::from_int(1200))
                                .dr_subs([cp.to_string(), contract.to_string()]),
                        );
                        Ok(set)
                    },
                )
                .checked(),
            );
        })
        .build();
    let org = org_with_policy(&mut t);
    let cp = t.counterparty("ТОВ «Покупець»");
    let contract = t.contract(org, engine::typed::Ref::new(cp), "SALE");
    let doc = t.doc_json(
        "test_sale",
        org,
        "2026-03-10",
        json!({"counterparty": cp, "contract": contract}),
        json!({}),
    );
    let err = t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.code, 1008, "{}", err.message);
    let v = &err.data["violations"][0];
    assert_eq!(v["code"], "engine.settlements_match_ledger");
    // Register 0.00, ledger 1 200.00.
    assert_eq!(v["details"]["registerAmount"], "0.00");
    assert_eq!(v["details"]["ledgerAmount"], "1200.00");
    assert_eq!(v["details"]["key"]["counterparty"], json!(cp));
}

#[test]
fn a_warn_rule_records_a_finding_without_blocking_and_reposting_refreshes_it() {
    let lim = limit(1000);
    let rule_lim = lim.clone();
    let mut t = TestApp::builder()
        .configure(move |m| {
            m.document(note("test_note", "test"));
            let mut rule = BigEntries::new("test.big_entries_warn", &rule_lim);
            rule.outcome = Outcome::Warn;
            m.rule(rule);
        })
        .build();
    let org = org_with_policy(&mut t);
    // 1 500,00 > 1 000,00: a warning, the document is posted
    let doc = post(&mut t, "test_note", org, "2026-03-10", 1500).unwrap();
    let id = id_of(&doc);
    assert_eq!(doc["status"], "POSTED");
    let rows = findings(&t, id);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].rule, "test.big_entries_warn");
    assert_eq!(rows[0].outcome, Outcome::Warn);
    assert_eq!(rows[0].period, "2026-03");
    assert_eq!(rows[0].key, r#"{"account":"949"}"#);
    let first_seen = rows[0].first_seen.clone();
    // The full check lists it as a finding, not as a violation.
    let r = t.ok("integrity.start", json!({}));
    assert_eq!(r["ok"], true);
    assert_eq!(r["violations"], json!([]));
    assert_eq!(r["findings"][0]["rule"], "test.big_entries_warn");
    assert_eq!(r["findings"][0]["outcome"], "WARN");
    assert_eq!(r["findings"][0]["document"], json!(id));
    assert_eq!(r["findings"][0]["recorded"], true);
    assert_eq!(r["findings"][0]["firstSeen"], json!(first_seen));
    // Reposting with 1 200,00 keeps the finding (same key), refreshed.
    repost(&mut t, id, 1200).unwrap();
    let rows = findings(&t, id);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].message.contains("1200"), "{}", rows[0].message);
    assert_eq!(rows[0].first_seen, first_seen);
    // 900,00 within the limit: the finding is gone
    repost(&mut t, id, 900).unwrap();
    assert!(findings(&t, id).is_empty());
    let r = t.ok("integrity.start", json!({}));
    assert_eq!(r, json!({"ok": true, "violations": []}));
    // A new finding, then unposting clears it.
    repost(&mut t, id, 2000).unwrap();
    assert_eq!(findings(&t, id).len(), 1);
    t.ok("doc.unpost", json!({"id": id}));
    assert!(findings(&t, id).is_empty());
}

#[test]
fn a_commit_rule_blocks_a_new_violation() {
    let lim = limit(1000);
    let rule_lim = lim.clone();
    let mut t = TestApp::builder()
        .configure(move |m| {
            m.document(note("test_note", "test"));
            m.rule(BigEntries::new("test.big_entries", &rule_lim));
        })
        .build();
    let org = org_with_policy(&mut t);
    post(&mut t, "test_note", org, "2026-03-10", 500).unwrap();
    let doc = t.doc_json(
        "test_note",
        org,
        "2026-03-11",
        json!({"amount": "2000"}),
        json!({}),
    );
    let err = t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.code, 1008, "{}", err.message);
    assert_eq!(err.data["violations"][0]["code"], "test.big_entries");
    assert!(
        err.message
            .contains("порушено правило цілісності «Тестове правило: проводка не більша за межу»"),
        "{}",
        err.message
    );
    // Rolled back: nothing is recorded, and the database is clean.
    let r = t.ok("integrity.start", json!({}));
    assert_eq!(r, json!({"ok": true, "violations": []}));
}

#[test]
fn an_old_violation_does_not_block_a_write_that_does_not_make_it_worse() {
    let lim = limit(1_000_000);
    let rule_lim = lim.clone();
    let mut t = TestApp::builder()
        .configure(move |m| {
            m.document(note("test_note", "test"));
            m.rule(BigEntries::new("test.big_entries", &rule_lim));
        })
        .build();
    let org = org_with_policy(&mut t);
    let a = id_of(&post(&mut t, "test_note", org, "2026-03-10", 2000).unwrap());
    // The rule becomes stricter: «A» now violates it in the database without having been written.
    set_limit(&lim, 1000);
    let r = t.ok("integrity.start", json!({}));
    assert_eq!(r["violations"][0]["code"], "test.big_entries");
    assert_eq!(r["violations"][0]["document"], json!(a));
    // An unrelated write is not blocked by the old violation.
    post(&mut t, "test_note", org, "2026-03-12", 500).unwrap();
    // Reposting «A» unchanged does not make it worse: recorded, not blocked.
    repost(&mut t, a, 2000).unwrap();
    let rows = findings(&t, a);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].outcome, Outcome::Bug);
    // A recalculation that rewrites the entry of «A» unchanged (as the costing rewrites later
    // documents of a back-dated purchase) is not blocked either.
    let entries = t.entries(a);
    let moment = entries[0].moment;
    t.write(|ctx| {
        engine::testing::raw(ctx).delete_gl_entries(&a, Some("primary"), None)?;
        let chart = ctx.chart()?;
        let rec = engine::testing::recorder(engine::typed::AnyDocRef(a), org, moment);
        engine::testing::raw(ctx).insert_gl_entry(&rec, "primary", &entries[0].entry, &chart)?;
        Ok(())
    });
    // Worse (2 000 → 3 000): blocked.
    let err = repost(&mut t, a, 3000).unwrap_err();
    assert_eq!(err.code, 1008, "{}", err.message);
    assert_eq!(err.data["violations"][0]["code"], "test.big_entries");
    // Better (2 000 → 1 500): allowed, the finding is refreshed.
    repost(&mut t, a, 1500).unwrap();
    let rows = findings(&t, a);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].message.contains("1500"), "{}", rows[0].message);
    // Within the limit: no finding.
    repost(&mut t, a, 900).unwrap();
    assert!(findings(&t, a).is_empty());
}

#[test]
fn a_business_rule_of_a_module_blocks_only_when_its_own_document_is_written() {
    let lim = limit(1000);
    let rule_lim = lim.clone();
    let mut t = TestApp::builder()
        .module(Plugin {
            code: "consignment",
            register: Box::new(move |app| {
                app.document(note("consignment_note", "consignment"));
                let mut rule = BigEntries::new("consignment.big_entries", &rule_lim);
                rule.outcome = Outcome::Business;
                app.rule(rule);
            }),
        })
        .configure(|m| {
            m.document(note("test_note", "test"));
        })
        .build();
    let org = org_with_policy(&mut t);
    // A document of another module (`test`) breaks the rule of `consignment`: recorded and left for
    // the closing.
    let other = id_of(&post(&mut t, "test_note", org, "2026-03-10", 1500).unwrap());
    let rows = findings(&t, other);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].outcome, Outcome::Business);
    // A document of the module itself: 1001 with the field and the rule code.
    let doc = t.doc_json(
        "consignment_note",
        org,
        "2026-03-11",
        json!({"amount": "1500"}),
        json!({}),
    );
    let err = t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.code, 1001, "{}", err.message);
    assert_eq!(err.data["messages"][0]["field"], "amount");
    assert_eq!(err.data["messages"][0]["code"], "consignment.big_entries");
    assert!(err.message.contains("більша за межу"), "{}", err.message);
    // The closing of March sees the deferred finding as an error.
    let diags = t.write(|ctx| {
        ctx.check_rules(
            &org,
            "2026-03".parse().unwrap(),
            &RuleScope::rules(&["consignment.big_entries"]),
            Gate::Close,
        )
    });
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0].severity(), Severity::Error);
    assert_eq!(diags[0].code(), "consignment.big_entries");
    assert_eq!(diags[0].link, Some(Link::Document { id: other }));
}

#[test]
fn a_rule_applies_while_its_norm_is_in_force() {
    let lim = limit(1000);
    let rule_lim = lim.clone();
    let mut t = TestApp::builder()
        .configure(move |m| {
            m.document(note("test_note", "test"));
            let mut rule = BigEntries::new("test.big_entries", &rule_lim);
            rule.effective = DateRange::from(date("2026-04-01"));
            m.rule(rule);
        })
        .build();
    let org = org_with_policy(&mut t);
    // Before the norm is in force: no finding.
    let march = id_of(&post(&mut t, "test_note", org, "2026-03-10", 2000).unwrap());
    assert!(findings(&t, march).is_empty());
    let r = t.ok("integrity.start", json!({}));
    assert_eq!(r["ok"], true, "{r:#}");
    // from 01.04.2026: blocked
    let err = post(&mut t, "test_note", org, "2026-04-10", 2000).unwrap_err();
    assert!(err.to_string().contains("1008"), "{err}");
}

#[test]
fn a_newer_rule_in_a_closed_period_gives_a_finding_until_the_period_is_reopened() {
    let lim = limit(1000);
    let rule_lim = lim.clone();
    let mut t = TestApp::builder()
        .configure(move |m| {
            m.document(note("test_note", "test"));
            m.rule(BigEntries::new("test.big_entries", &rule_lim));
        })
        .build();
    let org = org_with_policy(&mut t);
    let march: Period = "2026-03".parse().unwrap();
    // March was closed under the rule set of another version of the rule
    t.write(|ctx| engine::testing::raw(ctx).stamp_rule_set(&org, march));
    let stamp = t.read(|ctx| ctx.rule_set_stamp(&org, march)).unwrap();
    assert!(stamp.rules.contains(&"test.big_entries@0.6.0".to_string()));
    assert_eq!(stamp.hash, t.app.rule_registry().hash());
    engine::testing::unguarded(|| {
        t.conn.execute(
            "UPDATE led_core_integrity_rule_sets SET rules = '[\"test.big_entries@0.5.0\"]'",
            [],
        )
    })
    .unwrap();
    // A violation dated in March is a warning there, not a block.
    let doc = id_of(&post(&mut t, "test_note", org, "2026-03-20", 2000).unwrap());
    let rows = findings(&t, doc);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].outcome, Outcome::Warn);
    let diags = t.write(|ctx| ctx.check_rules(&org, march, &RuleScope::All, Gate::Close));
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0].severity(), Severity::Warning);
    let r = t.ok("integrity.start", json!({}));
    assert_eq!(r["ok"], true);
    assert_eq!(r["findings"][0]["outcome"], "WARN");
    // In April the rule blocks.
    assert!(post(&mut t, "test_note", org, "2026-04-02", 2000).is_err());
    // March is reopened: the violation blocks the closing again
    t.write(|ctx| engine::testing::raw(ctx).unstamp_rule_set(&org, march));
    let diags = t.write(|ctx| ctx.check_rules(&org, march, &RuleScope::All, Gate::Close));
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0].severity(), Severity::Error);
    let r = t.ok("integrity.start", json!({}));
    assert_eq!(r["ok"], false);
}

#[test]
fn the_index_runs_only_the_rules_of_the_touched_registers_and_accounts() {
    let lim = limit(1_000_000);
    let runs_cash = Arc::new(AtomicUsize::new(0));
    let runs_949 = Arc::new(AtomicUsize::new(0));
    let (l1, l2, r1, r2) = (
        lim.clone(),
        lim.clone(),
        runs_cash.clone(),
        runs_949.clone(),
    );
    let mut t = TestApp::builder()
        .configure(move |m| {
            m.document(note("test_note", "test"));
            let mut cash = BigEntries::new("test.cash_only", &l1);
            cash.registers = &["cash"];
            cash.accounts = &["30", "31"];
            cash.runs = r1.clone();
            m.rule(cash);
            let mut expenses = BigEntries::new("test.expenses_only", &l2);
            expenses.accounts = &["94"];
            expenses.runs = r2.clone();
            m.rule(expenses);
        })
        .build();
    let org = org_with_policy(&mut t);
    // Дт 949 Кт 719: the rule of 94 runs, the rule of the cash register does not
    post(&mut t, "test_note", org, "2026-03-10", 100).unwrap();
    assert_eq!(runs_cash.load(Ordering::SeqCst), 0);
    assert!(runs_949.load(Ordering::SeqCst) >= 1);
}

/// Another module: a document type with the capability `SalaryPayout` (a module names it by
/// the capability, not by its code).
struct OtherModule;

impl engine::Module for OtherModule {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("other", "other")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        m.document(FnDocument::new(
            DocumentTypeMeta::new("test_payout", "Виплата", "Виплати", "")
                .capability(engine::Cap::SalaryPayout),
            |_ctx, _doc| Ok(MovementSet::new()),
        ));
    }
}

#[test]
fn meta_invariants_lists_the_catalogue_with_the_owner_of_every_rule() {
    let lim = limit(1000);
    let rule_lim = lim.clone();
    let mut t = TestApp::builder()
        .configure(move |m| {
            // The document's owner declares it a legal operation of a core rule.
            m.document(note("test_note", "test"))
                .legal_path("engine.settlements_match_ledger");
            let mut rule = BigEntries::new("test.big_entries", &rule_lim);
            rule.outcome = Outcome::Warn;
            m.rule(rule);
        })
        .module(OtherModule)
        .build();
    let all = t.ok("meta.invariants", json!({}));
    let codes: Vec<&str> = all
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["code"].as_str().unwrap())
        .collect();
    // The core rules in their order, then the module rules.
    let mut expected: Vec<String> = engine::invariants::core_invariants()
        .iter()
        .map(|r| r.code().to_string())
        .collect();
    // The core's closing rules for a closed month, the sign of the balances after the closing, and
    // the recomputation of the closing steps.
    for code in [
        "engine.closed_month_income_expense_zero",
        "engine.closed_year_result_zero",
        "engine.closed_month_is_current",
        // The remembered verdicts of the closed months equal the full computation.
        "engine.verdicts_current",
        // The balance of 23 by the key of a cost object is not credit (НП(С)БО 9 п. 6).
        "engine.cost_object_balance_not_negative",
        "engine.class8_closed",
        "engine.closed_year_used_profit_zero",
        "engine.wip_not_credit",
        "engine.vacation_reserve_not_debit",
        "engine.retail_markup_within_sale_value",
        "engine.closing_recompute_stable",
        "engine.class8_writeoff_recomputed",
        // Tax withheld from a seller of movable property.
        "engine.person_sale_tax_withheld",
        // The analytics R cards: the code and marks of a used type, and the type of a used object.
        "engine.analytic_type_frozen",
        "engine.analytic_object_subtype_frozen",
    ] {
        expected.push(code.into());
    }
    expected.push("test.big_entries".into());
    // The rule of every calculator, which the engine registers (Calculator::verify).
    expected.push("engine.settlement_split.incremental_equals_full".into());
    // The exchange differences of currency money written off (`engine::fx::money`).
    expected.push("engine.fx_money.incremental_equals_full".into());
    // The exchange differences of the settled currency items (`engine::fx::debt`).
    expected.push("engine.fx_settlement.incremental_equals_full".into());
    expected.push("engine.stock.transport_costs.incremental_equals_full".into());
    assert_eq!(codes, expected);
    assert_eq!(
        &codes[..4],
        [
            "engine.settlements_match_ledger",
            "engine.stock_matches_ledger",
            "engine.cash_matches_ledger",
            "engine.stock_zero_qty_zero_amount",
        ]
    );
    let core = &all[0];
    assert_eq!(core["owner"], "engine");
    assert_eq!(core["gate"], "COMMIT");
    assert_eq!(core["outcome"], "BUG");
    assert_eq!(core["level"], "L2");
    assert_eq!(core["area"], "mirror");
    assert_eq!(core["since"], "0.5.0");
    assert_eq!(core["norm"]["act"], "Закон № 996-XIV");
    assert_eq!(core["norm"]["article"], "ст. 9 ч. 3 абз. 2");
    // Whether the norm was checked belongs to the explanations (`explain::present_norm`), so a
    // build without them leaves it out.
    assert!(core["norm"].get("verified").is_none(), "{}", core["norm"]);
    assert_eq!(core["legalEffective"], json!({"from": null, "to": null}));
    assert_eq!(core["registers"], json!(["settlements"]));
    assert!(core["citation"].as_str().unwrap().contains("996-XIV"));
    assert_eq!(
        core["legalPaths"],
        json!(["opening_balance", "manual_operation", "test_note"])
    );
    // (A module names another module's documents by their capability only for its own rule,
    // `RuleDecl::legal_path_of` / `RegDecl::legal_path_of`; a core rule has no `legal_path_of`.)
    let test = t.ok("meta.invariants", json!({"module": "test"}));
    assert_eq!(test.as_array().unwrap().len(), 1);
    assert_eq!(test[0]["owner"], "test");
    assert_eq!(test[0]["outcome"], "WARN");
    let state = t.ok(
        "meta.invariants",
        json!({"gate": "INTEGRITY", "level": "L3"}),
    );
    assert_eq!(state[0]["code"], "engine.stock_zero_qty_zero_amount");
    let err = t.err(
        "meta.invariants",
        json!({"gate": "SOMETIMES", "level": "L9"}),
    );
    assert_eq!(err.code, 1001, "{}", err.message);
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    assert_eq!(fields, vec!["gate", "level"]);
}

/// A closing state rule: every organization gets a warning with a deadline.
struct MonthWarning;

impl Invariant for MonthWarning {
    fn code(&self) -> &str {
        "test.month_warning"
    }
    fn label(&self) -> &str {
        "Тестове правило місяця"
    }
    fn norm(&self) -> &str {
        "Тестова норма, п. 2"
    }
    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("Тестова норма", "п. 2"))
            .area("test")
            .gate(Gate::Close)
            .outcome(Outcome::Warn)
    }
    fn check_state(
        &self,
        _ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let to = area.to.unwrap_or(date("2026-12-31"));
        out.push(
            Finding::new("Подайте повідомлення")
                .key(json!({"org": org}))
                .cause("Немає повідомлення за місяць")
                .fix("Подайте повідомлення до 10 числа")
                .until(to + chrono::Days::new(10)),
        );
        Ok(())
    }
}

#[test]
fn check_rules_gives_the_closing_diagnostics_and_records_the_month() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.rule(MonthWarning);
        })
        .build();
    let org = org_with_policy(&mut t);
    let march: Period = "2026-03".parse().unwrap();
    let diags = t.write(|ctx| ctx.check_rules(&org, march, &RuleScope::area("test"), Gate::Close));
    assert_eq!(diags.len(), 1, "{diags:?}");
    let d = &diags[0];
    assert_eq!(d.severity(), Severity::Warning);
    assert_eq!(d.code(), "test.month_warning");
    assert_eq!(d.cause.as_deref(), Some("Немає повідомлення за місяць"));
    assert_eq!(d.fix.as_deref(), Some("Подайте повідомлення до 10 числа"));
    assert_eq!(d.deadline, Some(date("2026-04-10")));
    // After the deadline the closing step makes it an error.
    assert_eq!(
        d.clone().escalate(date("2026-04-11")).severity(),
        Severity::Error
    );
    let rows = t.read(|ctx| {
        ctx.integrity_findings(&FindingFilter {
            org: Some(org),
            period: Some("2026-03".into()),
            ..Default::default()
        })
    });
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].recorder, None);
    // Running again replaces the month's finding.
    t.write(|ctx| ctx.check_rules(&org, march, &RuleScope::All, Gate::Close));
    let n = t
        .read(|ctx| ctx.integrity_findings(&FindingFilter::default()))
        .len();
    assert_eq!(n, 1);
    // Another area gives nothing.
    let none = t.write(|ctx| ctx.check_rules(&org, march, &RuleScope::area("vat"), Gate::Close));
    assert!(none.is_empty());
}

#[test]
fn the_registry_refuses_wrong_declarations() {
    let lim = limit(1);
    let build = |f: Box<dyn Fn(&mut ModuleBuilder<'_>)>| {
        let mut b = engine::App::builder();
        b.add_platform_module(&engine::EngineModule);
        b.add_module(&Plugin {
            code: "retail",
            register: f,
        });
        b.build().err().map(|e| e.to_string()).unwrap_or_default()
    };
    // A dotted code's prefix is the module that registers it.
    let l = lim.clone();
    let err = build(Box::new(move |app| {
        app.rule(BigEntries::new("vat.big_entries", &l));
    }));
    assert!(
        err.contains("invariant `vat.big_entries`: the prefix of the code must be the module that registers it (`retail.…`)"),
        "{err}"
    );
    // A state rule cannot block the commit.
    struct StateAtCommit;
    impl Invariant for StateAtCommit {
        fn code(&self) -> &str {
            "retail.state_at_commit"
        }
        fn label(&self) -> &str {
            "Тест"
        }
        fn norm(&self) -> &str {
            "—"
        }
        fn kind(&self) -> InvariantKind {
            InvariantKind::State
        }
        fn meta(&self) -> RuleMeta {
            RuleMeta::of(self).gate(Gate::Commit)
        }
    }
    let err = build(Box::new(|app| {
        app.rule(StateAtCommit);
    }));
    assert!(
        err.contains("a state rule cannot have the gate COMMIT"),
        "{err}"
    );
    // a correct one builds
    let l = lim.clone();
    let err = build(Box::new(move |app| {
        app.rule(BigEntries::new("retail.big_entries", &l));
    }));
    assert_eq!(err, "");
}

/// A document frozen by an external state (a tax invoice held in the ЄРПН): its `before_unpost`
/// reports its module's rule, and the rule's outcome decides.
struct Frozen;

/// The rule `test.frozen_document` of the module `test` (a document rule judged by its hook).
struct FrozenRule {
    outcome: Outcome,
}

impl Invariant for FrozenRule {
    fn code(&self) -> &str {
        "test.frozen_document"
    }
    fn label(&self) -> &str {
        "Заморожений документ не розпроводиться"
    }
    fn norm(&self) -> &str {
        "ПКУ п. 201.10"
    }
    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("ПКУ", "п. 201.10"))
            .gate(Gate::Commit)
            .outcome(self.outcome)
    }
}

impl DocumentType for Frozen {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::new("test_frozen", "Довідка", "Довідки", "test")
            .writes_entries()
            .field(FieldMeta::amount("amount", "Сума"))
    }
    fn post(&self, _ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let mut set = MovementSet::new();
        set.entry(GlEntry::new("949", "719", doc.header.get_amount("amount")?));
        Ok(set)
    }
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: engine::document::Phase,
        _out: &mut DocChecks,
    ) -> Result<()> {
        if phase != engine::document::Phase::Withdraw {
            return Ok(());
        }
        ctx.reject_by_rule(
            doc,
            "test.frozen_document",
            Finding::new("Документ зареєстровано: розпроведення неможливе"),
            Error::field("amount", "Документ зареєстровано: розпроведення неможливе"),
        )
    }
}

fn frozen_app(outcome: Outcome) -> TestApp {
    TestApp::builder()
        .configure(move |m| {
            m.document(Frozen);
            m.rule(FrozenRule { outcome });
        })
        .build()
}

/// `before_unpost` may report a rule violation: `BUSINESS` gives 1001 with the error's field, `BUG`
/// gives 1008 with the rule's code, and with `WARN` the unposting goes on; a refused document stays
/// posted.
#[test]
fn before_unpost_reports_a_rule_violation_by_its_outcome() {
    for (outcome, code) in [
        (Outcome::Business, Some(1001)),
        (Outcome::Bug, Some(1008)),
        (Outcome::Warn, None),
    ] {
        let mut t = frozen_app(outcome);
        let org = org_with_policy(&mut t);
        let id = id_of(&post(&mut t, "test_frozen", org, "2026-03-10", 500).unwrap());
        let r = t.call("doc.unpost", json!({"id": id}));
        match code {
            Some(code) => {
                let err = r.expect_err("refused");
                assert_eq!(err.code, code, "{outcome:?}: {}", err.message);
                if code == 1008 {
                    assert_eq!(err.data["violations"][0]["code"], "test.frozen_document");
                }
                let doc = t.ok("doc.get", json!({"id": id}));
                assert_eq!(doc["status"], "POSTED", "{outcome:?}");
            }
            None => {
                r.expect("a warning does not stop the unposting");
            }
        }
    }
}

/// A closing step that writes Дт 949 Кт 719 2 000,00, over the limit of [`BigEntries`].
struct BigClosingEntry;

impl ClosingStep for BigClosingEntry {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        "test_big_entry"
    }
    fn label(&self) -> &str {
        "Перевірочний крок із великою проводкою"
    }
    fn order(&self) -> u32 {
        46
    }
    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }
    fn posts_to(&self) -> &[&str] {
        &["949", "719"]
    }
    fn run(&self, _tx: &mut StepCtx<'_, '_>, _org: &Id, _period: Period) -> Result<StepOutcome> {
        let mut out = StepOutcome::default();
        out.movements
            .entry(GlEntry::new("949", "719", Amount::from_int(2000)));
        Ok(out)
    }
}

/// A program defect that a closing step would write (a commit-gate document rule with the outcome
/// «помилка програми») fails the closing as a closing: the preview shows it, and the closing
/// reports it on a step with the rule's finding and the document to open. Otherwise the whole call
/// would fail with 1008 («Операцію скасовано…»), naming neither the finding nor where to look,
/// after a preview without an error.
#[test]
fn a_defect_a_closing_step_would_write_fails_the_closing_with_its_finding() {
    let lim = limit(1000);
    let rule_lim = lim.clone();
    let mut t = TestApp::builder()
        .today(date("2026-04-20"))
        .configure(move |m| {
            m.rule(BigEntries::new("test.big_entries", &rule_lim));
            m.closing_step(BigClosingEntry);
        })
        .build();
    let org = org_with_policy(&mut t);
    let find = |r: &Value| -> (Value, Value) {
        let failed: Vec<&Value> = r["steps"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|s| s["status"] == "ERROR")
            .collect();
        assert_eq!(failed.len(), 1, "{r:#}");
        let d = failed[0]["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["code"] == "engine.closing_rule_violated")
            .expect("the violated rule is a diagnostic")
            .clone();
        (failed[0].clone(), d)
    };
    let preview = t.ok(
        "closing.month.preview",
        json!({"org": org, "period": "2026-03"}),
    );
    let (_, d) = find(&preview);
    assert!(
        preview["error"].as_str().unwrap().contains("не закрито"),
        "{preview:#}"
    );
    let message = d["message"].as_str().unwrap();
    assert!(
        message.starts_with(
            "Порушено правило цілісності «Тестове правило: проводка не більша за межу»: Проводка Дт"
        ),
        "{message}"
    );
    assert_eq!(d["severity"], "ERROR");
    assert!(
        d["cause"].as_str().unwrap().contains("Тестова норма"),
        "{d:#}"
    );
    assert_eq!(d["link"]["kind"], "DOCUMENT", "{d:#}");

    let r = t.close_month(json!({"org": org, "period": "2026-03"}));
    assert_eq!(r["closed"], false, "{r:#}");
    let (_, closed) = find(&r);
    assert_eq!(closed["message"], d["message"]);
    let list = t.ok("closing.month.list", json!({"org": org, "year": 2026}));
    assert_eq!(list["months"][2]["status"], "OPEN", "{list:#}");
    assert_eq!(list["months"][2]["failed"], true, "{list:#}");

    // Within the limit, the same step closes the month.
    set_limit(&lim, 1_000_000);
    let r = t.close_month(json!({"org": org, "period": "2026-03"}));
    assert_eq!(r["closed"], true, "{r:#}");
}
