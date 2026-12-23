//! The rules of the books: a document whose register movements disagree with its entries is rolled
//! back with 1008 before the commit, and `integrity.start` finds a disagreement written into the
//! database behind the engine's back.

use engine::prelude::*;
use engine::testing::TestFields;
use engine::testing::{FnDocument, TestApp};
use engine::{Area, CheckCtx, Finding, Invariant, InvariantKind};
use pretty_assertions::assert_eq;

/// `test_stock_in` receives goods at cost: a `stock` receipt (warehouse, item, qty, amount) and,
/// unless the header says `broken`, the entry Дт 281 [item, warehouse] Кт 719. `broken: "noEntry"`
/// writes the register without the entry (the defect the rule catches); `broken: "otherItem"` posts
/// the entry to another item.
fn app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.document(
                FnDocument::new(
                    DocumentTypeMeta::new(
                        "test_stock_in",
                        "Оприбуткування",
                        "Оприбуткування",
                        "test",
                    )
                    .moves(&["stock"])
                    .field(FieldMeta::reference("warehouse", "Склад", "warehouse").required())
                    .field(FieldMeta::reference("item", "Номенклатура", "item").required())
                    .field(FieldMeta::reference("other", "Інша номенклатура", "item"))
                    .field(FieldMeta::qty("qty", "Кількість"))
                    .field(FieldMeta::amount("amount", "Сума"))
                    .field(FieldMeta::string("broken", "Дефект")),
                    |_ctx, doc| {
                        let wh = doc.header.req_id("warehouse", "Склад")?;
                        let item = doc.header.req_id("item", "Номенклатура")?;
                        let qty = doc.header.get_qty("qty")?;
                        let amount = doc.header.get_amount("amount")?;
                        let broken = doc.header.get_str("broken").unwrap();
                        let mut set = MovementSet::new();
                        set.movement(
                            RegMovement::receipt("stock")
                                .dim("warehouse", wh)
                                .dim("item", item)
                                .dim("batch", doc.id)
                                .qty("qty", qty)
                                .amount("amount", amount),
                        );
                        let entry_item = match broken.as_str() {
                            "otherItem" => doc.header.req_id("other", "Інша номенклатура")?,
                            _ => item,
                        };
                        if broken != "noEntry" {
                            set.entry(
                                GlEntry::new("281", "719", amount)
                                    .dr_subs([entry_item.to_string(), wh.to_string()])
                                    .dr_qty(qty),
                            );
                        }
                        Ok(set)
                    },
                )
                .checked(),
            );
        })
        .build()
}

struct Fx {
    t: TestApp,
    org: Id,
    wh: Id,
    item: Id,
    other: Id,
}

fn fx() -> Fx {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    // The policy applies from the start, so `engine.policy_from_first_document` has nothing to
    // report.
    t.set_policy(org, "2026-01-01", &AccountingPolicy::default());
    let wh = t.warehouse("Основний склад");
    let item = t.goods("Цукор");
    let other = t.goods("Борошно");
    Fx {
        t,
        org,
        wh,
        item,
        other,
    }
}

impl Fx {
    fn doc(&self, qty: &str, amount: &str, broken: &str) -> Value {
        self.t.doc_json(
            "test_stock_in",
            self.org,
            "2026-03-10",
            json!({"warehouse": self.wh, "item": self.item, "other": self.other,
                   "qty": qty, "amount": amount, "broken": broken}),
            json!({}),
        )
    }
}

#[test]
fn a_document_that_writes_a_register_without_its_entry_is_rolled_back() {
    let mut f = fx();
    let doc = f.doc("2", "100", "noEntry");
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.code, 1008, "{}", err.message);
    assert_eq!(err.data["kind"], "INTEGRITY");
    let v = &err.data["violations"][0];
    assert_eq!(v["code"], "engine.stock_matches_ledger");
    assert_eq!(v["label"], "Запаси за собівартістю відповідають проводкам");
    assert!(v["norm"].as_str().unwrap().contains("996-XIV"));
    // Register 100.00, ledger 0.00, difference 100.00.
    assert_eq!(v["details"]["registerAmount"], "100.00");
    assert_eq!(v["details"]["ledgerAmount"], "0.00");
    assert_eq!(v["details"]["difference"], "100.00");
    assert_eq!(v["details"]["key"]["warehouse"], json!(f.wh));
    assert_eq!(v["details"]["key"]["item"], json!(f.item));
    assert!(
        v["document$"]
            .as_str()
            .unwrap()
            .starts_with("Оприбуткування"),
        "{v}"
    );
    assert!(
        err.message.starts_with(
            "Операцію скасовано: порушено правило цілісності «Запаси за собівартістю відповідають проводкам» (документ «Оприбуткування"
        ),
        "{}",
        err.message
    );
    assert!(err.message.ends_with("повідомте про неї (Ctrl+Shift+B)"));
    // The whole call is rolled back: the document was not even saved.
    let list = f.t.ok(
        "doc.list",
        json!({"org": f.org, "types": ["test_stock_in"]}),
    );
    assert_eq!(list["total"], 0);
    assert_eq!(f.t.net(f.org, "281", "2026-03-31"), Amount::ZERO);
}

#[test]
fn the_rule_compares_per_item_by_the_subconto_kind_of_the_account() {
    let mut f = fx();
    // The totals agree (100.00 = 100.00), the items do not.
    let doc = f.doc("2", "100", "otherItem");
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.code, 1008);
    let all = err.data["violations"].as_array().unwrap();
    // The amount and the quantity (`engine.stock_qty_matches_ledger`) of both items disagree.
    let of = |code: &str| -> Vec<&Value> { all.iter().filter(|v| v["code"] == code).collect() };
    assert_eq!(all.len(), 4, "{all:#?}");
    let vs = of("engine.stock_matches_ledger");
    assert_eq!(vs.len(), 2, "{vs:#?}");
    let by_item = |vs: &[&Value], id: Id| -> Value {
        vs.iter()
            .find(|v| v["details"]["key"]["item"] == json!(id))
            .map(|v| (*v).clone())
            .unwrap_or_else(|| panic!("no violation for {id}: {vs:#?}"))
    };
    assert_eq!(by_item(&vs, f.item)["details"]["difference"], "100.00");
    assert_eq!(by_item(&vs, f.other)["details"]["difference"], "-100.00");
    // 2 in the register under the item, 2 in the entry under the other one
    let qty = of("engine.stock_qty_matches_ledger");
    assert_eq!(by_item(&qty, f.item)["details"]["difference"], "2.000");
    assert_eq!(by_item(&qty, f.other)["details"]["difference"], "-2.000");
}

#[test]
fn a_consistent_document_posts_and_the_full_check_is_clean() {
    let mut f = fx();
    let doc = f.doc("2", "100", "");
    f.t.save_doc(doc, true);
    assert_eq!(f.t.net(f.org, "281", "2026-03-31"), Amount::from_int(100));
    let r = f.t.ok("integrity.start", json!({}));
    assert_eq!(r, json!({"ok": true, "violations": []}));
}

#[test]
fn the_full_check_finds_a_movement_changed_behind_the_engine() {
    let mut f = fx();
    let doc = f.doc("2", "100", "");
    let id = f.t.save_doc(doc, true)["id"].as_str().unwrap().to_string();
    // +25.00 on the register (scaled kopecks) without an entry
    engine::testing::unguarded(|| {
        f.t.conn.execute(
            "UPDATE led_core_reg_movements SET r2 = r2 + 2500 WHERE recorder_id = ?1 AND register = 'stock'",
            [&id],
        )
    })
    .unwrap();
    let r = f.t.ok(
        "integrity.start",
        json!({"org": f.org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert_eq!(r["ok"], false);
    let v = &r["violations"][0];
    assert_eq!(v["code"], "engine.stock_matches_ledger");
    assert_eq!(v["document"], json!(id));
    assert_eq!(v["details"]["registerAmount"], "125.00");
    assert_eq!(v["details"]["ledgerAmount"], "100.00");
    // Outside the area the document is not checked.
    let r =
        f.t.ok("integrity.start", json!({"org": f.org, "to": "2026-02-28"}));
    assert_eq!(r["ok"], true, "{r:#}");
}

#[test]
fn stock_without_quantity_must_have_no_cost() {
    let mut f = fx();
    // A consistent document (register = ledger) that leaves 15.00 on zero quantity.
    let doc = f.doc("0", "15", "");
    f.t.save_doc(doc, true);
    let r = f.t.ok("integrity.start", json!({"org": f.org}));
    let codes: Vec<&str> = r["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["code"].as_str().unwrap())
        .collect();
    assert_eq!(codes, vec!["engine.stock_zero_qty_zero_amount"], "{r:#}");
    assert_eq!(r["violations"][0]["details"]["amount"], "15.00");
}

#[test]
fn manual_operations_move_the_registers_and_keep_the_rules() {
    let mut f = fx();
    // Дт 281 Кт 719 with a quantity: «Ручна операція» writes the stock movement from its subconto,
    // so the books stay consistent.
    let mut doc = f.t.doc_json(
        "manual_operation",
        f.org,
        "2026-03-12",
        json!({}),
        json!({"entries": [{"dr": "281", "cr": "719", "amount": "40", "qty": "2"}]}),
    );
    doc["comment"] = json!("Надлишок");
    let doc = f.t.save_doc(doc, true);
    let id = Id::parse(doc["id"].as_str().unwrap()).unwrap();
    let moved = f.t.read(|ctx| ctx.recorder_movements(&id));
    assert!(moved.iter().any(|m| m.register == "stock"), "{moved:?}");
    let r = f.t.ok("integrity.start", json!({}));
    assert_eq!(r["ok"], true, "{r:#}");
}

#[test]
fn the_check_validates_its_params() {
    let mut f = fx();
    let err =
        f.t.err("integrity.start", json!({"org": "x", "from": "2026-13-01"}));
    assert_eq!(err.code, 1001);
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    assert_eq!(fields, vec!["org", "from"]);
    let err = f.t.err(
        "integrity.start",
        json!({"from": "2026-03-31", "to": "2026-03-01"}),
    );
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "to");
    let err = f.t.err("integrity.start", json!({"org": Id::new()}));
    assert_eq!(err.code, 1004);
}

#[test]
fn harness_writes_keep_the_rules_too() {
    let mut f = fx();
    let doc_id = f.t.post_doc(
        "test_stock_in",
        f.org,
        "2026-03-10",
        json!({"warehouse": f.wh, "item": f.item, "qty": "1", "amount": "10"}),
        json!({}),
    );
    let (org, wh, item) = (f.org, f.wh, f.item);
    let err =
        f.t.try_write(|ctx| {
            let rec = engine::testing::recorder(
                engine::typed::AnyDocRef(doc_id),
                org,
                Moment::new(engine::testing::date("2026-03-10"), 1),
            );
            engine::testing::raw(ctx).insert_movement(
                &rec,
                "primary",
                &RegMovement::receipt("stock")
                    .dim("warehouse", wh)
                    .dim("item", item)
                    .qty("qty", Qty::from_int(1))
                    .amount("amount", Amount::from_int(5))
                    .line(9),
            )?;
            Ok(())
        })
        .unwrap_err();
    assert_eq!(err.code(), 1008);
    // Rolled back: the register still equals the ledger.
    let r = f.t.ok("integrity.start", json!({}));
    assert_eq!(r["ok"], true, "{r:#}");
}

/// A module rule: every document of type `test_stock_in` has a comment (a state rule here is
/// enough to see that a module's rule is registered, listed and run).
struct AlwaysFlags;

impl Invariant for AlwaysFlags {
    fn code(&self) -> &str {
        "test.always_flags"
    }
    fn label(&self) -> &str {
        "Тестове правило"
    }
    fn norm(&self) -> &str {
        "—"
    }
    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }
    fn check_state(
        &self,
        _ctx: &CheckCtx<'_>,
        org: &Id,
        _area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        out.push(Finding::new("тестове порушення").details(json!({"org": org})));
        Ok(())
    }
}

#[test]
fn modules_register_their_rules_and_codes_are_unique() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.rule(AlwaysFlags);
        })
        .build();
    let org = t.org("ТОВ «Тест»");
    let infos = t.app.invariant_infos();
    let test_rule = infos
        .iter()
        .find(|i| i.code == "test.always_flags")
        .unwrap();
    assert_eq!(test_rule.module, "test");
    assert!(
        infos
            .iter()
            .any(|i| i.code == "engine.settlements_match_ledger" && i.module == "engine")
    );
    let r = t.ok("integrity.start", json!({"org": org}));
    assert_eq!(r["violations"][0]["code"], "test.always_flags");
    assert_eq!(r["violations"][0]["org"], json!(org));

    let err = TestApp::builder()
        .configure(|m| {
            m.rule(AlwaysFlags);
            m.rule(AlwaysFlags);
        })
        .build_error();
    assert!(
        err.contains(
            "D02 [test] правило «test.always_flags» оголошено двічі: модулями «test» і «test»"
        ),
        "{err}"
    );
}
