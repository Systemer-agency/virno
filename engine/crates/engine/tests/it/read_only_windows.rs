//! The read-only windows of one read phase share one switch of `PRAGMA query_only`. Every switch of
//! the pragma expires every prepared statement of the connection (SQLite `OP_Expire`), so with a
//! window per hook a third of the statements of a seeding would be prepared again. Therefore:
//!
//! * the extension hooks of one save (`fill` and `check(Commit)` of a card, `check` of a document
//!   in one phase) run in one window, however many extensions there are;
//! * showing switches nothing: to get `availableActions`, the response of a save, `doc.get` and
//!   every posted row of `doc.list` call `check(Withdraw)`, which runs in the watched window;
//! * a closing step that writes nothing switches nothing: the steps keep the mode on between them,
//!   and it is lifted only before the outcome of a step that writes is saved.
//!
//! The guarantee holds: a write inside a window is rejected and named (`narrow_contexts`,
//! `owner_reads`, `extension_hooks`, `closing_step_writes`). This file tests the number of
//! switches, counted on the connection itself.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use engine::extension::{Checks, Draft, ExtRow, Extension, Of, Phase, Read};
use engine::people::person::Person;
use engine::prelude::*;
use engine::testing::{FnDocument, TestApp, date};
use engine::typed::{ByCap, NoFields, NoTables};
use pretty_assertions::assert_eq;
use rusqlite::trace::{TraceEvent, TraceEventCodes};

/// Counts how often the connection of `t` switches to read-only (`PRAGMA query_only=1`) while `f`
/// runs.
fn raises(t: &mut TestApp, f: impl FnOnce(&mut TestApp)) -> usize {
    let n = Arc::new(AtomicUsize::new(0));
    let seen = n.clone();
    t.conn
        .trace_v2(
            TraceEventCodes::SQLITE_TRACE_STMT,
            Some(move |e: TraceEvent<'_>| {
                // Matches the exact statement text of the switch (`store::set_query_only`): a
                // counter looking for any other text would see none, and every budget below would
                // pass vacuously.
                if let TraceEvent::Stmt(_, sql) = e
                    && sql == store::profile::QUERY_ONLY_ON
                {
                    seen.fetch_add(1, Ordering::Relaxed);
                }
            }),
        )
        .expect("trace");
    f(t);
    t.conn
        .trace_v2(TraceEventCodes::empty(), None::<fn(TraceEvent<'_>)>)
        .expect("trace off");
    n.load(Ordering::Relaxed)
}

/// A test module: its code and its registration.
struct As<F: Fn(&mut engine::ModuleBuilder<'_>)>(&'static str, F);

impl<F: Fn(&mut engine::ModuleBuilder<'_>)> engine::Module for As<F> {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new(self.0, self.0)
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        (self.1)(m)
    }
}

// ---- a card --------------------------------------------------------------------------------

/// An extension of the individual card whose `fill` and `check` only read.
struct CardReader<const N: usize>;

impl<const N: usize> Extension for CardReader<N> {
    type On = Of<Person>;
    type Fields = NoFields;
    type Tables = NoTables;

    fn fill(_r: &dyn PostingReads, _on: &Read<Self>, _ext: &mut ExtRow<'_, Self>) -> Result<()> {
        Ok(())
    }

    fn check(
        _r: &dyn engine::BoundedReads,
        _on: &Read<Self>,
        _ext: &Draft<Self>,
        _phase: Phase,
        _out: &mut Checks<Self>,
    ) -> Result<()> {
        Ok(())
    }
}

fn save_person(t: &mut TestApp, last: &str) {
    t.ok(
        "catalog.save",
        json!({"type": "person", "item": {"name": last,
               "data": {"lastName": last, "firstName": "Іван", "noRnokpp": true, "passport": "КК123456"}}}),
    );
}

#[test]
fn the_hooks_of_the_extensions_of_a_card_share_one_window_of_the_save() {
    let mut t = TestApp::builder()
        .module(As("pf1_cards", |m| {
            m.extend::<CardReader<1>>()
                .extend::<CardReader<2>>()
                .extend::<CardReader<3>>();
        }))
        .build();
    // The first save learns which hooks the extensions implement.
    save_person(&mut t, "Перший");
    // Three extensions with `fill` and `check(Commit)` each share one window, not six. Their
    // `check(Withdraw)`, run for «Позначити на вилучення» in the response, is watched and switches
    // nothing. The warnings of a user's save take one more window, however many extensions there
    // are: `catalog::save_warnings` runs `check(Commit)` of the type and of the extensions once
    // more after the save, for the response of `catalog.save`.
    assert_eq!(raises(&mut t, |t| save_person(t, "Другий")), 2);
}

// ---- a document ----------------------------------------------------------------------------

const PF1_PAY: Capability = Capability::new("PF1_PAY");

/// What an extension of a test payment reads of it.
#[derive(engine::typed::DocFields, Debug, Clone, PartialEq)]
pub struct PayView {
    #[field(label = "Сума", default)]
    pub amount: Amount,
}

engine::cap_kind!(
    /// A test payment through [`PayView`].
    pub Pf1Pay = PF1_PAY, view = PayView
);

/// A payment extension whose `check` only reads.
struct DocReader<const N: usize>;

impl<const N: usize> Extension for DocReader<N> {
    type On = ByCap<Pf1Pay>;
    type Fields = NoFields;
    type Tables = NoTables;

    fn check(
        _r: &dyn engine::BoundedReads,
        _on: &Read<Self>,
        _ext: &Draft<Self>,
        _phase: Phase,
        _out: &mut Checks<Self>,
    ) -> Result<()> {
        Ok(())
    }
}

fn payment() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::of("pf1_pay", "Тестовий платіж", "Тестові платежі")
            .field(FieldMeta::amount("amount", "Сума").required())
            .capability(PF1_PAY),
        move |_ctx, doc| {
            let amount = doc.header.get_amount("amount")?;
            let mut set = MovementSet::new();
            set.entry(GlEntry::new("92", "631", amount));
            Ok(set)
        },
    )
}

/// The switches of posting a second payment (the first one learns the hooks) with `extensions`
/// extensions of the payments.
fn posting_raises(extensions: usize) -> usize {
    let mut t = TestApp::builder()
        .module(As("pf1_docs", move |m| {
            m.document(payment());
            if extensions > 0 {
                m.extend::<DocReader<1>>();
            }
            if extensions > 1 {
                m.extend::<DocReader<2>>().extend::<DocReader<3>>();
            }
        }))
        .build();
    let org = t.org("ТОВ «Тест»");
    let post = |t: &mut TestApp, day: &str| {
        let doc = t.doc_json("pf1_pay", org, day, json!({"amount": "5.00"}), json!({}));
        t.ok("doc.save", json!({"doc": doc, "post": true}));
    };
    post(&mut t, "2026-03-03");
    raises(&mut t, |t| post(t, "2026-03-04"))
}

#[test]
fn the_checks_of_the_extensions_of_a_document_share_one_window_of_the_posting() {
    let none = posting_raises(0);
    // The extension checks (stage 2) add one window, however many extensions there are. `post`
    // (stage 3) has its own window, because the movements of the stored version are deleted between
    // them. `check(Withdraw)`, run for «Скасувати проведення» in the response, is watched and
    // switches nothing. The warnings of a user's posting are read once more after the movements are
    // written: one more window, however many extensions there are.
    assert_eq!(posting_raises(1), none + 2);
    assert_eq!(posting_raises(3), none + 2);
}

#[test]
fn showing_posted_documents_switches_nothing() {
    // The withdrawal rule of every posted row (`availableActions`) calls the extensions' `check` in
    // the watched window, so a journal page and a form switch nothing.
    let mut t = TestApp::builder()
        .module(As("pf1_show", |m| {
            m.document(payment());
            m.extend::<DocReader<1>>().extend::<DocReader<2>>();
        }))
        .build();
    let org = t.org("ТОВ «Тест»");
    let mut last = Value::Null;
    for day in [
        "2026-03-02",
        "2026-03-03",
        "2026-03-04",
        "2026-03-05",
        "2026-03-06",
    ] {
        let doc = t.doc_json("pf1_pay", org, day, json!({"amount": "5.00"}), json!({}));
        last = t.ok("doc.save", json!({"doc": doc, "post": true}));
    }
    let list = |t: &mut TestApp| {
        let page = t.ok("doc.list", json!({"types": ["pf1_pay"]}));
        let rows = page["items"].as_array().map_or(0, Vec::len);
        assert_eq!(rows, 5, "{page}");
        assert!(
            page["items"][0]["availableActions"]
                .as_array()
                .is_some_and(|a| a
                    .iter()
                    .any(|x| x["id"] == "unpost" && x["enabled"] == true)),
            "{page}"
        );
    };
    assert_eq!(raises(&mut t, list), 0);
    let id = last["id"].clone();
    assert_eq!(
        raises(&mut t, |t| {
            t.ok("doc.get", json!({"id": id}));
        }),
        0
    );
}

/// A payment extension whose `check(Withdraw)` fails, not with a rule rejection but because a row
/// it needs is gone.
struct BrokenWithdraw;

impl Extension for BrokenWithdraw {
    type On = ByCap<Pf1Pay>;
    type Fields = NoFields;
    type Tables = NoTables;

    fn check(
        _r: &dyn engine::BoundedReads,
        _on: &Read<Self>,
        _ext: &Draft<Self>,
        phase: Phase,
        _out: &mut Checks<Self>,
    ) -> Result<()> {
        match phase {
            Phase::Withdraw => Err(Error::internal("рядок розширення зник")),
            Phase::Edit | Phase::Commit => Ok(()),
        }
    }
}

#[test]
fn a_failed_rule_of_withdrawal_disables_the_command_and_fails_only_the_write() {
    let mut t = TestApp::builder()
        .module(As("pf1_broken", |m| {
            m.document(payment());
            m.extend::<BrokenWithdraw>();
        }))
        .build();
    let org = t.org("ТОВ «Тест»");
    let doc = t.doc_json(
        "pf1_pay",
        org,
        "2026-03-03",
        json!({"amount": "5.00"}),
        json!({}),
    );
    let saved = t.ok("doc.save", json!({"doc": doc, "post": true}));
    let id = saved["id"].clone();
    let unpost = |v: &Value| {
        v["availableActions"]
            .as_array()
            .and_then(|a| a.iter().find(|x| x["id"] == "unpost").cloned())
            .unwrap_or(Value::Null)
    };
    // showing: the form and the page of the journal open, the command is off with the reason
    for shown in [
        saved.clone(),
        t.ok("doc.get", json!({"id": id})),
        t.ok("doc.list", json!({"types": ["pf1_pay"]}))["items"][0].clone(),
    ] {
        let a = unpost(&shown);
        assert_eq!(a["enabled"], false, "{shown}");
        assert!(
            a["reason"]
                .as_str()
                .is_some_and(|r| r.starts_with("Не вдалося перевірити, чи можна виконати дію")),
            "{a}"
        );
    }
    // On a write, the failure is the error of the call.
    let internal = engine::testing::RpcError::from(Error::internal("x")).code;
    let err = t.call("doc.unpost", json!({"id": id})).unwrap_err();
    assert_eq!(err.code, internal);
}

// ---- the closing ---------------------------------------------------------------------------

/// A closing step that reads the books but writes nothing.
struct Quiet(u32);

impl ClosingStep for Quiet {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        [
            "pf1_quiet_1",
            "pf1_quiet_2",
            "pf1_quiet_3",
            "pf1_quiet_4",
            "pf1_quiet_5",
        ]
        .get(usize::try_from(self.0).unwrap_or(0))
        .copied()
        .unwrap_or("pf1_quiet")
    }
    fn label(&self) -> &str {
        "Нічого не пише"
    }
    fn order(&self) -> u32 {
        41 + self.0
    }
    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }
    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        // Reads the books as a step does.
        let _ = (cx.chart()?, org, period.last_day());
        Ok(StepOutcome::skipped())
    }
}

/// A closing step after the quiet ones that writes its outcome: the connection is writable
/// for it although the steps before left it read-only.
struct Counter;

impl ClosingStep for Counter {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        "pf1_counter"
    }
    fn label(&self) -> &str {
        "Лічильник"
    }
    fn order(&self) -> u32 {
        47
    }
    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }
    fn registers(&self) -> &[&str] {
        &["pf1_counter"]
    }
    fn run(&self, _cx: &mut StepCtx<'_, '_>, _org: &Id, _period: Period) -> Result<StepOutcome> {
        let mut out = StepOutcome::default();
        out.movements
            .movement(RegMovement::receipt("pf1_counter").amount("amount", Amount::from_int(1)));
        Ok(out)
    }
}

/// The switches of closing January 2026 with `quiet` quiet steps, and the closing answer.
fn closing_raises(quiet: u32) -> (usize, Value) {
    let mut t = TestApp::builder()
        .today(date("2027-01-20"))
        .module(As("pf1_closing", move |m| {
            m.register(RegisterDef::turnover("pf1_counter", "Лічильник").resource(
                "amount",
                "Сума",
                ResourceKind::Amount,
            ));
            for i in 0..quiet {
                m.closing_step(Quiet(i));
            }
            m.closing_step(Counter);
        }))
        .build();
    let org = t.org("ТОВ «Тест»");
    t.manual(
        org,
        "2026-01-15",
        &[("361", "703", "1000"), ("92", "631", "400")],
    );
    let mut answer = Value::Null;
    let n = raises(&mut t, |t| {
        answer = t.close_month(json!({"org": org, "period": "2026-01"}));
    });
    (n, answer)
}

#[test]
fn a_closing_step_that_writes_nothing_switches_nothing() {
    let (without, _) = closing_raises(0);
    let (with, r) = closing_raises(5);
    assert_eq!(r["closed"], true, "{r:#}");
    let step = |code: &str| {
        r["steps"]
            .as_array()
            .and_then(|s| s.iter().find(|s| s["code"] == code))
            .cloned()
            .unwrap_or_else(|| panic!("no step {code}: {r:#}"))
    };
    for i in 1..=5 {
        assert_eq!(step(&format!("pf1_quiet_{i}"))["status"], "SKIPPED");
    }
    // The step after them wrote its outcome.
    assert_eq!(step("pf1_counter")["movements"], 1);
    // Five steps more, not one switch more (ten before).
    assert_eq!(with, without);
}

/// The switch budget of a call: one switch of `PRAGMA query_only` per **read phase** of a call, not
/// per window, because the windows of a phase share it (`posting::ReadOnlyPhase`). A phase ends
/// only when the platform writes, since the mode cannot stay on across a write. So a call switches
/// as many times as it has read phases between its writes, regardless of the number of its hooks,
/// extensions and steps:
///
/// * posting a document takes three: the extension checks (stage 2), `post` after the movements of
///   the stored version are deleted (stage 3), and the warnings of the response after the new
///   movements are written;
/// * saving a card takes two: `fill` and `check(Commit)` before the write, and the warnings of the
///   response after it;
/// * a closing step that writes nothing takes none of its own (the next step's phase continues).
///
/// One switch fewer would require an authorizer window instead of the pragma, which goes against
/// the rule that the authorizer is not made more complex.
#[test]
fn a_call_switches_once_per_read_phase() {
    for extensions in [0, 1, 3] {
        let n = posting_raises(extensions);
        assert!(
            n <= 3,
            "the posting with {extensions} extensions: {n} switches"
        );
    }
    let mut t = TestApp::builder()
        .module(As("pf1_cards_budget", |m| {
            m.extend::<CardReader<1>>().extend::<CardReader<2>>();
        }))
        .build();
    save_person(&mut t, "Перший");
    let n = raises(&mut t, |t| save_person(t, "Другий"));
    assert!(n <= 2, "the save of a card: {n} switches");
    let (without, _) = closing_raises(0);
    let (with, _) = closing_raises(3);
    assert_eq!(with, without, "quiet closing steps switch nothing");
}
