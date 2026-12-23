//! Calculation explanations in the core: a test document traces its numbers, and each version's set
//! follows the version's lifecycle: a save computes it, a transition that keeps the body carries it
//! over, refilled values are not reproduced, and calls that write nothing, dry runs and closed
//! periods write nothing; plus the registry of calculation rules and its inventory.
//!
//! The test document `test_payslip`: `lines` with an amount, the line's tax
//! (`round2(amount × rate / 100)`, rule `test.tax`, origin `RECALC`) and the days that a «fill»
//! command sets to `normDays` (rule `test.days`, origin `FILL`); the tax total (rule `test.total`,
//! a sum over a table of the trace); the posting Dt 361 Ct 702 for the total, with the entry
//! explained by `total:total`.

use engine::testing::TestFields;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use engine::Basis;
use engine::explain::{
    CalcRule, Explain, ExplainPolicy, ExplanationSet, ItemState, Lookup, Origin, SetState, Subject,
    inventory,
};
use engine::prelude::*;
use engine::testing::TestApp;
use kernel::trace::{Cell, Source, TraceTable, Unit};
use pretty_assertions::assert_eq;
use proptest::prelude::*;

/// What the test document does.
#[derive(Clone, Default)]
struct Payslip {
    code: &'static str,
    /// Puts the traces (a type without rules does not).
    traced: bool,
    /// The number of `explain_filled` calls.
    fills: Arc<AtomicUsize>,
    /// The tax rule (an unregistered one in a defect test).
    tax_rule: &'static str,
}

impl Payslip {
    fn traced(code: &'static str) -> Self {
        Payslip {
            code,
            traced: true,
            fills: Arc::default(),
            tax_rule: "test.tax",
        }
    }
}

impl DocumentType for Payslip {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::new(
            self.code,
            "Тестовий розрахунок",
            "Тестові розрахунки",
            "test",
        )
        .number_prefix("ТР-")
        .field(FieldMeta::reference("counterparty", "Контрагент", "counterparty").required())
        .field(FieldMeta::amount("rate", "Ставка, %"))
        .field(FieldMeta::int("normDays", "Норма днів"))
        .field(FieldMeta::string("note", "Примітка"))
        .field(FieldMeta::boolean(
            "skew",
            "Зіпсувати податок першого рядка",
        ))
        .table(TableMeta::new(
            "lines",
            "Рядки",
            vec![
                FieldMeta::amount("amount", "Сума"),
                FieldMeta::int("days", "Дні"),
                FieldMeta::amount("tax", "Податок").read_only(),
            ],
        ))
        .total("total", "Разом податку")
    }

    fn skips_invariants(&self) -> bool {
        true
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> engine::Result<()> {
        let ex = if self.traced {
            ctx.explain()
        } else {
            Explain::OFF
        };
        let rate = doc.header.get_decimal("rate")?;
        let skew = doc.header.get_bool("skew").unwrap();
        let mut taxes = Vec::new();
        for i in 0..doc.rows("lines").len() {
            let amount = doc.rows("lines")[i].get_amount("amount")?;
            let mut c = ex.calc();
            let a = c.amount("amount", amount, || {
                Source::field(format!("lines/{i}/amount"))
            });
            let r = c.percent("rate", rate, || Source::field("rate"));
            let hundred = c.constant("hundred", Decimal::from(100), Unit::Coef);
            let t = c.mul(&a, &r);
            let t = c.div(&t, &hundred).expect("a hundred is not zero");
            let t = c.money(&t);
            let mut tax = t.amount();
            if skew && i == 0 {
                tax += Amount::from_scaled(1);
            }
            doc.rows_mut("lines")[i].put("tax", tax);
            ex.put(
                || Subject::cell("lines", i, "tax"),
                c.finish(self.tax_rule, &t),
            );
            taxes.push(tax);
        }
        let total = taxes.iter().fold(Amount::ZERO, |s, t| s + *t);
        let mut c = ex.calc();
        let table = c.table(|| {
            let mut t = TraceTable::new("lines").column("tax", Unit::Money);
            for tax in &taxes {
                t.push_row([Cell::from(*tax)]);
            }
            t
        });
        let sum = c
            .column_sum(&table, "tax", kernel::trace::Value::money(total))
            .expect("the taxes add up");
        doc.totals.put("total", total);
        ex.put(|| Subject::total("total"), c.finish("test.total", &sum));
        Ok(())
    }

    fn filled_tables(&self) -> &'static [engine::document::fill::FilledTable] {
        const LINES: &[engine::document::fill::FilledTable] =
            &[engine::document::fill::FilledTable::new("lines", |_, _| {
                Ok(None)
            })];
        if self.traced { LINES } else { &[] }
    }

    fn explain_filled(&self, ctx: &ReadCtx<'_>, doc: &Document) -> engine::Result<()> {
        self.fills.fetch_add(1, Ordering::SeqCst);
        let norm = doc.header.opt_i64("normDays")?.unwrap_or(0);
        for i in 0..doc.rows("lines").len() {
            let mut c = ctx.explain().calc();
            let d = c.days("normDays", norm, || Source::field("normDays"));
            ctx.explain().put(
                || Subject::cell("lines", i, "days"),
                c.finish("test.days", &d),
            );
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> engine::Result<MovementSet> {
        let cp = doc.header.req_id("counterparty", "Контрагент")?;
        let total = doc.totals.get_amount("total")?;
        let mut set = MovementSet::new();
        set.entry(
            GlEntry::new("361", "702", total)
                .dr_subs([cp])
                .content(format!("Розрахунок на {}", ctx.date()))
                .explains(Subject::total("total").to_string()),
        );
        Ok(set)
    }
}

fn rules() -> Vec<CalcRule> {
    vec![
        CalcRule::new("test.tax", "Податок рядка")
            .norm(Basis::new("ПКУ", "п. 167.1"))
            .operand("amount", "Сума рядка", Unit::Money)
            .operand("rate", "Ставка, %", Unit::Percent)
            .operand("hundred", "Сто", Unit::Coef)
            .subject("test_payslip", "field:lines/*/tax"),
        CalcRule::new("test.total", "Разом податку")
            .norm(Basis::verified("ПКУ", "п. 167.1", 2026, 11, 1))
            .subject("test_payslip", "total:total"),
        CalcRule::new("test.days", "Дні за нормою")
            .norm(Basis::verified("КЗпП", "ст. 50", 2026, 11, 1))
            .operand("normDays", "Норма днів", Unit::Days)
            .subject("test_payslip", "field:lines/*/days"),
    ]
}

/// The application: `test_payslip` (traced, with its rules) and `test_plain` (the same calculation,
/// with no rules and no traces).
fn app_with(policy: ExplainPolicy, doc: Payslip) -> TestApp {
    TestApp::builder()
        .configure_core(move |c| {
            c.explain_policy(policy);
        })
        .configure(move |m| {
            m.document(doc.clone());
            m.document(Payslip {
                code: "test_plain",
                ..Payslip::default()
            });
            for r in rules() {
                m.contribute::<engine::explain::CalcRules>(r);
            }
        })
        .build()
}

fn app() -> TestApp {
    app_with(ExplainPolicy::Fail, Payslip::traced("test_payslip"))
}

struct Fx {
    t: TestApp,
    org: Id,
    cp: Id,
}

fn fx(t: TestApp) -> Fx {
    let mut t = t;
    let org = t.org("ТОВ «Альфа»");
    let cp = t.counterparty("ТОВ «Покупець»");
    Fx { t, org, cp }
}

impl Fx {
    fn json(&self, doc_type: &str, lines: &[(&str, i64)]) -> Value {
        let lines: Vec<Value> = lines
            .iter()
            .map(|(a, d)| json!({"amount": a, "days": d}))
            .collect();
        self.t.doc_json(
            doc_type,
            self.org,
            "2026-03-31",
            json!({"counterparty": self.cp, "rate": "18", "normDays": 22}),
            json!({"lines": lines}),
        )
    }

    /// The stored document as `doc.save` takes it.
    fn stored(&self, id: Id) -> Value {
        serde_json::to_value(self.t.doc(id)).unwrap()
    }

    fn sets(&self, id: Id) -> Vec<ExplanationSet> {
        self.t.read(|c| c.explanation_sets(&id))
    }

    /// `(version, calc_version, state)` of every set of a document.
    fn states(&self, id: Id) -> Vec<(i64, i64, SetState)> {
        self.sets(id)
            .into_iter()
            .map(|s| (s.version, s.calc_version, s.state))
            .collect()
    }

    /// `subject → (state, result)` of the set of a version.
    fn items(&self, id: Id, version: i64) -> Vec<(String, ItemState, String)> {
        self.t.read(|c| {
            let set = c.explanation_set(&id, version)?.expect("a set");
            Ok(c.explanation_items(&set)?
                .into_iter()
                .map(|i| (i.subject, i.state, i.result.to_string()))
                .collect())
        })
    }

    fn count(&self, table: &str) -> i64 {
        self.t
            .conn
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    }

    /// No stored set in the database has a problem ([`ReadCtx::verify_explanation_set`]).
    fn all_sets_verify(&self) {
        let problems = self.t.read(|c| {
            let mut out = Vec::new();
            for set in c.all_explanation_sets()? {
                out.extend(c.verify_explanation_set(&set)?);
            }
            Ok(out)
        });
        assert!(problems.is_empty(), "{problems:#?}");
    }
}

fn id_of(v: &Value) -> Id {
    Id::parse(v["id"].as_str().unwrap()).unwrap()
}

#[test]
fn the_lifecycle_of_a_set() {
    let mut f = fx(app());
    let saved =
        f.t.save_doc(f.json("test_payslip", &[("1200", 22), ("500", 22)]), false);
    let id = id_of(&saved);
    assert_eq!(saved["tables"]["lines"][0]["tax"], "216.00");
    assert_eq!(saved["totals"]["total"], "306.00");
    // The save computes the set of version 1: the taxes, the total and the filled days.
    assert_eq!(f.states(id), vec![(1, 1, SetState::Computed)]);
    assert_eq!(
        f.items(id, 1),
        vec![
            (
                "field:lines/0/days".into(),
                ItemState::Explained,
                "22".into()
            ),
            (
                "field:lines/0/tax".into(),
                ItemState::Explained,
                "216.00".into()
            ),
            (
                "field:lines/1/days".into(),
                ItemState::Explained,
                "22".into()
            ),
            (
                "field:lines/1/tax".into(),
                ItemState::Explained,
                "90.00".into()
            ),
            ("total:total".into(), ItemState::Explained, "306.00".into()),
        ]
    );
    let set = f.t.read(|c| Ok(c.explanation_set(&id, 1)?.unwrap()));
    assert_eq!(set.program, f.t.app.version());
    let bodies = f.count("led_core_explanation_bodies");
    // The two days traces are the same calculation, so they share one body.
    assert_eq!(bodies, 4);

    // Posting, unposting and the deletion mark keep the body, so the set of version 1 is carried
    // over.
    f.t.ok("doc.post", json!({"id": id}));
    f.t.ok("doc.unpost", json!({"id": id}));
    f.t.ok("doc.markDeleted", json!({"id": id, "mark": true}));
    f.t.ok("doc.markDeleted", json!({"id": id, "mark": false}));
    f.t.ok("doc.post", json!({"id": id}));
    let repost = f.t.ok(
        "doc.repost",
        json!({"org": f.org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert_eq!(repost["reposted"], 1, "{repost}");
    assert_eq!(
        f.states(id),
        vec![
            (1, 1, SetState::Computed),
            (2, 1, SetState::Carried),
            (3, 1, SetState::Carried),
            (4, 1, SetState::Carried),
            (5, 1, SetState::Carried),
            (6, 1, SetState::Carried),
            (7, 1, SetState::Carried),
        ]
    );
    // The entry names the subject that explains it; the entry agrees with the trace.
    let entries = f.t.entries(id);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].entry.explains.as_deref(), Some("total:total"));
    let doc = f.t.doc(id);
    let entry = Subject::entry("primary", 1);
    let agreement = f.t.read(|c| {
        c.check_explanation(
            &doc,
            &entry,
            &kernel::trace::Value::money("306".parse().unwrap()),
        )
    });
    assert_eq!(agreement, engine::explain::Agreement::Agrees);

    // Saving the same document computes the same subjects: the set is carried over again, and
    // nothing is stored.
    f.t.save_doc(f.stored(id), false);
    assert_eq!(f.states(id).last(), Some(&(8, 1, SetState::Carried)));

    // A changed amount: a new computed set, only the changed traces get new bodies.
    let mut changed = f.stored(id);
    changed["tables"]["lines"][1]["amount"] = json!("1000");
    let saved = f.t.save_doc(changed, false);
    assert_eq!(saved["version"], 9);
    assert_eq!(f.states(id).last(), Some(&(9, 9, SetState::Computed)));
    assert_eq!(
        f.items(id, 9)
            .into_iter()
            .filter(|(s, _, _)| s.ends_with("tax") || s.starts_with("total"))
            .collect::<Vec<_>>(),
        vec![
            (
                "field:lines/0/tax".into(),
                ItemState::Explained,
                "216.00".into()
            ),
            (
                "field:lines/1/tax".into(),
                ItemState::Explained,
                "180.00".into()
            ),
            ("total:total".into(), ItemState::Explained, "396.00".into()),
        ]
    );
    // Tax of line 1 and the total are new; the rest are the bodies of version 1.
    assert_eq!(f.count("led_core_explanation_bodies"), bodies + 2);

    // Restoring version 1 is an ordinary save, computed again on current data.
    f.t.ok(
        "doc.version.restore",
        json!({"id": id, "version": 1, "expectedVersion": 9}),
    );
    assert_eq!(f.states(id).last(), Some(&(10, 10, SetState::Computed)));
    assert_eq!(f.items(id, 10), f.items(id, 1));
    assert_eq!(
        f.count("led_core_explanation_bodies"),
        bodies + 2,
        "no new body"
    );
    f.all_sets_verify();
}

#[test]
fn a_lookup_names_what_a_version_says() {
    let mut f = fx(app());
    let id = id_of(&f.t.save_doc(f.json("test_payslip", &[("1200", 22)]), false));
    let (tax, total, missing) = f.t.read(|c| {
        Ok((
            c.explanation(&id, 1, "field:lines/0/tax")?,
            c.explanation(&id, 1, "total:total")?,
            c.explanation(&id, 1, "field:lines/0/amount")?,
        ))
    });
    let Lookup::Explained { item, trace, set } = tax else {
        panic!("{tax:?}")
    };
    assert_eq!(set.version, 1);
    assert_eq!(item.rule, "test.tax");
    assert_eq!(item.origin, Origin::Recalc);
    assert_eq!(trace.formula_text(), "round2(amount × rate / hundred)");
    assert_eq!(trace.eval().unwrap().to_string(), "216.00");
    let Lookup::Explained { trace, .. } = total else {
        panic!("{total:?}")
    };
    assert_eq!(trace.formula_text(), "sum(lines.tax)");
    assert!(
        matches!(missing, Lookup::NotCalculated { .. }),
        "{missing:?}"
    );
    let none = f.t.read(|c| c.explanation(&id, 7, "total:total"));
    assert_eq!(none, Lookup::NoSet);
    // The print reads the stored trace of the printed version.
    let doc = f.t.doc(id);
    let printed =
        f.t.read(|c| engine::PrintCtx::new(*c).explanation_of(&doc, &Subject::total("total")));
    assert_eq!(
        printed.map(|t| t.result().to_string()),
        Some("216.00".into())
    );
}

#[test]
fn a_value_changed_by_hand_is_not_reproduced() {
    let doc = Payslip::traced("test_payslip");
    let fills = doc.fills.clone();
    let mut f = fx(app_with(ExplainPolicy::Fail, doc));
    // The days of line 0 are changed by hand after filling: 10 instead of 22.
    let saved =
        f.t.save_doc(f.json("test_payslip", &[("1200", 10), ("500", 22)]), false);
    let id = id_of(&saved);
    assert_eq!(fills.load(Ordering::SeqCst), 1);
    let items = f.items(id, 1);
    assert!(items.contains(&(
        "field:lines/0/days".into(),
        ItemState::NotReproduced,
        "22".into()
    )));
    assert!(items.contains(&(
        "field:lines/1/days".into(),
        ItemState::Explained,
        "22".into()
    )));
    let lookup = f.t.read(|c| c.explanation(&id, 1, "field:lines/0/days"));
    let Lookup::NotReproduced { item, .. } = lookup else {
        panic!("{lookup:?}")
    };
    assert_eq!(
        item.result.to_string(),
        "22",
        "the number the filling gives"
    );
    assert_eq!(item.hash, None);

    // A change outside the filled table: the filled items are carried, the filling is not traced
    // again.
    let mut doc = f.stored(id);
    doc["header"]["note"] = json!("примітка");
    f.t.save_doc(doc, false);
    assert_eq!(fills.load(Ordering::SeqCst), 1, "not traced again");
    assert_eq!(
        f.states(id),
        vec![(1, 1, SetState::Computed), (2, 1, SetState::Carried)]
    );

    // The accountant fills again: the value is explained.
    let mut doc = f.stored(id);
    doc["tables"]["lines"][0]["days"] = json!(22);
    f.t.save_doc(doc, false);
    assert_eq!(fills.load(Ordering::SeqCst), 2);
    assert!(f.items(id, 3).contains(&(
        "field:lines/0/days".into(),
        ItemState::Explained,
        "22".into()
    )));
    f.all_sets_verify();
}

#[test]
fn the_calls_that_write_nothing_keep_no_explanation() {
    let mut f = fx(app());
    // doc.new, doc.recalculate, doc.copy, a dry run of a save: no set anywhere
    let draft =
        f.t.ok("doc.new", json!({"type": "test_payslip", "org": f.org}));
    let mut doc = f.json("test_payslip", &[("1200", 22)]);
    doc["id"] = draft["id"].clone();
    f.t.ok("doc.recalculate", json!({"doc": doc}));
    f.t.ok("doc.save", json!({"doc": doc, "dryRun": true}));
    assert_eq!(f.count("led_core_doc_explanation_sets"), 0);
    assert_eq!(f.count("led_core_doc_explanations"), 0);
    assert_eq!(f.count("led_core_explanation_bodies"), 0);
    let id = id_of(&f.t.save_doc(doc, false));
    f.t.ok("doc.copy", json!({"id": id}));
    assert_eq!(f.count("led_core_doc_explanation_sets"), 1);
    // A document of a type that no rule explains has no set.
    let plain = id_of(&f.t.save_doc(f.json("test_plain", &[("1200", 22)]), true));
    assert!(f.sets(plain).is_empty());
    let lookup = f.t.read(|c| c.explanation(&plain, 1, "total:total"));
    assert_eq!(lookup, Lookup::NoSet);
}

#[test]
fn a_closed_period_writes_no_set() {
    let mut f = fx(app());
    let id = id_of(&f.t.save_doc(f.json("test_payslip", &[("1200", 22)]), true));
    f.t.set_lock(f.org, Some("2026-03-31"));
    let mut doc = f.stored(id);
    doc["tables"]["lines"][0]["amount"] = json!("1300");
    assert_eq!(f.t.err("doc.save", json!({"doc": doc})).code, 1002);
    assert_eq!(f.t.err("doc.unpost", json!({"id": id})).code, 1002);
    assert_eq!(f.states(id), vec![(1, 1, SetState::Computed)]);
}

#[test]
fn only_the_platform_writes_the_explanations_and_nothing_changes_them() {
    let mut f = fx(app());
    let id = id_of(&f.t.save_doc(f.json("test_payslip", &[("1200", 22)]), false));
    for sql in [
        "INSERT INTO led_core_explanation_bodies(hash, body) VALUES ('x', '{}')".to_string(),
        format!(
            "INSERT INTO led_core_doc_explanation_sets(doc_id, version, calc_version, state, program) VALUES ('{id}', 1, 1, 'COMPUTED', 'x')"
        ),
        format!("UPDATE led_core_doc_explanations SET result = '0' WHERE doc_id = '{id}'"),
        format!("DELETE FROM led_core_doc_explanation_sets WHERE doc_id = '{id}'"),
    ] {
        assert!(f.t.conn.execute_batch(&sql).is_err(), "{sql}");
    }
    // Even past the write guard the rows are never changed or deleted.
    for sql in [
        format!("UPDATE led_core_doc_explanations SET result = '0' WHERE doc_id = '{id}'"),
        format!("DELETE FROM led_core_doc_explanations WHERE doc_id = '{id}'"),
        "UPDATE led_core_explanation_bodies SET body = '{}'".to_string(),
        "DELETE FROM led_core_explanation_bodies".to_string(),
        format!("UPDATE led_core_doc_explanation_sets SET program = 'x' WHERE doc_id = '{id}'"),
        format!("DELETE FROM led_core_doc_explanation_sets WHERE doc_id = '{id}'"),
    ] {
        let e = engine::testing::unguarded(|| f.t.conn.execute_batch(&sql)).expect_err(&sql);
        assert!(
            e.to_string().contains("Пояснення розрахунку не можна"),
            "{e}"
        );
    }
    for table in engine::explain::store::TABLES {
        assert!(
            engine::platform::write_guard::is_core_table(table),
            "{table}"
        );
    }
}

#[test]
fn a_trace_that_disagrees_with_the_document_is_a_defect() {
    // In tests and in the runner, the save fails and nothing is written.
    let mut f = fx(app());
    let mut doc = f.json("test_payslip", &[("1200", 22)]);
    doc["header"]["skew"] = json!(true);
    let e = f.t.err("doc.save", json!({"doc": doc}));
    assert!(
        e.message.contains("field:lines/0/tax")
            && e.message.contains("слід дає 216.00, а в документі 216.01"),
        "{}",
        e.message
    );
    assert_eq!(f.count("pri_core_documents"), 0);

    // ledgerd: the trace is dropped, the rest of the set is written
    let mut f = fx(app_with(
        ExplainPolicy::Record,
        Payslip::traced("test_payslip"),
    ));
    let mut doc = f.json("test_payslip", &[("1200", 22)]);
    doc["header"]["skew"] = json!(true);
    let id = id_of(&f.t.save_doc(doc, false));
    let subjects: Vec<String> = f.items(id, 1).into_iter().map(|(s, _, _)| s).collect();
    assert_eq!(
        subjects,
        ["field:lines/0/days", "total:total"],
        "the tax of line 0 is dropped"
    );

    // an unknown rule
    let mut bad = Payslip::traced("test_payslip");
    bad.tax_rule = "test.unknown";
    let mut f = fx(app_with(ExplainPolicy::Fail, bad));
    let e = f.t.err(
        "doc.save",
        json!({"doc": f.json("test_payslip", &[("1", 22)])}),
    );
    assert!(
        e.message.contains("правило розрахунку не зареєстровано"),
        "{}",
        e.message
    );
}

/// Without the presentation of explanations (the port `Explanations`, provided by the Enterprise
/// module `explanations`), no field state says `explained`: the traces are stored, but the marks
/// belong to the module (scenario `explain-fixture/explanation-discovery`).
#[test]
fn the_open_build_marks_no_field_explained() {
    let mut f = fx(app());
    let lines: Vec<(&str, i64)> = vec![("100", 22), ("200", 10), ("300", 22)];
    let id = id_of(&f.t.save_doc(f.json("test_payslip", &lines), false));
    assert!(!f.items(id, 1).is_empty(), "the traces are stored");
    let text = f.t.ok("doc.get", json!({"id": id}))["fieldStates"].to_string();
    assert!(!text.contains("explained"), "{text}");
}

#[test]
fn the_registry_is_checked_when_the_application_is_built() {
    fn build(rule: CalcRule) -> String {
        let r = engine::App::builder()
            .platform(engine::EngineModule)
            .module(Rules(rule))
            .build();
        match r {
            Ok(_) => String::new(),
            Err(e) => e.to_string(),
        }
    }
    struct Rules(CalcRule);
    impl Module for Rules {
        fn manifest(&self) -> engine::Manifest {
            engine::Manifest::new("test", "Тест")
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
        }
        fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
            m.document(Payslip::traced("test_payslip"));
            // A policy option that has no clause in the order.
            m.policy(engine::app::Policy::stub_option(FieldMeta::int(
                "unnumbered",
                "Опція без пункту",
            )));
            m.contribute::<engine::explain::CalcRules>(self.0.clone());
            m.contribute::<engine::explain::CalcRules>(self.0.clone());
        }
    }
    let ok = CalcRule::new("test.tax", "Податок").subject("test_payslip", "field:lines/*/tax");
    let e = build(ok.clone());
    assert!(
        e.contains(
            "D02 [test] правило розрахунку «test.tax» оголошено двічі: модулями «test» і «test»"
        ),
        "{e}"
    );
    for (rule, wanted) in [
        (CalcRule::new("vat.tax", "Податок"), "is not the module's"),
        (
            CalcRule::new("Test.tax", "Податок"),
            "is not `<module>.<rule>`",
        ),
        (
            ok.clone().reads_norm("no_such_param"),
            "parameter `no_such_param` is not declared",
        ),
        (
            ok.clone().policy("test", "nothing"),
            "option `test.nothing` of the policy is not registered",
        ),
        (
            ok.clone().policy("test", "unnumbered"),
            "option `test.unnumbered` of the policy has no clause of the order",
        ),
        (
            ok.clone().invariant("test.nothing"),
            "rule of the books `test.nothing` is not registered",
        ),
        (
            ok.clone().subject("no_type", "total:total"),
            "unknown document type `no_type`",
        ),
        (
            ok.clone().subject("test_payslip", "field:lines/*/nothing"),
            "names nothing the type `test_payslip` declares",
        ),
        (
            ok.clone().subject("test_payslip", "total:nothing"),
            "names nothing",
        ),
        (
            ok.clone().subject("test_payslip", "field:lines/x/tax"),
            "не є адресою предмета",
        ),
        (
            ok.clone().operand("Bad", "x", Unit::Money),
            "operand `Bad` is not camelCase",
        ),
        (
            ok.clone().reason("bad", engine::explain::Tone::Info, "x"),
            "reason `bad` is not UPPER_SNAKE",
        ),
        (
            ok.clone().norm_of(Basis::new("ПКУ", "п. 1"), "nothing"),
            "is about `nothing`",
        ),
    ] {
        let e = build(rule);
        assert!(e.contains(wanted), "{wanted}: {e}");
    }
    // A parameter, a rule of the books and a field that exist pass.
    let fine = ok
        .reads_norm("min_wage")
        .invariant("engine.period_lock_movements")
        .subject("test_payslip", "field:rate");
    let e = build(fine);
    assert!(
        !e.contains("parameter")
            && !e.contains("rule of the books")
            && !e.contains("names nothing"),
        "{e}"
    );
}

#[test]
fn the_inventory_holds_the_ratchet_of_unverified_norms() {
    let t = app();
    // `test.tax` has an unverified norm
    let problems = inventory::problems(&t.app, "");
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert!(
        problems[0].contains("`test.tax` має незвірену норму"),
        "{problems:?}"
    );
    assert!(inventory::problems(&t.app, "# header\ntest.tax\n").is_empty());
    // The list only shrinks: a verified or unknown rule in it is an error.
    let stale = inventory::problems(&t.app, "test.tax\ntest.total # verified\ngone.rule\n");
    assert_eq!(stale.len(), 2, "{stale:#?}");
    assert!(
        stale.iter().all(|p| p.contains("файл лише скорочується")),
        "{stale:?}"
    );
    // The names and the norms.
    let t =
        TestApp::builder()
            .configure(|m| {
                m.document(Payslip::traced("test_payslip"));
                m.contribute::<engine::explain::CalcRules>(
                    CalcRule::new("test.tax", "Tax").operand("amount", "Amount", Unit::Money),
                );
            })
            .build();
    let problems = inventory::problems(&t.app, "");
    let text = problems.join("\n");
    for wanted in [
        "назва не українською",
        "немає норми",
        "назва операнда `amount` не українською",
    ] {
        assert!(text.contains(wanted), "{wanted}: {text}");
    }
}

/// A step of the property test.
#[derive(Debug, Clone)]
enum Step {
    Amount(usize, u32),
    /// The days of a line changed by hand.
    Days(usize, i64),
    /// «Заповнити»: every line gets `normDays`.
    Fill,
    Note(u8),
    AddLine(u32),
    Post,
    Unpost,
    Mark(bool),
    Restore(i64),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        (0usize..3, 1u32..100_000).prop_map(|(i, a)| Step::Amount(i, a)),
        (0usize..3, 0i64..31).prop_map(|(i, d)| Step::Days(i, d)),
        Just(Step::Fill),
        any::<u8>().prop_map(Step::Note),
        (1u32..10_000).prop_map(Step::AddLine),
        Just(Step::Post),
        Just(Step::Unpost),
        any::<bool>().prop_map(Step::Mark),
        (1i64..8).prop_map(Step::Restore),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

    /// After any sequence of the accountant's actions, every version of the document has a set, a
    /// carried set points to a computed one, every stored set agrees with the body of the version
    /// it was computed in, and the current version's items are those a fresh save would compute.
    #[test]
    fn every_version_has_a_set_that_agrees_with_its_body(steps in prop::collection::vec(step(), 1..8)) {
        let mut f = fx(app());
        let id = id_of(&f.t.save_doc(f.json("test_payslip", &[("1200", 22), ("500", 22)]), false));
        for s in steps {
            let doc = f.t.doc(id);
            let mut v = f.stored(id);
            let rows = doc.rows("lines").len();
            let edit = match s {
                Step::Amount(i, a) if i < rows => {
                    v["tables"]["lines"][i]["amount"] = json!(format!("{}.{:02}", a / 100, a % 100));
                    true
                }
                Step::Days(i, d) if i < rows => {
                    v["tables"]["lines"][i]["days"] = json!(d);
                    true
                }
                Step::Fill => {
                    for i in 0..rows {
                        v["tables"]["lines"][i]["days"] = json!(22);
                    }
                    true
                }
                Step::Note(n) => {
                    v["header"]["note"] = json!(format!("примітка {n}"));
                    true
                }
                Step::AddLine(a) => {
                    v["tables"]["lines"].as_array_mut().unwrap().push(json!({"amount": a.to_string(), "days": 22}));
                    true
                }
                Step::Post => { let _ = f.t.call("doc.post", json!({"id": id})); false }
                Step::Unpost => { let _ = f.t.call("doc.unpost", json!({"id": id})); false }
                Step::Mark(m) => { let _ = f.t.call("doc.markDeleted", json!({"id": id, "mark": m})); false }
                Step::Restore(k) => {
                    let _ = f.t.call("doc.version.restore", json!({"id": id, "version": k, "expectedVersion": doc.version}));
                    false
                }
                _ => false,
            };
            if edit && !doc.deletion_mark {
                f.t.save_doc(v, false);
            }
        }
        let doc = f.t.doc(id);
        let sets = f.sets(id);
        prop_assert_eq!(sets.len() as i64, doc.version, "{:?}", sets);
        for (i, s) in sets.iter().enumerate() {
            prop_assert_eq!(s.version, i as i64 + 1);
            if s.state == SetState::Carried {
                prop_assert_eq!(&sets[(s.calc_version - 1) as usize].state, &SetState::Computed);
            }
        }
        f.all_sets_verify();
        // A fresh save of the current body computes the same items.
        let current = f.items(id, doc.version);
        if !doc.deletion_mark {
            let mut v = serde_json::to_value(&doc).unwrap();
            v["comment"] = json!("ще раз");
            let saved = f.t.save_doc(v, false);
            let version = saved["version"].as_i64().unwrap();
            prop_assert_eq!(f.items(id, version), current);
        }
    }
}

/// A measurement: the size of a set of 1 001 subjects (500 lines with a tax (`RECALC`) and filled
/// days (`FILL`), plus the total) and the time to write it, compared with the same calculation for
/// a type with no rules (`test_plain`). It prints the numbers (`--nocapture`) and asserts only the
/// counts, because the time depends on the machine.
#[test]
fn the_cost_of_a_thousand_subjects() {
    let mut f = fx(app());
    let lines: Vec<(String, i64)> = (0..500)
        .map(|i| (format!("{}.{:02}", 1000 + i, i % 100), 22))
        .collect();
    let lines: Vec<(&str, i64)> = lines.iter().map(|(a, d)| (a.as_str(), *d)).collect();
    let bytes = |f: &Fx| -> i64 {
        f.t.conn
            .query_row(
                "SELECT page_count * page_size FROM pragma_page_count(), pragma_page_size()",
                [],
                |r| r.get(0),
            )
            .unwrap()
    };
    let timed = |f: &mut Fx, call: &mut dyn FnMut(&mut Fx) -> Value| -> (Duration, Value, i64) {
        let before = bytes(f);
        let started = Instant::now();
        let v = call(f);
        (started.elapsed(), v, bytes(f) - before)
    };
    let save = |doc_type: &'static str| {
        let lines = lines.clone();
        move |f: &mut Fx| {
            let doc = f.json(doc_type, &lines);
            f.t.save_doc(doc, false)
        }
    };
    // Warm up the caches of both types.
    timed(&mut f, &mut save("test_plain"));
    timed(&mut f, &mut save("test_payslip"));
    let (mut traced, mut plain, mut same, mut post, mut post_plain) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut grown, mut grown_plain) = (0, 0);
    let mut id = None;
    for _ in 0..3 {
        let (d, v, g) = timed(&mut f, &mut save("test_payslip"));
        traced.push(d);
        grown = g;
        let doc_id = id_of(&v);
        id = Some(doc_id);
        let (d, v, g) = timed(&mut f, &mut save("test_plain"));
        plain.push(d);
        grown_plain = g;
        let plain_id = id_of(&v);
        // The same body saved again is traced and checked, and the set is carried over (nothing is
        // inserted).
        same.push(
            timed(&mut f, &mut |f: &mut Fx| {
                let doc = f.stored(doc_id);
                f.t.save_doc(doc, false)
            })
            .0,
        );
        post.push(
            timed(&mut f, &mut |f: &mut Fx| {
                f.t.ok("doc.post", json!({"id": doc_id}))
            })
            .0,
        );
        post_plain.push(
            timed(&mut f, &mut |f: &mut Fx| {
                f.t.ok("doc.post", json!({"id": plain_id}))
            })
            .0,
        );
    }
    let id = id.unwrap();
    let items = f.items(id, 1);
    assert_eq!(items.len(), 1001);
    assert_eq!(f.states(id).last(), Some(&(3, 1, SetState::Carried)));
    let (bodies, body_bytes): (i64, i64) =
        f.t.conn
            .query_row(
                &format!(
                    "SELECT COUNT(*), SUM(LENGTH(body)) FROM led_core_explanation_bodies
                  WHERE hash IN (SELECT hash FROM led_core_doc_explanations WHERE doc_id = '{id}')"
                ),
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
    let min = |v: &[Duration]| v.iter().min().copied().unwrap_or_default();
    eprintln!(
        "explain measure: {} subjects, {bodies} bodies of {body_bytes} B; base grew {grown} B by a traced save \
         (a save without rules: {grown_plain} B); save: traced {traced:?} (min {:?}), without rules {plain:?} \
         (min {:?}), the same body again {same:?} (min {:?}); post (set carried) {post:?} (min {:?}), \
         post without rules {post_plain:?} (min {:?})",
        items.len(),
        min(&traced),
        min(&plain),
        min(&same),
        min(&post),
        min(&post_plain),
    );
}
