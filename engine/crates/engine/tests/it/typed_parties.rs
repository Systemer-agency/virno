//! The parties of a document as data: `#[field(party(role = …, settles | extra))]` of a structure
//! and of the variants of an operation, the label of a field from its role, the role of the layout
//! `COUNTERPARTY` from the deal party (the references are never read by their names), and what
//! `App::build` rejects.

use engine::kinds::{Counterparty, Employee};
use engine::meta::{FieldMeta, FieldRole, PartyMeta, PartyRole, PartySide};
use engine::prelude::*;
use engine::testing::FnDocument;
use engine::typed::*;
use pretty_assertions::assert_eq;

/// A role a module declares itself (an open set: the kernel does not know it).
const CARRIER: PartyRole = PartyRole::new(
    "CARRIER",
    "Перевізник",
    "ЦКУ, ст. 909 (договір перевезення вантажу)",
);

#[derive(DocFields, Debug, Clone, PartialEq)]
struct Sale {
    /// the label is the label of the role
    #[field(party(role = BUYER, settles))]
    counterparty: Ref<Counterparty>,
    /// an existing label is kept
    #[field(label = "Перевізник вантажу", party(role = self::CARRIER, extra))]
    carrier: Option<Ref<Counterparty>>,
    #[field(label = "Відповідальний")]
    responsible: Option<Ref<Employee>>,
}

#[test]
fn a_party_of_a_structure_has_its_role_and_its_label() {
    let f = Sale::field_metas();
    assert_eq!(f[0].label, "Покупець");
    assert_eq!(Sale::F.counterparty.label(), "Покупець");
    assert_eq!(f[0].party, Some(PartyMeta::of(PartyRole::BUYER).settles()));
    let p = f[0].party.as_ref().unwrap();
    assert_eq!(
        (p.role.as_deref(), p.side),
        (Some("BUYER"), Some(PartySide::Customer))
    );
    assert_eq!(f[1].label, "Перевізник вантажу");
    assert_eq!(f[1].party, Some(PartyMeta::of(CARRIER).extra()));
    assert_eq!(f[2].party, None);
}

#[derive(DocOperation, Debug, Clone, PartialEq)]
enum PayOp {
    #[op(code = "SUPPLIER_PAYMENT", label = "Оплата постачальнику")]
    SupplierPayment {
        #[field(label = "Контрагент", party(role = SUPPLIER, settles))]
        counterparty: Ref<Counterparty>,
    },
    #[op(code = "CUSTOMER_REFUND", label = "Повернення покупцю")]
    CustomerRefund {
        #[field(party(role = BUYER, settles))]
        counterparty: Ref<Counterparty>,
    },
    /// the field without a role in this operation
    #[op(code = "OTHER", label = "Інше")]
    Other {
        counterparty: Option<Ref<Counterparty>>,
    },
    #[op(code = "SALARY", label = "Зарплата")]
    Salary {
        #[field(party(role = EMPLOYEE))]
        employee: Ref<Employee>,
    },
}

#[derive(DocFields, Debug, Clone, PartialEq)]
struct Payment {
    #[field(label = "Вид операції", op)]
    operation: PayOp,
}

#[test]
fn the_role_of_a_field_of_several_operations_follows_the_operation() {
    let f = Payment::field_metas();
    let cp = f.iter().find(|f| f.name == "counterparty").unwrap();
    assert_eq!(cp.label, "Контрагент");
    assert_eq!(
        cp.party,
        Some(
            PartyMeta::by_operation("operation")
                .on("SUPPLIER_PAYMENT", PartyRole::SUPPLIER)
                .on("CUSTOMER_REFUND", PartyRole::BUYER)
                .settles()
        )
    );
    let p = cp.party.as_ref().unwrap();
    assert_eq!(p.role_code(Some("CUSTOMER_REFUND")), Some("BUYER"));
    assert_eq!(p.role_code(Some("OTHER")), None);
    // A field whose first declaration has a role takes the label of the role by default.
    let emp = f.iter().find(|f| f.name == "employee").unwrap();
    assert_eq!(emp.label, "Працівник");
    assert_eq!(
        emp.party,
        Some(PartyMeta::by_operation("operation").on("SALARY", PartyRole::EMPLOYEE))
    );
}

struct Probe(fn(&mut ModuleBuilder<'_>));

impl Module for Probe {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("probe", "probe")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        (self.0)(m)
    }
}

fn build(register: fn(&mut ModuleBuilder<'_>)) -> std::result::Result<App, String> {
    AppBuilder::new()
        .platform(engine::EngineModule)
        .module(Probe(register))
        .db_path(":memory:")
        .build()
        .map_err(|e| e.to_string())
}

fn doc(code: &str, fields: Vec<FieldMeta>) -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new(code, "Проба", "Проби", "").fields(fields),
        |_ctx, _doc| Ok(MovementSet::new()),
    )
}

#[test]
fn the_deal_party_is_the_declared_one() {
    let app = build(|app| {
        app.document(doc(
            "probe_marked",
            vec![
                FieldMeta::reference("customs", "Митниця", "counterparty")
                    .party(PartyMeta::of(PartyRole::CUSTOMS).settles()),
                FieldMeta::reference("counterparty", "Брокер", "counterparty")
                    .party(PartyMeta::default().extra()),
            ],
        ));
        app.document(doc(
            "probe_plain",
            vec![
                FieldMeta::reference("counterparty", "Покупець", "counterparty"),
                FieldMeta::reference("employee", "Працівник", "employee"),
                FieldMeta::reference("item", "Номенклатура", "item"),
            ],
        ));
    })
    .unwrap();
    let marked = app.document_meta("probe_marked").unwrap();
    // The declared deal party is the counterparty of the layout; `counterparty` is an extra one.
    assert_eq!(marked.fields[0].role, Some(FieldRole::Counterparty));
    assert_eq!(marked.fields[1].role, None);
    let extra = marked.fields[1].party.as_ref().unwrap();
    assert!(extra.extra && !extra.settles && extra.role.is_none());
    assert_eq!(
        engine::document::party::deal_field_of(&app, "probe_marked"),
        Some("customs")
    );
    // There is no fallback by name: a field that declares no party is not a party, and the type has
    // no deal party.
    let plain = app.document_meta("probe_plain").unwrap();
    assert!(plain.fields.iter().all(|f| f.party.is_none()));
    assert_eq!(plain.fields[0].role, None);
    assert_eq!(
        engine::document::party::deal_field_of(&app, "probe_plain"),
        None
    );
    // The registry: the roles of the kernel and of the modules.
    assert_eq!(app.party_role("CUSTOMS").map(|r| r.label), Some("Митниця"));
    assert!(app.party_role("SELLER").is_none());
}

#[test]
fn a_wrong_declaration_of_a_party_is_an_error_of_the_build() {
    let e = build(|app| {
        app.document(doc(
            "probe_two",
            vec![
                FieldMeta::reference("counterparty", "Покупець", "counterparty")
                    .party(PartyMeta::of(PartyRole::BUYER).settles()),
                FieldMeta::reference("lessor", "Орендодавець", "counterparty")
                    .party(PartyMeta::of(PartyRole::LESSOR).settles()),
            ],
        ));
    })
    .err()
    .unwrap();
    assert!(e.contains("two deal parties (`settles`)"), "{e}");
    let e = build(|app| {
        const TWIN: PartyRole = PartyRole::new("BUYER", "Замовник", "ЦКУ");
        app.document(doc(
            "probe_twin",
            vec![
                FieldMeta::reference("counterparty", "Замовник", "counterparty")
                    .party(PartyMeta::of(TWIN).settles()),
            ],
        ));
    })
    .err()
    .unwrap();
    assert!(
        e.contains("the party role `BUYER` is declared twice"),
        "{e}"
    );
    let e = build(|app| {
        app.document(doc(
            "probe_op",
            vec![
                FieldMeta::enumeration("operation", "Вид операції", &[("SALE", "Продаж")]),
                FieldMeta::reference("counterparty", "Контрагент", "counterparty").party(
                    PartyMeta::by_operation("operation")
                        .on("RETURN", PartyRole::BUYER)
                        .settles(),
                ),
            ],
        ));
    })
    .err()
    .unwrap();
    assert!(e.contains("the role of the operation `RETURN`"), "{e}");
}

/// A row party's role set by a field of the same row (`PartyMeta::by_row_field`): the counterparty
/// in a «Розрахунки» row of «Введення залишків» is the buyer or the supplier according to the side
/// of the row. The role appears in `<field>$role` of every row, in `parties` and in
/// `doc.list {party, partyRole}`.
#[test]
fn the_role_of_a_party_of_a_row_follows_a_field_of_the_row() {
    const SIDES: &[(&str, &str)] = &[("CUSTOMER", "Покупець"), ("SUPPLIER", "Постачальник")];
    let mut t = engine::testing::TestApp::builder()
        .configure(|m| {
            m.document(FnDocument::new(
                DocumentTypeMeta::new("test_opening", "Залишки", "Залишки", "test").table(
                    engine::meta::TableMeta::new(
                        "settlements",
                        "Розрахунки",
                        vec![
                            FieldMeta::enumeration("side", "Сторона", SIDES),
                            FieldMeta::reference("counterparty", "Контрагент", "counterparty")
                                .party(
                                    PartyMeta::by_row_field("side")
                                        .on("CUSTOMER", PartyRole::BUYER)
                                        .on("SUPPLIER", PartyRole::SUPPLIER)
                                        .settles(),
                                ),
                        ],
                    ),
                ),
                |_ctx, _doc| Ok(MovementSet::new()),
            ));
        })
        .build();
    let org = t.org("ТОВ «Проба»");
    let (a, b) = (t.counterparty("Альфа"), t.counterparty("Бета"));
    let doc = t.doc_json(
        "test_opening",
        org,
        "2026-01-01",
        json!({}),
        json!({"settlements": [
            {"side": "CUSTOMER", "counterparty": a},
            {"side": "SUPPLIER", "counterparty": b},
            {"counterparty": a},
        ]}),
    );
    let saved = t.save_doc(doc, false);
    let rows = &saved["tables"]["settlements"];
    assert_eq!(rows[0]["counterparty$role"], json!("BUYER"));
    assert_eq!(rows[0]["counterparty$role$"], json!("Покупець"));
    assert_eq!(rows[1]["counterparty$role"], json!("SUPPLIER"));
    // A row without its side has no role yet.
    assert_eq!(rows[2]["counterparty$role"], Value::Null);
    let roles: Vec<Value> = saved["parties"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| json!([p["row"], p["role"]]))
        .collect();
    assert_eq!(
        roles,
        vec![
            json!([0, "BUYER"]),
            json!([1, "SUPPLIER"]),
            json!([2, null])
        ]
    );
    // In the journal, the role condition applies to the same row.
    let found = |t: &mut engine::testing::TestApp, party: Id, role: &str| -> usize {
        t.ok(
            "doc.list",
            json!({"types": ["test_opening"], "party": party, "partyRole": role}),
        )["items"]
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!(found(&mut t, a, "BUYER"), 1);
    assert_eq!(found(&mut t, b, "SUPPLIER"), 1);
    assert_eq!(found(&mut t, b, "BUYER"), 0);
    assert_eq!(found(&mut t, a, "SUPPLIER"), 0);
}

#[test]
fn a_role_by_a_field_of_the_row_needs_the_field_in_the_row() {
    let err = build(|app| {
        app.document(FnDocument::new(
            DocumentTypeMeta::new("test_bad", "Проба", "Проби", "test")
                .field(FieldMeta::string("side", "Сторона"))
                .table(engine::meta::TableMeta::new(
                    "rows",
                    "Рядки",
                    vec![
                        FieldMeta::reference("counterparty", "Контрагент", "counterparty").party(
                            PartyMeta::by_row_field("side").on("CUSTOMER", PartyRole::BUYER),
                        ),
                    ],
                )),
            |_ctx, _doc| Ok(MovementSet::new()),
        ));
    })
    .err()
    .unwrap();
    assert!(
        err.contains("the role follows the field `side`, which its form does not have"),
        "{err}"
    );
}

/// The type of a test invoice, which determines the role of its recipient.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
enum InvoiceType {
    #[value(code = "02", label = "Неплатнику")]
    NonPayer,
    #[value(code = "14", label = "Послуги нерезидента")]
    Nonresident,
    #[value(code = "13", label = "Власне використання")]
    OwnUse,
}

/// The recipient's role by type: the buyer (also for a blank type), the supplier for type 14, none
/// when the payer itself is the recipient.
fn recipient(t: Option<InvoiceType>) -> Option<PartyRole> {
    match t {
        None | Some(InvoiceType::NonPayer) => Some(PartyRole::BUYER),
        Some(InvoiceType::Nonresident) => Some(PartyRole::SUPPLIER),
        Some(InvoiceType::OwnUse) => None,
    }
}

#[derive(DocFields, Debug, Clone, PartialEq)]
struct Invoice {
    #[field(
        label = "Отримувач (покупець)",
        party(by = Self::F.reason_type, roles = recipient, settles)
    )]
    counterparty: Option<Ref<Counterparty>>,
    #[field(label = "Тип причини")]
    reason_type: Option<InvoiceType>,
}

/// The role set by the value of any enumeration field of the header (`PartyMeta::by_value`,
/// `party(by = …, roles = …)`): `roleByOperation` is keyed by the codes of the offered values and
/// the blank one (`""`), and the field keeps its label. The role of the instance, `parties` and
/// `doc.list {partyRole}` behave as for a role set by the operation.
#[test]
fn the_role_of_a_party_follows_a_value_of_a_field_of_the_header() {
    let f = Invoice::field_metas();
    assert_eq!(f[0].label, "Отримувач (покупець)");
    let p = f[0].party.as_ref().unwrap();
    assert_eq!(
        serde_json::to_value(p).unwrap(),
        json!({"role": null, "roleByOperation": {"": "BUYER", "02": "BUYER", "14": "SUPPLIER"}, "side": null, "settles": true, "extra": false})
    );
    assert_eq!(p.operation_field.as_deref(), Some("reasonType"));
    assert_eq!(p.role_code(None), Some("BUYER"));
    assert_eq!(p.role_code(Some("13")), None);
    let mut t = engine::testing::TestApp::builder()
        .configure(|m| {
            m.document(FnDocument::new(
                DocumentTypeMeta::new("test_invoice", "ПН", "ПН", "test")
                    .fields(Invoice::field_metas()),
                |_ctx, _doc| Ok(MovementSet::new()),
            ));
        })
        .build();
    let org = t.org("ТОВ «Проба»");
    let (a, b, c) = (
        t.counterparty("Альфа"),
        t.counterparty("Бета"),
        t.counterparty("Гамма"),
    );
    let role = |t: &mut engine::testing::TestApp, header: Value| {
        let doc = t.doc_json("test_invoice", org, "2026-01-01", header, json!({}));
        let saved = t.save_doc(doc, false);
        (
            saved["header"]["counterparty$role"].clone(),
            saved["header"]["counterparty$role$"].clone(),
        )
    };
    assert_eq!(
        role(&mut t, json!({"counterparty": a})),
        (json!("BUYER"), json!("Покупець"))
    );
    assert_eq!(
        role(&mut t, json!({"counterparty": b, "reasonType": "14"})),
        (json!("SUPPLIER"), json!("Постачальник"))
    );
    assert_eq!(
        role(&mut t, json!({"counterparty": c, "reasonType": "13"})).0,
        Value::Null
    );
    let found = |t: &mut engine::testing::TestApp, party: Id, role: &str| -> usize {
        t.ok(
            "doc.list",
            json!({"types": ["test_invoice"], "party": party, "partyRole": role}),
        )["items"]
            .as_array()
            .unwrap()
            .len()
    };
    // A blank type also gives the buyer.
    assert_eq!(found(&mut t, a, "BUYER"), 1);
    assert_eq!(found(&mut t, b, "SUPPLIER"), 1);
    assert_eq!(found(&mut t, b, "BUYER"), 0);
    assert_eq!(found(&mut t, c, "BUYER"), 0);
}

/// The type of an adjustment of a test invoice: the role of its recipient follows the type of the
/// invoice it refers to (`PartyMeta::via`, `party(via = …, by = …, roles = …)`).
fn adjustment_meta(via: &str) -> DocumentTypeMeta {
    DocumentTypeMeta::new("test_adjustment", "РК", "РК", "test")
        .field(
            FieldMeta::reference("invoice", "ПН", "test_invoice")
                .link(engine::links::LinkKind::Corrects),
        )
        .field(
            FieldMeta::reference("counterparty", "Отримувач (покупець)", "counterparty").party(
                PartyMeta::by_value(Invoice::F.reason_type, recipient)
                    .via(via)
                    .settles(),
            ),
        )
}

/// The role set by a field value of the document that a header reference points to (the recipient
/// of «Розрахунок коригування», by the type of the reason of the tax invoice it adjusts): the same
/// `roleByOperation` as on the invoice, with the role of the instance read from the referenced
/// invoice (`<field>$role`, `doc.list {partyRole}`). A blank reference gives no role; a reference
/// that is not a header reference to a document type is a build error.
#[test]
fn the_role_of_a_party_follows_a_value_of_the_referenced_document() {
    let p = adjustment_meta("invoice").fields[1].party.clone().unwrap();
    assert_eq!(
        serde_json::to_value(&p).unwrap(),
        json!({"role": null, "roleByOperation": {"": "BUYER", "02": "BUYER", "14": "SUPPLIER"}, "side": null, "settles": true, "extra": false})
    );
    let mut t = engine::testing::TestApp::builder()
        .configure(|m| {
            m.document(FnDocument::new(
                DocumentTypeMeta::new("test_invoice", "ПН", "ПН", "test")
                    .fields(Invoice::field_metas()),
                |_ctx, _doc| Ok(MovementSet::new()),
            ));
            m.document(FnDocument::new(adjustment_meta("invoice"), |_ctx, _doc| {
                Ok(MovementSet::new())
            }));
        })
        .build();
    let org = t.org("ТОВ «Проба»");
    let (a, b, c) = (
        t.counterparty("Альфа"),
        t.counterparty("Бета"),
        t.counterparty("Гамма"),
    );
    let invoice = |t: &mut engine::testing::TestApp, header: Value| -> Value {
        let doc = t.doc_json("test_invoice", org, "2026-01-01", header, json!({}));
        t.save_doc(doc, false)["id"].clone()
    };
    let (ia, ib, ic) = (
        invoice(&mut t, json!({"counterparty": a})),
        invoice(&mut t, json!({"counterparty": b, "reasonType": "14"})),
        invoice(&mut t, json!({"counterparty": c, "reasonType": "13"})),
    );
    let role = |t: &mut engine::testing::TestApp, header: Value| {
        let doc = t.doc_json("test_adjustment", org, "2026-01-02", header, json!({}));
        let saved = t.save_doc(doc, false);
        (
            saved["header"]["counterparty$role"].clone(),
            saved["header"]["counterparty$role$"].clone(),
        )
    };
    assert_eq!(
        role(&mut t, json!({"invoice": ia, "counterparty": a})),
        (json!("BUYER"), json!("Покупець"))
    );
    assert_eq!(
        role(&mut t, json!({"invoice": ib, "counterparty": b})),
        (json!("SUPPLIER"), json!("Постачальник"))
    );
    assert_eq!(
        role(&mut t, json!({"invoice": ic, "counterparty": c})).0,
        Value::Null
    );
    // With no invoice yet, there is no role (not the role of the blank type).
    assert_eq!(role(&mut t, json!({"counterparty": a})).0, Value::Null);
    let found = |t: &mut engine::testing::TestApp, party: Id, role: &str| -> usize {
        t.ok(
            "doc.list",
            json!({"types": ["test_adjustment"], "party": party, "partyRole": role}),
        )["items"]
            .as_array()
            .unwrap()
            .len()
    };
    // The adjustment of a blank-type invoice is the buyer's; the one without an invoice has no
    // role.
    assert_eq!(found(&mut t, a, "BUYER"), 1);
    assert_eq!(found(&mut t, b, "SUPPLIER"), 1);
    assert_eq!(found(&mut t, b, "BUYER"), 0);
    assert_eq!(found(&mut t, c, "BUYER"), 0);
    // The reference the role follows must be a header reference to a document type.
    let e = build(|app| {
        app.document(FnDocument::new(
            DocumentTypeMeta::new("test_invoice", "ПН", "ПН", "test")
                .fields(Invoice::field_metas()),
            |_ctx, _doc| Ok(MovementSet::new()),
        ));
        app.document(FnDocument::new(
            adjustment_meta("counterparty"),
            |_ctx, _doc| Ok(MovementSet::new()),
        ));
    })
    .err()
    .unwrap();
    assert!(
        e.contains("not a reference of the header to a document type"),
        "{e}"
    );
}

/// The journal finds a document by the name of its deal party and sorts by that name. The SQL of
/// the deal party runs inside a subquery of `pri_core_catalog_items`, whose own `type` must not
/// shadow the type of the document: with unqualified columns, the type branch would never match,
/// and the document would have no counterparty in search and sorting.
#[test]
fn the_journal_finds_and_sorts_a_document_by_the_name_of_its_deal_party() {
    let mut t = engine::testing::TestApp::builder()
        .configure(|m| {
            m.document(FnDocument::new(
                DocumentTypeMeta::new("probe_renamed", "Проба", "Проби", "test")
                    .number_prefix("ПР-")
                    .not_postable()
                    .field(
                        FieldMeta::reference("counterparty", "Митниця", "counterparty")
                            .party(PartyMeta::default().settles()),
                    ),
                |_ctx, _doc| Ok(MovementSet::new()),
            ));
        })
        .build();
    let org = t.org("ТОВ «Альфа»");
    let customs = t.counterparty("Яворівська митниця");
    let broker = t.counterparty("Брокер Бета");
    let old = t.save_doc(
        t.doc_json(
            "probe_renamed",
            org,
            "2026-03-10",
            serde_json::json!({"counterparty": customs}),
            serde_json::json!({}),
        ),
        false,
    );
    let new = t.save_doc(
        t.doc_json(
            "probe_renamed",
            org,
            "2026-03-11",
            serde_json::json!({"counterparty": broker}),
            serde_json::json!({}),
        ),
        false,
    );
    let id: Id = serde_json::from_value(old["id"].clone()).unwrap();

    let found = t.ok(
        "doc.list",
        serde_json::json!({"org": org, "search": "яворівська"}),
    );
    assert_eq!(found["total"], 1, "{found:#}");
    assert_eq!(found["items"][0]["id"], serde_json::json!(id));

    // By the counterparty in the Ukrainian order: Брокер Бета, Яворівська митниця.
    let sorted = t.ok(
        "doc.list",
        serde_json::json!({"org": org, "orderBy": "COUNTERPARTY", "ascending": true}),
    );
    let ids: Vec<&Value> = sorted["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| &i["id"])
        .collect();
    assert_eq!(ids, [&new["id"], &old["id"]], "{sorted:#}");
}
