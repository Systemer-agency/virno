//! Checks a vacation against the employee's vacation rights by working year
//! ([`crate::hr::queries::vacation_rights`]): the days available, the parts by working year and the
//! movements of `hr.vacation_days`.

use chrono::{Datelike, NaiveDate};
use engine::notice::Notice;
use engine::prelude::*;

use crate::hr::rules::notices::HrDocNotice as N;
use engine::typed::{AnyDocRef, DocDraft, RegisterRecord, TypedRow};
use kernel::FractionalDays;

use engine::typed::DocFields;

use super::{AdditionalGround, Vacation, VacationHeader, VacationKind, VacationTables};

use crate::domain::text::fmt_date;
use crate::hr::model::calendar::{Calendar, calendar_days};
use crate::hr::model::catalogs::employee::{Employee, vacation_right_rows};
use crate::hr::model::norms;
use crate::hr::model::policy::HrPolicy;
use crate::hr::queries::employment::Timeline;
use crate::hr::queries::vacation_rights::{vacation_days, *};
use crate::hr::registers::hr_vacation_days::{VACATION_DAYS, VacationDaysMove};

/// A part of a vacation by a working year: a row of the table «За робочими роками» of
/// [`VacationTables`]. The parts of a vacation are the working years that the rights allocate it
/// to; they are filled here ([`fill_vacation_parts`]).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct VacationPartRow {
    /// A value of the balance kinds, shown by its label: the codes of the rights
    /// (`crate::hr::queries::vacation_rights::BALANCE_KINDS`), kept as text.
    #[field(
        label = "Вид відпустки",
        ctor = enumeration(crate::hr::queries::vacation_rights::BALANCE_KINDS),
        read_only
    )]
    pub kind: Option<String>,
    #[field(label = "Робочий рік з", read_only)]
    pub work_year_from: Option<NaiveDate>,
    #[field(label = "Робочий рік по", read_only)]
    pub work_year_to: Option<NaiveDate>,
    /// The days of the part: a share of the right may be fractional (the days earned in
    /// proportion to the time worked), so a free decimal, not whole [`Days`].
    #[field(label = "Днів", read_only)]
    pub days: Option<FractionalDays>,
}

/// Checks of a vacation by the rights: the martial-law limit, ст. 19.
pub fn validate_vacation(
    ctx: &dyn engine::PostingReads,
    doc: &DocDraft<Vacation>,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let (f, h) = (VacationHeader::F, &doc.header);
    let (Some(start), Some(end), Some(eid), Some(kind)) =
        (h.start_date, h.end_date, h.employee, h.vacation_kind)
    else {
        return Ok(());
    };
    let doc = &doc.doc;
    if kind == VacationKind::Chornobyl && end >= start {
        return validate_chornobyl(ctx, start, end, errors);
    }
    if kind == VacationKind::Veteran && end >= start {
        return validate_veteran(ctx, start, end, errors);
    }
    if kind == VacationKind::Birth && end >= start {
        return validate_birth(ctx, doc, start, end, h.child_birth_date, errors);
    }
    if kind == VacationKind::Adoption && end >= start {
        let adoption = Adoption {
            decision: h.adoption_decision_date,
            birth: h.child_birth_date,
            children: h.children_count,
        };
        return validate_adoption(ctx, doc, start, end, adoption, errors);
    }
    if kind == VacationKind::Creative
        && let Ok(emp) = Employee::load(ctx, &eid.id())
        && !emp.is_main()
    {
        // Умови № 45 п. 1 абз. 1: «Творчі відпустки надаються працівникам … за основним місцем їх
        // роботи». A paid one at a combined job would accrue vacation pay that the norm does not
        // give.
        errors.push(FieldError::new(
            f.vacation_kind.name(),
            format!("Творчі відпустки надаються лише за основним місцем роботи (п. 1 {CREATIVE_TERMS}): працівник — сумісник, оплачувану творчу відпустку йому не надають"),
        ));
        return Ok(());
    }
    if end < start
        || !matches!(
            kind,
            VacationKind::Annual | VacationKind::Children | VacationKind::Additional
        )
    {
        return Ok(());
    }
    let Ok(emp) = Employee::load(ctx, &eid.id()) else {
        return Ok(());
    };
    let tl = Timeline::load(ctx, &doc.org, &emp)?;
    let cal = Calendar::load(ctx)?;
    let days = whole(vacation_days(&cal, start, end));
    let s = Subject::load(ctx, &doc.org, &emp, &tl, Some(AnyDocRef(doc.id)), start)?;
    let r = rights_of(ctx, &doc.org, &s, start)?;
    if kind == VacationKind::Children {
        return validate_children(ctx, &r, start, days, errors);
    }
    let Some(year) = r.current_work_year() else {
        return Ok(());
    };
    let annual = VacationKind::Annual.code();
    if kind == VacationKind::Annual {
        let policy = HrPolicy::for_org(ctx, &doc.org, start)?;
        // The limit does not apply to a minor or a person with a disability (Рішення КСУ
        // № 3-р/2026), judged by their status on the start of the vacation.
        let (_, special) = annual_days(ctx, &s, start)?;
        // ч. 1 ст. 12 Закону № 2136-IX: no limit before the Law (`hr.martial_annual_cap_days` «не
        // діє»)
        if policy.martial_annual_cap
            && cal.is_martial(start)
            && !special
            && let Some(cap) = norms::keys::MARTIAL_ANNUAL_CAP_DAYS.on(ctx, start)?
        {
            let cap = whole(cap.get());
            let used_now = year
                .kinds
                .iter()
                .find(|k| k.kind == annual)
                .map(|k| k.used)
                // saturate: an optional value that was not entered means none (0 / empty), as the
                // form shows it
                .unwrap_or_default();
            let entitled = year
                .kinds
                .iter()
                .find(|k| k.kind == annual)
                .map(|k| k.entitled)
                // saturate: an optional value that was not entered means none (0 / empty), as the
                // form shows it
                .unwrap_or_default();
            // The limit is «за поточний робочий рік» (ч. 1 ст. 12 Закону № 2136-IX), so only the
            // days of the document that FIFO allocates to the current working year count; the part
            // that closes the balance of an earlier year does not.
            let mut with_doc =
                Subject::load(ctx, &doc.org, &emp, &tl, Some(AnyDocRef(doc.id)), start)?;
            with_doc.vacations.push((
                doc.id,
                doc.number.clone(),
                start,
                end,
                kind.code().to_string(),
            ));
            let days_now: FractionalDays = rights_of(ctx, &doc.org, &with_doc, start)?
                .parts
                .iter()
                .filter(|p| p.0 == doc.id && p.1 == annual && p.2 == year.from)
                .map(|p| p.4)
                .sum();
            if used_now + days_now > cap {
                errors.push(FieldError::new(
                    f.end_date.name(),
                    format!(
                        "Щорічну основну відпустку за поточний робочий рік ({}–{}) обмежено {} к. дн. (ч. 1 ст. 12 Закону № 2136-IX, облікова політика): уже надано {}, з цим документом {}; решта {} дн. надається після припинення воєнного стану",
                        fmt_date(year.from),
                        fmt_date(year.to),
                        cap.normalized(),
                        used_now.normalized(),
                        (used_now + days_now).normalized(),
                        (entitled - cap).positive_part().normalized()
                    ),
                ));
            }
        }
    }
    if kind == VacationKind::Additional
        && let Some((entitled, used, earlier)) = additional_limit(&r)
        && !(entitled + earlier).is_zero()
        && used + days > entitled + earlier
    {
        // Under ст. 7, 8 Закону «Про відпустки», the additional vacation stays within the right on
        // the employee card (the duration set by the List or the collective agreement), plus the
        // unused days of the earlier working years.
        errors.push(FieldError::new(
            f.end_date.name(),
            format!(
                "Щорічна додаткова відпустка (ст. 7, 8 Закону «Про відпустки») — у межах права з картки працівника: {} к. дн. за робочий рік {}–{}{}; уже надано {}, з цим документом {}",
                entitled.normalized(),
                fmt_date(year.from),
                fmt_date(year.to),
                if earlier.is_zero() {
                    String::new()
                } else {
                    format!(" і невикористані {} дн. попередніх років", earlier.normalized())
                },
                used.normalized(),
                (used + days).normalized()
            ),
        ));
    }
    Ok(())
}

/// The additional Chornobyl leave is «14 робочих днів на рік» (Закон № 796-XII п. 22 ч. 1 ст. 20,
/// п. 1 ч. 1 ст. 21, п. 3 ч. 3 ст. 30), which in calendar days (Закон «Про відпустки» ч. 1 ст. 5)
/// is 16 (Порядок № 936 п. 4 пп. 9; parameter `hr.chornobyl_leave_days`): a longer document is an
/// error. The days are those of the document (without the observed holidays, as for every vacation;
/// whether a holiday inside lengthens this leave in peacetime is open, unverified).
fn validate_chornobyl(
    ctx: &dyn engine::BoundedReads,
    start: NaiveDate,
    end: NaiveDate,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let cal = Calendar::load(ctx)?;
    let days = vacation_days(&cal, start, end);
    let max = norms::keys::CHORNOBYL_LEAVE_DAYS.on(ctx, start)?.get();
    if days > max {
        errors.push(FieldError::new(
            VacationHeader::F.end_date.name(),
            format!(
                "Додаткова відпустка постраждалим від Чорнобильської катастрофи — 14 робочих днів на рік, тобто {max} календарних днів (п. 22 ч. 1 ст. 20 Закону № 796-XII; ч. 1 ст. 5 Закону «Про відпустки»; Порядок № 936 п. 4 пп. 9): у документі {days}"
            ),
        ));
    }
    Ok(())
}

/// The name of the act on creative leaves, as a message quotes it.
const CREATIVE_TERMS: &str = "Умов, тривалості, порядку надання та оплати творчих відпусток, затверджених постановою КМУ від 19.01.1998 № 45";

/// The leave of ст. 16-2 Закону «Про відпустки» (ст. 77-2 КЗпП) is «14 календарних днів на рік»
/// (parameter `hr.veteran_leave_days`). As with the Chornobyl leave, a longer document is an error.
fn validate_veteran(
    ctx: &dyn engine::BoundedReads,
    start: NaiveDate,
    end: NaiveDate,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let cal = Calendar::load(ctx)?;
    let days = vacation_days(&cal, start, end);
    let Some(max) = norms::keys::VETERAN_LEAVE_DAYS.on(ctx, start)? else {
        errors.push(FieldError::new(
            VacationHeader::F.start_date.name(),
            format!(
                "Додаткова відпустка за ст. 16-2 Закону «Про відпустки» на {} не діє: права на неї ще не було",
                fmt_date(start)
            ),
        ));
        return Ok(());
    };
    let max = max.get();
    if days > max {
        errors.push(FieldError::new(
            VacationHeader::F.end_date.name(),
            format!(
                "Додаткова відпустка окремим категоріям громадян (учасникам бойових дій та ін.) — {max} календарних днів на рік (ст. 16-2 Закону «Про відпустки»): у документі {days}"
            ),
        ));
    }
    Ok(())
}

/// The leave at the birth of a child (ст. 19-1 Закону «Про відпустки», Порядок № 693). It exists
/// from 09.05.2021 (`hr.birth_leave_days` is «не діє» before). It lasts up to so many calendar
/// days, holidays not counted (outside martial law). It must start no later than
/// `hr.birth_leave_grant_months` months from the birth (the same day of the month, ст. 241-1 КЗпП)
/// and be used no later than the `hr.birth_leave_last_day`-th day from it (п. 4 Порядку № 693, from
/// 10.07.2021; the days count from the next day after the birth). It is granted once and not
/// divided (п. 4, 5), so a second one for the same birth is an error.
fn validate_birth(
    ctx: &dyn engine::PostingReads,
    doc: &Document,
    start: NaiveDate,
    end: NaiveDate,
    birth: Option<NaiveDate>,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let f = VacationHeader::F;
    let Some(max) = norms::keys::BIRTH_LEAVE_DAYS.on(ctx, start)? else {
        errors.push(FieldError::new(
            f.start_date.name(),
            format!(
                "Відпустки при народженні дитини на {} ще немає: ст. 19-1 Закону «Про відпустки» діє з дня набрання чинності Законом № 1401-IX",
                fmt_date(start)
            ),
        ));
        return Ok(());
    };
    let Some(birth) = birth else {
        return Ok(());
    };
    let cal = Calendar::load(ctx)?;
    let days = vacation_days(&cal, start, end);
    let max = max.get();
    if days > max {
        errors.push(FieldError::new(
            f.end_date.name(),
            format!(
                "Відпустка при народженні дитини — не більш як {max} календарних днів без святкових і неробочих (ст. 19-1 Закону «Про відпустки»): у документі {days}"
            ),
        ));
    }
    if start < birth {
        errors.push(FieldError::new(
            f.start_date.name(),
            "Відпустку при народженні дитини надають після народження дитини",
        ));
        return Ok(());
    }
    // Before 09.05.2021 the norm is not in force: no such kind of leave (Закон № 1401-IX).
    let Some(months) = norms::keys::BIRTH_LEAVE_GRANT_MONTHS.on(ctx, start)? else {
        errors.push(FieldError::new(
            f.start_date.name(),
            "Відпустку при народженні дитини запроваджено з 09.05.2021 (ст. 19-1 Закону «Про відпустки» у ред. Закону № 1401-IX). На дату початку відпустки такого виду ще немає.",
        ));
        return Ok(());
    };
    if let Some(last_start) = birth.checked_add_months(chrono::Months::new(months))
        && start > last_start
    {
        errors.push(FieldError::new(
            f.start_date.name(),
            format!(
                "Відпустка при народженні дитини надається не пізніше трьох місяців з дня народження дитини: почати не пізніше {} (ч. 1 ст. 19-1 Закону «Про відпустки»)",
                fmt_date(last_start)
            ),
        ));
    }
    if let Some(n) = norms::keys::BIRTH_LEAVE_LAST_DAY.on(ctx, start)?
        && let Some(last_day) = birth.checked_add_days(chrono::Days::new(u64::from(n)))
        && end > last_day
    {
        errors.push(FieldError::new(
            f.end_date.name(),
            format!(
                "Відпустку при народженні дитини використовують не пізніше {n}-го дня з дня народження дитини: до {} (п. 4 Порядку № 693)",
                fmt_date(last_day)
            ),
        ));
    }
    // Under п. 4, 5 Порядку № 693 the leave is granted once and not divided: looks for another
    // posted leave for the same birth.
    if let Some(e) = doc.header.read(f.employee)? {
        let others = ctx.all_documents(&DocFilter {
            org: Some(doc.org),
            types: Some(vec![
                crate::hr::queries::employment::doc_types::VACATION.into(),
            ]),
            status: Some(DocStatus::Posted),
            include_deleted: Some(false),
            ascending: true,
            ..Default::default()
        })?;
        let mut twice = false;
        for d in others.iter().filter(|d| d.id != doc.id) {
            twice |= d.header.read(f.employee)?.map(|r| r.id()) == Some(e.id())
                && d.header.read(f.vacation_kind)? == Some(VacationKind::Birth)
                && d.header.read(f.child_birth_date)? == Some(birth);
        }
        if twice {
            errors.push(FieldError::new(
                f.vacation_kind.name(),
                "Відпустка при народженні дитини надається одноразово і не ділиться на частини (п. 4, 5 Порядку № 693): на цю дитину її вже надано",
            ));
        }
    }
    Ok(())
}

/// Warns that the leave at the birth of a child has already been granted to another employee of the
/// organization for a child born the same day: ч. 2 ст. 19-1 Закону «Про відпустки», «Відпустка при
/// народженні дитини надається лише одній з осіб, зазначених у частині першій цієї статті» (ред.
/// від 12.10.2025). It is a warning, not an error, because the program knows the child only by the
/// day of birth, and two employees may have different children born the same day. The previous
/// place of work is outside the program.
fn birth_warnings(
    ctx: &dyn PostingReads,
    doc: &Document,
    employee: Id,
    out: &mut Vec<Notice>,
) -> Result<()> {
    let f = VacationHeader::F;
    let Some(birth) = doc.header.read(f.child_birth_date)? else {
        return Ok(());
    };
    let others = ctx.all_documents(&DocFilter {
        org: Some(doc.org),
        types: Some(vec![
            crate::hr::queries::employment::doc_types::VACATION.into(),
        ]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    for d in others.iter().filter(|d| d.id != doc.id) {
        let Some(other) = d.header.read(f.employee)?.map(|r| r.id()) else {
            continue;
        };
        if other == employee
            || d.header.read(f.vacation_kind)? != Some(VacationKind::Birth)
            || d.header.read(f.child_birth_date)? != Some(birth)
        {
            continue;
        }
        // A posted vacation refers to its employee, and the catalog only marks for deletion, so a
        // failed read is an error, not a warning without a name.
        let name = Employee::load(ctx, &other)?.name;
        let dates = match (d.header.read(f.start_date)?, d.header.read(f.end_date)?) {
            (Some(s), Some(e)) => format!(", {}–{}", fmt_date(s), fmt_date(e)),
            _ => String::new(),
        };
        out.push(Notice::on(N::VacationBirthAlreadyGranted, FieldError::new(
            f.child_birth_date.name(),
            format!(
                "Відпустку при народженні дитини (дата народження {}) уже надано: {name}{dates}. Її надають лише одній з осіб (ч. 2 ст. 19-1 Закону «Про відпустки») — переконайтеся, що це інша дитина",
                fmt_date(birth)
            ),
        )));
        return Ok(());
    }
    Ok(())
}

/// The data of a leave of ст. 18-1 the checks read: the day the court decision took effect, the
/// birth of the child, the number of the children adopted.
struct Adoption {
    decision: Option<NaiveDate>,
    birth: Option<NaiveDate>,
    children: Option<i64>,
}

/// The leave in connection with the adoption of a child (ст. 18-1 Закону «Про відпустки»). It
/// exists from 01.01.2009 (`hr.adoption_leave_days` is «не діє» before), comes after the court
/// decision takes effect (ч. 1) and lasts 56 calendar days, or 70 for two and more children,
/// holidays not counted outside martial law (`hr.adoption_leave_days`,
/// `hr.adoption_leave_days_multiple`). Before 21.06.2019 it was only for a child older than three
/// years (`hr.adoption_leave_child_min_age`, on the day of the decision). It is granted once, so a
/// second one for the same decision is an error. The application within three months (ч. 2) is a
/// warning ([`adoption_warnings`]), because the program does not keep the day of the application.
fn validate_adoption(
    ctx: &dyn engine::PostingReads,
    doc: &Document,
    start: NaiveDate,
    end: NaiveDate,
    a: Adoption,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let f = VacationHeader::F;
    let Some(single) = norms::keys::ADOPTION_LEAVE_DAYS.on(ctx, start)? else {
        errors.push(FieldError::new(
            f.vacation_kind.name(),
            format!(
                "Відпустки у зв'язку з усиновленням дитини на {} ще немає: ст. 18-1 Закону «Про відпустки» діє з 01.01.2009 (Закон № 573-VI)",
                fmt_date(start)
            ),
        ));
        return Ok(());
    };
    let Some(decision) = a.decision else {
        return Ok(());
    };
    let several = a.children.is_some_and(|n| n >= 2);
    let max = if several {
        norms::keys::ADOPTION_LEAVE_DAYS_MULTIPLE
            .on(ctx, start)?
            .get()
    } else {
        single.get()
    };
    let cal = Calendar::load(ctx)?;
    let days = vacation_days(&cal, start, end);
    if days > max {
        let whom = if several {
            "двох і більше дітей"
        } else {
            "однієї дитини"
        };
        errors.push(FieldError::new(
            f.end_date.name(),
            format!(
                "Відпустка у зв'язку з усиновленням {whom} — не більш як {max} календарних днів без святкових і неробочих (ст. 18-1 Закону «Про відпустки»): у документі {days}"
            ),
        ));
    }
    if start < decision {
        errors.push(FieldError::new(
            f.start_date.name(),
            format!(
                "Відпустку у зв'язку з усиновленням надають після набрання законної сили рішенням суду про усиновлення ({}) (ч. 1 ст. 18-1 Закону «Про відпустки»)",
                fmt_date(decision)
            ),
        ));
    }
    let min_age = norms::keys::ADOPTION_LEAVE_CHILD_MIN_AGE.on(ctx, decision)?;
    if min_age > 0 {
        match a.birth {
            None => errors.push(FieldError::new(
                f.child_birth_date.name(),
                format!(
                    "До 21.06.2019 відпустку у зв'язку з усиновленням надавали за усиновлення дитини, старшої {min_age} років (ч. 1 ст. 18-1 Закону «Про відпустки»): вкажіть дату народження дитини"
                ),
            )),
            Some(birth) => {
                let older = kernel::dates::checked_add_years(birth, min_age)
                    .is_some_and(|d| d < decision);
                if !older {
                    errors.push(FieldError::new(
                        f.child_birth_date.name(),
                        format!(
                            "На {} відпустку у зв'язку з усиновленням надавали лише за усиновлення дитини, старшої {min_age} років (ч. 1 ст. 18-1 Закону «Про відпустки» до Закону № 2728-VIII)",
                            fmt_date(decision)
                        ),
                    ));
                }
            }
        }
    }
    // Under ч. 1 ст. 18-1 the leave is «одноразова»: looks for another posted leave for the same
    // decision.
    if let Some(e) = doc.header.read(f.employee)? {
        let others = ctx.all_documents(&DocFilter {
            org: Some(doc.org),
            types: Some(vec![
                crate::hr::queries::employment::doc_types::VACATION.into(),
            ]),
            status: Some(DocStatus::Posted),
            include_deleted: Some(false),
            ascending: true,
            ..Default::default()
        })?;
        let mut twice = false;
        for d in others.iter().filter(|d| d.id != doc.id) {
            twice |= d.header.read(f.employee)?.map(|r| r.id()) == Some(e.id())
                && d.header.read(f.vacation_kind)? == Some(VacationKind::Adoption)
                && d.header.read(f.adoption_decision_date)? == Some(decision);
        }
        if twice {
            errors.push(FieldError::new(
                f.vacation_kind.name(),
                "Відпустка у зв'язку з усиновленням дитини надається одноразово (ч. 1 ст. 18-1 Закону «Про відпустки»): за цим рішенням суду її вже надано",
            ));
        }
    }
    Ok(())
}

/// Warns about a ст. 18-1 leave whose order is dated after the term for the application (ч. 2
/// ст. 18-1: «не пізніше трьох місяців з дня набрання законної сили рішенням суду»; the term ends
/// on the same day of the third month, ст. 241-1 КЗпП). The program keeps the day of the order, not
/// of the application, so it reminds instead of rejecting.
fn adoption_warnings(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    out: &mut Vec<Notice>,
) -> Result<()> {
    let f = VacationHeader::F;
    let Some(decision) = doc.header.read(f.adoption_decision_date)? else {
        return Ok(());
    };
    let months = norms::keys::ADOPTION_LEAVE_CLAIM_MONTHS.on(ctx, decision)?;
    if let Some(last) = decision.checked_add_months(chrono::Months::new(months))
        && doc.date > last
    {
        out.push(Notice::on(N::VacationAdoptionRequestLate, FieldError::new(
            f.adoption_decision_date.name(),
            format!(
                "Право на відпустку у зв'язку з усиновленням є, якщо заява надійшла не пізніше трьох місяців з дня набрання законної сили рішенням суду — до {} включно (ч. 2 ст. 18-1 Закону «Про відпустки»); наказ датовано {}: переконайтеся, що заяву подано вчасно",
                fmt_date(last),
                fmt_date(doc.date)
            ),
        )));
    }
    Ok(())
}

/// Warnings for the leave of ст. 16-2: no right on the card; a leave shorter than 14 days or a
/// second one in the calendar year (not dividing it is an interpretation, not a norm); more than 14
/// days in the calendar year of the start (counting by calendar year is the accepted reading, in
/// line with the practice of the Supreme Court).
fn veteran_warnings(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    s: &Subject<'_>,
    cal: &Calendar,
    start: NaiveDate,
    end: NaiveDate,
    out: &mut Vec<Notice>,
) -> Result<()> {
    let f = VacationHeader::F;
    let code = VacationKind::Veteran.code();
    let r = rights_of(ctx, &doc.org, s, start)?;
    let has_right = r.work_years.iter().any(|y| {
        y.from <= start
            && start <= y.to
            && y.kinds
                .iter()
                .any(|k| k.kind == code && k.entitled.is_positive())
    });
    if !has_right {
        out.push(Notice::on(N::VacationVeteranRightMissing, FieldError::new(
            f.vacation_kind.name(),
            "У картці працівника немає права на додаткову відпустку за ст. 16-2 Закону «Про відпустки» (учасник бойових дій, особа з інвалідністю внаслідок війни, постраждалий учасник Революції Гідності, реабілітований): додайте його в таблицю «Права на щорічні додаткові відпустки» з посвідченням у «Підставі»",
        )));
    }
    if end < start {
        return Ok(());
    }
    // Before ст. 16-2 there is no right, and the error of the document says so
    // (`validate_veteran`).
    let Some(max) = norms::keys::VETERAN_LEAVE_DAYS.on(ctx, start)? else {
        return Ok(());
    };
    let max = max.get();
    let year = start.year();
    let earlier: Vec<i64> = s
        .vacations
        .iter()
        .filter(|v| v.4 == code && v.2.year() == year)
        .map(|v| vacation_days(cal, v.2, v.3))
        .collect();
    let days = vacation_days(cal, start, end);
    // The division into parts rests on an interpretation (Мінсоцполітики 2016; Верховний Суд,
    // постанова від 05.09.2018 у справі № 750/9956/17, known in paraphrase only), not on a norm, so
    // it is a warning.
    if days < max || !earlier.is_empty() {
        out.push(Notice::on(N::VacationVeteranInParts, FieldError::new(
            f.end_date.name(),
            format!(
                "Відпустку за ст. 16-2 Закону «Про відпустки» Мінсоцполітики й Верховний Суд (постанова від 05.09.2018 у справі № 750/9956/17) вважають такою, що не ділиться на частини: у документі {days} к. дн.{}. Прямої заборони в Законі немає",
                if earlier.is_empty() {
                    String::new()
                } else {
                    format!(", і це не перша така відпустка в {year} році")
                }
            ),
        )));
    }
    let total = earlier.iter().sum::<i64>() + days;
    if total > max {
        out.push(Notice::on(N::VacationVeteranOverLimit, FieldError::new(
            f.end_date.name(),
            format!(
                "Додаткова відпустка окремим категоріям громадян — {max} календарних днів на рік (ст. 16-2 Закону «Про відпустки»; рік — календарний): у {year} році разом {total}"
            ),
        )));
    }
    Ok(())
}

/// The days of the employee's vacations whose kind satisfies `of_kind`, this document included,
/// counted by their dates in each calendar year the document touches: `(year, days)`. A leave over
/// 31.12 is split between the years. Every calendar day counts (ч. 2 ст. 5 Закону «Про відпустки»
/// excludes the holidays only from the annual vacations and the leave of ст. 19).
fn calendar_year_days(
    s: &Subject<'_>,
    start: NaiveDate,
    end: NaiveDate,
    of_kind: impl Fn(VacationKind) -> bool,
) -> Vec<(i32, i64)> {
    (start.year()..=end.year())
        .map(|year| {
            let (y_from, y_to) = (
                // saturate: calendar arithmetic on a date the program accepts
                // (kernel::MIN_YEAR…MAX_YEAR) cannot fail; the fallback is never taken
                NaiveDate::from_ymd_opt(year, 1, 1).unwrap_or(start),
                // saturate: calendar arithmetic on a date the program accepts
                // (kernel::MIN_YEAR…MAX_YEAR) cannot fail; the fallback is never taken
                kernel::dates::year_last_day(year).unwrap_or(end),
            );
            let in_year = |f: NaiveDate, t: NaiveDate| -> i64 {
                let (f, t) = (f.max(y_from), t.min(y_to));
                if t < f {
                    0
                } else {
                    i64::from(calendar_days(f, t))
                }
            };
            let total = s
                .vacations
                .iter()
                .filter(|v| VacationKind::parse(&v.4).is_some_and(&of_kind))
                .map(|v| in_year(v.2, v.3))
                .sum::<i64>()
                + in_year(start, end);
            (year, total)
        })
        .collect()
}

/// Warnings for the unpaid creative leave for creative activity (Умови № 45 п. 5 абз. 2). It is
/// granted only at the main place of work (п. 1 абз. 1): at a combined job this is a warning, since
/// the leave is unpaid. It is limited to 90 calendar days in a calendar year (п. 2 абз. 5, ред.
/// постанови КМУ від 23.02.2022 № 149, in force from 26.02.2022; parameter
/// `hr.creative_activity_leave_max_days`, with no value before that, so no limit then): exceeding
/// it is a warning, as for ч. 1 ст. 26 (unverified). The paid creative leave has its own limits and
/// is not added in.
fn creative_unpaid_warnings(
    ctx: &dyn engine::BoundedReads,
    emp: &Employee,
    s: &Subject<'_>,
    start: NaiveDate,
    end: NaiveDate,
    out: &mut Vec<Notice>,
) -> Result<()> {
    let f = VacationHeader::F;
    if !emp.is_main() {
        out.push(Notice::on(N::VacationCreativeNotMainPlace, FieldError::new(
            f.vacation_kind.name(),
            format!("Творча відпустка для провадження творчої діяльності надається лише за основним місцем роботи (п. 1 {CREATIVE_TERMS}): сумісникові оформіть відпустку без збереження заробітної плати за згодою сторін (ст. 26 Закону «Про відпустки») або на прохання працівника під час воєнного стану (ч. 3 ст. 12 Закону № 2136-IX)"),
        )));
    }
    for (year, total) in calendar_year_days(s, start, end, |k| k == VacationKind::CreativeUnpaid) {
        // Takes the limit in force on the last day of the leave in that year.
        let last = match kernel::dates::year_last_day(year) {
            Some(dec31) => dec31.min(end),
            None => end,
        };
        let Some(max) = norms::keys::CREATIVE_ACTIVITY_LEAVE_MAX_DAYS.on(ctx, last)? else {
            continue;
        };
        let max = max.get();
        if total > max {
            out.push(Notice::on(N::VacationCreativeOverLimit, FieldError::new(
                f.end_date.name(),
                format!(
                    "Творча відпустка для провадження творчої діяльності — не більше {max} к. дн. протягом одного календарного року (п. 2 Умов, затверджених постановою КМУ від 19.01.1998 № 45): у {year} році разом {total}"
                ),
            )));
        }
    }
    Ok(())
}

/// Warnings on the ground of the annual additional vacation (ч. 1 ст. 10 Закону «Про відпустки»): a
/// ground that is not a right of the card in force on the start; another alternative ground in the
/// same working year (any such ground when the card lacks the flag «*»; with the flag, only the
/// irregular working day alongside a ground of the Lists). These are only warnings: the days stay
/// within the right and the amounts do not change.
fn additional_ground_warnings(
    ctx: &dyn PostingReads,
    doc: &Document,
    emp: &Employee,
    r: &Rights,
    start: NaiveDate,
    out: &mut Vec<Notice>,
) -> Result<()> {
    let f = VacationHeader::F;
    let Some(ground) = doc.header.read(f.additional_ground)? else {
        return Ok(());
    };
    let item = ctx.catalog_item_opt(&emp.id)?;
    let in_force = match &item {
        Some(item) => vacation_right_rows(item)?.iter().any(|row| {
            row.kind == Some(ground.right())
                && row.days.is_some_and(|d| d.get() > 0)
                && row.from.is_none_or(|d| d <= start)
                && row.to.is_none_or(|d| d >= start)
        }),
        None => false,
    };
    if !in_force {
        out.push(Notice::on(N::VacationAdditionalGroundMissing, FieldError::new(
            f.additional_ground.name(),
            format!(
                "Підстави «{}» немає серед прав картки працівника, чинних на {}: додайте право в таблицю «Права на щорічні додаткові відпустки» або оберіть іншу підставу",
                ground.label(),
                fmt_date(start)
            ),
        )));
    }
    if !ground.right().is_alternative_ground() {
        return Ok(());
    }
    let several = match &item {
        Some(i) => crate::hr::model::catalogs::employee::several_grounds(i)?,
        None => false,
    };
    let Some(year) = r.current_work_year() else {
        return Ok(());
    };
    for (other, number) in additional_grounds_in(ctx, doc, emp, year.from, year.to)? {
        if other == ground || !other.right().is_alternative_ground() {
            continue;
        }
        // With «*», ст. 7 and п. 1 ч. 1 ст. 8 add up, while the irregular working day stays an
        // alternative.
        let irregular = |g: AdditionalGround| g == AdditionalGround::Irregular;
        if several && irregular(other) == irregular(ground) {
            continue;
        }
        out.push(Notice::on(N::VacationAdditionalOneGround, FieldError::new(
            f.additional_ground.name(),
            format!(
                "Щорічна додаткова відпустка за ст. 7 і ст. 8 надається за однією підставою, обраною працівником (ч. 1 ст. 10 Закону «Про відпустки»): за робочий рік {}–{} уже надано відпустку за підставою «{}» (документ № {number})",
                fmt_date(year.from),
                fmt_date(year.to),
                other.label()
            ),
        )));
        break;
    }
    Ok(())
}

/// The grounds and numbers of the posted annual additional vacations of the employee (without the
/// document) that start in `from..=to`.
fn additional_grounds_in(
    ctx: &dyn PostingReads,
    doc: &Document,
    emp: &Employee,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<(AdditionalGround, String)>> {
    let f = VacationHeader::F;
    let docs = ctx.all_documents(&DocFilter {
        org: Some(doc.org),
        types: Some(vec![doc.doc_type.clone()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    let mut out = Vec::new();
    for d in docs.iter().filter(|d| d.id != doc.id) {
        // A document of another employee, kind or year is not counted (a damaged value is the error
        // of its field).
        let (Some(e), Some(VacationKind::Additional), Some(s), Some(g)) = (
            d.header.read(f.employee)?,
            d.header.read(f.vacation_kind)?,
            d.header.read(f.start_date)?,
            d.header.read(f.additional_ground)?,
        ) else {
            continue;
        };
        if e.id() == emp.id && s >= from && s <= to {
            out.push((g, d.number.clone()));
        }
    }
    Ok(out)
}

/// Fills the default ground of the annual additional vacation: the longest right of the card in
/// force on the start among the grounds. It clears the ground of a vacation of another kind and
/// keeps a ground set by the accountant.
pub fn fill_additional_ground(ctx: &dyn engine::BoundedReads, doc: &mut Document) -> Result<()> {
    let f = VacationHeader::F;
    if doc.header.read(f.vacation_kind)? != Some(VacationKind::Additional) {
        doc.header.unset(f.additional_ground);
        return Ok(());
    }
    if !doc.header.blank_at(f.additional_ground) {
        return Ok(());
    }
    let (Some(eid), Some(start)) = (doc.header.read(f.employee)?, doc.header.read(f.start_date)?)
    else {
        return Ok(());
    };
    let Some(item) = ctx.catalog_item_opt(&eid.id())? else {
        return Ok(());
    };
    let mut best: Option<(i64, AdditionalGround)> = None;
    for row in vacation_right_rows(&item)? {
        let (Some(ground), Some(days)) = (row.kind.and_then(AdditionalGround::of_right), row.days)
        else {
            continue;
        };
        if row.from.is_some_and(|d| d > start) || row.to.is_some_and(|d| d < start) {
            continue;
        }
        if best.is_none_or(|(b, _)| days.get() > b) {
            best = Some((days.get(), ground));
        }
    }
    if let Some((_, ground)) = best {
        doc.header.write(f.additional_ground, ground);
    }
    Ok(())
}

/// Warnings for the additional Chornobyl leave: no right on the card; a leave shorter than the 16
/// calendar days or a second one in the calendar year (the ГУ ПФУ reimburse it from the budget when
/// it is granted «одразу 16 календарних днів без поділу на частини», which is an explanation, not a
/// norm); more than 16 days in the calendar year of the start (counting by calendar year is a
/// provisional decision).
fn chornobyl_warnings(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    s: &Subject<'_>,
    cal: &Calendar,
    start: NaiveDate,
    end: NaiveDate,
    out: &mut Vec<Notice>,
) -> Result<()> {
    let f = VacationHeader::F;
    let code = VacationKind::Chornobyl.code();
    let r = rights_of(ctx, &doc.org, s, start)?;
    let has_right = r.work_years.iter().any(|y| {
        y.from <= start
            && start <= y.to
            && y.kinds
                .iter()
                .any(|k| k.kind == code && k.entitled.is_positive())
    });
    if !has_right {
        out.push(Notice::on(N::VacationChornobylRightMissing, FieldError::new(
            f.vacation_kind.name(),
            "У картці працівника немає права на додаткову відпустку постраждалим від Чорнобильської катастрофи: додайте його в таблицю «Права на щорічні додаткові відпустки» (категорія 1 чи 2 або один з батьків дитини з інвалідністю — Закон № 796-XII)",
        )));
    }
    if end < start {
        return Ok(());
    }
    let max = norms::keys::CHORNOBYL_LEAVE_DAYS.on(ctx, start)?.get();
    let days = vacation_days(cal, start, end);
    let year = start.year();
    let earlier: Vec<i64> = s
        .vacations
        .iter()
        .filter(|v| v.4 == code && v.2.year() == year)
        .map(|v| vacation_days(cal, v.2, v.3))
        .collect();
    if days < max || !earlier.is_empty() {
        out.push(Notice::on(N::VacationChornobylInParts, FieldError::new(
            f.end_date.name(),
            format!(
                "Додаткову відпустку постраждалим від Чорнобильської катастрофи органи Пенсійного фонду відшкодовують з державного бюджету (Порядок № 936 п. 4 пп. 9), якщо її надано одразу на {max} календарних днів без поділу на частини (роз'яснення ГУ ПФУ, не норма): у документі {days} к. дн.{}. Відшкодування програма не оформлює — його обліковують вручну",
                if earlier.is_empty() {
                    String::new()
                } else {
                    format!(", і це не перша така відпустка в {year} році")
                }
            ),
        )));
    }
    let total = earlier.iter().sum::<i64>() + days;
    if total > max {
        out.push(Notice::on(N::VacationChornobylOverLimit, FieldError::new(
            f.end_date.name(),
            format!(
                "Додаткова відпустка постраждалим від Чорнобильської катастрофи — {max} календарних днів на рік (14 робочих днів, Закон № 796-XII; рік — календарний): у {year} році разом {total}"
            ),
        )));
    }
    Ok(())
}

/// Checks that the leave of ст. 19 stays within the right: the days of the calendar year of the
/// start (no more than 17 with several grounds, ч. 2 ст. 19) and the unused days of the earlier
/// calendar years, which accumulate.
fn validate_children(
    ctx: &dyn engine::BoundedReads,
    r: &Rights,
    start: NaiveDate,
    days: FractionalDays,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    // ч. 2 ст. 19: no limit for several grounds before 01.03.2003 («не діє»)
    let max17 = norms::keys::CHILDREN_LEAVE_MAX_TOTAL
        .on(ctx, start)?
        .map(|d| whole(d.get()));
    let years: Vec<&YearBalance> = r.children_years().filter(|y| y.from <= start).collect();
    let Some((year, earlier)) = years.split_last() else {
        return Ok(());
    };
    let code = VacationKind::Children.code();
    let children = |y: &YearBalance| y.kinds.iter().find(|k| k.kind == code).cloned();
    let k = children(year);
    let entitled = k
        .as_ref()
        .map(|k| k.accrued + k.opening - k.compensated)
        // saturate: an optional value that was not entered means none (0 / empty), as the
        // form shows it
        .unwrap_or_default();
    let entitled = match max17 {
        Some(max) => entitled.min_of(max),
        None => entitled,
    };
    // saturate: an optional value that was not entered means none (0 / empty), as the
    // form shows it
    let used = k.as_ref().map(|k| k.used).unwrap_or_default();
    let unused: FractionalDays = earlier
        .iter()
        .filter_map(|y| children(y))
        .map(|k| k.balance.positive_part())
        .sum();
    if (entitled + unused).is_zero() {
        return Ok(());
    }
    if used + days > entitled + unused {
        errors.push(FieldError::new(
            VacationHeader::F.end_date.name(),
            format!(
                "Відпустка працівникам, які мають дітей, — {} к. дн. за {} рік (ст. 19 Закону «Про відпустки», надається за календарний рік{}){}: уже надано {}, з цим документом {}",
                entitled.normalized(),
                year.from.year(),
                match max17 {
                    Some(max) => format!("; за кількох підстав — не більше {}", max.normalized()),
                    None => String::new(),
                },
                if unused.is_zero() {
                    String::new()
                } else {
                    format!(" і невикористані {} дн. попередніх років", unused.normalized())
                },
                used.normalized(),
                (used + days).normalized()
            ),
        ));
    }
    Ok(())
}

/// The additional vacation (ст. 7, 8) of the current working year: `(entitled, used, unused
/// days of the earlier working years)`.
fn additional_limit(r: &Rights) -> Option<(FractionalDays, FractionalDays, FractionalDays)> {
    let years: Vec<&YearBalance> = r.working_years().collect();
    let (last, earlier) = years.split_last()?;
    let code = VacationKind::Additional.code();
    let k = last.kinds.iter().find(|k| k.kind == code);
    let unused: FractionalDays = earlier
        .iter()
        .flat_map(|y| y.kinds.iter().filter(|k| k.kind == code))
        .map(|k| k.balance.positive_part())
        .sum();
    Some((
        // saturate: an optional value that was not entered means none (0 / empty), as the
        // form shows it
        k.map(|k| k.entitled).unwrap_or_default(),
        // saturate: an optional value that was not entered means none (0 / empty), as the
        // form shows it
        k.map(|k| k.used).unwrap_or_default(),
        unused,
    ))
}

/// Warnings of a vacation by the rights: ст. 19 without grounds, unpaid leave above the limits.
pub fn vacation_warnings(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Notice>> {
    let f = VacationHeader::F;
    let mut out = Vec::new();
    let (Some(start), Some(end), Some(eid)) = (
        doc.header.read(f.start_date)?,
        doc.header.read(f.end_date)?,
        doc.header.read(f.employee)?,
    ) else {
        return Ok(out);
    };
    // A blank kind gets no warnings.
    let Some(kind) = doc.header.read(f.vacation_kind)? else {
        return Ok(out);
    };
    let Ok(emp) = Employee::load(ctx, &eid.id()) else {
        return Ok(out);
    };
    let tl = Timeline::load(ctx, &doc.org, &emp)?;
    let s = Subject::load(ctx, &doc.org, &emp, &tl, Some(AnyDocRef(doc.id)), start)?;
    let cal = Calendar::load(ctx)?;
    match kind {
        VacationKind::Children => {
            // A right of any calendar year up to the start counts, or the unused days of one.
            let r = rights_of(ctx, &doc.org, &s, start)?;
            if !r
                .children_years()
                .filter(|y| y.from <= start)
                .flat_map(|y| y.kinds.iter())
                .any(|k| {
                    k.kind == VacationKind::Children.code() && (k.accrued + k.opening).is_positive()
                })
            {
                out.push(Notice::on(N::VacationChildrenRightMissing, FieldError::new(
                    f.vacation_kind.name(),
                    "У картці фізичної особи немає підстави ст. 19 Закону «Про відпустки» (двоє і більше дітей до 15 років, дитина з інвалідністю тощо) і в картці працівника немає права «Працівникам, які мають дітей»",
                )));
            }
        }
        VacationKind::Additional => {
            let r = rights_of(ctx, &doc.org, &s, start)?;
            if additional_limit(&r).is_none_or(|(e, _, earlier)| (e + earlier).is_zero()) {
                out.push(Notice::on(N::VacationAdditionalRightMissing, FieldError::new(
                    f.vacation_kind.name(),
                    "У картці працівника немає права на щорічну додаткову відпустку (ст. 7 — за роботу зі шкідливими і важкими умовами, ст. 8 — за особливий характер праці, зокрема ненормований робочий день): додайте право в таблицю «Права на щорічні додаткові відпустки»",
                )));
            }
            additional_ground_warnings(ctx, doc, &emp, &r, start, &mut out)?;
        }
        VacationKind::Unpaid => {
            // «не більше 30 календарних днів на рік» (ч. 1 ст. 26 Закону «Про відпустки») means a
            // calendar year: the Law says «робочий рік» where it means that (ст. 6, 9–12, the
            // annual vacations only). The days are taken by their dates, so a leave over 31.12 is
            // split between the years.
            let max = norms::keys::UNPAID_AGREEMENT_MAX_DAYS.on(ctx, start)?.get();
            for (year, total) in
                calendar_year_days(&s, start, end, VacationKind::is_unpaid_by_agreement)
            {
                if total > max {
                    // Under martial law a longer leave at the request of the employee is lawful
                    // (ч. 3 ст. 26; ч. 3 ст. 12 Закону № 2136-IX), so the hint names the kind that
                    // the order and П-5 use for that norm.
                    let message = if cal.is_martial(start) {
                        format!(
                            "Відпустка без збереження заробітної плати за згодою сторін — до {max} к. дн. на календарний рік (ч. 1 ст. 26 Закону «Про відпустки»): у {year} році разом {total}. Під час воєнного стану понад цей строк її надають на прохання працівника без обмеження (ч. 3 ст. 26; ч. 3 ст. 12 Закону № 2136-IX) — оберіть вид «Без збереження заробітної плати на прохання працівника під час воєнного стану», і наказ назве її за цією нормою"
                        )
                    } else {
                        format!(
                            "Відпустка без збереження заробітної плати за згодою сторін — не більше {max} к. дн. на календарний рік (ч. 1 ст. 26 Закону «Про відпустки»): у {year} році разом {total}"
                        )
                    };
                    out.push(Notice::on(
                        N::VacationUnpaidAgreementOverLimit,
                        FieldError::new(f.end_date.name(), message),
                    ));
                }
            }
        }
        VacationKind::UnpaidMartialIdp => {
            let Some(max) = norms::keys::UNPAID_LEAVE_MARTIAL_MAX_DAYS.on(ctx, start)? else {
                out.push(Notice::on(N::VacationUnpaidIdpNotInForce, FieldError::new(
                    f.vacation_kind.name(),
                    format!(
                        "Відпустка без збереження заробітної плати працівнику, який виїхав за кордон або має статус ВПО (ч. 4 ст. 12 Закону № 2136-IX), на {} не діє: такої підстави ще не було",
                        fmt_date(start)
                    ),
                )));
                return Ok(out);
            };
            let max = max.get();
            let before = s
                .vacations
                .iter()
                .filter(|v| v.4 == VacationKind::UnpaidMartialIdp.code())
                .map(|v| i64::from(calendar_days(v.2, v.3)))
                .sum::<i64>();
            let total = before + i64::from(calendar_days(start, end));
            if total > max {
                out.push(Notice::on(N::VacationUnpaidIdpOverLimit, FieldError::new(
                    f.end_date.name(),
                    format!("Відпустка без збереження заробітної плати працівнику, який виїхав за кордон або має статус ВПО, — до {max} к. дн. (ч. 4 ст. 12 Закону № 2136-IX): разом {total}"),
                )));
            }
        }
        VacationKind::Chornobyl => chornobyl_warnings(ctx, doc, &s, &cal, start, end, &mut out)?,
        VacationKind::Veteran => veteran_warnings(ctx, doc, &s, &cal, start, end, &mut out)?,
        VacationKind::CreativeUnpaid => {
            creative_unpaid_warnings(ctx, &emp, &s, start, end, &mut out)?
        }
        // There are no limits of the rights to warn about: ст. 25 and the others apply by law or by
        // the ground; a leave at the request of the employee under martial law falls under ч. 3
        // ст. 12 Закону № 2136-IX; a paid creative leave at a combined job is an error
        // (`validate_vacation`), and its limits in months are not checked.
        VacationKind::Adoption => adoption_warnings(ctx, doc, &mut out)?,
        // For ст. 19-1 the terms are errors (`validate_birth`); a leave already granted to another
        // person is a warning.
        VacationKind::Birth => birth_warnings(ctx, doc, eid.id(), &mut out)?,
        VacationKind::Annual
        | VacationKind::Study
        | VacationKind::UnpaidMandatory
        | VacationKind::Childcare
        | VacationKind::Childcare6
        | VacationKind::Creative
        | VacationKind::UnpaidStudy
        | VacationKind::UnpaidMartial
        | VacationKind::UnpaidOther => {}
    }
    Ok(out)
}

/// The working years a vacation covers (header `workYearFrom` / `workYearTo` and `parts`).
pub fn fill_vacation_parts(ctx: &dyn engine::BoundedReads, doc: &mut Document) -> Result<()> {
    let f = VacationHeader::F;
    let parts = VacationTables::F.parts;
    doc.header.unset(f.work_year_from);
    doc.header.unset(f.work_year_to);
    doc.tables.insert(parts.name().into(), Vec::new());
    let Some(kind) = doc
        .header
        .read(f.vacation_kind)?
        .map(VacationKind::code)
        .filter(|k| BALANCE_KINDS.iter().any(|b| b.0 == *k))
    else {
        return Ok(());
    };
    let (Some(start), Some(end), Some(eid)) = (
        doc.header.read(f.start_date)?,
        doc.header.read(f.end_date)?,
        doc.header.read(f.employee)?,
    ) else {
        return Ok(());
    };
    if end < start {
        return Ok(());
    }
    let Ok(emp) = Employee::load(ctx, &eid.id()) else {
        return Ok(());
    };
    let tl = Timeline::load(ctx, &doc.org, &emp)?;
    let mut s = Subject::load(ctx, &doc.org, &emp, &tl, Some(AnyDocRef(doc.id)), end)?;
    s.vacations
        .push((doc.id, doc.number.clone(), start, end, kind.to_string()));
    let r = rights_of(ctx, &doc.org, &s, end)?;
    let mine: Vec<_> = r.parts.iter().filter(|p| p.0 == doc.id).collect();
    if let (Some(first), Some(last)) = (mine.first(), mine.last()) {
        doc.header.write(f.work_year_from, first.2);
        doc.header.write(f.work_year_to, last.3);
    }
    let p = VacationPartRow::F;
    let rows = mine
        .iter()
        .map(|part| {
            let mut row = Row::new();
            row.write(p.kind, part.1.clone());
            row.write(p.work_year_from, part.2);
            row.write(p.work_year_to, part.3);
            row.write(p.days, part.4.normalized());
            row
        })
        .collect();
    doc.tables.insert(parts.name().into(), rows);
    Ok(())
}

/// Movements of a posted vacation: `hr.vacation_days` (−) by working years.
pub fn post_vacation(ctx: &dyn PostingReads, doc: &Document, set: &mut MovementSet) -> Result<()> {
    if ctx.app().register_def(VACATION_DAYS).is_err() {
        return Ok(());
    }
    let p = VacationPartRow::F;
    for r in doc.rows(VacationTables::F.parts.name()) {
        let (Some(from), days) = (r.read(p.work_year_from)?, r.read(p.days)?) else {
            continue;
        };
        // The days of the part as the register stores them (a quantity, scale 3; zero when blank).
        // saturate: an optional value not entered: none (0 / empty) is its meaning, as the form
        // shows it
        let days = FractionalDays::from_qty(days.unwrap_or_default().to_qty());
        if !days.is_positive() {
            continue;
        }
        set.movement(
            VacationDaysMove {
                employee: doc.header.read_req(VacationHeader::F.employee)?,
                // saturate: a blank value means it was not entered (none / 0 / empty), as the form
                // shows it
                kind: r.read(p.kind)?.unwrap_or_default(),
                work_year: from,
                days,
            }
            .expense(),
        );
    }
    Ok(())
}
