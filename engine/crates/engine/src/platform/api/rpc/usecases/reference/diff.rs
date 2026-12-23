//! `referenceData.diff {sets?}` — what applying the pending sets would do to the database, without
//! changing anything. For each set it gives the counts (added, changed, closed, the accountant's
//! cards left untouched) and the codes, up to 500 (`truncated` beyond that).

use crate::error::Result;
use crate::platform::reference::ApplyReport;
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct ReferenceDataDiffInput {
        sets: {"list_of": ["required", "string", {"max_length": 100}]},
    }
}

/// The most codes of a set the answer names.
const LIMIT: usize = 500;

pub struct ReferenceDataDiff;

impl Query for ReferenceDataDiff {
    const NAME: &'static str = "referenceData.diff";
    /// What the database administrator is about to apply.
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::ADMIN_BASES);
    const DESCRIPTION: &'static str = "Довідкові дані: що зміниться під час застосування";
    const DETAILS: &'static str = "Для кожного набору, новішого за базу (або лише sets): скільки кодів додасться, зміниться, закриється, скільки карток бухгалтера лишиться без змін, і перелік кодів (до 500, далі truncated). Нічого не записує.";
    const LABELS: &'static [(&'static str, &'static str)] = &[("sets", "Набори")];
    type Speed = crate::usecase::Fast;
    type Input = ReferenceDataDiffInput;
    type Output = ApplyReport;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: ReferenceDataDiffInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<ApplyReport> {
        crate::platform::reference::apply::plan(ctx, input.sets.as_deref(), LIMIT)
    }
}
