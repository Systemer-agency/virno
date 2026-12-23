//! `hr.shiftRoster.fill {doc, employees?}`: a command of the «Графік змінності» form. It fills
//! shifts by the cycle of the header's work schedule for the employees of the division on that
//! schedule (or for the listed ones). The document is returned recalculated, not saved.

use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::DocInput;
use engine::usecase::{Access, Rule, Target};

use crate::hr::documents::shift_roster::{FILL, SHIFT_ROSTER, fill};

pub struct ShiftRosterFill;

impl Query for ShiftRosterFill {
    const NAME: &'static str = FILL;
    /// A command of the form: needs `EDIT` on the document in the body, or `CREATE` for a new one.
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str = "Зміни графіка змінності за циклом графіка роботи для працівників підрозділу з цим графіком, без запису";
    const DETAILS: &'static str = "Заповнити графік змінності змінами за циклом графіка роботи шапки для працівників підрозділу з цим графіком (або перелічених).";
    const LABELS: &'static [(&'static str, &'static str)] = &[("employees", "Працівники")];
    /// A form command builds the document and stores nothing, so it is a read. It is a computation
    /// because it reads the employees of the division with the schedule.
    type Speed = SlowOnLargeData;
    type Input = ShiftRosterFillInput;
    type Output = Value;

    fn execute(&self, input: ShiftRosterFillInput, ctx: &ReadCtx<'_>) -> Result<Value> {
        let employees = input.employees;
        input.doc.run_read(|mut doc| {
            if doc.doc_type != SHIFT_ROSTER {
                return Err(Error::field(
                    "doc.type",
                    "Заповнити за циклом можна лише графік змінності",
                ));
            }
            fill(ctx, &mut doc, &employees)?;
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc)
        })
    }
}

/// `{doc, employees?}`.
#[derive(Debug, Clone)]
pub struct ShiftRosterFillInput {
    pub doc: DocInput,
    pub employees: Vec<Id>,
}

fn fill_extra() -> Value {
    json!({"employees": {"list_of": "uuid"}})
}

impl engine::usecase::Validate for ShiftRosterFillInput {
    fn validate(data: Value, ctx: &engine::usecase::InputCtx<'_>) -> Result<Self> {
        let doc = DocInput::validate_with(data, ctx, &fill_extra())?;
        // LIVR (`list_of: uuid`) has checked every value: one that is not an id is an error of the
        // field (1001), so no employee is ever silently left out.
        let mut employees = Vec::new();
        let given = doc.params.get("employees").and_then(Value::as_array);
        for v in given.into_iter().flatten() {
            match v.as_str().map(Id::parse) {
                Some(Ok(id)) => employees.push(id),
                _ => {
                    return Err(Error::field(
                        "employees",
                        "Некоректний ідентифікатор працівника",
                    ));
                }
            }
        }
        Ok(ShiftRosterFillInput { doc, employees })
    }

    fn schema() -> Value {
        let mut schema = DocInput::schema();
        if let (Some(m), Value::Object(extra)) = (schema.as_object_mut(), fill_extra()) {
            m.extend(extra);
        }
        schema
    }
}
