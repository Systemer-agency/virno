//! The owner of a document type follows the model of an extension: the core calls
//! `DocumentType::check(Phase)`, `fill`, `view` and `after`. They give the totals of the
//! recalculation, the warnings of every JSON, the posting errors together with the generic ones,
//! the rejection of unposting and of a deletion mark, the field states and the hook after a
//! transition. A type that still writes one of the old hooks (`recalc`, `validate`, `warnings`,
//! `before_unpost`, `field_states`, `after_transition`) does not compile (the `compile_fail`
//! example of `DocumentType`).

use std::sync::atomic::{AtomicUsize, Ordering};

use engine::document::{Event, Phase};
use engine::field_states::FieldState;
use engine::prelude::*;
use engine::testing::TestApp;
use pretty_assertions::assert_eq;

/// What the header field `note` asks of the type.
const WARN: &str = "warn";
const BAD: &str = "bad";
const FROZEN: &str = "frozen";
const LOCK: &str = "lock";

fn note(doc: &Document) -> String {
    doc.header
        .get("note")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn meta(code: &str) -> DocumentTypeMeta {
    DocumentTypeMeta::of(code, "Документ", "Документи")
        .field(FieldMeta::string("note", "Примітка"))
        .field(FieldMeta::amount("amount", "Сума").required())
        .table(TableMeta::new(
            "rows",
            "Рядки",
            vec![FieldMeta::amount("amount", "Сума")],
        ))
}

/// The recalculation of both types: the total of the rows.
fn total(doc: &mut Document) -> Result<()> {
    let mut total = Amount::ZERO;
    for r in doc.rows("rows") {
        total += r.get_amount("amount")?;
    }
    doc.totals.put("total", total);
    Ok(())
}

fn warning(doc: &Document) -> Vec<engine::notice::Notice> {
    if note(doc) == WARN {
        vec![
            engine::notice::Notice::new(
                engine::notice::PlatformNotice::ChoiceConditionUnmet,
                "Примітка — попередження",
            )
            .at("note"),
        ]
    } else {
        Vec::new()
    }
}

fn rule(doc: &Document) -> Vec<FieldError> {
    if note(doc) == BAD {
        vec![FieldError::new("note", "Примітка — помилка")]
    } else {
        Vec::new()
    }
}

fn frozen(doc: &Document) -> Result<()> {
    if note(doc) == FROZEN {
        return Err(Error::business("Документ заморожено"));
    }
    Ok(())
}

fn states(doc: &Document) -> Vec<(String, FieldState)> {
    if note(doc) == LOCK {
        vec![("note".to_string(), FieldState::read_only())]
    } else {
        Vec::new()
    }
}

static NEW_AFTER: AtomicUsize = AtomicUsize::new(0);

/// A type on the methods of the owner.
struct New;

impl DocumentType for New {
    fn meta(&self) -> DocumentTypeMeta {
        meta("t_new")
    }
    fn fill(&self, _r: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        total(doc)
    }
    fn check(
        &self,
        _r: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {
                out.notices(warning(doc));
                Ok(())
            }
            Phase::Commit => {
                out.errors(rule(doc));
                Ok(())
            }
            Phase::Withdraw => frozen(doc),
        }
    }
    fn view(&self, _r: &dyn engine::BoundedReads, doc: &Document, out: &mut DocView) -> Result<()> {
        out.states(states(doc));
        Ok(())
    }
    fn after(&self, _tx: &mut WriteCtx<'_>, _doc: &Document, event: Event) -> Result<()> {
        match event {
            Event::Posted | Event::Unposted | Event::Deleted => {
                NEW_AFTER.fetch_add(1, Ordering::SeqCst);
            }
            Event::Created => {}
        }
        Ok(())
    }
}

struct Owners;

impl engine::Module for Owners {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("test", "test")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        m.document(New);
    }
}

/// `[field, message]` of each message.
fn messages(v: &Value) -> Value {
    json!(
        v.as_array()
            .into_iter()
            .flatten()
            .map(|m| json!([m["field"], m["message"]]))
            .collect::<Vec<_>>()
    )
}

/// One type's responses to the same steps, without the parts that name the type.
fn run(t: &mut TestApp, org: Id, code: &str) -> Vec<Value> {
    let mut seen = Vec::new();
    let mut doc = t.doc_json(
        code,
        org,
        "2026-03-10",
        json!({"note": WARN}),
        json!({"rows": [{"amount": "10.50"}, {"amount": "2"}]}),
    );
    // The recalculation and the warnings of the response.
    let saved = t.save_doc(doc.clone(), false);
    seen.push(json!([saved["totals"], messages(&saved["warnings"])]));
    // The errors of posting together with the generic ones (`amount` is required).
    doc = saved.clone();
    doc["header"]["note"] = json!(BAD);
    let e = t.err("doc.save", json!({"doc": doc, "post": true}));
    seen.push(json!([e.code, messages(&e.data["messages"])]));
    // The states of the fields.
    doc["header"]["note"] = json!(LOCK);
    doc["header"]["amount"] = json!("1");
    let saved = t.save_doc(doc, true);
    let got = t.ok("doc.get", json!({"id": saved["id"]}));
    seen.push(json!([got["status"], got["fieldStates"]["note"]]));
    // The rejection of unposting and of a deletion mark.
    let mut frozen = got.clone();
    frozen["header"]["note"] = json!(FROZEN);
    let frozen = t.save_doc(frozen, true);
    let e = t.err("doc.unpost", json!({"id": frozen["id"]}));
    seen.push(json!([e.code, e.message]));
    let e = t.err("doc.markDeleted", json!({"id": frozen["id"], "mark": true}));
    seen.push(json!([e.code, e.message]));
    seen
}

#[test]
fn the_core_calls_the_methods_of_the_owner() {
    let mut t = TestApp::builder().module(Owners).build();
    let org = t.org("ТОВ «Тест»");
    let before = NEW_AFTER.load(Ordering::SeqCst);
    let new = run(&mut t, org, "t_new");
    assert_eq!(
        new,
        vec![
            json!([{"total": "12.50"}, [["note", "Примітка — попередження"]]]),
            json!([
                1001,
                [
                    ["amount", "Не заповнено поле «Сума»"],
                    ["note", "Примітка — помилка"]
                ]
            ]),
            json!(["POSTED", {"readOnly": true}]),
            json!([1006, "Документ заморожено"]),
            json!([1006, "Документ заморожено"]),
        ],
    );
    // Two postings, with the hook after each (the rejected unposting rolled back nothing that had
    // run).
    assert_eq!(NEW_AFTER.load(Ordering::SeqCst) - before, 2);
}
