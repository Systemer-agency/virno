//! Day 700: the customers of the volume layer pay.
//!
//! Every receivable the trade part leaves (`vol.receivables`) is planned on the day it appears, by
//! the customer's profile: on the due date or a little earlier (prompt), 5–25 days after it (late),
//! in two or three instalments, immediately (prepayment) or never (it stays in `vol.receivables` as
//! a doubtful debt for the closing). The plan (`cash.vol.planned`) is paid on working days: to the
//! current account, a part to the second account, a small payment of a sole proprietor or a
//! non-payer at the cash desk (under the cash settlement limit of 10 000.00 a day per
//! counterparty), and a nonresident to the account in the currency of its contract.

use std::collections::BTreeMap;

use chrono::{Duration, NaiveDate};
use engine::demo::vol::{CustomerKind, PayProfile, Receivable, VolCustomer};
use engine::demo::{Demo, DemoRng};
use engine::prelude::*;
use serde::{Deserialize, Serialize};

use engine::kinds::Counterparty;
use engine::typed::{Body, Kind, Ref};
use kernel::CurAmount;

use super::{
    bank_receipt, cash_receipt, contract_currency, currency_account, desk_add, fx_add, working,
};
use crate::documents::bank_receipt::model::{
    BankReceiptHeader as Br, BankReceiptOp as BrOp, BankReceiptOpKind as BrKind,
};
use crate::documents::cash_receipt::model::{
    CashReceiptHeader as Cr, CashReceiptOp as CrOp, CashReceiptOpKind as CrKind,
    CashReceiptRequisites as CrReq,
};
use crate::documents::money_common::model::BankRequisites;

/// The customers' payment plan.
const PLANNED: &str = "cash.vol.planned";

/// The largest cash payment: under the limit of cash settlements with one counterparty a day
/// (Положення НБУ № 148 розд. II п. 6: 10 000.00 between legal entities and sole
/// proprietors; `cash.settlement_limit`).
const CASH_MAX: i64 = 9_500;

/// A planned payment of a customer.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Planned {
    cp: Id,
    contract: Id,
    amount: Amount,
    date: NaiveDate,
    /// Paid at the cash desk.
    #[serde(default)]
    cash: bool,
}

pub(super) fn receive(demo: &mut Demo<'_, '_>) -> Result<()> {
    let incoming: Vec<Receivable> = demo.vol_take()?;
    let mut planned: Vec<Planned> = demo.list_of(PLANNED)?;
    if incoming.is_empty() && planned.is_empty() {
        return Ok(());
    }
    let today = demo.today_of_run();
    let customers: Vec<VolCustomer> = demo.vol()?;
    let kind = |cp: Id| customers.iter().find(|c| c.cp == cp).map(|c| c.kind);
    let has_desk = demo.find_ref("desk.main").is_some();
    let mut rng = demo.rng("cash.customers");
    let mut never = Vec::new();
    for r in incoming {
        if r.profile == PayProfile::Never {
            never.push(r);
            continue;
        }
        let small = r.amount <= Amount::from_int(CASH_MAX);
        let cash = has_desk
            && small
            && matches!(kind(r.cp), Some(CustomerKind::Fop | CustomerKind::NonPayer))
            && rng.chance(400);
        for (date, amount) in schedule(&r, today, &mut rng) {
            planned.push(Planned {
                cp: r.cp,
                contract: r.contract,
                amount,
                date,
                cash,
            });
        }
    }
    if !never.is_empty() {
        demo.vol_set(&never)?;
    }
    let mut rest = Vec::new();
    if working(today) {
        // The cash a counterparty paid today (the settlement limit is per day).
        let mut cash_today: BTreeMap<Id, Amount> = BTreeMap::new();
        for p in planned {
            if p.date > today || !pay(demo, &p, kind(p.cp), &mut cash_today, &mut rng)? {
                rest.push(p);
            }
        }
    } else {
        rest = planned;
    }
    demo.put(PLANNED, rest)
}

/// The dates and amounts a receivable is paid with, by the profile.
fn schedule(r: &Receivable, today: NaiveDate, rng: &mut DemoRng) -> Vec<(NaiveDate, Amount)> {
    let days = |n: i64| Duration::days(n);
    let not_before_today = |d: NaiveDate| d.max(today);
    match r.profile {
        PayProfile::Prompt => {
            let early = if rng.chance(300) { rng.range(1, 3) } else { 0 };
            vec![(not_before_today(r.due - days(early)), r.amount)]
        }
        PayProfile::Late => vec![(not_before_today(r.due + days(rng.range(5, 25))), r.amount)],
        PayProfile::Instalments => {
            let shares: &[i64] = if rng.chance(500) { &[500] } else { &[400, 300] };
            let mut out = Vec::new();
            let mut left = r.amount;
            let mut date = not_before_today(r.due);
            for &s in shares {
                let part = super::share(r.amount, s);
                out.push((date, part));
                left -= part;
                date += days(rng.range(10, 15));
            }
            out.push((date, left));
            out
        }
        PayProfile::Prepay => vec![(today + days(rng.range(0, 2)), r.amount)],
        PayProfile::Never => Vec::new(),
    }
}

/// Posts the payment; returns `false` if it cannot be received today (no account in its currency).
fn pay(
    demo: &mut Demo<'_, '_>,
    p: &Planned,
    kind: Option<CustomerKind>,
    cash_today: &mut BTreeMap<Id, Amount>,
    rng: &mut DemoRng,
) -> Result<bool> {
    // The «Надходження на банківський рахунок» header of the payment of `amount`, with the payer's
    // purpose.
    let header = |demo: &Demo<'_, '_>, amount: CurAmount| -> Result<Body> {
        let purpose =
            super::super::customer_purpose(demo, demo.today_of_run(), p.contract, amount)?;
        Ok(Body::new()
            .set(Br::F.operation, BrKind::CustomerPayment)
            .set(BrOp::F.counterparty, Ref::new(p.cp))
            .set(BrOp::F.contract, Ref::new(p.contract))
            .cur(Br::F.amount, amount)
            .set(BankRequisites::F.purpose, purpose))
    };
    // saturate: demo database: the generator's own value, not an accounting fact
    let paid_cash = cash_today.get(&p.cp).copied().unwrap_or(Amount::ZERO);
    if p.cash && paid_cash + p.amount <= Amount::from_int(CASH_MAX) {
        let desk = demo.r("desk.main")?;
        let h = Body::new()
            .set(Cr::F.operation, CrKind::CustomerPayment)
            .set(CrOp::F.counterparty, Ref::new(p.cp))
            .set(CrOp::F.contract, Ref::new(p.contract))
            .cur(Cr::F.amount, CurAmount::uah(p.amount))
            .set(
                CrReq::F.received_from,
                super::name_of(demo, Counterparty::CODE, p.cp)?,
            )
            .set(
                CrReq::F.basis,
                "Оплата за товари (послуги) згідно з договором".into(),
            );
        cash_receipt(demo, desk, h)?;
        cash_today.insert(p.cp, paid_cash + p.amount);
        desk_add(demo, p.amount)?;
        return Ok(true);
    }
    if kind == Some(CustomerKind::Nonresident)
        && let Some(code) = contract_currency(demo, p.contract)?
    {
        let Some(account) = currency_account(demo, &code) else {
            return Ok(false);
        };
        let amount = CurAmount::new(p.amount, super::currency_of(&code)?);
        let h = header(demo, amount)?;
        bank_receipt(demo, account, h)?;
        fx_add(demo, &code, p.amount)?;
        return Ok(true);
    }
    let account = match demo.find_ref(engine::demo::vol::BANK_SECOND) {
        Some(second) if rng.chance(300) => second,
        _ => demo.r("bank.current")?,
    };
    let h = header(demo, CurAmount::uah(p.amount))?;
    bank_receipt(demo, account, h)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn receivable(profile: PayProfile) -> Receivable {
        Receivable {
            doc: Id::from_u128(1),
            cp: Id::from_u128(2),
            contract: Id::from_u128(3),
            amount: "1000.01".parse().unwrap(),
            due: NaiveDate::from_ymd_opt(2025, 3, 20).unwrap(),
            profile,
        }
    }

    #[test]
    fn a_plan_pays_the_whole_amount_never_before_the_day_it_is_made() {
        let today = NaiveDate::from_ymd_opt(2025, 3, 10).unwrap();
        for profile in [
            PayProfile::Prompt,
            PayProfile::Late,
            PayProfile::Instalments,
            PayProfile::Prepay,
        ] {
            for seed in 0..50 {
                let mut rng = DemoRng::new(seed);
                let r = receivable(profile);
                let plan = schedule(&r, today, &mut rng);
                let total: Amount = plan.iter().map(|(_, a)| *a).sum();
                assert_eq!(total, r.amount, "{profile:?}");
                assert!(plan.iter().all(|(d, a)| *d >= today && a.is_positive()));
                if profile == PayProfile::Late {
                    assert!(plan[0].0 >= r.due + Duration::days(5));
                }
                if profile == PayProfile::Instalments {
                    assert!((2..=3).contains(&plan.len()), "{plan:?}");
                }
            }
        }
        let mut rng = DemoRng::new(1);
        assert!(schedule(&receivable(PayProfile::Never), today, &mut rng).is_empty());
    }
}
