//! Register `finance.accrual` «Нараховані відсотки за процентними періодами», a balance register:
//! the interest accrued per interest period (`periodStart`). The interest of a period is rounded
//! once, so a payment inside a period and the month-end accrual post only the difference between
//! the rounded running total and what the period already has ([`crate::queries::accrual`]).

use chrono::NaiveDate;
use engine::kinds::Contract;
use engine::prelude::*;
use engine::typed::{Ref, RegisterRecord};
use kernel::{CurAmount, Valued};

use crate::model::contract::FinContract;

/// A record of `finance.accrual`: the interest of an interest period of a contract, in hryvnias and
/// in the contract currency.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "finance.accrual",
    label = "Нараховані відсотки за процентними періодами",
    balance
)]
pub struct AccrualRecord {
    #[dim(label = "Договір")]
    pub contract: Ref<Contract>,
    #[dim(label = "Початок процентного періоду")]
    pub period_start: NaiveDate,
    #[resource(label = "Сума, грн")]
    pub amount: Amount,
    #[resource(label = "Сума у валюті договору", currency_of = Self::F.contract)]
    pub cur_amount: CurAmount,
}

/// Code of the register of the interest accrued by periods.
pub const ACCRUAL: &str = AccrualRecord::CODE;

pub fn def() -> RegisterDef {
    AccrualRecord::register_def()
}

/// A movement of `finance.accrual`: the interest `value` of the period from `period_start` of
/// the contract.
pub fn accrual_movement(
    c: &FinContract,
    period_start: NaiveDate,
    sign: i8,
    value: Valued,
) -> RegMovement {
    AccrualRecord {
        contract: c.r(),
        period_start,
        amount: value.uah(),
        cur_amount: value.cur(),
    }
    .movement(sign)
}
