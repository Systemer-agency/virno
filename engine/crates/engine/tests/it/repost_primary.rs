//! The narrow write access of use cases: a use case writes the books only by posting its documents,
//! through its own calculator (`WriteCtx::derived`) and by reposting its own posted document
//! (`WriteCtx::repost_primary`). The raw write API belongs to the engine, which the `compile_fail`
//! tests of `engine/crates/engine-seal` check (`use_case_raw_ledger.rs`, `recorder_forged.rs`);
//! this file tests what the delegate checks at run time.

use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};
use engine::usecase::NoInput;

/// A document of the module `owner` that posts one entry: Дт 281 Кт 631, 100.
fn document() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::of("owned_doc", "Власний документ", "Власні документи"),
        |_ctx, _doc| {
            let mut set = MovementSet::new();
            set.entry(GlEntry::new("281", "631", Amount::from_int(100)));
            Ok(set)
        },
    )
}

/// The newest document of the type `owned_doc`.
fn target(ctx: &WriteCtx<'_>) -> Result<Document> {
    let id: Id = ctx.test_conn().query_row(
        "SELECT id FROM pri_core_documents WHERE type = 'owned_doc' ORDER BY date DESC, seq DESC LIMIT 1",
        [],
        |r| r.get(0),
    )?;
    ctx.document(&id)
}

/// Reposts the primary rows of the newest `owned_doc`.
fn repost(ctx: &mut WriteCtx<'_>) -> Result<bool> {
    let doc = target(ctx)?;
    ctx.repost_primary(&doc.id)?;
    Ok(true)
}

/// `owner.repost`: a method of the module that owns the type.
struct OwnRepost;

impl Command for OwnRepost {
    const EFFECT: WriteEffect = WriteEffect::Data;
    const DRY_RUN: engine::usecase::DryRun = engine::usecase::DryRun::Person;
    const NAME: &'static str = "owner.repost";
    const DESCRIPTION: &'static str = "Перепровести власні рухи документа";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    type Input = NoInput;
    type Output = bool;

    fn execute(&self, _: NoInput, ctx: &mut WriteCtx<'_>) -> Result<bool> {
        repost(ctx)
    }
}

/// `other.repost`: the same from another module.
struct ForeignRepost;

impl Command for ForeignRepost {
    const EFFECT: WriteEffect = WriteEffect::Data;
    const DRY_RUN: engine::usecase::DryRun = engine::usecase::DryRun::Person;
    const NAME: &'static str = "other.repost";
    const DESCRIPTION: &'static str = "Перепровести рухи чужого документа";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    type Input = NoInput;
    type Output = bool;

    fn execute(&self, _: NoInput, ctx: &mut WriteCtx<'_>) -> Result<bool> {
        repost(ctx)
    }
}

/// `other.forge`: a method of `other`, which has its own document type, that reposts the newest
/// `owned_doc` of `owner`. `repost_primary` takes only the id and reads the document itself,
/// because a `Document` is open data that a module can fill with its own type and any id, so its
/// type and status cannot be trusted.
struct ForgedRepost;

impl Command for ForgedRepost {
    const EFFECT: WriteEffect = WriteEffect::Data;
    const DRY_RUN: engine::usecase::DryRun = engine::usecase::DryRun::Person;
    const NAME: &'static str = "other.forge";
    const DESCRIPTION: &'static str = "Перепровести чужий документ під своїм типом";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    type Input = NoInput;
    type Output = bool;

    fn execute(&self, _: NoInput, ctx: &mut WriteCtx<'_>) -> Result<bool> {
        let id = target(ctx)?.id;
        ctx.repost_primary(&id)?;
        Ok(true)
    }
}

/// A document of `other` whose posting writes nothing.
fn other_document() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::of("other_doc", "Інший документ", "Інші документи"),
        |_ctx, _doc| Ok(MovementSet::new()),
    )
}

/// The module of the document type and of `owner.repost`.
struct Owner;

impl Module for Owner {
    fn manifest(&self) -> Manifest {
        Manifest::new("owner", "Власник документа")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        m.document(document());
        m.usecase(OwnRepost);
    }
}

/// Another module with a method that reposts the document of `owner`.
struct Other;

impl Module for Other {
    fn manifest(&self) -> Manifest {
        Manifest::new("other", "Інший модуль")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        m.document(other_document());
        m.usecase(ForeignRepost);
        m.usecase(ForgedRepost);
    }
}

fn app() -> TestApp {
    TestApp::builder().module(Owner).module(Other).build()
}

fn primary_entries(t: &TestApp, doc: &Id) -> i64 {
    t.read(|ctx| {
        Ok(ctx.test_conn().query_row(
            "SELECT COUNT(*) FROM led_core_gl_entries WHERE recorder_id = ?1 AND source = 'primary'",
            [doc],
            |r| r.get(0),
        )?)
    })
}

/// The module of the type rebuilds the posting of its posted document: the rows the type's
/// `post` builds, on the document's recorder.
#[test]
fn the_module_of_the_type_reposts_its_posted_document() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let doc = t.post_doc("owned_doc", org, "2026-03-10", json!({}), json!({}));
    assert_eq!(primary_entries(&t, &doc), 1);
    // The rows are gone (the engine's raw write API, the test sets up the books).
    t.write(|tx| engine::testing::raw(tx).delete_gl_entries(&doc, Some("primary"), None));
    assert_eq!(primary_entries(&t, &doc), 0);
    assert_eq!(t.ok("owner.repost", json!({})), json!(true));
    assert_eq!(primary_entries(&t, &doc), 1);
}

/// Another module does not rewrite the posting of a document of `owner`.
#[test]
fn another_module_does_not_repost_the_document() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    t.post_doc("owned_doc", org, "2026-03-10", json!({}), json!({}));
    let err = t.err("other.repost", json!({}));
    assert!(
        err.message.contains("перепроводить лише модуль його типу"),
        "{}",
        err.message
    );
}

/// A draft has no posting to rebuild.
#[test]
fn a_draft_is_not_reposted() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let draft = t.doc_json("owned_doc", org, "2026-03-10", json!({}), json!({}));
    t.save_doc(draft, false);
    let err = t.err("owner.repost", json!({}));
    assert!(err.message.contains("не проведено"), "{}", err.message);
}

/// The engine reads the document itself, so a module with its own document type cannot rewrite
/// (here, wipe) the posting of another module's document. If `repost_primary` took a `Document`
/// value and trusted the type in it, `other` could put its own `other_doc` (whose posting writes
/// nothing) on the id of the `owned_doc`, and the entry of that document would be gone with no
/// commit rule noticing.
#[test]
fn a_document_of_another_module_is_not_reposted_under_a_forged_type() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let doc = t.post_doc("owned_doc", org, "2026-03-10", json!({}), json!({}));
    assert_eq!(primary_entries(&t, &doc), 1);
    let err = t.err("other.forge", json!({}));
    assert!(
        err.message.contains("перепроводить лише модуль його типу"),
        "{}",
        err.message
    );
    assert_eq!(primary_entries(&t, &doc), 1);
}
