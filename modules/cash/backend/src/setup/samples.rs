//! The module's sample document for the print samples (`ledgerd print-samples`, the server test
//! `every_print_form_prints_on_the_demo_year`). The demo year buys currency and never sells it, so
//! the application for a sale of currency has nothing to print on. On demand
//! (`print::samples::on_demand`), the rest of the currency bought in the year is sold back in
//! December, at a commercial rate slightly below the НБУ rate of the day. Every call goes through
//! the RPC methods that the clients use. The server runs the builder in a savepoint that it rolls
//! back, so the demo database is never changed.

use std::collections::BTreeMap;

use engine::kinds::{BankAccount, Currency};
use engine::prelude::*;
use engine::typed::{Body, Kind, Ref};
use kernel::CurAmount;
use rust_decimal_macros::dec;
use serde::Serialize;

use crate::documents::currency_purchase::model::{CurrencyPurchase, CurrencyPurchaseHeader};
use crate::documents::currency_sale::model::{CurrencySale, CurrencySaleHeader};

/// Builds the sample of «Продаж валюти» (for `print::samples::Samples`).
pub(crate) fn sample() -> print::samples::SampleSet {
    print::samples::on_demand(&[CurrencySale::CODE], |ctx, org, year| {
        Ok(match currency_sale(ctx, org, year)? {
            Some(id) => BTreeMap::from([(CurrencySale::CODE, id)]),
            None => BTreeMap::new(),
        })
    })
}

/// The params of `rates.get`.
#[derive(Serialize)]
struct RatesGet<'a> {
    currency: &'a Value,
    date: Date,
}

/// The params of `doc.save`: the document, posted.
#[derive(Serialize)]
struct DocSave {
    doc: NewDoc,
    post: bool,
}

/// The document of [`DocSave`].
#[derive(Serialize)]
struct NewDoc {
    #[serde(rename = "type")]
    doc_type: &'static str,
    org: Id,
    date: Date,
    header: Value,
    tables: Value,
}

/// Reads the id of a header reference from JSON.
fn reference<T>(v: &Value) -> Result<Ref<T>> {
    let Some(id) = v.as_str() else {
        return Err(Error::internal(
            "зразок продажу валюти: немає рахунку купівлі",
        ));
    };
    Ok(Ref::new(Id::parse(id).map_err(Error::from)?))
}

/// Sells back on 10 December the rest of the currency bought in the year; `None` if none was
/// bought.
fn currency_sale(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<Option<Id>> {
    let Some(purchase) = print::samples::first_posted(ctx, org, CurrencyPurchase::CODE)? else {
        return Ok(None);
    };
    let date = Date::from_ymd_opt(year, 12, 10)
        .ok_or_else(|| Error::internal("зразок продажу валюти: некоректна дата"))?;
    let h = &purchase["header"];
    let bought = CurrencyPurchaseHeader::F;
    let currency_account = &h[bought.currency_account.name()];
    let account = print::samples::catalog_item(ctx, BankAccount::CODE, currency_account)?;
    let currency = print::samples::catalog_item(ctx, Currency::CODE, &account["data"]["currency"])?;
    let params = RatesGet {
        currency: &currency["code"],
        date,
    };
    let nbu = ctx.call_method("rates.get", serde_json::to_value(params)?)?;
    let nbu: Rate = nbu["rate"]
        .as_str()
        .ok_or_else(|| Error::internal("зразок продажу валюти: немає курсу НБУ"))?
        .parse()
        .map_err(Error::internal)?;
    // The bank buys a little below the official rate.
    let code = currency["code"]
        .as_str()
        .ok_or_else(|| Error::internal("зразок продажу валюти: немає коду валюти"))?;
    let code = kernel::Currency::parse(code).map_err(|e| Error::internal(e.to_string()))?;
    let commercial = kernel::FxRate::of_decimal(code, nbu.decimal() - dec!(0.05), None)
        .map_err(|e| Error::internal(e.to_string()))?
        .rate();
    let f = CurrencySaleHeader::F;
    let header = Body::new()
        .set(f.currency_account, reference(currency_account)?)
        .set(f.bank_account, reference(&h[bought.bank_account.name()])?)
        .cur_text(f.currency_amount, CurAmount::uah(Amount::from_int(500)))
        .set(f.commercial_rate, commercial)
        .set(
            f.purpose,
            "Продаж невикористаного залишку іноземної валюти".to_string(),
        );
    let params = DocSave {
        doc: NewDoc {
            doc_type: CurrencySale::CODE,
            org,
            date,
            header: header.into(),
            tables: Value::Object(serde_json::Map::new()),
        },
        post: true,
    };
    let saved = ctx.call_method("doc.save", serde_json::to_value(params)?)?;
    Ok(Some(print::samples::id_of(&saved)?))
}
