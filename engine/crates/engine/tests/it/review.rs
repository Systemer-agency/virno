//! «Перевірка обліку»: the guarantees the mechanism keeps for a module's review.
//!
//! * **A review does not write** (the seal): SQLite rejects a review that writes through
//!   `ctx.read().conn()`, both through `App::call` on the write connection (the case runner, the
//!   tests, a lease of a request) and on a connection the pool made read-only (`PRAGMA query_only`
//!   already on); nothing is kept.
//! * **A review never blocks** (`review_never_blocks`): a review with remarks changes no save, no
//!   posting and no `integrity.start`, because the commit and the checks iterate the rules of the
//!   books, not the reviews.
//! * **The light method takes no write lock**: `writesInDryRun` of `review.check` in `rpc.discover`
//!   is `false`; it is `x-kind: QUERY`, while the heavy `review.recalculation.start` is a task
//!   (`JOB`).
//! * **`build` checks the declaration** (D02, D03, D05, D15).
//! * **The same input gives the same response**, except for `checkedAt`.
//! * **A deadline is not a remark** (`deadline_not_markable`): its identity is rejected where a
//!   remark is requested (1001).

use engine::access::Perm;
use engine::prelude::*;
use engine::review::{
    Deadline, DeadlineAction, DeadlineMeta, DeadlineSource, Identity, MarkRule, Remark, Review,
    ReviewCtx, ReviewMeta, ReviewScope, Source,
};
use engine::testing::TestApp;
use serde_json::{Value, json};

/// A test module whose registration is a function.
struct Probe(fn(&mut ModuleBuilder<'_>));

impl Module for Probe {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("probe", "probe")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        (self.0)(m)
    }
}

const SUBJECTS: &[Perm] = &[Perm::report("trial_balance")];

fn meta(code: &str) -> ReviewMeta {
    ReviewMeta::new(
        code,
        "Огляд проби",
        "Що шукає огляд проби",
        Identity::AcrossPeriods,
        MarkRule::Same,
        Source::any_of(SUBJECTS),
    )
    .default_on(true)
}

/// A review that finds one remark per organization.
struct Finds;

impl Review for Finds {
    fn meta(&self) -> ReviewMeta {
        meta("probe.finds")
    }
    fn run(&self, _: &ReviewCtx<'_>, scope: &ReviewScope, out: &mut Vec<Remark>) -> Result<()> {
        out.push(
            Remark::warning("probe.finds", "Знайдено")
                .key(json!({"org": scope.org}))
                .at(scope.to),
        );
        Ok(())
    }
}

/// A review that writes through the connection of its read context.
struct Writes;

impl Review for Writes {
    fn meta(&self) -> ReviewMeta {
        meta("probe.writes").default_on(false)
    }
    fn run(&self, ctx: &ReviewCtx<'_>, _: &ReviewScope, _: &mut Vec<Remark>) -> Result<()> {
        ctx.read().test_conn().execute(
            "INSERT INTO pri_core_settings (code, org, value, updated_at, updated_by) VALUES ('x.y', '', '1', '', '')",
            [],
        )?;
        Ok(())
    }
}

/// A source of deadlines: one deadline due in three days.
struct Due;

impl DeadlineSource for Due {
    fn meta(&self) -> DeadlineMeta {
        DeadlineMeta::new("probe.due", "Строки проби", SUBJECTS)
    }
    fn list(
        &self,
        ctx: &ReviewCtx<'_>,
        _: &Id,
        _: Date,
        _: Date,
        out: &mut Vec<Deadline>,
    ) -> Result<()> {
        let due = ctx.today() + chrono::Duration::days(3);
        out.push(
            Deadline::new("file", DeadlineAction::File, "Подати звіт", due)
                .key(json!({"form": "X"})),
        );
        Ok(())
    }
}

fn app() -> TestApp {
    TestApp::builder()
        .module(Probe(|m| {
            m.review(Finds).review(Writes).deadlines(Due);
        }))
        .build()
}

fn period(org: Id) -> Value {
    json!({"org": org, "from": "2026-01-01", "to": "2026-01-31"})
}

#[test]
fn a_review_that_writes_is_refused_and_nothing_is_kept() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let mut params = period(org);
    params["checks"] = json!(["probe.finds", "probe.writes"]);
    // The write is refused, and only that check is not done: the answer has the remark of the other
    // check and the line «не виконано» of this one, without the inner text.
    let isolated = |r: &Value| {
        let failed = r["summary"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["check"] == "probe.writes")
            .unwrap()["failed"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(failed.contains("Перевірку не виконано"), "{failed}");
        assert!(!failed.contains("намагалася записати"), "{failed}");
        assert_eq!(r["remarks"].as_array().unwrap().len(), 1, "{r}");
        assert_eq!(r["remarks"][0]["check"], "probe.finds");
    };
    // Through `App::call`: the connection of the writes.
    isolated(&t.ok("review.check", params.clone()));
    // The second run is rejected the same way (the window restores the mode after a rejection).
    isolated(&t.ok("review.check", params.clone()));
    // A connection the pool made read-only (`store::set_query_only`, `server/src/pool.rs`).
    store::set_query_only(&t.conn).unwrap();
    isolated(&t.ok("review.check", params));
    let rows: i64 = t
        .conn
        .query_row(
            "SELECT COUNT(*) FROM pri_core_settings WHERE code = 'x.y'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(rows, 0);
}

#[test]
fn a_review_never_blocks_and_the_answer_is_the_same_but_the_moment() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    // A review remark blocks no save and no check of the books.
    t.manual(org, "2026-01-10", &[("92", "685", "100")]);
    let check = t.ok("integrity.start", json!({}));
    assert_eq!(check["violations"], json!([]));
    let a = t.ok("review.check", period(org));
    let b = t.ok("review.check", period(org));
    let r = &a["remarks"][0];
    assert_eq!(r["check"], "probe.finds");
    assert_eq!(r["severity"], "WARNING");
    assert!(r.get("blocks").is_none());
    assert_eq!(r["markable"], true);
    assert!(r["id"].as_str().unwrap().starts_with("rk_"));
    assert!(
        r.get("requires").is_none(),
        "the rights of a remark are not given"
    );
    let strip = |mut v: Value| {
        v.as_object_mut().unwrap().remove("checkedAt");
        v
    };
    assert_eq!(strip(a), strip(b));
}

#[test]
fn the_light_method_takes_no_write_lock_and_the_heavy_one_warns() {
    let mut t = app();
    // The flag of the dispatcher (`takes_lock = !read_only || trial`, rpc/plan.rs) is not published
    // in `rpc.discover`: it is read from the registry of the methods.
    let ext = |t: &TestApp, name: &str| t.app.rpc_method(name).unwrap().ext().clone();
    for name in [
        "review.check",
        "review.check.list",
        "review.remark.get",
        "review.attention.list",
    ] {
        let e = ext(&t, name);
        assert!(e.read_only && e.trial.is_none(), "{name}");
    }
    // A computation in parts: its start writes the row of its task, a part is a trial.
    let heavy = ext(&t, "review.recalculation.start");
    assert!(heavy.is_job() && heavy.trial.is_some());
    // The first part recalculates the whole history: never for an agent, a read-only token too (the
    // dispatcher refuses by `x-agent: NEVER`, `access::authorize`).
    assert_eq!(heavy.agent, engine::usecase::AgentPolicy::Never);
    for name in ["review.check", "review.remark.get", "review.attention.list"] {
        assert_eq!(
            ext(&t, name).agent,
            engine::usecase::AgentPolicy::ByEffect,
            "{name}"
        );
    }
    let doc = t.ok("rpc.discover", json!({}));
    let method = |name: &str| {
        doc["methods"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["name"] == name)
            .cloned()
            .unwrap_or_else(|| panic!("{name}"))
    };
    // The light method only reads (`x-kind: QUERY`, the model of a method); the recalculation is a
    // background task that changes nothing (`JOB`, `x-effect: NONE`).
    let heavy = method("review.recalculation.start");
    assert_eq!(heavy["x-kind"], "JOB", "{heavy}");
    assert_eq!(heavy["x-effect"], "NONE", "{heavy}");
    assert_eq!(heavy["x-holdsWriter"], "COMPUTATION", "{heavy}");
    assert!(heavy.get("x-irreversible").is_none(), "{heavy}");
    assert_eq!(method("review.check")["x-kind"], "QUERY");
}

#[test]
fn a_deadline_is_on_the_panel_and_is_not_a_remark() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let panel = t.ok("review.attention.list", json!({"org": org}));
    let item = panel["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["kind"] == "DEADLINE")
        .cloned()
        .unwrap();
    let d = &item["deadline"];
    assert_eq!(
        (d["source"].as_str(), d["severity"].as_str()),
        (Some("probe.due"), Some("WARNING"))
    );
    let id = d["id"].as_str().unwrap();
    assert!(id.starts_with("dl_"));
    // The identity of a deadline is not a remark identity.
    let mut p = period(org);
    p["check"] = json!("probe.finds");
    p["code"] = json!("probe.finds");
    p["id"] = json!(id);
    let e = t.err("review.remark.get", p);
    assert_eq!(e.code, 1001, "{}", e.message);
    // The setting «Строки панелі, днів наперед»: 7 by default.
    assert_eq!(panel["horizonDays"], 7);
}

#[test]
fn a_remark_is_got_again_by_its_identity() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let r = t.ok("review.check", period(org))["remarks"][0].clone();
    let mut p = period(org);
    p["check"] = json!("probe.finds");
    p["code"] = json!("probe.finds");
    p["id"] = r["id"].clone();
    let got = t.ok("review.remark.get", p.clone());
    assert_eq!(got["remark"], r);
    // An identity that the data no longer produces.
    p["id"] = json!("rk_aaaaaaaaaaaaaaaaaaaaaaaaaa");
    assert_eq!(t.err("review.remark.get", p).code, 1004);
}

#[test]
fn the_period_is_at_most_twelve_months_and_the_checks_are_known() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let e = t.err(
        "review.check",
        json!({"org": org, "from": "2026-01-01", "to": "2027-01-01"}),
    );
    assert_eq!(e.code, 1001);
    let e = t.err(
        "review.check",
        json!({"org": org, "from": "2026-01-01", "to": "2026-01-31", "checks": ["probe.none", "engine.repost"]}),
    );
    assert_eq!(e.code, 1001);
    assert!(
        e.data.to_string().contains("checks[0]") && e.data.to_string().contains("checks[1]"),
        "{}",
        e.data
    );
    // All field errors are returned together, before anything is computed and before the unknown
    // organization is reported.
    let e = t.err(
        "review.check",
        json!({"org": "00000000-0000-7000-8000-000000000099", "from": "2025-03-01", "to": "2025-01-31", "limit": 0,
               "checks": ["no.such"], "cursor": "abc"}),
    );
    assert_eq!(e.code, 1001, "{}", e.message);
    let fields = e.data.to_string();
    for f in ["\"to\"", "\"limit\"", "checks[0]", "\"cursor\""] {
        assert!(fields.contains(f), "{f}: {fields}");
    }
}

/// A state rule of a defect of the program (`BUG`): the light review does not evaluate it live
/// (`rules::light`), it shows what a commit or a closing recorded of it (`led_core_integrity_findings`).
struct Recorded;

impl engine::Invariant for Recorded {
    fn code(&self) -> &str {
        "probe.recorded"
    }
    fn label(&self) -> &str {
        "Записане правило проби"
    }
    fn norm(&self) -> &str {
        "—"
    }
    fn kind(&self) -> engine::InvariantKind {
        engine::InvariantKind::State
    }
    fn meta(&self) -> engine::RuleMeta {
        engine::RuleMeta::of(self).outcome(engine::invariants::Outcome::Bug)
    }
}

/// A document rule that warns on every document: the light review evaluates it live over the
/// documents of the requested organization and period.
struct EveryDocument;

impl engine::Invariant for EveryDocument {
    fn code(&self) -> &str {
        "probe.every_document"
    }
    fn label(&self) -> &str {
        "Кожен документ проби"
    }
    fn norm(&self) -> &str {
        "—"
    }
    fn kind(&self) -> engine::InvariantKind {
        engine::InvariantKind::Document
    }
    fn meta(&self) -> engine::RuleMeta {
        engine::RuleMeta::of(self).outcome(engine::invariants::Outcome::Warn)
    }
    fn check_document(
        &self,
        _: &engine::CheckCtx<'_>,
        doc: &engine::RecorderData,
        out: &mut Vec<engine::Finding>,
    ) -> Result<()> {
        out.push(engine::Finding::new("Документ проби").details(json!({"org": doc.org})));
        Ok(())
    }
}

/// The light February review of the first organization shows only that organization's recorded
/// February finding: not its January one (the period filter of the recorded findings) and not the
/// second organization's (`FindingFilter.org`). It also shows only the live warning of its own
/// document, not that of the second organization's document (the query of the documents of the
/// period).
#[test]
fn the_light_review_shows_the_findings_of_its_organization_and_period_only() {
    let mut t = TestApp::builder()
        .module(Probe(|m| {
            m.rule(Recorded);
            m.rule(EveryDocument);
        }))
        .build();
    let first = t.org("ТОВ «Перша»");
    let second = t.org("ТОВ «Друга»");
    t.manual(first, "2026-02-10", &[("92", "685", "100")]);
    t.manual(second, "2026-02-10", &[("92", "685", "100")]);
    // The rows a closing would have recorded of the rule not evaluated live: two months of the
    // first organization, February of the second.
    for (org, period, message) in [
        (first, "2026-02", "Перша, лютий"),
        (first, "2026-01", "Перша, січень"),
        (second, "2026-02", "Друга, лютий"),
    ] {
        engine::testing::unguarded(|| {
            t.conn.execute(
                "INSERT INTO led_core_integrity_findings (rule, org_id, period, outcome, message, first_seen, last_seen)
                 VALUES ('probe.recorded', ?1, ?2, 'BUG', ?3, '2026-02-10T00:00:00Z', '2026-02-10T00:00:00Z')",
                rusqlite::params![org, period, message],
            )
        })
        .unwrap();
    }
    let r = t.ok(
        "review.check",
        json!({"org": first, "from": "2026-02-01", "to": "2026-02-28", "checks": ["engine.rules"]}),
    );
    let of = |code: &str| -> Vec<Value> {
        r["remarks"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|x| x["code"] == code)
            .cloned()
            .collect()
    };
    let recorded: Vec<Value> = of("probe.recorded")
        .iter()
        .map(|x| x["what"].clone())
        .collect();
    assert_eq!(recorded, [json!("Перша, лютий")], "{r}");
    let documents: Vec<Value> = of("probe.every_document")
        .iter()
        .map(|x| x["details"]["org"].clone())
        .collect();
    assert_eq!(documents, [json!(first)], "{r}");
}

/// A state rule of the module `code` that always refuses at the gate `gate`.
struct Refuses {
    code: &'static str,
    gate: engine::invariants::Gate,
}

impl engine::Invariant for Refuses {
    fn code(&self) -> &str {
        self.code
    }
    fn label(&self) -> &str {
        "Ворота проби"
    }
    fn norm(&self) -> &str {
        "—"
    }
    fn kind(&self) -> engine::InvariantKind {
        engine::InvariantKind::State
    }
    fn meta(&self) -> engine::RuleMeta {
        engine::RuleMeta::of(self)
            .outcome(engine::invariants::Outcome::Business)
            .gate(self.gate)
    }
    fn check_state(
        &self,
        _: &engine::CheckCtx<'_>,
        _: &Id,
        _: &engine::Area,
        out: &mut Vec<engine::Finding>,
    ) -> Result<()> {
        out.push(engine::Finding::new(format!("Відмова «{}»", self.code)));
        Ok(())
    }
}

/// A review that shows what `ReviewCtx::refusals` returns.
struct ShowsRefusals(&'static str);

impl Review for ShowsRefusals {
    fn meta(&self) -> ReviewMeta {
        meta(self.0)
    }
    fn run(&self, ctx: &ReviewCtx<'_>, scope: &ReviewScope, out: &mut Vec<Remark>) -> Result<()> {
        for refusal in ctx.refusals(scope)? {
            out.push(refusal.remark());
        }
        Ok(())
    }
}

/// A second module of this test.
struct Other(fn(&mut ModuleBuilder<'_>));

impl Module for Other {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("other", "other")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        (self.0)(m)
    }
}

/// A check gets only the rejections of approval (`Gate::Approve`) by the rules of its own module,
/// not of the closing of its module or of the approval of another module. The type covers the rest:
/// a call with a gate or an area does not compile
/// (`engine-seal/tests/seal_ui/review_refusals_scope.rs`).
#[test]
fn a_check_gets_the_refusals_of_the_approval_of_its_own_module_only() {
    use engine::invariants::Gate;
    let mut t = TestApp::builder()
        .module(Probe(|m| {
            m.rule(Refuses {
                code: "probe.approve",
                gate: Gate::Approve,
            });
            m.rule(Refuses {
                code: "probe.close",
                gate: Gate::Close,
            });
            m.review(ShowsRefusals("probe.refusals"));
        }))
        .module(Other(|m| {
            m.rule(Refuses {
                code: "other.approve",
                gate: Gate::Approve,
            });
            m.review(ShowsRefusals("other.refusals"));
        }))
        .build();
    let org = t.org("ТОВ «Тест»");
    let mut p = period(org);
    p["checks"] = json!(["probe.refusals", "other.refusals"]);
    let r = t.ok("review.check", p);
    let of = |check: &str| -> Vec<(Value, Value)> {
        r["remarks"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|x| x["check"] == check)
            .map(|x| (x["code"].clone(), x["blocks"].clone()))
            .collect()
    };
    assert_eq!(
        of("probe.refusals"),
        [(json!("probe.approve"), json!("APPROVE"))],
        "{r}"
    );
    assert_eq!(
        of("other.refusals"),
        [(json!("other.approve"), json!("APPROVE"))],
        "{r}"
    );
}

fn build_error(register: fn(&mut ModuleBuilder<'_>)) -> String {
    let app = AppBuilder::new()
        .platform(engine::EngineModule)
        .module(Probe(register));
    match app.db_path(":memory:").build() {
        Ok(_) => panic!("the application was built"),
        Err(e) => e.to_string(),
    }
}

struct Bare(ReviewMeta);

impl Review for Bare {
    fn meta(&self) -> ReviewMeta {
        self.0.clone()
    }
    fn run(&self, _: &ReviewCtx<'_>, _: &ReviewScope, _: &mut Vec<Remark>) -> Result<()> {
        Ok(())
    }
}

#[test]
fn an_incomplete_declaration_of_a_review_fails_build() {
    // D15: the description of what it looks for repeats the label, no one is named as seeing it,
    // and the dates-only mark has no basis.
    let e = build_error(|m| {
        m.review(Bare(ReviewMeta::new(
            "probe.a",
            "Огляд",
            "Огляд",
            Identity::PerPeriod,
            MarkRule::Dates { basis: "" },
            Source::any_of(&[]),
        )));
    });
    assert!(
        e.contains(
            "D15 [probe] перевірка обліку «probe.a»: опис того, що вона шукає, повторює назву"
        ),
        "{e}"
    );
    assert!(e.contains("не названо, хто бачить"), "{e}");
    assert!(e.contains("позначка «лише дати» без підстави"), "{e}");
    // D15: a review shows a rule its module does not have (one fact, one remark, `shows_rule`): a
    // rule of another module or none at all.
    let e = build_error(|m| {
        m.review(Bare(
            meta("probe.c").shows_rule("engine.balance_side_by_kind"),
        ));
    });
    assert!(
        e.contains("D15 [probe] перевірка обліку «probe.c»: показує правило «engine.balance_side_by_kind», а такого правила цілісності модуля «probe» немає"),
        "{e}"
    );
    // D03: outside the namespace; D02: the code of a rule
    let e = build_error(|m| {
        m.review(Bare(meta("other.x")))
            .review(Bare(meta("engine.balance_side_by_kind")));
    });
    assert!(e.contains("D03 [probe] перевірка обліку «other.x»"), "{e}");
    assert!(
        e.contains("D02 [probe] перевірка обліку «engine.balance_side_by_kind»"),
        "{e}"
    );
    // D05: a threshold without a version
    const T: engine::review::Threshold<kernel::Days> =
        engine::review::Threshold::days("probe.days", "Днів");
    const TS: &[engine::review::ThresholdDef] = &[T.def()];
    let e = build_error(|m| {
        m.review(Bare(meta("probe.b").thresholds(TS)));
    });
    assert!(e.contains("поріг «probe.days» не має жодної версії"), "{e}");
}
