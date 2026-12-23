//! The artifacts (`engine::artifacts`): `buildId` follows the content of the build, not a
//! migration; a tag the caller already holds gets «not modified»; a build artifact is the same for
//! any database and caller and is baked once; a database artifact is baked again only after the
//! database changes, and a kept answer is the one a full computation gives.

use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};
use serde_json::{Value, json};

/// An application with one document type of the label `label`.
fn app_with(label: &'static str) -> TestApp {
    TestApp::builder()
        .configure(move |m| {
            m.document(FnDocument::new(
                DocumentTypeMeta::new("t_act", label, "Акти", "test").number_prefix("АК-"),
                |_, _| Ok(MovementSet::new()),
            ));
        })
        .build()
}

/// The tag of the response of `method` (requested with a tag that nobody holds).
fn etag(t: &mut TestApp, method: &str, params: Value) -> String {
    let mut params = params;
    params["ifNoneMatch"] = json!("-");
    let answer = t.ok(method, params);
    answer["etag"].as_str().expect("etag").to_string()
}

/// A new label of a document type (no migration, no new table) gives a new `buildId` and a new
/// `metaHash`; the same build gives the same ones.
#[test]
fn the_build_id_follows_the_content_not_a_migration() {
    let a = app_with("Акт");
    let b = app_with("Акт");
    let c = app_with("Акт виконаних робіт");
    let id = |t: &TestApp| t.app.build_id().expect("buildId");
    assert_eq!(id(&a), id(&b), "the same build");
    assert_ne!(id(&a), id(&c), "a new label");
    assert!(id(&a).starts_with("b1:"), "{}", id(&a));
    let meta = |t: &TestApp| t.app.meta_hash(None).expect("metaHash");
    assert_eq!(meta(&a), meta(&b));
    assert_ne!(meta(&a), meta(&c));
}

/// For every artifact, `ifNoneMatch` with the current tag answers `{notModified, etag}`, with
/// another tag `{etag, value}`, and without one the value as it is.
#[test]
fn a_tag_the_caller_holds_is_answered_not_modified() {
    let mut t = app_with("Акт");
    let fresh = t.ok("meta.model", json!({"ifNoneMatch": "-"}));
    let tag = fresh["etag"].as_str().expect("etag").to_string();
    assert!(tag.starts_with("e1:"), "{tag}");
    assert!(fresh["value"]["documentTypes"].is_array());
    let same = t.ok("meta.model", json!({"ifNoneMatch": tag}));
    assert_eq!(same, json!({"notModified": true, "etag": tag}));
    let plain = t.ok("meta.model", json!({}));
    assert_eq!(
        plain, fresh["value"],
        "without ifNoneMatch — the value as it was"
    );
    // Every artifact accepts it: a list of the model as well as the API document.
    for method in [
        "meta.documentTypes",
        "rpc.discover",
        "api.overview",
        "system.info.get",
    ] {
        let tag = etag(&mut t, method, json!({}));
        let again = t.ok(method, json!({"ifNoneMatch": tag}));
        assert_eq!(again["notModified"], true, "{method}: {again}");
    }
}

/// The view of the build is the same on a database with data and on one without: build artifacts
/// read no database (тест стабільності).
#[test]
fn the_view_of_the_build_does_not_depend_on_the_base() {
    let mut empty = app_with("Акт");
    let mut full = app_with("Акт");
    let org = full.org("ТОВ «Тест»");
    full.save_doc(
        full.doc_json("t_act", org, "2026-03-10", json!({}), json!({})),
        true,
    );
    full.user("Олена Бухгалтер");
    for method in ["meta.model", "meta.catalogTypes", "rpc.discover"] {
        assert_eq!(
            etag(&mut empty, method, json!({})),
            etag(&mut full, method, json!({})),
            "{method}"
        );
    }
}

/// A build artifact is baked once for «Система» and every user: its key has no caller (накладки
/// прав — не копії артефакту), and a repeated call bakes nothing.
#[test]
fn an_artifact_of_the_build_is_baked_once_for_every_caller() {
    let mut t = app_with("Акт");
    let people: Vec<_> = ["Олена", "Петро", "Ірина"]
        .iter()
        .map(|n| t.user(n))
        .collect();
    t.ok("meta.model", json!({}));
    let after_first = t.app.artifact_stats();
    for actor in &people {
        let answer = t
            .call_as(actor, "meta.model", json!({}))
            .expect("meta.model of a person");
        assert!(answer["documentTypes"].is_array());
    }
    t.ok("meta.model", json!({"ifNoneMatch": "-"}));
    let after = t.app.artifact_stats();
    assert_eq!(after.bakes, after_first.bakes, "nothing baked again");
    assert_eq!(
        after.values, after_first.values,
        "one value for every caller"
    );
    assert!(after.bytes <= after.limit);
}

/// A database artifact (`meta.sections`) is kept until the database changes: the same tag answers
/// «not modified» without a bake. After a write it is baked again, and a kept answer is always the
/// one a full computation gives (`ConditionalReadsHonest`).
#[test]
fn an_artifact_of_a_base_is_baked_again_only_after_a_change() {
    let mut t = app_with("Акт");
    let org = t.org("ТОВ «Тест»");
    let params = json!({"org": org.to_string()});
    let tag = etag(&mut t, "meta.sections", params.clone());
    let bakes = t.app.artifact_stats().bakes;
    let mut asked = params.clone();
    asked["ifNoneMatch"] = json!(tag);
    assert_eq!(t.ok("meta.sections", asked.clone())["notModified"], true);
    assert_eq!(t.app.artifact_stats().bakes, bakes, "kept: no bake");
    // A write to the database moves the key, so the menu is baked again.
    t.save_doc(
        t.doc_json("t_act", org, "2026-03-10", json!({}), json!({})),
        true,
    );
    let after = t.ok("meta.sections", asked);
    assert_eq!(t.app.artifact_stats().bakes, bakes + 1, "baked again");
    // The answer must be what a full computation gives: forget what is kept and compare.
    let served = match after["notModified"].as_bool() {
        Some(true) => tag.clone(),
        _ => after["etag"].as_str().expect("etag").to_string(),
    };
    t.app.forget_base_artifacts(&t.conn);
    assert_eq!(etag(&mut t, "meta.sections", params), served);
}

/// The `api.*` levels are kept by `accessHash` alone (a key of the build and the rights). A copy of
/// a database has the same users, the same permissions version and the same rights, but its own
/// roles. Its generation tells it apart, so the levels of one database never answer for another,
/// and the client keeps them under a different `metaHash`.
#[test]
fn the_access_hash_tells_the_bases_apart() {
    let mut t = app_with("Акт");
    let olena = t.user("Олена");
    let hash = |t: &mut TestApp| -> String {
        let overview = t
            .call_as(&olena, "api.overview", json!({}))
            .expect("api.overview of a person");
        overview["access"]["accessHash"]
            .as_str()
            .expect("accessHash")
            .to_string()
    };
    let before = hash(&mut t);
    let version = engine::platform::base_meta::access_version(&t.conn).expect("version");
    engine::platform::base_meta::renew_generation(&t.conn).expect("a new generation");
    assert_eq!(
        engine::platform::base_meta::access_version(&t.conn).expect("version"),
        version,
        "the same version of the permissions"
    );
    assert_ne!(hash(&mut t), before, "another base — another accessHash");
}

/// A module whose method writes a row to its own table and names no change.
struct Silent;

const SILENT_TABLES: &[engine::storage::Table] =
    &[engine::table! { tier: Primary, owner: awsilent, entity: data }];

const SILENT_SCHEMA: &[Migration] = &[Migration::new(
    "awsilent_001",
    "CREATE TABLE pri_awsilent_data (v TEXT NOT NULL)",
)];

/// `awSilent.write`: a row, and no `ctx.notify`.
struct SilentWrite;

impl Command for SilentWrite {
    const EFFECT: WriteEffect = WriteEffect::Data;
    const DRY_RUN: engine::usecase::DryRun = engine::usecase::DryRun::Person;
    const NAME: &'static str = "awSilent.write";
    const DESCRIPTION: &'static str = "Запис без зміни";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    type Input = engine::usecase::NoInput;
    type Output = usize;

    fn execute(&self, _: engine::usecase::NoInput, ctx: &mut WriteCtx<'_>) -> Result<usize> {
        ctx.write_own(
            SILENT_TABLES[0],
            None,
            engine::prelude::ChangeFrom::Start,
            |own| own.execute("INSERT INTO pri_awsilent_data (v) VALUES ('рядок')", []),
        )
    }
}

/// `awSilent.declaredNone`: declared as making no changes (`x-effect: NONE`), yet it keeps a row. A
/// [`Command`] cannot declare `NONE` (its effect is a [`WriteEffect`]), so the module lies in the
/// description of the method it registers raw ([`Silent`]'s `register_core`).
struct DeclaredNone;

impl Command for DeclaredNone {
    const NAME: &'static str = "awSilent.declaredNone";
    const DESCRIPTION: &'static str = "Запис, оголошений без змін";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    const EFFECT: WriteEffect = WriteEffect::Data;
    type Input = engine::usecase::NoInput;
    type Output = usize;

    fn execute(&self, _: engine::usecase::NoInput, ctx: &mut WriteCtx<'_>) -> Result<usize> {
        ctx.write_own(
            SILENT_TABLES[0],
            None,
            engine::prelude::ChangeFrom::Start,
            |own| own.execute("INSERT INTO pri_awsilent_data (v) VALUES ('рядок')", []),
        )
    }
}

impl Module for Silent {
    fn manifest(&self) -> Manifest {
        Manifest::new("awsilent", "Тихий запис")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
            .owns_rpc_prefix("awSilent")
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        m.tables(SILENT_TABLES);
        m.migrations(SILENT_SCHEMA);
        m.usecase(SilentWrite);
    }
}

/// The raw registration of `awSilent.declaredNone` with the effect `NONE` it does not have.
impl engine::PlatformModule for Silent {
    fn register_core(&self, c: &mut engine::app::CoreBuilder<'_>) {
        c.rpc_usecase(
            engine::usecase::IntoMethod::into_method(DeclaredNone)
                .with_info(|i| i.ext.effect = Some(engine::usecase::Effect::None)),
        );
    }
}

/// A call that changes rows without naming a change still moves the mark of the database's
/// artifacts (the seal counts it, `change_feed::UNDECLARED`): a database artifact is never «not
/// modified» after a write it did not see.
#[test]
fn a_write_without_a_named_change_moves_the_mark() {
    let mut t = TestApp::builder().platform(Silent).build();
    let org = t.org("ТОВ «Тест»");
    let params = json!({"org": org.to_string()});
    etag(&mut t, "meta.sections", params.clone());
    let bakes = t.app.artifact_stats().bakes;
    let feed = |t: &TestApp| -> i64 {
        t.conn
            .query_row("SELECT count(*) FROM sys_core_change_feed", [], |r| {
                r.get(0)
            })
            .unwrap()
    };
    let before = feed(&t);
    assert_eq!(t.ok("awSilent.write", json!({})), json!(1));
    assert_eq!(feed(&t), before, "the call named no change");
    etag(&mut t, "meta.sections", params);
    assert_eq!(
        t.app.artifact_stats().bakes,
        bakes + 1,
        "the key moved: baked again"
    );
}

/// A method declared as making no changes (`x-effect: NONE`) that keeps rows breaks its
/// declaration: in a build with the checks, the call's seal rejects it, and nothing is kept.
#[test]
fn a_call_declared_without_changes_that_keeps_rows_is_refused() {
    let mut t = TestApp::builder().platform(Silent).build();
    let e = t.err("awSilent.declaredNone", json!({}));
    assert!(e.message.contains("x-effect NONE"), "{}", e.message);
    let rows: i64 = t
        .conn
        .query_row("SELECT count(*) FROM pri_awsilent_data", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows, 0, "the transaction is rolled back");
}
