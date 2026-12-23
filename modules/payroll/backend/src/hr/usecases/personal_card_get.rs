//! `hr.personalCard.get {org, employee, date}`: the aggregate of the «Особова справа» screen: the
//! card, the terms on the date, the personnel history, vacations by working years, the absences of
//! the year, military registration on the date, tenure and deadlines.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;

use crate::hr::model::catalogs::employee::Employee;
use crate::hr::queries::card::{PersonalCard, personal_card};

engine::input! {
    #[derive(Debug)]
    pub struct PersonalCardInput {
        org: ["required", "uuid"],
        employee: ["required", "uuid"],
        date: ["required", "date"],
    }
}

pub struct PersonalCardGet;

impl Query for PersonalCardGet {
    const NAME: &'static str = "hr.personalCard.get";
    /// A method of the «Особова справа» processor.
    const ACCESS: Access = Access::processor("hr.personalFile", ProcAction::View);
    const DESCRIPTION: &'static str = "Особова справа працівника на дату";
    const DETAILS: &'static str = "Особова справа працівника на дату: картка, умови, кадрова історія, відпустки за робочими роками, відсутності року, військовий облік, стаж, строки.";
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("employee", "Працівник"), ("date", "Дата")];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = PersonalCardInput;
    type Output = PersonalCard;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: PersonalCardInput, ctx: &engine::ReadCtx<'_>) -> Result<PersonalCard> {
        let emp = Employee::load(ctx, &input.employee)
            .map_err(|_| Error::field("employee", "Працівника не знайдено"))?;
        if emp.org != Some(*input.org) {
            return Err(Error::field(
                "employee",
                "Працівник належить іншій організації",
            ));
        }
        personal_card(ctx, &input.org, &emp, *input.date)
    }
}
