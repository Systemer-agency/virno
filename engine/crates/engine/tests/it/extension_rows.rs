//! `ExtRow::rows` does not lose a row. A card's data keeps a table part as a JSON array, and `rows`
//! rejects a row that is not a set of fields, or a table that is not a list, with the texts and
//! paths of the save check («рядок N: очікується набір полів»), whether or not `fill` rewrites the
//! table. Otherwise it would drop the row silently, and a `fill` that reads the table and writes it
//! back (`set_rows`) would save the card without the row that the save check would have rejected.
//!
//! On `catalog.save` the LIVR rules of the input find such a row too, but only as a pending format
//! error (`run_with_pending`): the engine saves in a dry run first, and its message wins on the
//! same path. So the API would reject the card even with the row dropped, with the rules' text
//! «Параметр «item.data.notes[0]»: очікується об'єкт», while the server's saves without LIVR
//! (`save_catalog_item` of the module code, the setup, the migration, `catalog.version.restore`,
//! re-saving a stored card that has such a row) would save the card without it. The tests save
//! through `save_catalog_item`; the last one goes through the API. A table of another structure, or
//! a row that is not a set of fields in `set_rows`, is caught by the compiler (`compile_fail`
//! examples of `ExtRow::rows`, `set_rows`, `unset_rows`).

use engine::extension::{ExtRow, Extension, Of, Read};
use engine::people::person::Person;
use engine::prelude::*;
use engine::testing::TestApp;
use engine::typed::{DocFields, DocTables, NoFields};
use pretty_assertions::assert_eq;

/// A row of a person's notes.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct NoteRow {
    #[field(label = "Текст")]
    pub text: Option<String>,
}

/// The table that the extensions add to a person's card.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct Notes {
    #[table(label = "Нотатки")]
    pub notes: Vec<NoteRow>,
}

/// Reads its table and writes it back with the texts trimmed: the `fill` that lost a row.
struct Trims;

impl Extension for Trims {
    type On = Of<Person>;
    type Fields = NoFields;
    type Tables = Notes;

    fn fill(_r: &dyn PostingReads, _on: &Read<Self>, ext: &mut ExtRow<'_, Self>) -> Result<()> {
        let table = Notes::F.notes;
        let mut rows = ext.rows(table)?;
        for row in rows.iter_mut() {
            if let Some(Value::String(s)) = row.get_mut("text") {
                *s = s.trim().to_string();
            }
        }
        ext.set_rows(table, rows);
        Ok(())
    }
}

/// The same table without a `fill`, so only the save check runs.
struct Keeps;

impl Extension for Keeps {
    type On = Of<Person>;
    type Fields = NoFields;
    type Tables = Notes;
}

/// A test module: its code and registration.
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

fn trims() -> TestApp {
    TestApp::builder()
        .module(As("ext_test", |m| {
            m.extend::<Trims>();
        }))
        .build()
}

fn keeps() -> TestApp {
    TestApp::builder()
        .module(As("ext_test", |m| {
            m.extend::<Keeps>();
        }))
        .build()
}

/// A person's data with `notes` as the table value.
fn data(notes: Value) -> Row {
    let v = json!({
        "lastName": "Петренко", "firstName": "Петро", "noRnokpp": true, "passport": "123456789",
        "notes": notes,
    });
    v.as_object().cloned().expect("object")
}

/// Saves a person on the server side (`save_catalog_item`, without the LIVR rules of
/// `catalog.save`).
fn save(t: &mut TestApp, notes: Value) -> Result<CatalogItem> {
    let input = CatalogItemInput {
        name: Some("Петренко Петро Петрович".to_string()),
        data: Some(data(notes)),
        ..CatalogItemInput::default()
    };
    t.try_write(|ctx| ctx.save_catalog_item("person", input))
}

/// The save's rejection: the `(path, text)` of each message.
fn refused(t: &mut TestApp, notes: Value) -> Vec<(String, String)> {
    match save(t, notes.clone()) {
        Ok(saved) => panic!("saved {notes} as {:?}", saved.data.get("notes")),
        Err(Error::Validation { messages }) => {
            messages.into_iter().map(|m| (m.field, m.message)).collect()
        }
        Err(e) => panic!("not a validation error: {e}"),
    }
}

/// The number of persons in the database.
fn persons(t: &TestApp) -> usize {
    t.read(|ctx| {
        ctx.catalog_list(&engine::CatalogFilter {
            catalog_type: "person".to_string(),
            ..Default::default()
        })
    })
    .0
    .len()
}

#[test]
fn a_row_that_is_not_a_set_of_fields_is_refused_not_dropped() {
    let mut t = trims();
    let before = persons(&t);
    assert_eq!(
        refused(&mut t, json!(["рядок", {"text": " перша "}])),
        vec![(
            "data.notes[0]".to_string(),
            "Нотатки, рядок 1: очікується набір полів".to_string()
        )]
    );
    // Each row that is not a set of fields, by its number.
    assert_eq!(
        refused(&mut t, json!([{"text": "a"}, 7, null])),
        vec![
            (
                "data.notes[1]".to_string(),
                "Нотатки, рядок 2: очікується набір полів".to_string()
            ),
            (
                "data.notes[2]".to_string(),
                "Нотатки, рядок 3: очікується набір полів".to_string()
            ),
        ]
    );
    // Nothing is saved.
    assert_eq!(persons(&t), before);
}

#[test]
fn a_table_that_is_not_a_list_is_refused_not_replaced() {
    let mut t = trims();
    assert_eq!(
        refused(&mut t, json!("перша")),
        vec![(
            "data.notes".to_string(),
            "«Нотатки»: очікується список рядків".to_string()
        )]
    );
}

#[test]
fn the_refusal_is_the_one_of_the_check_of_the_save() {
    // The same card without a `fill` that rewrites the table: the save check gives the same message
    // on the same path.
    for notes in [json!(["рядок", {"text": "перша"}]), json!("перша")] {
        let by_fill = refused(&mut trims(), notes.clone());
        let by_save = refused(&mut keeps(), notes);
        assert_eq!(by_fill, by_save);
    }
}

#[test]
fn rows_of_sets_of_fields_are_rewritten_and_a_missing_table_has_none() {
    let mut t = trims();
    let saved = save(&mut t, json!([{"text": " перша "}, {"text": "друга"}])).expect("saved");
    assert_eq!(
        saved.data.get("notes"),
        Some(&json!([{"text": "перша"}, {"text": "друга"}]))
    );
    // `null` means no rows: the table is written empty.
    let saved = save(&mut t, Value::Null).expect("saved");
    assert_eq!(saved.data.get("notes"), Some(&json!([])));
}

#[test]
fn the_api_refuses_such_a_row_with_the_text_of_the_save() {
    // `catalog.save`: on the same path the engine's message wins over the LIVR rules' pending
    // format error, so the client gets it instead of «Параметр «item.data.notes[0]»: очікується
    // об'єкт».
    let mut t = trims();
    let e = t
        .call(
            "catalog.save",
            json!({"type": "person", "item": {"name": "Петренко Петро Петрович",
                                               "data": data(json!([7, {"text": "a"}]))}}),
        )
        .expect_err("refused");
    assert_eq!(e.code, 1001);
    let messages: Vec<(&str, &str)> = e.data["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .filter_map(|m| Some((m["field"].as_str()?, m["message"].as_str()?)))
        .collect();
    assert_eq!(
        messages,
        vec![("data.notes[0]", "Нотатки, рядок 1: очікується набір полів")]
    );
}
