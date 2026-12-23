//! `Extension`: a module assembled from extensions gets their metadata and behaviour, and each
//! limit of an extension holds: it fills a field of the owner only when blank, blocks only on its
//! own fields and `GUARDS`, moves only the registers of `MOVES`, writes no row of the books in
//! `after`, and `build` checks its declarations. What the compiler enforces (only its own fields in
//! `Checks` / `ExtRow`, a field of the target in `GUARDS` / `FILLS`, a typed register in `MOVES`,
//! no method for a ledger entry in `Moves`, no raw API of the books in `after`, no computed value
//! of a document) is covered by the `compile_fail` cases of `engine/crates/engine-seal`
//! (`extension_*.rs`).

use std::sync::atomic::{AtomicUsize, Ordering};

use engine::extension::{
    Anchor, Checks, Draft, Event, ExtDecl, ExtRow, Extension, Moves, Of, Phase, Read, RegisterKey,
    States, TargetField, Values,
};
use engine::field_states::FieldState;
use engine::people::person::{Person, PersonData};
use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};
use engine::typed::{
    ByCap, CatalogFields, DocFields, DocTables, Kind, NoFields, NoTables, RegisterRecord,
};
use pretty_assertions::assert_eq;

/// The capability of the documents the tests extend.
const TEST_PAY: Capability = Capability::new("TEST_PAY");

/// What an extension of a test payment reads of it.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct PayView {
    #[field(label = "Сума", default)]
    pub amount: Amount,
}

engine::cap_kind!(
    /// A test payment through [`PayView`].
    pub TestPay = TEST_PAY, view = PayView
);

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

// ---- the extension of a card of the core: old functions and `Extension` ------------------

/// The fields the module adds to a person's card.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct BirthPlace {
    #[field(label = "Місце народження")]
    pub birth_place: Option<String>,
    #[field(label = "Місце народження (показ)")]
    pub birth_shown: Option<String>,
}

/// A row of the military record.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct MilitaryRow {
    #[field(label = "Діє з")]
    pub from: Option<Date>,
    #[field(label = "Причина зняття")]
    pub reason: Option<String>,
}

/// The tables the module adds.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct Military {
    #[table(label = "Військовий облік")]
    pub military: Vec<MilitaryRow>,
}

const UNKNOWN: &str = "невідомо";

/// The card extension: a blank place is «невідомо», a row without its date is an error, an unknown
/// place is a warning, and the displayed place is computed.
impl Extension for BirthPlace {
    type On = Of<Person>;
    type Fields = Self;
    type Tables = Military;
    const ANCHOR: Anchor = Anchor::After("firstName");

    fn declare(d: &mut ExtDecl<'_, Self>) {
        d.place(Placement::new("hr", "catalogs", 77));
    }

    fn fill(_r: &dyn PostingReads, _on: &Read<Self>, ext: &mut ExtRow<'_, Self>) -> Result<()> {
        if ext.blank_at(Self::F.birth_place) {
            ext.write(Self::F.birth_place, UNKNOWN.to_string());
        }
        Ok(())
    }

    fn check(
        _r: &dyn engine::BoundedReads,
        on: &Read<Self>,
        ext: &Draft<Self>,
        phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        match phase {
            Phase::Commit => {
                let rows = on
                    .item
                    .data
                    .get("military")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                for (i, r) in rows.iter().enumerate() {
                    if r.get("from").is_none_or(Value::is_null) {
                        out.error_in(Military::F.military, i, MilitaryRow::F.from, "вкажіть дату");
                    }
                }
            }
            Phase::Edit => {
                if ext.birth_place.as_deref() == Some(UNKNOWN) {
                    out.notice(
                        engine::notice::Notice::new(
                            engine::notice::PlatformNotice::ChoiceConditionUnmet,
                            "місце народження невідоме",
                        )
                        .at("data.birthPlace"),
                    );
                }
            }
            Phase::Withdraw => {}
        }
        Ok(())
    }

    fn states(
        _r: &dyn engine::BoundedReads,
        _on: &Read<Self>,
        _ext: &Draft<Self>,
        out: &mut States<Self>,
    ) -> Result<()> {
        out.state("birthShown", FieldState::read_only());
        Ok(())
    }

    fn values(
        _r: &dyn PostingReads,
        _on: &Read<Self>,
        ext: &Draft<Self>,
        out: &mut Values<Self>,
    ) -> Result<()> {
        out.value(
            Self::F.birth_shown,
            json!(format!(
                "м. {}",
                ext.birth_place.clone().unwrap_or_default()
            )),
        );
        Ok(())
    }
}

// ---- the extension of the documents with a capability -----------------------------------

/// The field the module adds to a test payment, after its amount.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct PayNote {
    #[field(label = "Примітка модуля")]
    pub note: Option<String>,
}

/// The module's register that the payment moves.
fn ext_register() -> RegisterDef {
    RegisterDef::balance("ext_reg", "Регістр модуля")
        .dim("note", "Примітка", None)
        .resource("amount", "Сума", ResourceKind::Amount)
}

/// The record of [`ext_register`], the type by which `MOVES` names the register.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(code = "ext_reg", label = "Регістр модуля", balance)]
pub struct ExtReg {
    #[dim(label = "Примітка")]
    pub note: String,
    #[resource(label = "Сума")]
    pub amount: Amount,
}

/// The module's movement for a payment with a note.
fn note_movement(note: &str, amount: Amount) -> RegMovement {
    RegMovement::expense("ext_reg")
        .dim("note", note)
        .amount("amount", amount)
}

/// The register of the payment's owner.
fn own_register() -> RegisterDef {
    RegisterDef::balance("own_reg", "Регістр власника")
        .dim("note", "Примітка", None)
        .resource("amount", "Сума", ResourceKind::Amount)
}

/// The test payment of the owner: one entry and a movement of its register.
fn payment() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::of("test_pay", "Тестовий платіж", "Тестові платежі")
            .field(FieldMeta::amount("amount", "Сума").required())
            .moves(&["own_reg"])
            .capability(TEST_PAY),
        move |_ctx, doc| {
            let amount = doc.header.get_amount("amount")?;
            let mut set = MovementSet::new();
            set.entry(GlEntry::new("92", "631", amount));
            set.movement(
                RegMovement::receipt("own_reg")
                    .dim("note", "власник")
                    .amount("amount", amount),
            );
            Ok(set)
        },
    )
}

impl Extension for PayNote {
    type On = ByCap<TestPay>;
    type Fields = Self;
    type Tables = NoTables;
    const ANCHOR: Anchor = Anchor::After("amount");
    const MOVES: &'static [RegisterKey] = &[RegisterKey::of::<ExtReg>()];

    fn check(
        _r: &dyn engine::BoundedReads,
        _on: &Read<Self>,
        ext: &Draft<Self>,
        phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        if phase == Phase::Edit && ext.note.is_none() {
            out.notice(
                engine::notice::Notice::new(
                    engine::notice::PlatformNotice::ChoiceConditionUnmet,
                    "без примітки",
                )
                .at("note"),
            );
        }
        Ok(())
    }

    fn contribute(
        _r: &PostingCtx<'_>,
        on: &Read<Self>,
        ext: &Draft<Self>,
        out: &mut Moves<Self>,
    ) -> Result<()> {
        if let (Some(note), Some(amount)) = (&ext.note, on.view.amount) {
            out.movement(note_movement(note, amount))?;
        }
        Ok(())
    }
}

/// The application with the extensions.
fn app() -> TestApp {
    TestApp::builder()
        .module(As("own_test", |m| {
            m.register(own_register());
            m.document(payment());
        }))
        .module(As("ext_test", |m| {
            m.register(ext_register());
            m.extend::<BirthPlace>().extend::<PayNote>();
        }))
        .build()
}

/// A JSON without what differs between two runs (ids, stamps, versions of the authors).
fn stable(v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.iter()
                .filter(|(k, _)| {
                    !matches!(
                        k.as_str(),
                        "id" | "createdAt"
                            | "updatedAt"
                            | "createdBy"
                            | "updatedBy"
                            | "org"
                            | "org$"
                            | "recorder"
                            | "recorderId"
                            | "number"
                    )
                })
                .map(|(k, v)| (k.clone(), stable(v)))
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(stable).collect()),
        Value::String(_) | Value::Null | Value::Bool(_) | Value::Number(_) => v.clone(),
    }
}

/// What one application answers: the metadata of the two targets and of the menu, then a
/// sequence of calls on a card and a payment.
fn run(mut t: TestApp) -> Vec<Value> {
    let mut out = Vec::new();
    let types = t.ok("meta.catalogTypes", json!({}));
    let person = types
        .as_array()
        .and_then(|a| a.iter().find(|c| c["code"] == "person"))
        .cloned()
        .expect("person");
    out.push(person);
    let docs = t.ok("meta.documentTypes", json!({}));
    let pay = docs
        .as_array()
        .and_then(|a| a.iter().find(|c| c["code"] == "test_pay"))
        .cloned()
        .expect("test_pay");
    out.push(pay);
    out.push(t.ok("meta.sections", json!({"all": true})));
    let card = |military: Value, place: Option<&str>| {
        let mut data = json!({"lastName": "Петренко", "firstName": "Петро", "noRnokpp": true,
                              "passport": "123456789", "military": military});
        if let Some(p) = place {
            data["birthPlace"] = json!(p);
        }
        json!({"type": "person", "item": {"name": "Петренко Петро Петрович", "data": data}})
    };
    // The rule: a row without a date.
    let e = t
        .call("catalog.save", card(json!([{"reason": "x"}]), Some("Київ")))
        .unwrap_err();
    out.push(json!({"code": e.code, "message": e.message, "data": e.data}));
    // The normalization and the warning, the computed value.
    let saved = t.ok("catalog.save", card(json!([]), None));
    out.push(stable(&saved));
    let id = saved["id"].as_str().expect("id").to_string();
    out.push(stable(
        &t.ok("catalog.get", json!({"type": "person", "id": id})),
    ));
    // The payment: the field, the warning, the movement.
    let org = t.org("ТОВ «Тест»");
    let doc = t.doc_json(
        "test_pay",
        org,
        "2026-03-02",
        json!({"amount": "10.00"}),
        json!({}),
    );
    let draft = t.save_doc(doc, false);
    out.push(stable(&draft));
    let doc = t.doc_json(
        "test_pay",
        org,
        "2026-03-03",
        json!({"amount": "25.00", "note": "Внесок"}),
        json!({}),
    );
    let posted = t.save_doc(doc, true);
    out.push(stable(&posted));
    let rows: Vec<Value> = t.read(|ctx| {
        let mut rows = Vec::new();
        for register in ["ext_reg", "own_reg"] {
            for m in ctx.movements(&MovementQuery::new(register, org))? {
                rows.push(
                    json!({"register": register, "source": m.source, "line": m.line_no,
                                 "note": m.row.dim("note"),
                                 "amount": m.row.amount("amount")?.to_string()}),
                );
            }
        }
        Ok(rows)
    });
    out.push(json!(rows));
    out
}

#[test]
fn a_module_on_extensions_gives_its_fields_hooks_and_movements() {
    // (the old functions of the registration it replaced are gone: what they gave is asserted
    // directly)
    let new = run(app());
    // What is compared is there: the fields after `firstName`, the table, the placement, the rule,
    // the normalization, the warning, the computed value, the field, the movement.
    let all = serde_json::to_string(&new).expect("json");
    for needle in [
        r#""name":"firstName""#,
        r#""name":"birthPlace""#,
        r#""name":"military""#,
        r#""order":77"#,
        "data.military[0].from",
        "місце народження невідоме",
        r#""birthShown":"м. невідомо""#,
        "без примітки",
        r#""name":"note""#,
        r#""code":"ext_reg""#,
    ] {
        assert!(all.contains(needle), "{needle}");
    }
    let fields: Vec<&str> = new[0]["fields"]
        .as_array()
        .expect("fields")
        .iter()
        .filter_map(|f| f["name"].as_str())
        .collect();
    let at = fields
        .iter()
        .position(|f| *f == "firstName")
        .expect("firstName");
    assert_eq!(fields.get(at + 1), Some(&"birthPlace"));
    // The module's movement is there, before the owner's (line 1; the owner's is line 2), in the
    // place it has when the owner writes it through a port.
    assert_eq!(
        new.last().cloned(),
        Some(json!([
            {"register": "ext_reg", "source": "primary", "line": 1, "note": "Внесок", "amount": "25.00"},
            {"register": "own_reg", "source": "primary", "line": 2, "note": "власник", "amount": "25.00"},
        ]))
    );
}

#[test]
fn the_registry_lists_who_extends_what() {
    let t = app();
    let list: Vec<(String, String, String)> = t
        .app
        .extensions()
        .iter()
        .map(|e| {
            (
                e.short_name().to_string(),
                e.module.clone(),
                e.target.to_string(),
            )
        })
        .collect();
    assert_eq!(
        list,
        vec![
            // The core's own come first: the areas `tax_profile` and `policy` on the organization
            // card, in their registration order.
            (
                "TaxStatusOnCard".to_string(),
                "engine".to_string(),
                "довідник «organization»".to_string()
            ),
            (
                "TypicalPolicyOfNew".to_string(),
                "engine".to_string(),
                "довідник «organization»".to_string()
            ),
            (
                "BirthPlace".to_string(),
                "ext_test".to_string(),
                "довідник «person»".to_string()
            ),
            (
                "PayNote".to_string(),
                "ext_test".to_string(),
                "документи з можливістю TEST_PAY".to_string()
            ),
        ]
    );
}

// ---- the limits -------------------------------------------------------------------------

/// Names a person's passport in `FILLS` (an owner's field that an extension computes on read) and
/// implements only `fill` (it has no fields of its own to fill).
struct FillsPassport;

impl Extension for FillsPassport {
    type On = Of<Person>;
    type Fields = NoFields;
    type Tables = NoTables;
    const FILLS: &'static [TargetField<Of<Person>>] = &[TargetField::owner(PersonData::F.passport)];

    fn fill(_r: &dyn PostingReads, _on: &Read<Self>, _ext: &mut ExtRow<'_, Self>) -> Result<()> {
        Ok(())
    }
}

fn person(t: &mut TestApp, passport: Option<&str>) -> std::result::Result<Value, String> {
    let mut data = json!({"lastName": "Іваненко", "firstName": "Іван", "noRnokpp": true});
    if let Some(p) = passport {
        data["passport"] = json!(p);
    }
    t.call(
        "catalog.save",
        json!({"type": "person", "item": {"name": "Іваненко Іван", "data": data}}),
    )
    .map_err(|e| format!("{} {}", e.code, e.message))
}

/// Blocks a card on owner fields: its guard (`passport`) and, wrongly, `phone`.
struct GuardsPassport;

impl Extension for GuardsPassport {
    type On = Of<Person>;
    type Fields = NoFields;
    type Tables = NoTables;
    const GUARDS: &'static [TargetField<Of<Person>>] =
        &[TargetField::owner(PersonData::F.passport)];

    fn check(
        _r: &dyn engine::BoundedReads,
        on: &Read<Self>,
        _ext: &Draft<Self>,
        phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        if phase != Phase::Commit {
            return Ok(());
        }
        if on.data.passport.as_deref() == Some("ЗЗ000000") {
            out.error_on(PersonData::F.passport, "паспорт заборонено модулем");
        }
        if on.data.passport.as_deref() == Some("ТТ000000") {
            out.error_on(PersonData::F.phone, "телефон — не поле модуля");
        }
        Ok(())
    }
}

#[test]
fn an_extension_blocks_only_on_its_fields_and_guards() {
    let mut t = TestApp::builder()
        .module(As("ext_test", |m| {
            m.extend::<GuardsPassport>();
        }))
        .build();
    let e = person(&mut t, Some("ЗЗ000000")).unwrap_err();
    assert!(
        e.starts_with("1001") && e.contains("паспорт заборонено"),
        "{e}"
    );
    let e = person(&mut t, Some("ТТ000000")).unwrap_err();
    assert!(
        !e.starts_with("1001") && e.contains("GuardsPassport") && e.contains("GUARDS"),
        "{e}"
    );
    assert!(person(&mut t, Some("КК000001")).is_ok());
}

/// Moves a register of its module that it did not name in `MOVES`.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct WrongMove {
    #[field(label = "Примітка модуля")]
    pub note: Option<String>,
}

impl Extension for WrongMove {
    type On = ByCap<TestPay>;
    type Fields = Self;
    type Tables = NoTables;
    const MOVES: &'static [RegisterKey] = &[RegisterKey::of::<ExtReg>()];

    fn contribute(
        _r: &PostingCtx<'_>,
        on: &Read<Self>,
        _ext: &Draft<Self>,
        out: &mut Moves<Self>,
    ) -> Result<()> {
        let amount = on.view.amount.unwrap_or(Amount::ZERO);
        out.movement(
            RegMovement::expense("other_reg")
                .dim("note", "x")
                .amount("amount", amount),
        )?;
        Ok(())
    }
}

#[test]
fn contribute_moves_only_the_registers_of_moves() {
    let mut t = TestApp::builder()
        .module(As("own_test", |m| {
            m.register(own_register());
            m.document(payment());
        }))
        .module(As("ext_test", |m| {
            m.register(ext_register());
            m.register(
                RegisterDef::balance("other_reg", "Інший регістр модуля")
                    .dim("note", "Примітка", None)
                    .resource("amount", "Сума", ResourceKind::Amount),
            );
            m.extend::<WrongMove>();
        }))
        .build();
    let org = t.org("ТОВ «Тест»");
    let doc = t.doc_json(
        "test_pay",
        org,
        "2026-03-03",
        json!({"amount": "5.00"}),
        json!({}),
    );
    let e = t
        .call("doc.save", json!({"doc": doc, "post": true}))
        .unwrap_err();
    assert!(
        e.message.contains("WrongMove") && e.message.contains("MOVES"),
        "{e:?}"
    );
}

/// Counts its events and, on `Posted`, writes a row of the books (by posting another payment).
struct AfterEvents;

static EVENTS: AtomicUsize = AtomicUsize::new(0);
static WRITE_BOOKS: AtomicUsize = AtomicUsize::new(0);

impl Extension for AfterEvents {
    type On = ByCap<TestPay>;
    type Fields = NoFields;
    type Tables = NoTables;

    fn after(tx: &mut WriteCtx<'_>, on: &Read<Self>, _ext: &Draft<Self>, e: Event) -> Result<()> {
        EVENTS.fetch_add(1, Ordering::SeqCst);
        if e == Event::Posted && WRITE_BOOKS.load(Ordering::SeqCst) > 0 {
            WRITE_BOOKS.store(0, Ordering::SeqCst);
            let mut copy = on.doc.clone();
            copy.id = Id::new();
            copy.number = String::new();
            tx.save_document(copy, true)?;
        }
        Ok(())
    }
}

#[test]
fn after_runs_on_the_events_and_writes_no_row_of_the_books() {
    let mut t = TestApp::builder()
        .module(As("own_test", |m| {
            m.register(own_register());
            m.document(payment());
        }))
        .module(As("ext_test", |m| {
            m.extend::<AfterEvents>();
        }))
        .build();
    let org = t.org("ТОВ «Тест»");
    let before = EVENTS.load(Ordering::SeqCst);
    let doc = t.doc_json(
        "test_pay",
        org,
        "2026-03-03",
        json!({"amount": "5.00"}),
        json!({}),
    );
    let saved = t.save_doc(doc.clone(), true);
    let id = saved["id"].as_str().expect("id").to_string();
    t.ok("doc.unpost", json!({"id": id}));
    assert_eq!(
        EVENTS.load(Ordering::SeqCst) - before,
        2,
        "Posted, Unposted"
    );
    // A posting inside `after` writes entries in the scope of the extension: refused.
    WRITE_BOOKS.store(1, Ordering::SeqCst);
    let e = t
        .call("doc.save", json!({"doc": doc, "post": true}))
        .unwrap_err();
    assert!(
        e.code == 1008 && e.message.contains("AfterEvents") && e.message.contains("(gl)"),
        "{e:?}"
    );
}

/// GUARDS, FILLS and MOVES that do not resolve: their types exist (a field of an unregistered card
/// extension, an unregistered register record), so the compiler lets them through and `build`
/// rejects them (D05).
struct BadNames;

/// A person card extension that no module registers, so its fields are not on the card.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct NotRegistered {
    #[field(label = "Немає такого")]
    pub no_such_field: Option<String>,
    #[field(label = "Немає й такого")]
    pub no_such_too: Option<String>,
}

impl Extension for NotRegistered {
    type On = Of<Person>;
    type Fields = Self;
    type Tables = NoTables;
}

/// A register no module registers.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(code = "no_reg", label = "Немає регістру", balance)]
pub struct NoReg {
    #[dim(label = "Примітка")]
    pub note: String,
    #[resource(label = "Сума")]
    pub amount: Amount,
}

impl Extension for BadNames {
    type On = Of<Person>;
    type Fields = NoFields;
    type Tables = NoTables;
    const GUARDS: &'static [TargetField<Of<Person>>] =
        &[TargetField::extension::<NotRegistered, _>(
            NotRegistered::F.no_such_field,
        )];
    const FILLS: &'static [TargetField<Of<Person>>] =
        &[TargetField::extension::<NotRegistered, _>(
            NotRegistered::F.no_such_too,
        )];
    const MOVES: &'static [RegisterKey] = &[RegisterKey::of::<NoReg>()];
}

#[test]
fn build_checks_the_declarations_of_an_extension() {
    let err = |b: engine::testing::TestAppBuilder| match std::panic::catch_unwind(
        std::panic::AssertUnwindSafe(|| b.build()),
    ) {
        Ok(_) => String::new(),
        Err(p) => p
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_default(),
    };
    let text = err(TestApp::builder().module(As("ext_test", |m| {
        m.extend::<BadNames>();
    })));
    for needle in ["D05", "noSuchField", "noSuchToo", "no_reg"] {
        assert!(text.contains(needle), "{needle}: {text}");
    }
    // A field the card has already (once the test of the old `catalog_extension`).
    let text = err(TestApp::builder().module(As("ext_test", |m| {
        m.extend::<ClashingRnokpp>();
    })));
    assert!(
        text.contains("ext_test") && text.contains("rnokpp"),
        "{text}"
    );
    // The same extension twice gives D02.
    let text = err(TestApp::builder().module(As("ext_test", |m| {
        m.extend::<FillsPassport>().extend::<FillsPassport>();
    })));
    assert!(
        text.contains("D02") && text.contains("FillsPassport"),
        "{text}"
    );
    // Two extensions that fill one field of one type give D02.
    struct FillsToo;
    impl Extension for FillsToo {
        type On = Of<Person>;
        type Fields = NoFields;
        type Tables = NoTables;
        const FILLS: &'static [TargetField<Of<Person>>] =
            &[TargetField::owner(PersonData::F.passport)];
    }
    let text = err(TestApp::builder().module(As("ext_test", |m| {
        m.extend::<FillsPassport>().extend::<FillsToo>();
    })));
    assert!(
        text.contains("D02") && text.contains("passport") && text.contains("FillsToo"),
        "{text}"
    );
    // Another module's register in MOVES gives D06.
    struct ForeignMoves;
    impl Extension for ForeignMoves {
        type On = ByCap<TestPay>;
        type Fields = NoFields;
        type Tables = NoTables;
        const MOVES: &'static [RegisterKey] = &[RegisterKey::of::<ExtReg>()];
    }
    let text = err(TestApp::builder()
        .module(As("own_test", |m| {
            m.register(own_register());
            m.document(payment());
            m.register(ext_register());
        }))
        .module(As("ext_test", |m| {
            m.extend::<ForeignMoves>();
        })));
    assert!(text.contains("D06") && text.contains("ext_reg"), "{text}");
    // An extension of its own module's catalog gives D06 (only the core extends its own cards, one
    // area extending another: an organization's tax status and typical policy).
    let text = err(TestApp::builder().module(As("ext_test", |m| {
        m.catalog(
            CatalogTypeMeta::of(OwnShelf::CODE, "Своя полиця", "Свої полиці")
                .data_of::<ShelfData>(),
        );
        m.extend::<ExtendsOwnShelf>();
    })));
    assert!(
        text.contains("D06") && text.contains("ExtendsOwnShelf") && text.contains("t_ext_shelf"),
        "{text}"
    );
    let core: Vec<&str> = TestApp::new()
        .app
        .extensions()
        .iter()
        .filter(|e| e.module == "engine")
        .map(|e| e.short_name())
        .collect();
    assert_eq!(core, ["TaxStatusOnCard", "TypicalPolicyOfNew"]);
}

engine::catalog_kind!(OwnShelf = "t_ext_shelf");

/// A field that a person's card already has.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ClashingRnokpp {
    #[field(label = "РНОКПП")]
    pub rnokpp: Option<String>,
}

impl Extension for ClashingRnokpp {
    type On = Of<Person>;
    type Fields = Self;
    type Tables = NoTables;
}

/// The data of a catalog of the test module.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct ShelfData {
    #[field(label = "Місткість")]
    pub capacity: Option<Qty>,
}

engine::typed_catalog!(OwnShelf => ShelfData);

/// Extends a catalog of its own module.
struct ExtendsOwnShelf;

impl Extension for ExtendsOwnShelf {
    type On = Of<OwnShelf>;
    type Fields = NoFields;
    type Tables = NoTables;
}

#[test]
fn a_hook_not_implemented_is_skipped_after_its_first_call() {
    // `FillsPassport` implements only `fill`: its `check`, `states` and `values` run once (the
    // default marks itself) and are not called again, and the card reads the same.
    let mut t = TestApp::builder()
        .module(As("ext_test", |m| {
            m.extend::<FillsPassport>();
        }))
        .build();
    let a = person(&mut t, Some("КК000002")).expect("saved");
    let id = a["id"].as_str().expect("id").to_string();
    for _ in 0..3 {
        let got = t.ok("catalog.get", json!({"type": "person", "id": id}));
        assert_eq!(got["data"]["passport"], json!("КК000002"));
    }
}

/// Sets a state of a field of a person in `states` and counts its calls: the states of a card serve
/// its form only; otherwise a view such as that of an asset in operation or of an item's kind of
/// activity would run on every row of `catalog.list` and twice on `catalog.get`.
struct StatesOnly;

static VIEWS: AtomicUsize = AtomicUsize::new(0);

impl Extension for StatesOnly {
    type On = Of<Person>;
    type Fields = NoFields;
    type Tables = NoTables;

    fn states(
        _r: &dyn engine::BoundedReads,
        _on: &Read<Self>,
        _ext: &Draft<Self>,
        out: &mut States<Self>,
    ) -> Result<()> {
        VIEWS.fetch_add(1, Ordering::SeqCst);
        out.state("phone", FieldState::read_only());
        Ok(())
    }
}

#[test]
fn the_states_of_a_card_run_only_for_its_form() {
    let mut t = TestApp::builder()
        .module(As("ext_test", |m| {
            m.extend::<StatesOnly>();
        }))
        .build();
    let mut ids = Vec::new();
    for p in ["КК000011", "КК000012", "КК000013"] {
        let v = person(&mut t, Some(p)).expect("saved");
        ids.push(v["id"].as_str().expect("id").to_string());
    }
    VIEWS.store(0, Ordering::SeqCst);
    let list = t.ok("catalog.list", json!({"type": "person"}));
    assert_eq!(list["items"].as_array().map(Vec::len), Some(3));
    assert_eq!(
        VIEWS.load(Ordering::SeqCst),
        0,
        "a list shows no field states"
    );
    let got = t.ok("catalog.get", json!({"type": "person", "id": ids[0]}));
    assert_eq!(
        VIEWS.load(Ordering::SeqCst),
        1,
        "the states once, for the form of the card"
    );
    assert_eq!(
        got["fieldStates"]["phone"]["readOnly"],
        json!(true),
        "{got}"
    );
}
