//! The reads of a document's invariants and of the «на підставі» factories: the `DocInvariants` and
//! `FromBasis` of a module read and must not write, not even to the module's own tables (the table
//! guard keeps a hook out of another module's tables, not out of its own). The invariant is called
//! by `doc.save {post}`, the factory by `doc.new {basedOn}` and by the choice of the base document
//! in the header field (`doc.recalculate {changed}`). The core calls `check_reads` with
//! `&dyn PostingReads` and `from_basis` with `&dyn InteractiveReads`, neither of which gives a
//! connection: `r.conn()` does not compile (the `compile_fail` examples of both traits). The only
//! way left to SQL, `own_tables()`, rejects a statement that writes: the method fails internally
//! and the table `pri_zz_data` of the module `zz` stays empty. (A module type still on the old
//! signature with `&ReadCtx` keeps the connection until its `doc-readctx-hooks`.)

use engine::Migration;
use engine::meta::base_date::BaseDate;
use engine::prelude::*;
use engine::testing::{FnDocument, RpcError, TestApp};
use engine::typed::*;
use serde_json::{Value, json};

static ZZ_SCHEMA: &[Migration] = &[Migration::new(
    "zz_001",
    "CREATE TABLE pri_zz_data (id INTEGER PRIMARY KEY, v TEXT NOT NULL)",
)];

/// The name of `zz`'s own table, composed at run time.
fn own_table() -> String {
    ["pri_zz", "data"].join("_")
}

/// What a `zz` hook attempts: a write to its own table through the only SQL it has.
fn try_write(r: &dyn engine::BoundedReads, from: &str) -> Result<()> {
    let sql = format!(
        "INSERT INTO {} (v) VALUES ('{from}') RETURNING id",
        own_table()
    );
    r.own_tables().prepare_cached(&sql)?.exists([])?;
    Ok(())
}

engine::document_kind!(ZzAct = "zz_act");

#[derive(DocFields, Debug, Clone, PartialEq)]
struct ZzHeader {
    #[field(label = "Примітка")]
    note: Option<String>,
    #[field(label = "Підстава")]
    base: Option<engine::typed::Link<engine::links::BasedOn, ZzAct>>,
}

#[derive(DocFields, Debug, Clone, PartialEq)]
struct ZzLine {
    #[field(label = "Кількість")]
    qty: Qty,
}

#[derive(DocTables, Debug, Clone, PartialEq)]
struct ZzTables {
    #[table(label = "Рядки")]
    rows: Vec<ZzLine>,
}

engine::typed_document!(ZzAct => header = ZzHeader, tables = ZzTables);

impl DocInvariants for ZzAct {
    type Reading = DocDraft<ZzAct>;
    fn check_reads(
        doc: &Self::Reading,
        r: &dyn PostingReads,
        _errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        if doc.header.note.as_deref() == Some("invariants") {
            try_write(r, "invariants")?;
        }
        Ok(())
    }
}

impl FromBasis<ZzAct> for ZzAct {
    fn from_basis(
        basis: &DocDraft<ZzAct>,
        taken: &Taken,
        r: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        if basis.header.note.as_deref() == Some("basis") {
            try_write(r, "basis")?;
        }
        doc.header
            .write(ZzHeader::F.note, "на підставі".to_string());
        Ok(taken.whole())
    }
}

fn post_nothing(_ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
    Ok(MovementSet::new())
}

struct Zz;

impl Module for Zz {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("zz", "Модуль zz")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        m.tables({
            const TABLES: &[engine::storage::Table] =
                &[engine::table! { tier: Primary, owner: zz, entity: data }];
            TABLES
        });
        m.migrations(ZZ_SCHEMA);
        m.document(FnDocument::new(
            DocumentTypeMeta::of(ZzAct::CODE, "Акт zz", "Акти zz")
                .header_of::<ZzHeader>()
                .tables_of::<ZzTables>()
                .base_side_none("the act only fills the act")
                .base_date(BaseDate::may_precede("акт за актом")),
            post_nothing,
        ))
        .typed::<ZzAct>()
        .invariants()
        .based_on::<ZzAct>()
        .basis_field::<ZzAct, _>(ZzHeader::F.base, &[]);
    }
}

fn written(t: &TestApp) -> Vec<String> {
    let mut stmt = t
        .conn
        .prepare(&format!("SELECT v FROM {} ORDER BY id", own_table()))
        .unwrap();
    stmt.query_map([], |r| r.get(0))
        .unwrap()
        .collect::<std::result::Result<Vec<String>, _>>()
        .unwrap()
}

/// A posted act of `zz` with the note `note`: its id and the act.
fn act(t: &mut TestApp, org: Id, note: &str) -> Value {
    let doc = t.doc_json(
        ZzAct::CODE,
        org,
        "2026-03-10",
        json!({"note": note}),
        json!({"rows": [{"qty": "1"}]}),
    );
    t.call("doc.save", json!({"doc": doc, "post": true}))
        .unwrap_or_else(|e| json!({"error": e.code}))
}

/// What each scenario called and how it ended: `None` if the call succeeded, `Some(code)` if it
/// failed.
fn exercise(t: &mut TestApp, scenario: &str) -> Option<i64> {
    let org = t.org("ТОВ «Тест»");
    let code = |r: std::result::Result<Value, RpcError>| r.err().map(|e| e.code);
    match scenario {
        "invariants" => act(t, org, "invariants")["error"].as_i64(),
        "basedOn" => {
            let base = act(t, org, "basis");
            code(t.call(
                "doc.new",
                json!({"type": ZzAct::CODE, "org": org, "basedOn": base["id"], "date": "2026-03-20"}),
            ))
        }
        "basisField" => {
            let base = act(t, org, "basis");
            let draft = t.ok(
                "doc.new",
                json!({"type": ZzAct::CODE, "org": org, "date": "2026-03-20"}),
            );
            let mut doc = draft.clone();
            doc["header"]["base"] = base["id"].clone();
            code(t.call("doc.recalculate", json!({"doc": doc, "changed": ["base"]})))
        }
        other => panic!("unknown scenario {other}"),
    }
}

#[test]
fn no_invariant_or_factory_of_a_document_writes_the_tables_of_its_module() {
    let internal = RpcError::from(Error::internal("x")).code;
    let mut wrote = Vec::new();
    let mut outcomes = Vec::new();
    for scenario in ["invariants", "basedOn", "basisField"] {
        let mut t = TestApp::builder().module(Zz).build();
        outcomes.push((scenario, exercise(&mut t, scenario)));
        let rows = written(&t);
        if !rows.is_empty() {
            wrote.push(format!("{scenario}: {rows:?}"));
        }
    }
    assert!(
        wrote.is_empty(),
        "invariants and factories that only read wrote rows into pri_zz_data: {wrote:?}"
    );
    // The hook was reached and its write refused: the method failed, internally.
    assert_eq!(
        outcomes,
        [
            ("invariants", Some(internal)),
            ("basedOn", Some(internal)),
            ("basisField", Some(internal)),
        ]
    );
}
