//! Documents «на підставі»: one typed factory per base document type (`impl FromBasis<B>`,
//! `engine::typed::aggregate`):
//!
//! * «Повернення поклажодавцю» на підставі «Прийняття на зберігання»: takes the owner, the place
//!   and the values from the acceptance; only a posted acceptance can be the base; the return has
//!   the same owner as the base;
//! * «Прийняття на зберігання» на підставі a return to a supplier: a document of another module,
//!   known only by its capability and read through the core view (`ByCap<…>`).

use engine::caps::Cap;
use engine::prelude::*;
use engine::settlements::Side;
use engine::testing::{FnDocument, TestApp};
use mod_template::TemplateModule;
use pretty_assertions::assert_eq;

use super::support::{post, receipt, world, world_on};

#[test]
fn a_return_is_entered_on_the_basis_of_an_acceptance() {
    let mut w = world();
    let act = receipt(&mut w);
    let draft = w.t.ok(
        "doc.new",
        json!({"type": "template.operation", "org": w.org, "basedOn": act, "date": "2026-03-20"}),
    );
    let h = &draft["header"];
    assert_eq!(h["kind"], json!("RETURN"));
    assert_eq!(h["counterparty"], json!(w.owner.to_string()));
    assert_eq!(h["place"], json!(w.place.to_string()));
    let goods = draft["tables"]["goods"].as_array().expect("goods");
    let rows: Vec<(String, String, String, String)> = goods
        .iter()
        .map(|r| {
            let s = |k: &str| r[k].as_str().unwrap_or_default().to_string();
            (s("item"), s("qty"), s("price"), s("amount"))
        })
        .collect();
    assert_eq!(
        rows,
        vec![
            (
                w.wheat.to_string(),
                "12000.000".to_string(),
                "8.5000".to_string(),
                "102000.00".to_string()
            ),
            (
                w.bags.to_string(),
                "400.000".to_string(),
                "6.2500".to_string(),
                "2500.00".to_string()
            ),
        ]
    );
    assert_eq!(draft["totals"]["total"], json!("104500.00"));
    // The return is posted as it is: 023 is credited with what was accepted.
    let saved = w.t.ok("doc.save", json!({"doc": draft, "post": true}));
    assert_eq!(saved["status"], json!("POSTED"));
}

#[test]
fn a_return_is_not_a_base_and_the_owner_is_the_owner_of_the_base() {
    let mut w = world();
    let act = receipt(&mut w);
    let wheat = w.wheat;
    let back = post(&mut w, "2026-03-10", "RETURN", &[(wheat, "100", "8.50")]);
    let e = w.t.err(
        "doc.new",
        json!({"type": "template.operation", "org": w.org, "basedOn": back}),
    );
    assert!(
        e.message
            .contains("Повернення вводять на підставі акта прийняття на зберігання"),
        "{e:?}"
    );
    let other = w.t.catalog(
        "counterparty",
        "ТОВ «Інший поклажодавець»",
        json!({"kind": "LEGAL", "edrpou": "43100001"}),
    );
    let mut draft = w.t.ok(
        "doc.new",
        json!({"type": "template.operation", "org": w.org, "basedOn": act, "date": "2026-03-20"}),
    );
    draft["header"]["counterparty"] = json!(other);
    let e = w.t.err("doc.save", json!({"doc": draft}));
    assert_eq!(e.code, 1001, "{e:?}");
    assert_eq!(
        e.data["messages"][0]["field"],
        json!("counterparty"),
        "{e:?}"
    );
}

/// The template plus a test's return to a supplier: a document of another module (the test module)
/// with the capability `SupplyReturn(Supplier)` and the fields of `DealView`. `build` checks that
/// it has them, so the template can read its supplier without knowing the type.
fn with_a_return_to_a_supplier() -> TestApp {
    TestApp::builder()
        .platform(print::PrintModule)
        .module(TemplateModule)
        .configure(|app| {
            app.document(FnDocument::new(
                DocumentTypeMeta::of(
                    "test_supplier_return",
                    "Повернення постачальнику (тест)",
                    "Повернення постачальникам (тест)",
                )
                .capability(Cap::SupplyReturn(Side::Supplier))
                // The party the settlements are with (D05: a deal view reads the deal party).
                .field(
                    FieldMeta::reference("counterparty", "Контрагент", "counterparty")
                        .party(engine::meta::PartyMeta::default().settles()),
                )
                .field(FieldMeta::reference("contract", "Договір", "contract")),
                |_ctx, _doc| Ok(MovementSet::new()),
            ));
        })
        .build()
}

#[test]
fn an_acceptance_is_entered_on_the_basis_of_a_return_to_a_supplier() {
    let mut w = world_on(with_a_return_to_a_supplier());
    let supplier = w.t.counterparty("ТОВ «Постачальник»");
    let ret = w.t.doc_json(
        "test_supplier_return",
        w.org,
        "2026-03-10",
        json!({"counterparty": supplier}),
        json!({}),
    );
    // A draft return cannot be a base: the goods have not left the balance sheet yet.
    let draft = w.t.save_doc(ret, false);
    let e = w.t.err(
        "doc.new",
        json!({"type": "template.operation", "org": w.org, "basedOn": draft["id"]}),
    );
    assert_eq!(e.code, 1006, "{e:?}");
    assert!(
        e.message.contains("зараз не можна ввести на підставі"),
        "{e:?}"
    );
    // posted: the supplier is the owner of the goods kept for them
    let posted = w.t.ok("doc.post", json!({"id": draft["id"]}));
    assert_eq!(posted["status"], json!("POSTED"));
    let act = w.t.ok(
        "doc.new",
        json!({"type": "template.operation", "org": w.org, "basedOn": draft["id"], "date": "2026-03-10"}),
    );
    assert_eq!(act["header"]["kind"], json!("RECEIPT"));
    assert_eq!(act["header"]["counterparty"], json!(supplier.to_string()));
    // The view has no rows: the storekeeper enters the values kept.
    assert_eq!(act["tables"]["goods"], json!([]));
}
