//! `payroll.calculate {org, period, firstHalf?, post?}` fills and saves the payroll document of a
//! month (with `firstHalf`, the accrual for the first half of the month); with `post` it also posts
//! it. `payroll.preview` does the same filling without writing.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::{DryRun, ErrorCode};

use crate::payroll::calc::fill::{MonthPayroll, calculate};

engine::input! {
    #[derive(Debug)]
    pub struct CalculateInput {
        org: ["required", "uuid"],
        period: ["required", "period"],
        post: [{"default": false}, "boolean"],
        firstHalf: [{"default": false}, "boolean"],
    }
}

pub struct Calculate;

impl Command for Calculate {
    const NAME: &'static str = "payroll.calculate";
    /// A method of the «Розрахувати зарплату» processor; it writes.
    const ACCESS: Access = Access::processor("payroll.calculate", ProcAction::Run);
    const DESCRIPTION: &'static str = "Розрахувати й записати зарплату за місяць";
    const RULES: &'static [&'static str] = crate::payroll::explain::ACCRUAL_RULES;
    // The preview of the workflow (`payroll.preview`) does the same filling without writing.
    const DETAILS: &'static str = "Заповнює й записує «Нарахування зарплати» місяця (з firstHalf — «Нарахування за першу половину місяця»): наявний документ місяця оновлюється, рядки, введені вручну, лишаються; з post: true — ще й проводить.";
    const HINTS: &'static [(&'static str, &'static str)] = &[(
        "firstHalf",
        "true — аванс: нарахування за першу половину місяця",
    )];
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        next: &["payroll.payslip.get", "doc.movements.get"],
        preview: Some("payroll.preview"),
        ..engine::usecase::Workflow::NONE
    };
    /// The month is closed or locked; no employee worked in it (`NO_STAFF`; `NOT_HIRED` names who
    /// is not hired).
    const ERRORS: &'static [ErrorCode] = &[
        ErrorCode::PeriodLocked,
        ErrorCode::Business,
        ErrorCode::Refused("NO_STAFF"),
        ErrorCode::Refused("NOT_HIRED"),
    ];
    /// With `post: true` the payroll is posted (the highest effect of the flags).
    const EFFECT: WriteEffect = WriteEffect::Ledger;
    const DRY_RUN: DryRun = DryRun::Person;
    type Input = CalculateInput;
    type Output = DocReceipt;

    /// The monthly payroll (or the accrual of the first half) as `doc.get` returns it: the body
    /// is described by the metadata of its type.
    fn result_schema() -> Option<Value> {
        engine::platform::api::openrpc::result_component("Document")
    }

    fn respond(&self, done: &DocReceipt, ctx: &dyn InteractiveReads) -> Result<Value> {
        done.respond(ctx)
    }

    fn execute(&self, input: CalculateInput, ctx: &mut WriteCtx<'_>) -> Result<DocReceipt> {
        let month = MonthPayroll {
            org: *input.org,
            period: *input.period,
            first_half: input.first_half,
        };
        calculate(ctx, &month, input.post)
    }
}
