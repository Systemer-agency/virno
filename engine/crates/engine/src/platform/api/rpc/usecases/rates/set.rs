//! `rates.set {currency, date, rate}` — sets the exchange rate of a currency from a date.

use chrono::NaiveDate;
use kernel::Rate;
use schemars::JsonSchema;
use serde::Serialize;

use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::usecase::{Code, Command, Notices};

crate::input! {
    #[derive(Debug)]
    pub struct RatesSetInput {
        currency: ["trim", "required", "string"],
        date: ["required", "date"],
        rate: ["required", "rate"],
    }
}

/// The rate that was set.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RateSet {
    pub currency: String,
    pub date: NaiveDate,
    pub rate: Rate,
    /// The rate recorded from the same date that the new one replaced; absent for a new date
    /// (`rates.check` reports it before the call).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<Rate>,
    /// The closed periods the rate falls into (`rates.check`); the rate is set anyway.
    #[serde(skip_serializing_if = "crate::notice::Notices::is_empty")]
    pub warnings: crate::notice::Notices,
}

crate::receipt! {
    /// What `rates.set` wrote: the rate of the currency from the date, the rate it
    /// replaced and the closed periods the write found.
    pub struct RateWritten {
        pub currency: Code,
        pub date: NaiveDate,
        pub rate: Rate,
        pub before: Option<Rate>,
        pub warnings: Notices,
    }
}

pub struct RatesSet;

impl Command for RatesSet {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "rates.set";
    /// Setting a rate in the database is accounting setup (`setup`).
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::SETUP);
    // To see what a new rate changes (the rate it replaces, the closed periods), call `rates.check`
    // first; the summary stays short to fit the `api.module engine` budget (api_docs.rs).
    const DESCRIPTION: &'static str =
        "Встановлення курсу валюти; наявний курс на ту саму дату замінюється";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Input = RatesSetInput;
    type Output = RateWritten;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<RateSet>()
    }

    fn respond(
        &self,
        done: &RateWritten,
        _ctx: &dyn crate::InteractiveReads,
    ) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(RateSet {
            currency: done.currency.as_str().to_string(),
            date: done.date,
            rate: done.rate,
            before: done.before,
            warnings: done.warnings.notices().clone(),
        })?)
    }

    fn execute(&self, input: RatesSetInput, ctx: &mut WriteCtx<'_>) -> Result<RateWritten> {
        // The code of the currency is kept in the receipt: a code of the catalog is a letter code.
        let currency = Code::new(input.currency.as_str()).map_err(|_| {
            crate::error::Error::field(
                "currency",
                format!("Код валюти «{}» — не літерний код", input.currency),
            )
        })?;
        let change = ctx.rate_change(&input.currency, *input.date, Some(*input.rate))?;
        ctx.set_rate(&input.currency, *input.date, *input.rate)?;
        Ok(RateWritten {
            currency,
            date: *input.date,
            rate: *input.rate,
            before: change.before,
            warnings: change.warnings.into(),
        })
    }
}
