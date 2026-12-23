//! Choice parameters and field links (`engine::choice`):
//! resolution of every kind of source, picker lists through `catalog.list {choice}`,
//! `doc.recalculate {changed}` links (clear, fillFrom, autoFill, chains, cycles), the implicit rules
//! I1–I3 and the save-time checks.

use engine::meta::Condition;
use std::collections::HashSet;

use engine::choice::{ChoiceForm, ChoiceRequest, list_conds};
use engine::core_catalogs::{PURCHASE_CONTRACTS, STOCK_ITEM_KINDS, contract_ref, counterparty_ref};
use engine::people::EMPLOYED_ON;
use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};

/// A test predicate: counterparties whose name contains `arg`. This is [`named`] for a single
/// counterparty, read from its card.
fn named_holds(ctx: &dyn engine::InteractiveReads, q: &engine::ChoiceHolds<'_>) -> Result<bool> {
    let engine::ChoiceHolds {
        org: _org,
        arg,
        on: _date,
        id,
    } = *q;
    let needle = arg.as_str().unwrap_or_default();
    Ok(ctx.catalog_item_opt(id)?.is_some_and(|c| {
        c.catalog_type == "counterparty" && !c.deletion_mark && c.name.contains(needle)
    }))
}

fn named(
    ctx: &ReadCtx<'_>,
    _org: &Id,
    arg: &Value,
    _date: Option<chrono::NaiveDate>,
) -> Result<HashSet<Id>> {
    let needle = arg.as_str().unwrap_or_default().to_string();
    Ok(ctx
        .catalog_items("counterparty", None)?
        .into_iter()
        .filter(|c| c.name.contains(&needle))
        .map(|c| c.id)
        .collect())
}

struct Purchase;

impl DocumentType for Purchase {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::new(
            "test_purchase",
            "Тестова закупівля",
            "Тестові закупівлі",
            "test",
        )
        .field(counterparty_ref("counterparty", "Постачальник", "contract").required())
        .field(contract_ref("contract", "Договір", "counterparty", PURCHASE_CONTRACTS).required())
        .field(FieldMeta::enumeration(
            "operation",
            "Операція",
            &[
                ("pay", "Оплата"),
                ("refund", "Повернення"),
                ("fee", "Комісія"),
            ],
        ))
        .field(
            FieldMeta::reference("payContract", "Договір оплати", "contract")
                .choice(ChoiceParam::field("counterparty", "counterparty"))
                .choice(ChoiceParam::map(
                    "kind",
                    "operation",
                    &[
                        ("pay", &["PURCHASE", "OTHER"]),
                        ("refund", &["SALE", "OTHER"]),
                    ],
                ))
                .choice(
                    ChoiceParam::values("kind", &["OTHER"])
                        .negate()
                        .when(Condition::field_in("operation", &["refund"])),
                )
                .auto_fill(),
        )
        .field(FieldMeta::reference("division", "Підрозділ", "division"))
        .field(
            FieldMeta::document_ref("base", "Документ-підстава", "test_purchase")
                .link(engine::links::LinkKind::BasedOn),
        )
        .field(
            FieldMeta::reference("partner", "Партнер", "counterparty")
                .choice(ChoiceParam::value("@named", json!("Альфа")).soft()),
        )
        .table(TableMeta::new(
            "goods",
            "Товари",
            vec![
                FieldMeta::reference("item", "Номенклатура", "item")
                    .choice(ChoiceParam::values("kind", STOCK_ITEM_KINDS)),
                FieldMeta::qty("qty", "Кількість"),
                contract_ref(
                    "rowContract",
                    "Договір рядка",
                    "counterparty",
                    PURCHASE_CONTRACTS,
                ),
            ],
        ))
    }

    fn check(
        &self,
        _r: &dyn engine::BoundedReads,
        doc: &Document,
        phase: engine::document::Phase,
        _out: &mut DocChecks,
    ) -> Result<()> {
        if phase != engine::document::Phase::Commit {
            return Ok(());
        }
        // A module rule on the same field as a generic one: the generic message wins, the
        // module's is not repeated (with_type_errors).
        if doc.header.is_blank("operation") {
            return Ok(());
        }
        Err(Error::field("contract", "Повідомлення модуля про договір"))
    }
}

fn app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.document(Purchase);
            m.policy(engine::app::Policy::stub_option(FieldMeta::reference(
                "defaultDivision",
                "Типовий підрозділ",
                "division",
            )));
            m.contribute::<engine::app::ChoicePredicates>(ChoicePredicate {
                code: "named",
                target: "counterparty",
                label: "Назва містить",
                eval: named,
                holds: named_holds,
            });
            m.contribute::<engine::app::ChoicePredicateLabels>(engine::app::PredicateLabels {
                code: "named".into(),
                labels: &[("Офіс", "«Офіс» (офісні партнери)")],
            });
            // Chips of predicates with coded arguments: a label, a month, an element, a flag.
            m.document(FnDocument::new(
                DocumentTypeMeta::new("test_chips", "Відбори", "Відбори", "test")
                    .field(FieldMeta::string("month", "Місяць"))
                    .field(FieldMeta::reference("cp", "Контрагент", "counterparty"))
                    .field(
                        FieldMeta::reference("byLabel", "За кодом", "counterparty")
                            .choice(ChoiceParam::value("@named", json!("Офіс"))),
                    )
                    .field(
                        FieldMeta::reference("byMonth", "За місяцем", "counterparty")
                            .choice(ChoiceParam::field("@named", "month")),
                    )
                    .field(
                        FieldMeta::reference("byItem", "За елементом", "counterparty")
                            .choice(ChoiceParam::field("@named", "cp")),
                    )
                    .field(
                        FieldMeta::reference("byFlag", "За ознакою", "counterparty")
                            .choice(ChoiceParam::value("@named", json!(true))),
                    ),
                |_, _| Ok(MovementSet::new()),
            ));
            m.catalog(
                CatalogTypeMeta::new("test_card", "Картка", "Картки")
                    .org_scoped()
                    .fields(vec![
                        FieldMeta::reference("cp", "Контрагент", "counterparty"),
                        contract_ref("contract", "Договір", "cp", &["SALE", "OTHER"]),
                        FieldMeta::reference("division", "Підрозділ", "division"),
                        FieldMeta::reference("currency", "Валюта", "currency"),
                        // A money account: sub-accounts of 31 only (as `bank_account.account`).
                        FieldMeta::account("bankAccount", "Рахунок у банку")
                            .choice(ChoiceParam::values("$account", &["31"]))
                            .choice(ChoiceParam::value("$leaf", json!(true))),
                    ]),
            );
            m.catalog(
                CatalogTypeMeta::new("test_pay", "Оплата", "Оплати").fields(vec![
                    FieldMeta::reference("card", "Картка", "test_card"),
                    // The contract in the currency of the card.
                    FieldMeta::reference("contract", "Договір", "contract")
                        .choice(ChoiceParam::attr("$currencyCode", "card", "$currencyCode")),
                ]),
            );
        })
        .build()
}

struct Fixture {
    org: Id,
    other_org: Id,
    office: Id,
    sweet: Id,
    office_buy: Id,
    office_sale: Id,
    sweet_buy: Id,
}

fn fixture(t: &mut TestApp) -> Fixture {
    let org = t.org("ТОВ «Приклад»");
    let other_org = t.org("ТОВ «Інша»");
    let office = t.counterparty("ТОВ «Офіс-Центр»");
    let sweet = t.counterparty("ТОВ «Солодкий світ»");
    let office_buy = t.contract(org, engine::typed::Ref::new(office), "PURCHASE");
    let office_sale = t.contract(org, engine::typed::Ref::new(office), "SALE");
    let sweet_buy = t.contract(org, engine::typed::Ref::new(sweet), "PURCHASE");
    // A contract of the same counterparty in another organization (I1).
    t.contract(other_org, engine::typed::Ref::new(office), "PURCHASE");
    Fixture {
        org,
        other_org,
        office,
        sweet,
        office_buy,
        office_sale,
        sweet_buy,
    }
}

fn req(t: &TestApp, field: &str, org: Id, values: Value) -> engine::ListConds {
    let r = ChoiceRequest {
        form: ChoiceForm::Document("test_purchase".into()),
        field: field.into(),
        table: None,
        org: Some(org),
        date: Some(date("2026-03-10")),
        values: values.as_object().cloned().unwrap_or_default(),
        row: None,
    };
    t.read(|ctx| list_conds(ctx, &r, true))
}

fn date(s: &str) -> chrono::NaiveDate {
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

fn ids(v: &Value) -> Vec<String> {
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn contract_conditions_resolve_from_the_form() {
    let mut t = app();
    let f = fixture(&mut t);
    let c = req(&t, "contract", f.org, json!({"counterparty": f.office}));
    assert_eq!(c.org, Some(f.org));
    assert_eq!(c.data_in["counterparty"], vec![json!(f.office.to_string())]);
    assert_eq!(c.data_in["kind"], vec![json!("PURCHASE"), json!("OTHER")]);
    // «Вид договору» is derived and written on every save, so a contract without a kind is not
    // compared as any default kind.
    assert!(!c.data_defaults.contains_key("kind"));
    let chips: Vec<(&str, &str, &str)> = c
        .applied
        .iter()
        .map(|a| (a.param.as_str(), a.label.as_str(), a.value.as_str()))
        .collect();
    assert_eq!(
        chips,
        vec![
            ("$org", "Організація", "ТОВ «Приклад»"),
            ("counterparty", "Контрагент", "ТОВ «Офіс-Центр»"),
            ("kind", "Вид договору", "З постачальником або Інший"),
        ]
    );
    assert!(c.applied.iter().all(|a| a.strict));
}

#[test]
fn a_blank_source_an_unmapped_key_and_a_false_when_lift_the_condition() {
    let mut t = app();
    let f = fixture(&mut t);
    // Without a counterparty, every purchase contract of the organization is offered (as in 1C).
    let c = req(&t, "contract", f.org, json!({}));
    assert!(!c.data_in.contains_key("counterparty"));
    assert!(c.data_in.contains_key("kind"));
    // `map` by operation: «fee» is not mapped.
    let c = req(&t, "payContract", f.org, json!({"operation": "fee"}));
    assert!(!c.data_in.contains_key("kind"));
    let c = req(&t, "payContract", f.org, json!({"operation": "pay"}));
    assert_eq!(c.data_in["kind"], vec![json!("PURCHASE"), json!("OTHER")]);
    assert!(c.data_not_in.is_empty(), "`when` does not hold");
    // `not` under `when`: refunds are by sale contracts but not «other».
    let c = req(&t, "payContract", f.org, json!({"operation": "refund"}));
    assert_eq!(c.data_in["kind"], vec![json!("SALE"), json!("OTHER")]);
    assert_eq!(c.data_not_in["kind"], vec![json!("OTHER")]);
    assert!(c.applied.iter().any(|a| a.negate && a.param == "kind"));
}

#[test]
fn soft_predicates_are_lifted_by_choice_all() {
    let mut t = app();
    let f = fixture(&mut t);
    let alfa = t.counterparty("Альфа-Опт");
    let c = req(&t, "partner", f.org, json!({}));
    assert_eq!(c.ids, Some(HashSet::from([alfa])));
    assert!(!c.relaxed);
    assert_eq!(c.applied[0].label, "Назва містить");
    assert!(!c.applied[0].strict);
    let r = ChoiceRequest {
        form: ChoiceForm::Document("test_purchase".into()),
        field: "partner".into(),
        table: None,
        org: Some(f.org),
        date: None,
        values: Default::default(),
        row: None,
    };
    let all = t.read(|ctx| list_conds(ctx, &r, false));
    assert_eq!(all.ids, None);
    assert!(all.relaxed);
    // I2: a group of counterparties is never offered (no chip for it).
    assert_eq!(all.is_group, Some(false));
    assert!(all.applied.is_empty());
}

#[test]
fn predicate_chips_show_labels_months_names_and_flags_not_codes() {
    let mut t = app();
    let f = fixture(&mut t);
    let chip = |field: &str, values: Value| {
        let r = ChoiceRequest {
            form: ChoiceForm::Document("test_chips".into()),
            field: field.into(),
            table: None,
            org: Some(f.org),
            date: Some(date("2026-03-10")),
            values: values.as_object().cloned().unwrap_or_default(),
            row: None,
        };
        let c = t.read(|ctx| list_conds(ctx, &r, true));
        let a = c.applied.iter().find(|a| a.param == "@named").unwrap();
        (a.label.clone(), a.value.clone())
    };
    assert_eq!(
        chip("byLabel", json!({})),
        (
            "Назва містить".to_string(),
            "«Офіс» (офісні партнери)".to_string()
        )
    );
    assert_eq!(
        chip("byMonth", json!({"month": "2026-03"})).1,
        "березень 2026"
    );
    assert_eq!(
        chip("byItem", json!({"cp": f.office.to_string()})).1,
        "ТОВ «Офіс-Центр»"
    );
    assert_eq!(chip("byFlag", json!({})).1, "так");
}

#[test]
fn the_picker_lists_only_the_contracts_of_the_supplier() {
    let mut t = app();
    let f = fixture(&mut t);
    let choice = |cp: Option<Id>| {
        json!({"form": "document:test_purchase", "field": "contract", "org": f.org,
               "date": "2026-03-10", "values": {"counterparty": cp}})
    };
    let v = t.ok(
        "catalog.list",
        json!({"type": "contract", "choice": choice(Some(f.office))}),
    );
    assert_eq!(ids(&v), vec![f.office_buy.to_string()]);
    assert_eq!(v["applied"].as_array().unwrap().len(), 3);
    // Without a supplier: purchase contracts of this organization only.
    let v = t.ok(
        "catalog.list",
        json!({"type": "contract", "choice": choice(None)}),
    );
    let mut got = ids(&v);
    got.sort();
    let mut want = vec![f.office_buy.to_string(), f.sweet_buy.to_string()];
    want.sort();
    assert_eq!(got, want);
    // A bad context is a field error of `choice.*`.
    let e = t.err(
        "catalog.list",
        json!({"type": "contract", "choice": {"form": "document:nope", "field": "x"}}),
    );
    assert_eq!(e.code, 1001);
    assert!(e.message.contains("choice.form"), "{}", e.message);
}

fn recalc(t: &mut TestApp, doc: Value, changed: &[&str]) -> Value {
    t.ok("doc.recalculate", json!({"doc": doc, "changed": changed}))
}

#[test]
fn changing_the_supplier_clears_the_contract_and_fills_the_only_one() {
    let mut t = app();
    let f = fixture(&mut t);
    let doc = t.doc_json(
        "test_purchase",
        f.org,
        "2026-03-10",
        json!({"counterparty": f.office}),
        json!({}),
    );
    // The only purchase contract of the supplier is filled in.
    let d = recalc(&mut t, doc, &["counterparty"]);
    assert_eq!(d["header"]["contract"], json!(f.office_buy.to_string()));
    assert!(
        d.get("choiceNotices")
            .is_none_or(|n| n.as_array().unwrap().is_empty())
    );
    // Another supplier clears and refills the contract in the same step; the notice names the new
    // contract instead of advising «Оберіть договір» after a substitution.
    let mut doc = d.clone();
    doc["header"]["counterparty"] = json!(f.sweet);
    let d = recalc(&mut t, doc.clone(), &["counterparty"]);
    assert_eq!(d["header"]["contract"], json!(f.sweet_buy.to_string()));
    let notices = d["choiceNotices"].as_array().unwrap();
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(notices[0]["field"], "contract");
    let name = |id: Id| t.read(|ctx| Ok(ctx.catalog_item(&id)?.name));
    assert_eq!(
        notices[0]["message"],
        format!(
            "Договір «{}» укладено з іншим контрагентом — замінено на «{}»",
            name(f.office_buy),
            name(f.sweet_buy)
        )
    );
    // With two purchase contracts for the new supplier, the contract stays blank, the notice keeps
    // the reason, and the accountant chooses.
    t.contract(f.org, engine::typed::Ref::new(f.sweet), "OTHER");
    let d = recalc(&mut t, doc, &["counterparty"]);
    assert_eq!(d["header"].get("contract"), None, "{d}");
    assert!(
        d["choiceNotices"][0]["message"]
            .as_str()
            .unwrap()
            .starts_with("Поле «Договір» очищено: договір «"),
        "{d}"
    );
    // Without `changed` nothing is cleared: a wrong contract stays as entered.
    let mut doc = d.clone();
    doc["header"]["contract"] = json!(f.office_sale);
    let d = recalc(&mut t, doc, &[]);
    assert_eq!(d["header"]["contract"], json!(f.office_sale.to_string()));
}

#[test]
fn a_contract_fills_the_blank_supplier_and_both_changed_do_not_loop() {
    let mut t = app();
    let f = fixture(&mut t);
    // The contract first → the supplier from it (fillFrom).
    let doc = t.doc_json(
        "test_purchase",
        f.org,
        "2026-03-10",
        json!({"contract": f.sweet_buy}),
        json!({}),
    );
    let d = recalc(&mut t, doc, &["contract"]);
    assert_eq!(d["header"]["counterparty"], json!(f.sweet.to_string()));
    assert_eq!(d["header"]["contract"], json!(f.sweet_buy.to_string()));
    // The user changed both, so both values are kept (no cycle, nothing overwritten); the mismatch
    // is reported on posting.
    let doc = t.doc_json(
        "test_purchase",
        f.org,
        "2026-03-10",
        json!({"contract": f.sweet_buy, "counterparty": f.office}),
        json!({}),
    );
    let d = recalc(&mut t, doc, &["counterparty", "contract"]);
    assert_eq!(d["header"]["counterparty"], json!(f.office.to_string()));
    assert_eq!(d["header"]["contract"], json!(f.sweet_buy.to_string()));
}

#[test]
fn table_rows_follow_the_header_supplier() {
    let mut t = app();
    let f = fixture(&mut t);
    let goods = t.goods("Цукор");
    let doc = t.doc_json(
        "test_purchase",
        f.org,
        "2026-03-10",
        json!({"counterparty": f.office, "contract": f.office_buy}),
        json!({"goods": [{"item": goods, "qty": "1", "rowContract": f.office_buy}, {"item": goods, "qty": "2"}]}),
    );
    let mut doc = recalc(&mut t, doc, &["goods[1].item"]);
    assert_eq!(doc["tables"]["goods"][1].get("rowContract"), None);
    doc["header"]["counterparty"] = json!(f.sweet);
    let d = recalc(&mut t, doc, &["counterparty"]);
    for row in d["tables"]["goods"].as_array().unwrap() {
        assert_eq!(row["rowContract"], json!(f.sweet_buy.to_string()));
    }
    // Each row's contract is replaced by the only contract of the new supplier; the notice includes
    // the row and names the new contract.
    let notices = d["choiceNotices"].as_array().unwrap();
    let message = notices
        .iter()
        .find(|n| n["field"] == "goods[0].rowContract")
        .and_then(|n| n["message"].as_str())
        .unwrap_or_else(|| panic!("no notice of the first row: {notices:?}"));
    assert!(
        message.starts_with("Товари, рядок 1: договір «")
            && message.contains("укладено з іншим контрагентом — замінено на «Договір №"),
        "{message}"
    );
}

#[test]
fn posting_reports_one_message_per_field_and_a_draft_only_warns() {
    let mut t = app();
    let f = fixture(&mut t);
    let service = t.service("Доставка");
    // The sale contract of «Офіс-Центр» in a purchase.
    let doc = t.doc_json(
        "test_purchase",
        f.org,
        "2026-03-10",
        json!({"counterparty": f.office, "contract": f.office_sale, "operation": "pay"}),
        json!({"goods": [{"item": service, "qty": "1"}]}),
    );
    let e = t.err("doc.save", json!({"doc": doc.clone(), "post": true}));
    assert_eq!(e.code, 1001);
    let messages = e.data["messages"].as_array().unwrap();
    let contract: Vec<&Value> = messages
        .iter()
        .filter(|m| m["field"] == "contract")
        .collect();
    assert_eq!(contract.len(), 1, "{messages:?}");
    assert_eq!(
        contract[0]["message"],
        "Договір має бути з постачальником (вид «З постачальником» або «Інший»). Оберіть договір закупівлі."
    );
    let item = messages
        .iter()
        .find(|m| m["field"] == "goods[0].item")
        .expect("the service in the goods");
    assert!(
        item["message"].as_str().unwrap().starts_with(
            "Товари, рядок 1: поле «Номенклатура»: «Доставка» не підходить — вид: «Послуга»"
        ),
        "{item}"
    );
    // The draft is saved with warnings.
    let saved = t.save_doc(doc, false);
    let warnings = saved["warnings"].as_array().unwrap();
    assert!(
        warnings.iter().any(|w| w["field"] == "contract"),
        "{warnings:?}"
    );
    assert!(
        warnings.iter().any(|w| w["field"] == "goods[0].item"),
        "{warnings:?}"
    );
}

#[test]
fn an_element_of_another_organization_is_an_error_when_posting() {
    let mut t = app();
    let f = fixture(&mut t);
    let foreign = t.catalog("division", "Цех іншої", json!({"org": f.other_org}));
    let doc = t.doc_json(
        "test_purchase",
        f.org,
        "2026-03-10",
        json!({"counterparty": f.office, "contract": f.office_buy, "division": foreign}),
        json!({}),
    );
    let e = t.err("doc.save", json!({"doc": doc.clone(), "post": true}));
    assert_eq!(
        e.data["messages"][0],
        json!({"field": "division", "message": "Поле «Підрозділ»: «Цех іншої» належить іншій організації. Оберіть елемент організації ТОВ «Приклад».", "code": "BUSINESS_RULE", "rule": null, "params": null, "pointer": "/header/division"})
    );
    let saved = t.save_doc(doc, false);
    assert_eq!(saved["warnings"][0]["field"], "division");
}

#[test]
fn a_group_cannot_be_chosen() {
    let mut t = app();
    let f = fixture(&mut t);
    let group = t.ok(
        "catalog.save",
        json!({"type": "counterparty", "item": {"name": "Постачальники", "isGroup": true}}),
    )["id"]
        .clone();
    let v = t.ok(
        "catalog.list",
        json!({"type": "counterparty", "choice": {"form": "document:test_purchase",
               "field": "counterparty", "org": f.org, "values": {}}}),
    );
    assert!(!ids(&v).contains(&group.as_str().unwrap().to_string()));
    let doc = t.doc_json(
        "test_purchase",
        f.org,
        "2026-03-10",
        json!({"counterparty": group, "contract": f.office_buy}),
        json!({}),
    );
    let e = t.err("doc.save", json!({"doc": doc, "post": true}));
    let m = e.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["field"] == "counterparty")
        .cloned()
        .unwrap();
    assert_eq!(
        m["message"],
        "Поле «Постачальник»: «Постачальники» — група, оберіть елемент"
    );
}

#[test]
fn subconto_contract_follows_the_counterparty_and_an_account_change_clears_them() {
    let mut t = app();
    let f = fixture(&mut t);
    let warehouse = t.warehouse("Склад");
    // Дт 361 (counterparty, contract, …): the contract is chosen among those of the counterparty in
    // subconto 1.
    let r = ChoiceRequest {
        form: ChoiceForm::Document("manual_operation".into()),
        field: "drSub2".into(),
        table: Some("entries".into()),
        org: Some(f.org),
        date: Some(date("2026-03-10")),
        values: Default::default(),
        row: json!({"dr": "361", "drSub1": f.office})
            .as_object()
            .cloned(),
    };
    let c = t.read(|ctx| list_conds(ctx, &r, true));
    assert_eq!(c.data_in["counterparty"], vec![json!(f.office.to_string())]);
    assert_eq!(c.org, Some(f.org));
    assert!(c.applied.iter().any(|a| a.label == "Контрагент"));
    // Through the list: only «Офіс-Центр»'s contract with this organization that matches the side
    // of 361, that is, with a buyer (`engine.contract_kind_matches_side`).
    let v = t.ok(
        "catalog.list",
        json!({"type": "contract", "choice": {"form": "document:manual_operation", "field": "drSub2",
               "table": "entries", "org": f.org, "values": {},
               "row": {"dr": "361", "drSub1": f.office}}}),
    );
    assert_eq!(ids(&v), vec![f.office_sale.to_string()]);
    // Posting a contract of another counterparty in subconto 2 is refused.
    let entry = json!({"dr": "361", "drSub1": f.office, "drSub2": f.sweet_buy, "cr": "702", "amount": "100"});
    let doc = t.doc_json(
        "manual_operation",
        f.org,
        "2026-03-10",
        json!({}),
        json!({"entries": [entry]}),
    );
    let e = t.err("doc.save", json!({"doc": doc.clone(), "post": true}));
    let m = e.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["field"] == "entries[0].drSub2")
        .cloned()
        .unwrap_or_else(|| panic!("{e:?}"));
    let name = t.read(|ctx| ctx.catalog_item(&f.sweet_buy)).name;
    assert_eq!(
        m["message"],
        format!(
            "Проводки, рядок 1: поле «Аналітика Дт 2»: «{name}» не підходить — контрагент: ТОВ «Солодкий світ», потрібно ТОВ «Офіс-Центр»."
        )
    );
    // A subconto value of the wrong kind (a warehouse in «Контрагенти») is refused too.
    let entry = json!({"dr": "361", "drSub1": warehouse, "cr": "702", "amount": "100"});
    let bad = t.doc_json(
        "manual_operation",
        f.org,
        "2026-03-10",
        json!({}),
        json!({"entries": [entry]}),
    );
    let e = t.err("doc.save", json!({"doc": bad, "post": true}));
    assert!(
        e.data["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["field"] == "entries[0].drSub1"
                && m["message"]
                    .as_str()
                    .unwrap()
                    .contains("не є значенням аналітики «Контрагенти»")),
        "{e:?}"
    );
    // Дт 361 → 201: the subconto of the old kinds are cleared (chain sub1 → sub2).
    let mut doc = doc;
    doc["tables"]["entries"][0]["drSub2"] = json!(f.office_buy);
    doc["tables"]["entries"][0]["dr"] = json!("201");
    let d = recalc(&mut t, doc, &["entries[0].dr"]);
    let row = &d["tables"]["entries"][0];
    assert_eq!(row.get("drSub1"), None, "{row}");
    assert_eq!(row.get("drSub2"), None, "{row}");
    assert_eq!(d["choiceNotices"].as_array().unwrap().len(), 2);
}

#[test]
fn catalog_forms_take_the_organization_of_the_item() {
    let mut t = app();
    let f = fixture(&mut t);
    let shop = t.catalog("division", "Магазин", json!({"org": f.org}));
    // Another organization on the card → its division is cleared.
    let v = t.ok(
        "choice.links.calculate",
        json!({"form": "catalog:test_card", "values": {"org": f.other_org, "division": shop,
               "cp": f.office}, "changed": ["org"]}),
    );
    assert_eq!(v["changes"], json!([{"path": "division", "value": null}]));
    assert!(
        v["notices"][0]["message"]
            .as_str()
            .unwrap()
            .starts_with("Поле «Підрозділ» очищено: «Магазин» належить іншій організації"),
        "{v}"
    );
    // The counterparty of the card → its only sale contract (sale or other) of the item's org.
    let v = t.ok(
        "choice.links.calculate",
        json!({"form": "catalog:test_card", "values": {"org": f.org, "cp": f.office}, "changed": ["cp"]}),
    );
    assert_eq!(v["changes"].as_array().unwrap().len(), 1, "{v}");
    assert_eq!(v["changes"][0]["path"], "contract");
    assert!(
        v["changes"][0]["repr"]
            .as_str()
            .unwrap()
            .starts_with("Договір №")
    );
    assert_eq!(v["changes"][0]["value"], json!(f.office_sale.to_string()));
    // Save-time: a strict violation of a catalog item is an error with the `data.` path.
    let e = t.err(
        "catalog.save",
        json!({"type": "test_card", "item": {"name": "К", "data": {"org": f.other_org, "division": shop}}}),
    );
    assert_eq!(e.data["messages"][0]["field"], "data.division");
    // Documents are linked by `doc.recalculate`.
    let e = t.err(
        "choice.links.calculate",
        json!({"form": "document:test_purchase", "values": {}, "changed": ["counterparty"]}),
    );
    assert_eq!(e.code, 1001);
}

#[test]
fn the_currency_code_of_the_source_filters_the_contracts() {
    let mut t = app();
    let f = fixture(&mut t);
    let usd = t.currency("USD");
    let usd_contract = t.catalog(
        "contract",
        "Договір USD",
        json!({"org": f.org, "counterparty": f.office, "kind": "PURCHASE", "currency": usd}),
    );
    let card = t.catalog(
        "test_card",
        "Валютна",
        json!({"org": f.org, "currency": usd}),
    );
    let uah_card = t.catalog("test_card", "Гривнева", json!({"org": f.org}));
    let list = |t: &mut TestApp, card: Id| {
        let v = t.ok(
            "catalog.list",
            json!({"type": "contract", "choice": {"form": "catalog:test_pay", "field": "contract",
                   "org": f.org, "values": {"card": card}}}),
        );
        let mut got = ids(&v);
        got.sort();
        got
    };
    assert_eq!(list(&mut t, card), vec![usd_contract.to_string()]);
    let uah = list(&mut t, uah_card);
    assert!(!uah.contains(&usd_contract.to_string()));
    assert!(uah.contains(&f.office_buy.to_string()));
}

#[test]
fn meta_accounts_marks_parents_not_selectable() {
    let mut t = app();
    let rows = t.ok(
        "meta.accounts",
        json!({"prefixes": ["36"], "leafOnly": true}),
    );
    let rows = rows.as_array().unwrap();
    let get = |code: &str| rows.iter().find(|r| r["code"] == code).cloned();
    assert_eq!(get("36").unwrap()["selectable"], false);
    assert_eq!(get("361").unwrap()["selectable"], true);
    assert!(get("631").is_none());
    // Through the choice of a field: entries take only sub-accounts.
    let rows = t.ok(
        "meta.accounts",
        json!({"search": "36", "choice": {"form": "document:manual_operation", "field": "dr",
               "table": "entries", "values": {}}}),
    );
    let rows = rows.as_array().unwrap();
    assert_eq!(
        rows.iter().find(|r| r["code"] == "36").unwrap()["selectable"],
        false
    );
    // Without conditions everything is selectable.
    let rows = t.ok("meta.accounts", json!({"search": "36"}));
    assert!(
        rows.as_array()
            .unwrap()
            .iter()
            .all(|r| r["selectable"] == true)
    );
}

#[test]
fn opening_balance_contract_follows_the_row_side() {
    let mut t = app();
    let f = fixture(&mut t);
    // The row takes the «Основний договір» of the counterparty on its side, never «the only
    // contract».
    let main_buy = t.catalog(
        "contract",
        "Основний договір постачання",
        json!({"org": f.org, "counterparty": f.sweet, "kind": "PURCHASE", "main": true, "number": "О-1"}),
    );
    let doc = t.doc_json(
        "opening_balance",
        f.org,
        "2026-01-01",
        json!({}),
        json!({"settlements": [{"counterparty": f.sweet, "side": "SUPPLIER", "amount": "100"}]}),
    );
    let d = recalc(&mut t, doc, &["settlements[0].counterparty"]);
    assert_eq!(
        d["tables"]["settlements"][0]["contract"],
        json!(main_buy.to_string())
    );
    let mut doc = d;
    doc["tables"]["settlements"][0]["contract"] = json!(f.office_buy);
    let e = t.err("doc.save", json!({"doc": doc, "post": true}));
    let m = e.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["field"] == "settlements[0].contract")
        .cloned()
        .unwrap();
    assert_eq!(
        m["message"],
        "Розрахунки з контрагентами, рядок 1: договір укладено з іншим контрагентом"
    );
}

#[test]
fn no_contract_is_filled_before_the_supplier_is_chosen() {
    let mut t = app();
    let f = fixture(&mut t);
    // Although the organization has just one sale contract of «Офіс-Центр» for refunds, nothing is
    // filled without a counterparty: autoFill waits for the owner (as «основний договір» does).
    let doc = t.doc_json(
        "test_purchase",
        f.org,
        "2026-03-10",
        json!({"operation": "refund"}),
        json!({}),
    );
    let d = recalc(&mut t, doc, &["operation"]);
    assert_eq!(d["header"].get("payContract"), None, "{d}");
    assert_eq!(d["header"].get("contract"), None, "{d}");
    assert_eq!(d["header"].get("counterparty"), None, "{d}");
    // With the counterparty the only fitting contract is taken.
    let mut doc = d;
    doc["header"]["counterparty"] = json!(f.office);
    let d = recalc(&mut t, doc, &["counterparty"]);
    assert_eq!(d["header"]["payContract"], json!(f.office_sale.to_string()));
    assert_eq!(d["header"]["contract"], json!(f.office_buy.to_string()));
}

#[test]
fn policy_options_are_chosen_within_the_organization() {
    let mut t = app();
    let f = fixture(&mut t);
    let own = t.catalog("division", "Цех", json!({"org": f.org}));
    t.catalog("division", "Цех іншої", json!({"org": f.other_org}));
    let v = t.ok(
        "catalog.list",
        json!({"type": "division", "choice": {"form": "policy:test", "field": "defaultDivision",
               "org": f.org, "values": {}}}),
    );
    assert_eq!(ids(&v), vec![own.to_string()]);
    let opt = t
        .ok("meta.policyOptions", json!({}))
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["field"]["name"] == "defaultDivision")
        .map(|o| o["field"]["choice"].clone());
    assert_eq!(
        opt,
        Some(json!([
            {"param": "$org", "context": "ORG", "implicit": true},
            {"param": "$isGroup", "value": false, "implicit": true}
        ]))
    );
}

#[test]
fn list_conditions_carry_the_target_type_of_the_field() {
    // The target type of the field travels with the conditions. Without it `doc.list {choice}` with
    // no `types` would return documents of every type. A catalog list of another type is rejected.
    let mut t = app();
    let f = fixture(&mut t);
    let conds = req(&t, "base", f.org, json!({}));
    assert_eq!(conds.doc_type.as_deref(), Some("test_purchase"));
    assert_eq!(conds.catalog_type, None);
    let conds = req(&t, "contract", f.org, json!({"counterparty": f.office}));
    assert_eq!(conds.catalog_type.as_deref(), Some("contract"));
    assert_eq!(conds.doc_type, None);
    t.read(|ctx| conds.check_catalog_type(ctx.app(), "contract"));
    let e = t
        .read(|ctx| Ok(conds.check_catalog_type(ctx.app(), "counterparty")))
        .unwrap_err();
    match e {
        Error::Validation { messages } => {
            assert_eq!(messages[0].field, "choice.field");
            assert_eq!(
                messages[0].message,
                "Поле «Контекст вибору»: значення поля обирають з довідника «Договори», а список запитано з довідника «Контрагенти»"
            );
        }
        other => panic!("expected a validation error, got {other:?}"),
    }
}

#[test]
fn meta_accounts_prefixes_narrow_the_choice_of_the_field() {
    // `prefixes` narrow the choice of the `$account` condition of the field. Added to it (a union),
    // they would let a bank account be given 361.
    let mut t = app();
    let choice = json!({"form": "catalog:test_card", "field": "bankAccount", "values": {}});
    let selectable = |rows: &Value| -> Vec<String> {
        rows.as_array()
            .unwrap()
            .iter()
            .filter(|r| r["selectable"] == true)
            .map(|r| r["code"].as_str().unwrap().to_string())
            .collect()
    };
    let alone = t.ok("meta.accounts", json!({"choice": choice}));
    let alone = selectable(&alone);
    assert!(alone.contains(&"311".to_string()), "{alone:?}");
    assert!(alone.iter().all(|c| c.starts_with("31")), "{alone:?}");
    // Disjoint prefixes: nothing to choose.
    let rows = t.ok(
        "meta.accounts",
        json!({"choice": choice, "prefixes": ["36"]}),
    );
    assert_eq!(rows, json!([]));
    // A narrower prefix: only its accounts.
    let rows = t.ok(
        "meta.accounts",
        json!({"choice": choice, "prefixes": ["311"]}),
    );
    let narrowed = selectable(&rows);
    assert!(!narrowed.is_empty(), "{rows}");
    assert!(
        narrowed.iter().all(|c| c.starts_with("311")),
        "{narrowed:?}"
    );
    // A wider prefix keeps the field's condition.
    let rows = t.ok(
        "meta.accounts",
        json!({"choice": choice, "prefixes": ["3"]}),
    );
    assert_eq!(selectable(&rows), alone);
}

#[test]
fn choice_links_take_the_rows_from_the_values() {
    // `table` / `row` were accepted but never read: they are gone from the input and the
    // description; a stray one is refused like any unknown key.
    let mut t = app();
    let discover = t.ok("rpc.discover", json!({}));
    let links = discover["methods"]
        .as_array()
        .and_then(|m| m.iter().find(|m| m["name"] == "choice.links.calculate"))
        .cloned()
        .expect("choice.links.calculate is in rpc.discover");
    let input = engine::platform::api::openrpc::livr_schema(&links);
    let input = input.as_object().unwrap();
    assert!(
        !input.contains_key("table") && !input.contains_key("row"),
        "{links}"
    );
    let description = links["description"]
        .as_str()
        .or(links["summary"].as_str())
        .unwrap_or_default();
    assert!(
        !description.contains("table") && !description.contains("row"),
        "{links}"
    );
    let f = fixture(&mut t);
    let e = t.err(
        "choice.links.calculate",
        json!({"form": "catalog:test_card", "values": {"org": f.org, "cp": f.office},
               "table": "rows", "row": {"cp": f.sweet}, "changed": ["cp"]}),
    );
    assert_eq!(e.code, 1001, "{e:?}");
    let unknown: Vec<&str> = e.data["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["code"] == "UNKNOWN_FIELD")
        .filter_map(|m| m["field"].as_str())
        .collect();
    assert_eq!(unknown, ["table", "row"], "{e:?}");
    let v = t.ok(
        "choice.links.calculate",
        json!({"form": "catalog:test_card", "values": {"org": f.org, "cp": f.office},
               "changed": ["cp"]}),
    );
    assert_eq!(
        v["changes"][0]["value"],
        json!(f.office_sale.to_string()),
        "{v}"
    );
}

/// [`nobody`] of one employee: nobody works.
fn nobody_holds(_: &dyn engine::InteractiveReads, _q: &engine::ChoiceHolds<'_>) -> Result<bool> {
    Ok(false)
}

/// The test provider's «Працює на дату»: nobody works.
fn nobody(_: &ReadCtx<'_>, _: &Id, _: &Value, _: Option<chrono::NaiveDate>) -> Result<HashSet<Id>> {
    Ok(HashSet::new())
}

/// A trip whose driver is chosen by «працює на дату», the predicate that the core names for its
/// `employee` card (`engine::people::EMPLOYED_ON`), with or without the module that evaluates it.
fn trip(provided: bool) -> TestApp {
    TestApp::builder()
        .configure(move |m| {
            if provided {
                m.contribute::<engine::app::ChoicePredicates>(
                    EMPLOYED_ON.provide(nobody, nobody_holds),
                );
            }
            m.document(FnDocument::new(
                DocumentTypeMeta::new("test_trip", "Поїздка", "Поїздки", "test").field(
                    FieldMeta::reference("driver", "Водій", "employee")
                        .choice(EMPLOYED_ON.by_context(ChoiceContextKey::Date).soft()),
                ),
                |_, _| Ok(MovementSet::new()),
            ));
        })
        .build()
}

fn driver_conds(t: &mut TestApp) -> engine::ListConds {
    let org = t.org("ТОВ «Приклад»");
    let r = ChoiceRequest {
        form: ChoiceForm::Document("test_trip".into()),
        field: "driver".into(),
        table: None,
        org: Some(org),
        date: Some(date("2026-03-10")),
        values: Default::default(),
        row: None,
    };
    t.read(|ctx| list_conds(ctx, &r, true))
}

#[test]
fn a_predicate_of_the_core_is_not_applied_without_its_provider() {
    // The metadata is the same as for the condition named by its code, so the client sees no
    // difference.
    assert_eq!(
        serde_json::to_value(EMPLOYED_ON.by_context(ChoiceContextKey::Date).soft()).unwrap(),
        serde_json::to_value(ChoiceParam::context("@employedOn", ChoiceContextKey::Date).soft())
            .unwrap()
    );
    assert_eq!(
        serde_json::to_value(EMPLOYED_ON.by_field("to")).unwrap(),
        serde_json::to_value(ChoiceParam::field("@employedOn", "to")).unwrap()
    );
    // Without the module of the personnel records the application builds and the picker of the
    // driver is not filtered: no ids, no chip.
    let mut t = trip(false);
    let c = driver_conds(&mut t);
    assert_eq!(c.ids, None);
    assert!(c.applied.iter().all(|a| a.param != "@employedOn"));
    // With the module, the same condition filters, under the core's label.
    let mut t = trip(true);
    let c = driver_conds(&mut t);
    assert_eq!(c.ids, Some(HashSet::new()));
    let chip = c.applied.iter().find(|a| a.param == "@employedOn").unwrap();
    assert_eq!(chip.label, "Працює на дату");
    assert!(!chip.strict);
}
