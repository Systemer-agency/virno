//! The rules of every valued register: `engine.batch_nonnegative` and
//! `engine.costing_requests_valued`. Only the provider of the costing protocol writes batch issues
//! and values costing requests, so the application's public API cannot break these rules. Here a
//! test document that issues more of a batch than it holds and a test calculator that values
//! requests but forgets one break them. The legal operations are accounting scenarios.

use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};
use pretty_assertions::assert_eq;

/// A receipt of 2 kg at 20,00 into a warehouse, with the document as the batch: Дт 281 Кт 719.
fn receipt() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new("test_receipt", "Надходження", "Надходження", "test")
            .moves(&["stock"])
            .field(FieldMeta::reference("item", "Номенклатура", "item"))
            .field(FieldMeta::reference("warehouse", "Склад", "warehouse")),
        |_ctx, doc| {
            let id = |f: &str| doc.header.get_id(f).ok().flatten().unwrap();
            let (wh, item) = (id("warehouse"), id("item"));
            let mut set = MovementSet::new();
            set.movement(
                RegMovement::receipt("stock")
                    .dim("warehouse", wh)
                    .dim("item", item)
                    .dim("batch", doc.id)
                    .qty("qty", Qty::from_int(2))
                    .amount("amount", Amount::from_int(20)),
            );
            set.entry(
                GlEntry::new("281", "719", Amount::from_int(20))
                    .dr_subs([item.to_string(), wh.to_string()])
                    .dr_qty(Qty::from_int(2)),
            );
            Ok(set)
        },
    )
    .checked()
}

/// An issue of 3 kg at 30,00 from the header's batch (Дт 949 Кт 281): the warehouse holds 4 kg of
/// two batches, and the named batch holds 2. The FIFO provider never writes such an issue.
fn batch_issue() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new(
            "test_batch_issue",
            "Списання партії",
            "Списання партій",
            "test",
        )
        .moves(&["stock"])
        .field(FieldMeta::reference("item", "Номенклатура", "item"))
        .field(FieldMeta::reference("warehouse", "Склад", "warehouse"))
        .field(
            FieldMeta::reference("batch", "Партія", "document")
                .link(engine::links::LinkKind::Mentions),
        ),
        |_ctx, doc| {
            let id = |f: &str| doc.header.get_id(f).ok().flatten().unwrap();
            let (wh, item, batch) = (id("warehouse"), id("item"), id("batch"));
            let mut set = MovementSet::new();
            set.movement(
                RegMovement::expense("stock")
                    .dim("warehouse", wh)
                    .dim("item", item)
                    .dim("batch", batch)
                    .qty("qty", Qty::from_int(3))
                    .amount("amount", Amount::from_int(30)),
            );
            set.entry(
                GlEntry::new("949", "281", Amount::from_int(30))
                    .cr_subs([item.to_string(), wh.to_string()])
                    .cr_qty(Qty::from_int(3)),
            );
            Ok(set)
        },
    )
    .checked()
}

/// A write-off of 2 kg by a costing request (Дт 949 Кт 281) with its own entry Дт 949 Кт 719 1,00
/// (a test document always has a row of its own).
fn requested_issue() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new(
            "test_request",
            "Списання за запитом",
            "Списання за запитом",
            "test",
        )
        .moves(&["stock"])
        .field(FieldMeta::reference("item", "Номенклатура", "item"))
        .field(FieldMeta::reference("warehouse", "Склад", "warehouse")),
        |_ctx, doc| {
            let id = |f: &str| doc.header.get_id(f).ok().flatten().unwrap();
            let mut set = MovementSet::new();
            set.cost(CostingRequest::new(
                engine::typed::Ref::new(id("warehouse")),
                engine::typed::Ref::new(id("item")),
                Qty::from_int(2),
                "949",
            ));
            set.entry(GlEntry::new("949", "719", Amount::from_int(1)));
            Ok(set)
        },
    )
    .checked()
}

/// A provider of the costing protocol of the test that values the requests but forgets them.
struct ForgetfulValuer;

impl Calculator for ForgetfulValuer {
    fn code(&self) -> &str {
        "inventory.costing"
    }

    fn label(&self) -> Option<&str> {
        Some("Собівартість (тест)")
    }

    fn watches(&self) -> &[&str] {
        &["stock"]
    }

    fn writes(&self) -> Writes {
        Writes {
            registers: &["stock"],
            accounts: &["281"],
            request_accounts: true,
            ..Writes::NOTHING
        }
    }

    fn values_costing_requests(&self) -> bool {
        true
    }

    fn recalc(&self, _: &mut DerivedTx<'_, '_>, _: &Id, _: &[DimKey], _: Moment) -> Result<()> {
        Ok(())
    }
}

struct Fx {
    t: TestApp,
    org: Id,
    wh: Id,
    item: Id,
}

fn fx(valuer: bool) -> Fx {
    let mut t = TestApp::builder()
        .configure(move |app| {
            app.document(receipt());
            app.document(batch_issue());
            app.document(requested_issue());
            if valuer {
                app.calculator(ForgetfulValuer);
            }
        })
        .build();
    let org = t.org("ТОВ «Тест»");
    t.set_policy(org, "2026-01-01", &AccountingPolicy::default());
    let wh = t.warehouse("Основний склад");
    let item = t.goods("Цукор");
    Fx { t, org, wh, item }
}

impl Fx {
    fn post(
        &mut self,
        ty: &str,
        date: &str,
        extra: Value,
    ) -> std::result::Result<Value, engine::testing::RpcError> {
        let mut header = json!({"warehouse": self.wh, "item": self.item});
        if let (Some(h), Some(e)) = (header.as_object_mut(), extra.as_object()) {
            h.extend(e.clone());
        }
        let doc = self.t.doc_json(ty, self.org, date, header, json!({}));
        self.t.call("doc.save", json!({"doc": doc, "post": true}))
    }

    fn id(v: &Value) -> Id {
        Id::parse(v["id"].as_str().unwrap()).unwrap()
    }
}

fn violation_codes(err: &engine::testing::RpcError) -> Vec<String> {
    err.data["violations"]
        .as_array()
        .map(|vs| {
            vs.iter()
                .map(|v| v["code"].as_str().unwrap().to_string())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn an_issue_of_a_batch_beyond_its_quantity_is_rolled_back() {
    let mut f = fx(false);
    let first = Fx::id(&f.post("test_receipt", "2026-03-01", json!({})).unwrap());
    f.post("test_receipt", "2026-03-02", json!({})).unwrap();
    // 2 + 2 = 4 kg in the warehouse: the key stays positive (4 − 3 = 1), but the batch of the first
    // receipt goes to 2 − 3 = −1.
    let err = f
        .post("test_batch_issue", "2026-03-10", json!({"batch": first}))
        .unwrap_err();
    assert_eq!(err.code, 1008, "{}", err.message);
    assert_eq!(violation_codes(&err), vec!["engine.batch_nonnegative"]);
    let v = &err.data["violations"][0];
    assert_eq!(v["details"]["qty"], "-1.000");
    assert_eq!(v["details"]["key"]["batch"], first.to_string());
    assert!(
        v["message"]
            .as_str()
            .unwrap()
            .contains("від'ємний залишок на 10.03.2026"),
        "{v:#}"
    );
}

#[test]
fn a_costing_request_left_unvalued_is_rolled_back() {
    let mut f = fx(true);
    f.post("test_receipt", "2026-03-01", json!({})).unwrap();
    let err = f.post("test_request", "2026-03-10", json!({})).unwrap_err();
    assert_eq!(err.code, 1008, "{}", err.message);
    assert_eq!(
        violation_codes(&err),
        vec!["engine.costing_requests_valued"]
    );
    let v = &err.data["violations"][0];
    assert_eq!(v["details"]["requested"], "2.000");
    assert_eq!(v["details"]["valued"], "0.000");
}
