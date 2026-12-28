//! The mirror direction over RPC: a base document keeps its side while posted documents entered on
//! it declare that side (`engine::platform::meta::base_side::reverse_errors`, `reverse_states`).

use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};

/// `t_bill` is a base document with a counterparty; `t_pay` is entered on it, and its counterparty
/// is that of the bill (`.base_side`).
fn app() -> TestApp {
    TestApp::builder()
        .configure(|app| {
            app.document(FnDocument::new(
                DocumentTypeMeta::new("t_bill", "Рахунок", "Рахунки", "test")
                    .not_postable()
                    .number_prefix("РХ-")
                    .field(
                        FieldMeta::reference("counterparty", "Контрагент", "counterparty")
                            .party(engine::meta::PartyMeta::default().settles()),
                    ),
                |_, _| Ok(MovementSet::new()),
            ));
            app.document(FnDocument::new(
                DocumentTypeMeta::new("t_pay", "Оплата", "Оплати", "test")
                    .number_prefix("ОП-")
                    .based_on(&["t_bill"])
                    .base_side(BaseSide::header("counterparty"))
                    // The date: not what these tests check.
                    .base_date(BaseDate::may_precede("the bill only fills the payment"))
                    .field(
                        FieldMeta::reference("counterparty", "Контрагент", "counterparty")
                            .party(engine::meta::PartyMeta::default().settles()),
                    ),
                |_, _| Ok(MovementSet::new()),
            ));
        })
        .build()
}

#[test]
fn the_side_of_a_base_with_a_posted_document_on_it_does_not_change() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let (first, second) = (t.counterparty("Перший"), t.counterparty("Другий"));
    let bill = t.save_doc(
        t.doc_json(
            "t_bill",
            org,
            "2026-03-01",
            json!({"counterparty": first}),
            json!({}),
        ),
        false,
    );
    let mut pay = t.doc_json(
        "t_pay",
        org,
        "2026-03-02",
        json!({"counterparty": first}),
        json!({}),
    );
    pay["basedOn"] = bill["id"].clone();
    let pay = t.save_doc(pay, true);

    // Read-only while the payment is posted, with the payment named.
    let got = t.ok("doc.get", json!({"id": bill["id"]}));
    assert_eq!(
        got["fieldStates"]["counterparty"]["readOnly"],
        json!(true),
        "{got}"
    );
    assert!(
        got["fieldStates"]["counterparty"]["hint"]
            .as_str()
            .is_some_and(|h| h.contains("На підставі цього документа введено «Оплата")),
        "{got}"
    );

    // A different counterparty on the bill gives 1001 on the field.
    let mut changed = got.clone();
    changed["header"]["counterparty"] = json!(second);
    let e = t.err("doc.save", json!({"doc": changed}));
    assert_eq!(e.code, 1001, "{} {}", e.message, e.data);
    let data = e.data.to_string();
    assert!(data.contains("counterparty"), "{data}");
    assert!(
        data.contains("На підставі цього документа введено «Оплата")
            && data.contains("і їхня сторона — «Перший»")
            && data.contains("Спершу скасуйте їх проведення"),
        "{data}"
    );
    // The same side and the other fields stay editable.
    t.ok("doc.save", json!({"doc": got}));

    // With the payment unposted, the bill changes and the field is free; the draft is not posted
    // with a side other than the base document's.
    t.ok("doc.unpost", json!({"id": pay["id"]}));
    let got = t.ok("doc.get", json!({"id": bill["id"]}));
    assert!(got["fieldStates"].get("counterparty").is_none(), "{got}");
    let mut changed = got.clone();
    changed["header"]["counterparty"] = json!(second);
    t.ok("doc.save", json!({"doc": changed}));
    let e = t.err("doc.post", json!({"id": pay["id"]}));
    assert_eq!(e.code, 1001, "{} {}", e.message, e.data);
}

/// The messages of a 1001 error on the field `field`.
fn messages_of(data: &Value, field: &str) -> Vec<String> {
    data["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["field"] == json!(field))
        .filter_map(|m| m["message"].as_str().map(str::to_string))
        .collect()
}

/// The counterparty of `doc` taken from its contract (the recalculation of a side derived from
/// another field, as the performer of an act from its contract).
fn counterparty_of_contract(ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
    let Some(id) = doc.header.get_id("contract")? else {
        return Ok(());
    };
    let cp = ctx
        .catalog_item_opt(&id)?
        .and_then(|c| c.data.get_id("counterparty").ok().flatten());
    doc.header.put("counterparty", cp);
    Ok(())
}

/// The fields of a document whose counterparty is derived from its contract: read-only, filled
/// from it (`FieldMeta::derived_from`).
fn with_derived_side(meta: DocumentTypeMeta) -> DocumentTypeMeta {
    meta.field(FieldMeta::reference("contract", "Договір", "contract"))
        .field(
            FieldMeta::reference("counterparty", "Виконавець", "counterparty")
                .party(engine::meta::PartyMeta::default().settles())
                .read_only()
                .fill_from("contract", "counterparty"),
        )
}

/// `t_act` is a base document whose side (the counterparty) is derived from its contract; `t_pay`
/// is entered on it, and its counterparty is that of the act; `t_copy` is entered on it too, as the
/// very operation of the act: its own counterparty is derived from its contract and is that of the
/// act, read-only (`.fixed()`).
fn derived_app() -> TestApp {
    TestApp::builder()
        .configure(|app| {
            app.document(
                FnDocument::new(
                    with_derived_side(
                        DocumentTypeMeta::new("t_act", "Акт", "Акти", "test").number_prefix("АК-"),
                    ),
                    |_, _| Ok(MovementSet::new()),
                )
                .with_recalc(counterparty_of_contract),
            );
            app.document(FnDocument::new(
                DocumentTypeMeta::new("t_pay", "Оплата", "Оплати", "test")
                    .number_prefix("ОП-")
                    .based_on(&["t_act"])
                    .base_side(BaseSide::header("counterparty"))
                    // The date: not what these tests check.
                    .base_date(BaseDate::may_precede("the act only fills the payment"))
                    .field(
                        FieldMeta::reference("counterparty", "Контрагент", "counterparty")
                            .party(engine::meta::PartyMeta::default().settles()),
                    ),
                |_, _| Ok(MovementSet::new()),
            ));
            app.document(
                FnDocument::new(
                    with_derived_side(
                        DocumentTypeMeta::new("t_copy", "Копія", "Копії", "test")
                            .number_prefix("КП-")
                            .based_on(&["t_act"])
                            .base_side(BaseSide::header("counterparty").fixed())
                            // The date: not what these tests check.
                            .base_date(BaseDate::may_precede("the act only fills the copy")),
                    ),
                    |_, _| Ok(MovementSet::new()),
                )
                .with_recalc(counterparty_of_contract),
            );
        })
        .build()
}

#[test]
fn a_side_derived_from_the_contract_locks_the_contract_of_the_base() {
    let mut t = derived_app();
    let org = t.org("ТОВ «Тест»");
    let (first, second) = (t.counterparty("Перший"), t.counterparty("Другий"));
    let (c1, c2) = (
        t.contract(org, engine::typed::Ref::new(first), "OTHER"),
        t.contract(org, engine::typed::Ref::new(second), "OTHER"),
    );
    let act = t.save_doc(
        t.doc_json(
            "t_act",
            org,
            "2026-03-01",
            json!({"contract": c1}),
            json!({}),
        ),
        true,
    );
    assert_eq!(act["header"]["counterparty"], json!(first), "{act}");
    let mut pay = t.doc_json(
        "t_pay",
        org,
        "2026-03-02",
        json!({"counterparty": first}),
        json!({}),
    );
    pay["basedOn"] = act["id"].clone();
    let pay = t.save_doc(pay, true);

    // The contract, the field the accountant changes, is read-only, with the payment named and the
    // side the contract gives; the side itself is read-only too.
    let got = t.ok("doc.get", json!({"id": act["id"]}));
    let states = &got["fieldStates"];
    assert_eq!(states["contract"]["readOnly"], json!(true), "{got}");
    assert!(
        states["contract"]["hint"].as_str().is_some_and(|h| h
            .contains("На підставі цього документа введено «Оплата")
            && h.contains("з нього береться «Виконавець»")),
        "{got}"
    );
    assert_eq!(states["counterparty"]["readOnly"], json!(true), "{got}");

    // In a closed period the whole form says why, and the fields do not repeat it.
    t.set_lock(org, Some("2026-03-31"));
    let locked = t.ok("doc.get", json!({"id": act["id"]}));
    let states = &locked["fieldStates"];
    assert_eq!(states[""]["cause"], json!("PERIOD_LOCKED"), "{locked}");
    assert_eq!(states["contract"]["readOnly"], json!(true), "{locked}");
    assert!(states["contract"].get("hint").is_none(), "{locked}");
    assert!(states["counterparty"].get("hint").is_none(), "{locked}");
    t.set_lock(org, None);

    // Another contract gives 1001 under the contract, not under the read-only performer.
    let mut changed = got.clone();
    changed["header"]["contract"] = json!(c2);
    let e = t.err("doc.save", json!({"doc": changed}));
    assert_eq!(e.code, 1001, "{} {}", e.message, e.data);
    let text = messages_of(&e.data, "contract").join(" ");
    assert!(
        text.contains("і їхня сторона — «Перший»")
            && text.contains("«Договір» не змінюють — з цього поля береться «Виконавець»"),
        "{}",
        e.data
    );
    assert!(
        messages_of(&e.data, "counterparty").is_empty(),
        "{}",
        e.data
    );

    // With the payment unposted, the contract is free again.
    t.ok("doc.unpost", json!({"id": pay["id"]}));
    let got = t.ok("doc.get", json!({"id": act["id"]}));
    assert!(got["fieldStates"].get("contract").is_none(), "{got}");
    let mut changed = got.clone();
    changed["header"]["contract"] = json!(c2);
    let saved = t.ok("doc.save", json!({"doc": changed}));
    assert_eq!(saved["header"]["counterparty"], json!(second), "{saved}");
}

#[test]
fn a_fixed_side_derived_from_the_contract_locks_the_contract_of_the_document() {
    let mut t = derived_app();
    let org = t.org("ТОВ «Тест»");
    let (first, second) = (t.counterparty("Перший"), t.counterparty("Другий"));
    let (c1, c2) = (
        t.contract(org, engine::typed::Ref::new(first), "OTHER"),
        t.contract(org, engine::typed::Ref::new(second), "OTHER"),
    );
    let act = t.save_doc(
        t.doc_json(
            "t_act",
            org,
            "2026-03-01",
            json!({"contract": c1}),
            json!({}),
        ),
        false,
    );
    let mut copy = t.doc_json(
        "t_copy",
        org,
        "2026-03-02",
        json!({"contract": c1}),
        json!({}),
    );
    copy["basedOn"] = act["id"].clone();
    let copy = t.save_doc(copy, false);

    let got = t.ok("doc.get", json!({"id": copy["id"]}));
    let states = &got["fieldStates"];
    assert_eq!(states["counterparty"]["readOnly"], json!(true), "{got}");
    assert_eq!(states["contract"]["readOnly"], json!(true), "{got}");
    assert!(
        states["contract"]["hint"]
            .as_str()
            .is_some_and(|h| h
                .contains("З цього поля береться «Виконавець» — сторона документа-підстави «Акт")),
        "{got}"
    );

    // With another contract, the recalculated side differs from the base document: 1001 under the
    // contract.
    let mut changed = got.clone();
    changed["header"]["contract"] = json!(c2);
    let e = t.err("doc.save", json!({"doc": changed}));
    assert_eq!(e.code, 1001, "{} {}", e.message, e.data);
    assert!(
        messages_of(&e.data, "contract")
            .join(" ")
            .contains("Документ введено на підставі «Акт"),
        "{}",
        e.data
    );
    assert!(
        messages_of(&e.data, "counterparty").is_empty(),
        "{}",
        e.data
    );
}

/// `t_roll` is a base document whose sides are a computed column (`taxes.who`, the distinct `who`
/// of its accruals, `computed_from(&["accruals.who"])`); `t_out` is entered on it, and the `who` of
/// each row is one of them (`BaseSide::base_column`).
fn roll_app() -> TestApp {
    TestApp::builder()
        .configure(|app| {
            app.document(
                FnDocument::new(
                    DocumentTypeMeta::new("t_roll", "Відомість", "Відомості", "test")
                        .number_prefix("ВД-")
                        .table(TableMeta::new(
                            "accruals",
                            "Нарахування",
                            vec![FieldMeta::reference("who", "Працівник", "counterparty")],
                        ))
                        .table(TableMeta::new(
                            "taxes",
                            "Утримання",
                            vec![
                                FieldMeta::reference("who", "Працівник", "counterparty")
                                    .read_only()
                                    .computed_from(&["accruals.who"]),
                            ],
                        )),
                    |_, _| Ok(MovementSet::new()),
                )
                .with_recalc(|_, doc| {
                    let mut seen: Vec<serde_json::Value> = Vec::new();
                    for r in doc.rows("accruals") {
                        if let Some(v) = r.get("who")
                            && !seen.contains(v)
                        {
                            seen.push(v.clone());
                        }
                    }
                    let rows = seen
                        .into_iter()
                        .map(|v| {
                            let mut r = Row::new();
                            r.insert("who".to_string(), v);
                            r
                        })
                        .collect();
                    doc.tables.insert("taxes".into(), rows);
                    Ok(())
                }),
            );
            app.document(FnDocument::new(
                DocumentTypeMeta::new("t_out", "Виплата", "Виплати", "test")
                    .number_prefix("ВП-")
                    .based_on(&["t_roll"])
                    .base_side(BaseSide::column("rows", "who").base_column("taxes", "who"))
                    // The date: not what these tests check.
                    .base_date(BaseDate::may_precede("the roll only fills the payout"))
                    .table(TableMeta::new(
                        "rows",
                        "Рядки",
                        vec![FieldMeta::reference("who", "Працівник", "counterparty")],
                    )),
                |_, _| Ok(MovementSet::new()),
            ));
        })
        .build()
}

#[test]
fn a_side_computed_from_a_table_locks_its_rows() {
    let mut t = roll_app();
    let org = t.org("ТОВ «Тест»");
    let (first, second, third) = (
        t.counterparty("Перший"),
        t.counterparty("Другий"),
        t.counterparty("Третій"),
    );
    let roll = t.save_doc(
        t.doc_json(
            "t_roll",
            org,
            "2026-03-01",
            json!({}),
            json!({"accruals": [{"who": first}, {"who": second}]}),
        ),
        true,
    );
    let mut out = t.doc_json(
        "t_out",
        org,
        "2026-03-02",
        json!({}),
        json!({"rows": [{"who": first}]}),
    );
    out["basedOn"] = roll["id"].clone();
    t.save_doc(out, true);

    // The employee in the accruals whom the payment pays (where the accountant changes the side) is
    // read-only; the other one is free.
    let got = t.ok("doc.get", json!({"id": roll["id"]}));
    let states = &got["fieldStates"];
    assert_eq!(states["accruals/0/who"]["readOnly"], json!(true), "{got}");
    assert!(states.get("accruals/1/who").is_none(), "{got}");
    assert!(
        states["accruals/0/who"]["hint"]
            .as_str()
            .is_some_and(|h| h.contains("На підставі цього документа введено «Виплата")),
        "{got}"
    );

    // Replacing the employee who is paid nothing saves.
    let mut changed = got.clone();
    changed["tables"]["accruals"][1]["who"] = json!(third);
    let got = t.ok("doc.save", json!({"doc": changed}));

    // Replacing the paid employee in the accruals gives 1001 on the accruals, not on the computed
    // table.
    let mut changed = got.clone();
    changed["tables"]["accruals"][0]["who"] = json!(second);
    let e = t.err("doc.save", json!({"doc": changed}));
    assert_eq!(e.code, 1001, "{} {}", e.message, e.data);
    assert!(
        messages_of(&e.data, "accruals")
            .join(" ")
            .contains("і їхня сторона — «Перший»: поки вони проведені, «Працівник» (таблиця «Нарахування») не змінюють"),
        "{}",
        e.data
    );
    assert!(messages_of(&e.data, "taxes").is_empty(), "{}", e.data);
}
