//! `hr.vacationSchedule.fill {doc, includeRights?}`: a command of the «Графік відпусток» form. It
//! adds one row per employee working in the year, with the unused balance on 1 January plus the
//! year's entitlement; with `includeRights` (default true) it also adds the additional kinds.

use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::{Access, Rule, Target};
use engine::usecase::{DocInput, InputCtx, Validate};

use crate::hr::documents::vacation_schedule::{FILL, VACATION_SCHEDULE, fill};

#[derive(Debug, Clone)]
pub struct VacationScheduleFillInput {
    pub doc: DocInput,
    pub include_rights: bool,
}

/// `includeRights` and its label, which the error shows for a value that is not a flag.
const INCLUDE_RIGHTS: (&str, &str) = ("includeRights", "Додати права року");

fn extra() -> Value {
    json!({"includeRights": "boolean"})
}

impl Validate for VacationScheduleFillInput {
    fn validate(data: Value, ctx: &InputCtx<'_>) -> Result<Self> {
        let doc = DocInput::validate_with(data, ctx, &extra())?;
        let (key, label) = INCLUDE_RIGHTS;
        let include_rights = doc.params.opt_flag_of(key, label)?.is_none_or(|b| b);
        Ok(VacationScheduleFillInput {
            doc,
            include_rights,
        })
    }

    fn schema() -> Value {
        let mut schema = DocInput::schema();
        if let (Some(m), Value::Object(extra)) = (schema.as_object_mut(), extra()) {
            m.extend(extra);
        }
        schema
    }
}

pub struct VacationScheduleFill;

impl Query for VacationScheduleFill {
    const NAME: &'static str = FILL;
    /// A command of the form: needs `EDIT` on the document in the body, or `CREATE` for a new one.
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str = "Графік відпусток з працівників з невикористаним залишком на 1 січня і правом року, без запису";
    const LABELS: &'static [(&'static str, &'static str)] = &[INCLUDE_RIGHTS];
    /// A form command builds the document and stores nothing, so it is a read. It is a computation
    /// because it reads every employee of the organization and their vacation balances.
    type Speed = SlowOnLargeData;
    type Input = VacationScheduleFillInput;
    type Output = Value;

    fn execute(&self, input: VacationScheduleFillInput, ctx: &ReadCtx<'_>) -> Result<Value> {
        let include = input.include_rights;
        input.doc.run_read(|mut doc| {
            if doc.doc_type != VACATION_SCHEDULE {
                return Err(Error::field(
                    "doc.type",
                    "Заповнити можна лише графік відпусток",
                ));
            }
            fill(ctx, &mut doc, include)?;
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc)
        })
    }
}
