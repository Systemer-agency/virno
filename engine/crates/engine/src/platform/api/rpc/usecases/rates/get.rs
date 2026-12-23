//! `rates.get {currency, date}` — the rate in force on a date and the date it was set from.

use chrono::NaiveDate;
use kernel::Rate;
use schemars::JsonSchema;
use serde::Serialize;

use crate::error::Result;
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct RatesGetInput {
        currency: ["trim", "required", "string"],
        date: ["required", "date"],
    }
}

/// The exchange rate of a currency on a date.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RateOnDate {
    pub currency: String,
    pub date: NaiveDate,
    /// Hryvnias for one unit of the currency.
    pub rate: Rate,
    /// The date the rate was set for (the last one up to `date`).
    pub valid_from: Option<NaiveDate>,
}

pub struct RatesGet;

impl Query for RatesGet {
    const NAME: &'static str = "rates.get";
    /// The rates are read by everyone.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Курс валюти на дату";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Speed = crate::usecase::Fast;
    type Input = RatesGetInput;
    type Output = RateOnDate;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: RatesGetInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<RateOnDate> {
        let rate = ctx.rate(&input.currency, *input.date)?;
        let from = ctx
            .slice_last(
                crate::platform::ledger::info::EXCHANGE_RATES,
                None,
                *input.date,
                &[&input.currency],
            )?
            .map(|r| r.period);
        Ok(RateOnDate {
            currency: input.currency,
            date: *input.date,
            rate,
            valid_from: from,
        })
    }
}
