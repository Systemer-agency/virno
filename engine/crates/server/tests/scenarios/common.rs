//! A company with every module registered (the open build: the Community edition,
//! `edition_community::EDITION`) and helpers that go through the RPC dispatcher the way the Flutter
//! client does.
#![allow(
    dead_code,
    reason = "shared by the files of this test binary; each uses a part of it"
)]

use engine::prelude::*;
use engine::testing::{TestApp, amount, date};

/// IBANs with valid check digits (the bank account catalog validates them).
pub const ORG_IBAN: &str = "UA933000010000026001000000001";
pub const SEA_IBAN: &str = "UA733000010000026003000000002";

/// Wraps a module from the edition's list in the value that `TestAppBuilder::module` takes: every
/// method, `type_path` too, forwards to the module, so the module keeps its crate (the owner of its
/// marker types).
struct Listed(&'static dyn Module);

impl Module for Listed {
    fn manifest(&self) -> engine::Manifest {
        self.0.manifest()
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        self.0.register(m)
    }
    fn type_path(&self) -> &'static str {
        self.0.type_path()
    }
}

/// The same for a platform-level crate from the list (`TestAppBuilder::platform`).
struct ListedPlatform(&'static dyn engine::PlatformModule);

impl Module for ListedPlatform {
    fn manifest(&self) -> engine::Manifest {
        self.0.manifest()
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        self.0.register(m)
    }
    fn type_path(&self) -> &'static str {
        self.0.type_path()
    }
}

impl engine::PlatformModule for ListedPlatform {
    fn register_core(&self, c: &mut engine::app::CoreBuilder<'_>) {
        self.0.register_core(c)
    }
}

/// The application of `ledgerd` as a test harness (in-memory database): the platform of the
/// engine and the modules of the Community edition in their order (`TestApp::builder` registers
/// the core itself).
pub fn app(today: &str) -> TestApp {
    let mut b = TestApp::builder();
    for e in &server::modules::entries_of(&edition_community::EDITION) {
        if e.code() == server::modules::CORE {
            continue;
        }
        b = match e.platform() {
            Some(p) => b.platform(ListedPlatform(p)),
            None => b.module(Listed(e.module())),
        };
    }
    b.today(date(today)).build()
}

pub fn a(s: &str) -> Amount {
    amount(s)
}

pub fn tr(dr: &str, cr: &str, sum: &str) -> (String, String, Amount) {
    (dr.to_string(), cr.to_string(), amount(sum))
}

pub fn id(v: &Value) -> Id {
    Id::parse(v.as_str().expect("id is a string")).expect("valid id")
}

pub fn amt(v: &Value) -> Amount {
    match v {
        Value::Null => Amount::ZERO,
        Value::String(s) if s.is_empty() => Amount::ZERO,
        Value::String(s) => amount(s),
        other => panic!("not an amount: {other}"),
    }
}

/// A VAT-paying trading company: a current account and a VAT account (СЕА), a customer and a
/// supplier (both VAT payers) with contracts, a warehouse and sugar (VAT 20%, УКТЗЕД 1701).
pub struct World {
    pub t: TestApp,
    pub org: Id,
    pub bank: Id,
    pub sea: Id,
    pub customer: Id,
    pub sale: Id,
    pub supplier: Id,
    pub purchase: Id,
    pub wh: Id,
    pub sugar: Id,
}

impl World {
    pub fn new(today: &str) -> World {
        let mut t = app(today);
        let org = t.org("ТОВ «Наскрізний тест»");
        let bank = t.catalog(
            "bank_account",
            "Поточний рахунок",
            json!({"org": org, "iban": ORG_IBAN, "bankName": "АТ «Демо Банк»", "kind": "CURRENT"}),
        );
        let sea = t.catalog(
            "bank_account",
            "Рахунок СЕА ПДВ",
            json!({"org": org, "iban": SEA_IBAN, "kind": "VAT"}),
        );
        let customer = t.catalog(
            "counterparty",
            "ТОВ «Покупець»",
            json!({"kind": "LEGAL", "edrpou": "41000001", "ipn": "410000010001", "vatPayer": true}),
        );
        let sale = t.catalog(
            "contract",
            "Договір продажу №1",
            json!({"org": org, "counterparty": customer, "kind": "SALE", "number": "1"}),
        );
        let supplier = t.catalog(
            "counterparty",
            "ТОВ «Постачальник»",
            json!({"kind": "LEGAL", "edrpou": "42000001", "ipn": "420000010001", "vatPayer": true}),
        );
        let purchase = t.catalog(
            "contract",
            "Договір постачання №7",
            json!({"org": org, "counterparty": supplier, "kind": "PURCHASE", "number": "7"}),
        );
        let wh = t.warehouse("Основний склад");
        let sugar = t.goods("Цукор");
        World {
            t,
            org,
            bank,
            sea,
            customer,
            sale,
            supplier,
            purchase,
            wh,
            sugar,
        }
    }

    /// Posts the opening balances on 31.12.2025: the current account and the registered capital (Дт
    /// 311 Кт 00 and Дт 00 Кт 401, so the auxiliary account 00 balances).
    pub fn open(&mut self, bank: &str) -> Id {
        self.t.post_doc(
            "opening_balance",
            self.org,
            "2025-12-31",
            json!({}),
            json!({
                "cash": [{"kind": "BANK", "bankAccount": self.bank, "amount": bank}],
                "accounts": [{"account": "401", "cr": bank}],
            }),
        )
    }

    /// Purchase of sugar: `qty` × `price` (VAT included).
    pub fn buy(&mut self, on: &str, qty: &str, price: &str) -> Id {
        self.t.post_doc(
            "trade.purchase_receipt",
            self.org,
            on,
            json!({"counterparty": self.supplier, "contract": self.purchase, "warehouse": self.wh}),
            json!({"goods": [{"item": self.sugar, "qty": qty, "price": price}]}),
        )
    }

    /// Sale of sugar: `qty` × `price` (VAT included).
    pub fn sell(&mut self, on: &str, qty: &str, price: &str) -> Id {
        self.t.post_doc(
            "trade.sales_invoice",
            self.org,
            on,
            json!({"counterparty": self.customer, "contract": self.sale, "warehouse": self.wh}),
            json!({"goods": [{"item": self.sugar, "qty": qty, "price": price}]}),
        )
    }

    /// A posted money document of `mod-cash` on the current account.
    pub fn bank_doc(&mut self, doc_type: &str, on: &str, mut header: Value) -> Id {
        header["bankAccount"] = json!(self.bank);
        self.t.post_doc(doc_type, self.org, on, header, json!({}))
    }

    /// Payment from the customer on the sale contract.
    pub fn receive_payment(&mut self, on: &str, sum: &str) -> Id {
        let h = json!({"operation": "CUSTOMER_PAYMENT", "counterparty": self.customer,
                       "contract": self.sale, "amount": sum});
        self.bank_doc("cash.bank_receipt", on, h)
    }

    /// Payment to a supplier.
    pub fn pay_supplier(&mut self, on: &str, supplier: Id, contract: Id, sum: &str) -> Id {
        let h = json!({"operation": "SUPPLIER_PAYMENT", "counterparty": supplier,
                       "contract": contract, "amount": sum});
        self.bank_doc("cash.bank_payment", on, h)
    }

    /// Payment of a tax (`pdfo`, `military_levy`, `esv`, `vat`, `profit_tax`).
    pub fn pay_tax(&mut self, on: &str, tax: &str, sum: &str) -> Id {
        let tax = self.t.by_code("tax", tax);
        let h = json!({"operation": "TAX_PAYMENT", "tax": tax, "amount": sum});
        self.bank_doc("cash.bank_payment", on, h)
    }

    /// `closing.month.close` that must succeed.
    #[track_caller]
    pub fn close(&mut self, period: &str) -> Value {
        let r = self
            .t
            .close_month(json!({"org": self.org, "period": period}));
        assert_eq!(r["closed"], true, "closing of {period} failed: {r:#}");
        r
    }

    /// Net balance (Дт − Кт) of an account subtree at the end of a date.
    pub fn net(&self, account: &str, on: &str) -> Amount {
        self.t.net(self.org, account, on)
    }

    /// Net balance of an account with the first subconto fixed.
    pub fn net_sub(&self, account: &str, sub: Id, on: &str) -> Amount {
        let org = self.org;
        self.t.read(|ctx| {
            ctx.account_net(
                &org,
                &AccountQuery::new(account).sub(0, sub),
                MomentBound::end_of_day(date(on)),
            )
        })
    }

    /// Entries of a document written by one source (`primary`, `inventory.costing`, a closing step).
    pub fn entries_of(&self, doc: Id, source: &str) -> Vec<(String, String, Amount)> {
        self.t
            .entries(doc)
            .into_iter()
            .filter(|e| e.source == source)
            .map(|e| (e.entry.dr.into(), e.entry.cr.into(), e.entry.amount))
            .collect()
    }

    /// Stock of sugar on the warehouse at the end of a date: (qty, amount).
    pub fn stock(&self, on: &str) -> (Qty, Amount) {
        let (org, wh, item) = (self.org, self.wh, self.sugar);
        let row = self.t.read(|ctx| {
            ctx.balance_total(
                "stock",
                &org,
                MomentBound::end_of_day(date(on)),
                &DimFilter::new().eq("warehouse", wh).eq("item", item),
            )
        });
        (row.qty("qty").unwrap(), row.amount("amount").unwrap())
    }

    /// Money on the current account at the end of a date.
    pub fn bank_balance(&self, on: &str) -> Amount {
        let (org, bank) = (self.org, self.bank);
        self.t.read(|ctx| {
            Ok(ctx
                .balance_total(
                    "cash",
                    &org,
                    MomentBound::end_of_day(date(on)),
                    &DimFilter::new().eq("account", bank),
                )?
                .amount("curAmount")
                .unwrap())
        })
    }

    /// The stored document as API JSON.
    pub fn doc(&mut self, doc: Id) -> Value {
        self.t.ok("doc.get", json!({"id": doc}))
    }
}

/// Value of a financial statement line (`line` cell) in a column.
#[track_caller]
pub fn line_value(r: &ReportResult, line: &str, column: &str) -> Amount {
    r.rows
        .iter()
        .find(|row| row.cells.get("line").and_then(Value::as_str) == Some(line))
        .unwrap_or_else(|| panic!("no line {line}"))
        .amount_of(column)
}

/// Step of a closing result by code.
#[track_caller]
pub fn step<'a>(report: &'a Value, code: &str) -> &'a Value {
    report["steps"]
        .as_array()
        .and_then(|s| s.iter().find(|s| s["code"] == code))
        .unwrap_or_else(|| panic!("no step {code} in {report:#}"))
}
