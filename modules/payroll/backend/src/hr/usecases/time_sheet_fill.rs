//! `hr.timeSheet.fill {doc, keepManual?}`: a command of the «Табель обліку використання робочого
//! часу» form. It fills the cells of the month from the work schedules and the posted documents
//! (vacations, sick leaves, business trips, «Робота понад норму», shift rosters). Cells of days
//! marked «Змінено вручну» are kept (`keepManual`, default true). The document is returned
//! recalculated, not saved, with the field `fill`: whom the fill added by the schedule, whom it
//! removed, and why. `employees` fills only these employees, added to the timesheet by hand (Ins,
//! «Підбір»): their cells come from the schedule and the rest of the timesheet stays as it is.

use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::{Access, Rule, Target};
use engine::usecase::{DocInput, InputCtx, Validate};

use crate::hr::documents::time_sheet::TIMESHEET_DOC;
use crate::hr::documents::time_sheet::cells::{FILL, fill};
use crate::hr::documents::time_sheet::staff::fill_summary;

/// `{doc, keepManual?}`.
#[derive(Debug, Clone)]
pub struct TimesheetFillInput {
    pub doc: DocInput,
    pub keep_manual: bool,
    /// `None` fills the whole timesheet.
    pub employees: Option<Vec<Id>>,
}

/// `keepManual` and its label, which the error shows for a value that is not a flag.
const KEEP_MANUAL: (&str, &str) = ("keepManual", "Зберегти змінені вручну");

fn extra() -> Value {
    json!({"keepManual": "boolean", "employees": {"list_of": "uuid"}})
}

impl Validate for TimesheetFillInput {
    fn validate(data: Value, ctx: &InputCtx<'_>) -> Result<Self> {
        let doc = DocInput::validate_with(data, ctx, &extra())?;
        let (key, label) = KEEP_MANUAL;
        let keep_manual = doc.params.opt_flag_of(key, label)?.is_none_or(|b| b);
        // The schema has checked every id (`list_of: uuid`): a malformed one is an error of its
        // item.
        let employees = doc
            .params
            .get("employees")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .enumerate()
                    .filter_map(|(i, v)| v.as_str().map(|s| (i, s)))
                    .map(|(i, s)| {
                        Id::parse(s).map_err(|_| {
                            Error::field(
                                format!("employees[{i}]"),
                                "Працівники: некоректний ідентифікатор",
                            )
                        })
                    })
                    .collect::<Result<Vec<Id>>>()
            })
            .transpose()?;
        Ok(TimesheetFillInput {
            doc,
            keep_manual,
            employees,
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

pub struct TimeSheetFill;

impl Query for TimeSheetFill {
    const NAME: &'static str = FILL;
    /// A command of the form: needs `EDIT` on the document in the body, or `CREATE` for a new one.
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str =
        "Відмітки табеля за графіками роботи і проведеними документами, без запису";
    const DETAILS: &'static str = "Заповнити табель відмітками за графіками роботи і проведеними документами (відпустки, лікарняні, відрядження, робота понад норму).";
    const LABELS: &'static [(&'static str, &'static str)] =
        &[KEEP_MANUAL, ("employees", "Працівники")];
    /// A form command builds the document and stores nothing, so it is a read. It is a computation
    /// because it reads the schedules and the posted absences of every employee of the month.
    type Speed = SlowOnLargeData;
    type Input = TimesheetFillInput;
    type Output = Value;

    fn execute(&self, input: TimesheetFillInput, ctx: &ReadCtx<'_>) -> Result<Value> {
        let keep = input.keep_manual;
        let only = input.employees;
        input.doc.run_read(|mut doc| {
            if doc.doc_type != TIMESHEET_DOC {
                return Err(Error::field("doc.type", "Заповнити можна лише табель"));
            }
            let before = doc.clone();
            fill(ctx, &mut doc, keep, only.as_deref())?;
            let summary = fill_summary(ctx, &before, &doc)?;
            let doc = ctx.draft_recalc(doc, &[])?.0;
            let mut answer = engine::actions::document_response(ctx, &doc)?;
            if let Some(m) = answer.as_object_mut() {
                m.insert("fill".into(), json!(summary));
            }
            Ok(answer)
        })
    }
}
