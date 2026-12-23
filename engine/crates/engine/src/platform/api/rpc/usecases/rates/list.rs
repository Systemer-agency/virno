//! `rates.list {currency?}` — the history of rates.

use chrono::NaiveDate;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::error::Result;
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct RatesListInput {
        currency: ["trim", "string"],
    }
}

/// A rate in the history.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct RateRow {
    pub currency: String,
    /// The date the rate is valid from.
    pub date: NaiveDate,
    #[schemars(with = "Option<kernel::Rate>")]
    pub rate: Option<Value>,
}

pub struct RatesList;

impl Query for RatesList {
    const NAME: &'static str = "rates.list";
    /// The rates are read by everyone.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Історія курсів";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Speed = crate::usecase::Fast;
    type Input = RatesListInput;
    type Output = Vec<RateRow>;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: RatesListInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<Vec<RateRow>> {
        let dims: Vec<&str> = input.currency.as_deref().into_iter().collect();
        Ok(ctx
            .info_history(crate::platform::ledger::info::EXCHANGE_RATES, None, &dims)?
            .into_iter()
            .map(|r| RateRow {
                // saturate: a rate row without its currency dimension shows it empty
                currency: r.dims[0].clone().unwrap_or_default(),
                date: r.period,
                rate: r.value.get("rate").cloned(),
            })
            .collect())
    }
}
