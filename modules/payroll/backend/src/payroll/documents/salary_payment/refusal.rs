//! The check of «Заповнити» on a salary payment and its rejections: the declared cheap conditions
//! under which the form shows the command as unavailable and the core rejects it when pressed
//! ([`fill_check`]); the rejection that no cheap condition can predict ([`NOTHING_TO_PAY`], which
//! the fill returns when pressed); and the month before the start of accounting, whose salary is
//! the opening balance of 661.

use engine::prelude::*;

use super::{accruals_of, month_acts_filter, unchanged_rows};
use crate::payroll::calc::doc_period;

/// The organization's accounting start ([`engine::closing::accounting_start`]) if month `p` is
/// before it. The salary of such a month is the opening balance ([`opening_due`]).
pub(super) fn start_after(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    p: Period,
) -> Result<Option<chrono::NaiveDate>> {
    Ok(engine::closing::accounting_start(ctx, org)?.filter(|start| p.last_day() < *start))
}

/// Whether month `p` is before the start of accounting of the organization ([`start_after`]).
fn before_start(ctx: &dyn engine::BoundedReads, org: &Id, p: Period) -> Result<bool> {
    Ok(start_after(ctx, org, p)?.is_some())
}

/// Whether «Заповнити» on a payment can run (its declared cheap check, `DocumentType::fill_check`):
/// the month is given; the payment is not dated earlier than all the payrolls of its month; and
/// either the month has a posted payroll or an act drawn up by the date of the payment, or it is
/// before the start of accounting (the salary is then the opening balance, [`opening_due`]). Reads
/// only the headers of the month's documents. For a month with accruals, the command reports
/// «Nothing left to pay» (from the settlements) only when pressed ([`NOTHING_TO_PAY`]).
pub(super) fn fill_check(ctx: &dyn engine::InteractiveReads, doc: &Document) -> Result<()> {
    let p = month_of(doc)?;
    let heads = |f| crate::queries::page::document_heads_whole(ctx, f);
    let accruals = heads(accruals_of(&doc.org, p))?;
    if let Some(text) = before_accrual(doc, p, &accruals) {
        return Err(Error::business(text));
    }
    if accruals.is_empty()
        && heads(month_acts_filter(doc, p))?.is_empty()
        && !before_start(ctx, &doc.org, p)?
    {
        return Err(nothing_to_pay(doc, p)?);
    }
    Ok(())
}

/// The month of a payment. If it is blank, «Заповнити» is rejected.
pub(super) fn month_of(doc: &Document) -> Result<Period> {
    doc_period(doc)?.ok_or_else(|| Error::business(NO_MONTH))
}

/// The rejection kind of «Заповнити» for a month with nothing left to pay
/// (`DocumentType::fill_press_refusals`).
pub const NOTHING_TO_PAY: &str = "NOTHING_TO_PAY";

/// The error that rejects «Заповнити» for a month `p` with nothing to pay.
pub(super) fn nothing_to_pay(doc: &Document, p: Period) -> Result<Error> {
    crate::domain::refusal::refused(
        format!(
            "За {} нічого виплачувати: немає проведеного нарахування зарплати з невиплаченими сумами (нараховане за місяць уже виплачено проведеними виплатами) і невиплачених актів за договорами ЦПХ{}",
            p.label_ua(),
            unchanged_rows(doc),
        ),
        NOTHING_TO_PAY,
    )
}

/// The error «Заповнити» returns when the month of the payment is missing.
const NO_MONTH: &str = "Заповніть «За місяць»";

/// The rejection message for a payment dated earlier than every payroll of its month `p`
/// (`accruals`), because the wages of a month are due only after they are accrued. `None` if the
/// payment is not dated that early.
pub(super) fn before_accrual(doc: &Document, p: Period, accruals: &[Document]) -> Option<String> {
    let late = accruals
        .iter()
        .filter(|a| a.date > doc.date)
        .min_by_key(|a| a.date)?;
    if !accruals.iter().all(|a| a.date > doc.date) {
        return None;
    }
    Some(format!(
        "Зарплату за {} нараховано документом {} від {}, а дата виплати {} — раніша: на цю дату зарплата за місяць ще не нарахована, і до виплати лише борги попередніх місяців. Поставте дату виплати не ранішою за {} і натисніть «Заповнити» ще раз{}",
        p.label_ua(),
        late.number,
        late.date.format("%d.%m.%Y"),
        doc.date.format("%d.%m.%Y"),
        late.date.format("%d.%m.%Y"),
        unchanged_rows(doc),
    ))
}
