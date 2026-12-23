//! `hr.disciplinaryAction.list {org, employee, date}`: the disciplinary actions of an employee in
//! force on a date (not removed, less than a year since the action, extended by new actions;
//! ст. 151 КЗпП), for the choice in «Звільнення» and «Зняття стягнення» and for the personal file.

use chrono::NaiveDate;
use engine::prelude::*;
use engine::usecase::Access;
use schemars::JsonSchema;
use serde::Serialize;

use crate::hr::documents::disciplinary_action::ACTIVE;
use crate::hr::queries::discipline::{active, kind_label};

engine::input! {
    #[derive(Debug)]
    pub struct DisciplinaryActiveInput {
        org: ["required", "uuid"],
        employee: ["required", "uuid"],
        date: ["required", "date"],
    }
}

/// The disciplinary actions in force on a date.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "HrDisciplinaryActive")]
pub struct ActiveActions {
    pub actions: Vec<ActiveAction>,
}

/// A disciplinary action in force (ст. 151 КЗпП: a year from its date, extended by new actions).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "HrDisciplinaryAction")]
pub struct ActiveAction {
    pub doc: Id,
    pub number: String,
    pub date: NaiveDate,
    /// `REPRIMAND`, `DISMISSAL`.
    pub kind: String,
    pub kind_label: String,
    pub violation: String,
    pub from: NaiveDate,
    pub valid_to: NaiveDate,
}

pub struct DisciplinaryActionList;

impl Query for DisciplinaryActionList {
    const NAME: &'static str = ACTIVE;
    /// Active disciplinary actions are data of «Журнал дисциплінарних стягнень». The «Зняття
    /// стягнення» form calls the method too, and `hr_view` grants the report together with the
    /// document.
    const ACCESS: Access = Access::report_of("hr.discipline_journal");
    const DESCRIPTION: &'static str =
        "Чинні на дату дисциплінарні стягнення працівника (не зняті, строк дії не минув)";
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("employee", "Працівник"), ("date", "На дату")];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = DisciplinaryActiveInput;
    type Output = ActiveActions;
    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: DisciplinaryActiveInput,
        ctx: &engine::ReadCtx<'_>,
    ) -> Result<ActiveActions> {
        let actions = active(
            ctx,
            &input.org,
            engine::typed::Ref::new(*input.employee),
            *input.date,
            None,
        )?
        .into_iter()
        .map(|a| ActiveAction {
            doc: a.doc,
            number: a.number,
            date: a.date,
            kind_label: kind_label(&a.kind).to_string(),
            kind: a.kind,
            violation: a.violation,
            from: a.date,
            valid_to: a.valid_to,
        })
        .collect();
        Ok(ActiveActions { actions })
    }
}
