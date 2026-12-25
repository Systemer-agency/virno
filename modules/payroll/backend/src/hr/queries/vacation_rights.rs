//! Vacation rights, working years and balances by the register `hr.vacation_days`
//! ([`crate::hr::registers::hr_vacation_days`]) and the opening balances of the document
//! `hr.vacation_opening`; the documents check and post against them in
//! [`crate::hr::documents::vacation::rights`] and [`crate::hr::documents::dismissal::rights`].
//!
//! Norms (Закон «Про відпустки» № 504/96-ВР, zakon.rada.gov.ua/laws/show/504/96-вр):
//! * ст. 6: the annual main vacation is 24 calendar days for a working year (ч. 1); 30 for persons
//!   with disabilities of groups I–II and 26 for group III (ч. 7); 31 for persons under 18 (ч. 8);
//!   a collective agreement may give more (`employee.annualDays`);
//! * ст. 9: the tenure for the annual vacation; the time not counted shifts the end of the working
//!   year: leave to care for a child (ст. 18, 25 п. 3), suspension of the contract (ст. 13 Закону
//!   № 2136-IX) and mobilization (п. 2 ч. 1 ст. 9 у ред. Закону № 2352-IX, чинний з 19.07.2022:
//!   military service under a call-up with the job kept is excluded), unpaid leave outside ст. 25,
//!   26 (`UNPAID_OTHER`, п. 4 ч. 1 ст. 9: not counted at all), leave without pay by agreement,
//!   which under ч. 4 ст. 26 (ред. Закону № 3494-IX, чинний з 24.12.2023) is not counted at all,
//!   and before that only above 15 days of the working year (parameter
//!   `hr.vacation_unpaid_counted_days`, applied by the date of each day); also ч. 3 (ред. Закону
//!   № 3494-IX), ч. 4 ст. 12 Закону № 2136-IX;
//! * ст. 19: 10 calendar days for employees with children, and not more than 17 with several
//!   grounds of the article (ч. 2). The accepted method: the leave is granted for a **calendar
//!   year**, in full regardless of the time worked; the unused days of all the years accumulate and
//!   are compensated on dismissal (ч. 1 ст. 24). The Law ties the working year to the annual
//!   vacations only (ч. 1 ст. 6, ст. 10), and the leave of ст. 19 is a social one (ст. 4 п. 4)
//!   granted «щорічно»; Держпраці (Південно-Східне управління, 06.10.2025): «Період часу, за який
//!   надається відпустка, – календарний рік, а не робочий рік… Право на таку відпустку повної
//!   тривалості … виникає незалежно від відпрацьованого часу, з 01 січня нового року». The periods
//!   of ст. 19 are the calendar years of the employment ([`children_years`]), the year of the hire
//!   counted from the hire date; a year whose days of employment are all excluded (child care,
//!   suspension, mobilization, unpaid leave outside ст. 25, 26) earns nothing, just as such time
//!   earns no working year;
//! * the additional Chornobyl leave (Закон № 796-XII п. 22 ч. 1 ст. 20, п. 1 ч. 1 ст. 21, п. 3 ч. 3
//!   ст. 30: «14 робочих днів на рік»; Закон «Про відпустки» ч. 1 ст. 5: in calendar days; Порядок
//!   № 936 п. 4 пп. 9: «14 робочих днів (16 календарних днів)», parameter
//!   `hr.chornobyl_leave_days`): by a provisional decision it is granted for a **calendar year**
//!   (the law says only «на рік»; Мінсоцполітики, 2019, and the ГУ ПФУ say the calendar year), in
//!   full regardless of the time worked; the unused days are not carried to the next year and are
//!   not compensated on dismissal (ст. 24 ч. 1 does not name it);
//! * ст. 7, 8, ч. 1 ст. 10: the annual additional vacation is «за однією підставою, обраною
//!   працівником»: the rights of ст. 7, п. 1 і п. 2 ч. 1 ст. 8 in a working year give one right,
//!   the longest one until the employee chooses (unverified); with the card flag «*» (постанова КМУ
//!   № 1290 п. 1 абз. 4) ст. 7 and п. 1 ч. 1 ст. 8 add up; the collective agreement and the other
//!   additional vacations of the law are granted on top of it;
//! * ст. 16-2 (учасники бойових дій та ін.): 14 calendar days «на рік» (parameter
//!   `hr.veteran_leave_days`), not an annual vacation (розділ III). By the court practice
//!   (Верховний Суд, постанова від 31.10.2022 у справі № 241/2229/20) it is given for a calendar
//!   year, in full, is not carried over (the text «на рік»; ст. 11, 12 do not cover it) and is not
//!   compensated (ч. 3 ст. 2, ч. 1 ст. 24);
//! * ст. 24: compensation of all unused days on dismissal;
//! * ч. 1 ст. 12 Закону № 2136-IX: under martial law the employer may limit the annual main
//!   vacation to 24 calendar days (policy `hr.martialAnnualCap`); Рішення КСУ від 19.05.2026
//!   № 3-р/2026: the deferral of the rest is unconstitutional for minors and persons with
//!   disabilities, so the limit does not apply to their statutory duration.
//!
//! Accrued days of an incomplete year: `days × (counted − H counted) / (K − H year)`, rounded by
//! the policy `hr.vacationDaysRounding` (arithmetic by default; rounding up is a benefit the
//! employer may adopt). `K` is the number of calendar days of the working year itself (365, or 366
//! with 29 February), so that a full year gives exactly the full duration (ст. 6 ч. 1). `H` is the
//! holidays and non-working days of ст. 73 КЗпП, which are not counted in the duration of a
//! vacation (ст. 5 ч. 2 Закону «Про відпустки») and so are left out of both the days worked and the
//! divisor. Under martial law ст. 5 ч. 2 does not apply (ст. 6 ч. 6 Закону № 2136-IX): the holidays
//! of the dated norm `martial_law` ([`Calendar`]) are none, and the divisor is 365 / 366. Used days
//! are allocated FIFO over the working years of the same kind; the part above the balance is an
//! advance of the current year.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{Datelike, Days, NaiveDate};
use engine::prelude::*;
use engine::typed::{AnyDocRef, FieldEnum, RegisterRecord, TypedRow};
use kernel::FractionalDays;
use schemars::JsonSchema;
use serde::Serialize;

use crate::domain::count::Tally;
use crate::hr::documents::vacation::{VacationHeader, VacationKind};
use crate::hr::model::calendar::{Calendar, calendar_days, days};
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::model::catalogs::employee::{
    AlternativeRight, VACATION_RIGHTS, VacationRightKind, VacationRightRow, additional_year_days,
    several_grounds,
};
use crate::hr::model::norms;
use crate::hr::model::person::{PersonInfo, younger_than};
use crate::hr::model::policy::{HrPolicy, VacationDaysRounding};
use crate::hr::queries::employment::{AbsenceKind, Absences, Timeline, doc_types};
use crate::hr::registers::hr_vacation_days::{VACATION_DAYS, VacationDaysMove};

/// A kind of balance: a vacation kind that is earned for a working year (for ст. 19, a calendar
/// year).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum BalanceKind {
    #[value(code = "ANNUAL", label = "Щорічна основна")]
    Annual,
    #[value(code = "ADDITIONAL", label = "Щорічна додаткова")]
    Additional,
    #[value(code = "CHILDREN", label = "Працівникам, які мають дітей")]
    Children,
    #[value(code = "CHORNOBYL", label = "Додаткова (ЧАЕС)")]
    Chornobyl,
    /// ст. 16-2: as the Chornobyl leave.
    #[value(code = "VETERAN", label = "Додаткова (ст. 16-2)")]
    Veteran,
}

impl BalanceKind {
    /// Earned for a calendar year, not for a working year: ст. 19, the Chornobyl leave
    /// and the leave of ст. 16-2 (the module notes; temporarily).
    pub fn by_calendar_year(self) -> bool {
        match self {
            BalanceKind::Children | BalanceKind::Chornobyl | BalanceKind::Veteran => true,
            BalanceKind::Annual | BalanceKind::Additional => false,
        }
    }

    /// Whether the unused days pass to the next years and are compensated on dismissal (ст. 24 ч. 1
    /// Закону «Про відпустки»: the annual vacations and the leave of ст. 19). The Chornobyl leave
    /// and the leave of ст. 16-2 are «на рік», so they do neither (a provisional decision; ч. 3
    /// ст. 2).
    pub fn accumulates(self) -> bool {
        match self {
            BalanceKind::Annual | BalanceKind::Additional | BalanceKind::Children => true,
            BalanceKind::Chornobyl | BalanceKind::Veteran => false,
        }
    }
}

/// Whether the balance of a kind code accumulates ([`BalanceKind::accumulates`]); the balance of an
/// unknown code does.
pub fn kind_accumulates(kind: &str) -> bool {
    BalanceKind::parse(kind).is_none_or(BalanceKind::accumulates)
}

/// Whether a kind code is earned for a calendar year ([`BalanceKind::by_calendar_year`]).
fn kind_by_calendar_year(kind: &str) -> bool {
    BalanceKind::parse(kind).is_some_and(BalanceKind::by_calendar_year)
}

/// Kinds of balances: the values of [`BalanceKind`], in its order.
pub const BALANCE_KINDS: &[(&str, &str)] = BalanceKind::OPTIONS;

pub(crate) fn kind_label(kind: &str) -> &'static str {
    // saturate: an optional value that was not entered means none (0 / empty), as the form shows it
    BalanceKind::parse(kind).map_or("Відпустка", BalanceKind::label)
}

/// The balance kind of a right in `employee.vacationRights` (a blank or unknown kind counts as an
/// additional vacation).
fn right_kind(kind: Option<VacationRightKind>) -> BalanceKind {
    match kind {
        Some(VacationRightKind::Children) => BalanceKind::Children,
        Some(
            VacationRightKind::Chornobyl1
            | VacationRightKind::Chornobyl2
            | VacationRightKind::ChornobylParent,
        ) => BalanceKind::Chornobyl,
        Some(VacationRightKind::Veteran) => BalanceKind::Veteran,
        // ст. 7, 8 (one ground of them, ч. 1 ст. 10), the collective agreement and the others are
        // additional vacations
        Some(
            VacationRightKind::AdditionalHazard
            | VacationRightKind::AdditionalSpecial
            | VacationRightKind::AdditionalIrregular
            | VacationRightKind::Collective
            | VacationRightKind::Other,
        )
        | None => BalanceKind::Additional,
    }
}

/// A right row of the card, read once: a blank field counts as none (blank days as 0); a damaged
/// one is an error of its field.
struct RightRow {
    kind: Option<VacationRightKind>,
    /// The days a year.
    days: i64,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
}

impl RightRow {
    fn of(r: &Row) -> Result<Self> {
        let f = VacationRightRow::F;
        Ok(RightRow {
            kind: r.read(f.kind)?,
            // saturate: blank days mean none (0), as the form shows it
            days: r.read(f.days)?.map_or(0, kernel::Days::get),
            from: r.read(f.from)?,
            to: r.read(f.to)?,
        })
    }

    /// The balance kind of the row.
    fn balance(&self) -> BalanceKind {
        right_kind(self.kind)
    }
}

/// Whether this is an unpaid leave by agreement, whose days beyond the counted part shift the
/// working year.
fn unpaid_by_agreement(kind: &str) -> bool {
    match VacationKind::parse(kind) {
        Some(
            VacationKind::Unpaid | VacationKind::UnpaidMartial | VacationKind::UnpaidMartialIdp,
        ) => true,
        Some(
            VacationKind::Annual
            | VacationKind::Additional
            | VacationKind::Children
            | VacationKind::Study
            | VacationKind::UnpaidMandatory
            | VacationKind::Childcare
            | VacationKind::Childcare6
            | VacationKind::Chornobyl
            | VacationKind::Veteran
            | VacationKind::Birth
            | VacationKind::Adoption
            | VacationKind::Creative
            | VacationKind::CreativeUnpaid
            | VacationKind::UnpaidStudy
            | VacationKind::UnpaidOther,
        )
        | None => false,
    }
}

/// Unpaid leaves outside ст. 25 and 26 (`UNPAID_OTHER`, «на період припинення робіт», табель БЗ,
/// 19): п. 4 ч. 1 ст. 9 Закону «Про відпустки» counts time without pay only «у порядку, визначеному
/// статтями 25 і 26», and the list of ч. 1 ст. 9 is closed, so none of their days is counted on any
/// date, like the days of a suspension. The same applies to the creative leave for creative
/// activity without pay (Умови № 45 п. 5 абз. 2): it falls under neither ст. 25 nor 26, and the
/// same closed list applies (unverified: no norm counts it either).
fn unpaid_not_counted_at_all(kind: &str) -> bool {
    match VacationKind::parse(kind) {
        Some(VacationKind::UnpaidOther | VacationKind::CreativeUnpaid) => true,
        Some(
            VacationKind::Annual
            | VacationKind::Additional
            | VacationKind::Children
            | VacationKind::Study
            | VacationKind::Unpaid
            | VacationKind::UnpaidMandatory
            | VacationKind::Childcare
            | VacationKind::Childcare6
            | VacationKind::Chornobyl
            | VacationKind::Veteran
            | VacationKind::Birth
            | VacationKind::Adoption
            | VacationKind::Creative
            | VacationKind::UnpaidStudy
            | VacationKind::UnpaidMartial
            | VacationKind::UnpaidMartialIdp,
        )
        | None => false,
    }
}

/// The days of unpaid leaves by agreement in `from..=to` that are not counted for the annual
/// vacation. A day counts while the days already counted in the working year are below the
/// parameter `hr.vacation_unpaid_counted_days` in force on that day: 15 before 24.12.2023 (п. 4
/// ч. 1 ст. 9 counted the time of the leave of ст. 26, then not more than 15 days a year), 0 from
/// 24.12.2023 (ч. 4 ст. 26 у ред. Закону № 3494-IX, чинний з 24.12.2023). The days are taken by
/// their dates, so a working year that spans the change applies each rule to its own days.
fn unpaid_not_counted(
    ctx: &dyn engine::BoundedReads,
    days: &[NaiveDate],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<i64> {
    Ok(unpaid_not_counted_days(ctx, days, from, to)?.iter().tally())
}

/// The dates of [`unpaid_not_counted`].
fn unpaid_not_counted_days(
    ctx: &dyn engine::BoundedReads,
    days: &[NaiveDate],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<NaiveDate>> {
    let mut in_year: Vec<NaiveDate> = days
        .iter()
        .copied()
        .filter(|d| *d >= from && *d <= to)
        .collect();
    in_year.sort();
    let mut counted = 0i64;
    let mut excluded = Vec::new();
    for d in in_year {
        if counted < norms::keys::UNPAID_COUNTED_DAYS.on(ctx, d)?.get() {
            counted += 1;
        } else {
            excluded.push(d);
        }
    }
    Ok(excluded)
}

/// A working year of an employee.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkYear {
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Days of the year not counted for the vacation.
    pub excluded: i64,
}

/// Employment data the computation reads.
pub struct Subject<'a> {
    pub emp: &'a Employee,
    pub tl: &'a Timeline,
    pub person: PersonInfo,
    /// `(from, to, vacation kind)` of the posted vacations, without one document.
    pub vacations: Vec<(Id, String, NaiveDate, NaiveDate, String)>,
    pub excluded_days: Vec<NaiveDate>,
    pub unpaid_days: Vec<NaiveDate>,
    /// Movements of `hr.vacation_days` by (kind, workYear): (opening, compensated).
    pub register: HashMap<(String, String), (FractionalDays, FractionalDays)>,
}

impl<'a> Subject<'a> {
    /// Loads the data of one employee: their documents through the party index and the register by
    /// its key, so the reads are bounded by the employee.
    pub fn load(
        ctx: &dyn engine::BoundedReads,
        org: &Id,
        emp: &'a Employee,
        tl: &'a Timeline,
        exclude: Option<AnyDocRef>,
        on: NaiveDate,
    ) -> Result<Self> {
        let absences = Absences::load_of(ctx, org, &[emp.id], exclude)?;
        let mut excluded_days = Vec::new();
        for a in absences.of(&emp.id) {
            if matches!(
                a.kind,
                AbsenceKind::ChildCare | AbsenceKind::Suspension | AbsenceKind::Mobilization
            ) {
                // An open mobilization runs on: the days up to the date of the rights.
                excluded_days.extend(days(a.from, a.to.min(on)));
            }
        }
        let docs = crate::queries::page::posted_of_parties(
            ctx,
            org,
            &[doc_types::VACATION],
            &[emp.id],
            None,
            None,
        )?;
        let mut vacations = Vec::new();
        let mut unpaid_days = Vec::new();
        let v = VacationHeader::F;
        for d in docs
            .iter()
            .filter(|d| exclude.is_none_or(|x| x.id() != d.id))
        {
            if d.header.read(v.employee)?.map(|e| e.id()) != Some(emp.id) {
                continue;
            }
            let (Some(f), Some(t)) = (d.header.read(v.start_date)?, d.header.read(v.end_date)?)
            else {
                continue;
            };
            // The code of the kind; a blank one counts as none (not an unpaid leave, no balance).
            let kind = d.header.read_code(v.vacation_kind)?;
            if unpaid_by_agreement(&kind) {
                unpaid_days.extend(days(f, t));
            } else if unpaid_not_counted_at_all(&kind) {
                excluded_days.extend(days(f, t));
            }
            vacations.push((d.id, d.number.clone(), f, t, kind));
        }
        let mut register: HashMap<(String, String), (FractionalDays, FractionalDays)> =
            HashMap::new();
        if ctx.app().register_def(VACATION_DAYS).is_ok() {
            // Every date reads the opening balances: «Введення залишків відпусток» is the state at
            // the start of accounting, not a movement on its date (the need on 31.12 of the year
            // before and the inventory of the reserve on 31.12 count the same days: НП(С)БО 11
            // п. 17), so it is read whatever its date. The other movements are read up to the end
            // of `on`. The employee is the lead dimension of the register's key.
            let through = MomentBound::end_of_day(on);
            let list = ctx.key_movements(VACATION_DAYS, org, &RegKey::of(emp.id), None, None)?;
            for m in list {
                if exclude.is_some_and(|x| x.id() == m.recorder_id) {
                    continue;
                }
                let doc = ctx.document(&m.recorder_id)?;
                if doc.doc_type == doc_types::VACATION {
                    continue; // used days are allocated by FIFO from the documents
                }
                if doc.doc_type != crate::hr::documents::vacation_opening::VACATION_OPENING
                    && !through.includes(m.moment)
                {
                    continue;
                }
                let mv = VacationDaysMove::from_reg_row(&m.row)?;
                // The working year by its text in the dimension, as it is matched below.
                let key = (mv.kind, mv.work_year.format("%Y-%m-%d").to_string());
                let v = FractionalDays::new(mv.days.decimal() * Decimal::from(m.sign));
                let e = register.entry(key).or_default();
                // The compensated days: of a dismissal and of a compensation without one (ч. 2, 5
                // ст. 24 Закону «Про відпустки»).
                if doc.doc_type == doc_types::DISMISSAL
                    || doc.doc_type == doc_types::VACATION_COMPENSATION
                {
                    e.1 -= v;
                } else {
                    e.0 += v;
                }
            }
        }
        Ok(Subject {
            emp,
            tl,
            person: PersonInfo::of(ctx, emp)?,
            vacations,
            excluded_days,
            unpaid_days,
            register,
        })
    }
}

/// Working years from the start of the continuous employment that includes `on` (or ends last
/// before it) through the year containing `on`.
pub fn work_years(
    ctx: &dyn engine::BoundedReads,
    s: &Subject<'_>,
    on: NaiveDate,
) -> Result<Vec<WorkYear>> {
    let Some(start0) = s.tl.employment_start(on) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    let mut start = start0;
    for _ in 0..80 {
        // «робочий рік, який відлічується з дня укладення трудового договору» (ч. 1 ст. 6)
        let base_end = kernel::dates::checked_add_years(start, 1)
            .and_then(|d| d.pred_opt())
            // saturate: calendar arithmetic on a date the program accepts
            // (kernel::MIN_YEAR…MAX_YEAR) cannot fail; the fallback is never taken
            .unwrap_or(start);
        let mut excluded = 0i64;
        let mut end = base_end;
        for _ in 0..20 {
            let ex = s
                .excluded_days
                .iter()
                .filter(|d| **d >= start && **d <= end)
                .tally();
            let total = ex + unpaid_not_counted(ctx, &s.unpaid_days, start, end)?;
            let new_end = kernel::dates::add_days(base_end, total);
            excluded = total;
            if new_end == end {
                break;
            }
            end = new_end;
        }
        out.push(WorkYear {
            from: start,
            to: end,
            excluded,
        });
        if end >= on {
            break;
        }
        start = end + Days::new(1);
    }
    Ok(out)
}

/// The duration of the annual main vacation by the status of the person on `start`: the law
/// (ст. 6), or the collective agreement if it gives more. Returns the days and whether the law
/// gives the longer duration of a minor or a person with a disability (the martial-law limit is
/// judged by the status at the start of the vacation). For a working year in which the status
/// changes, [`year_annual_days`] gives the right.
pub fn annual_days(
    ctx: &dyn engine::BoundedReads,
    s: &Subject<'_>,
    start: NaiveDate,
) -> Result<(i64, bool)> {
    let base = norms::keys::ANNUAL_LEAVE_DAYS.on(ctx, start)?.get();
    let mut law = base;
    let mut special = false;
    if let Some(b) = s.person.birth_date
        && younger_than(
            b,
            start,
            norms::keys::ANNUAL_LEAVE_MINOR_AGE.on(ctx, start)?,
        )
    {
        law = law.max(norms::keys::ANNUAL_LEAVE_DAYS_MINOR.on(ctx, start)?.get());
        special = true;
    }
    if let Some(d) = s
        .person
        .disabilities
        .iter()
        .find(|d| d.from <= start && d.to.is_none_or(|t| t >= start))
    {
        let days = match d.group.as_str() {
            "1" | "2" | "I" | "II" => norms::keys::ANNUAL_LEAVE_DAYS_DISABLED_1_2
                .on(ctx, start)?
                .get(),
            _ => norms::keys::ANNUAL_LEAVE_DAYS_DISABLED_3
                .on(ctx, start)?
                .get(),
        };
        law = law.max(days);
        special = true;
    } else if s.emp.disabled && s.person.disabilities.is_empty() {
        // The card flag without a group: the shortest duration of ч. 7 ст. 6.
        law = law.max(
            norms::keys::ANNUAL_LEAVE_DAYS_DISABLED_3
                .on(ctx, start)?
                .get(),
        );
        special = true;
    }
    // saturate: an optional value that was not entered means none (0 / empty), as the form shows it
    Ok((law.max(s.emp.annual_days.unwrap_or(0)), special))
}

/// A part of a working year with one status: `(from, to, days of the annual vacation)`.
type StatusPart = (NaiveDate, NaiveDate, i64);

/// Splits `from..=to` into parts with one [`annual_days`] duration: the status changes on the 18th
/// birthday (ч. 8 ст. 6) and at the start of a disability and on the day after its end (ч. 7
/// ст. 6). Returns `(from, to, days)`, with adjacent parts of equal days merged.
fn status_parts(
    ctx: &dyn engine::BoundedReads,
    s: &Subject<'_>,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<StatusPart>> {
    let mut cuts = vec![from];
    let mut cut = |d: NaiveDate| {
        if d > from && d <= to {
            cuts.push(d);
        }
    };
    if let Some(b) = s.person.birth_date {
        // The 18th birthday (ч. 8 ст. 6): the age is the norm on the start of the part.
        let age = norms::keys::ANNUAL_LEAVE_MINOR_AGE.on(ctx, from)?;
        if let Some(adult) = kernel::dates::checked_add_years(b, age) {
            cut(adult);
        }
    }
    for d in &s.person.disabilities {
        cut(d.from);
        if let Some(next) = d.to.and_then(|t| t.succ_opt()) {
            cut(next);
        }
    }
    cuts.sort();
    cuts.dedup();
    let mut out: Vec<StatusPart> = Vec::new();
    for (i, c) in cuts.iter().enumerate() {
        // saturate: calendar arithmetic on a date the program accepts
        // (kernel::MIN_YEAR…MAX_YEAR) cannot fail; the fallback is never taken
        let end = cuts.get(i + 1).and_then(|n| n.pred_opt()).unwrap_or(to);
        let (days, _) = annual_days(ctx, s, *c)?;
        match out.last_mut() {
            Some(last) if last.2 == days => last.1 = end,
            _ => out.push((*c, end, days)),
        }
    }
    Ok(out)
}

/// The days of a working year counted for the vacation (ст. 9): without the excluded days, the
/// unpaid days not counted and the holidays (none under martial law).
struct CountedDays {
    excluded: HashSet<NaiveDate>,
    unpaid_not_counted: HashSet<NaiveDate>,
    unpaid: HashSet<NaiveDate>,
}

impl CountedDays {
    fn load(ctx: &dyn engine::BoundedReads, s: &Subject<'_>, y: &WorkYear) -> Result<Self> {
        Ok(CountedDays {
            excluded: s.excluded_days.iter().copied().collect(),
            unpaid_not_counted: unpaid_not_counted_days(ctx, &s.unpaid_days, y.from, y.to)?
                .into_iter()
                .collect(),
            unpaid: s.unpaid_days.iter().copied().collect(),
        })
    }

    fn counts(&self, cal: &Calendar, d: NaiveDate) -> bool {
        !self.excluded.contains(&d)
            && !self.unpaid_not_counted.contains(&d)
            && !(cal.is_observed_holiday(d) && !self.unpaid.contains(&d))
    }

    /// Σ over the status parts of the duration × the counted days of the part in `from..=to`.
    fn weighted(
        &self,
        cal: &Calendar,
        parts: &[StatusPart],
        from: NaiveDate,
        to: NaiveDate,
    ) -> i64 {
        parts
            .iter()
            .map(|(a, b, d)| {
                d * days((*a).max(from), (*b).min(to))
                    .filter(|x| self.counts(cal, *x))
                    .tally()
            })
            .sum()
    }
}

/// The accepted method (лист Мінекономіки від 03.07.2025 № 4701-05/46583-09, retold, for a
/// disability): a working year in which the person turns 18, or a disability group is set or
/// removed, earns the duration of each status in proportion to its days:
/// `Σ (days of the status × counted days of the part) / divisor`, with the divisor and the rounding
/// of an incomplete year, rounded once on the sum. `None` means one status for the whole year.
fn mixed_status(
    ctx: &dyn engine::BoundedReads,
    s: &Subject<'_>,
    y: &WorkYear,
) -> Result<Option<(Vec<StatusPart>, CountedDays)>> {
    let parts = status_parts(ctx, s, y.from, y.to)?;
    if parts.len() <= 1 {
        return Ok(None);
    }
    Ok(Some((parts, CountedDays::load(ctx, s, y)?)))
}

/// The right to the annual main vacation for a full working year `y` (ст. 6): the duration by the
/// status, or, when the status changes inside the year, in proportion to the days of each status.
pub fn year_annual_days(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    s: &Subject<'_>,
    y: &WorkYear,
) -> Result<i64> {
    let Some((parts, counted)) = mixed_status(ctx, s, y)? else {
        return Ok(annual_days(ctx, s, y.from)?.0);
    };
    let cal = Calendar::load(ctx)?;
    let rounding = HrPolicy::for_org(ctx, org, y.from)?.vacation_days_rounding;
    let exact = FractionalDays::new(
        Decimal::from(counted.weighted(&cal, &parts, y.from, y.to))
            / Decimal::from(year_divisor(&cal, y).max(1)),
    );
    // A whole number of days after the rounding, far within `i64`.
    round_days(exact, rounding)
        .whole_days()
        .map(kernel::Days::get)
        .ok_or_else(|| Error::internal(format!("днів відпустки за рік {exact} — не ціле число")))
}

/// One kind of a working year.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "HrVacationKindBalance")]
pub struct KindBalance {
    pub kind: String,
    pub kind_label: String,
    /// Days for the full working year.
    #[schemars(with = "Decimal")]
    pub entitled: FractionalDays,
    /// Days earned by `on`.
    #[schemars(with = "Decimal")]
    pub accrued: FractionalDays,
    #[schemars(with = "Decimal")]
    pub opening: FractionalDays,
    #[schemars(with = "Decimal")]
    pub used: FractionalDays,
    #[schemars(with = "Decimal")]
    pub compensated: FractionalDays,
    #[schemars(with = "Decimal")]
    pub balance: FractionalDays,
    /// Days above the martial-law limit (ч. 1 ст. 12 Закону № 2136-IX) that are granted after
    /// martial law ends (included in the balance).
    #[schemars(with = "Decimal")]
    pub deferred_martial: FractionalDays,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "HrVacationYear")]
pub struct YearBalance {
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub excluded: i64,
    pub counted: i64,
    pub kinds: Vec<KindBalance>,
    /// A calendar year, not a working year: of the leave of ст. 19 ([`children_years`]) or of the
    /// Chornobyl leave (the kinds are `CHILDREN` and `CHORNOBYL`).
    #[serde(skip)]
    pub calendar: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "HrVacationKindTotal")]
pub struct KindTotal {
    pub kind: String,
    pub kind_label: String,
    #[schemars(with = "Decimal")]
    pub balance: FractionalDays,
    #[schemars(with = "Decimal")]
    pub deferred_martial: FractionalDays,
    #[schemars(with = "Decimal")]
    pub advance: FractionalDays,
}

/// Rights and balances of an employee on a date.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "HrVacationRights")]
pub struct Rights {
    pub employee: Id,
    pub date: NaiveDate,
    // The working years (ст. 6–9, the annual and additional vacations) and the calendar years of
    // the leave of ст. 19 (`YearBalance::calendar`), ordered by start date.
    pub work_years: Vec<YearBalance>,
    pub totals: Vec<KindTotal>,
    /// FIFO parts of the posted vacations: `(doc, kind, workYear from, to, days)`.
    #[serde(skip)]
    pub parts: Vec<(Id, String, NaiveDate, NaiveDate, FractionalDays)>,
}

impl Rights {
    pub fn total(&self, kind: &str) -> Option<&KindTotal> {
        self.totals.iter().find(|t| t.kind == kind)
    }

    /// The working years, without the calendar years of ст. 19.
    pub fn working_years(&self) -> impl DoubleEndedIterator<Item = &YearBalance> {
        self.work_years.iter().filter(|y| !y.calendar)
    }

    /// The last working year, which contains the date of the rights.
    pub fn current_work_year(&self) -> Option<&YearBalance> {
        self.working_years().next_back()
    }

    /// The calendar years of the leave of ст. 19.
    pub fn children_years(&self) -> impl DoubleEndedIterator<Item = &YearBalance> {
        self.work_years.iter().filter(|y| y.calendar)
    }

    /// Unused days of the kinds compensated on dismissal (ст. 24; not the Chornobyl leave).
    pub fn unused(&self) -> FractionalDays {
        self.totals
            .iter()
            .filter(|t| kind_accumulates(&t.kind))
            .map(|t| t.balance.positive_part())
            .sum()
    }

    /// Days granted in advance (negative balances of the accumulating kinds, ст. 127 КЗпП).
    pub fn advance(&self) -> FractionalDays {
        self.totals
            .iter()
            .filter(|t| kind_accumulates(&t.kind))
            .map(|t| t.advance)
            .sum()
    }
}

/// Days earned of `days` for a working year: `days × counted / divisor`, rounded to a whole day
/// by the policy; not more than `days`.
fn accrued_days(
    days: i64,
    counted: i64,
    divisor: i64,
    rounding: VacationDaysRounding,
) -> FractionalDays {
    if counted <= 0 || divisor <= 0 {
        return FractionalDays::ZERO;
    }
    let exact = FractionalDays::new(Decimal::from(days * counted) / Decimal::from(divisor));
    round_days(exact, rounding).min_of(whole(days))
}

/// Whole calendar days as days with a fraction.
pub fn whole(days: i64) -> FractionalDays {
    FractionalDays::new(Decimal::from(days))
}

/// Rounds to a whole day by the policy `hr.vacationDaysRounding`; the vacation reserve inventory
/// and the compensation on dismissal round their days with it too.
pub fn round_days(exact: FractionalDays, rounding: VacationDaysRounding) -> FractionalDays {
    match rounding {
        VacationDaysRounding::Arithmetic => exact.round_half_up(),
        VacationDaysRounding::Up => exact.ceil(),
    }
}

/// The divisor for the days earned in working year `y`: the calendar days of the twelve months from
/// its start (365 or 366), less the holidays observed in them (none under martial law, ст. 6 ч. 6
/// Закону № 2136-IX).
fn year_divisor(cal: &Calendar, y: &WorkYear) -> i64 {
    let nominal_end = kernel::dates::checked_add_years(y.from, 1)
        .and_then(|d| d.pred_opt())
        // saturate: calendar arithmetic on a date the program accepts
        // (kernel::MIN_YEAR…MAX_YEAR) cannot fail; the fallback is never taken
        .unwrap_or(y.from);
    i64::from(calendar_days(y.from, nominal_end))
        - i64::from(cal.observed_holidays(y.from, nominal_end))
}

/// Of `days` compensated days, those earned by `cut`: 31.12.2023, the value of the norm
/// `payroll.compensation_base_2023` (абз. 2 п. 2 Порядку № 100). The days are taken from the
/// balances by working years in order (FIFO, as the dismissal writes them off,
/// [`crate::hr::documents::dismissal::rights::post_dismissal`]). The days of a year that ended by
/// 31.12.2023 (and of a calendar year of ст. 19 up to 2023) were earned before; those of a year
/// that starts after, after. A working year across 31.12.2023 (the letter of Мінекономіки of
/// 01.02.2024) earns its days in proportion to the calendar days of the year up to 31.12.2023
/// inclusive, rounded like the days of an incomplete year (the policy `hr.vacationDaysRounding`),
/// at most its accrued days; the days already used or compensated in the year are taken from that
/// part first. This is the only place of the rule.
pub fn days_before_2024(
    ctx: &dyn engine::BoundedReads,
    r: &Rights,
    days: FractionalDays,
    rounding: VacationDaysRounding,
    cut: NaiveDate,
) -> Result<FractionalDays> {
    let cal = Calendar::load(ctx)?;
    let mut left = days;
    let mut before = FractionalDays::ZERO;
    for y in &r.work_years {
        for k in y.kinds.iter().filter(|k| kind_accumulates(&k.kind)) {
            let take = left.min_of(k.balance.positive_part());
            if !take.is_positive() {
                continue;
            }
            left -= take;
            before += if y.to <= cut {
                take
            } else if y.from > cut {
                FractionalDays::ZERO
            } else {
                // The days of the year earned by 31.12.2023.
                let nominal_end =
                    match kernel::dates::checked_add_years(y.from, 1).and_then(|d| d.pred_opt()) {
                        Some(d) => d,
                        None => y.to,
                    };
                let divisor = i64::from(calendar_days(y.from, nominal_end))
                    - i64::from(cal.observed_holidays(y.from, nominal_end));
                let counted = i64::from(calendar_days(y.from, cut))
                    - i64::from(cal.observed_holidays(y.from, cut));
                let entitled = match k.entitled.whole_days() {
                    Some(d) => d.get(),
                    None => 0,
                };
                let earned = accrued_days(entitled, counted, divisor, rounding).min_of(k.accrued);
                // The used and compensated days of the year (a negative opening balance is days
                // used before the start of accounting) come out of its earlier part first.
                let spent = (k.accrued - k.balance).positive_part();
                let rest = (earned - spent).positive_part();
                take.min_of(rest)
            };
        }
    }
    Ok(before)
}

/// Days of a vacation for the balance: calendar days without observed holidays (ст. 5, 19).
pub(crate) fn vacation_days(cal: &Calendar, from: NaiveDate, to: NaiveDate) -> i64 {
    i64::from(cal.days_without_holidays(from, to))
}

/// The rights and balances of an employee on `on`, the vacations posted before or on `on`,
/// without one document (`exclude`).
pub fn rights(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    emp: &Employee,
    tl: &Timeline,
    on: NaiveDate,
    exclude: Option<AnyDocRef>,
) -> Result<Rights> {
    let s = Subject::load(ctx, org, emp, tl, exclude, on)?;
    rights_of(ctx, org, &s, on)
}

/// The rights of an employee on `on`. A civil-law contractor and a gig specialist have none: the
/// Закон «Про відпустки» is of employees (its preamble); a gig specialist has the annual paid break
/// of his contract instead (ч. 4 ст. 21 Закону № 1667-IX), kept by the acts (`payroll.gph_act`).
pub fn employee_rights(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    emp: &Employee,
    tl: &Timeline,
    on: NaiveDate,
) -> Result<Rights> {
    if emp.employment.is_contractor() {
        return Ok(Rights {
            employee: emp.id,
            date: on,
            work_years: Vec::new(),
            totals: Vec::new(),
            parts: Vec::new(),
        });
    }
    rights(ctx, org, emp, tl, on, None)
}

pub fn rights_of(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    s: &Subject<'_>,
    on: NaiveDate,
) -> Result<Rights> {
    let cal = Calendar::load(ctx)?;
    let rounding = HrPolicy::for_org(ctx, org, on)?.vacation_days_rounding;
    let years = work_years(ctx, s, on)?;
    let item = ctx.catalog_item_opt(&s.emp.id)?;
    let rights_rows: Vec<RightRow> = item
        .as_ref()
        .and_then(|i| {
            i.data
                .get(VACATION_RIGHTS)
                .and_then(Value::as_array)
                .cloned()
        })
        // saturate: an optional value that was not entered means none (0 / empty), as the form shows it
        .unwrap_or_default()
        .iter()
        .filter_map(Value::as_object)
        .map(RightRow::of)
        .collect::<Result<_>>()?;
    // With the card flag «*» (постанова КМУ № 1290 п. 1 абз. 4), ст. 7 and п. 1 ч. 1 ст. 8 add up.
    let several = match &item {
        Some(i) => several_grounds(i)?,
        None => false,
    };
    // Per year: kind → (entitled, accrued).
    let mut table: Table = Vec::new();
    for y in &years {
        let end = on.min(y.to);
        // saturate: an open end (no «по» date) is treated as the date it is compared with
        let employed_end = s.tl.employment_end(y.from).map_or(end, |e| e.min(end));
        let counted_raw = i64::from(calendar_days(y.from, employed_end));
        let excluded_to_on = s
            .excluded_days
            .iter()
            .filter(|d| **d >= y.from && **d <= employed_end)
            .tally()
            + unpaid_not_counted(ctx, &s.unpaid_days, y.from, employed_end)?;
        let counted = (counted_raw - excluded_to_on).max(0);
        // The holidays among the counted days leave the numerator as they leave the divisor (ст. 5
        // ч. 2 Закону «Про відпустки»; none under martial law).
        let holidays_counted = days(y.from, employed_end)
            .filter(|d| {
                cal.is_observed_holiday(*d)
                    && !s.excluded_days.contains(d)
                    && !s.unpaid_days.contains(d)
            })
            .tally();
        let counted_days = (counted - holidays_counted).max(0);
        let divisor = year_divisor(&cal, y);
        let full = employed_end >= y.to;
        let mut kinds: BTreeMap<String, KindBalance> = BTreeMap::new();
        let put = |kinds: &mut BTreeMap<String, KindBalance>,
                   kind: BalanceKind,
                   entitled: i64,
                   proportional: bool| {
            let accrued = if full || !proportional {
                whole(entitled)
            } else {
                accrued_days(entitled, counted_days, divisor, rounding)
            };
            let k = kind_entry(kinds, kind.code());
            k.entitled += whole(entitled);
            k.accrued += accrued;
        };
        if let Some((parts, cd)) = mixed_status(ctx, s, y)? {
            // Takes the duration of each status for its days and rounds once, on the sum.
            let annual = year_annual_days(ctx, org, s, y)?;
            put(&mut kinds, BalanceKind::Annual, annual, true);
            if !full && let Some(k) = kinds.get_mut(BalanceKind::Annual.code()) {
                let exact = FractionalDays::new(
                    Decimal::from(cd.weighted(&cal, &parts, y.from, employed_end))
                        / Decimal::from(divisor.max(1)),
                );
                k.accrued = round_days(exact, rounding).min_of(whole(annual));
            }
        } else {
            let (annual, _) = annual_days(ctx, s, y.from)?;
            put(&mut kinds, BalanceKind::Annual, annual, true);
        }
        // The rights of ст. 7, п. 1 і п. 2 ч. 1 ст. 8 are alternatives (ч. 1 ст. 10): one right per
        // working year, collected here. The others add up.
        let mut alternative: Vec<AlternativeRight> = Vec::new();
        for r in &rights_rows {
            let kind = r.balance();
            if kind.by_calendar_year() {
                continue; // by calendar years (ст. 19; ЧАЕС; ст. 16-2), below
            }
            let (from, to) = (r.from, r.to);
            if from.is_some_and(|f| f > y.to) || to.is_some_and(|t| t < y.from) {
                continue;
            }
            let days = r.days;
            if days <= 0 {
                continue;
            }
            if let Some(right) = r.kind
                && right.is_alternative_ground()
            {
                // The days of the year within the period of the right (grounds are compared by the
                // days they give for the working year).
                let first = match from {
                    Some(f) => f.max(y.from),
                    None => y.from,
                };
                let last = match to {
                    Some(t) => t.min(y.to),
                    None => y.to,
                };
                let in_year = i64::from(calendar_days(first, last));
                alternative.push(AlternativeRight {
                    kind: right,
                    days,
                    weight: days * in_year,
                });
                continue;
            }
            // The collective agreement and the other rights are granted for the time worked, each
            // rounded separately.
            put(&mut kinds, kind, days, true);
        }
        // ст. 7, 8 give the one right of the year, for the time worked (rounded on its own).
        let chosen = additional_year_days(&alternative, several);
        if chosen > 0 {
            put(&mut kinds, BalanceKind::Additional, chosen, true);
        }
        table.push((y.clone(), counted, kinds));
    }
    // The leave of ст. 19 is given for each calendar year of the employment, in full regardless of
    // the time worked.
    let cyears = children_years(s, on);
    let mut ctable: Table = Vec::new();
    for y in &cyears {
        let employed_end =
            s.tl.employment_end(y.from)
                // saturate: an open end (no «по» date) is treated as the date it is compared with
                .map_or(on.min(y.to), |e| e.min(on.min(y.to)));
        let counted = days(y.from, employed_end)
            .filter(|d| !s.excluded_days.contains(d))
            .tally();
        let mut kinds: BTreeMap<String, KindBalance> = BTreeMap::new();
        if counted > 0 {
            let mut entitled = 0i64;
            let mut by_right = false;
            for r in rights_rows
                .iter()
                .filter(|r| r.balance() == BalanceKind::Children)
            {
                let (from, to) = (r.from, r.to);
                if from.is_some_and(|f| f > y.to) || to.is_some_and(|t| t < y.from) {
                    continue;
                }
                let days = r.days;
                if days > 0 {
                    entitled += days;
                    by_right = true;
                }
            }
            if !by_right
                && children_ground(ctx, &s.person, employed_end)?
                && in_children_leave_scope(ctx, &s.person, employed_end)?
            {
                entitled = norms::keys::CHILDREN_LEAVE_DAYS.on(ctx, y.from)?.get();
            }
            if entitled > 0 {
                let k = kind_entry(&mut kinds, BalanceKind::Children.code());
                k.entitled = whole(entitled);
                k.accrued = whole(entitled);
            }
            // The Chornobyl leave (a provisional decision) and the leave of ст. 16-2 take the right
            // of the card in force in the year, in full regardless of the time worked; one leave a
            // year whatever the grounds, the longest.
            for balance in [BalanceKind::Chornobyl, BalanceKind::Veteran] {
                let days = rights_rows
                    .iter()
                    .filter(|r| r.balance() == balance)
                    .filter(|r| {
                        !(r.from.is_some_and(|f| f > y.to) || r.to.is_some_and(|t| t < y.from))
                    })
                    .map(|r| r.days)
                    .max()
                    // saturate: a missing key or an empty list adds nothing, so the total is zero
                    .unwrap_or(0);
                if days > 0 {
                    let k = kind_entry(&mut kinds, balance.code());
                    k.entitled = whole(days);
                    k.accrued = whole(days);
                }
            }
        }
        ctable.push((y.clone(), counted, kinds));
    }
    // Opening and compensated movements: ст. 19 and ЧАЕС go to the calendar year that contains the
    // date.
    for ((kind, wy), (opening, compensated)) in &s.register {
        let Ok(start) = wy.parse::<NaiveDate>() else {
            continue;
        };
        let t = if kind_by_calendar_year(kind) && !ctable.is_empty() {
            &mut ctable
        } else {
            &mut table
        };
        let idx = t
            .iter()
            .position(|(y, _, _)| y.from <= start && start <= y.to)
            // saturate: an optional value that was not entered means none (0 / empty), as the form shows it
            .unwrap_or(0);
        if let Some((_, _, kinds)) = t.get_mut(idx) {
            let k = kind_entry(kinds, kind);
            k.opening += *opening;
            k.compensated += *compensated;
        }
    }
    for (_, _, kinds) in table.iter_mut().chain(ctable.iter_mut()) {
        for k in kinds.values_mut() {
            k.balance = k.accrued + k.opening - k.compensated;
        }
    }
    // FIFO of the used days: ст. 19 over the calendar years, the rest over the working years; the
    // Chornobyl leave only from the calendar year of its start (it is not carried over).
    let mut parts = Vec::new();
    let mut vacs = s.vacations.clone();
    vacs.sort_by_key(|v| v.2);
    for (doc, _, f, t, kind) in vacs {
        if f > on || BalanceKind::parse(&kind).is_none() {
            continue;
        }
        if s.tl.employment_start(f) != years.first().map(|y| y.from) {
            continue;
        }
        let (tab, periods) = if kind_by_calendar_year(&kind) && !ctable.is_empty() {
            (&mut ctable, &cyears)
        } else {
            (&mut table, &years)
        };
        let carried = kind_accumulates(&kind);
        let mut left = whole(vacation_days(&cal, f, t.min(t)));
        let n = tab.len();
        for (i, (y, _, kinds)) in tab.iter_mut().enumerate() {
            if !left.is_positive() {
                break;
            }
            if y.from > f {
                break;
            }
            let last = i + 1 == n || table_next_after(f, periods, i);
            if !carried && !last {
                continue;
            }
            let k = kind_entry(kinds, &kind);
            let take = if last {
                left
            } else {
                left.min_of(k.balance.positive_part())
            };
            if take.is_positive() {
                k.used += take;
                k.balance -= take;
                parts.push((doc, kind.clone(), y.from, y.to, take));
                left -= take;
            }
            if last {
                break;
            }
        }
    }
    // Martial-law limit of the current working year (ч. 1 ст. 12 Закону № 2136-IX).
    let policy = HrPolicy::for_org(ctx, org, on)?;
    if policy.martial_annual_cap
        && cal.is_martial(on)
        && let Some(cap) = norms::keys::MARTIAL_ANNUAL_CAP_DAYS.on(ctx, on)?
    {
        let cap = whole(cap.get());
        if let Some((y, _, kinds)) = table.last_mut() {
            // The longer duration of a minor or a person with a disability goes by the status on
            // the date.
            let (_, special) = annual_days(ctx, s, on.min(y.to).max(y.from))?;
            if !special && let Some(k) = kinds.get_mut(BalanceKind::Annual.code()) {
                let available_now = (cap - k.used).positive_part();
                k.deferred_martial = (k.balance - available_now).positive_part();
            }
        }
    }
    let mut totals: BTreeMap<String, KindTotal> = BTreeMap::new();
    let mut work_years = Vec::new();
    let calendar_rows = ctable
        .into_iter()
        .filter(|(_, _, kinds)| !kinds.is_empty())
        .map(|row| (row, true));
    for ((y, counted, kinds), calendar) in table
        .into_iter()
        .map(|row| (row, false))
        .chain(calendar_rows)
    {
        // The balance of a kind that is not carried over counts only in the year of the date.
        let current = y.from <= on && on <= y.to;
        for k in kinds.values() {
            if !kind_accumulates(&k.kind) && !current {
                continue;
            }
            let t = totals.entry(k.kind.clone()).or_insert_with(|| KindTotal {
                kind: k.kind.clone(),
                kind_label: k.kind_label.clone(),
                balance: FractionalDays::ZERO,
                deferred_martial: FractionalDays::ZERO,
                advance: FractionalDays::ZERO,
            });
            t.balance += k.balance;
            t.deferred_martial += k.deferred_martial;
        }
        work_years.push(YearBalance {
            from: y.from,
            to: y.to,
            excluded: y.excluded,
            counted,
            kinds: kinds.into_values().collect(),
            calendar,
        });
    }
    // By the start date, a working year before a calendar year that starts with it.
    work_years.sort_by_key(|y| (y.from, y.calendar));
    let mut totals: Vec<KindTotal> = totals.into_values().collect();
    for t in totals.iter_mut() {
        if t.balance.is_negative() {
            t.advance = -t.balance;
        }
    }
    // In the order of the kinds (an unknown one last).
    totals.sort_by_key(|t| {
        let kind = BalanceKind::parse(&t.kind);
        (kind.is_none(), kind)
    });
    Ok(Rights {
        employee: s.emp.id,
        date: on,
        work_years,
        totals,
        parts,
    })
}

/// The years of [`rights_of`] being built: the period, its counted days and the balances by kind.
type Table = Vec<(WorkYear, i64, BTreeMap<String, KindBalance>)>;

/// The balance of `kind` in a year, an empty one when the year has none yet.
fn kind_entry<'a>(kinds: &'a mut BTreeMap<String, KindBalance>, kind: &str) -> &'a mut KindBalance {
    kinds
        .entry(kind.to_string())
        .or_insert_with(|| KindBalance {
            kind: kind.to_string(),
            kind_label: kind_label(kind).to_string(),
            entitled: FractionalDays::ZERO,
            accrued: FractionalDays::ZERO,
            opening: FractionalDays::ZERO,
            used: FractionalDays::ZERO,
            compensated: FractionalDays::ZERO,
            balance: FractionalDays::ZERO,
            deferred_martial: FractionalDays::ZERO,
        })
}

/// The periods of the leave of ст. 19: the calendar years of the continuous employment that
/// includes `on`, from the year of its start (from the start date) through the year of `on`.
/// `excluded` is none: the days not counted only decide whether the year earns the leave at all.
pub fn children_years(s: &Subject<'_>, on: NaiveDate) -> Vec<WorkYear> {
    let Some(start) = s.tl.employment_start(on) else {
        return Vec::new();
    };
    (start.year()..=on.year())
        .filter_map(|year| {
            let jan1 = NaiveDate::from_ymd_opt(year, 1, 1)?;
            let dec31 = kernel::dates::year_last_day(year)?;
            Some(WorkYear {
                from: jan1.max(start),
                to: dec31,
                excluded: 0,
            })
        })
        .collect()
}

/// Whether the working year containing `f` is the year `i` (the last year that started on or
/// before the vacation).
fn table_next_after(f: NaiveDate, years: &[WorkYear], i: usize) -> bool {
    years.get(i + 1).is_none_or(|n| n.from > f)
}

/// Grounds of ст. 19 from the children on the person card: two or more children under 15
/// (`hr.children_leave_child_age`), or a child with a disability (a child is under 18,
/// `hr.child_age`). Other grounds come from the right row of the employee.
pub fn children_ground(
    ctx: &dyn engine::BoundedReads,
    p: &PersonInfo,
    on: NaiveDate,
) -> Result<bool> {
    if p.children.is_empty() {
        return Ok(false);
    }
    let child_age = norms::keys::CHILDREN_LEAVE_CHILD_AGE.on(ctx, on)?;
    let disabled_age = norms::keys::CHILD_AGE.on(ctx, on)?;
    let young = p
        .children
        .iter()
        .filter(|c| c.birth <= on && younger_than(c.birth, on, child_age))
        .count();
    Ok(young >= 2
        || p.children
            .iter()
            .any(|c| c.disabled && c.birth <= on && younger_than(c.birth, on, disabled_age)))
}

/// Whether the person is one of those the leave of ст. 19 is for on `on`
/// (`hr.children_leave_scope`): from 09.05.2021 one of the parents; before that a woman, or a
/// father who raises the children without the mother (the mark of a single parent of the social tax
/// benefit). A card without the sex keeps the right.
fn in_children_leave_scope(
    ctx: &dyn engine::BoundedReads,
    p: &PersonInfo,
    on: NaiveDate,
) -> Result<bool> {
    use norms::keys::ChildrenLeaveScope;
    Ok(match norms::keys::CHILDREN_LEAVE_SCOPE.on(ctx, on)? {
        ChildrenLeaveScope::EitherParent => true,
        ChildrenLeaveScope::Mother => {
            !p.sex_known()
                || p.female()
                || p.psp_benefits.iter().any(|b| {
                    b.kind == "SINGLE_PARENT" && b.from <= on && b.to.is_none_or(|t| on <= t)
                })
        }
    })
}
