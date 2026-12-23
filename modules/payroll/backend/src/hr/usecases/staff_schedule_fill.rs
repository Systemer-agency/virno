//! `hr.staffSchedule.fill {doc, source}`: a command of the «Штатний розпис» form. It takes
//! positions from the current placement of the employees (`employees`: Σ rates, the highest salary)
//! or copies the staffing table in force (`previous`). The document is returned recalculated, not
//! saved.

use engine::access::DocAction;
use engine::prelude::*;
use engine::typed::TypedRow;
use engine::usecase::{Access, Rule, Target};

use engine::usecase::{DocInput, InputCtx, Validate, one_of};

use crate::hr::documents::staff_schedule::{FILL, FillParams, FillSource, STAFF_SCHEDULE, fill};

/// `{doc, source}`.
#[derive(Debug, Clone)]
pub struct StaffScheduleFillInput {
    pub doc: DocInput,
    pub source: FillSource,
}

/// The LIVR rules of `source`: one of the [`FillSource`] codes.
fn extra() -> Value {
    let mut rules = serde_json::Map::new();
    rules.insert(
        FillParams::F.source.name().to_string(),
        json!(["required", one_of::<FillSource>()]),
    );
    Value::Object(rules)
}

impl Validate for StaffScheduleFillInput {
    fn validate(data: Value, ctx: &InputCtx<'_>) -> Result<Self> {
        let doc = DocInput::validate_with(data, ctx, &extra())?;
        let source = doc
            .params
            .read(FillParams::F.source)?
            // saturate: a blank value means it was not entered (none / 0 / empty), as the form
            // shows it
            .unwrap_or(FillSource::Employees);
        Ok(StaffScheduleFillInput { doc, source })
    }

    fn schema() -> Value {
        let mut schema = DocInput::schema();
        if let (Some(m), Value::Object(extra)) = (schema.as_object_mut(), extra()) {
            m.extend(extra);
        }
        schema
    }
}

pub struct StaffScheduleFill;

impl Query for StaffScheduleFill {
    const NAME: &'static str = FILL;
    /// A command of the form: needs `EDIT` on the document in the body, or `CREATE` for a new one.
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str = "Штатний розпис з поточної розстановки (EMPLOYEES) або копії чинного розпису (PREVIOUS), без запису";
    const LABELS: &'static [(&'static str, &'static str)] = &[("source", "Джерело")];
    /// A form command builds the document and stores nothing, so it is a read. It is a computation
    /// because it reads the occupancy of every position of the organization.
    type Speed = SlowOnLargeData;
    type Input = StaffScheduleFillInput;
    type Output = Value;

    fn execute(&self, input: StaffScheduleFillInput, ctx: &ReadCtx<'_>) -> Result<Value> {
        let source = input.source;
        input.doc.run_read(|mut doc| {
            if doc.doc_type != STAFF_SCHEDULE {
                return Err(Error::field(
                    "doc.type",
                    "Заповнити можна лише штатний розпис",
                ));
            }
            fill(ctx, &mut doc, source)?;
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc)
        })
    }
}
