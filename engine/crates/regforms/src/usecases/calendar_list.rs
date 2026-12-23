//! `regforms.calendar.list {org, from?, to?}`: an organization's reporting calendar
//! ([`crate::calendar`]) with the reports to file and the taxes to pay, their last days, states and
//! sums. Without `from` and `to` it covers the calendar's horizon (the current and next month of
//! the business date), plus the reports of earlier months that are still not filed
//! (`calendar::OverdueReports`) and the unpaid taxes. Only the forms the caller may view are
//! included.

use engine::access::ProcAction;
use engine::kinds::Organization;
use engine::typed::Kind;
use engine::usecase::{Access, ErrorCode, Query};
use engine::{Error, ReadCtx, Result};

use crate::calendar::{self, CalendarLine};

engine::input! {
    pub struct CalendarListInput {
        org: ["required", "uuid"],
        from: "date",
        to: "date",
    }
}

/// `regforms.calendar.list`.
pub struct RegformsCalendarList;

impl Query for RegformsCalendarList {
    const NAME: &'static str = "regforms.calendar.list";
    /// The «Календар звітності» screen; each line also requires `VIEW` of its form.
    const ACCESS: Access = Access::processor(calendar::SCREEN, ProcAction::View);
    const DESCRIPTION: &'static str =
        "Календар звітності: строки подання звітів і сплати податків, стан і суми";
    /// No such organization; `from` after `to`.
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        next: &["regforms.filing.set", "regforms.preview"],
        ..engine::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = CalendarListInput;
    type Output = Vec<CalendarLine>;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: CalendarListInput, ctx: &ReadCtx<'_>) -> Result<Vec<CalendarLine>> {
        ctx.catalog_item_of(Organization::CODE, &input.org)?;
        let (from, to) = calendar::horizon(ctx.today());
        // Without bounds, the list covers the current and next month of the business date.
        let from = match input.from {
            Some(d) => d.into_inner(),
            None => from,
        };
        let to = match input.to {
            Some(d) => d.into_inner(),
            None => to,
        };
        if from > to {
            return Err(Error::field(
                "to",
                "Кінець періоду календаря раніший за його початок",
            ));
        }
        let mut lines = calendar::lines(ctx, &input.org, from, to)?;
        lines.retain(|l| crate::access::can(ctx, &l.form, crate::access::VIEW));
        Ok(lines)
    }
}
