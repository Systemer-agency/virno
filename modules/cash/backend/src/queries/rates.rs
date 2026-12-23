//! The currencies in circulation without today's NBU rate: the indicator «Курс валюти не введено»
//! of the workplace «Банк і каса» ([`crate::review`]).
//!
//! **Basis.** A currency operation is valued at the NBU rate of its date (НП(С)БО 21 п. 5). The NBU
//! sets the rate every working day, and it is in force from the next working day. The rate set
//! **for** the last working day of a week stays in force during the days off after it; the rate set
//! **on** that day starts on the first working day of the next week: постанова Правління НБУ від
//! 02.11.2026 № 125, розд. III п. 19, from 04.11.2026; before it постанова Правління НБУ від
//! 10.12.2019 № 148, розд. III п. 10 (ред. від 31.03.2025), the same rule (both read). A record in
//! chekchek is the day the rate is in force from, so by the norm every working day needs a record
//! of its own (a Friday record is in force Friday to Sunday).
//!
//! The indicator uses the same function [`fresh_rate_since`] by which the rule
//! `engine.rate_for_currency_operation` judges a posted operation: today's rate counts as entered
//! if the last record is not older than the previous working day (a record may be dated by the day
//! the rate was set). This is softer than the norm by a day. A currency with no rate at all is not
//! entered either.
//!
//! **Which currencies**: those in circulation, not every currency of the catalog (without a
//! currency operation today a missing rate spoils nothing). They are the currency of a bank account
//! or a cash desk with a balance at the end of today, and the currency named by a bank or cash desk
//! document dated today, posted or not (a money document by its bank account or cash desk, a
//! purchase or a sale of currency by its currency account). A document of another module in a
//! currency (a sale under a contract in USD) is not read: the rule judges its rate at its posting.

use std::collections::BTreeMap;

use engine::calendar::NormCalendar;
use engine::fx::{fresh_rate_since, rate_on};
use engine::prelude::*;
use engine::typed::Kind;

use crate::documents::currency_purchase::model::{CurrencyPurchase, CurrencyPurchaseHeader};
use crate::documents::currency_sale::model::{CurrencySale, CurrencySaleHeader};
use crate::documents::money_common::shared::id_at;
use crate::documents::{MONEY_DOCS, money_spec};

/// A currency in circulation without the NBU rate of today.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RateNotEntered {
    /// The code of the currency (`USD`).
    pub currency: String,
    /// The date of the last record of its rate; `None`: no rate at all.
    pub last: Option<Date>,
}

/// The currencies of `org` in circulation on `today` without the rate of today, in the order of
/// the bank accounts and the cash desks (see the module documentation).
pub fn rates_not_entered(read: &ReadCtx<'_>, org: &Id, today: Date) -> Result<Vec<RateNotEntered>> {
    let mut used: Vec<String> = Vec::new();
    let mut add = |c: &str| {
        if !used.iter().any(|u| u == c) {
            used.push(c.to_string());
        }
    };
    // The foreign holders of the organization, by id, with their balances at the end of today.
    let mut foreign: BTreeMap<Id, String> = BTreeMap::new();
    for b in super::balances(read, org, today)? {
        if !engine::fx::is_foreign(&b.currency) {
            continue;
        }
        if !b.cur_amount.is_zero() {
            add(&b.currency);
        }
        foreign.insert(b.id, b.currency);
    }
    let mut types: Vec<String> = MONEY_DOCS.iter().map(|s| s.code.to_string()).collect();
    types.push(CurrencyPurchase::CODE.to_string());
    types.push(CurrencySale::CODE.to_string());
    let docs = read.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(types),
        from: Some(today),
        to: Some(today),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    for d in docs {
        let holder = match money_spec(&d.doc_type) {
            Some(spec) => spec.holder_of(&d)?,
            None if d.doc_type == CurrencySale::CODE => {
                id_at(&d.header, CurrencySaleHeader::F.currency_account)?
            }
            None => id_at(&d.header, CurrencyPurchaseHeader::F.currency_account)?,
        };
        if let Some(c) = holder.and_then(|h| foreign.get(&h)) {
            add(c);
        }
    }
    let cal = NormCalendar::load(read)?;
    let since = fresh_rate_since(&cal, today);
    let mut out = Vec::new();
    for currency in used {
        let last = rate_on(read, &currency, today)?.map(|r| r.valid_from);
        if last.is_none_or(|d| d < since) {
            out.push(RateNotEntered { currency, last });
        }
    }
    Ok(out)
}
