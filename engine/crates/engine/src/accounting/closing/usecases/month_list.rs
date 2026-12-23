//! `closing.month.list {org, year, steps?, actions?}`: the closing state of the months of a year:
//! the status of each month and the counts of its steps and diagnostics (`summary`). The steps
//! themselves, with their entries and diagnostics, come only with `steps: true` (they make a year
//! about 130 KB); the steps of one month come from `closing.month.get`. `actions: false` leaves out
//! the commands of the screen (`availableActions` is empty): a year's state in about 6 KB for a
//! caller that only asks which months are closed (`canClose` and `canReopen` stay).

use crate::prelude::*;
use crate::usecase::OutputSchema;

use crate::accounting::closing::orchestrator::{StatusReport, screen_status, status_of};

crate::input! {
    /// `{org, year}` of the year methods.
    #[derive(Debug)]
    pub struct OrgYearInput {
        org: ["required", "uuid"],
        year: ["required", "integer"],
    }
}

crate::input! {
    #[derive(Debug)]
    pub struct ClosingStatusInput {
        org: ["required", "uuid"],
        year: ["required", "integer"],
        steps: [{"default": false}, "boolean"],
        actions: [{"default": true}, "boolean"],
    }
}

pub struct ClosingMonthList;

impl Query for ClosingMonthList {
    const NAME: &'static str = "closing.month.list";
    /// The state of the months: `VIEW` of «Закриття місяця і року» (`closing_view`).
    const ACCESS: crate::usecase::Access = crate::usecase::Access::processor(
        crate::accounting::closing::sections::MONTH_PROCESSOR,
        crate::platform::access::ProcAction::View,
    );
    const DESCRIPTION: &'static str =
        "Стан закриття місяців року (місяці до початку обліку — before_start)";
    /// An unknown organization.
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[crate::usecase::ErrorCode::NotFound];
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("steps", "З кроками"), ("actions", "З командами місяців")];
    const HINTS: &'static [(&'static str, &'static str)] = &[(
        "actions",
        "false — стисла відповідь: без команд екрана (availableActions порожній); стан місяців, canClose і canReopen лишаються",
    )];
    type Speed = crate::usecase::FastOrComputes;
    type Input = ClosingStatusInput;
    type Output = StatusReport;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn output() -> Option<OutputSchema> {
        Some(OutputSchema::table(
            "/months",
            "Місяці року",
            vec![
                FieldMeta::period("period", "Місяць"),
                FieldMeta::string("label", "Назва місяця"),
                FieldMeta::enumeration(
                    "status",
                    "Стан",
                    &[
                        ("OPEN", "Відкрито"),
                        ("CLOSED", "Закрито"),
                        ("NEEDS_RECLOSE", "Потребує перезакриття"),
                        ("BEFORE_START", "До початку обліку"),
                    ],
                )
                .outcomes(&[
                    ("OPEN", ValueOutcome::Pending),
                    ("CLOSED", ValueOutcome::Done),
                    ("NEEDS_RECLOSE", ValueOutcome::Attention),
                    ("BEFORE_START", ValueOutcome::Neutral),
                ]),
                FieldMeta::date("lockDate", "Дата заборони змін"),
                FieldMeta::document_ref("docId", "Документ закриття", "month_closing"),
                FieldMeta::string("closedAt", "Закрито о"),
                FieldMeta::boolean("failed", "Остання спроба з помилкою"),
                FieldMeta::boolean("canClose", "Можна закрити").hint(
                    "Місяць настав і стоїть наступним у черзі: перший після останнього закритого або сам останній закритий — його closing.month.close перезакриває (виконує кроки ще раз). Тому в закритого місяця (status CLOSED) true означає «можна перезакрити», а не «не закрито»; чи закрито місяць, показує status. Помилок закриття canClose не перевіряє: їх показує closing.month.preview",
                ),
                FieldMeta::boolean("canReopen", "Можна відкрити"),
            ],
        ))
    }

    fn execute<'c>(
        &self,
        input: ClosingStatusInput,
        phase: &'c crate::usecase::Phase<'c>,
    ) -> Result<crate::usecase::FastOrComputesAnswer<StatusReport>> {
        let year = super::check_year(input.year)?;
        // Reads the remembered verdicts of the closed months first; computes only when one of them
        // must be computed again.
        crate::platform::verdict::escalation::fast_or_computes(phase, |ctx| {
            // Builds the commands only when asked, because their plans may read the staleness of an
            // earlier year.
            if input.actions {
                screen_status(ctx, &input.org, year, input.steps)
            } else {
                status_of(ctx, &input.org, year, input.steps)
            }
        })
    }
}
