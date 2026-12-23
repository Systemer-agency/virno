//! `payroll.salaryPayment.fill {doc}`: the «Заповнити» command of the «Виплата зарплати» form, like
//! «Відомість на виплату» → «Заповнити» in BAS: it puts in one document the net wages of the posted
//! monthly payroll that are still owed and the unpaid rest of the month's civil-law and gig acts.
//! The document is returned recalculated, not saved.

use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::{Access, Rule, Target};
use engine::usecase::{DocInput, InputCtx, Validate};

use crate::payroll::documents::salary_payment::{FILL, PAYMENT_DOC, fill};

/// `{doc}`.
#[derive(Debug, Clone)]
pub struct SalaryPaymentFillInput {
    pub doc: DocInput,
}

impl Validate for SalaryPaymentFillInput {
    fn validate(data: Value, ctx: &InputCtx<'_>) -> Result<Self> {
        Ok(SalaryPaymentFillInput {
            doc: DocInput::validate_with(data, ctx, &Value::Object(Default::default()))?,
        })
    }

    fn schema() -> Value {
        DocInput::schema()
    }
}

pub struct SalaryPaymentFill;

impl Query for SalaryPaymentFill {
    const NAME: &'static str = FILL;
    /// A command of the form: needs `EDIT` on the document in the body, or `CREATE` for a new one.
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str =
        "Рядки виплати зарплати всім до виплати за місяць, без запису";
    const RULES: &'static [&'static str] = crate::payroll::explain::PAYMENT_RULES;
    /// The month is not given, or the payment is dated before its payroll; nothing to pay for the
    /// period (`NOTHING_TO_PAY`).
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[
        engine::usecase::ErrorCode::Business,
        engine::usecase::ErrorCode::Refused("NOTHING_TO_PAY"),
    ];
    const DETAILS: &'static str = "Заповнити виплату зарплати всім до виплати за місяць: зарплата за проведеним нарахуванням і невиплачені акти за договорами ЦПХ і гіг-контрактами.";
    const LABELS: &'static [(&'static str, &'static str)] = &[];
    /// A form command builds the document and stores nothing, so it is a read; it reads what is due
    /// to everyone for the month, so it is a computation.
    type Speed = SlowOnLargeData;
    type Input = SalaryPaymentFillInput;
    type Output = Value;

    fn execute(&self, input: SalaryPaymentFillInput, ctx: &ReadCtx<'_>) -> Result<Value> {
        input.doc.fill_read(ctx, FILL, |mut doc| {
            if doc.doc_type != PAYMENT_DOC {
                return Err(Error::field(
                    "doc.type",
                    "Заповнити можна лише виплату зарплати",
                ));
            }
            fill(ctx, &mut doc)?;
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc)
        })
    }
}
