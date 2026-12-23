//! Shared fixtures of the integration tests: an application with the assets module and a
//! test-only closing document that plays the role of `month_closing` of `mod-closing`.
#![allow(
    dead_code,
    reason = "shared by the files of this test binary; each uses a part of it"
)]

use engine::prelude::*;
use engine::testing::{FnDocument, TestApp, amount, date};
use mod_assets::AssetsModule;

pub use engine::testing::amount as a;

/// Test-only system document standing for `month_closing` of the closing orchestrator.
pub const CLOSING: &str = "test_month_closing";

pub fn app() -> TestApp {
    builder(false).build()
}

/// The application; `print` adds the print forms (`print::PrintModule`). The bank accounts that the
/// organization's details are read from and the employee cards with the positions of the
/// signatories are catalogs of the core.
fn builder(print: bool) -> engine::testing::TestAppBuilder {
    let mut b = TestApp::builder().module(AssetsModule);
    if print {
        b = b.platform(print::PrintModule);
    }
    b.configure(move |app| {
        app.document(FnDocument::new(
            DocumentTypeMeta::new(CLOSING, "Закриття місяця (тест)", "Закриття місяця", "test")
                .system(),
            |_ctx, _doc| Ok(MovementSet::new()),
        ));
    })
    .today(date("2026-01-10"))
}

/// IBAN of the organization in [`print_fx`] (МФО 322313 — АТ «Укрексімбанк»).
pub const ORG_IBAN: &str = "UA213223130000026007233566001";
/// IBAN of the buyer in [`print_fx`] (МФО 305299 — АТ КБ «ПриватБанк»).
pub const BUYER_IBAN: &str = "UA913052990000026006000000011";

/// An application with print forms (`print::PrintModule`), an organization with a bank account and
/// counterparties with full details.
pub fn print_fx() -> Fx {
    print_fx_of(builder(true))
}

fn print_fx_of(b: engine::testing::TestAppBuilder) -> Fx {
    let mut t = b.build();
    let org = t.catalog(
        "organization",
        "ТОВ «Основа»",
        json!({
            "fullName": "Товариство з обмеженою відповідальністю «Основа»",
            "edrpou": "34554322",
            "ipn": "345543226548",
            "vatPayer": true,
            "taxSystem": "GENERAL",
            "address": "03150, м. Київ, вул. Прикладна, 1",
            "director": "Бондаренко Олег Іванович",
            "accountant": "Шевченко Марія Петрівна",
        }),
    );
    t.catalog(
        "bank_account",
        "Поточний рахунок",
        json!({"org": org, "iban": ORG_IBAN, "bankName": "АТ «Укрексімбанк»", "bankCode": "322313",
               "kind": "CURRENT"}),
    );
    let supplier = t.counterparty("ТОВ «Постачальник техніки»");
    let purchase = t.contract(org, engine::typed::Ref::new(supplier), "PURCHASE");
    let buyer = t.catalog(
        "counterparty",
        "ТОВ «Авто-Лайн»",
        json!({"kind": "LEGAL", "fullName": "Товариство з обмеженою відповідальністю «Авто-Лайн»",
               "edrpou": "41111111", "ipn": "411111126591", "vatPayer": true, "iban": BUYER_IBAN,
               "address": "02094, м. Київ, вул. Торгова, 10", "phone": "+380441234567"}),
    );
    let sale = t.catalog(
        "contract",
        "Договір купівлі-продажу № КП-7",
        json!({"org": org, "counterparty": buyer, "kind": "SALE", "number": "КП-7",
               "date": "2026-09-20"}),
    );
    Fx {
        t,
        org,
        supplier,
        purchase,
        buyer,
        sale,
        inventory: 0,
    }
}

/// A fixture: organization, supplier and buyer with contracts.
pub struct Fx {
    pub t: TestApp,
    pub org: Id,
    pub supplier: Id,
    pub purchase: Id,
    pub buyer: Id,
    pub sale: Id,
    inventory: u32,
}

pub fn fx() -> Fx {
    let mut t = app();
    let org = t.org("ТОВ «Основа»");
    // A VAT payer: its VAT is the tax credit of the receipts (п. 198.6 ПКУ).
    let supplier = t.catalog(
        "counterparty",
        "ТОВ «Постачальник техніки»",
        json!({"kind": "LEGAL", "edrpou": "42222222", "ipn": "422222226591", "vatPayer": true}),
    );
    let purchase = t.contract(org, engine::typed::Ref::new(supplier), "PURCHASE");
    let buyer = t.counterparty("ТОВ «Покупець»");
    let sale = t.contract(org, engine::typed::Ref::new(buyer), "SALE");
    Fx {
        t,
        org,
        supplier,
        purchase,
        buyer,
        sale,
        inventory: 0,
    }
}

pub fn merge(base: &mut Value, extra: Value) {
    if let (Some(b), Value::Object(e)) = (base.as_object_mut(), extra) {
        for (k, v) in e {
            if v.is_null() {
                b.remove(&k);
            } else {
                b.insert(k, v);
            }
        }
    }
}

impl Fx {
    /// Card data with defaults: account 104, expenses 92, straight line 36 months, tax group 4
    /// with 60 months. `extra` overrides (null removes a key).
    pub fn card_data(&mut self, extra: Value) -> Value {
        self.inventory += 1;
        let mut data = json!({
            "org": self.org,
            "inventoryNumber": format!("{:04}", self.inventory),
            "account": "104",
            "expense": {"account": "92"},
            "method": "STRAIGHT_LINE",
            "usefulLife": 36,
            "taxGroup": "4",
            "taxUsefulLife": 60,
        });
        merge(&mut data, extra);
        data
    }

    /// Creates an asset card.
    #[track_caller]
    pub fn asset(&mut self, name: &str, extra: Value) -> Id {
        let data = self.card_data(extra);
        self.t.catalog("fixed_asset", name, data)
    }

    /// Posts an `assets.receipt` with rows `(asset, net amount, vat rate)`.
    #[track_caller]
    pub fn receive(&mut self, on: &str, rows: &[(Id, &str, &str)]) -> Id {
        let rows: Vec<Value> = rows
            .iter()
            .map(|(asset, amount, rate)| json!({"asset": asset, "amount": amount, "vatRate": rate}))
            .collect();
        self.t.post_doc(
            "assets.receipt",
            self.org,
            on,
            json!({"counterparty": self.supplier, "contract": self.purchase}),
            json!({"assets": rows}),
        )
    }

    /// Posts an `assets.commissioning` of the assets.
    #[track_caller]
    pub fn commission(&mut self, on: &str, assets: &[Id]) -> Id {
        let rows: Vec<Value> = assets.iter().map(|a| json!({"asset": a})).collect();
        self.t.post_doc(
            "assets.commissioning",
            self.org,
            on,
            json!({}),
            json!({"assets": rows}),
        )
    }

    /// Card + receipt (net `cost`, VAT 20%) + commissioning.
    #[track_caller]
    pub fn acquire(
        &mut self,
        name: &str,
        extra: Value,
        cost: &str,
        received: &str,
        commissioned: &str,
    ) -> Id {
        let asset = self.asset(name, extra);
        self.receive(received, &[(asset, cost, "20")]);
        self.commission(commissioned, &[asset]);
        asset
    }

    /// Posts an output document for the production method.
    #[track_caller]
    pub fn output(&mut self, on: &str, asset: Id, qty: &str) -> Id {
        self.t.post_doc(
            "assets.output",
            self.org,
            on,
            json!({}),
            json!({"assets": [{"asset": asset, "qty": qty}]}),
        )
    }

    /// Runs the closing step for a month the way the orchestrator does: the step's movements
    /// replace the previous ones on the month's closing document.
    #[track_caller]
    pub fn close(&mut self, period: &str) -> StepOutcome {
        let period: Period = period.parse().expect("period");
        let org = self.org;
        self.t.write(|ctx| {
            let doc = match closing_doc(ctx, &org, period)? {
                Some(d) => d,
                None => {
                    let mut d = Document::new(CLOSING, org, period.last_day());
                    d.seq = i64::MAX - 1000 + 20;
                    ctx.save_document(d, true)?
                }
            };
            let step = ctx
                .app()
                .closing_steps()
                .iter()
                .find(|s| s.code() == "assets.depreciation")
                .cloned()
                .expect("assets.depreciation step");
            let out = engine::testing::run_closing_step(ctx, step.as_ref(), &org, period)?;
            engine::testing::raw(ctx).replace_movements(
                &engine::testing::recorder(engine::typed::AnyDocRef(doc.id), org, doc.moment()),
                step.code(),
                out.movements.clone(),
            )?;
            Ok(out)
        })
    }

    /// Reopens a month closed by [`Fx::close`]: the movements of its step are removed, as the
    /// orchestrator does when a closed month is reopened.
    #[track_caller]
    pub fn reopen(&mut self, period: &str) {
        let period: Period = period.parse().expect("period");
        let org = self.org;
        self.t.write(|ctx| {
            let Some(doc) = closing_doc(ctx, &org, period)? else {
                return Ok(());
            };
            engine::testing::raw(ctx).replace_movements(
                &engine::testing::recorder(engine::typed::AnyDocRef(doc.id), org, doc.moment()),
                "assets.depreciation",
                MovementSet::new(),
            )
        })
    }

    /// Closes months `from..=to` one by one.
    #[track_caller]
    pub fn close_range(&mut self, from: &str, to: &str) {
        let from: Period = from.parse().expect("period");
        let to: Period = to.parse().expect("period");
        for p in from.through(to) {
            let _ = self.close(&p.to_string());
        }
    }

    /// Closing document of a month.
    pub fn closing_id(&self, period: &str) -> Option<Id> {
        let period: Period = period.parse().expect("period");
        let org = self.org;
        self.t
            .read(|ctx| closing_doc(ctx, &org, period))
            .map(|d| d.id)
    }

    /// `(dr, cr, amount)` of the closing document of a month.
    pub fn closing_entries(&self, period: &str) -> Vec<(String, String, Amount)> {
        match self.closing_id(period) {
            Some(id) => self.t.entry_triples(id),
            None => Vec::new(),
        }
    }

    /// Accounting depreciation of an asset in the closing entries of a month.
    pub fn closing_amount(&self, period: &str, asset: Id) -> Amount {
        match self.closing_id(period) {
            Some(id) => self
                .t
                .entries(id)
                .iter()
                .filter(|e| e.entry.cr_sub[0].as_deref() == Some(asset.to_string().as_str()))
                .map(|e| e.entry.amount)
                .sum(),
            None => Amount::ZERO,
        }
    }

    /// Tax depreciation of an asset accrued by the closing step of a month.
    pub fn closing_tax(&self, period: &str, asset: Id) -> Amount {
        let Some(id) = self.closing_id(period) else {
            return Amount::ZERO;
        };
        let org = self.org;
        self.t.read(|ctx| {
            Ok(ctx
                .movements(
                    &MovementQuery::new("assets.tax_depreciation", org)
                        .recorder(id)
                        .filter(DimFilter::new().eq("asset", asset)),
                )?
                .iter()
                .map(|m| m.row.amount("amount").unwrap())
                .sum())
        })
    }

    /// Accumulated accounting depreciation (credit balance of 13x for the asset) at a date.
    pub fn accumulated(&self, asset: Id, on: &str) -> Amount {
        let org = self.org;
        self.t.read(|ctx| {
            Ok(-ctx.account_net(
                &org,
                &AccountQuery::new("13").sub(0, asset),
                MomentBound::end_of_day(date(on)),
            )?)
        })
    }

    /// Net balance of an account for the asset at a date.
    pub fn asset_net(&self, account: &str, asset: Id, on: &str) -> Amount {
        let org = self.org;
        self.t.read(|ctx| {
            ctx.account_net(
                &org,
                &AccountQuery::new(account).sub(0, asset),
                MomentBound::end_of_day(date(on)),
            )
        })
    }

    /// `(cost, accumulated)` of `assets.tax_depreciation` for the asset at a date.
    pub fn tax_balance(&self, asset: Id, on: &str) -> (Amount, Amount) {
        let org = self.org;
        self.t.read(|ctx| {
            let r = ctx.balance_total(
                "assets.tax_depreciation",
                &org,
                MomentBound::end_of_day(date(on)),
                &DimFilter::new().eq("asset", asset),
            )?;
            Ok((r.amount("cost").unwrap(), r.amount("amount").unwrap()))
        })
    }

    /// Number of assets in use (register `assets.in_use`) for an asset at a date.
    pub fn in_use(&self, asset: Id, on: &str) -> i64 {
        let org = self.org;
        self.t.read(|ctx| {
            Ok(ctx
                .balance_total(
                    "assets.in_use",
                    &org,
                    MomentBound::end_of_day(date(on)),
                    &DimFilter::new().eq("asset", asset),
                )?
                .int("count")
                .unwrap())
        })
    }

    /// Policy option `assets` (e.g. `{"yearBasis": "USAGE"}`) from a date.
    pub fn set_assets_policy(&mut self, from: &str, options: Value) {
        let mut policy = AccountingPolicy::default();
        policy.merge_json("assets", options);
        self.t.set_policy(self.org, from, &policy);
    }

    pub fn set_mnma_half(&mut self, from: &str) {
        self.set_assets_policy(from, serde_json::json!({"mnmaMethod": "50_50"}));
    }
}

fn closing_doc(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<Option<Document>> {
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![CLOSING.to_string()]),
        from: Some(period.last_day()),
        to: Some(period.last_day()),
        ..Default::default()
    })?;
    Ok(docs.into_iter().next())
}

/// Triples helper for expected entries.
pub fn tr(dr: &str, cr: &str, sum: &str) -> (String, String, Amount) {
    (dr.to_string(), cr.to_string(), amount(sum))
}

/// Id from a JSON value.
pub fn id_of(v: &Value) -> Id {
    Id::parse(v.as_str().expect("id string")).expect("valid id")
}
