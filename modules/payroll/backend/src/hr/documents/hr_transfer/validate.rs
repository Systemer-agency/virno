//! Additional rules of the transfer order (КЗпП у ред. від 23.10.2026,
//! zakon.rada.gov.ua/laws/show/322-08). ст. 32 ч. 3: a notice of 2 months before a change of
//! essential conditions; under martial law, not later than the day the conditions are introduced
//! (ч. 2 ст. 3 Закону № 2136-IX), and a transfer without consent only on the grounds of ч. 1 ст. 3
//! of that law. ст. 33 ч. 2: a transfer without consent for up to one month.

use crate::hr::rules::notices::HrDocNotice as N;
use chrono::Months;
use engine::notice::Notice;
use engine::prelude::*;

use engine::typed::{DocDraft, TypedRow};

use super::{HrTransfer, HrTransferHeader, TransferKind};
use crate::domain::text::fmt_date;
use crate::hr::model::calendar::Calendar;
use crate::hr::model::norms::keys;

/// Errors of a transfer order (a part of its invariants, `impl DocInvariants for HrTransfer`).
pub fn validate_transfer(
    ctx: &dyn engine::PostingReads,
    doc: &DocDraft<HrTransfer>,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let (f, h) = (HrTransferHeader::F, &doc.header);
    let from = h.effective_date;
    let kind = TransferKind::or_default(h.kind);
    if kind == TransferKind::Temp {
        match (h.end_date, from) {
            (None, _) => errors.push(
                f.end_date
                    .error("Для тимчасового переведення вкажіть, по яку дату воно діє"),
            ),
            (Some(e), Some(s)) if e < s => errors.push(
                f.end_date
                    .error("Дата закінчення тимчасового переведення раніша за дату початку"),
            ),
            (Some(_), _) => {}
        }
    }
    if kind.changes_work()
        && let Some(s) = from
    {
        crate::hr::queries::staffing::control(ctx, &doc.doc, s, h.employee, Some(errors), None)?;
    }
    Ok(())
}

/// Warnings of a transfer order.
pub fn transfer_warnings(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<Notice>> {
    let f = HrTransferHeader::F;
    let mut out = Vec::new();
    let Some(from) = doc.header.read(f.effective_date)? else {
        return Ok(out);
    };
    let cal = Calendar::load(ctx)?;
    let martial = cal.is_martial(from);
    // From the day the Law came into force, while martial law lasts, ч. 1, 2 ст. 3 Закону № 2136-IX
    // switch off the one-month limit of ч. 2 ст. 33 and the notice of ч. 3 ст. 32 КЗпП.
    let transfer_unlimited = martial && keys::TEMP_TRANSFER_LIMIT_SUSPENDED.in_force(ctx, from)?;
    // The notice follows ч. 3 ст. 32 КЗпП and the redactions of ч. 2 ст. 3 Закону № 2136-IX (the
    // norm `hr.working_conditions_notice`): it is not applied 24.03–18.07.2022, and from 19.07.2022
    // it is given «не пізніш як до запровадження», while martial law lasts.
    let notice_rule = keys::working_conditions_notice(ctx, &cal, from)?;
    let notice_suspended = notice_rule != keys::WorkingConditionsNotice::TwoMonths;
    let kind = TransferKind::or_default(doc.header.read(f.kind)?);
    let consent = doc.header.read(f.consent)?.is_some_and(|b| b);
    match kind {
        // ч. 2 ст. 33 КЗпП: in peacetime, a temporary transfer without consent lasts up to one
        // month.
        TransferKind::Temp if !transfer_unlimited => {
            if let Some(end) = doc.header.read(f.end_date)?
                && !consent
                && end >= from + Months::new(keys::TEMP_TRANSFER_NO_CONSENT_MAX_MONTHS.on(ctx, from)?)
            {
                out.push(Notice::on(N::TransferTempMonth, FieldError::new(
                    f.end_date.name(),
                    "Тимчасове переведення без згоди працівника — на строк до одного місяця (ч. 2 ст. 33 КЗпП)",
                )));
            }
        }
        // ч. 1 ст. 3 Закону № 2136-IX: under martial law a transfer without consent, temporary or
        // not, has no one-month limit, but is allowed only to prevent or eliminate the consequences
        // of hostilities, with pay not below the average of the previous work. The warning is the
        // same as for a transfer.
        TransferKind::Transfer | TransferKind::Temp if !consent && transfer_unlimited => out.push(Notice::on(N::TransferMartialNoConsent, FieldError::new(
            f.consent.name(),
            "Під час воєнного стану переведення без згоди працівника допускається лише для відвернення або ліквідації наслідків бойових дій та інших обставин, що загрожують життю чи нормальним життєвим умовам людей, з оплатою не нижче середньої заробітної плати за попередньою роботою (ч. 1 ст. 3 Закону № 2136-IX); строк тимчасового переведення місяцем не обмежено. Інакше позначте згоду працівника",
        ))),
        TransferKind::Conditions if !notice_suspended => {
            let notice = doc.header.read(f.notice_date)?;
            let by = from - Months::new(keys::ESSENTIAL_CONDITIONS_NOTICE_MONTHS.on(ctx, from)?);
            if notice.is_none_or(|n| n > by) {
                out.push(Notice::on(N::TransferConditionsNotice, FieldError::new(
                    f.notice_date.name(),
                    format!(
                        "Про зміну істотних умов праці повідомляють не пізніше ніж за два місяці: до {} (ч. 3 ст. 32 КЗпП)",
                        fmt_date(by)
                    ),
                )));
            }
        }
        // ч. 2 ст. 3 Закону № 2136-IX (ред. № 2352-IX): under martial law the notice of a change of
        // essential conditions (ч. 3 ст. 32 КЗпП) is given «не пізніш як до запровадження таких
        // умов».
        TransferKind::Conditions
            if notice_rule == keys::WorkingConditionsNotice::BeforeIntroduction =>
        {
            let notice = doc.header.read(f.notice_date)?;
            if notice.is_none_or(|n| n > from) {
                out.push(Notice::on(N::TransferConditionsNotice, FieldError::new(
                    f.notice_date.name(),
                    format!(
                        "Під час воєнного стану про зміну істотних умов праці повідомляють не пізніше дня їх запровадження: до {} включно (ч. 2 ст. 3 Закону № 2136-IX)",
                        fmt_date(from)
                    ),
                )));
            }
        }
        TransferKind::Transfer if !consent && !transfer_unlimited => out.push(Notice::on(N::TransferNoConsent, FieldError::new(
            f.consent.name(),
            "Переведення на іншу роботу — лише за згодою працівника (ч. 1 ст. 32 КЗпП)",
        ))),
        // Nothing to warn about: with consent, a temporary transfer in peacetime within a month, a
        // move or a change of the salary, a change of the conditions while the notice is not
        // applied (ч. 2 ст. 3 Закону № 2136-IX, the first redaction).
        TransferKind::Conditions
        | TransferKind::Transfer
        | TransferKind::Temp
        | TransferKind::Move
        | TransferKind::SalaryChange => {}
    }
    Ok(out)
}

/// Staff schedule warnings for a transfer that changes the work. The occupancy of the position
/// reads other orders, so these are warnings of the posting, not of the form.
pub fn transfer_staffing_warnings(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Notice>> {
    let f = HrTransferHeader::F;
    let mut out = Vec::new();
    let Some(from) = doc.header.read(f.effective_date)? else {
        return Ok(out);
    };
    let kind = TransferKind::or_default(doc.header.read(f.kind)?);
    let mut ignore = Vec::new();
    if kind.changes_work() {
        crate::hr::queries::staffing::control(
            ctx,
            doc,
            from,
            doc.header.read(f.employee)?,
            Some(&mut ignore),
            Some(&mut out),
        )?;
    }
    Ok(out)
}
