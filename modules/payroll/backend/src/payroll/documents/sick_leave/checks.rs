//! Checks and warnings of the sick leave, which the maternity leave shares: the monthly cap, the
//! limit on days of care, the assignment deadline, a base not yet accrued, the notices of the
//! Pension Fund and the insurance tenure.

use super::*;

/// Under the accepted reading, the monthly cap of ч. 3 ст. 17 Закону № 1105-XIV covers the
/// employer's first days together with the benefit of the Pension Fund. The letter of
/// Мінсоцполітики від 20.06.2025 № 1390/0/196-25 (a supporting source whose force is not
/// established) does not extend the cap to the employer's days, and the letter of the law has two
/// caps (ч. 3 ст. 17 for the benefit, п. 5 Порядку № 440 for the employer's days). So the
/// accountant sees how much the accepted reading cut and what the other reading pays.
pub(super) fn month_cap_employer_warning(doc: &Document) -> Result<Option<Notice>> {
    let f = SickLeaveHeader::F;
    let Some(cut) = doc
        .header
        .read(f.month_cap_employer_cut)?
        .filter(|c| c.is_positive())
    else {
        return Ok(None);
    };
    let Some(pfu) = doc.header.read(f.pfu_amount)? else {
        return Ok(None);
    };
    Ok(Some(Notice::on(
        N::SickMonthCapEmployerDays,
        FieldError::new(
            f.pfu_amount.name(),
            format!(
                "Допомогу коштом ПФУ зменшено на {} грн: межа суми за календарний місяць (ч. 3 ст. 17 Закону № 1105-XIV) охоплює й оплату перших днів роботодавцем — так рахує програма. Лист Мінсоцполітики від 20.06.2025 № 1390/0/196-25 межу на дні роботодавця не поширює: за ним допомога ПФУ — {} грн",
                kernel::format_amount_ua(cut),
                kernel::format_amount_ua(pfu + cut),
            ),
        ),
    )))
}

/// The insured case of `doc`, a leave of the employee `emp` that begins on `start`
/// (`calc::sick::sick_case_of`). For a continuation this reads the posted leaves of the
/// organization.
pub(crate) fn sick_case_of(
    ctx: &dyn PostingReads,
    doc: &Document,
    emp: &Id,
    start: NaiveDate,
    cause: &str,
) -> Result<crate::payroll::calc::sick::SickCase> {
    let continuation = mark(doc, SickLeaveHeader::F.continuation)?;
    crate::payroll::calc::sick::sick_case_of(ctx, doc, emp, (start, cause), continuation)
}

/// A header flag: a field that defaults to `false`.
pub(super) fn mark(doc: &Document, field: FieldId<bool, impl Sized>) -> Result<bool> {
    // saturate: a flag field defaults to `false`, so a blank one means «not marked»
    Ok(doc.header.read(field)?.is_some_and(|b| b))
}

/// A day count in the header that the calculation writes.
pub(super) fn day_count(doc: &Document, field: FieldId<DayCount, impl Sized>) -> Result<i64> {
    Ok(match doc.header.read(field)? {
        Some(d) => d.get(),
        // A leave not calculated yet has no such days.
        None => 0,
    })
}

/// Ч. 3, 4 ст. 15 Закону № 1105-XIV: days of care beyond the legal limit are not paid. The
/// accountant sees how many and from which day (the certificate may cover them: the employee is
/// absent, but no benefit is due). A flag that belongs to another cause is not used.
pub(super) fn care_days_limit_warning(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    start: NaiveDate,
) -> Result<Option<Notice>> {
    let f = SickLeaveHeader::F;
    let Some(end) = doc.header.read(f.end_date)? else {
        return Ok(None);
    };
    if end < start {
        return Ok(None);
    }
    let cause = cause_code(doc)?;
    let marks = rates::CareMarks {
        child_inpatient: mark(doc, f.child_inpatient)?,
        child_chernobyl: mark(doc, f.child_chernobyl)?,
        care_exceptional: mark(doc, f.care_exceptional)?,
    };
    let (inpatient, exceptional) = (marks.child_inpatient, marks.care_exceptional);
    if marks.child_chernobyl && cause != SickCause::ChildCare.code() {
        return Ok(Some(Notice::on(
            N::SickCareMarkOtherCause,
            FieldError::new(
                f.child_chernobyl.name(),
                "Позначка «Дитина, постраждала внаслідок Чорнобильської катастрофи» діє лише для причини «Догляд за хворою дитиною до 14 років» — для цієї причини вона не враховується",
            ),
        )));
    }
    if inpatient && cause != SickCause::ChildCare.code() {
        return Ok(Some(Notice::on(
            N::SickCareMarkOtherCause,
            FieldError::new(
                f.child_inpatient.name(),
                "Позначка «Дитина на стаціонарному лікуванні» діє лише для причини «Догляд за хворою дитиною до 14 років» — для цієї причини вона не враховується",
            ),
        )));
    }
    if exceptional && cause != SickCause::Care.code() {
        return Ok(Some(Notice::on(
            N::SickCareMarkOtherCause,
            FieldError::new(
                f.care_exceptional.name(),
                "Позначка «Винятковий випадок догляду» діє лише для причини «Догляд за хворим членом сім'ї» — для цієї причини вона не враховується",
            ),
        )));
    }
    // The days the leave calculation left unpaid (a continuation counts the leaves it continues:
    // `sick_case_of`).
    let unpaid = day_count(doc, f.benefit_unpaid_days)?;
    if unpaid <= 0 {
        return Ok(None);
    }
    let first_unpaid = kernel::dates::add_days(end, 1 - unpaid);
    // Until 2023, the limit of 75 days a year for seasonal or temporary work cuts the benefit.
    if matches!(doc.header.read(f.seasonal_year_limit)?, Some(true))
        && let Some(year) = rates::sick_seasonal_year_days(ctx, start, &cause)?
    {
        return Ok(Some(Notice::on(
            N::SickSeasonalYearLimit,
            FieldError::new(
                f.end_date.name(),
                format!(
                    "Сезонні й тимчасові роботи: допомогу по тимчасовій непрацездатності надають не більш як за {year} календарних днів протягом календарного року (абз. 4 ч. 2 ст. 22 Закону № 1105-XIV у редакції до 31.12.2022), з урахуванням інших листків цього року: {unpaid} дн. з {} по {} — без оплати. У {year} днів програма лічить і перші дні коштом роботодавця, хворобу й догляд за дитиною разом, дні стаціонару, а межа 14 днів догляду діє й тут — тимчасове рішення",
                    ::print::format::date(first_unpaid),
                    ::print::format::date(end),
                ),
            ),
        )));
    }
    let Some(limit) = rates::sick_benefit_days_limit(ctx, start, &cause, marks)? else {
        return Ok(None);
    };
    let limit_text = format!(
        "{limit} {}",
        ::print::words::plural(
            limit.unsigned_abs(),
            ["календарний день", "календарні дні", "календарних днів"]
        )
    );
    let rule = if cause == SickCause::ChildCare.code() {
        "ч. 3 ст. 15 Закону № 1105-XIV; якщо дитина на стаціонарному лікуванні разом з вами — позначте «Дитина на стаціонарному лікуванні»"
    } else {
        "ч. 4 ст. 15 Закону № 1105-XIV"
    };
    Ok(Some(Notice::on(
        N::SickCareDaysLimit,
        FieldError::new(
            f.end_date.name(),
            format!(
                "Допомогу з причини «{}» нараховано не більш як за {limit_text} за весь період догляду, з продовженнями ({rule}): {unpaid} дн. з {} по {} — без оплати",
                cause_label(&cause),
                ::print::format::date(first_unpaid),
                ::print::format::date(end),
            ),
        ),
    )))
}

/// The deadline for assigning a benefit. The documents are reviewed «не пізніше десяти робочих
/// днів» (three for the maternity benefit) from their receipt (ч. 1 ст. 24 Закону № 1105-XIV; the
/// date of the document counts as the day of receipt), by the production calendar of the norms
/// (ст. 67, 73 КЗпП; under martial law holidays are worked). Also returns the number of days.
pub(super) fn assignment_deadline(
    ctx: &dyn engine::BoundedReads,
    received: NaiveDate,
    maternity: bool,
) -> Result<(NaiveDate, u64)> {
    let days: u64 = if maternity { 3 } else { 10 };
    let cal = engine::calendar::NormCalendar::load(ctx)?;
    let mut deadline = received;
    let mut left = days;
    while left > 0 {
        deadline = kernel::dates::add_days(deadline, 1);
        if cal.is_working_day(deadline) {
            left -= 1;
        }
    }
    Ok((deadline, days))
}

/// A benefit under Порядок № 1266 waits for the payroll of its base. A worked month of the base
/// period on or after the start of accounting that is not accrued yet does not count as a month
/// without earnings, because the average is «з фактично нарахованого». So the sick leave and the
/// maternity leave are not posted until that month is accrued (п. 3, 25 Порядку № 1266). The error
/// text names the months, the deadline of the assignment (the documents are reviewed «не пізніше
/// десяти робочих днів», three for the maternity benefit, from their receipt; ч. 1 ст. 24 Закону
/// № 1105-XIV; the date of the document counts as the day of receipt) and the remedy: the payroll
/// of that month. `None` if the base is accrued.
pub(crate) fn unaccrued_base_error(
    ctx: &dyn engine::BoundedReads,
    received: NaiveDate,
    result: &AverageResult,
    maternity: bool,
) -> Result<Option<String>> {
    let Some(missing) = result.missing() else {
        return Ok(None);
    };
    let Some(last) = missing.not_accrued.last() else {
        return Ok(None);
    };
    let (deadline, days) = assignment_deadline(ctx, received, maternity)?;
    Ok(Some(format!(
        "Зарплату за {} ще не нараховано, а допомогу за Порядком № 1266 рахують із фактично нарахованого заробітку всіх місяців розрахункового періоду (п. 3, 25 Порядку № 1266). Спершу проведіть «Нарахування зарплати» за {}, потім проведіть документ. Строк призначення — не пізніше {} ({} від надходження документів {}, ч. 1 ст. 24 Закону № 1105-XIV)",
        crate::payroll::calc::average::months_span(&missing.not_accrued),
        last.label_ua(),
        kernel::format_date_ua(deadline),
        kernel::words::counted(days, ["робочий день", "робочі дні", "робочих днів"]),
        kernel::format_date_ua(received)
    )))
}

/// The warnings on the field `pfuAmount` about the sum at the expense of the Pension Fund, as its
/// explanation gives them. They are recomputed from the current data, the way the fill computes
/// them.
pub(super) fn pfu_warnings(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Notice>> {
    let mut fresh = doc.clone();
    let Some((_, warnings, _)) = SickLeaveType::preview_warned(ctx, &mut fresh)? else {
        return Ok(Vec::new());
    };
    pfu_notices(ctx, &warnings)
}

/// A temporary rule for an employee employed less than a calendar month before the insured event
/// (п. 27 Порядку № 1266): the base period is the calendar days worked before it, which the program
/// does not compute yet. The salary of п. 28 is not the rule here (it is for no earnings for good
/// reasons, or for the first day of work), so the benefit is not assigned. The draft gets a
/// warning; the posting is rejected only for a maternity leave, while a sick leave is posted
/// without the benefit.
pub(crate) fn under_a_month_text(
    ctx: &dyn engine::BoundedReads,
    hired: NaiveDate,
    start: NaiveDate,
    received: NaiveDate,
    maternity: bool,
) -> Result<String> {
    let (deadline, days) = assignment_deadline(ctx, received, maternity)?;
    Ok(format!(
        "Працівник у трудових відносинах з {} — менше календарного місяця перед {}: за п. 27 Порядку № 1266 розрахунковий період — фактично відпрацьовані календарні дні перед настанням випадку, а не оклад (п. 28 — лише коли заробітку немає з поважних причин або випадок настав у перший день роботи). Такого розрахунку програма ще не виконує (тимчасове рішення): допомогу документом не призначено — лікарняний фіксує лише дні непрацездатності, декрет не проводиться. Суму визначте поза програмою й внесіть рядком виду нарахування допомоги вручну в «Нарахування зарплати» місяця. Строк призначення — не пізніше {} ({} від надходження документів {}, ч. 1 ст. 24 Закону № 1105-XIV)",
        kernel::format_date_ua(hired),
        kernel::format_date_ua(start),
        kernel::format_date_ua(deadline),
        kernel::words::counted(days, ["робочий день", "робочі дні", "робочих днів"]),
        kernel::format_date_ua(received)
    ))
}

/// The stored cause code of a sick leave (empty if blank). The rates and the rules read this code:
/// [`rates::sick_employer_days_for`].
pub(super) fn cause_code(doc: &Document) -> Result<String> {
    // A blank cause gives the empty code.
    doc.header.read_code(SickLeaveHeader::F.cause)
}

/// The label of a cause of a temporary disability.
pub(crate) fn cause_label(cause: &str) -> &'static str {
    let code = if cause.is_empty() { "ILLNESS" } else { cause };
    SICK_CAUSES
        .iter()
        .find(|(c, _)| *c == code)
        // saturate: an optional value that was not entered means none (0 / empty), as the form
        // shows it
        .map_or("загальне захворювання", |(_, l)| l)
}

/// The insurance tenure in full months (графи 21, 22 of the заява-розрахунок): the last 12
/// months hold at most 12 full months and not more than the whole tenure.
pub(crate) fn check_tenure(doc: &Document, errors: &mut Vec<FieldError>) -> Result<()> {
    let f = SickLeaveHeader::F;
    let total = doc.header.read(f.tenure_months)?;
    let last12 = doc.header.read(f.tenure_months12)?;
    if total.is_some_and(|n| n < 0) {
        errors.push(FieldError::new(
            f.tenure_months.name(),
            "Страховий стаж не може бути від'ємним",
        ));
    }
    if last12.is_some_and(|n| !(0..=12).contains(&n)) {
        errors.push(FieldError::new(
            f.tenure_months12.name(),
            "Стаж за останні 12 місяців — від 0 до 12 повних місяців",
        ));
    }
    if let (Some(t), Some(l)) = (total, last12)
        && l > t
    {
        errors.push(FieldError::new(
            f.tenure_months12.name(),
            format!("Стаж за останні 12 місяців ({l}) більший за загальний страховий стаж ({t})"),
        ));
    }
    Ok(())
}

/// Warns if the flag «стаж менше 6 місяців за останні 12» (ч. 4 ст. 12 Закону № 1105-XIV: it limits
/// the average) disagrees with the tenure of the last 12 months entered from the register.
pub(crate) fn short_tenure_warning(doc: &Document) -> Result<Option<Notice>> {
    let f = SickLeaveHeader::F;
    let Some(last12) = doc.header.read(f.tenure_months12)? else {
        return Ok(None);
    };
    let short = doc.header.read(f.short_tenure)?.is_some_and(|b| b);
    if (last12 < 6) == short {
        return Ok(None);
    }
    Ok(Some(Notice::on(
        N::SickShortTenureMark,
        FieldError::new(
            f.short_tenure.name(),
            if short {
                format!(
                    "Стаж за останні 12 місяців — {last12} міс., не менше 6: обмеження середньоденної (ч. 4 ст. 12 Закону № 1105-XIV) не застосовується — зніміть позначку"
                )
            } else {
                format!(
                    "Стаж за останні 12 місяців — {last12} міс., менше 6: позначте «Страховий стаж менше 6 місяців» (ч. 4 ст. 12 Закону № 1105-XIV)"
                )
            },
        ),
    )))
}
