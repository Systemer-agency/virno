//! Day 710: the suppliers of the volume layer are paid.
//!
//! A payable the trade part leaves (`vol.payables`) is paid on a working day from its due date on,
//! some a few days early. In hryvnias it is paid from the current or the second account, whichever
//! has the money above its reserve ([`super::free_money`]); a payment that does not fit waits for
//! the next day. A nonresident is paid in the currency of its contract from the account in that
//! currency, with the currency the volume layer received (`cash.vol.fx`) or bought for it the same
//! day at the bank's commercial rate.

use engine::demo::vol::{BANK_SECOND, Payable, VolSupplier};
use engine::demo::{Demo, DemoRng};
use engine::prelude::*;
use engine::typed::{Body, Ref};
use kernel::{CurAmount, Currency};

use crate::documents::bank_payment::model::{
    BankPaymentHeader as Bp, BankPaymentOp as BpOp, BankPaymentOpKind as BpKind,
};
use crate::documents::currency_purchase::model::{CurrencyPurchase, CurrencyPurchaseHeader};

use super::{
    bank_payment, ceil_to, commercial_rate, currency_account, free_money, fx_add, fx_free,
    nbu_rate, spend, working,
};

pub(super) fn pay(demo: &mut Demo<'_, '_>) -> Result<()> {
    let today = demo.today_of_run();
    if !working(today) {
        return Ok(());
    }
    let payables: Vec<Payable> = demo.vol_take()?;
    if payables.is_empty() {
        return Ok(());
    }
    let suppliers: Vec<VolSupplier> = demo.vol()?;
    let mut rng = demo.rng("cash.suppliers");
    let mut rest = Vec::new();
    for p in payables {
        let early = p.due > today && p.due <= today + chrono::Duration::days(5) && rng.chance(50);
        if p.due > today && !early {
            rest.push(p);
            continue;
        }
        let currency = suppliers
            .iter()
            .find(|s| s.cp == p.cp)
            .and_then(|s| s.currency.clone())
            .filter(|c| c != kernel::Currency::UAH.as_str());
        let paid = match currency {
            None => pay_uah(demo, &p, &mut rng)?,
            Some(code) => pay_fx(demo, &p, &code, &mut rng)?,
        };
        if !paid {
            rest.push(p);
        }
    }
    demo.vol_set(&rest)
}

/// The header of the payment of `p` in `currency`.
fn header(p: &Payable, currency: Currency) -> Body {
    Body::new()
        .set(Bp::F.operation, BpKind::SupplierPayment)
        .set(BpOp::F.counterparty, Ref::new(p.cp))
        .set(BpOp::F.contract, Ref::new(p.contract))
        .cur(Bp::F.amount, CurAmount::new(p.amount, currency))
}

/// In hryvnias: from the second account (three payments in ten, when it exists) or the current
/// one, from the other when the first has not the money.
fn pay_uah(demo: &mut Demo<'_, '_>, p: &Payable, rng: &mut DemoRng) -> Result<bool> {
    let current = demo.r("bank.current")?;
    let mut accounts = vec![current];
    if let Some(second) = demo.find_ref(BANK_SECOND) {
        if rng.chance(300) {
            accounts.insert(0, second);
        } else {
            accounts.push(second);
        }
    }
    for account in accounts {
        if free_money(demo, account)? >= p.amount {
            bank_payment(demo, account, header(p, Currency::UAH))?;
            spend(demo, account, p.amount)?;
            return Ok(true);
        }
    }
    Ok(false)
}

/// In a currency: the currency of the volume layer, the missing part bought first (whole
/// hundreds) when the current account has the hryvnias.
fn pay_fx(demo: &mut Demo<'_, '_>, p: &Payable, code: &str, rng: &mut DemoRng) -> Result<bool> {
    let Some(account) = currency_account(demo, code) else {
        return Ok(false);
    };
    let currency = super::currency_of(code)?;
    // saturate: demo database: the generator's own value, not an accounting fact
    let free = fx_free(demo)?.get(code).copied().unwrap_or(Amount::ZERO);
    if free < p.amount {
        let buy = ceil_to(p.amount - free, 100);
        let Some(nbu) = nbu_rate(demo, code)? else {
            return Ok(false);
        };
        let rate = commercial_rate(nbu, rng.range(3, 8))?;
        let uah = super::in_uah(code, buy, rate)?;
        let commission = super::share(uah, 2).max_of(Amount::from_int(50));
        let current = demo.r("bank.current")?;
        if free_money(demo, current)? < uah + commission {
            return Ok(false);
        }
        let f = CurrencyPurchaseHeader::F;
        let h = Body::new()
            .set(f.currency_account, Ref::new(account))
            .cur(f.currency_amount, CurAmount::new(buy, currency))
            .set(f.commercial_rate, rate)
            .set(f.commission, commission)
            .set(
                f.purpose,
                format!("Купівля {buy} {code} для оплати за імпортним контрактом"),
            );
        let today = demo.today_of_run();
        crate::setup::demo::bank_doc::<CurrencyPurchase>(demo, today, f.bank_account, current, h)?;
        fx_add(demo, code, buy)?;
        spend(demo, current, uah + commission)?;
    }
    bank_payment(demo, account, header(p, currency))?;
    fx_add(demo, code, -p.amount)?;
    Ok(true)
}
