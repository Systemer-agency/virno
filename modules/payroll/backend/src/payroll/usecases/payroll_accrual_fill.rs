//! `payroll.payrollAccrual.fill {doc}`: the «Заповнити» command of the «Нарахування зарплати» and
//! «Нарахування за першу половину місяця» forms, like «Начисление зарплаты» → «Заполнить» in BAS
//! (an accrual entered from its journal is filled without the «Розрахувати зарплату» processor). It
//! generates the rows of the month as `payroll.calculate` does and keeps the rows entered by hand;
//! the document is returned recalculated, not saved. On a posted document the same command
//! recalculates it in place, like «Нарахування зарплати → Заповнити / Перерахувати» in BAS: a
//! posted document is reposted when the user saves it (the previous version stays in its history),
//! so a recalculation needs no new draft and no deletion mark on the old document.

use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::{Access, Rule, Target};
use engine::usecase::{DocInput, InputCtx, Validate};

use crate::payroll::calc::ACCRUAL_DOC;
use crate::payroll::calc::fill::fill_rows;
use crate::payroll::documents::interim::ADVANCE_DOC;
use crate::payroll::documents::payroll_accrual::FILL;

/// `{doc}`.
#[derive(Debug, Clone)]
pub struct PayrollAccrualFillInput {
    pub doc: DocInput,
}

impl Validate for PayrollAccrualFillInput {
    fn validate(data: Value, ctx: &InputCtx<'_>) -> Result<Self> {
        Ok(PayrollAccrualFillInput {
            doc: DocInput::validate_with(data, ctx, &Value::Object(Default::default()))?,
        })
    }

    fn schema() -> Value {
        DocInput::schema()
    }
}

pub struct PayrollAccrualFill;

impl Query for PayrollAccrualFill {
    const NAME: &'static str = FILL;
    /// A command of the form: needs `EDIT` on the document in the body, or `CREATE` for a new one.
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str =
        "Нарахування зарплати за місяць: заповнити або перерахувати той самий документ, без запису";
    const RULES: &'static [&'static str] = crate::payroll::explain::ACCRUAL_RULES;
    /// No employee worked in the month (`NO_STAFF`; `NOT_HIRED`: who is not hired).
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[
        engine::usecase::ErrorCode::Business,
        engine::usecase::ErrorCode::Refused("NO_STAFF"),
        engine::usecase::ErrorCode::Refused("NOT_HIRED"),
    ];
    const DETAILS: &'static str = "Заповнює табличну частину «Нарахування зарплати» (або «Нарахування за першу половину місяця») за місяць документа так само, як payroll.calculate: оклади й тарифи за кадровими наказами і табелем, індексація, відпускні й лікарняні місяця; рядки, введені вручну, лишаються. Документ повертається перерахованим, не записаним: проведений документ перепроводиться, коли його записують (doc.save).";
    const LABELS: &'static [(&'static str, &'static str)] = &[];
    /// A form command builds the document and stores nothing, so it is a read; it reads the HR
    /// orders, time sheets and absences of every employee of the month, so it is a computation.
    type Speed = SlowOnLargeData;
    type Input = PayrollAccrualFillInput;
    type Output = Value;

    fn execute(&self, input: PayrollAccrualFillInput, ctx: &ReadCtx<'_>) -> Result<Value> {
        input.doc.fill_read(ctx, FILL, |mut doc| {
            let first_half = match doc.doc_type.as_str() {
                ACCRUAL_DOC => false,
                ADVANCE_DOC => true,
                _ => {
                    return Err(Error::field(
                        "doc.type",
                        "Заповнити можна лише нарахування зарплати",
                    ));
                }
            };
            fill_rows(ctx, &mut doc, first_half)?;
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc)
        })
    }
}
