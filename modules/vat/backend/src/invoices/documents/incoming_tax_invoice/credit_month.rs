//! The month of the credit by a supplier's tax invoice registered in time (п. 198.2, 198.6 ПКУ):
//! the month it is drawn up in, or any later one within the term of п. 198.6 абз. 4. The date of
//! the document names the month, and the accountant chooses it; the program only offers the month
//! of drawing up while its period can still take the credit.

use engine::prelude::*;
use engine::typed::TypedRow;

use super::{H, awaits};
use crate::domain::rules::DeadlineRules;
use crate::model::rates::ua_date;
use crate::vat_return::queries::filed::Filed;

/// Whether the credit by a tax invoice drawn up on `drawn` and registered on `registered` can
/// still go into the month of `drawn`: the registration is in time (п. 198.6 абз. 5 ПКУ takes the
/// credit of a late one to its own period), the month is not locked, and its return is not filed
/// (a filed period changes only by a clarifying calculation, п. 50.1).
pub fn drawing_month_open(
    ctx: &dyn PostingReads,
    org: &Id,
    drawn: Date,
    registered: Date,
) -> Result<bool> {
    if registered > DeadlineRules::load(ctx, drawn)?.deadline(drawn) {
        return Ok(false);
    }
    if engine::vat::locked_pending::lock_date(ctx, org)?.is_some_and(|lock| drawn <= lock) {
        return Ok(false);
    }
    Ok(!Filed::load(ctx, org, None)?.is_filed(Period::of(drawn)))
}

/// The remark of a document dated after the month its tax invoice is drawn up in, while that month
/// can still take the credit ([`drawing_month_open`]). A later month is lawful (п. 198.6 абз. 4
/// ПКУ), so the document is posted.
pub(super) fn later_month_note(ctx: &dyn PostingReads, doc: &Document) -> Result<Option<String>> {
    let Some(drawn) = doc.header.read(H.supplier_date)? else {
        return Ok(None);
    };
    // A suspended registration ends by a decision, and its term is not the ordinary one.
    if Period::of(doc.date) <= Period::of(drawn) || doc.header.read(H.suspended_from)?.is_some() {
        return Ok(None);
    }
    let Some(registered) = doc.header.read(H.registration_date)? else {
        return Ok(None);
    };
    if !drawing_month_open(ctx, &doc.org, drawn, registered)? {
        return Ok(None);
    }
    Ok(Some(format!(
        "ПН від {} зареєстровано в строк, тож кредит за нею можна взяти вже за {}: для цього поставте дату документа не пізніше {}. Якщо залишити {}, кредит буде за {} — це теж дозволено протягом 365 днів (п. 198.6 ПКУ)",
        ua_date(drawn),
        Period::of(drawn).label_ua(),
        ua_date(Period::of(drawn).last_day()),
        ua_date(doc.date),
        Period::of(doc.date).label_ua(),
    )))
}

/// The day the right to the credit by a registration arises, which the compensating liabilities of
/// п. 198.5 ПКУ follow: the registration in ЄРПН, or the date of the document when it
/// is earlier (an invoice registered in time next month gives its credit in the month it is drawn
/// up in, п. 198.6 ПКУ). A credit moved to a later month does not move the right.
pub fn credit_right_date(doc: &Document) -> Result<Date> {
    // A blank registration date means the date of the document (`fill`).
    Ok(match doc.header.read(H.registration_date)? {
        Some(r) => r.min(doc.date),
        None => doc.date,
    })
}

/// The number of days for which the registration of a supplier's tax invoice or adjustment `d` in
/// ЄРПН was suspended: from the date of the suspension to the day before the registration by the
/// decision («перебіг … переривається на період зупинення … та відновлюється з дня припинення
/// процедури зупинення», п. 198.6 ПКУ). Zero without a suspension, or while the switch
/// [`crate::model::norms::CREDIT_SUSPENSION_INTERRUPTS`] is not in force on `supplied`, the date of
/// drawing up.
pub fn suspended_days(
    ctx: &dyn engine::BoundedReads,
    d: &Document,
    supplied: chrono::NaiveDate,
) -> Result<i64> {
    // The supplier's invoice and adjustment name the dates alike.
    let Some(from) = d.header.read(H.suspended_from)? else {
        return Ok(0);
    };
    // A suspension that still runs has no end to count the days to (`suspended_days_until`).
    if awaits(d)? {
        return Ok(0);
    }
    // A blank registration date means the date of the document (`fill`).
    let registered = match d.header.read(H.registration_date)? {
        Some(r) => r,
        None => d.date,
    };
    if registered <= from
        || !crate::model::norms::CREDIT_SUSPENSION_INTERRUPTS.in_force(ctx, supplied)?
    {
        return Ok(0);
    }
    Ok((registered - from).num_days())
}

/// The days of a suspension from `from` that still runs on `today`, for a document drawn up on
/// `supplied` ([`suspended_days`] of one that has ended).
pub(super) fn suspended_days_until(
    ctx: &dyn engine::BoundedReads,
    from: Date,
    today: Date,
    supplied: Date,
) -> Result<i64> {
    Ok(
        if crate::model::norms::CREDIT_SUSPENSION_INTERRUPTS.in_force(ctx, supplied)? {
            (today - from).num_days()
        } else {
            0
        },
    )
}
