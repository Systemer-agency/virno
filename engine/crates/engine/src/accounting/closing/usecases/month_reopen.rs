//! `closing.month.reopen {org, period, reason?}`: reopens a month, unposting the closing of this
//! month and of every later one. A month of a year whose annual financial statements are filed is
//! reopened only with a reason, which the journal records
//! ([`crate::accounting::closing::filed_year`]). A reason given for any other month is recorded
//! too: the chain that closes the months again after an upgrade says why it reopened them
//! ([`crate::accounting::closing::after_update`]).

use crate::prelude::*;
use crate::usecase::Consent;

use crate::accounting::closing::filed_year::filed_year_reason;
use crate::accounting::closing::orchestrator::{
    ReopenReport, recorded_closed_months, reopen_month,
};

crate::input! {
    /// `{org, period, reason?}` of `closing.month.reopen`.
    #[derive(Debug)]
    pub struct ReopenInput {
        org: ["required", "uuid"],
        period: ["required", "period"],
        reason: ["trim", "string", {"max_length": 1000}],
    }
}

pub struct ClosingMonthReopen;

impl Command for ClosingMonthReopen {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Ledger;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "closing.month.reopen";
    /// `RUN` of «Закриття місяця і року»: only the brick `period_closing` grants it
    /// (`restricted_run`).
    const ACCESS: crate::usecase::Access = crate::usecase::Access::processor(
        crate::accounting::closing::sections::MONTH_PROCESSOR,
        crate::platform::access::ProcAction::Run,
    );
    /// Why there is no screen for it (`x-apiOnly`).
    const API_ONLY: Option<&'static str> = Some(
        "Інтерфейс відкриває місяць планом закриття сервера (closing.plan.get, closing.plan.step); метод — для агентів та інтеграцій",
    );
    const DESCRIPTION: &'static str =
        "Відкриття місяця: скасовує закриття цього і всіх пізніших місяців";
    /// An unknown organization; a later month is closed by the year or locked.
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::Business,
    ];
    const TITLE: Option<&'static str> = Some("Скасування закриття місяця[ {period:month}]");
    const WORKFLOW: crate::usecase::Workflow = crate::usecase::Workflow {
        next: &["closing.impact.start"],
        inverse: Some("closing.month.close"),
        ..crate::usecase::Workflow::NONE
    };
    const CONSENT: Consent = Consent::Ask(
        "Відкрити закритий місяць: закриття цього і всіх пізніших місяців буде скасовано",
    );
    const LABELS: &'static [(&'static str, &'static str)] = &[(
        "reason",
        "Причина відкриття місяця року з поданою фінзвітністю",
    )];
    type Input = ReopenInput;
    type Output = ReopenReport;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: ReopenInput, ctx: &mut WriteCtx<'_>) -> Result<ReopenReport> {
        let period = *input.period;
        // Collects the months reopened: this one and every later closed month.
        let closed = recorded_closed_months(&ctx.read(), &input.org)?;
        let filed = match closed.iter().filter(|p| **p >= period).max() {
            Some(last) if closed.contains(&period) => filed_year_reason(
                &ctx.read(),
                &input.org,
                period.first_day(),
                last.last_day(),
                input.reason.as_deref(),
            )?,
            _ => None,
        };
        let report = reopen_month(ctx, &input.org, period)?;
        for p in &report.reopened {
            let extra = match filed.as_ref().filter(|f| f.year == p.year()) {
                Some(f) => Some(super::FiledReopen {
                    reason: &f.reason,
                    filed_year: Some(f.year),
                }),
                None => input
                    .reason
                    .as_deref()
                    .filter(|r| !r.is_empty())
                    .map(|reason| super::FiledReopen {
                        reason,
                        filed_year: None,
                    }),
            };
            super::period_entry_with(ctx, "REOPEN_MONTH", &input.org, *p, None, &[], extra)?;
        }
        Ok(report)
    }
}
