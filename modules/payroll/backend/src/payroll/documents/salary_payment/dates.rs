//! The date of a «Виплата зарплати» entered «на підставі» (the rule of the last working day is a
//! provisional decision): the declarations of the type, and the production calendar by which the
//! engine moves an accrual dated on a day off.

use engine::prelude::*;

use crate::hr::doc_types;
use crate::payroll::calc::ACCRUAL_DOC;
use crate::payroll::documents::gph_act::GPH_ACT;
use crate::payroll::documents::interim::ADVANCE_DOC;

use super::T_PAYMENTS;

/// The error for a payment dated before the accrual it is entered «на підставі» (`{bound}` is the
/// date of the accrual, or the last working day on or before it).
const ACCRUAL_PAID_BEFORE: &str = "Виплату введено на підставі «{base}», а її дата {date} — раніша за {bound}: {reason}, а раніше ним ще нічого не нараховано. Аванс до нарахування вводять виплатою без підстави; інакше поставте дату не ранішу за {bound}";

/// The date decisions of the type (`.with_base_dates()` in its metadata).
pub(super) trait BaseDates {
    fn with_base_dates(self) -> Self;
}

impl BaseDates for DocumentTypeMeta {
    fn with_base_dates(self) -> Self {
        self
        // A payment «на підставі» an act pays the fee that the act accrued, and before the act
        // there is no fee (Закон № 996-XIV ст. 1, ст. 9 ч. 1, 5). Money given to the performer
        // earlier is an advance under the contract, whose taxes are withheld on payment
        // (пп. 168.1.2 ПКУ), not «за актом». So neither the payment of the act in its header nor a
        // row with its own «Акт» is dated before that act.
        .base_date(
            BaseDate::consumes("виплачують винагороду, яку нарахував акт")
                .of(&[GPH_ACT])
                .column(T_PAYMENTS, "act")
                .message("«{base}» ще не складено на дату виплати {date}: виплата за актом — не раніше дати акта. Гроші до підписання акта — аванс за договором: введіть виплату без підстави або змініть дату"),
        )
        // A payment «на підставі» an accrual, the first half of the month, a vacation or a
        // dismissal pays what that document accrued (ст. 115, 116 КЗпП; ст. 21 Закону «Про
        // відпустки»: vacation pay is paid after it is accrued), not before it. The monthly payroll
        // and the first-half accrual are dated by the last day of their part of the month whatever
        // the calendar, so their wages may be paid from the last working day on or before it
        // (ст. 115 ч. 2 КЗпП: a pay day on a day off moves to the day before; a provisional
        // decision).
        .base_date(
            BaseDate::consumes("виплачують нараховане цим документом")
                .of(&[ACCRUAL_DOC, ADVANCE_DOC])
                .from_last_workday()
                .message(ACCRUAL_PAID_BEFORE),
        )
        .base_date(
            BaseDate::consumes("виплачують нараховане цим документом")
                .of(&[
                    doc_types::VACATION,
                    doc_types::DISMISSAL,
                    doc_types::VACATION_COMPENSATION,
                ])
                .message(ACCRUAL_PAID_BEFORE),
        )
    }
}

/// The production calendar of the module (public holidays in peacetime, martial law) for the
/// date rule of the documents «на підставі» (`BaseDate::from_last_workday`).
struct ProductionCalendar;

impl engine::WorkCalendar for ProductionCalendar {
    fn is_working_day(&self, r: &dyn BoundedReads, day: Date) -> Result<bool> {
        Ok(crate::hr::Calendar::load(r)?.is_working_day(day))
    }
}

/// Provides the calendar to the engine: the port `engine::WorkCalendar` (one provider).
pub(super) fn register_calendar(m: &mut ModuleBuilder<'_>) {
    m.contribute::<dyn engine::WorkCalendar>(ProductionCalendar);
}
