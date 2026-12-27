//! Closing in the core without mod-closing (the service «closing»): the orchestrator runs the
//! general steps and any module's steps; the closing document moves the registers that the steps
//! declare; a module's tables are inputs of the fingerprint, and its year checks run at the closing
//! of a year (contributions to `ClosingInputs` and `YearCloseChecks`); the rule set of a closed
//! month is stamped and removed on reopening.

use std::sync::{Arc, Mutex};

use chrono::NaiveDate;
use engine::closing::{ClosingInput, ClosingInputs, YearCloseCheck, YearCloseChecks};
use engine::prelude::*;
use engine::testing::TestApp;
use pretty_assertions::assert_eq;

const TODAY: &str = "2027-01-20";

/// A step of «another module» that writes its own register on behalf of the closing.
struct CounterStep;

impl ClosingStep for CounterStep {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        "test_counter"
    }
    fn label(&self) -> &str {
        "Тестовий лічильник"
    }
    fn order(&self) -> u32 {
        44
    }
    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }
    fn registers(&self) -> &[&str] {
        &["test_counter"]
    }
    fn run(&self, _tx: &mut StepCtx<'_, '_>, _org: &Id, _period: Period) -> Result<StepOutcome> {
        let mut out = StepOutcome::default();
        out.movements
            .movement(RegMovement::receipt("test_counter").amount("amount", Amount::from_int(1)));
        Ok(out)
    }
}

/// A table of «another module» in the closing fingerprint: the name of the card `self.0`, read from
/// the database. A stored verdict holds until a write changes what it read, so an input is always
/// database rows, never a value from outside the database.
struct TestInput(Arc<Mutex<Option<Id>>>);

impl ClosingInput for TestInput {
    fn code(&self) -> &str {
        "test.input"
    }
    fn feed(
        &self,
        ctx: &dyn PostingReads,
        _org: &Id,
        _period: Period,
        sink: &mut dyn FnMut(&[u8]),
    ) -> Result<()> {
        let card = *self.0.lock().unwrap();
        if let Some(card) = card {
            sink(ctx.catalog_item(&card)?.name.as_bytes());
        }
        Ok(())
    }
}

/// A year check of «another module».
struct TestYearCheck;

impl YearCloseCheck for TestYearCheck {
    fn check(
        &self,
        _ctx: &dyn PostingReads,
        _org: &Id,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<Diagnostic>> {
        Ok(vec![engine::testing::diagnostic(
            engine::Severity::Info,
            "test_year_check",
            format!("Перевірка року {from}–{to}"),
        )])
    }
}

fn app(input: Arc<Mutex<Option<Id>>>) -> TestApp {
    TestApp::builder()
        .today(kernel::parse_date(TODAY).unwrap())
        .configure(move |m| {
            m.register(
                RegisterDef::turnover("test_counter", "Тестовий лічильник").resource(
                    "amount",
                    "Сума",
                    ResourceKind::Amount,
                ),
            );
            m.closing_step(CounterStep);
            m.contribute::<ClosingInputs>(TestInput(input.clone()))
                .contribute::<YearCloseChecks>(TestYearCheck);
        })
        .build()
}

fn status_of(t: &mut TestApp, org: Id, month: usize) -> Value {
    t.ok("closing.month.list", json!({"org": org, "year": 2026}))["months"][month]["status"].clone()
}

#[test]
fn the_core_closes_a_month_without_the_closing_module() {
    let input = Arc::new(Mutex::new(None));
    let mut t = app(input.clone());
    let org = t.org("ТОВ «Ядро»");
    let save_card = |t: &mut TestApp, id: Option<&str>, name: &str| {
        let mut item = json!({"name": name, "data": {"kind": "LEGAL", "edrpou": "43000009"}});
        if let Some(id) = id {
            item["id"] = json!(id);
        }
        t.ok(
            "catalog.save",
            json!({"type": "counterparty", "item": item}),
        )["id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let card = save_card(&mut t, None, "ТОВ «Вхід а»");
    *input.lock().unwrap() = Some(Id::parse(&card).unwrap());
    t.manual(
        org,
        "2026-01-15",
        &[("361", "703", "1000"), ("92", "631", "400")],
    );
    let r = t.close_month(json!({"org": org, "period": "2026-01"}));
    assert_eq!(r["closed"], true, "{r:#}");
    let codes: Vec<&str> = r["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        codes,
        [
            "period_checks",
            "class8_writeoff",
            "fx_revaluation",
            "test_counter",
            "close_income_expense",
            "close_profit_tax",
            "close_79",
            "final_checks"
        ]
    );
    // The month read back names the steps that only check: skipped, they have passed, while a skipped
    // step that writes had no data.
    let read = t.ok(
        "closing.month.get",
        json!({"org": org, "period": "2026-01"}),
    );
    let steps = read["steps"].as_array().unwrap();
    let checks: Vec<&str> = steps
        .iter()
        .filter(|s| s["check"] == true)
        .map(|s| s["code"].as_str().unwrap())
        .collect();
    assert_eq!(checks, ["period_checks", "final_checks"], "{read:#}");
    let revaluation = steps
        .iter()
        .find(|s| s["code"] == "fx_revaluation")
        .unwrap();
    assert_eq!(revaluation["status"], "SKIPPED");
    assert_eq!(revaluation.get("check"), None);
    // 703 → 791 1 000,00; 791 → 92 400,00 (НП(С)БО 1, Інструкція № 291, рах. 79)
    let doc = Id::parse(r["docId"].as_str().unwrap()).unwrap();
    let mut triples = t.entry_triples(doc);
    triples.sort();
    assert_eq!(
        triples,
        vec![
            ("703".into(), "791".into(), Amount::from_int(1000)),
            ("791".into(), "92".into(), Amount::from_int(400)),
        ]
    );
    assert_eq!(
        t.ok("period.lock.get", json!({"org": org}))["lockDate"],
        "2026-01-31"
    );
    assert_eq!(status_of(&mut t, org, 0), "CLOSED");
    // The closing document moves the core registers and those the steps declare.
    let meta = t.app.document_meta("month_closing").unwrap();
    let moves: Vec<&str> = meta
        .related
        .iter()
        .filter(|r| r.kind == engine::meta::RelatedKind::Register)
        .filter_map(|r| r.code.as_deref())
        .collect();
    // The nature of money follows `cash`.
    assert_eq!(
        moves,
        [
            "stock",
            "settlements",
            "cash",
            "money_nature",
            "test_counter"
        ]
    );
    assert_eq!(meta.module(), "engine");
    // The rule set in force is stamped for the closed month.
    let stamped = t.read(|ctx| ctx.rule_set_stamp(&org, "2026-01".parse().unwrap()));
    assert!(stamped.is_some());

    // A module's table is an input of the fingerprint.
    save_card(&mut t, Some(&card), "ТОВ «Вхід б»");
    assert_eq!(status_of(&mut t, org, 0), "NEEDS_RECLOSE");
    save_card(&mut t, Some(&card), "ТОВ «Вхід а»");
    assert_eq!(status_of(&mut t, org, 0), "CLOSED");

    // reopening removes the stamp
    let r = t.ok(
        "closing.month.reopen",
        json!({"org": org, "period": "2026-01"}),
    );
    assert_eq!(r["reopened"], json!(["2026-01"]));
    let stamped = t.read(|ctx| ctx.rule_set_stamp(&org, "2026-01".parse().unwrap()));
    assert!(stamped.is_none());
}

#[test]
fn the_year_checks_of_a_module_run_at_the_closing_of_a_year() {
    let mut t = app(Arc::new(Mutex::new(None)));
    let org = t.org("ТОВ «Рік»");
    // The policy starts at the first document (`engine.policy_from_first_document`), so the only
    // finding in the database below is the closed month's.
    t.set_policy(org, "2026-01-01", &engine::AccountingPolicy::default());
    t.manual(org, "2026-03-10", &[("361", "703", "500")]);
    let y = t.close_year(json!({"org": org, "year": 2026}));
    assert_eq!(y["closed"], true, "{y:#}");
    let checks: Vec<&str> = y["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["code"].as_str().unwrap())
        .collect();
    assert_eq!(checks, ["test_year_check", "engine.year_result_closed"]);
    assert_eq!(
        y["checks"][0]["message"],
        "Перевірка року 2026-01-01–2026-12-31"
    );
    // 703 → 791 → 441 at the year end (Інструкція № 291, рах. 79 абз. 3)
    assert_eq!(t.net(org, "441", "2026-12-31"), Amount::from_int(-500));
    // A closed month that changed after its closing is a violation of the core rule (`Cl·Bus` the
    // data of the accountant, not a defect of the program).
    t.set_lock(org, Some("2025-12-31"));
    t.manual(org, "2026-12-20", &[("361", "703", "1")]);
    let r = t.ok("integrity.start", json!({"org": org}));
    let rules: Vec<&str> = r["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["code"].as_str().unwrap())
        .collect();
    assert_eq!(rules, ["engine.closed_month_is_current"], "{r:#}");
    assert!(
        r["findings"].as_array().is_none_or(|f| f.is_empty()),
        "{r:#}"
    );
}

/// The closing does not depend on an over-ledger module: a module of that tier that contributes a
/// closing fingerprint input (`ClosingInputs`) does not build.
#[test]
fn a_module_over_the_books_takes_no_input_of_the_closing() {
    struct Sly;
    impl Module for Sly {
        fn manifest(&self) -> Manifest {
            Manifest::new("sly", "Хитрий")
                .applies_to_all("тестова реєстрація")
                .of_tests()
                .extension()
        }
        fn register(&self, m: &mut ModuleBuilder<'_>) {
            m.contribute::<ClosingInputs>(TestInput(Arc::new(Mutex::new(None))));
        }
    }
    let e = TestApp::builder().module(Sly).build_error();
    assert!(
        e.contains(
            "D09 [sly] модуль над обліком «sly» вносить у закриття місяця (точка «closing_inputs»)"
        ),
        "{e}"
    );
}
