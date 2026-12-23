//! The rules derived from the mirror of `template.balance` (Закон № 996-XIV ст. 9 ч. 3 абз. 2): a
//! document that posts to 023 without the matching register movement is rolled back (1008), the
//! core's opening balances move the register as the declaration says, and a manual operation is
//! rejected with a pointer to the document to use. The public API cannot break the rules (the
//! module's document always writes both), so the violations come from a test document
//! (`FnDocument::checked`, judged by every rule like a module's document).

use engine::prelude::*;
use engine::testing::FnDocument;
use engine::typed::Ref;
use mod_template::TemplateModule;
use pretty_assertions::assert_eq;

use super::support::{a, q, receipt, world};

/// The template plus a test document that posts `qty` / `amount` to 023 and moves the register by
/// `moved` (`None` means no movement).
fn with_test_document(moved: Option<(&'static str, &'static str)>) -> engine::testing::TestApp {
    engine::testing::TestApp::builder()
        .platform(print::PrintModule)
        .module(TemplateModule)
        .configure(move |app| {
            app.document(
                FnDocument::new(
                    DocumentTypeMeta::new("test_custody", "Тест", "Тести", "test")
                        .moves(&["template.balance"])
                        .field(FieldMeta::reference("item", "Цінність", "item"))
                        .field(FieldMeta::reference(
                            "owner",
                            "Поклажодавець",
                            "counterparty",
                        )),
                    move |ctx, doc| {
                        let chart = ctx.chart()?;
                        let item = doc.header.req_id("item", "")?;
                        let owner = doc.header.req_id("owner", "")?;
                        let mut set = MovementSet::new();
                        set.entry(
                            GlEntry::debit_only("023", a("85.00"))
                                .dr_by_kind(&chart, [("item", item), ("counterparty", owner)])
                                .dr_qty(q("10")),
                        );
                        if let Some((qty, amount)) = moved {
                            set.movement(mod_template::registers::movement(
                                1,
                                Ref::new(owner),
                                Ref::new(item),
                                q(qty),
                                a(amount),
                            ));
                        }
                        Ok(set)
                    },
                )
                .checked(),
            );
        })
        .build()
}

/// The rule codes that a 1008 names.
fn violated(err: &engine::testing::RpcError) -> Vec<String> {
    assert_eq!(err.code, 1008, "{}", err.message);
    err.data["violations"]
        .as_array()
        .expect("violations")
        .iter()
        .map(|v| v["code"].as_str().unwrap_or("").to_string())
        .collect()
}

fn post_test_document(t: &mut engine::testing::TestApp) -> engine::testing::RpcError {
    let org = t.org("ТОВ «Тест»");
    let owner = t.counterparty("Поклажодавець");
    let item = t.goods("Цінність");
    let doc = t.doc_json(
        "test_custody",
        org,
        "2026-03-05",
        json!({"item": item, "owner": owner}),
        json!({}),
    );
    t.err("doc.save", json!({"doc": doc, "post": true}))
}

#[test]
fn an_entry_on_023_without_its_movement_is_rolled_back() {
    let mut t = with_test_document(None);
    let err = post_test_document(&mut t);
    let codes = violated(&err);
    assert!(
        codes.contains(&"template.balance_matches_ledger".to_string()),
        "{codes:?}"
    );
    assert!(
        codes.contains(&"template.balance_qty_matches_ledger".to_string()),
        "{codes:?}"
    );
}

#[test]
fn a_movement_of_another_quantity_is_rolled_back() {
    // The entry: 10 at 85,00; the movement: 9 at 85,00, so the amounts agree but the quantities do
    // not.
    let mut t = with_test_document(Some(("9", "85.00")));
    let err = post_test_document(&mut t);
    assert_eq!(
        violated(&err),
        vec!["template.balance_qty_matches_ledger".to_string()]
    );
}

#[test]
fn the_same_movement_passes_the_rules() {
    let mut t = with_test_document(Some(("10", "85.00")));
    let org = t.org("ТОВ «Тест»");
    let owner = t.counterparty("Поклажодавець");
    let item = t.goods("Цінність");
    t.post_doc(
        "test_custody",
        org,
        "2026-03-05",
        json!({"item": item, "owner": owner}),
        json!({}),
    );
}

#[test]
fn the_opening_balance_of_023_moves_the_register() {
    let mut w = world();
    // A custodian that starts its accounting in the program: 100 kg of wheat × 8,50 = 850,00.
    let row =
        json!({"account": "023", "dr": "850.00", "qty": "100", "sub1": w.wheat, "sub2": w.owner});
    let doc = w.t.doc_json(
        "opening_balance",
        w.org,
        "2025-12-31",
        json!({}),
        json!({"accounts": [row]}),
    );
    let saved = w.t.save_doc(doc, true);
    let id = Id::parse(saved["id"].as_str().unwrap()).unwrap();
    let moved: Vec<(i8, Qty, Amount)> =
        w.t.read(|ctx| ctx.recorder_movements(&id))
            .into_iter()
            .filter(|m| m.register == "template.balance")
            .map(|m| {
                (
                    m.sign,
                    m.row.qty("qty").unwrap(),
                    m.row.amount("amount").unwrap(),
                )
            })
            .collect();
    assert_eq!(moved, vec![(1, q("100"), a("850.00"))]);
}

#[test]
fn a_manual_operation_on_023_is_refused_with_the_document_to_use() {
    let mut w = world();
    let entry = json!({"dr": "023", "cr": "", "amount": "850.00", "qty": "100", "drSub1": w.wheat, "drSub2": w.owner});
    let mut doc = w.t.doc_json(
        "manual_operation",
        w.org,
        "2026-03-05",
        json!({}),
        json!({"entries": [entry]}),
    );
    doc["comment"] = json!("Цінності на зберіганні");
    let err = w.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.code, 1001, "{}", err.message);
    assert!(
        err.message.contains("Операція відповідального зберігання"),
        "{}",
        err.message
    );
}

#[test]
fn the_integrity_check_finds_nothing_after_the_operations() {
    let mut w = world();
    receipt(&mut w);
    let r = w.t.ok("integrity.start", json!({"org": w.org}));
    assert_eq!(r["violations"], json!([]), "{r}");
    // Neither the module's rules nor the core's month-end rule that reads its mirror find anything
    // (other findings, e.g. an organization without a policy, are not ours).
    let ours: Vec<&Value> = r["findings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|f| {
            let rule = f["rule"].as_str().unwrap_or("");
            rule.starts_with("template.") || rule == "engine.register_matches_ledger_month_end"
        })
        .collect();
    assert!(ours.is_empty(), "{ours:?}");
}

/// The template module with its own test document: the rules judge only the documents of the
/// module, and a document is the module's only when the module registers it (`App::build` rejects
/// one registered on behalf of another module, D01).
struct TemplateWith<F: Fn(&mut engine::ModuleBuilder<'_>)>(F);

impl<F: Fn(&mut engine::ModuleBuilder<'_>)> engine::Module for TemplateWith<F> {
    fn manifest(&self) -> engine::Manifest {
        // The template with a type of the test: the registrations of a test (no obligations of a
        // module for `test_valued`, no namespace of its code).
        TemplateModule.manifest().of_tests()
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        TemplateModule.register(m);
        (self.0)(m)
    }
    fn type_path(&self) -> &'static str {
        TemplateModule.type_path()
    }
}

/// The template plus a test document with a table of values (item, qty, price) that posts Дт 023
/// and the register movement for each line at `amount_of(qty, price)`, with the total `total`
/// (`None` means no total).
fn with_valued_test_document(
    amount_of: fn(Qty, Price) -> Amount,
    total: Option<&'static str>,
) -> engine::testing::TestApp {
    engine::testing::TestApp::builder()
        .platform(print::PrintModule)
        .module(TemplateWith(move |m: &mut engine::ModuleBuilder<'_>| {
            m.document(
                FnDocument::new(
                    DocumentTypeMeta::of("test_valued", "Тест", "Тести")
                        .moves(&["template.balance"])
                        .field(FieldMeta::reference(
                            "owner",
                            "Поклажодавець",
                            "counterparty",
                        ))
                        .table(TableMeta::new(
                            "goods",
                            "Цінності",
                            vec![
                                FieldMeta::reference("item", "Цінність", "item"),
                                FieldMeta::qty("qty", "Кількість"),
                                FieldMeta::price("price", "Ціна"),
                            ],
                        ))
                        .total("total", "Разом"),
                    move |ctx, doc| {
                        let chart = ctx.chart()?;
                        let owner = doc.header.req_id("owner", "")?;
                        let mut set = MovementSet::new();
                        for row in doc.rows("goods") {
                            let item = row.req_id("item", "")?;
                            let qty = row.get_qty("qty")?;
                            let amount = amount_of(qty, row.get_price("price")?);
                            set.entry(
                                GlEntry::debit_only("023", amount)
                                    .dr_by_kind(&chart, [("item", item), ("counterparty", owner)])
                                    .dr_qty(qty),
                            );
                            set.movement(mod_template::registers::movement(
                                1,
                                Ref::new(owner),
                                Ref::new(item),
                                qty,
                                amount,
                            ));
                        }
                        Ok(set)
                    },
                )
                .with_recalc(move |_ctx, doc| {
                    if let Some(t) = total {
                        doc.totals = Row::new();
                        doc.totals.put("total", a(t));
                    }
                    Ok(())
                })
                .checked(),
            );
        }))
        .build()
}

fn post_valued(
    t: &mut engine::testing::TestApp,
) -> std::result::Result<Value, engine::testing::RpcError> {
    let org = t.org("ТОВ «Тест»");
    let owner = t.counterparty("Поклажодавець");
    let item = t.goods("Цінність");
    let doc = t.doc_json(
        "test_valued",
        org,
        "2026-03-05",
        json!({"owner": owner}),
        json!({"goods": [{"item": item, "qty": "10", "price": "8.50"}]}),
    );
    t.call("doc.save", json!({"doc": doc, "post": true}))
}

#[test]
fn a_movement_off_the_price_of_the_act_is_rolled_back() {
    // 10 × 8,50 = 85,00, but posting writes 86,00 both on 023 and in the register: the mirror
    // holds, the price of the act does not
    let mut t = with_valued_test_document(|q, p| p * q + a("1.00"), None);
    let err = post_valued(&mut t).unwrap_err();
    assert_eq!(
        violated(&err),
        vec!["template.amount_at_act_price".to_string()]
    );
    let v = &err.data["violations"][0];
    assert_eq!(v["details"]["expected"], "85.00");
    assert_eq!(v["details"]["difference"], "1.00");
}

#[test]
fn movements_off_the_total_of_the_act_are_rolled_back() {
    // The line 10 × 8,50 = 85,00, the total of the document 100,00.
    let mut t = with_valued_test_document(|q, p| p * q, Some("100.00"));
    let err = post_valued(&mut t).unwrap_err();
    assert_eq!(
        violated(&err),
        vec!["template.balance_equals_act_total".to_string()]
    );
    let v = &err.data["violations"][0];
    assert_eq!(v["details"]["registerAmount"], "85.00");
    assert_eq!(v["details"]["actTotal"], "100.00");
    // The same lines with a matching total are posted.
    let mut t = with_valued_test_document(|q, p| p * q, Some("85.00"));
    post_valued(&mut t).unwrap();
}
