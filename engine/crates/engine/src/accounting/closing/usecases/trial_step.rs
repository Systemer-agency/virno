//! `closing.trial.step {org}`: the trial re-closing of the first closed month of an organization
//! that «потребує перезакриття» (`crate::accounting::closing::trial`): its closing is dry-run in
//! the call's transaction on the database itself and rolled back, and the rows are compared. If the
//! rows are the same, the month is current again (`KEPT`, `more: true`: the next stale month); if
//! they differ, it stays to be closed again, with the named causes (`DIFFERS`). The run gives way
//! to a writer waiting for the database (`platform::trial`): 1009 `GAVE_WAY` with nothing written,
//! so call again when the database is free.

use crate::prelude::*;

use serde::{Deserialize, Serialize};

use crate::accounting::closing::fingerprint::RecloseCause;
use crate::accounting::closing::trial::{Outcome, step};

crate::input! {
    /// `{org}` of `closing.trial.step`.
    #[derive(Debug)]
    pub struct TrialInput {
        org: ["required", "uuid"],
    }
}

/// What a trial did (`did` of `closing.trial.step`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "ClosingTrialDid")]
pub enum TrialDid {
    /// No closed month to try (none is stale, or the first stale one was already tried at its
    /// current state).
    Nothing,
    /// The month closing came out the same: the month is current again.
    Kept,
    /// The month closing differs: the month needs a re-closing (`causes`).
    Differs,
}

/// The answer of `closing.trial.step`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingTrialStep")]
pub struct TrialStep {
    pub org: Id,
    pub did: TrialDid,
    /// The month tried.
    pub period: Option<Period>,
    /// Why the month needs a re-closing (`DIFFERS`): what changed, by whom and when.
    pub causes: Vec<RecloseCause>,
    /// Only the program changed the month (the versions of its steps): the program closes it
    /// again itself (`closing.afterUpdate.step`).
    pub program: bool,
    /// Call the method again: another month may be tried (`KEPT`).
    pub more: bool,
}

crate::receipt! {
    /// What `closing.trial.step` did: the organization, `did` (the code of [`TrialDid`]), the month
    /// and whether to call again. The causes of `DIFFERS` are the ones the trial keeps in the row
    /// of the month, which the response reads again.
    pub struct TrialDone {
        pub org: Id,
        pub did: crate::usecase::Code,
        pub period: Option<Period>,
        pub more: bool,
    }
}

pub struct ClosingTrialStep;

impl Command for ClosingTrialStep {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Ledger;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "closing.trial.step";
    /// `RUN` of «Закриття місяця і року»: the trial runs the closing of a month.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::processor(
        crate::accounting::closing::sections::MONTH_PROCESSOR,
        crate::platform::access::ProcAction::Run,
    );
    /// One line of the engine summary (which has a budget, `server/tests/api_docs.rs`). Says why
    /// there is no screen (`x-apiOnly`).
    const API_ONLY: Option<&'static str> = Some(
        "Пробне перезакриття в інтерфейсі йде кроками плану закриття (closing.plan.step); метод — для агентів",
    );
    const DESCRIPTION: &'static str = "Пробне перезакриття закритого місяця";
    /// An unknown organization.
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[crate::usecase::ErrorCode::NotFound];
    const TITLE: Option<&'static str> = Some("Пробне перезакриття місяця");
    const WORKFLOW: crate::usecase::Workflow = crate::usecase::Workflow {
        next: &["closing.month.list", "closing.impact.start"],
        ..crate::usecase::Workflow::NONE
    };
    type Input = TrialInput;
    type Output = TrialDone;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<TrialStep>()
    }

    /// The step with the causes of `DIFFERS` as the row of the month keeps them.
    fn respond(
        &self,
        done: &TrialDone,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<serde_json::Value> {
        let did: TrialDid =
            serde_json::from_value(serde_json::Value::String(done.did.as_str().to_string()))?;
        let (causes, program) = match (did, done.period) {
            (TrialDid::Differs, Some(period)) => {
                match crate::accounting::closing::trial::kept_trial(
                    crate::platform::document::posting::reads::reads_of(ctx),
                    &done.org,
                    period,
                )? {
                    Some((causes, program)) => (causes.into(), program),
                    None => (Vec::new(), false),
                }
            }
            _ => (Vec::new(), false),
        };
        Ok(serde_json::to_value(TrialStep {
            org: done.org,
            did,
            period: done.period,
            causes,
            program,
            more: done.more,
        })?)
    }

    fn execute(&self, input: TrialInput, ctx: &mut WriteCtx<'_>) -> Result<TrialDone> {
        let (did, period) = match step(ctx, &input.org)? {
            Outcome::Nothing => (TrialDid::Nothing, None),
            Outcome::Kept(p) => (TrialDid::Kept, Some(p)),
            // The causes are kept in the row of the month (`trial::step`).
            Outcome::Differs { period, .. } => (TrialDid::Differs, Some(period)),
        };
        let serde_json::Value::String(code) = serde_json::to_value(did)? else {
            return Err(Error::internal("код TrialDid — не рядок"));
        };
        Ok(TrialDone {
            org: *input.org,
            did: crate::usecase::Code::new(code)?,
            period,
            more: did == TrialDid::Kept,
        })
    }
}
