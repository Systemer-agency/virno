//! Data shared by the HR forms: the person who produced a form (the user who prints it), the HR
//! officer of the accounting policy (`hr.hrOfficer`), employees' positions on a date, and the mark
//! «(перевірити)» of the forms whose layout is not yet checked against the official form.

use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::{Ref, TypedRow};
use print::data;
use serde::Serialize;

use crate::hr::documents::common::PersonFields;
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::model::catalogs::work_schedule::WorkSchedule;
use crate::hr::model::policy::HrPolicy;
use crate::hr::queries::employment::Timeline;
use crate::print::common::{person, position_text, terms_on};

/// The subtitle of a form whose layout is not verified against the official form. The mark stays in
/// the form's data (and in the help) but is not printed: [`print::marks::strip_unverified`] removes
/// it from every printed form.
pub fn unverified(text: &str) -> String {
    format!("{text} (перевірити)")
}

/// The name of the user who prints the form («Виконавець» is the actor of the call). The system
/// user (CLI, samples) leaves the line empty, to be signed by hand.
pub fn actor_name(ctx: &ReadCtx<'_>) -> String {
    let actor = ctx.actor();
    if actor.user_id == engine::users::SYSTEM_USER {
        String::new()
    } else {
        actor.user_name.clone()
    }
}

/// The signature «Виконавець» (the actor), with its role.
pub fn executor(ctx: &ReadCtx<'_>, role: &str) -> Value {
    data::signature(
        role,
        "",
        &engine::kernel::SignatoryName::of_user(&actor_name(ctx)),
    )
}

/// Position name of an employee on a date (the HR orders, else the card).
pub fn position_on(ctx: &ReadCtx<'_>, org: &Id, emp: &Employee, date: NaiveDate) -> Result<String> {
    let tl = Timeline::load(ctx, org, emp)?;
    let terms = terms_on(&tl, emp, date);
    Ok(position_text(ctx, terms.position.or(emp.position))?.0)
}

/// The employee responsible for HR records (`hr.hrOfficer` of the accounting policy) as a
/// signature: the position on the date and «Власне ім'я ПРІЗВИЩЕ» (ДСТУ 4163:2020). Without the
/// option, empty lines to be filled in by hand.
pub fn hr_officer(ctx: &ReadCtx<'_>, org: &Id, date: NaiveDate, role: &str) -> Result<Value> {
    let policy = HrPolicy::for_org(ctx, org, date)?;
    let officer = policy
        .hr_officer
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        .and_then(|r| Employee::load(ctx, &r.id()).ok());
    Ok(match officer {
        Some(emp) => data::signature(
            role,
            &position_on(ctx, org, &emp, date)?,
            &engine::kernel::SignatoryName::of(&emp.name),
        ),
        None => data::signature(role, "", &engine::kernel::SignatoryName::BLANK),
    })
}

/// The head's «ЗАТВЕРДЖУЮ» of the organization: the data of `approve-block`.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Approve {
    pub position: String,
    pub name: engine::kernel::SignatoryName,
}

/// The head's «ЗАТВЕРДЖУЮ» of the organization (`approve-block`).
pub fn approve(org: &Party) -> Value {
    data_value(&Approve {
        position: print::data::head_position(org).to_string(),
        name: org.director_name.clone(),
    })
}

/// The data of a form as JSON (a structure with the keys its template reads).
pub fn data_value<T: Serialize>(data: &T) -> Value {
    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
    // checked when posted)
    serde_json::to_value(data).unwrap_or(Value::Null)
}

/// Name of a catalog item (empty for none).
pub fn item_name(ctx: &ReadCtx<'_>, id: Option<Id>) -> Result<String> {
    Ok(match id {
        Some(id) => ctx
            .catalog_item_opt(&id)?
            .map(|i| i.name)
            // saturate: print: a missing or unreadable value prints as a blank cell (the document was
            // checked when posted)
            .unwrap_or_default(),
        None => String::new(),
    })
}

/// The name of a work schedule; if there is none, the organization's «П'ятиденка 40 год».
pub fn schedule_name(ctx: &ReadCtx<'_>, org: &Id, id: Option<Ref<WorkSchedule>>) -> Result<String> {
    use crate::hr::model::catalogs::work_schedule::Schedule;
    Ok(match id {
        Some(id) => Schedule::load(ctx, &id.id())?.name,
        None => Schedule::org_default(ctx, org)?.name,
    })
}

/// Label of a value of a typed enumeration (empty for none).
pub fn label_of<E: engine::typed::FieldEnum>(value: Option<E>) -> String {
    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
    // checked when posted)
    value.map(|v| v.label().to_string()).unwrap_or_default()
}

/// Label of an enumeration value.
pub fn enum_label(values: &[(&str, &str)], code: &str) -> String {
    values
        .iter()
        .find(|v| v.0 == code)
        .map_or_else(String::new, |v| v.1.to_string())
}

/// `«01» січня 2027 р.` of an optional date (empty for none).
pub fn date_quoted_opt(d: Option<NaiveDate>) -> String {
    d.map(|d| crate::print::common::date_quoted(d).replace(' ', "\u{a0}"))
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        .unwrap_or_default()
}

pub(crate) const FREE_FORM: &str = "Довільна форма (ст. 9 Закону № 996-XIV, ДСТУ 4163:2020)";

pub(crate) fn employee_of(
    ctx: &ReadCtx<'_>,
    doc: &Document,
    on: NaiveDate,
) -> Result<(Employee, Value, String)> {
    let id = doc.header.read_req(PersonFields::F.employee)?;
    let emp = Employee::load(ctx, &id.id())?;
    let tl = Timeline::load(ctx, &doc.org, &emp)?;
    let terms = terms_on(&tl, &emp, on);
    let p = person(ctx, &emp, &terms)?;
    let division = item_name(ctx, terms.division.or(emp.division))?;
    Ok((emp, p, division))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_and_labels() {
        assert_eq!(unverified("Довільна форма"), "Довільна форма (перевірити)");
        assert_eq!(enum_label(&[("a", "Перше")], "a"), "Перше");
        assert_eq!(enum_label(&[("a", "Перше")], "b"), "");
        assert_eq!(date_quoted_opt(None), "");
    }
}
