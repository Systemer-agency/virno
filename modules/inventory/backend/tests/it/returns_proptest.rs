//! Property: the cost recalculation settles. For random sequences of receipts, sales beyond the
//! stock (a later receipt covers the shortage and corrects the sale's cost on its date), customer
//! returns of those sales to the same and to another warehouse (`attrs.returnOf`: the return takes
//! the share of the sale's cost before it), transfers, back-dated changes of a receipt's price,
//! re-dating, unposting and reposting, every posting ends (a pass writes a request line once, as
//! the run's guard rejects a second write, and a pass over unchanged inputs makes no key dirty),
//! and the incremental cost equals the full recalculation. It guards against a sale with an open
//! shortage and its own return on the same key rewriting each other's rows without end.

use crate::common::{Fx, fx_with, id_of};
use chrono::{Days, NaiveDate};
use engine::prelude::*;
use engine::testing::RpcError;
use proptest::prelude::*;

#[derive(Debug, Clone)]
enum Op {
    Receipt {
        day: u64,
        wh: usize,
        qty: i64,
        cents: i64,
    },
    Sale {
        day: u64,
        wh: usize,
        qty: i64,
    },
    Transfer {
        day: u64,
        from: usize,
        shift: usize,
        qty: i64,
    },
    Return {
        sale: usize,
        after: u64,
        wh: usize,
        part: i64,
    },
    Reprice {
        idx: usize,
        cents: i64,
    },
    Redate {
        idx: usize,
        day: u64,
    },
    Unpost {
        idx: usize,
    },
    Post {
        idx: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Receipt,
    Sale,
    Transfer,
    Return,
}

#[derive(Debug, Clone)]
struct Doc {
    id: Id,
    kind: Kind,
    date: NaiveDate,
    qty: Qty,
    posted: bool,
}

fn qty_strategy() -> impl Strategy<Value = i64> {
    (1i64..=10, any::<bool>()).prop_map(|(u, half)| u * 1000 + if half { 500 } else { 0 })
}

fn op_strategy() -> impl Strategy<Value = Op> {
    let day = 0u64..90;
    prop_oneof![
        4 => (day.clone(), 0usize..3, qty_strategy(), 1_000i64..40_000)
            .prop_map(|(day, wh, qty, cents)| Op::Receipt { day, wh, qty, cents }),
        4 => (day.clone(), 0usize..3, qty_strategy())
            .prop_map(|(day, wh, qty)| Op::Sale { day, wh, qty }),
        2 => (day.clone(), 0usize..3, 1usize..3, qty_strategy())
            .prop_map(|(day, from, shift, qty)| Op::Transfer { day, from, shift, qty }),
        4 => (any::<usize>(), 0u64..20, 0usize..3, 1i64..=4)
            .prop_map(|(sale, after, wh, part)| Op::Return { sale, after, wh, part }),
        2 => (any::<usize>(), 1_000i64..40_000).prop_map(|(idx, cents)| Op::Reprice { idx, cents }),
        1 => (any::<usize>(), day).prop_map(|(idx, day)| Op::Redate { idx, day }),
        1 => any::<usize>().prop_map(|idx| Op::Unpost { idx }),
        1 => any::<usize>().prop_map(|idx| Op::Post { idx }),
    ]
}

fn day(d: u64) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 1, 1).unwrap() + Days::new(d)
}

struct World {
    f: Fx,
    whs: [Id; 3],
    docs: Vec<Doc>,
}

impl World {
    fn new(average: bool) -> World {
        let method = if average {
            InventoryMethod::Average
        } else {
            InventoryMethod::Fifo
        };
        let f = fx_with(method, true);
        let whs = [f.wh1, f.wh2, f.wh3];
        World {
            f,
            whs,
            docs: Vec::new(),
        }
    }

    /// Accepts the result of a call: a rejection by the rules (a shortage where negative stock is
    /// not allowed, 1003; an unposting that a later document depends on) leaves the world
    /// unchanged; anything else, including an internal error of the run, fails the property.
    fn accept(r: Result<Value, RpcError>) -> Option<Value> {
        match r {
            Ok(v) => Some(v),
            Err(e) if e.code == 1003 => None,
            Err(e) => panic!("unexpected error [{}] {} {}", e.code, e.message, e.data),
        }
    }

    fn create(&mut self, kind: Kind, doc_type: &str, on: NaiveDate, header: Value, rows: Value) {
        let qty: Qty = serde_json::from_value(rows[0]["qty"].clone()).unwrap();
        let doc = self.f.t.doc_json(
            doc_type,
            self.f.org,
            &on.to_string(),
            header,
            json!({"goods": rows}),
        );
        if let Some(v) = Self::accept(self.f.t.call("doc.save", json!({"doc": doc, "post": true})))
        {
            self.docs.push(Doc {
                id: id_of(&v),
                kind,
                date: on,
                qty,
                posted: true,
            });
        }
    }

    fn pick(&self, idx: usize, kind: Option<Kind>) -> Option<usize> {
        let of: Vec<usize> = (0..self.docs.len())
            .filter(|&i| kind.is_none_or(|k| self.docs[i].kind == k))
            .collect();
        (!of.is_empty()).then(|| of[idx % of.len()])
    }

    fn save_edit(&mut self, i: usize, f: impl FnOnce(&mut Value)) -> bool {
        let mut v = self.f.t.ok("doc.get", json!({"id": self.docs[i].id}));
        f(&mut v);
        Self::accept(self.f.t.call("doc.save", json!({"doc": v}))).is_some()
    }

    fn apply(&mut self, op: &Op) {
        let item = self.f.sugar;
        match *op {
            Op::Receipt { day: d, wh, qty, cents } => self.create(
                Kind::Receipt,
                "test_receipt",
                day(d),
                json!({"warehouse": self.whs[wh]}),
                json!([{"item": item, "qty": Qty::from_scaled(qty), "amount": Amount::from_scaled(cents)}]),
            ),
            Op::Sale { day: d, wh, qty } => self.create(
                Kind::Sale,
                "test_sale",
                day(d),
                json!({"warehouse": self.whs[wh]}),
                json!([{"item": item, "qty": Qty::from_scaled(qty)}]),
            ),
            Op::Transfer { day: d, from, shift, qty } => {
                let to = (from + shift) % 3;
                self.create(
                    Kind::Transfer,
                    "inventory.stock_transfer",
                    day(d),
                    json!({"warehouseFrom": self.whs[from], "warehouseTo": self.whs[to]}),
                    json!([{"item": item, "qty": Qty::from_scaled(qty)}]),
                );
            }
            Op::Return { sale, after, wh, part } => {
                let Some(i) = self.pick(sale, Some(Kind::Sale)) else { return };
                let s = self.docs[i].clone();
                if !s.posted {
                    return;
                }
                // A quarter, a half, three quarters or all of the sale.
                let qty = Qty::from_scaled(s.qty.to_scaled() * part / 4);
                if !qty.is_positive() {
                    return;
                }
                self.create(
                    Kind::Return,
                    "test_customer_return",
                    s.date + Days::new(after),
                    json!({"warehouse": self.whs[wh], "sale": s.id}),
                    json!([{"item": item, "qty": qty}]),
                );
            }
            Op::Reprice { idx, cents } => {
                let Some(i) = self.pick(idx, Some(Kind::Receipt)) else { return };
                let amount = Amount::from_scaled(cents);
                self.save_edit(i, |v| v["tables"]["goods"][0]["amount"] = json!(amount));
            }
            Op::Redate { idx, day: d } => {
                // A return keeps after its sale: only receipts, sales and transfers move.
                let Some(i) = self.pick(idx, None) else { return };
                if self.docs[i].kind == Kind::Return || self.docs[i].kind == Kind::Sale {
                    return;
                }
                let on = day(d);
                if self.save_edit(i, |v| v["date"] = json!(on.to_string())) {
                    self.docs[i].date = on;
                }
            }
            Op::Unpost { idx } => {
                let Some(i) = self.pick(idx, None) else { return };
                if self.docs[i].posted
                    && Self::accept(self.f.t.call("doc.unpost", json!({"id": self.docs[i].id})))
                        .is_some()
                {
                    self.docs[i].posted = false;
                }
            }
            Op::Post { idx } => {
                let Some(i) = self.pick(idx, None) else { return };
                if !self.docs[i].posted
                    && Self::accept(self.f.t.call("doc.post", json!({"id": self.docs[i].id})))
                        .is_some()
                {
                    self.docs[i].posted = true;
                }
            }
        }
    }

    fn check(&mut self) {
        let v = self.f.verify();
        assert_eq!(v["ok"], true, "inventory.costing.check: {v:#}");
        let r = self
            .f
            .t
            .ok("inventory.costing.recalculate", json!({"org": self.f.org}));
        assert_eq!(r["changedEntries"], 0, "recalculate: {r}");
        // No cost is left without units (a correction reaches the units wherever they went,
        // `engine.stock_zero_qty_zero_amount`), and no other stock rule is broken.
        let r = self.f.t.ok("integrity.start", json!({}));
        let stock: Vec<&Value> = r["violations"]
            .as_array()
            .map(|v| {
                v.iter()
                    .filter(|x| {
                        x["code"]
                            .as_str()
                            .is_some_and(|c| c.starts_with("engine.stock"))
                    })
                    .collect()
            })
            .unwrap_or_default();
        assert!(stock.is_empty(), "integrity.start: {stock:#?}");
    }
}

proptest! {
    // 48 cases by default; `PROPTEST_CASES=1000 cargo test …` for a longer run
    #![proptest_config(ProptestConfig {
        cases: std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(48),
        ..ProptestConfig::default()
    })]

    #[test]
    fn customer_returns_and_negative_stock_settle(
        average in any::<bool>(),
        ops in prop::collection::vec(op_strategy(), 1..30),
    ) {
        let mut w = World::new(average);
        for op in &ops {
            w.apply(op);
        }
        w.check();
    }
}

/// The shape of scenario `inventory/derived/customer-returns-follow-sale-cost` that the
/// recalculation must settle: a sale beyond the stock, returns of it to the same and to another
/// warehouse, the returned goods transferred back, a later sale and its return, then a change of
/// the first receipt's price and the unposting of the first receipt (the sale is left with a
/// shortage its own returns cover).
#[test]
fn a_sale_beyond_the_stock_and_its_own_returns_settle() {
    for average in [false, true] {
        let mut w = World::new(average);
        for op in [
            Op::Receipt {
                day: 7,
                wh: 0,
                qty: 300_000,
                cents: 600_000,
            },
            Op::Receipt {
                day: 11,
                wh: 0,
                qty: 200_000,
                cents: 440_000,
            },
            Op::Sale {
                day: 14,
                wh: 0,
                qty: 350_000,
            },
            Op::Return {
                sale: 0,
                after: 5,
                wh: 0,
                part: 1,
            },
            Op::Return {
                sale: 0,
                after: 7,
                wh: 1,
                part: 1,
            },
            Op::Transfer {
                day: 40,
                from: 1,
                shift: 2,
                qty: 15_000,
            },
            Op::Sale {
                day: 44,
                wh: 0,
                qty: 240_000,
            },
            Op::Return {
                sale: 1,
                after: 4,
                wh: 0,
                part: 1,
            },
            Op::Reprice {
                idx: 0,
                cents: 540_000,
            },
            Op::Unpost { idx: 0 },
        ] {
            w.apply(&op);
            w.check();
        }
    }
}
