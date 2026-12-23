//! Report `hr.personal_card` «Особова картка працівника (П-2)»: the data of the personal card,
//! printed by the form `hr.personal_card` until the print target «catalog item» exists.

pub mod print {
    pub mod personal_card;
}

use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::{FieldSet, Ref, ReportParams, ReportRowValues};

use crate::domain::text::fmt_date;
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::model::choice::{EMPLOYED_ON, by_field};
use crate::hr::reports::common::{OrgParams, read_params};

/// The parameters of «Особова картка працівника (П-2)» and of its print form.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct PersonalCardParams {
    #[field(flatten)]
    pub org: OrgParams,
    #[field(label = "Працівник", choice(by_field(&EMPLOYED_ON, Self::F.date).soft()))]
    pub employee: Ref<engine::kinds::Employee>,
    #[field(label = "На дату")]
    pub date: NaiveDate,
}

/// A line of the personal card: an item of a section with its value.
#[derive(engine::typed::ReportRow, Debug, Clone, PartialEq)]
pub struct PersonalCardRow {
    #[column(label = "Розділ")]
    pub section: String,
    #[column(label = "Відомості")]
    pub field: String,
    #[column(label = "Значення")]
    pub value: String,
}

/// `hr.personal_card` «Особова картка працівника (П-2)»: the data of the form on a date. The print
/// form `hr.personal_card` prints this report until there is a print target «catalog item».
pub struct PersonalCard;

impl Report for PersonalCard {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("hr.personal_card", "Особова картка працівника (П-2)")
            .params(PersonalCardParams::field_metas())
            .sortable(false)
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: PersonalCardParams = read_params(params)?;
        let (org, date) = (p.org.id(), p.date);
        let emp = Employee::load(ctx, &p.employee.id())?;
        let card = serde_json::to_value(crate::hr::queries::card::personal_card(
            ctx, &org, &emp, date,
        )?)?;
        let mut result = ReportResult::new(
            "Особова картка працівника",
            format!("{}, на {}", emp.name, fmt_date(date)),
            PersonalCardRow::columns(),
        );
        for (section, field, value) in crate::hr::queries::card::lines(&card) {
            let row = PersonalCardRow {
                section,
                field,
                value,
            };
            result.rows.push(ReportRow::of(0, &row));
        }
        Ok(result)
    }
}

/// Registers the report and its print forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.report(PersonalCard)
        .place("hr", 66)
        .print(print::personal_card::PersonalCardForm);
}
