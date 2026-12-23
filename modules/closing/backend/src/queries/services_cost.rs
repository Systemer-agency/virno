//! What the step `closing.services_cost` and the document «Інвентаризація незавершених послуг»
//! read: the costs on 23, the revenue on 70x and the counts of work in progress, by cost object
//! ([`CostObjectKey`]: the cost object of the side, else the item, else the pool). Every read is a
//! turnover or a balance grouped by side (the slots, the cost object, the set); the entries are
//! never read one by one.

use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;
use engine::acc;
use engine::core_catalogs::ContractData;
use engine::gl::{SideBalanceRow, SideRead};
use engine::kinds::Contract;
use engine::ports::{CostObjectKey, KeyRef, WipCount, cost_object_key, revenue_object_key};
use engine::prelude::*;
use engine::typed::{AnyItemRef, Kind};

use crate::domain::services_cost::{ContractTerms, Counted};

/// The first day the turnovers «from the start» are read from (any date before the accounting).
fn beginning() -> NaiveDate {
    match NaiveDate::from_ymd_opt(kernel::MIN_YEAR, 1, 1) {
        Some(d) => d,
        None => NaiveDate::MIN,
    }
}

/// The balance rows of 23 at `at` by side (the slots, the cost object, the set), by object; rows
/// with a zero net are left out.
pub fn balances(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    at: MomentBound,
) -> Result<BTreeMap<CostObjectKey, Vec<SideBalanceRow>>> {
    let mut out: BTreeMap<CostObjectKey, Vec<SideBalanceRow>> = BTreeMap::new();
    let q = AccountQuery::new(acc::PRODUCTION.code());
    for row in ctx.account_balance_by_side(org, &q, at)? {
        out.entry(cost_object_key(&row.side.read()))
            .or_default()
            .push(row);
    }
    Ok(out)
}

/// The net balance of the rows of an object.
pub fn net_of(rows: &[SideBalanceRow]) -> Amount {
    rows.iter().map(|r| r.net).sum()
}

/// The own side of a turnover row as the key reads it.
fn side_of(row: &CorrDetailRow) -> SideRead<'_> {
    SideRead {
        sub: &row.sub,
        carrier: row.carrier.as_ref(),
    }
}

/// The movements of 23 of an object from the start up to the end of the month being closed.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ObjectMovements {
    /// The debit turnover (the costs; a transfer within 23 is not a cost).
    pub costs: Amount,
    /// The credit turnover against 903 (the cost of the services written off).
    pub written: Amount,
    /// The first day of the last month with a movement of the object.
    pub last_month: Option<NaiveDate>,
    /// The output of the object as a product (Кт 23 Дт 25, 26): the object is a product.
    pub product_output: Amount,
}

/// The movements of 23 from the start to `to`: by object, and the output of products from 23 (Кт 23
/// Дт 25, 26). Such output means that the organization makes products, so what is on 23 without an
/// object is work in progress of the products too, not only of services.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Movements23 {
    pub by_key: BTreeMap<CostObjectKey, ObjectMovements>,
    /// The credit of 23 against 25 «Напівфабрикати» and 26 «Готова продукція» from the start.
    pub product_output: Amount,
}

/// The movements of 23 from the start to `to` ([`Movements23`]).
pub fn movements(ctx: &dyn PostingReads, org: &Id, to: NaiveDate) -> Result<Movements23> {
    let q = CorrQuery::new(acc::PRODUCTION.code(), beginning(), to)
        .by_subconto(3)
        .by_side()
        .periodicity(Periodicity::Month);
    let mut out = Movements23::default();
    for row in ctx.corr_turnovers_by_subconto(org, &q)? {
        if row.corr.starts_with(acc::PRODUCTION.code()) {
            continue;
        }
        if row.corr.starts_with(acc::SEMI_FINISHED_PRODUCTS.code())
            || row.corr.starts_with(acc::FINISHED_GOODS.code())
        {
            out.product_output += row.cr;
            out.by_key
                .entry(cost_object_key(&side_of(&row)))
                .or_default()
                .product_output += row.cr;
        }
        let m = out
            .by_key
            .entry(cost_object_key(&side_of(&row)))
            .or_default();
        m.costs += row.dr;
        if row.corr == acc::COST_OF_SERVICES.code() {
            m.written += row.cr;
        }
        if !(row.dr.is_zero() && row.cr.is_zero()) {
            m.last_month = m.last_month.max(row.period);
        }
    }
    Ok(out)
}

/// An object's revenue from services (703 «Дохід від реалізації робіт і послуг» without VAT: the
/// credit less the debit, which holds VAT and returns, except the closing to 79). The revenue of
/// products and goods (701, 702) is not the revenue of a service (НП(С)БО 16 п. 7, 11): a product
/// named on 23 is never matched with it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ObjectRevenue {
    pub month: Amount,
    pub to_date: Amount,
    /// The contracts on the side of the customer (36x) of the revenue from the start.
    pub contracts: BTreeSet<Option<String>>,
    /// The contracts of the month's revenue (a sale under two contracts long ago does not make
    /// every later month «several contracts»).
    pub month_contracts: BTreeSet<Option<String>>,
}

/// The revenue from services (703) by object from the start to the end of `period`, and the month's
/// revenue from services, which switches the pool «без об'єкта».
pub fn revenue(
    ctx: &dyn PostingReads,
    org: &Id,
    period: Period,
) -> Result<(BTreeMap<CostObjectKey, ObjectRevenue>, Amount)> {
    let q = CorrQuery::new(acc::REVENUE_SERVICES.code(), beginning(), period.last_day())
        .by_subconto(1)
        .by_corr_subconto(2)
        .by_side()
        .periodicity(Periodicity::Month);
    let mut out: BTreeMap<CostObjectKey, ObjectRevenue> = BTreeMap::new();
    let mut services = Amount::ZERO;
    for row in ctx.corr_turnovers_by_subconto(org, &q)? {
        if row.corr.starts_with(acc::FINANCIAL_RESULTS.code()) {
            continue;
        }
        let net = row.cr - row.dr;
        let r = out.entry(revenue_object_key(&side_of(&row))).or_default();
        r.to_date += net;
        let in_month = row.period == Some(period.first_day());
        if in_month {
            r.month += net;
            services += net;
        }
        if row.corr.starts_with(acc::CUSTOMERS.code()) && row.cr.is_positive() {
            r.contracts.insert(row.corr_sub[1].clone());
            if in_month {
                r.month_contracts.insert(row.corr_sub[1].clone());
            }
        }
    }
    Ok((out, services))
}

/// What the price of an object says (the share of the revenue in the price). Its source depends on
/// the kind of the object's key, and both sources are in this one place:
/// * **a cost object**: its own dated price, `cost_object_prices` at the end of the month
///   ([`engine::analytics::prices::price_at`], the only reading of the price) («закриття читає лише
///   її»; the prices of several contracts of one object are never added up, and it has no
///   «several»);
/// * **an item** (an organization without a cost object on 23): the contract of the revenue of 703
///   ([`contract_terms`]), «several contracts» when the revenue of the service from the start falls
///   under more than one (the key «Номенклатура» cannot tell their costs apart).
pub fn object_terms(
    ctx: &dyn PostingReads,
    org: &Id,
    key: &CostObjectKey,
    revenue: &ObjectRevenue,
    month_end: NaiveDate,
) -> Result<ContractTerms> {
    match key.of() {
        KeyRef::CostObject(object) => Ok(
            match engine::analytics::prices::price_at(ctx, org, AnyItemRef(*object), month_end)? {
                Some(price) => ContractTerms::Priced(price),
                None => ContractTerms::WithoutPrice,
            },
        ),
        KeyRef::Item(_) | KeyRef::Pool => {
            // Takes the contracts of the month's revenue, or without such revenue those from the
            // start (a whole price recognized earlier still gives later costs the share 1).
            let contracts = if revenue.month.is_positive() {
                &revenue.month_contracts
            } else {
                &revenue.contracts
            };
            let terms = contract_terms(ctx, contracts)?;
            Ok(
                if matches!(terms, ContractTerms::Priced(_))
                    && revenue.contracts.iter().flatten().count() > 1
                {
                    ContractTerms::Several
                } else {
                    terms
                },
            )
        }
    }
}

/// What the contracts of an object's revenue say: one contract with a price in hryvnias gives
/// [`ContractTerms::Priced`]. A contract in a foreign currency is read as one without a price: the
/// share needs its revenue in that currency, which turnovers in hryvnias do not keep.
pub fn contract_terms(
    ctx: &dyn PostingReads,
    contracts: &BTreeSet<Option<String>>,
) -> Result<ContractTerms> {
    let ids: Vec<&String> = contracts.iter().flatten().collect();
    match ids.as_slice() {
        [] => Ok(ContractTerms::WithoutPrice),
        [one] => {
            // The contract of the revenue is a subconto: a text that is not an id means a damaged
            // database, reported by its analytics, and never a contract without a price (that would
            // give another share of the cost).
            let Some(id) = engine::stored_subconto(ctx.app(), "contract", None, Some(one))? else {
                return Ok(ContractTerms::WithoutPrice);
            };
            let data = ctx
                .catalog_item_of(Contract::CODE, &id)?
                .data_draft::<ContractData>()
                .strict()?;
            let in_hryvnias = engine::fx::contract_currency_of(ctx, &id)?.is_uah();
            Ok(match data.contract_price {
                Some(price) if in_hryvnias => ContractTerms::Priced(price.amount()),
                _ => ContractTerms::WithoutPrice,
            })
        }
        _ => Ok(ContractTerms::Several),
    }
}

/// The counts of work in progress posted in `period`, by object: the contributions of the port
/// [`WipCount`] summed (an object counted by two sources keeps the sum; a write-off mark of either
/// wins).
pub fn counts(
    ctx: &dyn PostingReads,
    org: &Id,
    period: Period,
) -> Result<BTreeMap<CostObjectKey, Counted>> {
    let mut out: BTreeMap<CostObjectKey, Counted> = BTreeMap::new();
    for source in ctx.app().contributions::<dyn WipCount>() {
        for c in source
            .item()
            .counted(ctx, org, period.first_day(), period.last_day())?
        {
            let e = out.entry(c.key).or_insert(Counted {
                amount: Amount::ZERO,
                write_off: None,
            });
            e.amount += c.amount;
            e.write_off = e.write_off.or(c.write_off);
        }
    }
    Ok(out)
}
