//! Header fields derived from the date of the document (`engine::meta::derived`): «Дата початку» of
//! an order or an absence, «Діє з», «Останній робочий день», the «Місяць нарахування» of the
//! monthly payroll and the period of an act. They follow the date until the accountant sets them.
//!
//! Otherwise a field keeps the date that the draft of the new document started with (the end of the
//! working period or today) after the accountant types the date of the order: a mobilization from
//! 27.04 would be posted from 30.04, and a payroll dated 31.07 would be filled for August. So each
//! such field is a derived field of the platform, computed from `date`: the platform derives it on
//! `doc.new`, follows every change of the date while the field is untouched and keeps the value the
//! accountant typed (the mark «Змінено вручну»). Stored versions may still carry the module's own
//! hidden marks (`startDateSet`, `effectiveDateSet`, `dismissalDateSet`, `periodSet`,
//! `periodFromSet`, `periodToSet`). The next save drops them, and the platform judges the value:
//! one that differs from what its date gives counts as typed.

use engine::meta::derived::DeriveScope;
use engine::prelude::*;

/// The derive rule for a date equal to the date of the document.
pub const DOCUMENT_DATE_RULE: &str = "payroll.documentDate";
/// The rule for the month of the document date («Місяць нарахування»).
pub const MONTH_OF_DATE_RULE: &str = "payroll.monthOfDate";
/// The rule for the first day of the month of the document date: «Роботи виконано з» in an act of a
/// civil-law or gig contract, as a new act has it.
pub const MONTH_START_RULE: &str = "payroll.monthStartOfDate";

fn of_date(s: &DeriveScope<'_>, f: fn(Date) -> Value) -> Result<Option<Value>> {
    Ok(s.date.map(f))
}

/// Registers the rules of the fields that follow the date.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.derive_rule(
        DOCUMENT_DATE_RULE,
        engine::meta::derived::or_gone(|_, s| of_date(s, |d| json!(d))),
    );
    m.derive_rule(
        MONTH_OF_DATE_RULE,
        engine::meta::derived::or_gone(|_, s| of_date(s, |d| json!(Period::of(d).to_string()))),
    );
    m.derive_rule(
        MONTH_START_RULE,
        engine::meta::derived::or_gone(|_, s| of_date(s, |d| json!(Period::of(d).first_day()))),
    );
}
