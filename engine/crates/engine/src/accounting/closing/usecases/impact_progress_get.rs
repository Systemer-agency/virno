//! `closing.impactProgress.get {progress}`: where the dry run of `closing.impact.start` with the
//! same `progress` token is now, as the month and the step of the closing (the screen shows «Крок
//! 12 з 41: Перевірка зарплати» instead of a minute-long spinner). `progress: null` means there is
//! no such run now (it has not started or has ended). The progress is kept in server memory while
//! the call runs ([`crate::accounting::closing::progress`]), so the question needs no write
//! connection of the database, which the call holds. Only the user who started the run sees its
//! progress: another user's run reads as `null`.

use crate::prelude::*;

use serde::{Deserialize, Serialize};

use crate::accounting::closing::progress::{self, Progress};

crate::input! {
    /// `{progress}` of `closing.impactProgress.get`.
    #[derive(Debug)]
    pub struct ImpactProgressInput {
        progress: ["required", "uuid"],
    }
}

/// The answer of `closing.impactProgress.get`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingImpactProgress")]
pub struct ImpactProgress {
    /// Where the run is now; `null` if there is no such run now.
    pub progress: Option<Progress>,
}

pub struct ClosingImpactProgressGet;

impl Query for ClosingImpactProgressGet {
    const NAME: &'static str = "closing.impactProgress.get";
    /// Who may compute the impact may follow it: `VIEW` of «Вплив виправлень минулих періодів».
    const ACCESS: crate::usecase::Access = crate::usecase::Access::processor(
        "closing.impact.start",
        crate::platform::access::ProcAction::View,
    );
    const DESCRIPTION: &'static str = "Поступ звіту впливу: місяць і крок закриття";
    const SINCE: &'static str = crate::usecase::API_NEXT;
    const LABELS: &'static [(&'static str, &'static str)] = &[("progress", "Ключ поступу")];
    const HINTS: &'static [(&'static str, &'static str)] =
        &[("progress", "той самий UUID, що й у closing.impact.start")];
    type Speed = crate::usecase::Fast;
    type Input = ImpactProgressInput;
    type Output = ImpactProgress;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: ImpactProgressInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<ImpactProgress> {
        Ok(ImpactProgress {
            progress: progress::of(progress::Token(*input.progress), &ctx.actor().user_id),
        })
    }
}
