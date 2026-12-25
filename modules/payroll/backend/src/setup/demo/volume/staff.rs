//! Sets up the volume people: the people themselves if the master data has none, opening rows for
//! the salaries of the month before the calendar (in their own opening document, balanced through
//! the profile's equity account), the payroll history of the twelve months before it for the
//! averages (Порядок № 100), and the year's contracts of the gig specialists and the civil-law
//! contractors.

use chrono::{Datelike, NaiveDate};
use engine::acc;
use engine::accounting::catalogs::{DivisionData, DivisionKind};
use engine::accounting::docs::{CashKind, CashLine, OpeningBalance, OpeningBalanceTables};
use engine::accounting::people::EmployeeData;
use engine::accounting::people::person::Person;
use engine::demo::Demo;
use engine::demo::generators::people::{self, Sex};
use engine::demo::vol::{StaffKind, VolStaff};
use engine::kinds::{Division, Employee, Tax};
use engine::people::position::PositionData;
use engine::prelude::*;
use engine::typed::{Account, Body, Kind, Ref};
use kernel::{Percent, Rounding};
use serde::{Deserialize, Serialize};

use super::{Profile, Spec, Taxes, per_mille, profile};
use crate::hr::documents::staff_schedule::StaffUnits;
use crate::hr::model::catalogs::employee::{
    EmployeeJob, EmployeeTerms, EmploymentType, SickPayGround,
};
use crate::hr::model::catalogs::position::{POSITION, PositionHr};
use crate::hr::model::work_rate::WorkRate as TermsRate;
use crate::payroll::documents::payroll_history::{
    HistoryLine, PayrollHistory, PayrollHistoryTables,
};
use crate::payroll::model::catalogs::accrual_kind::{AccrualKindItem, kind_codes};
use crate::payroll::model::catalogs::gph_contract::{GphContract, GphContractKind};
use crate::setup::demo::{opening_cr, opening_row, opening_tax, row_of, save_card_of};

/// The counter of the people generator (the convention of the master data, `mod-demo`): every
/// module that creates people takes the next number, so names and codes stay unique.
pub const PEOPLE_NEXT: &str = "vol.people.next";

/// The salaries of the month before the calendar paid in its first month ([`OpeningWages`]).
pub const OPENING: &str = "payroll.vol.opening";

/// The salaries of the month before the calendar unpaid on the opening date: the month, the net
/// salaries by employee and their taxes.
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct OpeningWages {
    pub period: Period,
    pub nets: Vec<OpeningNet>,
    pub pdfo: Amount,
    pub levy: Amount,
    pub esv: Amount,
}

/// The net salary of an employee of [`OpeningWages`].
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct OpeningNet {
    pub employee: Id,
    pub net: Amount,
}

/// The money reserved for the pay of the people created here: 13 months of salary with ЄСВ (as the
/// master data reserves for its people), in per mille of the monthly pay.
const RESERVE: u32 = 13 * 1250;

pub(super) fn setup(demo: &mut Demo<'_, '_>) -> Result<()> {
    let profile = profile(demo)?;
    let opening = demo.today_of_run();
    let mut staff: Vec<VolStaff> = demo.vol()?;
    let mut reserve = Amount::ZERO;
    if staff.is_empty() {
        staff = people_of(demo, profile, opening)?;
        reserve = staff
            .iter()
            .fold(Amount::ZERO, |sum, s| sum + per_mille(s.salary, RESERVE));
        demo.vol_set(&staff)?;
    }
    opening_salaries(demo, profile, &staff, opening, reserve)?;
    vacation_opening(demo, &staff, opening)?;
    history(demo, &staff, opening)?;
    contracts(demo, &staff, demo.plan().start.first_day())
}

/// The people of the profile's fallback (when the master data published none): hired 1–9 years
/// before the opening date, at the age 21–55 on the day of hire.
fn people_of(
    demo: &mut Demo<'_, '_>,
    profile: &Profile,
    opening: NaiveDate,
) -> Result<Vec<VolStaff>> {
    let org = demo.org;
    let mut rng = demo.rng("payroll.staff");
    let mut out = Vec::new();
    let mut own_division = None;
    for spec in profile.fallback {
        let count = demo.scaled(spec.count);
        let division = match demo.find_ref(spec.division) {
            Some(d) => d,
            None => match own_division {
                Some(d) => d,
                None => {
                    let f = DivisionData::F;
                    let card = Body::new()
                        .set(f.org, Ref::new(org))
                        .set(f.kind, DivisionKind::Main);
                    let d = demo.catalog(Division::CODE, "Виробничий відділ", card.into())?;
                    own_division = Some(d);
                    d
                }
            },
        };
        let position = position(demo, spec)?;
        for _ in 0..count {
            let n = next(demo, PEOPLE_NEXT)?;
            let sex = if rng.chance(spec.female) {
                Sex::Female
            } else {
                Sex::Male
            };
            let hired = opening - chrono::Duration::days(rng.range(30, 3300));
            let salary = rng.amount(
                Amount::from_int(spec.pay.0),
                Amount::from_int(spec.pay.1),
                Amount::from_int(500),
            );
            let (employee, person) = card(
                demo,
                Card {
                    n,
                    sex,
                    on: hired,
                    kind: spec.kind,
                    account: spec.account.account(),
                    division,
                    position,
                    salary,
                    hired_before: true,
                },
            )?;
            out.push(VolStaff {
                employee,
                person,
                division,
                position,
                salary,
                hired,
                kind: spec.kind,
                dismissed: None,
            });
        }
    }
    Ok(out)
}

/// Returns the position of a spec: the existing one with its code, or a new card with the
/// classifier code. (Gig specialists and contractors are not on the staff: their position only
/// names the work in `vol.staff`, and the person's card has none.)
fn position(demo: &mut Demo<'_, '_>, spec: &Spec) -> Result<Id> {
    Ok(match demo.ctx.catalog_by_code(POSITION, spec.code)? {
        Some(p) => p.id,
        None => {
            let data = Body::new()
                .set(PositionHr::F.base_salary, Amount::from_int(spec.pay.0))
                .set(PositionData::F.classifier_code, spec.classifier.to_string());
            save_card_of(
                demo,
                POSITION,
                None,
                Some(spec.code),
                spec.name,
                &data.into_row(),
            )?
        }
    })
}

/// A new person of the volume layer.
pub(super) struct Card {
    /// The person's number from the people generator ([`PEOPLE_NEXT`]).
    pub n: u32,
    pub sex: Sex,
    /// The hire date (the age 21–55 on it).
    pub on: NaiveDate,
    pub kind: StaffKind,
    pub account: Account,
    pub division: Id,
    pub position: Id,
    pub salary: Amount,
    /// Employed before the calendar: the card carries the hire date, the salary and the rate. (For
    /// a hire during the calendar, the order sets them.)
    pub hired_before: bool,
}

/// Creates the `person` and `employee` cards of a new person; returns (employee, person).
pub(super) fn card(demo: &mut Demo<'_, '_>, c: Card) -> Result<(Id, Id)> {
    let Card {
        n,
        sex,
        on,
        kind,
        account,
        division,
        position,
        salary,
        hired_before,
    } = c;
    let p = people::person(demo.template, n, sex, on, 21..=55);
    let person = demo.catalog(Person::CODE, &p.full_name(), p.card())?;
    let (core, job, terms) = (EmployeeData::F, EmployeeJob::F, EmployeeTerms::F);
    let mut data = Body::new()
        .org(demo.org)
        .set(core.rnokpp, p.rnokpp.clone())
        .set(core.person, Ref::new(person))
        .set(core.division, Ref::new(division))
        .set(
            terms.expense,
            engine::analytics::CostAddress::new(account, engine::analytics::Analytics::new()),
        );
    match kind {
        StaffKind::Staff => {
            data = data
                .set(job.employment_type, EmploymentType::Main)
                .set(terms.sick_pay_percent, "100".to_string())
                .set(terms.sick_pay_ground, SickPayGround::Tenure);
            data = if hired_before {
                data.set(core.hire_date, on)
                    .set(core.position, Ref::new(position))
                    .set(terms.salary, salary)
                    .set(terms.work_rate, TermsRate::FULL)
            } else {
                // A new employee's indexation base month is the month of the hire.
                data.set(terms.indexation_base_month, Period::of(on))
            };
        }
        StaffKind::Gig => data = data.set(job.employment_type, EmploymentType::Gig),
        StaffKind::Contractor => data = data.set(job.employment_type, EmploymentType::Gph),
    }
    if hired_before && kind != StaffKind::Staff {
        data = data.set(core.hire_date, on);
    }
    let employee = demo.catalog(Employee::CODE, &p.full_name(), data.into())?;
    Ok((employee, person))
}

/// The next number of a generator counter (and the counter moved on).
pub(super) fn next(demo: &mut Demo<'_, '_>, key: &str) -> Result<u32> {
    let n = demo
        .get(key)
        .and_then(Value::as_u64)
        // saturate: demo data: the generator of a fictional company fills in what its own data
        // leave empty
        .and_then(|n| u32::try_from(n).ok())
        // saturate: demo data: the generator of a fictional company fills in what its own data
        // leave empty
        .unwrap_or(0);
    demo.put(key, n + 1)?;
    Ok(n)
}

/// The taxes of a monthly salary paid in the month before the calendar: (net, ПДФО, ВЗ, ЄСВ).
fn salary_taxes(
    taxes: Taxes,
    salary: Amount,
    min_wage: Amount,
) -> (Amount, Amount, Amount, Amount) {
    let pct = |a: Amount, p: i64| a.percent(Percent::from_int(p), Rounding::Kopeck);
    match taxes {
        Taxes::General => {
            let (pdfo, levy) = (pct(salary, 18), pct(salary, 5));
            (salary - pdfo - levy, pdfo, levy, pct(salary, 22))
        }
        Taxes::DiiaCity => {
            let (pdfo, levy) = (pct(salary, 5), pct(salary, 5));
            (salary - pdfo - levy, pdfo, levy, pct(min_wage, 22))
        }
    }
}

/// Posts the salaries of the month before the calendar still unpaid on the opening date (661 by
/// employee), their ПДФО, ВЗ and ЄСВ (641, 642, 651) and, for the people created here, the money
/// for their pay on the current account: one opening document balanced through the equity account.
/// The gig specialists' ЄСВ for the month is due too (the minimum contribution, Дія Сіті); their
/// acts were paid within the month.
fn opening_salaries(
    demo: &mut Demo<'_, '_>,
    profile: &Profile,
    staff: &[VolStaff],
    opening: NaiveDate,
    reserve: Amount,
) -> Result<()> {
    let min_wage = crate::payroll::model::rates::min_wage(&demo.ctx.read(), opening)?;
    let (mut pdfo, mut levy, mut esv) = (Amount::ZERO, Amount::ZERO, Amount::ZERO);
    let mut rows = Vec::new();
    let mut nets = Vec::new();
    for s in staff.iter().filter(|s| s.hired <= opening) {
        let (net, p, l, e) = salary_taxes(profile.taxes, s.salary, min_wage);
        match s.kind {
            StaffKind::Staff => {
                rows.push(opening_cr(acc::WAGES, s.employee, net));
                nets.push(OpeningNet {
                    employee: s.employee,
                    net,
                });
                pdfo += p;
                levy += l;
                esv += e;
            }
            StaffKind::Gig => {
                if profile.taxes == Taxes::DiiaCity {
                    esv += e;
                }
            }
            StaffKind::Contractor => {}
        }
    }
    if rows.is_empty() {
        return Ok(());
    }
    rows.push(opening_tax(demo, Tax::PDFO, pdfo)?);
    rows.push(opening_tax(demo, Tax::MILITARY_LEVY, levy)?);
    rows.push(opening_tax(demo, Tax::ESV, esv)?);
    let liabilities = nets.iter().fold(pdfo + levy + esv, |sum, n| sum + n.net);
    let equity = profile.equity.account();
    let mut cash = Vec::new();
    if reserve.is_positive() {
        let bank = demo.r("bank.current")?;
        let reserve = super::round_to(reserve, 1000);
        cash.push(CashLine {
            kind: CashKind::Bank,
            bank_account: Some(Ref::new(bank)),
            cash_desk: None,
            currency: None,
            amount: reserve,
            cur_amount: None,
            account: None,
        });
        let rest = reserve - liabilities;
        rows.push(if rest.is_negative() {
            opening_row(equity, None, Some(rest.abs()), None)
        } else {
            opening_row(equity, None, None, Some(rest))
        });
    } else {
        rows.push(opening_row(equity, None, Some(liabilities), None));
    }
    let month = Period::of(opening);
    let f = OpeningBalanceTables::F;
    let mut tables = Row::new();
    tables.insert(f.accounts.name().into(), Value::Array(rows));
    tables.insert(
        f.cash.name().into(),
        Value::Array(cash.iter().map(row_of).collect()),
    );
    demo.post_commented(
        OpeningBalance::CODE,
        opening,
        &format!(
            "Заробітна плата працівників за {} на початок обліку",
            month.label_ua()
        ),
        Value::Object(Row::new()),
        Value::Object(tables),
    )?;
    demo.put(
        OPENING,
        OpeningWages {
            period: month,
            nets,
            pdfo,
            levy,
            esv,
        },
    )
}

/// The days of the last whole working year a person has not used by the opening date, at most.
const LEFT_OF_LAST_YEAR: i64 = 10;
/// The days of the running working year used by the opening date, at most (none in its first
/// half).
const USED_THIS_YEAR: i64 = 14;

/// The vacations used before the calendar of the people on the staff
/// ([`crate::setup::demo::vacation_used_before`]): everything but up to [`LEFT_OF_LAST_YEAR`] days
/// of the last whole working year, and up to [`USED_THIS_YEAR`] days of the running one from its
/// second half on.
fn vacation_opening(demo: &mut Demo<'_, '_>, staff: &[VolStaff], opening: NaiveDate) -> Result<()> {
    let mut rng = demo.rng("payroll.vacation_opening");
    let mut rows = Vec::new();
    for s in staff
        .iter()
        .filter(|s| s.kind == StaffKind::Staff && s.hired <= opening)
    {
        let left = rng.range(0, LEFT_OF_LAST_YEAR);
        let used = rng.range(0, USED_THIS_YEAR);
        // The running working year: the last anniversary of the hire by the opening date.
        let mut year = s.hired;
        while let Some(next) = kernel::dates::checked_add_years(year, 1).filter(|d| *d <= opening) {
            year = next;
        }
        let half = (opening - year).num_days() >= 183;
        rows.extend(crate::setup::demo::vacation_used_before(
            Ref::new(s.employee),
            s.hired,
            opening,
            left,
            if half { used } else { 0 },
        )?);
    }
    crate::setup::demo::post_vacation_opening(demo, opening, &rows)
}

/// Enters the salaries of the twelve months before the calendar (starting from the month of the
/// hire) for the averages behind vacations, sick leaves and compensation (Порядок № 100 п. 2,
/// Порядок № 1266). The document is dated the first day of the calendar, though its rows cover
/// months before it.
fn history(demo: &mut Demo<'_, '_>, staff: &[VolStaff], opening: NaiveDate) -> Result<()> {
    let salary_kind = demo.by_code(AccrualKindItem::CODE, kind_codes::SALARY)?;
    let last = Period::of(opening);
    let first = Period::new(last.year() - 1, last.month())
        .map_err(|_| Error::internal("некоректний місяць"))?
        .next();
    let mut rows = Vec::new();
    for s in staff
        .iter()
        .filter(|s| s.kind == StaffKind::Staff && s.hired <= opening)
    {
        let hired = Period::of(s.hired);
        for p in first.through(last).filter(|p| *p > hired) {
            rows.push(HistoryLine {
                employee: Ref::new(s.employee),
                period: p,
                kind: Ref::new(salary_kind),
                amount: s.salary,
                excluded_days: Default::default(),
                unpaid_days: Default::default(),
                bonus_from: None,
                bonus_to: None,
            });
        }
    }
    if rows.is_empty() {
        return Ok(());
    }
    let on = demo.plan().start.first_day();
    demo.post_commented(
        PayrollHistory::CODE,
        on,
        "Нарахування працівників за попередні 12 місяців для розрахунку середнього заробітку",
        Value::Object(Row::new()),
        crate::setup::demo::table(PayrollHistoryTables::F.rows, &rows),
    )?;
    Ok(())
}

/// Creates the year's contracts from `from` to 31 December: a gig contract for every gig specialist
/// (Закон № 1667-IX) and a civil-law contract for every contractor (ЦК ст. 901, 837), paid through
/// acts at the rate. Roles: `contract.vol.<employee>`.
pub(super) fn contracts(
    demo: &mut Demo<'_, '_>,
    staff: &[VolStaff],
    from: NaiveDate,
) -> Result<()> {
    let org = demo.org;
    let to = NaiveDate::from_ymd_opt(from.year(), 12, 31).ok_or_else(|| Error::internal("дата"))?;
    let year = from.year();
    let mut n = 0u32;
    for s in staff
        .iter()
        .filter(|s| s.kind != StaffKind::Staff && s.dismissed.is_none_or(|d| d > from))
    {
        n += 1;
        let (kind, number, subject) = match s.kind {
            StaffKind::Gig => (
                GphContractKind::Gig,
                format!("ГК-{year}/{n:03}"),
                "Розроблення програмного забезпечення за завданнями замовника",
            ),
            // A contractor (the people on the staff are filtered out above).
            StaffKind::Staff | StaffKind::Contractor => (
                GphContractKind::Gph,
                format!("ЦПХ-{year}/{n:03}"),
                "Послуги з дизайну інтерфейсів і технічного письма за завданнями замовника",
            ),
        };
        let name = demo.ctx.catalog_item_of(Employee::CODE, &s.employee)?.name;
        let data = crate::setup::demo::contract_data(
            org,
            kind,
            Ref::new(s.employee),
            &number,
            subject,
            (from, from, to),
            None,
        );
        let name = format!("Договір № {number} ({name})");
        let contract =
            crate::setup::demo::save_card::<GphContract>(demo, None, None, &name, &data)?;
        demo.set_ref(&format!("contract.vol.{}", s.employee), contract);
    }
    Ok(())
}

/// Returns the staffing-table units of the volume people on the staff at the start of the calendar
/// (division, position, salary), plus one vacant unit for every four people in a table row, for
/// future hires; nothing with the volume off.
pub(crate) fn schedule_units(demo: &Demo<'_, '_>) -> Result<Vec<(Id, Id, StaffUnits, Amount)>> {
    let start = demo.plan().start.first_day();
    // (division, position, the number of the people, the salary)
    let mut rows: Vec<(Id, Id, u32, Amount)> = Vec::new();
    for s in demo
        .vol::<VolStaff>()?
        .into_iter()
        .filter(|s| s.kind == StaffKind::Staff && s.hired < start)
    {
        match rows
            .iter_mut()
            .find(|(d, p, _, _)| *d == s.division && *p == s.position)
        {
            Some(row) => {
                row.2 += 1;
                row.3 = row.3.max_of(s.salary);
            }
            None => rows.push((s.division, s.position, 1, s.salary)),
        }
    }
    Ok(rows
        .into_iter()
        .map(|(division, position, people, salary)| {
            let units = people + people.div_ceil(4);
            (
                division,
                position,
                StaffUnits::new(Decimal::from(units)),
                salary,
            )
        })
        .collect())
}
