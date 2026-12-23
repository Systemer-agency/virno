//! A contract's balances at a given moment: a part of `finance.debt`, the interest accrued for an
//! interest period (`finance.accrual`) and the net ledger balance of a contract account. Each is a
//! [`Carried`]: the amount owed in the contract currency and the hryvnias it is carried at.

use chrono::NaiveDate;
use engine::prelude::*;
use engine::registers::RegKey;
use engine::typed::DimValue;

use crate::domain::book_value::Carried;
use crate::model::at::At;
use crate::model::contract::FinContract;
use crate::registers::{AccrualRecord, DebtPart, DebtRecord};

/// The balance of a register row of the contract: its hryvnias and its amount in the currency
/// of the contract (the register keeps the number, `currency_of` the contract).
fn carried(c: &FinContract, row: &RegRow, amount: &str, cur_amount: &str) -> Result<Carried> {
    Ok(Carried::new(
        c.cur(row.amount(cur_amount)?),
        row.amount(amount)?,
    ))
}

/// Balance of one part of `finance.debt`.
pub fn debt(
    ctx: &dyn engine::BoundedReads,
    c: &FinContract,
    part: DebtPart,
    at: At,
) -> Result<Carried> {
    let f = DebtRecord::F;
    // The contract is the first dimension: one key of the register.
    let key = RegKey::of(c.r().dim_text()).eq(f.part.name(), part.dim_text());
    let row =
        ctx.key_balance_total_excluding(DebtRecord::CODE, &c.org, at.bound, &key, &at.exclude())?;
    carried(c, &row, f.amount.name(), f.cur_amount.name())
}

/// Interest accrued for a period.
pub fn accrued(
    ctx: &dyn engine::BoundedReads,
    c: &FinContract,
    period_start: NaiveDate,
    at: At,
) -> Result<Carried> {
    let f = AccrualRecord::F;
    // The contract is the first dimension: one key of the register.
    let key = RegKey::of(c.r().dim_text()).eq(f.period_start.name(), period_start.dim_text());
    let row = ctx.key_balance_total_excluding(
        AccrualRecord::CODE,
        &c.org,
        at.bound,
        &key,
        &at.exclude(),
    )?;
    carried(c, &row, f.amount.name(), f.cur_amount.name())
}

/// The net ledger balance of a contract account; credit balances are negative. The currency amount
/// is read per currency: a contract's amounts are all in its single currency, so amounts in
/// different currencies, or in a currency other than the contract's, are an error, not a sum. A
/// hryvnia contract has only one number, the hryvnias.
pub fn gl_net(
    ctx: &dyn engine::BoundedReads,
    c: &FinContract,
    account: &str,
    bound: MomentBound,
) -> Result<Carried> {
    let chart = ctx.chart()?;
    if chart.get(account).is_none() {
        return Ok(Carried::zero(c.currency()));
    }
    let key = contract_key(c, &chart, account)?;
    let rows = ctx.account_balance_of(&c.org, &key, true, bound)?;
    let uah: Amount = rows.iter().map(|r| r.net()).sum();
    if !c.is_foreign() {
        return Ok(Carried::uah(uah));
    }
    let cur = match AccBalanceRow::cur_total(&rows)? {
        None => c.cur(Amount::ZERO),
        Some(cur) if cur.currency() == c.currency() => cur,
        Some(cur) => {
            return Err(Error::business(format!(
                "За договором {} у {} на рахунку {account} є сума в іншій валюті ({})",
                c.title(),
                c.currency(),
                cur.format_ua()
            )));
        }
    };
    Ok(Carried::new(cur, uah))
}

/// The key of a contract account: the counterparty (the first subconto of contract accounts; for a
/// deposit, the bank), narrowed by the contract to a single object of the account. An account
/// without the first subconto of the contract is an error, because it cannot be read by a key.
fn contract_key(c: &FinContract, chart: &Chart, account: &str) -> Result<SubcontoKey> {
    let subs = c.subs(chart, account);
    let Some(first) = subs.first().filter(|s| !s.is_empty()) else {
        return Err(Error::internal(format!(
            "рахунок {account} договору {} не має першої аналітики: залишок не читається за ключем",
            c.title()
        )));
    };
    let mut key = SubcontoKey::new(account, first);
    if let Some(s) = subs.get(1).filter(|s| !s.is_empty()) {
        key = key.sub2(s);
    }
    if let Some(s) = subs.get(2).filter(|s| !s.is_empty()) {
        key = key.sub3(s);
    }
    Ok(key)
}
