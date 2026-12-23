//! Shared fixture of the integration tests: the inventory module plus test-only document types
//! that do what trade documents will do (stock receipts at a price, costing requests).
#![allow(
    dead_code,
    reason = "shared by the files of this test binary; each uses a part of it"
)]

use engine::prelude::*;
use engine::testing::{FnDocument, TestApp, TestAppBuilder, TestFields, date};
use mod_inventory::InventoryModule;
use serde_json::Value;

/// Stock receipts at document prices (like a purchase): rows `item, qty, amount`,
/// Dt 281 Ct 631; batch = the document unless `noBatch`.
fn test_receipt() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new(
            "test_receipt",
            "Тестове надходження",
            "Тестові надходження",
            "test",
        )
        .number_prefix("ТН-")
        .field(FieldMeta::reference("warehouse", "Склад", "warehouse").required())
        .field(FieldMeta::boolean("noBatch", "Без партії"))
        .table(TableMeta::new(
            "goods",
            "Товари",
            vec![
                FieldMeta::reference("item", "Номенклатура", "item").required(),
                FieldMeta::qty("qty", "Кількість").required(),
                FieldMeta::amount("amount", "Сума").required(),
            ],
        )),
        |_ctx, doc| {
            let wh = doc.header.req_id("warehouse", "Склад")?;
            let batch = (!doc.header.get_bool("noBatch").unwrap()).then_some(doc.id);
            let mut set = MovementSet::new();
            for row in doc.rows("goods") {
                let item = row.req_id("item", "Номенклатура")?;
                let qty = row.get_qty("qty")?;
                let amount = row.get_amount("amount")?;
                set.movement(
                    RegMovement::receipt("stock")
                        .dim("warehouse", wh)
                        .dim("item", item)
                        .dim_opt("batch", batch)
                        .qty("qty", qty)
                        .amount("amount", amount),
                );
                set.entry(
                    GlEntry::new("281", "631", amount)
                        .dr_subs([item, wh])
                        .dr_qty(qty)
                        .content("Надходження"),
                );
            }
            Ok(set)
        },
    )
}

/// Costing requests like a sale: rows `item, qty` → Dt 902 (item) Ct 281.
fn test_sale() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new(
            "test_sale",
            "Тестова реалізація",
            "Тестові реалізації",
            "test",
        )
        .number_prefix("ТР-")
        .field(FieldMeta::reference("warehouse", "Склад", "warehouse").required())
        .table(TableMeta::new(
            "goods",
            "Товари",
            vec![
                FieldMeta::reference("item", "Номенклатура", "item").required(),
                FieldMeta::qty("qty", "Кількість").required(),
            ],
        )),
        |_ctx, doc| {
            let wh = doc.header.req_id("warehouse", "Склад")?;
            let mut set = MovementSet::new();
            for row in doc.rows("goods") {
                let item = row.req_id("item", "Номенклатура")?;
                set.cost(
                    CostingRequest::new(
                        engine::typed::Ref::new(wh),
                        engine::typed::Ref::new(item),
                        row.get_qty("qty")?,
                        "902",
                    )
                    .dr_subs([item])
                    .content("Собівартість реалізації"),
                );
            }
            Ok(set)
        },
    )
}

/// Transfers with a separate sender and receiver on each row, so that one document can move goods A
/// → B and B → A at the same moment.
fn test_swap() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new("test_swap", "Тестовий обмін", "Тестові обміни", "test")
            .number_prefix("ТО-")
            .table(TableMeta::new(
                "goods",
                "Товари",
                vec![
                    FieldMeta::reference("from", "Звідки", "warehouse").required(),
                    FieldMeta::reference("to", "Куди", "warehouse").required(),
                    FieldMeta::reference("item", "Номенклатура", "item").required(),
                    FieldMeta::qty("qty", "Кількість").required(),
                ],
            )),
        |_ctx, doc| {
            let mut set = MovementSet::new();
            for row in doc.rows("goods") {
                let from = row.req_id("from", "Звідки")?;
                let to = row.req_id("to", "Куди")?;
                let item = row.req_id("item", "Номенклатура")?;
                set.cost(
                    CostingRequest::new(
                        engine::typed::Ref::new(from),
                        engine::typed::Ref::new(item),
                        row.get_qty("qty")?,
                        "281",
                    )
                    .dr_subs([item, to])
                    .attrs(json!({"transferTo": to})),
                );
            }
            Ok(set)
        },
    )
}

/// A customer return of a test sale (like `trade.customer_return` without a cost in the row): each
/// row `item, qty` becomes a costing request Dt 281 (item, warehouse) Ct 902 valued at its share of
/// the sale's cost (`attrs.returnOf`, the header field `sale`).
fn test_customer_return() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new(
            "test_customer_return",
            "Тестове повернення від покупця",
            "Тестові повернення від покупців",
            "test",
        )
        .number_prefix("ТПП-")
        .field(FieldMeta::reference("warehouse", "Склад", "warehouse").required())
        .field(FieldMeta::string("sale", "Реалізація").required())
        .table(TableMeta::new(
            "goods",
            "Товари",
            vec![
                FieldMeta::reference("item", "Номенклатура", "item").required(),
                FieldMeta::qty("qty", "Кількість").required(),
            ],
        )),
        |_ctx, doc| {
            let wh = doc.header.req_id("warehouse", "Склад")?;
            let sale = doc.header.req_id("sale", "Реалізація")?;
            let mut set = MovementSet::new();
            for row in doc.rows("goods") {
                let item = row.req_id("item", "Номенклатура")?;
                set.cost(
                    CostingRequest::new(
                        engine::typed::Ref::new(wh),
                        engine::typed::Ref::new(item),
                        row.get_qty("qty")?,
                        "281",
                    )
                    .cr_account("902")
                    .attrs(json!({"returnOf": sale})),
                );
            }
            Ok(set)
        },
    )
}

/// A direct stock expense with a fixed amount (a module that values the issue itself).
fn test_direct_issue() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new(
            "test_direct_issue",
            "Тестове пряме списання",
            "Тестові прямі списання",
            "test",
        )
        .field(FieldMeta::reference("warehouse", "Склад", "warehouse").required())
        .table(TableMeta::new(
            "goods",
            "Товари",
            vec![
                FieldMeta::reference("item", "Номенклатура", "item").required(),
                FieldMeta::qty("qty", "Кількість").required(),
                FieldMeta::amount("amount", "Сума").required(),
            ],
        )),
        |_ctx, doc| {
            let wh = doc.header.req_id("warehouse", "Склад")?;
            let mut set = MovementSet::new();
            for row in doc.rows("goods") {
                let item = row.req_id("item", "Номенклатура")?;
                let qty = row.get_qty("qty")?;
                let amount = row.get_amount("amount")?;
                set.movement(
                    RegMovement::expense("stock")
                        .dim("warehouse", wh)
                        .dim("item", item)
                        .qty("qty", qty)
                        .amount("amount", amount),
                );
                set.entry(
                    GlEntry::new("902", "281", amount)
                        .dr_subs([item])
                        .cr_subs([item, wh])
                        .cr_qty(qty),
                );
            }
            Ok(set)
        },
    )
}

pub fn builder() -> TestAppBuilder {
    builder_with(|b| b, |_| {})
}

/// [`builder`] with modules registered before the inventory module (`PrintModule`) and extra
/// test-only registrations (`configure` may be called once per app).
pub fn builder_with(
    modules: impl FnOnce(TestAppBuilder) -> TestAppBuilder,
    extra: impl Fn(&mut ModuleBuilder<'_>),
) -> TestAppBuilder {
    modules(TestApp::builder())
        .module(InventoryModule)
        .configure(move |m| {
            m.document(test_receipt());
            m.document(test_sale());
            m.document(test_swap());
            m.document(test_customer_return());
            m.document(test_direct_issue());
            extra(m);
        })
        .today(date("2026-06-30"))
}

pub fn q(s: &str) -> Qty {
    s.parse().unwrap()
}

pub fn a(s: &str) -> Amount {
    s.parse().unwrap()
}

pub fn id_of(v: &Value) -> Id {
    Id::parse(v["id"].as_str().expect("id")).expect("valid id")
}

/// An organization with three warehouses and two goods.
pub struct Fx {
    pub t: TestApp,
    pub org: Id,
    pub wh1: Id,
    pub wh2: Id,
    pub wh3: Id,
    pub sugar: Id,
    pub salt: Id,
}

pub fn fx() -> Fx {
    fx_with(InventoryMethod::Fifo, false)
}

pub fn fx_with(method: InventoryMethod, allow_negative: bool) -> Fx {
    let mut t = builder().build();
    let org = t.org("ТОВ «Склад»");
    // Retail warehouses: fixture scenarios that allow negative stock run where the policy can allow
    // it, on a warehouse of the kind «Роздрібний». With the control on, the kind changes nothing.
    let wh1 = t.retail_warehouse("Основний склад");
    let wh2 = t.retail_warehouse("Склад №2");
    let wh3 = t.retail_warehouse("Магазин");
    let sugar = t.goods("Цукор");
    let salt = t.goods("Сіль");
    let mut f = Fx {
        t,
        org,
        wh1,
        wh2,
        wh3,
        sugar,
        salt,
    };
    f.policy("2026-01-01", method, allow_negative);
    f
}

impl Fx {
    pub fn policy(&mut self, from: &str, method: InventoryMethod, allow_negative: bool) {
        let mut policy = AccountingPolicy::default();
        policy.inventory_method = method;
        policy.allow_negative_stock = allow_negative;
        self.t.set_policy(self.org, from, &policy);
    }

    pub fn receipt(&mut self, on: &str, wh: Id, item: Id, qty: &str, amount: &str) -> Id {
        self.t.post_doc(
            "test_receipt",
            self.org,
            on,
            json!({"warehouse": wh}),
            json!({"goods": [{"item": item, "qty": qty, "amount": amount}]}),
        )
    }

    pub fn sale(&mut self, on: &str, wh: Id, item: Id, qty: &str) -> Id {
        self.t.post_doc(
            "test_sale",
            self.org,
            on,
            json!({"warehouse": wh}),
            json!({"goods": [{"item": item, "qty": qty}]}),
        )
    }

    pub fn try_sale(
        &mut self,
        on: &str,
        wh: Id,
        item: Id,
        qty: &str,
    ) -> Result<Value, engine::testing::RpcError> {
        let doc = self.t.doc_json(
            "test_sale",
            self.org,
            on,
            json!({"warehouse": wh}),
            json!({"goods": [{"item": item, "qty": qty}]}),
        );
        self.t.call("doc.save", json!({"doc": doc, "post": true}))
    }

    pub fn transfer(&mut self, on: &str, from: Id, to: Id, item: Id, qty: &str) -> Id {
        self.t.post_doc(
            "inventory.stock_transfer",
            self.org,
            on,
            json!({"warehouseFrom": from, "warehouseTo": to}),
            json!({"goods": [{"item": item, "qty": qty}]}),
        )
    }

    /// Cost written by the calculator for a document (sum of its derived entries).
    pub fn cost(&self, doc: Id) -> Amount {
        self.t
            .entries(doc)
            .iter()
            .filter(|e| e.source == "inventory.costing")
            .map(|e| e.entry.amount)
            .sum()
    }

    /// Cost of one costing line of a document.
    pub fn line_cost(&self, doc: Id, line: i64) -> Amount {
        self.t
            .entries(doc)
            .iter()
            .filter(|e| e.source == "inventory.costing" && e.line_no == line)
            .map(|e| e.entry.amount)
            .sum()
    }

    /// Stock balance of a key at the end of a day.
    pub fn stock(&self, wh: Id, item: Id, on: &str) -> (Qty, Amount) {
        let d = date(on);
        let row = self.t.read(|ctx| {
            ctx.balance_total(
                "stock",
                &self.org,
                MomentBound::end_of_day(d),
                &DimFilter::new().eq("warehouse", wh).eq("item", item),
            )
        });
        (row.qty("qty").unwrap(), row.amount("amount").unwrap())
    }

    /// Derived movements of a document as `(warehouse, batch, sign, qty, amount)`.
    pub fn derived(&self, doc: Id) -> Vec<(Id, Option<Id>, i8, Qty, Amount)> {
        self.t
            .read(|ctx| ctx.recorder_movements(&doc))
            .into_iter()
            .filter(|m| m.source == "inventory.costing")
            .map(|m| {
                (
                    m.row.dim_id("warehouse").unwrap().unwrap(),
                    m.row.dim_id("batch").unwrap(),
                    m.sign,
                    m.row.qty("qty").unwrap(),
                    m.row.amount("amount").unwrap(),
                )
            })
            .collect()
    }

    /// Ids of the derived rows of a document (to see whether they were rewritten).
    pub fn derived_ids(&self, doc: Id) -> Vec<i64> {
        self.t
            .read(|ctx| ctx.recorder_movements(&doc))
            .into_iter()
            .filter(|m| m.source == "inventory.costing")
            .map(|m| m.id)
            .collect()
    }

    pub fn verify(&mut self) -> Value {
        self.t
            .ok("inventory.costing.check", json!({"org": self.org}))
    }

    #[track_caller]
    pub fn assert_verified(&mut self) {
        let v = self.verify();
        assert_eq!(v["ok"], true, "verifyCosting: {v:#}");
    }

    pub fn unpost(&mut self, doc: Id) {
        self.t.ok("doc.unpost", json!({"id": doc}));
    }

    pub fn post(&mut self, doc: Id) {
        self.t.ok("doc.post", json!({"id": doc}));
    }

    /// Loads a document, lets `f` change its JSON and saves it (reposting a posted one).
    pub fn edit(&mut self, doc: Id, f: impl FnOnce(&mut Value)) -> Value {
        let mut v = self.t.ok("doc.get", json!({"id": doc}));
        f(&mut v);
        self.t.ok("doc.save", json!({"doc": v}))
    }

    pub fn redate(&mut self, doc: Id, on: &str) {
        self.edit(doc, |v| v["date"] = json!(on));
    }

    pub fn checkpoints(&self, wh: Id, item: Id) -> Vec<String> {
        self.t.read(|ctx| {
            let mut stmt = ctx.test_conn().prepare(
                "SELECT date FROM drv_inventory_cost_checkpoints
                 WHERE org_id = ?1 AND warehouse = ?2 AND item = ?3 ORDER BY date, seq",
            )?;
            let rows = stmt.query_map(rusqlite::params![self.org, wh, item], |r| r.get(0))?;
            Ok(rows.collect::<rusqlite::Result<Vec<String>>>()?)
        })
    }
}
