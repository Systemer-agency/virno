//! `rates.check {currency, date, rate?}` — what setting a rate from a date would change, without
//! setting it: the rate already recorded from that date that it replaces and the closed periods it
//! falls into. The screen «Курси валют» uses it to ask the accountant before calling `rates.set`.

use chrono::NaiveDate;
use kernel::Rate;
use schemars::JsonSchema;
use serde::Serialize;

use crate::error::Result;
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct RatesCheckInput {
        currency: ["trim", "required", "string"],
        date: ["required", "date"],
        rate: "rate",
    }
}

/// What a new rate of a currency from a date changes.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RateCheck {
    pub currency: String,
    pub date: NaiveDate,
    /// The rate recorded from this date that a new one replaces; `null` if no rate is recorded from
    /// this date.
    pub before: Option<Rate>,
    /// The organizations' closed periods that the date falls into: the closed months from that date
    /// would need re-closing. Empty when the given `rate` equals `before`.
    pub warnings: crate::notice::Notices,
}

pub struct RatesCheck;

impl Query for RatesCheck {
    const NAME: &'static str = "rates.check";
    /// The rates are read by everyone.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str =
        "Що змінить новий курс з дати: курс, який він замінить, і закриті періоди";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Speed = crate::usecase::Fast;
    type Input = RatesCheckInput;
    type Output = RateCheck;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: RatesCheckInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<RateCheck> {
        let change = ctx.rate_change(&input.currency, *input.date, input.rate.map(|r| *r))?;
        Ok(RateCheck {
            currency: input.currency,
            date: *input.date,
            before: change.before,
            warnings: change.warnings,
        })
    }
}
