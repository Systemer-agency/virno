//! Shared fixtures of the integration tests.
//!
//! Documents of other modules are replaced with test-only types registered through
//! `TestApp::builder().configure(…)`:
//! * `trade.customer_invoice` (not postable) — `{counterparty, contract, amount}` → `totals.total`;
//! * `trade.sales_invoice` — Дт 361 (362 for a nonresident) Кт 702 + `settlements` (+, customer);
//!   for a currency contract `curAmount` in the header gives the currency amount;
//! * `trade.purchase_receipt` — Дт 92 Кт 631 (632 for a nonresident) + `settlements` (+,
//!   supplier); for a currency contract `curAmount` in the header gives the currency amount. The
//!   sub-account is that of the real documents: `engine::settlements::foreign_accounts`
//!   (by the counterparty, not the currency);
//! * catalog `employee` with `rnokpp`.
//!
//! The stand-ins declare the capabilities of the real types (`engine::caps`): the module finds
//! them by capability, not by code.
#![allow(
    dead_code,
    reason = "shared by the files of this test binary; each uses a part of it"
)]

use engine::prelude::*;
use engine::testing::{FnDocument, TestApp, TestFields, amount, date};
use mod_cash::CashModule;

pub const ORG_IBAN: &str = "UA933000010000026001000000001";
pub const SEA_IBAN: &str = "UA733000010000026003000000002";
pub const USD_IBAN: &str = "UA983000010000026004000000003";
pub const CUSTOMER_IBAN: &str = "UA123000020000026006000000011";
pub const CUSTOMER2_IBAN: &str = "UA823000020000026006000000012";
pub const SUPPLIER_IBAN: &str = "UA143000030000026007000000021";
pub const UNKNOWN_IBAN: &str = "UA163000040000026008000000031";
pub const EMPLOYEE_RNOKPP: &str = "1234509876";

fn amount_doc(code: &str, label: &str, plural: &str) -> DocumentTypeMeta {
    DocumentTypeMeta::new(code, label, plural, "test")
        // Search keys, as trade documents declare them: the picker of the paid invoice filters by
        // them. The counterparty is the party the settlements are with (D05: a money view reads the
        // deal party).
        .field(
            FieldMeta::reference("counterparty", "Контрагент", "counterparty")
                .required()
                .key()
                .party(engine::meta::PartyMeta::default().settles()),
        )
        .field(
            FieldMeta::reference("contract", "Договір", "contract")
                .required()
                .key(),
        )
        .field(FieldMeta::amount("amount", "Сума").required())
        .field(FieldMeta::amount("curAmount", "Сума у валюті"))
}

fn total_recalc(_ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
    let a = doc.header.get_amount("amount")?;
    doc.totals.put("total", a);
    Ok(())
}

/// Registers the stand-ins for other modules' documents (employee cards are a core catalog).
pub fn stubs(m: &mut ModuleBuilder<'_>) {
    m.document(
        FnDocument::new(
            amount_doc(
                "trade.customer_invoice",
                "Рахунок покупцю",
                "Рахунки покупцям",
            )
            .capability(Cap::InvoiceForPayment)
            .number_prefix("РП-")
            .not_postable(),
            |_ctx, _doc| Ok(MovementSet::new()),
        )
        .with_recalc(total_recalc),
    );
    m.document(
        FnDocument::new(
            amount_doc(
                "trade.sales_invoice",
                "Реалізація товарів і послуг",
                "Реалізації",
            )
            .capability(Cap::Supply(engine::settlements::Side::Customer))
            .capability(Cap::VatFirstEvent(engine::settlements::Side::Customer))
            .number_prefix("РН-"),
            |ctx, doc| {
                let cp = doc.header.req_id("counterparty", "Контрагент")?;
                let contract = doc.header.req_id("contract", "Договір")?;
                let a = doc.header.get_amount("amount")?;
                let cur = doc.header.opt_amount("curAmount")?;
                let mut set = MovementSet::new();
                let debt = engine::settlements::Side::Customer
                    .debt_account(engine::settlements::foreign_accounts(ctx, &cp)?);
                let e = match cur {
                    Some(c) => GlEntry::new(debt, "702", a)
                        .dr_cur(kernel::CurAmount::new(c, kernel::Currency::USD)),
                    None => GlEntry::new(debt, "702", a),
                };
                set.entry(e.dr_subs([cp, contract]));
                set.movement(
                    RegMovement::receipt("settlements")
                        .dim("counterparty", cp)
                        .dim("contract", contract)
                        .dim("side", "CUSTOMER")
                        .amount("amount", a)
                        .amount("curAmount", cur.unwrap_or(a)),
                );
                Ok(set)
            },
        )
        .with_recalc(total_recalc),
    );
    m.document(
        FnDocument::new(
            amount_doc(
                "trade.purchase_receipt",
                "Надходження товарів і послуг",
                "Надходження",
            )
            .capability(Cap::Supply(engine::settlements::Side::Supplier))
            .capability(Cap::VatFirstEvent(engine::settlements::Side::Supplier))
            .number_prefix("ПН-"),
            |ctx, doc| {
                let cp = doc.header.req_id("counterparty", "Контрагент")?;
                let contract = doc.header.req_id("contract", "Договір")?;
                let a = doc.header.get_amount("amount")?;
                let cur = doc.header.opt_amount("curAmount")?;
                let item = ctx.require_catalog_by_code("expense_item", "other")?.id;
                let mut set = MovementSet::new();
                let debt = engine::settlements::Side::Supplier
                    .debt_account(engine::settlements::foreign_accounts(ctx, &cp)?);
                let e = match cur {
                    Some(c) => GlEntry::new("92", debt, a)
                        .cr_cur(kernel::CurAmount::new(c, kernel::Currency::USD)),
                    None => GlEntry::new("92", debt, a),
                };
                set.entry(e.dr_subs([item]).cr_subs([cp, contract]));
                set.movement(
                    RegMovement::receipt("settlements")
                        .dim("counterparty", cp)
                        .dim("contract", contract)
                        .dim("side", "SUPPLIER")
                        .amount("amount", a)
                        .amount("curAmount", cur.unwrap_or(a)),
                );
                Ok(set)
            },
        )
        .with_recalc(total_recalc),
    );
}

pub fn app() -> TestApp {
    TestApp::builder()
        .module(CashModule)
        .configure(stubs)
        .build()
}

/// The app with the print module (print forms tests).
pub fn print_app() -> TestApp {
    TestApp::builder()
        .platform(print::PrintModule)
        .module(CashModule)
        .configure(stubs)
        .build()
}

/// Details of the organization used in the print form tests.
pub const ORG_EDRPOU: &str = "34554322";
pub const DIRECTOR: &str = "Бондаренко Олег Іванович";
pub const ACCOUNTANT: &str = "Шевченко Марія Петрівна";
pub const CASHIER: &str = "Коваль Ірина Петрівна";
/// The РНОКПП of the cashier (fictional, the check digit right).
pub const CASHIER_RNOKPP: &str = "3100000446";

/// Organization with a hryvnia current account, a VAT account (СЕА), a cash desk, a customer,
/// a supplier (VAT payer) with contracts and an employee.
pub struct Fx {
    pub t: TestApp,
    pub org: Id,
    pub bank: Id,
    pub sea: Id,
    pub cash: Id,
    pub customer: Id,
    pub sale: Id,
    pub supplier: Id,
    pub purchase: Id,
    pub employee: Id,
}

impl Fx {
    pub fn new() -> Fx {
        let mut t = app();
        let org = t.org("ТОВ «Тест»");
        Fx::with(t, org)
    }

    /// The fixture with the print module, an organization with full details (director, chief
    /// accountant, ЄДРПОУ, address) and a cashier for the cash desk.
    pub fn print() -> Fx {
        let mut t = print_app();
        let org = t.catalog(
            "organization",
            "ТОВ «Тест»",
            json!({
                "fullName": "Товариство з обмеженою відповідальністю «Тест»",
                "edrpou": ORG_EDRPOU,
                "vatPayer": true,
                "ipn": "345543226548",
                "taxSystem": "GENERAL",
                "address": "03150, м. Київ, вул. Прикладна, 1, оф. 12",
                "director": DIRECTOR,
                "accountant": ACCOUNTANT,
            }),
        );
        Fx::with(t, org)
    }

    pub fn with(mut t: TestApp, org: Id) -> Fx {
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
        // The cashier is the person card of an employee record; the forms print its name.
        let employee = t.employee(org, CASHIER, json!({"rnokpp": CASHIER_RNOKPP}));
        let cashier = t
            .read(|ctx| ctx.catalog_item(&employee))
            .data
            .get_str("person")
            .unwrap();
        let cash = t.catalog(
            "cash_desk",
            "Основна каса",
            json!({"org": org, "cashier": cashier}),
        );
        let customer = t.catalog(
            "counterparty",
            "ТОВ «Альфа»",
            json!({"kind": "LEGAL", "edrpou": "41000001", "iban": CUSTOMER_IBAN}),
        );
        let sale = t.catalog(
            "contract",
            "Договір продажу №1",
            json!({"org": org, "counterparty": customer, "kind": "SALE"}),
        );
        let supplier = t.catalog(
            "counterparty",
            "ТОВ «Постачальник»",
            json!({"kind": "LEGAL", "edrpou": "42000001", "iban": SUPPLIER_IBAN,
                   "vatPayer": true, "ipn": "420000010001"}),
        );
        let purchase = t.catalog(
            "contract",
            "Договір постачання №7",
            json!({"org": org, "counterparty": supplier, "kind": "PURCHASE"}),
        );
        let employee = t.employee(
            org,
            "Іваненко Іван Іванович",
            json!({"rnokpp": EMPLOYEE_RNOKPP}),
        );
        Fx {
            t,
            org,
            bank,
            sea,
            cash,
            customer,
            sale,
            supplier,
            purchase,
            employee,
        }
    }

    /// Opening balances of the money register (bank and cash desk) on 2026-02-28.
    pub fn open_money(&mut self, bank: &str, cash: &str) {
        let mut rows = Vec::new();
        if bank != "0" {
            rows.push(json!({"kind": "BANK", "bankAccount": self.bank, "amount": bank}));
        }
        if cash != "0" {
            rows.push(json!({"kind": "CASH", "cashDesk": self.cash, "amount": cash}));
        }
        self.t.post_doc(
            "opening_balance",
            self.org,
            "2026-02-28",
            json!({}),
            json!({"cash": rows}),
        );
    }

    pub fn sale(&mut self, on: &str, sum: &str) -> Id {
        let (org, cp, c) = (self.org, self.customer, self.sale);
        self.t.post_doc(
            "trade.sales_invoice",
            org,
            on,
            json!({"counterparty": cp, "contract": c, "amount": sum}),
            json!({}),
        )
    }

    pub fn purchase(&mut self, on: &str, sum: &str) -> Id {
        let (org, cp, c) = (self.org, self.supplier, self.purchase);
        self.t.post_doc(
            "trade.purchase_receipt",
            org,
            on,
            json!({"counterparty": cp, "contract": c, "amount": sum}),
            json!({}),
        )
    }

    /// Money document JSON.
    pub fn money(&self, doc_type: &str, on: &str, header: Value) -> Value {
        let mut h = header;
        let holder = if doc_type.starts_with("cash.bank") {
            "bankAccount"
        } else {
            "cashDesk"
        };
        if h.get(holder).is_none() {
            h[holder] = json!(if holder == "bankAccount" {
                self.bank
            } else {
                self.cash
            });
        }
        self.t.doc_json(doc_type, self.org, on, h, json!({}))
    }

    /// Posts a money document; returns its id.
    #[track_caller]
    pub fn post(&mut self, doc_type: &str, on: &str, header: Value) -> Id {
        let doc = self.money(doc_type, on, header);
        let v = self.t.save_doc(doc, true);
        Id::parse(v["id"].as_str().unwrap()).unwrap()
    }

    /// Saves and posts; returns the stored document JSON.
    #[track_caller]
    pub fn post_json(&mut self, doc_type: &str, on: &str, header: Value) -> Value {
        let doc = self.money(doc_type, on, header);
        self.t.save_doc(doc, true)
    }

    /// Error of posting a money document.
    #[track_caller]
    pub fn post_err(
        &mut self,
        doc_type: &str,
        on: &str,
        header: Value,
    ) -> engine::testing::RpcError {
        let doc = self.money(doc_type, on, header);
        self.t.err("doc.save", json!({"doc": doc, "post": true}))
    }

    /// Register balance (resource) for a filter at the end of a date.
    pub fn reg(&self, register: &str, filter: DimFilter, resource: &str, on: &str) -> Amount {
        let org = self.org;
        self.t.read(|ctx| {
            ctx.balance_total(register, &org, MomentBound::end_of_day(date(on)), &filter)?
                .amount(resource)
        })
    }

    pub fn customer_balance(&self, on: &str) -> Amount {
        self.reg(
            "settlements",
            DimFilter::new()
                .eq("counterparty", self.customer)
                .eq("contract", self.sale)
                .eq("side", "CUSTOMER"),
            "amount",
            on,
        )
    }

    pub fn supplier_balance(&self, on: &str) -> Amount {
        self.reg(
            "settlements",
            DimFilter::new()
                .eq("counterparty", self.supplier)
                .eq("contract", self.purchase)
                .eq("side", "SUPPLIER"),
            "amount",
            on,
        )
    }

    pub fn cash_balance(&self, kind: &str, holder: Id, on: &str) -> Amount {
        self.reg(
            "cash",
            DimFilter::new().eq("kind", kind).eq("account", holder),
            "curAmount",
            on,
        )
    }

    pub fn accountable(&self, on: &str) -> Amount {
        self.reg(
            "accountable",
            DimFilter::new().eq("employee", self.employee),
            "amount",
            on,
        )
    }

    /// Movements of a register written by a document.
    pub fn movements(&self, doc: Id, register: &str) -> Vec<StoredMovement> {
        self.t.read(|ctx| {
            Ok(ctx
                .recorder_movements(&doc)?
                .into_iter()
                .filter(|m| m.register == register)
                .collect())
        })
    }

    pub fn id_of(&self, code_type: &str, code: &str) -> Id {
        self.t.by_code(code_type, code)
    }
}

impl Default for Fx {
    fn default() -> Self {
        Self::new()
    }
}

pub fn a(s: &str) -> Amount {
    amount(s)
}

/// `(dr, cr, amount)` triples with plain `&str` accounts for terse assertions.
pub fn triples(t: &TestApp, doc: Id) -> Vec<(String, String, Amount)> {
    t.entry_triples(doc)
}

pub fn tr(dr: &str, cr: &str, sum: &str) -> (String, String, Amount) {
    (dr.to_string(), cr.to_string(), amount(sum))
}

pub fn id(v: &Value) -> Id {
    Id::parse(v.as_str().expect("id string")).expect("valid id")
}
