//! Day 720: the currency the nonresidents paid is sold (`demo_it_diia`, `demo_fop3`). On some
//! working days of the month, a half to nine tenths of the volume layer's currency (`cash.vol.fx`),
//! less what its payables in that currency still need, is sold in whole hundreds at the bank's
//! commercial rate below the NBU rate, with the bank's commission.

use engine::demo::Demo;
use engine::demo::generators::calendar;
use engine::demo::vol::{Payable, VolSupplier};
use engine::prelude::*;
use engine::typed::{Body, Kind, Ref};
use kernel::CurAmount;

use crate::documents::currency_sale::model::{CurrencySale, CurrencySaleHeader};

use super::{commercial_rate, currency_account, floor_to, fx_add, fx_free, nbu_rate, working};

/// The least amount sold, in units of the currency.
const MIN_SALE: i64 = 500;

pub(super) fn sell(demo: &mut Demo<'_, '_>) -> Result<()> {
    let today = demo.today_of_run();
    let per_month = demo.scaled(super::profile(demo).fx_sales);
    let n = calendar::spread(per_month, today, |d| u32::from(working(d)) * 1000);
    if n == 0 {
        return Ok(());
    }
    let free = fx_free(demo)?;
    if free.is_empty() {
        return Ok(());
    }
    let payables: Vec<Payable> = demo.vol()?;
    let suppliers: Vec<VolSupplier> = demo.vol()?;
    let mut rng = demo.rng("cash.fx");
    let bank = demo.r("bank.current")?;
    for (code, amount) in free {
        let Some(account) = currency_account(demo, &code) else {
            continue;
        };
        // What the suppliers in this currency are still owed.
        let owed: Amount = payables
            .iter()
            .filter(|p| {
                suppliers
                    .iter()
                    .any(|s| s.cp == p.cp && s.currency.as_deref() == Some(code.as_str()))
            })
            .map(|p| p.amount)
            .sum();
        let sellable = (amount - owed).min_of(demo.money_on(account)?);
        let sale = floor_to(super::share(sellable, rng.range(500, 900)), 100);
        if sale < Amount::from_int(MIN_SALE) {
            continue;
        }
        let Some(nbu) = nbu_rate(demo, &code)? else {
            continue;
        };
        let rate = commercial_rate(nbu, -rng.range(3, 8))?;
        let commission =
            super::share(super::in_uah(&code, sale, rate)?, 1).max_of(Amount::from_int(50));
        let f = CurrencySaleHeader::F;
        let h = Body::new()
            .set(f.currency_account, Ref::new(account))
            .set(f.bank_account, Ref::new(bank))
            .cur(
                f.currency_amount,
                CurAmount::new(sale, super::currency_of(&code)?),
            )
            .set(f.commercial_rate, rate)
            .set(f.commission, commission)
            .set(
                f.purpose,
                format!("Продаж {sale} {code} на міжбанківському валютному ринку"),
            );
        demo.post(CurrencySale::CODE, today, h.into(), Body::new().into())?;
        fx_add(demo, &code, -sale)?;
    }
    Ok(())
}
