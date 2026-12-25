//! «Валюта» (service `fx`): the currency of a contract, of a money holder or of any catalog item
//! with a `currency` reference ([`Currency`]), the NBU rate on a date ([`FxRate`], [`fx_rate_on`]),
//! an amount in the currency with its hryvnias ([`Valued`]), the exchange difference of currency
//! money written off on the date of the operation ([`money`]), the month-end revaluation of
//! monetary items ([`revaluation`], closing step `fx_revaluation`) and the hryvnia valuation of a
//! document under a contract with an advance, row by row with the base and the VAT of the row
//! ([`valuation`], trade and assets).
//!
//! One implementation for every module: trade, cash, vat, finance, payroll, assets and closing need
//! no local helpers. The rates themselves are the information register [`EXCHANGE_RATES`] of the
//! platform (`ReadCtx::rate`, `ReadCtx::to_uah`).
//!
//! Law: П(С)БО 21 «Вплив змін валютних курсів»: an operation in a foreign currency is recorded in
//! hryvnias at the NBU rate of its date (п. 5), monetary items are recalculated on the date of an
//! operation with them and on the balance sheet date (п. 7, 8), non-monetary items (advances) keep
//! their historical rate (п. 6). Закон № 996-XIV ст. 9 ч. 3: operations in a foreign currency are
//! also recorded in the currency of the payment.

pub mod activity;
pub mod by_calculator;
pub mod debt;
pub mod exchange;
pub mod invariants;
pub mod money;
pub mod nbu_file;
pub mod revaluation;
pub mod valuation;

use kernel::{Currency, Date, FxRate, Id, Rate};

use crate::accounting::cash::HolderKind;
use crate::catalog::CatalogItem;
use crate::document::Document;
use crate::error::Result;
use crate::fields::Fields;
use crate::meta::FieldKind;
use crate::posting::PostingReads;
use crate::typed::FieldSet;

pub use crate::platform::ledger::info::{EXCHANGE_RATES, UAH};
pub use activity::{
    FxActivity, FxTargets, SoldAssetDebt, difference_targets, fx_activity, item_activity,
};
pub use revaluation::{
    FxPolicy, FxRevaluation, NON_OPERATING_DEFAULT, NON_OPERATING_POLICY_KEY, REVALUATION,
    SOLD_ASSET_DEBT_POLICY_KEY, is_advance_balance, non_operating_prefixes, revaluation_levels,
};
pub use valuation::{
    DocumentValuation, RowCur, RowUah, deal_rate, deal_rate_on, document_valuation,
};

/// The currency for a code of the catalog `currency` (`None` if the code is not an ISO 4217 letter
/// code; the catalog does not check it).
pub fn parse_currency(code: &str) -> Option<Currency> {
    // saturate: a code that is not a currency is none (`None` of the API)
    Currency::parse(code.trim()).ok()
}

/// The currency of a `currency` catalog item (the hryvnia when the reference is empty). A
/// reference to an item that does not exist, or whose code is not a letter code of ISO 4217, is
/// an error.
pub fn currency(ctx: &dyn crate::posting::BoundedReads, currency: Option<Id>) -> Result<Currency> {
    let code = currency_code(ctx, currency)?;
    Currency::parse(code.trim()).map_err(|e| {
        crate::error::Error::validation(format!("{e} — виправте код валюти в довіднику «Валюти»"))
    })
}

/// The currency of a contract (the hryvnia when not set, when the contract does not exist or when
/// the code of its currency is not in ISO 4217; lenient like [`contract_currency`]).
pub fn contract_currency_of(
    ctx: &dyn crate::posting::BoundedReads,
    contract: &Id,
) -> Result<Currency> {
    // saturate: a contract without a currency is in hryvnias (the default of the card)
    Ok(parse_currency(&contract_currency(ctx, contract)?).unwrap_or(Currency::UAH))
}

/// The currency of a contract for its amounts in a currency (the settlements in the currency of the
/// contract): the hryvnia when not set or when the contract does not exist. A currency code that is
/// not three Latin letters (a card in an older database, saved before the catalog checked codes) is
/// an error, as in the typed reading of the amounts (`typed::Currencies`).
pub fn contract_currency_strict(
    ctx: &dyn crate::posting::BoundedReads,
    contract: crate::typed::Ref<crate::kinds::Contract>,
) -> Result<Currency> {
    match ctx.catalog_item_opt(&contract.id())? {
        Some(item) => {
            use crate::typed::TypedRow;
            let card = item
                .data
                .read(crate::accounting::catalogs::contract::ContractData::F.currency)?;
            currency(ctx, card.map(|c| c.id()))
        }
        None => Ok(Currency::UAH),
    }
}

/// Whether a currency code is a foreign currency (not the hryvnia, not empty).
pub fn is_foreign(code: &str) -> bool {
    !code.is_empty() && code != UAH
}

/// Code of a `currency` catalog item (`UAH` when the reference is empty). A reference to an item
/// that does not exist is an error.
pub fn currency_code(
    ctx: &dyn crate::posting::BoundedReads,
    currency: Option<Id>,
) -> Result<String> {
    match currency {
        None => Ok(UAH.to_string()),
        Some(id) => Ok(ctx.catalog_item_of("currency", &id)?.code),
    }
}

/// Code of a foreign currency; `None` for the hryvnia, an empty reference, an item without a code
/// or an item that no longer exists (for reports and checks that must not fail on a broken
/// reference).
pub fn foreign_code(
    ctx: &dyn crate::posting::BoundedReads,
    currency: Option<Id>,
) -> Result<Option<String>> {
    let Some(id) = currency else { return Ok(None) };
    let Some(item) = ctx.catalog_item_opt(&id)? else {
        return Ok(None);
    };
    Ok(is_foreign(item.code.trim()).then_some(item.code))
}

/// Currency code of a catalog item with a `currency` reference — a contract, a bank account, a
/// cash desk (`UAH` when not set).
pub fn currency_of(ctx: &dyn crate::posting::BoundedReads, item: &CatalogItem) -> Result<String> {
    currency_code(ctx, item.data.get_id("currency")?)
}

/// Currency code of a contract (`UAH` when not set or when the contract does not exist).
pub fn contract_currency(ctx: &dyn crate::posting::BoundedReads, contract: &Id) -> Result<String> {
    match ctx.catalog_item_opt(contract)? {
        Some(item) => currency_of(ctx, &item),
        None => Ok(UAH.to_string()),
    }
}

/// Whether a contract is in a foreign currency.
pub fn contract_is_foreign(ctx: &dyn crate::posting::BoundedReads, contract: &Id) -> Result<bool> {
    Ok(is_foreign(&contract_currency(ctx, contract)?))
}

/// The foreign currency of a catalog item with a `currency` reference (a contract), `None` for
/// the hryvnia; lenient like [`foreign_code`] (an item or currency that no longer exists is the
/// hryvnia).
pub fn foreign_currency(
    ctx: &dyn crate::posting::BoundedReads,
    item: &Id,
) -> Result<Option<String>> {
    let Some(item) = ctx.catalog_item_opt(item)? else {
        return Ok(None);
    };
    foreign_code(ctx, item.data.get_id("currency")?)
}

/// Currency code and name of a money holder — a cash desk or a bank account (`UAH` and an empty
/// name when it does not exist).
pub fn holder_currency(ctx: &dyn PostingReads, holder: &Id) -> Result<(String, String)> {
    let Some(item) = ctx.catalog_item_opt(holder)? else {
        return Ok((UAH.to_string(), String::new()));
    };
    Ok((currency_of(ctx, &item)?, item.name))
}

/// The NBU rate of a currency in force on a date and the date it was set from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateOn {
    pub rate: Rate,
    /// The date of the rate record (earlier than the requested date if the rate of that day was not
    /// loaded).
    pub valid_from: Date,
}

impl RateOn {
    /// The rate of `currency` with the date of its record.
    pub fn fx_rate(&self, currency: Currency) -> Result<FxRate> {
        FxRate::new(currency, self.rate, self.valid_from)
            .map_err(|e| crate::error::Error::validation(e.to_string()))
    }
}

/// The last positive NBU rate of `currency` on or before `date`, with the date of its record
/// (`None` if no rate is set); 1 for the hryvnia.
pub fn fx_rate_on(
    ctx: &dyn crate::posting::BoundedReads,
    currency: Currency,
    date: Date,
) -> Result<Option<FxRate>> {
    if currency.is_uah() {
        return Ok(Some(FxRate::uah()));
    }
    rate_on(ctx, currency.as_str(), date)?
        .map(|r| r.fx_rate(currency))
        .transpose()
}

/// The oldest date that a record of the NBU rate in force on `date` may carry and still be the rate
/// of that date rather than a stale one. The NBU sets the rate every working day, in force from the
/// next working day, and the rate set before days off stays in force during them (постанова
/// Правління НБУ від 10.12.2019 № 148, розд. III п. 10); a record may be dated by the day the rate
/// was set or the day it takes effect. So this is the last working day before `date` or, for a day
/// off, the last working day before the next working day, by the production calendar `cal` of the
/// core. The same rule serves the warning about a stale rate
/// (`engine.rate_for_currency_operation`), the rate of a customs declaration (`mod-trade`) and the
/// euro rate of Дія Сіті (`mod-payroll`).
pub fn fresh_rate_since(cal: &crate::calendar::NormCalendar, date: Date) -> Date {
    if cal.is_working_day(date) {
        cal.previous_working_day(date)
    } else {
        cal.previous_working_day(kernel::dates::next_day(date))
    }
}

/// The NBU rate of a currency for a date under the freshness rule ([`fresh_rate_since`]): one rule
/// for operations (`engine.rate_for_currency_operation`) and for the revaluation at the balance
/// date (`fx_revaluation`); without it, a revaluation of 31.12 would take the rate of 22.12 and
/// call it the rate of 31.12. НП(С)БО 21 п. 7 а): monetary items are at the rate «на кінець дня
/// дати балансу». A rate older than the last working day before the date is not that rate; the
/// program still uses it and says so.
#[derive(Debug, Clone, PartialEq)]
pub enum BalanceRate {
    /// The record is the rate of the date (not older than [`fresh_rate_since`]).
    Fresh(RateOn),
    /// The rate of the date was not loaded: the last known one, set `from` its record.
    Stale { rate: RateOn, from: Date },
    /// No rate on or before the date.
    Missing,
}

impl BalanceRate {
    /// The rate of `currency` for `date` with its freshness by the production calendar `cal`.
    pub fn for_balance(
        ctx: &dyn PostingReads,
        cal: &crate::calendar::NormCalendar,
        currency: &str,
        date: Date,
    ) -> Result<BalanceRate> {
        Ok(BalanceRate::of(rate_on(ctx, currency, date)?, cal, date))
    }

    /// [`BalanceRate::for_balance`], reading the production calendar only when the calendar decides
    /// the result, into `cal` for the next currency. A record of the date or of the day before it
    /// is fresh whatever the calendar says ([`fresh_rate_since`] is never later than the day before
    /// the date), so the revaluation of a month that ends on a working day reads no calendar.
    pub fn for_balance_lazy(
        ctx: &dyn PostingReads,
        cal: &mut Option<crate::calendar::NormCalendar>,
        currency: &str,
        date: Date,
    ) -> Result<BalanceRate> {
        let rate = rate_on(ctx, currency, date)?;
        let day_before = kernel::dates::prev_day(date);
        match rate {
            None => Ok(BalanceRate::Missing),
            Some(r) if r.valid_from >= day_before => Ok(BalanceRate::Fresh(r)),
            Some(r) => {
                let cal = match cal {
                    Some(c) => c,
                    None => cal.insert(crate::calendar::NormCalendar::load(ctx)?),
                };
                Ok(BalanceRate::of(Some(r), cal, date))
            }
        }
    }

    /// The freshness of `rate` read for `date`.
    pub fn of(
        rate: Option<RateOn>,
        cal: &crate::calendar::NormCalendar,
        date: Date,
    ) -> BalanceRate {
        match rate {
            None => BalanceRate::Missing,
            Some(r) if BalanceRate::is_stale(r.valid_from, cal, date) => BalanceRate::Stale {
                from: r.valid_from,
                rate: r,
            },
            Some(r) => BalanceRate::Fresh(r),
        }
    }

    /// Whether a record of the rate dated `set` is older than the rate of `date`.
    pub fn is_stale(set: Date, cal: &crate::calendar::NormCalendar, date: Date) -> bool {
        set < fresh_rate_since(cal, date)
    }

    /// The rate the program uses (fresh or stale); `None` if there is none.
    pub fn rate(&self) -> Option<&RateOn> {
        match self {
            BalanceRate::Fresh(r) | BalanceRate::Stale { rate: r, .. } => Some(r),
            BalanceRate::Missing => None,
        }
    }
}

/// The last positive NBU rate of `currency` on or before `date` (`None` if no rate is set). A
/// currency withdrawn before `date` (ISO 4217 List Three: the kuna since 02.2023) is an error, not
/// the last rate it had, because an amount in it on that date is not an amount in a currency
/// ([`kernel::Currency::in_use_on`]).
pub fn rate_on(
    ctx: &dyn crate::posting::BoundedReads,
    currency: &str,
    date: Date,
) -> Result<Option<RateOn>> {
    crate::platform::ledger::info::code_in_use(currency, date)?;
    let Some(rec) = ctx.slice_last(EXCHANGE_RATES, None, date, &[currency])? else {
        return Ok(None);
    };
    let rate: Rate = match rec.value.get("rate") {
        Some(v) => serde_json::from_value(v.clone())?,
        None => return Ok(None),
    };
    if !rate.is_positive() {
        return Ok(None);
    }
    Ok(Some(RateOn {
        rate,
        valid_from: rec.period,
    }))
}

/// The header fields of any document that give its currency ([`document_currency`]).
#[derive(crate::typed::DocFields, Debug, Clone, PartialEq)]
struct DocumentCurrencyFields {
    #[field(label = "Валюта")]
    currency: Option<crate::typed::Ref<crate::accounting::catalogs::Currency>>,
    #[field(label = "Договір")]
    contract: Option<crate::typed::Ref<crate::accounting::kinds::Contract>>,
}

/// The currency of a document, that is, the currency of its amounts and totals (`Document.totals`,
/// the sum in the `doc.list` journal); one rule for printing and the journal:
///
/// * the hryvnia for a type whose amounts are always in hryvnias
///   ([`DocumentTypeMeta::hryvnia_only`]: a tax invoice under a contract in dollars is still in
///   hryvnias, п. 201.1 ПКУ, Порядок № 1307 п. 4);
/// * the `currency` header field (a foreign one);
/// * the currency of the contract in the `contract` field;
/// * the currency of the bank accounts and cash desks of the header when there is one such currency
///   (a money document without a contract: 100 USD from a currency cash desk are dollars, not
///   hryvnias); for a transfer between own accounts in one currency, that currency; for a purchase
///   or sale of currency (a hryvnia and a currency account), the hryvnia, like its total «Сума,
///   грн»;
/// * otherwise the hryvnia.
///
/// П(С)БО 21 п. 5: an operation in a foreign currency is recorded in the currency of the operation
/// and in hryvnias at the NBU rate; Закон № 996-XIV ст. 9 ч. 3.
///
/// [`DocumentTypeMeta::hryvnia_only`]: crate::meta::DocumentTypeMeta::hryvnia_only
pub fn document_currency(ctx: &dyn crate::posting::BoundedReads, doc: &Document) -> Result<String> {
    let meta = ctx.app().document_meta(&doc.doc_type);
    if meta.is_some_and(|m| m.hryvnia_only) {
        return Ok(UAH.to_string());
    }
    // A damaged stored value is an error that names the field, never the hryvnia: the journal marks
    // the document, and printing and posting reject it.
    let head = DocumentCurrencyFields::read_draft(&doc.header).strict()?;
    if let Some(code) = foreign_code(ctx, head.currency.map(|r| r.id()))? {
        return Ok(code);
    }
    if let Some(contract) = head.contract {
        return contract_currency(ctx, &contract.id());
    }
    let mut holders: Vec<Id> = Vec::new();
    for f in meta.iter().flat_map(|m| m.fields.iter()).filter(|f| {
        f.kind == FieldKind::Ref
            && [HolderKind::Bank, HolderKind::Cash]
                .iter()
                .any(|k| f.ref_type.as_deref() == Some(k.catalog()))
    }) {
        // A damaged bank account or cash desk: an error with its label, not «no card».
        if let Some(id) = doc
            .header
            .get_id(&f.name)
            .map_err(|e| crate::typed::labeled(e, &f.name, &f.label))?
        {
            holders.push(id);
        }
    }
    let mut codes: Vec<String> = Vec::new();
    for h in &holders {
        let code = foreign_currency(ctx, h)?.unwrap_or_else(|| UAH.to_string());
        if !codes.contains(&code) {
            codes.push(code);
        }
    }
    match codes.as_slice() {
        [code] => Ok(code.clone()),
        _ => Ok(UAH.to_string()),
    }
}

/// [`document_currency`] as the rule of the platform (`App::document_currency`: the journal).
fn document_currency_rule(
    ctx: &dyn crate::posting::BoundedReads,
    doc: &Document,
) -> Result<String> {
    document_currency(ctx, doc)
}

/// Registers the service: the month-end revaluation step of monetary items, the currency of a
/// document for the journal.
pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    app.closing_step(FxRevaluation);
    // The exchange differences of currency money written off, by the final
    // chronology of the holder
    app.calculator(money::MoneyDifference);
    // The exchange differences of the settled currency items: the debts of contracts and the items
    // a money document settles.
    app.calculator(debt::DebtDifference);
    app.document_currency(document_currency_rule);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foreign_currency_codes() {
        assert!(is_foreign("EUR"));
        assert!(!is_foreign(UAH));
        assert!(!is_foreign(""));
    }
}
