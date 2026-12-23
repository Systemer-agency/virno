//! The guarantees of the domain model: enums of codes (`FieldEnum`), table parts (`DocTables`), a
//! field of several operations merged by its JSON key, and what `App::build` rejects: a marker of
//! another module's type or of an unregistered type, a key declared twice, a `ctor` whose kind
//! differs from the type's, and two operations with one code.

use engine::kinds::Counterparty;
use engine::meta::{Condition, FieldMeta, TableMeta};
use engine::prelude::*;
use engine::registers::DimDef;
use engine::testing::{FnDocument, TestApp};
use engine::typed::*;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

fn row(v: Value) -> Row {
    v.as_object().cloned().unwrap()
}

// --- an enum of codes ------------------------------------------------------------------------

#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    #[value(code = "OPEN", label = "Відкрито", hint = "Документ ще змінюється")]
    Open,
    #[value(code = "DONE", label = "Завершено")]
    Done,
}

/// A code is a constant, so it can be used in a condition of an attribute.
const DONE: &str = Status::Done.code();

#[derive(DocFields, Debug, Clone, PartialEq)]
struct WithStatus {
    #[field(label = "Стан")]
    status: Option<Status>,
    #[field(label = "Примітка", visible_when(Condition::field_in(Self::F.status, &[DONE])))]
    note: Option<String>,
}

#[test]
fn an_enum_of_codes_is_a_field_value() {
    assert_eq!(
        WithStatus::field_metas(),
        vec![
            FieldMeta::enumeration(
                "status",
                "Стан",
                &[("OPEN", "Відкрито"), ("DONE", "Завершено")]
            )
            .with_value("OPEN", |v| v.hint("Документ ще змінюється")),
            FieldMeta::string("note", "Примітка")
                .visible_when(Condition::field_in("status", &["DONE"])),
        ]
    );
    assert_eq!(
        Status::OPTIONS,
        [("OPEN", "Відкрито"), ("DONE", "Завершено")]
    );
    // An unknown code: the text of the generic check of an enum, on the key.
    let err = WithStatus::read(&row(json!({"status": "LOST"}))).unwrap_err();
    assert_eq!(err.to_string(), "Поле «Стан»: недопустиме значення «LOST»");
    let r = row(json!({"status": "DONE"}));
    assert_eq!(r.read(WithStatus::F.status).unwrap(), Some(Status::Done));
    // A dimension gets the labels of every code; a column cell shows the label.
    assert_eq!(
        <Status as DimValue>::dim_def("status", "Стан"),
        DimDef::enumeration(
            "status",
            "Стан",
            &[("OPEN", "Відкрито"), ("DONE", "Завершено")]
        )
    );
    assert_eq!(Status::Done.cell(), json!("Завершено"));
}

// --- the table parts -------------------------------------------------------------------------

#[derive(DocFields, Debug, Clone, PartialEq)]
struct Line {
    #[field(label = "Кількість")]
    qty: Qty,
    #[field(label = "Сума", default)]
    amount: Amount,
}

#[derive(DocTables, Debug, Clone, PartialEq)]
struct Tabs {
    #[table(label = "Товари")]
    goods: Vec<Line>,
}

#[derive(DocFields, Debug, Clone, PartialEq)]
struct TabsHeader {
    #[field(label = "Примітка")]
    note: Option<String>,
}

engine::document_kind!(TabsDoc = "test_tabs");
engine::typed_document!(TabsDoc => header = TabsHeader, tables = Tabs);

fn tabs_app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.document(
                FnDocument::new(
                    {
                        let mut meta =
                            DocumentTypeMeta::new(TabsDoc::CODE, "Тест", "Тести", "test")
                                .writes_entries()
                                .header_of::<TabsHeader>()
                                .tables_of::<Tabs>();
                        // A column that another module stores on the rows: a field of the metadata,
                        // not of the structure (the strict input, суворе введення, knows it).
                        meta.tables[0]
                            .fields
                            .push(FieldMeta::string("other", "Інше"));
                        meta
                    },
                    |_ctx, doc| {
                        let t = Tabs::read(&doc.tables)?;
                        let mut set = MovementSet::new();
                        for l in &t.goods {
                            set.entry(GlEntry::new("949", "719", l.amount));
                        }
                        Ok(set)
                    },
                )
                .checked(),
            )
            .typed::<TabsDoc>();
        })
        .build()
}

#[test]
fn the_table_parts_are_read_with_the_paths_and_texts_of_the_save() {
    assert_eq!(
        Tabs::table_metas(),
        vec![TableMeta::new("goods", "Товари", Line::field_metas())]
    );
    assert_eq!(Tabs::F.goods.name(), "goods");
    let mut t = tabs_app();
    let org = t.org("ТОВ «Тест»");
    let doc = t.doc_json(
        TabsDoc::CODE,
        org,
        "2026-03-10",
        json!({}),
        json!({"goods": [{"qty": "1", "amount": "10"}, {"amount": "5"}]}),
    );
    // The save reports the error this way.
    let saved = t.err("doc.save", json!({"doc": doc, "post": true}));
    assert!(
        saved
            .message
            .contains("Товари, рядок 2: не заповнено поле «Кількість»"),
        "{}",
        saved.message
    );
    // Reading the structure reports the same error on the same path.
    let tables: Tables = serde_json::from_value(json!({
        "goods": [{"qty": "1", "amount": "10"}, {"amount": "5"}]
    }))
    .unwrap();
    let Error::Validation { messages } = Tabs::read(&tables).unwrap_err() else {
        panic!("validation")
    };
    let got: Vec<(String, String)> = messages.into_iter().map(|m| (m.field, m.message)).collect();
    assert_eq!(
        got,
        [(
            "goods[1].qty".to_string(),
            "Товари, рядок 2: не заповнено поле «Кількість»".to_string()
        )]
    );
    // A draft keeps every row, with blank fields blank.
    let d = Tabs::read_draft(&tables);
    assert!(d.is_clean());
    assert_eq!(d.value.goods.len(), 2);
    assert_eq!(d.value.goods[1].qty, None);
}

#[test]
fn a_typed_document_with_tables_is_loaded_and_saved() {
    let mut t = tabs_app();
    let org = t.org("ТОВ «Тест»");
    let doc = t.doc_json(
        TabsDoc::CODE,
        org,
        "2026-03-10",
        json!({}),
        json!({"goods": [{"qty": "1", "amount": "10", "other": "keep"}]}),
    );
    let saved = t.ok("doc.save", json!({"doc": doc}));
    let id: kernel::Id = serde_json::from_value(saved["id"].clone()).unwrap();
    let mut d = t.read(|ctx| ctx.load(Ref::<TabsDoc>::new(id)));
    assert_eq!(d.tables.goods[0].qty, "1".parse().unwrap());
    d.tables.goods[0].qty = "2".parse().unwrap();
    d.tables.goods.push(Line {
        qty: "3".parse().unwrap(),
        amount: Amount::ZERO,
    });
    let stored = t.write(|tx| tx.save(&d));
    let goods = &stored.tables["goods"];
    assert_eq!(goods[0]["qty"], json!("2.000"));
    // Another module's key stays on its row.
    assert_eq!(goods[0]["other"], json!("keep"));
    assert_eq!(goods[1]["qty"], json!("3.000"));
}

// --- a field of several operations -----------------------------------------------------------

#[derive(DocOperation, Debug, Clone, PartialEq)]
enum Trade {
    #[op(code = "SALE", label = "Продаж")]
    Sale {
        /// The Rust name gives the role and the key gives one field of the form (both are allowed).
        #[field(label = "Контрагент", rename = "counterparty")]
        buyer: Ref<Counterparty>,
        #[field(label = "Сума", default)]
        sum: Amount,
    },
    #[op(code = "BUY", label = "Купівля")]
    Buy {
        #[field(rename = "counterparty")]
        supplier: Ref<Counterparty>,
        sum: Amount,
    },
    #[op(code = "NOTE", label = "Примітка")]
    Note { sum: Option<Amount> },
}

#[test]
fn a_field_of_several_operations_is_merged_by_its_key() {
    assert_eq!(Trade::F.buyer.name(), "counterparty");
    assert_eq!(Trade::F.supplier.name(), "counterparty");
    assert_eq!(
        Trade::variant_metas("operation"),
        vec![
            FieldMeta::reference("counterparty", "Контрагент", "counterparty")
                .visible_when(Condition::field_in("operation", &["SALE", "BUY"]))
                .required_when(Condition::field_in("operation", &["SALE", "BUY"])),
            // The `default` of the first declaration applies to every declaration, so the field is
            // never required.
            FieldMeta::amount("sum", "Сума")
                .visible_when(Condition::field_in("operation", &["SALE", "BUY", "NOTE"])),
        ]
    );
    let cp = kernel::Id::new();
    let mut errors = Vec::new();
    let t = Trade::read_op(
        &row(json!({"operation": "BUY", "counterparty": cp.to_string()})),
        "operation",
        "Вид операції",
        &mut errors,
    );
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        t,
        Some(Trade::Buy {
            supplier: Ref::new(cp),
            sum: Amount::ZERO
        })
    );
}

// --- what App::build refuses -----------------------------------------------------------------

/// A module of this test crate with its own markers.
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

fn build_error(register: fn(&mut ModuleBuilder<'_>)) -> String {
    match AppBuilder::new()
        .platform(engine::EngineModule)
        .module(Probe(register))
        .db_path(":memory:")
        .build()
    {
        Ok(_) => panic!("the application was built"),
        Err(e) => e.to_string(),
    }
}

fn doc_type_of<H: FieldSet>(code: &str) -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new(code, "Проба", "Проби", "test").header_of::<H>(),
        |_ctx, _doc| Ok(MovementSet::new()),
    )
}

// A module declares its own marker for the core's counterparty.
engine::catalog_kind!(OwnCounterparty = "counterparty");
// This marker names a type that nobody registers.
engine::catalog_kind!(Ghost = "ghost");

#[derive(DocFields, Debug, Clone, PartialEq)]
struct Foreign {
    #[field(label = "Контрагент")]
    counterparty: Option<Ref<OwnCounterparty>>,
}

#[derive(DocFields, Debug, Clone, PartialEq)]
struct Haunted {
    #[field(label = "Привид")]
    ghost: Option<Ref<Ghost>>,
}

#[test]
fn a_marker_of_a_type_of_another_module_is_an_error_of_the_build() {
    let e = build_error(|app| {
        app.document(doc_type_of::<Foreign>("probe_foreign"));
    });
    assert!(
        e.contains("the marker of the type `counterparty` is declared in the crate `it`")
            && e.contains("registered by the module `engine` of the crate `engine`"),
        "{e}"
    );
    let e = build_error(|app| {
        app.document(doc_type_of::<Haunted>("probe_ghost"));
    });
    assert!(
        e.contains("names the type `ghost` that no module registers"),
        "{e}"
    );
}

#[derive(DocFields, Debug, Clone, PartialEq)]
struct Block {
    #[field(label = "Сума")]
    amount: Option<Amount>,
}

#[derive(DocFields, Debug, Clone, PartialEq)]
struct Twice {
    #[field(label = "Сума")]
    amount: Option<Amount>,
    #[field(flatten)]
    block: Block,
}

#[test]
fn a_key_declared_twice_is_an_error_of_the_build() {
    let e = build_error(|app| {
        app.document(doc_type_of::<Twice>("probe_twice"));
    });
    assert!(
        e.contains("document `probe_twice`: the field `amount` is declared twice"),
        "{e}"
    );
}

#[derive(DocFields, Debug, Clone, PartialEq)]
struct WrongKind {
    #[field(label = "Рахунок", ctor = account)]
    account: Option<Amount>,
}

const CODE_A: &str = "A";

#[derive(DocOperation, Debug, Clone, PartialEq)]
enum SameCode {
    #[op(code = CODE_A, label = "Перша")]
    First,
    #[op(code = CODE_A, label = "Друга")]
    Second,
}

#[derive(DocFields, Debug, Clone, PartialEq)]
struct WithSameCode {
    #[field(label = "Вид операції", op)]
    operation: SameCode,
}

#[test]
fn a_problem_of_a_declaration_is_an_error_of_the_build() {
    let e = build_error(|app| {
        app.document(doc_type_of::<WrongKind>("probe_kind"));
    });
    assert!(
        e.contains("the field `account` has the kind Account"),
        "{e}"
    );
    let e = build_error(|app| {
        app.document(doc_type_of::<WithSameCode>("probe_codes"));
    });
    assert!(e.contains("have the code «A»"), "{e}");
}

#[test]
fn a_marker_of_its_own_type_builds() {
    #[derive(DocFields, Debug, Clone, PartialEq)]
    struct Mine {
        #[field(label = "Підстава")]
        base: Option<engine::typed::Link<engine::links::BasedOn, TabsDoc>>,
    }
    // The type and its marker are of this crate (the test registrations, `configure`).
    let _ = TestApp::builder()
        .configure(|m| {
            m.document(
                FnDocument::new(
                    DocumentTypeMeta::new(TabsDoc::CODE, "Тест", "Тести", "test")
                        .header_of::<Mine>(),
                    |_ctx, _doc| Ok(MovementSet::new()),
                )
                .checked(),
            );
        })
        .build();
}

// --- a draft, an extension -------------------------------------------------------------------

#[test]
fn a_required_field_is_named_by_the_label_of_its_identifier() {
    let r = row(json!({}));
    assert_eq!(
        r.read_req(Line::F.qty).unwrap_err().to_string(),
        "Не заповнено поле «Кількість»"
    );
    assert_eq!(Line::F.qty.label(), "Кількість");
}
