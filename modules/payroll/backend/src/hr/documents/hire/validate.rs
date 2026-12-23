//! Additional rules of the hire order (КЗпП у ред. від 23.10.2026,
//! zakon.rada.gov.ua/laws/show/322-08):
//! * ст. 27: probation of up to 3 months, in some cases up to 6 months with the agreement of the
//!   trade union body (ч. 1); for workers (робітників), up to 1 month (ч. 2);
//! * ст. 23: a fixed-term contract has an end date;
//! * п. 34 Порядку № 1487 у ред. постанови № 812: the e-ВОД must be formed not earlier than 72
//!   hours before the hire.
//!
//! The rules of the transfer and the dismissal are next to their documents
//! ([`crate::hr::documents::hr_transfer::validate`],
//! [`crate::hr::documents::dismissal::validate`]).

use crate::hr::rules::notices::HrDocNotice as N;
use chrono::{Days, Months, NaiveDate};
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{DocDraft, TypedRow};

use super::{Hire, HireHeader};
use crate::domain::text::fmt_date;
use crate::hr::documents::common::TermsFields;
use crate::hr::model::catalogs::employee::{ContractKind, Employee};
use crate::hr::model::norms;
use crate::hr::queries::employment::{AbsenceKind, Absences};

/// Errors of a hire order (a part of its invariants, `impl DocInvariants for Hire`).
pub fn validate(
    ctx: &dyn engine::PostingReads,
    doc: &DocDraft<Hire>,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let (f, h) = (HireHeader::F, &doc.header);
    let start = h.start_date;
    if h.contract_kind.is_some_and(ContractKind::has_end) {
        match (h.contract_end, start) {
            (None, _) => errors.push(f.contract_end.error(
                "Для строкового, сезонного договору і контракту вкажіть строк договору (ст. 23 КЗпП)",
            )),
            (Some(end), Some(s)) if end <= s => errors.push(
                f.contract_end
                    .error("Строк договору має бути пізнішим за дату початку роботи"),
            ),
            _ => {}
        }
    }
    if let Some(m) = h.probation_months {
        // saturate: an open end (no «по» date) is treated as the date it is compared with
        let date = start.unwrap_or(doc.doc.date);
        let max = i64::from(norms::keys::PROBATION_MAX_MONTHS_UNION.on(ctx, date)?);
        if m < 0 || m > max {
            errors.push(f.probation_months.error(format!(
                "Випробування — не більше {} (ч. 1 ст. 27 КЗпП)",
                kernel::words::counted(max.unsigned_abs(), ["місяця", "місяців", "місяців"])
            )));
        }
    }
    if let Some(s) = start {
        crate::hr::queries::staffing::control(ctx, &doc.doc, s, h.employee, Some(errors), None)?;
    }
    Ok(())
}

/// Warnings of a hire order.
pub fn warnings(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<Notice>> {
    let f = HireHeader::F;
    let mut out = Vec::new();
    let Some(start) = doc.header.read(f.start_date)? else {
        return Ok(out);
    };
    let employee = doc.header.read(f.employee)?.map(|r| r.id());
    // ч. 2 ст. 2 Закону № 2136-IX: under martial law a probation may be set for any category of
    // workers; the restrictions of ст. 26 КЗпП are lifted from the day the Law came into force.
    let any_category = crate::hr::Calendar::load(ctx)?.is_martial(start)
        && norms::keys::PROBATION_ANY_CATEGORY.in_force(ctx, start)?;
    if let Some(m) = doc.header.read(f.probation_months)?
        && m > 0
        && !any_category
        && let Some(reason) = probation_not_allowed(ctx, doc, start)?
    {
        out.push(Notice::on(
            N::ProbationNotAllowed,
            FieldError::new(
                f.probation_months.name(),
                format!(
                    "Випробування не встановлюється при прийнятті на роботу {reason} (ст. 26 КЗпП)"
                ),
            ),
        ));
    }
    if let Some(m) = doc.header.read(f.probation_months)? {
        let base = i64::from(norms::keys::PROBATION_MAX_MONTHS.on(ctx, start)?);
        let union = i64::from(norms::keys::PROBATION_MAX_MONTHS_UNION.on(ctx, start)?);
        let workers = i64::from(norms::keys::PROBATION_MAX_MONTHS_WORKERS.on(ctx, start)?);
        if m > base && m <= union {
            out.push(Notice::on(N::ProbationUnion, FieldError::new(
                f.probation_months.name(),
                format!("Випробування понад {base} місяці — лише в окремих випадках за погодженням з профспілкою (ч. 1 ст. 27 КЗпП)"),
            )));
        }
        // Workers under ч. 2 ст. 27 КЗпП are those with codes of sections 6–9 of ДК 003:2010, or
        // with the flag on the position.
        if m > workers
            && let Some(p) = doc.header.read(TermsFields::F.position)?
            && let Some(pos) = ctx.catalog_item_opt(&p.id())?
            && crate::hr::model::catalogs::position::is_worker_position(&pos.data)?
        {
            out.push(Notice::on(N::ProbationWorkers, FieldError::new(
                f.probation_months.name(),
                format!("Для робітників випробування — не більше {workers} місяця (ч. 2 ст. 27 КЗпП; посада — робітнича професія: розділи 6–9 Класифікатора професій або позначка посади)"),
            )));
        }
    }
    // п. 34 Порядку № 1487: the age limit on the e-ВОД applies from the redaction of постанова
    // № 812; before that, a document of any date is accepted.
    if let Some(vod) = doc.header.read(f.vod_checked_date)?
        && let Some(max) = norms::keys::VOD_MAX_AGE_HOURS.on(ctx, start)?
    {
        let hours = whole_hours(max)?;
        let days = (hours + 23) / 24;
        if vod < kernel::dates::add_days(start, -days) || vod > start {
            out.push(Notice::on(N::VodTooOld, FieldError::new(
                f.vod_checked_date.name(),
                format!(
                    "ВОД старше {hours} год: е-ВОД для працевлаштування формують не раніше ніж за {hours} години до дня прийняття {} (п. 34 Порядку № 1487)",
                    fmt_date(start)
                ),
            )));
        }
    }
    if doc.header.read(f.replaces_employee)?.is_some()
        && !doc
            .header
            .read(f.contract_kind)?
            .is_some_and(ContractKind::has_end)
    {
        out.push(Notice::on(N::ReplacementFixedTerm, FieldError::new(
            f.replaces_employee.name(),
            "На час відсутності основного працівника укладають строковий договір (ст. 23 КЗпП): оберіть вид договору «Строковий»",
        )));
    }
    // ст. 12 Закону № 2297-VI: the person is notified when their data are collected.
    if let Some(e) = employee
        && let Ok(emp) = Employee::load(ctx, &e)
    {
        let person = emp.person_card(ctx)?;
        let notified = crate::hr::model::catalogs::person::pd_notices(&person)?
            .iter()
            .any(|r| r.date.is_some_and(|d| d <= start));
        if !notified {
            out.push(Notice::on(N::PersonalDataNoticeMissing, FieldError::new(
                f.employee.name(),
                format!(
                    "У картці фізичної особи «{}» немає повідомлення про обробку персональних даних (ст. 12 Закону № 2297-VI): додайте рядок у таблицю «Персональні дані»",
                    person.name
                ),
            )));
        }
    }
    // Without data of the military registration, the notice to the ТЦК is not formed.
    if let Some(e) = employee
        && let Ok(emp) = Employee::load(ctx, &e)
        && let Some(n) = crate::hr::queries::military::military_data_missing(ctx, &emp, start)?
    {
        out.push(n.at(f.employee.name()));
    }
    Ok(out)
}

/// Warnings of a hire that read other orders (warnings of the posting, not of the form): the
/// replaced employee has no long absence on the start date (ст. 23 КЗпП), and the occupancy of the
/// staff schedule.
pub fn books_warnings(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Notice>> {
    let f = HireHeader::F;
    let mut out = Vec::new();
    let Some(start) = doc.header.read(f.start_date)? else {
        return Ok(out);
    };
    if let Some(r) = doc.header.read(f.replaces_employee)? {
        let r = r.id();
        let absences = Absences::load(ctx, &doc.org, None)?;
        let absent = absences.of(&r).any(|a| {
            matches!(
                a.kind,
                AbsenceKind::Maternity
                    | AbsenceKind::ChildCare
                    | AbsenceKind::Suspension
                    | AbsenceKind::Mobilization
                    | AbsenceKind::MilitaryAverage
            ) && a.from <= start
                && start <= a.to
        });
        if !absent {
            let name = ctx
                .catalog_item_opt(&r)?
                .map(|i| i.name)
                // saturate: text for the user: a missing value shows as empty text
                .unwrap_or_default();
            out.push(Notice::on(N::ReplacedNotAbsent, FieldError::new(
                f.replaces_employee.name(),
                format!("«{name}» на {} не має тривалої відсутності (декрет, догляд за дитиною, призупинення, мобілізація)", fmt_date(start)),
            )));
        }
    }
    let mut ignore = Vec::new();
    crate::hr::queries::staffing::control(
        ctx,
        doc,
        start,
        doc.header.read(f.employee)?,
        Some(&mut ignore),
        Some(&mut out),
    )?;
    Ok(out)
}

/// ст. 26 КЗпП (у ред. Закону № 4170-IX): the grounds of the hire order and the cards on which a
/// probation is not set: a person under 18 on the start date, a fixed-term contract of 12 months or
/// less, temporary and seasonal work, an internally displaced person. The other grounds of the
/// article (young specialists, pregnant women, single mothers, the elected …) are not kept in the
/// cards and are named in the hint of the field.
fn probation_not_allowed(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    start: NaiveDate,
) -> Result<Option<&'static str>> {
    let f = HireHeader::F;
    let kind = doc.header.read(f.contract_kind)?;
    if kind == Some(ContractKind::Seasonal) {
        return Ok(Some("на тимчасові та сезонні роботи"));
    }
    // «строком до 12 місяців»: a contract of exactly 12 months gets the warning too. This is the
    // conservative reading; the warning does not block (unverified).
    if kind == Some(ContractKind::Fixed)
        && let Some(end) = doc.header.read(f.contract_end)?
        && let Some(months) = norms::keys::PROBATION_FIXED_TERM_MAX_MONTHS.on(ctx, start)?
        && end <= start + Months::new(months) - Days::new(1)
    {
        return Ok(Some(
            "осіб, з якими укладається строковий трудовий договір строком до 12 місяців",
        ));
    }
    let Some(e) = doc.header.read(f.employee)? else {
        return Ok(None);
    };
    let Ok(emp) = Employee::load(ctx, &e.id()) else {
        return Ok(None);
    };
    if let Some(birth) = crate::hr::model::person::PersonInfo::of(ctx, &emp)?.birth_date
        && crate::hr::model::person::younger_than(
            birth,
            start,
            norms::keys::PROBATION_MINOR_AGE.on(ctx, start)?,
        )
    {
        return Ok(Some("осіб, які не досягли вісімнадцяти років"));
    }
    if crate::hr::model::catalogs::person::person_hr(&emp.person_card(ctx)?)?.idp == Some(true) {
        return Ok(Some("внутрішньо переміщених осіб"));
    }
    Ok(None)
}

/// Whole hours of a norm in hours (the key reads whole hours, `Hours::from_int`).
fn whole_hours(h: kernel::Hours) -> Result<i64> {
    rust_decimal::prelude::ToPrimitive::to_i64(&h.value().trunc()).ok_or_else(|| {
        Error::internal(format!(
            "норма «{}» має значення «{}» поза межами",
            norms::keys::VOD_MAX_AGE_HOURS.code(),
            h.value()
        ))
    })
}
