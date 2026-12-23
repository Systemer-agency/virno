//! Month 560, the last day: the fee of the second bank account of the volume layer (`bank.second`)
//! for the month's settlement and cash services, if the account has the money.

use engine::demo::Demo;
use engine::demo::vol::BANK_SECOND;
use engine::prelude::*;

use engine::typed::Body;
use kernel::CurAmount;

use super::bank_payment;
use crate::documents::bank_payment::model::{BankPaymentHeader as Bp, BankPaymentOpKind as BpKind};
use crate::documents::money_common::model::BankRequisites;

pub(super) fn second(demo: &mut Demo<'_, '_>) -> Result<()> {
    let Some(account) = demo.find_ref(BANK_SECOND) else {
        return Ok(());
    };
    let fee = Amount::from_int(super::profile(demo).second_fee);
    if demo.money_on(account)? < fee {
        return Ok(());
    }
    let label = demo.running_period()?.label_ua();
    bank_payment(
        demo,
        account,
        Body::new()
            .set(Bp::F.operation, BpKind::BankFee)
            .cur(Bp::F.amount, CurAmount::uah(fee))
            .set(
                BankRequisites::F.purpose,
                format!("Комісія за розрахунково-касове обслуговування за {label}"),
            ),
    )?;
    Ok(())
}
