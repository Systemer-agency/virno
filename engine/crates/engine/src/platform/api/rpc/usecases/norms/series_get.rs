//! `norms.series.get {code, from, to, withProposed?}` — the monthly series of a parameter (Держстат
//! consumer price indices used to index wages).

use crate::error::{Error, Result};
use crate::platform::ledger::norms::SeriesPoint;
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct NormsSeriesInput {
        code: ["trim", "required", "string"],
        from: ["required", "period"],
        to: ["required", "period"],
        withProposed: [{"default": false}, "boolean"],
    }
}

pub struct NormsSeriesGet;

impl Query for NormsSeriesGet {
    const NAME: &'static str = "norms.series.get";
    /// Anyone who has logged in can read the norms.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Помісячний ряд норми (ІСЦ)";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("code", "Код норми"),
        ("from", "Перший місяць"),
        ("to", "Останній місяць"),
        ("withProposed", "З проєктними значеннями"),
    ];
    type Speed = crate::usecase::Fast;
    type Input = NormsSeriesInput;
    type Output = Vec<SeriesPoint>;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: NormsSeriesInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<Vec<SeriesPoint>> {
        if input.to < input.from {
            return Err(Error::field("to", "Кінець періоду раніший за початок"));
        }
        ctx.norm_series(&input.code, *input.from, *input.to, input.with_proposed)
    }
}
