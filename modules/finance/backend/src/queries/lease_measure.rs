//! `finance.lease.calculate` (НП(С)БО 14 розд. II п. 1): the lessee's measurement of a finance
//! lease, that is the minimum lease payments, their present value payment by payment, and the
//! amount recognized (the lesser of the present value and the fair value). The print form
//! «Розрахунок теперішньої вартості орендних платежів» shows it.

use chrono::NaiveDate;
use engine::prelude::*;
use kernel::{Exact, Percent, Rounding};
use schemars::JsonSchema;
use serde::Serialize;

use crate::domain::annuity::present_value;
use crate::domain::interest::monthly_rate;
use crate::model::fin_kind::FinKind;
use crate::model::terms::Terms;

/// The lessee's measurement of a finance lease.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "FinanceLeaseMeasure")]
pub struct LeaseMeasure {
    /// The number of payments × the lease payment.
    pub minimum_payments: Amount,
    /// The present value of the minimum lease payments.
    pub present_value: Amount,
    pub fair_value: Option<Amount>,
    /// The amount the asset and the liability are recognized at: the lesser of the fair value
    /// and the present value (НП(С)БО 14 розд. II п. 1).
    pub recognized: Amount,
    /// The finance cost of the whole term: the minimum lease payments − the recognized amount.
    pub finance_cost: Amount,
    /// Annual rate the payments are discounted at, %.
    pub rate: Percent,
    /// The monthly rate, % (6 decimals).
    pub monthly_rate: Percent,
    pub payments: Vec<LeasePaymentPv>,
}

/// A lease payment and its present value: the payment × the discount factor `(1 + i)^−n`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "FinanceLeasePayment")]
pub struct LeasePaymentPv {
    /// The 1-based payment number.
    pub n: u32,
    pub date: NaiveDate,
    pub payment: Amount,
    /// The discount factor `(1 + i)^−n` (6 decimals).
    pub factor: DiscountFactor,
    pub present_value: Amount,
}

/// The discount factor of a lease payment `(1 + i)^−n`, rounded to 6 decimals for the calculation
/// shown (the present value is computed from the exact factor). It is a number between 0 and 1,
/// neither a percent rate nor an amount.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct DiscountFactor(Decimal);

impl DiscountFactor {
    /// The displayed factor for an exact one: 6 decimals, half away from zero (`kernel::ROUNDING`;
    /// not «до парного»: a factor `1 / (1 + r)ⁿ` is almost never exactly on a half of the 6th
    /// decimal). It is a figure of the calculation shown, not an amount: the present value is
    /// computed from the exact factor, `Rounding::Kopeck`.
    pub fn shown(exact: Exact) -> DiscountFactor {
        DiscountFactor(exact.decimal().round_dp_with_strategy(6, kernel::ROUNDING))
    }

    /// The factor as a decimal number.
    pub fn decimal(self) -> Decimal {
        self.0
    }
}

impl Serialize for DiscountFactor {
    /// The decimal number rounded to 6 digits, as the field was written (`"0.990099"`).
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        Serialize::serialize(&self.0, serializer)
    }
}

impl JsonSchema for DiscountFactor {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "FinanceDiscountFactor".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "pattern": "^\\d+(\\.\\d{1,6})?$",
        })
    }
}

/// `finance.lease.calculate` (НП(С)БО 14 розд. II п. 1).
pub fn lease_measure(t: &Terms) -> Result<LeaseMeasure> {
    if t.kind.is_some_and(|k| k != FinKind::LeaseInFinance) {
        return Err(Error::field(
            "contract",
            "Оцінка за теперішньою вартістю застосовується до фінансової оренди (лізингу) в орендаря",
        ));
    }
    // saturate: a blank lease payment counts as none; the contract check rejects it
    let payment = t.payment_amount.unwrap_or(Amount::ZERO);
    // saturate: a blank payment count gives no payments; the contract check rejects it
    let n = t.payments_count.unwrap_or(0);
    let i = monthly_rate(t.rate);
    let one = Exact::from(Amount::from_int(1));
    let mut factor = one;
    let mut payments = Vec::new();
    for (n, date) in (1u32..).zip(t.payment_dates()) {
        // saturate: the divisor 1 + i is positive
        factor = factor.checked_div(one + i).unwrap_or(Exact::ZERO);
        payments.push(LeasePaymentPv {
            n,
            date,
            payment,
            factor: DiscountFactor::shown(factor),
            present_value: payment.pro_rata(factor, Rounding::Kopeck),
        });
    }
    let minimum = t.minimum_payments();
    let pv = present_value(payment, t.rate, n);
    let recognized = t.lease_recognized();
    Ok(LeaseMeasure {
        minimum_payments: minimum,
        present_value: pv,
        fair_value: t.fair_value,
        recognized,
        finance_cost: minimum - recognized,
        rate: t.rate,
        // The JSON gives the monthly rate in percent computed with `Decimal` arithmetic (rate /
        // 1200 × 100), which keeps its own scale ("1.00" for 12 %), not the scale of `Exact`.
        monthly_rate: Percent::new(
            // not-a-norm: algorithm: an annual rate in per cent → the monthly share (÷ 12 months
            // ÷ 100)
            (t.rate.value() / Decimal::from(1200) * Decimal::from(100))
                .round_dp_with_strategy(6, kernel::ROUNDING),
        ),
        payments,
    })
}
