//! Additional rules of the dismissal order (КЗпП у ред. від 23.10.2026,
//! zakon.rada.gov.ua/laws/show/322-08):
//! * ст. 40 ч. 3: no dismissal on the employer's initiative during temporary disability (except
//!   пп. 5, 13 ч. 1) or a vacation (except п. 13); ст. 5 Закону № 2136-IX: under martial law it is
//!   allowed except during maternity leave and leave to care for a child up to 3, and the date of
//!   dismissal is the first working day after the disability or vacation (an error with that date
//!   if the dismissal date falls inside them);
//! * ст. 184 ч. 3, ст. 186-1: no dismissal on the employer's initiative of a pregnant woman, a
//!   woman with a child under 3 (under 6 on the leave of ч. 6 ст. 179), a single mother with a
//!   child under 14 or a child with a disability, and of a father who raises the child without the
//!   mother, except on the full liquidation of the employer. Закон № 2136-IX does not suspend
//!   ст. 184 (ч. 3 ст. 1), so it applies under martial law too.

use chrono::{Days, NaiveDate};
use engine::notice::Notice;
use engine::prelude::*;

use crate::hr::rules::notices::HrDocNotice as N;
use engine::typed::{AnyDocRef, DocDraft, Ref, TypedRow};

use super::{Dismissal, DismissalBasis, DismissalHeader};
use crate::domain::text::fmt_date;
use crate::hr::documents::vacation::Vacation;
use crate::hr::model::calendar::Calendar;
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::queries::employment::{AbsenceKind, Absences};

/// The employee's guarantee of ч. 3 ст. 184 КЗпП (and ст. 186-1) on a date, from the person card
/// (sex, children, the social tax benefit «одинока мати / батько» as the mark of a single parent)
/// and the posted maternity and child care leaves. Returns the text of the reason, or `None` if no
/// guarantee is known.
fn art184_guarantee(
    ctx: &dyn PostingReads,
    doc: &Document,
    emp: &Employee,
    date: NaiveDate,
) -> Result<Option<String>> {
    let info = crate::hr::model::person::PersonInfo::of(ctx, emp)?;
    let absences = Absences::load(ctx, &doc.org, Some(AnyDocRef(doc.id)))?;
    let leave = absences.of(&emp.id).find(|a| {
        a.from <= date
            && date <= a.to
            && matches!(a.kind, AbsenceKind::Maternity | AbsenceKind::ChildCare)
    });
    // Takes the ages from the norms on the date: a child with a disability is a child
    // (`hr.child_age`, ст. 1 Закону «Про охорону дитинства»); a woman with a child under 3
    // (`hr.guarantee_child_age`); a single parent with a child under 14
    // (`hr.guarantee_single_parent_child_age`).
    use crate::hr::model::norms::keys;
    let (child, young, single_age) = if info.children.is_empty() {
        (0, 0, 0)
    } else {
        (
            keys::CHILD_AGE.on(ctx, date)?,
            keys::GUARANTEE_CHILD_AGE.on(ctx, date)?,
            keys::GUARANTEE_SINGLE_PARENT_CHILD_AGE.on(ctx, date)?,
        )
    };
    let under = |years: u32, disabled_too: bool| {
        info.children.iter().any(|c| {
            (disabled_too
                && c.disabled
                && crate::hr::model::person::younger_than(c.birth, date, child))
                || kernel::dates::checked_add_years(c.birth, years)
                    .is_some_and(|until| date < until)
        })
    };
    let single = info
        .psp_benefits
        .iter()
        .any(|b| b.kind == "SINGLE_PARENT" && b.from <= date && b.to.is_none_or(|t| date <= t));
    let reason = if let Some(a) = leave.filter(|a| a.kind == AbsenceKind::Maternity) {
        Some(format!(
            "вагітна працівниця (відпустка у зв'язку з вагітністю та пологами {})",
            a.number
        ))
    } else if let Some(a) = leave {
        Some(format!(
            "працівниця у відпустці для догляду за дитиною {} (до шести років — ч. 6 ст. 179 КЗпП)",
            a.number
        ))
    } else if info.female() && under(young, false) {
        Some("працівниця має дитину віком до трьох років".to_string())
    } else if info.female() && single && under(single_age, true) {
        Some(
            "одинока мати, яка має дитину віком до чотирнадцяти років або дитину з інвалідністю"
                .to_string(),
        )
    } else if !info.female() && single && under(single_age, true) {
        Some(
            "батько, який виховує дитину без матері (ст. 186-1 КЗпП): дитина до чотирнадцяти років або з інвалідністю"
                .to_string(),
        )
    } else {
        None
    };
    Ok(reason)
}

/// ч. 3 ст. 184 КЗпП on liquidation (basis `ART40_P1_LIQUIDATION`, п. 1 ст. 40): a protected
/// employee may be dismissed «у випадках повної ліквідації … з обов'язковим працевлаштуванням», so
/// this is a warning about the job placement. A reduction (`ART40_P1`) and the other grounds on the
/// employer's initiative are an error ([`validate_dismissal`]).
pub fn dismissal_warnings(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Notice>> {
    let f = DismissalHeader::F;
    let mut out = Vec::new();
    let (Some(e), Some(date)) = (
        doc.header.read(f.employee)?,
        doc.header.read(f.dismissal_date)?,
    ) else {
        return Ok(out);
    };
    if doc.header.read(f.basis_code)? != Some(DismissalBasis::Art40P1Liquidation) {
        return Ok(out);
    }
    let Ok(emp) = Employee::load(ctx, &e.id()) else {
        return Ok(out);
    };
    if let Some(reason) = art184_guarantee(ctx, doc, &emp, date)? {
        out.push(Notice::on(N::DismissalLiquidationEmployment, FieldError::new(
            f.dismissal_date.name(),
            format!(
                "{}: у разі повної ліквідації підприємства звільнення допускається лише з обов'язковим працевлаштуванням (ч. 3 ст. 184 КЗпП)",
                upper_first(&reason)
            ),
        )));
    }
    Ok(out)
}

fn upper_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// Validates a dismissal on the employer's initiative: on a day of temporary disability or vacation
/// of the employee (ч. 3 ст. 40 КЗпП and ст. 5 Закону № 2136-IX), and against the guarantees of
/// women with children and single parents (ч. 3 ст. 184, ст. 186-1 КЗпП).
pub fn validate_dismissal(
    ctx: &dyn engine::PostingReads,
    doc: &DocDraft<Dismissal>,
    emp: &Employee,
    date: NaiveDate,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let field = DismissalHeader::F.dismissal_date.name();
    let Some(basis) = doc.header.basis_code.filter(|b| b.employer_initiative()) else {
        return Ok(());
    };
    let doc = &doc.doc;
    // ч. 3 ст. 184 КЗпП: «крім випадків повної ліквідації», so a reduction under п. 1 ст. 40 that
    // is not a liquidation is no exception.
    if basis != DismissalBasis::Art40P1Liquidation
        && let Some(reason) = art184_guarantee(ctx, doc, emp, date)?
    {
        errors.push(FieldError::new(
            field,
            format!(
                "Звільнення з ініціативи роботодавця не допускається: {} (ч. 3 ст. 184 КЗпП{}){}",
                reason,
                if reason.starts_with("батько") {
                    ", ст. 186-1 КЗпП"
                } else {
                    ""
                },
                if basis == DismissalBasis::Art40P1 {
                    "; скорочення чисельності або штату — не виняток, звільнення можливе лише в разі повної ліквідації підприємства (підстава «п. 1 ст. 40 КЗпП — ліквідація»)"
                } else {
                    ""
                }
            ),
        ));
        // The leave of ч. 3 ст. 40 is reported too, so that all the reasons show at once.
    }
    let cal = Calendar::load(ctx)?;
    let absences = Absences::load(ctx, &doc.org, Some(AnyDocRef(doc.id)))?;
    // ч. 3 ст. 40 КЗпП: «в період його тимчасової непрацездатності (крім звільнення за пунктом 5
    // цієї статті)», so a dismissal for a long disability is made during it.
    let Some(a) = absences.of(&emp.id).find(|a| {
        a.from <= date
            && date <= a.to
            && !matches!(a.kind, AbsenceKind::AveragePaid)
            && !(a.kind == AbsenceKind::Sick && basis.allowed_during_disability())
    }) else {
        return Ok(());
    };
    // ст. 5 Закону № 2136-IX protects maternity leave and child care up to three years only
    let protected = match a.kind {
        AbsenceKind::Maternity => true,
        AbsenceKind::ChildCare => {
            // A child care is a vacation (`employment::absence_of`); a malformed kind is not «до 6
            // років», as an unknown text before.
            ctx.load_draft(Ref::<Vacation>::new(a.doc))?
                .header
                .vacation_kind
                != Some(crate::hr::documents::vacation::VacationKind::Childcare6)
        }
        AbsenceKind::PaidVacation
        | AbsenceKind::UnpaidVacation
        | AbsenceKind::UnpaidMandatory
        | AbsenceKind::Sick
        | AbsenceKind::Suspension
        | AbsenceKind::Mobilization
        | AbsenceKind::MilitaryAverage
        | AbsenceKind::AveragePaid => false,
    };
    if cal.is_martial(date) && !protected {
        // ч. 1 ст. 5 Закону № 2136-IX allows it during temporary disability or a vacation «із
        // зазначенням дати звільнення, яка є першим робочим днем, наступним за днем закінчення
        // тимчасової непрацездатності … або першим робочим днем після закінчення відпустки», so the
        // dismissal date itself cannot fall inside them.
        if !disability_or_vacation(a.kind) {
            return Ok(());
        }
        let first = first_working_day_after(&cal, &absences, &emp.id, a.to);
        errors.push(FieldError::new(
            field,
            format!(
                "Під час воєнного стану звільнення з ініціативи роботодавця в період: {} {} ({}) допускається лише з датою — першим робочим днем після його закінчення: {} (ч. 1 ст. 5 Закону № 2136-IX)",
                a.kind.label(),
                a.number,
                a.period_text(),
                fmt_date(first)
            ),
        ));
        return Ok(());
    }
    errors.push(FieldError::new(
        field,
        format!(
            "Звільнення з ініціативи роботодавця {} не допускається: триває {} {} ({}) — ч. 3 ст. 40 КЗпП{}",
            fmt_date(date),
            a.kind.label(),
            a.number,
            a.period_text(),
            if cal.is_martial(date) {
                "; під час воєнного стану звільнення дозволено, крім відпусток у зв'язку з вагітністю та пологами і для догляду за дитиною до трьох років (ст. 5 Закону № 2136-IX)"
            } else {
                ""
            }
        ),
    ));
    Ok(())
}

/// Temporary disability or a vacation (ч. 3 ст. 40 КЗпП, ч. 1 ст. 5 Закону № 2136-IX).
fn disability_or_vacation(kind: AbsenceKind) -> bool {
    matches!(
        kind,
        AbsenceKind::Sick
            | AbsenceKind::PaidVacation
            | AbsenceKind::UnpaidVacation
            | AbsenceKind::UnpaidMandatory
            | AbsenceKind::ChildCare
    )
}

/// The first working day after `end` that is not inside a further temporary disability or
/// vacation of the employee (a sick leave right after a vacation moves the date on).
fn first_working_day_after(
    cal: &Calendar,
    absences: &Absences,
    employee: &Id,
    end: NaiveDate,
) -> NaiveDate {
    let mut d = end + Days::new(1);
    for _ in 0..3660 {
        if let Some(next) = absences
            .of(employee)
            .find(|a| disability_or_vacation(a.kind) && a.from <= d && d <= a.to)
        {
            d = next.to + Days::new(1);
        } else if !cal.is_working_day(d) {
            d = d + Days::new(1);
        } else {
            break;
        }
    }
    d
}
