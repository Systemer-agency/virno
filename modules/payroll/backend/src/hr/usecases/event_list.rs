//! `hr.event.list {org, from, to, employee?, kinds?}`: the personnel events of a period for the
//! «Кадровий журнал» screen: every HR order with its effective date and «було → стало» changes, and
//! the absences.

use chrono::NaiveDate;
use engine::access::ProcAction;
use engine::kinds::Employee;
use engine::prelude::*;
use engine::typed::{AnyDocRef, DocFields, FieldSet, Ref};
use engine::usecase::Access;
use engine::usecase::OutputSchema;

use crate::hr::queries::events::{HrEvent, events};

engine::input! {
    #[derive(Debug)]
    pub struct EventsInput {
        org: ["required", "uuid"],
        from: ["required", "date"],
        to: ["required", "date"],
        employee: "uuid",
        kinds: {"list_of": "string"},
    }
}

/// The columns of the output table «Кадрові події» (the keys of [`HrEvent`]).
#[derive(DocFields, Debug, Clone, PartialEq)]
struct EventColumns {
    #[field(label = "Документ")]
    doc: Option<AnyDocRef>,
    #[field(label = "Вид документа (код)")]
    doc_type: Option<String>,
    #[field(label = "Номер")]
    number: Option<String>,
    #[field(label = "Дата документа")]
    date: Option<NaiveDate>,
    #[field(label = "Дата дії")]
    effective_date: Option<NaiveDate>,
    #[field(label = "Працівник")]
    employee: Option<Ref<Employee>>,
    #[field(label = "Подія (код)", hint = "Назва — у event$")]
    event: Option<String>,
    #[field(label = "Зміст", ctor = text)]
    summary: Option<String>,
}

pub struct EventList;

impl Query for EventList {
    const NAME: &'static str = "hr.event.list";
    /// A method of the «Кадровий журнал» processor.
    const ACCESS: Access = Access::processor("hr.journal", ProcAction::View);
    const DESCRIPTION: &'static str =
        "Кадрові події за період: документ, тип, дата дії, працівник, зміст змін";
    const DETAILS: &'static str =
        "Кадрові події за період: документ, тип, дата дії, працівник, зміст «було → стало».";
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("employee", "Працівник"), ("kinds", "Види документів")];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = EventsInput;
    type Output = Vec<HrEvent>;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn output() -> Option<OutputSchema> {
        Some(OutputSchema::table(
            "",
            "Кадрові події",
            EventColumns::field_metas(),
        ))
    }

    fn execute(&self, input: EventsInput, ctx: &engine::ReadCtx<'_>) -> Result<Vec<HrEvent>> {
        if *input.to < *input.from {
            return Err(Error::field("to", "Кінець періоду раніший за початок"));
        }
        let kinds: Vec<String> = input
            .kinds
            .clone()
            // saturate: a report or a read method shows a missing value as empty (0 / blank); it
            // writes nothing to the books
            .unwrap_or_default()
            .into_iter()
            .flatten()
            .collect();
        events(
            ctx,
            &input.org,
            *input.from,
            *input.to,
            input.employee.map(|e| Ref::new(*e)),
            &kinds,
        )
    }
}
