//! «Підзвітні особи» (service `accountable`): the register of settlements with accountable persons
//! ([`register`]) and the movement that every document moving 372 writes along with its entry
//! ([`movement`]): the issue of an advance (+), the advance report and the return of an unspent
//! advance (−), and the deduction of an unspent advance from the salary (ст. 127 КЗпП, −).
//!
//! Law: Інструкція № 291, субрах. 372 (аналітичний облік — за кожною підзвітною особою); Закон
//! № 996-XIV ст. 9 ч. 3 абз. 2 (аналітика тотожна синтетиці); Положення НБУ № 148 розд. II п. 19
//! (видача під звіт за умови звіту про попередній аванс).

pub mod register;

use kernel::{Amount, Id, Period};

use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::platform::storage::tables;
use crate::platform::storage::tiers::{Derived, DerivedKind};
use crate::registers::{DimFilter, RegMovement};
use crate::typed::{Ref, RegisterRecord};

pub use register::{AccountableRecord, REGISTER};

/// The current balances of accountable persons (`drv_core_accountable_balances`, one of the family
/// of register folds): one row per person with a debt (+) or an overspending (−) on 372. These are
/// the persons whose advances may still be open, read without the months of their history (the
/// «Підзвітні суми без звіту» indicator).
pub static BALANCES: Derived = Derived {
    tables: &[tables::ACCOUNTABLE_BALANCES],
    version: 1,
    title: "Сальдо підзвітних осіб",
    kind: DerivedKind::Fold(tables::AccountableBalanceRow::FOLD),
};

/// The accountable persons of `org` with a current balance, and that balance ([`BALANCES`]).
/// O(persons with a balance), over every row the connection sees ([`ReadCtx::folds`]).
pub fn open_balances(read: &ReadCtx<'_>, org: &Id) -> Result<Vec<(Id, Amount)>> {
    read.open_keys(&BALANCES, org)?
        .into_iter()
        .filter_map(|(person, v)| {
            // A row of this fold keeps its single resource, the amount.
            let amount = Amount::from_scaled(*v.first()?);
            let person = crate::stored_id(Some(&person), "вимір «Підзвітна особа» регістра");
            Some(person.transpose()?.map(|p| (p, amount)))
        })
        .collect()
}

/// The net movement of `person` by month, from `through` backwards, the latest month first
/// (`drv_core_reg_totals`): `f` stops the read by returning `false` ([`ReadCtx::key_months_back`]).
pub fn months_back(
    read: &ReadCtx<'_>,
    org: &Id,
    person: crate::typed::Ref<crate::kinds::Employee>,
    through: Period,
    mut f: impl FnMut(Period, Amount) -> Result<bool>,
) -> Result<()> {
    read.key_months_back(REGISTER, org, &person.to_string(), through, |p, v| {
        f(p, Amount::from_scaled(v[0]))
    })
}

/// An employee's movement in the `accountable` register. `sign` +1: the accountable person's debt
/// grows (Дт 372: money issued against a report, or an overspending refunded to them, which reduces
/// their credit); −1: it decreases (Кт 372: an advance report, a returned advance, a deduction from
/// the salary).
pub fn movement(sign: i8, employee: Id, amount: Amount) -> RegMovement {
    AccountableRecord {
        employee: Ref::new(employee),
        amount,
    }
    .movement(if sign < 0 { -1 } else { 1 })
}

/// Filter of the register for an employee.
pub fn filter(employee: Id) -> DimFilter {
    DimFilter::new().eq(AccountableRecord::F.employee.name(), employee)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movements_of_an_employee() {
        let e = Id::new();
        let m = movement(-1, e, Amount::from_int(5));
        assert_eq!((m.register.as_str(), m.sign), ("accountable", -1));
        assert_eq!(movement(1, e, Amount::from_int(5)).sign, 1);
    }
}
