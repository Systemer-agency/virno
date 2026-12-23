//! `payroll.preview {org, period, firstHalf?}`: a month's payroll document filled as
//! `payroll.calculate` would save it, without writing anything.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::{ErrorCode, Trial};

use crate::payroll::calc::fill::{MonthPayroll, preview};

engine::input! {
    #[derive(Debug)]
    pub struct PreviewInput {
        org: ["required", "uuid"],
        period: ["required", "period"],
        firstHalf: [{"default": false}, "boolean"],
    }
}

pub struct Preview;

impl Trial for Preview {
    /// One month's payroll that the user is waiting for (`x-holdsWriter`).
    const CLASS: engine::usecase::TrialClass = engine::usecase::TrialClass::Interactive;
    const NAME: &'static str = "payroll.preview";
    /// The screen «Розрахувати зарплату» without a record.
    const ACCESS: Access = Access::processor("payroll.calculate", ProcAction::View);
    const DESCRIPTION: &'static str = "Попередній розрахунок зарплати за місяць без запису";
    const RULES: &'static [&'static str] = crate::payroll::explain::ACCRUAL_RULES;
    const DETAILS: &'static str = "Заповнює документ «Нарахування зарплати» місяця (з firstHalf — «Нарахування за першу половину місяця») так само, як payroll.calculate, але нічого не записує: результат — незаписана форма, яку можна змінити й записати doc.save.";
    const HINTS: &'static [(&'static str, &'static str)] = &[(
        "firstHalf",
        "true — аванс: нарахування за першу половину місяця",
    )];
    const SINCE: &'static str = engine::usecase::API_NEXT;
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        next: &["payroll.calculate", "doc.save"],
        ..engine::usecase::Workflow::NONE
    };
    /// No employee worked in the month (`NO_STAFF`; `NOT_HIRED`: who is not hired).
    const ERRORS: &'static [ErrorCode] = &[
        ErrorCode::Business,
        ErrorCode::Refused("NO_STAFF"),
        ErrorCode::Refused("NOT_HIRED"),
    ];
    type Input = PreviewInput;
    type Output = Value;

    /// The unsaved payroll document as `doc.new` returns a draft.
    fn result_schema() -> Option<Value> {
        engine::platform::api::openrpc::result_component("Document")
    }

    fn execute(&self, input: PreviewInput, ctx: &mut WriteCtx<'_>) -> Result<Value> {
        // A dry run: whatever the filling writes is rolled back, and the result is the unsaved
        // document.
        preview(
            ctx,
            &MonthPayroll {
                org: *input.org,
                period: *input.period,
                first_half: input.first_half,
            },
        )
    }
}
