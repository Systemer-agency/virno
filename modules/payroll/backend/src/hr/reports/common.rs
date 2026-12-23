//! Helpers shared by the reports of the HR records: the parameters (the organization, a required
//! date, a period), how an item and a number are shown, the number and date of an order document,
//! and the last record of the employment terms.

use chrono::NaiveDate;
use engine::info::InfoRecord;
use engine::kinds::Organization;
use engine::prelude::*;
use engine::report::params_object;
use engine::typed::{FieldId, FieldValue, Ref, ReportParams, TypedRow};

use crate::domain::text::fmt_date;
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::registers::payroll_hr::HR_REGISTER;

/// The organization of a report: the first parameter of every report of the area.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct OrgParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
}

impl OrgParams {
    /// The organization.
    pub fn id(&self) -> Id {
        self.org.id()
    }
}

/// The period «З»–«По» of a report of the area, both required.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct RangeParams {
    #[field(flatten)]
    pub org: OrgParams,
    #[field(label = "З")]
    pub from: NaiveDate,
    #[field(label = "По")]
    pub to: NaiveDate,
}

impl RangeParams {
    /// `from`–`to`: an error when the period ends before it starts.
    pub fn range(&self) -> Result<(NaiveDate, NaiveDate)> {
        check_range(self.from, self.to, Self::F.to.name())
    }
}

/// The organization and the date «На дату» of a report, both required.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct OnDateParams {
    #[field(flatten)]
    pub org: OrgParams,
    #[field(label = "На дату")]
    pub date: NaiveDate,
}

/// The parameters of a report call: an object (or none), read as the structure `P` by the lenient
/// rules of `Fields`, with all field errors at once.
pub fn read_params<P: ReportParams>(params: &Value) -> Result<P> {
    P::read(&params_object(params)?)
}

/// «Кінець періоду раніший за початок» bound to the field `to_field`.
pub(crate) fn check_range(
    from: NaiveDate,
    to: NaiveDate,
    to_field: &str,
) -> Result<(NaiveDate, NaiveDate)> {
    if to < from {
        return Err(Error::field(to_field, "Кінець періоду раніший за початок"));
    }
    Ok((from, to))
}

pub(crate) fn dec_cell(d: Decimal) -> String {
    d.normalize().to_string()
}

pub(crate) fn name(ctx: &ReadCtx<'_>, id: Option<Id>) -> String {
    // saturate: a report or a read method shows a missing value as empty (0 / blank); it writes
    // nothing to the books
    id.and_then(|i| ctx.catalog_item_opt(&i).ok().flatten())
        .map(|i| i.name)
        // saturate: text for the user: a missing value shows as empty text
        .unwrap_or_else(|| "Без підрозділу".into())
}

/// Whether the employee record takes part in the HR reports (civil-law contractors do not).
pub fn is_staff(emp: &Employee) -> bool {
    !emp.employment.is_contractor()
}

pub(crate) fn order_text(d: &Document) -> String {
    format!("{} від {}", d.number, fmt_date(d.date))
}

/// The latest value of a field in an employee's terms on a date: from the latest record of
/// `payroll.hr` that holds it ([`recorded`]), else from the card. A blank value counts as none; a
/// damaged one is an error of its field.
pub(crate) fn latest_hr<T: FieldValue>(
    ctx: &ReadCtx<'_>,
    org: &Id,
    emp: &Employee,
    (in_record, on_card): (FieldId<T, impl Sized>, FieldId<T, impl Sized>),
    on: NaiveDate,
) -> Result<Option<T>> {
    let records = ctx.info_history(HR_REGISTER, Some(org), &[&emp.id.to_string()])?;
    if let Some(v) = recorded(records.iter().filter(|r| r.period <= on), in_record)? {
        return Ok(Some(v));
    }
    match ctx.catalog_item_opt(&emp.id)? {
        Some(i) => i.data.read(on_card),
        None => Ok(None),
    }
}

/// The value of a field in the latest record of `payroll.hr` (the records in their order) that
/// holds it. A record without it (a blank date is `null`) gives way to an earlier one; a blank code
/// in the latest order means none (the value of the card applies then). A damaged value is an error
/// of its field.
pub(crate) fn recorded<'a, T: FieldValue>(
    records: impl DoubleEndedIterator<Item = &'a InfoRecord>,
    field: FieldId<T, impl Sized>,
) -> Result<Option<T>> {
    for r in records.rev() {
        let Some(v) = r.value.as_object() else {
            continue;
        };
        if v.stored_at(field).is_none_or(Value::is_null) {
            continue;
        }
        return v.read(field);
    }
    Ok(None)
}
