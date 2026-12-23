//! Metadata of choice parameters:
//! JSON for the client, the implicit rules added by `App::build`, the checks of the
//! declarations, and the other metadata of the choice (`skipOnTab`, `sortable`,
//! `enumSource` / `dimOf`).

use engine::meta::Condition;
use std::collections::HashSet;

use engine::core_catalogs::Division;
use engine::core_catalogs::{PURCHASE_CONTRACTS, STOCK_ITEM_KINDS, contract_ref, counterparty_ref};
use engine::extension::{ExtDecl, Extension, Of};
use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};
use engine::typed::{NoFields, NoTables};
use engine::{ChoiceSource, EnumSource, report::Report};

fn build(configure: impl Fn(&mut ModuleBuilder<'_>) + 'static) -> std::result::Result<App, String> {
    build_boxed(Box::new(configure))
}

type Configure = Box<dyn Fn(&mut ModuleBuilder<'_>)>;

fn build_boxed(configure: Configure) -> std::result::Result<App, String> {
    struct M<F: Fn(&mut ModuleBuilder<'_>)>(F);
    impl<F: Fn(&mut ModuleBuilder<'_>)> Module for M<F> {
        fn manifest(&self) -> engine::Manifest {
            engine::Manifest::new("test", "test")
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
                .of_tests()
        }
        fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
            (self.0)(m)
        }
    }
    App::builder()
        .platform(engine::EngineModule)
        .module(M(move |m: &mut ModuleBuilder<'_>| configure(m)))
        .build()
        .map_err(|e| e.to_string())
}

fn doc_with(fields: Vec<FieldMeta>) -> FnDocument {
    doc(DocumentTypeMeta::new("test_doc", "Тест", "Тести", "test").fields(fields))
}

fn doc(meta: DocumentTypeMeta) -> FnDocument {
    FnDocument::new(meta, |_, _| Ok(MovementSet::new()))
}

/// Checks one value against a test predicate that selects nothing.
fn holds_none(
    _: &dyn engine::InteractiveReads,
    _q: &engine::ChoiceHolds<'_>,
) -> engine::Result<bool> {
    Ok(false)
}

fn none(_: &ReadCtx<'_>, _: &Id, _: &Value, _: Option<chrono::NaiveDate>) -> Result<HashSet<Id>> {
    Ok(HashSet::new())
}

#[test]
fn a_contract_field_serializes_its_choice_for_the_client() {
    let f = contract_ref("contract", "Договір", "counterparty", PURCHASE_CONTRACTS).required();
    let v = serde_json::to_value(&f).unwrap();
    assert_eq!(
        v["choice"],
        json!([
            {"param": "counterparty", "field": "counterparty",
             "message": "Договір «{value}» укладено з іншим контрагентом"},
            {"param": "kind", "value": ["PURCHASE", "OTHER"],
             "message": "Договір має бути з постачальником (вид «З постачальником» або «Інший»). Оберіть договір закупівлі."}
        ])
    );
    assert_eq!(v["autoFill"], true);
    assert!(v.get("fillFrom").is_none());
    let cp =
        serde_json::to_value(counterparty_ref("counterparty", "Постачальник", "contract")).unwrap();
    assert_eq!(
        cp["fillFrom"],
        json!([{"field": "contract", "attr": "counterparty"}])
    );
    // A plain field has none of the new keys.
    let plain = serde_json::to_value(FieldMeta::string("x", "Ікс")).unwrap();
    for key in [
        "choice",
        "fillFrom",
        "autoFill",
        "skipOnTab",
        "enumSource",
        "dimOf",
    ] {
        assert!(plain.get(key).is_none(), "{key}");
    }
}

#[test]
fn every_source_kind_round_trips_through_json() {
    let params = vec![
        ChoiceParam::field("counterparty", "cp"),
        ChoiceParam::values("kind", &["SALE", "OTHER"]).soft(),
        ChoiceParam::value("$leaf", json!(true)),
        ChoiceParam::attr("currency", "bankAccount", "currency"),
        ChoiceParam::map("kind", "operation", &[("pay", &["PURCHASE"])]),
        ChoiceParam::context("@employedOn", ChoiceContextKey::Date).message("{field}"),
        ChoiceParam::values("kind", &["SERVICE"])
            .negate()
            .when(Condition::field_in("operation", &["a", "b"])),
    ];
    for p in params {
        let v = serde_json::to_value(&p).unwrap();
        let back: ChoiceParam = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(back, p, "{v}");
    }
    let p: ChoiceParam =
        serde_json::from_value(json!({"param": "kind", "field": "op", "map": {"x": ["y"]}}))
            .unwrap();
    assert!(matches!(p.source, ChoiceSource::Map { .. }));
    assert!(p.strict);
    let p: ChoiceParam = serde_json::from_value(
        json!({"param": "$org", "context": "ORG", "strict": false, "not": true}),
    )
    .unwrap();
    assert!(matches!(
        p.source,
        ChoiceSource::Context {
            context: ChoiceContextKey::Org
        }
    ));
    assert!(!p.strict && p.negate);
}

#[test]
fn app_build_adds_the_implicit_rules() {
    let t = TestApp::new();
    let app = &t.app;
    let opening = app.document_meta("opening_balance").unwrap();
    let settlements = opening.table_meta("settlements").unwrap();
    let contract = settlements
        .fields
        .iter()
        .find(|f| f.name == "contract")
        .unwrap();
    let v = serde_json::to_value(contract).unwrap();
    // I1 for the contract of the organization, after the declared conditions.
    assert!(
        v["choice"]
            .as_array()
            .unwrap()
            .contains(&json!({"param": "$org", "context": "ORG", "implicit": true})),
        "{v}"
    );
    // I2 for a hierarchical catalog.
    let cp = settlements
        .fields
        .iter()
        .find(|f| f.name == "counterparty")
        .unwrap();
    assert!(
        cp.choice
            .iter()
            .any(|p| p.param == "$isGroup" && p.implicit)
    );
    // I3 for subconto: the kind follows the account; the siblings link the values.
    let manual = app.document_meta("manual_operation").unwrap();
    let entries = manual.table_meta("entries").unwrap();
    let sub2 = entries.fields.iter().find(|f| f.name == "drSub2").unwrap();
    let params: Vec<(&str, Option<&str>)> = sub2
        .choice
        .iter()
        .map(|p| (p.param.as_str(), p.source.form_field()))
        .collect();
    assert!(params.contains(&("$type", Some("dr"))), "{params:?}");
    assert!(params.contains(&("$owner", Some("drSub1"))), "{params:?}");
    assert!(params.contains(&("$owner", Some("drSub3"))), "{params:?}");
    assert!(!params.contains(&("$owner", Some("crSub1"))), "{params:?}");
    // I4: the value of a subconto kind chosen in another param.
    let analysis = app.report_meta("subconto_analysis").unwrap();
    let value = analysis.params.iter().find(|f| f.name == "value").unwrap();
    assert!(
        value
            .choice
            .iter()
            .any(|p| p.param == "$type" && p.source.form_field() == Some("kind"))
    );
    // I6: references to documents are of the organization.
    let doc_refs = app
        .report_meta("document_movements")
        .unwrap()
        .params
        .iter()
        .find(|f| f.name == "id")
        .map(|f| f.choice.iter().any(|p| p.param == "$org"));
    assert_eq!(doc_refs, Some(true));
}

#[test]
fn a_declared_rule_replaces_the_implicit_one() {
    let app = build(|app| {
        app.document(doc_with(vec![
            FieldMeta::reference("group", "Група", "counterparty")
                .choice(ChoiceParam::value("$isGroup", json!(true))),
        ]));
    })
    .ok()
    .unwrap();
    let f = app
        .document_meta("test_doc")
        .unwrap()
        .header_field("group")
        .unwrap();
    let groups: Vec<&ChoiceParam> = f.choice.iter().filter(|p| p.param == "$isGroup").collect();
    assert_eq!(groups.len(), 1);
    assert!(!groups[0].implicit);
}

#[test]
fn app_build_refuses_wrong_declarations() {
    // A source names a field that the form does not have.
    let e = build(|app| {
        app.document(doc_with(vec![
            FieldMeta::reference("contract", "Договір", "contract")
                .choice(ChoiceParam::field("counterparty", "cp")),
        ]));
    })
    .err()
    .unwrap();
    assert!(
        e.contains("document `test_doc`, field `contract`: choice param `counterparty` reads unknown field `cp`"),
        "{e}"
    );
    let cases: Vec<(Configure, &str)> = vec![
        (
            Box::new(|m: &mut ModuleBuilder<'_>| {
                m.document(doc_with(vec![
                    FieldMeta::reference("contract", "Договір", "contract")
                        .choice(ChoiceParam::values("colour", &["red"])),
                ]));
            }),
            "choice param `colour` is not a field of `contract`",
        ),
        (
            Box::new(|m: &mut ModuleBuilder<'_>| {
                m.document(doc_with(vec![
                    FieldMeta::reference("contract", "Договір", "contract")
                        .choice(ChoiceParam::values("kind", &["lease"])),
                ]));
            }),
            "choice param `kind`: value `lease` is not allowed",
        ),
        (
            Box::new(|m: &mut ModuleBuilder<'_>| {
                m.document(doc_with(vec![
                    FieldMeta::reference("employee", "Працівник", "counterparty")
                        .choice(ChoiceParam::context("@employedOn", ChoiceContextKey::Date)),
                ]));
            }),
            "choice predicate `@employedOn` is not registered",
        ),
        (
            Box::new(|m: &mut ModuleBuilder<'_>| {
                m.contribute::<engine::app::ChoicePredicates>(ChoicePredicate {
                    code: "x",
                    target: "item",
                    label: "Ікс",
                    eval: none,
                    holds: holds_none,
                });
                m.document(doc_with(vec![
                    FieldMeta::reference("cp", "Контрагент", "counterparty")
                        .choice(ChoiceParam::value("@x", json!(1))),
                ]));
            }),
            "choice predicate `@x` is for `item`, the field refers to `counterparty`",
        ),
        (
            Box::new(|m: &mut ModuleBuilder<'_>| {
                m.document(doc_with(vec![
                    FieldMeta::reference("cp", "Контрагент", "counterparty"),
                    FieldMeta::reference("contract", "Договір", "contract")
                        .choice(ChoiceParam::attr("currency", "cp", "currencyCode")),
                ]));
            }),
            "attribute `currencyCode` is not a field of `counterparty`",
        ),
        (
            Box::new(|m: &mut ModuleBuilder<'_>| {
                m.document(doc_with(vec![
                    FieldMeta::account("acc", "Рахунок")
                        .choice(ChoiceParam::value("$isGroup", json!(false))),
                ]));
            }),
            "system choice param `$isGroup` does not fit a Account field",
        ),
        (
            Box::new(|m: &mut ModuleBuilder<'_>| {
                m.document(doc_with(vec![FieldMeta::string("s", "Текст").auto_fill()]));
            }),
            "autoFill is allowed only for ref fields",
        ),
        (
            Box::new(|m: &mut ModuleBuilder<'_>| {
                m.document(doc_with(vec![
                    FieldMeta::reference("cp", "Контрагент", "counterparty")
                        .fill_from("contract", "counterparty"),
                ]));
            }),
            "fillFrom reads unknown field `contract`",
        ),
        (
            Box::new(|m: &mut ModuleBuilder<'_>| {
                m.document(doc_with(vec![
                    FieldMeta::reference("c", "Договір", "contract").choice(
                        ChoiceParam::values("kind", &["SALE"])
                            .when(Condition::field_in("op", &["x"])),
                    ),
                ]));
            }),
            "applies when unknown field `op`",
        ),
        // `visibleWhen` and `when` are full `Condition`s: every field of a nested condition must
        // exist, and each condition must take exactly one form, with a non-empty list.
        (
            Box::new(|m: &mut ModuleBuilder<'_>| {
                m.document(doc_with(vec![
                    FieldMeta::enumeration("op", "Операція", &[("A", "А")]),
                    FieldMeta::amount("fee", "Комісія").visible_when(
                        Condition::field_in("op", &["A"]).or(Condition::field_in("ghost", &["x"])),
                    ),
                ]));
            }),
            "field `fee` is visible when unknown field `ghost`",
        ),
        (
            Box::new(|m: &mut ModuleBuilder<'_>| {
                m.document(doc_with(vec![
                    FieldMeta::enumeration("op", "Операція", &[("A", "А")]),
                    FieldMeta::amount("fee", "Комісія")
                        .visible_when(Condition::field_in("op", &[])),
                ]));
            }),
            "field `fee`, `visibleWhen`: the list of values must not be empty",
        ),
        (
            Box::new(|m: &mut ModuleBuilder<'_>| {
                m.document(doc_with(vec![
                    FieldMeta::enumeration("op", "Операція", &[("A", "А")]),
                    FieldMeta::reference("c", "Договір", "contract").choice(
                        ChoiceParam::values("kind", &["SALE"]).when(
                            Condition::field_in("op", &["A"])
                                .and(Condition::field_not_in("side", &["B"])),
                        ),
                    ),
                ]));
            }),
            "applies when unknown field `side`",
        ),
        (
            Box::new(|m: &mut ModuleBuilder<'_>| {
                m.document(doc_with(vec![
                    FieldMeta::reference("c", "Договір", "contract")
                        .choice(ChoiceParam::values("kind", &["SALE"]).when(Condition::default())),
                ]));
            }),
            "`when`: a condition needs exactly one of `in`, `notIn`, `and`, `or`",
        ),
        (
            Box::new(|m: &mut ModuleBuilder<'_>| {
                m.contribute::<engine::app::ChoicePredicateLabels>(engine::app::PredicateLabels {
                    code: "ghost".into(),
                    labels: &[("x", "Ікс")],
                });
            }),
            "labels for choice predicate `@ghost` that is not registered",
        ),
        (
            Box::new(|m: &mut ModuleBuilder<'_>| {
                for _ in 0..2 {
                    m.contribute::<engine::app::ChoicePredicates>(ChoicePredicate {
                        code: "twice",
                        target: "item",
                        label: "Двічі",
                        eval: none,
                        holds: holds_none,
                    });
                }
            }),
            "предикат вибору «@twice» оголошено двічі: модулями «test» і «test»",
        ),
    ];
    for (configure, expected) in cases {
        let e = build_boxed(configure)
            .err()
            .unwrap_or_else(|| panic!("the metadata must be rejected with «{expected}»"));
        assert!(e.contains(expected), "expected «{expected}» in «{e}»");
    }
}

#[test]
fn a_table_field_may_read_the_header() {
    build(|app| {
        app.document(doc(DocumentTypeMeta::new(
            "test_doc",
            "Тест",
            "Тести",
            "test",
        )
        .field(FieldMeta::reference(
            "counterparty",
            "Контрагент",
            "counterparty",
        ))
        .table(TableMeta::new(
            "rows",
            "Рядки",
            vec![contract_ref(
                "contract",
                "Договір",
                "counterparty",
                PURCHASE_CONTRACTS,
            )],
        ))));
    })
    .expect("a table field reading a header field builds");
}

/// A test trade document: the header says whether the organization is a VAT payer (`orgVatPayer`,
/// as in `mod-trade`), and the VAT columns and the row contract depend on it.
fn vat_columns_doc() -> FnDocument {
    doc(
        DocumentTypeMeta::new("test_sale", "Продаж", "Продажі", "test")
            .field(FieldMeta::reference(
                "counterparty",
                "Контрагент",
                "counterparty",
            ))
            .field(FieldMeta::boolean("orgVatPayer", "Платник ПДВ").hidden())
            .table(TableMeta::new(
                "goods",
                "Товари",
                vec![
                    FieldMeta::amount("sum", "Сума"),
                    FieldMeta::amount("vat", "ПДВ")
                        .visible_when(Condition::field_in("orgVatPayer", &["", "true"])),
                    FieldMeta::amount("total", "Усього з ПДВ")
                        .visible_when(Condition::field_in("orgVatPayer", &["", "true"])),
                    contract_ref("contract", "Договір", "counterparty", PURCHASE_CONTRACTS)
                        .visible_when(Condition::field_in("orgVatPayer", &["true"])),
                ],
            )),
    )
}

#[test]
fn a_table_column_may_be_visible_when_a_header_field_holds() {
    // A column of a table part may depend on a header field: the VAT columns of a trade document
    // are hidden for a non-payer.
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(vat_columns_doc());
        })
        .build();
    let types = t.ok("meta.documentTypes", json!({}));
    let meta = types
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["code"] == "test_sale")
        .unwrap()
        .clone();
    let column = |name: &str| {
        meta["tables"][0]["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["name"] == name)
            .unwrap()
            .clone()
    };
    assert_eq!(
        column("vat")["visibleWhen"],
        json!({"field": "orgVatPayer", "in": ["", "true"]})
    );
    assert!(column("sum").get("visibleWhen").is_none());

    // The server reads the header for such a column as the client does: a hidden column is
    // not checked, a visible one is.
    let org = t.org("ТОВ «Приклад»");
    let buyer = t.counterparty("ТОВ «Покупець»");
    let other = t.counterparty("ТОВ «Інший»");
    let foreign = t.contract(org, engine::typed::Ref::new(other), "PURCHASE");
    let sale = |payer: bool| {
        json!({"type": "test_sale", "org": org, "date": "2026-03-10",
               "header": {"counterparty": buyer, "orgVatPayer": payer},
               "tables": {"goods": [{"sum": "100.00", "contract": foreign}]}})
    };
    t.save_doc(sale(false), true);
    let e = t.err("doc.save", json!({"doc": sale(true), "post": true}));
    assert_eq!(e.code, 1001);
    let fields: Vec<&Value> = e.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| &m["field"])
        .collect();
    assert_eq!(fields, vec![&json!("goods[0].contract")], "{}", e.data);
}

#[test]
fn a_catalog_table_column_may_be_visible_when_a_header_field_holds() {
    build(|app| {
        app.catalog(
            CatalogTypeMeta::new("test_card", "Картка", "Картки")
                .field(FieldMeta::boolean("detailed", "Детально"))
                .table(TableMeta::new(
                    "lines",
                    "Рядки",
                    vec![
                        FieldMeta::text("note", "Примітка")
                            .visible_when(Condition::field_in("detailed", &["true"])),
                    ],
                )),
        );
    })
    .expect("a catalog table column reading a header field builds");
}

#[test]
fn a_visibility_condition_must_name_a_field_of_the_form() {
    // Neither the row nor the header has the field.
    let err = build(|app| {
        app.document(doc(DocumentTypeMeta::new(
            "test_doc",
            "Тест",
            "Тести",
            "test",
        )
        .field(FieldMeta::boolean("orgVatPayer", "Платник ПДВ"))
        .table(TableMeta::new(
            "goods",
            "Товари",
            vec![
                FieldMeta::amount("vat", "ПДВ")
                    .visible_when(Condition::field_in("vatPayer", &["true"])),
            ],
        ))));
    })
    .err()
    .expect("a column visible when an unknown field must be refused");
    assert!(
        err.contains(
            "document `test_doc`, table `goods`: field `vat` is visible when unknown field `vatPayer`"
        ),
        "{err}"
    );
    // A header field does not read a column: a table has many rows.
    let err = build(|app| {
        app.document(doc(DocumentTypeMeta::new(
            "test_doc",
            "Тест",
            "Тести",
            "test",
        )
        .field(
            FieldMeta::amount("discount", "Знижка")
                .visible_when(Condition::field_in("vat", &["0"])),
        )
        .table(TableMeta::new(
            "goods",
            "Товари",
            vec![FieldMeta::amount("vat", "ПДВ")],
        ))));
    })
    .err()
    .expect("a header field visible when a column must be refused");
    assert!(
        err.contains("document `test_doc`: field `discount` is visible when unknown field `vat`"),
        "{err}"
    );
    // A column of one table cannot read a column of another.
    let err = build(|app| {
        app.document(doc(DocumentTypeMeta::new(
            "test_doc",
            "Тест",
            "Тести",
            "test",
        )
        .table(TableMeta::new(
            "goods",
            "Товари",
            vec![FieldMeta::amount("vat", "ПДВ")],
        ))
        .table(TableMeta::new(
            "services",
            "Послуги",
            vec![FieldMeta::amount("fee", "Сума").visible_when(Condition::field_in("vat", &["0"]))],
        ))));
    })
    .err()
    .expect("a column visible when a column of another table must be refused");
    assert!(
        err.contains(
            "document `test_doc`, table `services`: field `fee` is visible when unknown field `vat`"
        ),
        "{err}"
    );
}

fn employed_on() -> ChoicePredicate {
    ChoicePredicate {
        code: "employedOn",
        target: "employee",
        label: "Працює на дату",
        eval: none,
        holds: holds_none,
    }
}

/// A module's choice condition on the core's division card (an extension on a foreign form); `N`
/// selects the case in [`a_condition_for_another_module_must_name_a_real_field`].
struct OnDivision<const N: u8>;

impl<const N: u8> Extension for OnDivision<N> {
    type On = Of<Division>;
    type Fields = NoFields;
    type Tables = NoTables;

    fn declare(d: &mut ExtDecl<'_, Self>) {
        let employed = || ChoiceParam::context("@employedOn", ChoiceContextKey::Date);
        match N {
            0 => {
                d.choice("responsible", employed().soft());
            }
            1 => {
                d.choice("head", ChoiceParam::values("kind", &["MAIN"]));
            }
            2 => {
                d.choice("responsible", employed().soft());
                d.choice("responsible", employed().soft());
            }
            _ => {
                d.choice("responsible", employed());
            }
        }
    }
}

#[test]
fn a_module_adds_a_condition_to_a_field_of_another_module() {
    // `division.responsible` (engine) ← `@employedOn` (payroll), soft.
    let app = build(|app| {
        app.contribute::<engine::app::ChoicePredicates>(employed_on());
        app.document(doc(DocumentTypeMeta::new(
            "test_doc",
            "Тест",
            "Тести",
            "test",
        )
        .table(TableMeta::new(
            "goods",
            "Товари",
            vec![
                FieldMeta::reference("item", "Номенклатура", "item")
                    .choice(ChoiceParam::values("kind", STOCK_ITEM_KINDS)),
            ],
        ))));
        app.extend::<OnDivision<0>>();
    })
    .ok()
    .unwrap();
    let division = app.catalog_meta("division").unwrap();
    let responsible = division
        .fields
        .iter()
        .find(|f| f.name == "responsible")
        .unwrap();
    let v = serde_json::to_value(responsible).unwrap();
    assert!(
        v["choice"]
            .as_array()
            .unwrap()
            .contains(&json!({"param": "@employedOn", "context": "DATE", "strict": false})),
        "{v}"
    );
    let rows = &app.document_meta("test_doc").unwrap().tables[0];
    assert!(
        rows.fields[0]
            .choice
            .iter()
            .any(|p| p.param == "kind" && !p.implicit)
    );
}

#[test]
fn a_condition_for_another_module_must_name_a_real_field() {
    let cases: Vec<(Configure, &str)> = vec![
        (
            Box::new(|m: &mut ModuleBuilder<'_>| {
                m.extend::<OnDivision<1>>();
            }),
            "module `test`: field choice `catalog:division` `head`: unknown field",
        ),
        (
            Box::new(|m: &mut ModuleBuilder<'_>| {
                m.contribute::<engine::app::ChoicePredicates>(employed_on());
                m.extend::<OnDivision<2>>();
            }),
            "the field already has a condition `@employedOn`",
        ),
        (
            // The condition itself is checked like a declared one.
            Box::new(|m: &mut ModuleBuilder<'_>| {
                m.extend::<OnDivision<3>>();
            }),
            "choice predicate `@employedOn` is not registered",
        ),
    ];
    for (configure, expected) in cases {
        let e = build_boxed(configure)
            .err()
            .unwrap_or_else(|| panic!("the metadata must be rejected with «{expected}»"));
        assert!(e.contains(expected), "expected «{expected}» in «{e}»");
    }
}

struct Sorted;

impl Report for Sorted {
    fn meta(&self) -> ReportMeta {
        ReportMeta::new("test_card", "Картка", "test")
            .sortable(false)
            .param(FieldMeta::register("register", "Регістр"))
            .param(FieldMeta::register_dim(
                "group1",
                "Групування 1",
                "register",
            ))
    }
    fn run(&self, _ctx: &ReadCtx<'_>, _params: &Value) -> Result<ReportResult> {
        Ok(ReportResult::default())
    }
}

#[test]
fn reports_say_whether_they_sort_and_registers_fill_enums() {
    let app = build(|app| {
        app.report(Sorted);
    })
    .ok()
    .unwrap();
    let m = app.report_meta("test_card").unwrap();
    let v = serde_json::to_value(m).unwrap();
    assert_eq!(v["sortable"], false);
    assert_eq!(
        serde_json::to_value(app.report_meta("trial_balance").unwrap())
            .unwrap()
            .get("sortable"),
        None
    );
    let register = &m.params[0];
    assert_eq!(register.enum_source, Some(EnumSource::Registers));
    let codes: Vec<&str> = register
        .enum_values
        .iter()
        .flatten()
        .map(|e| e.value.as_str())
        .collect();
    let all: Vec<String> = app.register_defs().map(|r| r.code.clone()).collect();
    assert_eq!(codes, all.iter().map(String::as_str).collect::<Vec<_>>());
    let dims = &m.params[1];
    assert_eq!(serde_json::to_value(dims).unwrap()["dimOf"], "register");
    assert_eq!(
        serde_json::to_value(dims).unwrap()["enumSource"],
        "REGISTER_DIMS"
    );
    let names: Vec<&str> = dims
        .enum_values
        .iter()
        .flatten()
        .map(|e| e.value.as_str())
        .collect();
    let unique: HashSet<&&str> = names.iter().collect();
    assert_eq!(unique.len(), names.len(), "no repeats: {names:?}");
    for r in app.register_defs() {
        for d in &r.dims {
            assert!(names.contains(&d.name.as_str()));
        }
    }
    let f = FieldMeta::amount("vatAmount", "ПДВ").skip_on_tab();
    assert_eq!(serde_json::to_value(f).unwrap()["skipOnTab"], true);
}
