//! The annual limit of 240 000 € on the preferential income of a specialist (пп. 170.14¹.3 ПКУ):
//! the month-by-month control of the year and the warnings in documents.
//!
//! The limit applies to the calendar year from 1 January. If accounting in chekchek starts after 1
//! January, that year's income before the start comes from «Дохід спеціалістів Дія Сіті до початку
//! обліку» ([`crate::payroll::documents::diia_limit_opening`]). The report and the month closing
//! name a specialist without such data, because the control of the year is then incomplete.
//! «Початкові дані для середнього заробітку» are a different base and are not taken.

use std::collections::BTreeMap;

use crate::payroll::model::norms as keys;
use chrono::{Datelike, NaiveDate};
use engine::prelude::*;
use kernel::{CurAmount, FxRate};

use crate::domain::text::fmt_amount;
use engine::typed::{AnyDocRef, TypedRow};

use crate::hr::{Employee, Timeline};
use crate::payroll::documents::diia_limit_opening;
use crate::payroll::queries::diia::compliance::eur_rate_on;
use crate::payroll::queries::diia::{group, month_regime, preferential_pay, preferential_rate};
use crate::payroll::{GPH_CONTRACT, GphContractData};

/// One line of the control of the annual limit (ПКУ пп. 170.14¹.3).
#[derive(Debug, Clone, PartialEq)]
pub struct LimitLine {
    /// The natural person ([`Employee::person_key`]).
    pub person_key: String,
    pub employee: Id,
    pub name: String,
    /// Preferential income of the year taxed at 5 % (the opening income included).
    pub income: Amount,
    /// The part of it entered by «Дохід спеціалістів Дія Сіті до початку обліку», or `None` if the
    /// person is not in that document.
    pub before_start: Option<Amount>,
    /// Income above the limit (zero when within).
    pub excess: Amount,
}

/// The annual limit of a year in hryvnias and the income of the specialists against it.
#[derive(Debug, Clone, PartialEq)]
pub struct LimitControl {
    pub year: i32,
    /// The limit in euro (`payroll.diia_pdfo_limit_eur`).
    pub limit_eur: CurAmount,
    /// The НБУ euro rate on 1 January (unverified: ЗІР — курс на 1 січня звітного року).
    pub rate: FxRate,
    pub limit: Amount,
    pub lines: Vec<LimitLine>,
    /// The year began before the start of accounting ([`BeforeStart`]).
    pub before_start: Option<BeforeStart>,
}

/// The part of the year before accounting started in this database
/// ([`engine::closing::accounting_start`]).
#[derive(Debug, Clone, PartialEq)]
pub struct BeforeStart {
    /// The first day of accounting.
    pub start: NaiveDate,
    /// 1 January.
    pub from: NaiveDate,
    /// The day before the start (not later than the date of the control).
    pub to: NaiveDate,
    /// The number of the year's posted opening income document, if there is one.
    pub opening: Option<String>,
    /// The specialists of the lines hired before the start but not in the opening income.
    pub missing: Vec<String>,
}

/// The limit control of the year of `through` up to that date; `None` when the euro rate on
/// 1 January is not set.
pub fn limit_control(
    ctx: &dyn PostingReads,
    org: &Id,
    through: NaiveDate,
    exclude: Option<AnyDocRef>,
    extra: &[(Id, Amount)],
) -> Result<Option<LimitControl>> {
    let year = through.year();
    // saturate: calendar arithmetic on a date the program accepts (kernel::MIN_YEAR…MAX_YEAR)
    // cannot fail; the fallback is never taken
    let jan1 = NaiveDate::from_ymd_opt(year, 1, 1).unwrap_or(through);
    let Some(rate) = eur_rate_on(ctx, jan1)? else {
        return Ok(None);
    };
    // Before 01.01.2022 there is no regime of Дія Сіті: the norm is not in force.
    let limit_eur = keys::DIIA_PDFO_LIMIT_EUR
        .on(ctx, jan1)?
        .ok_or_else(|| Error::business(keys::DIIA_BEFORE_2022))?;
    let limit = rate.convert(limit_eur)?;
    let mut cache: BTreeMap<Period, bool> = BTreeMap::new();
    let mut months = |p: Period| -> Result<bool> {
        if p.year() != year {
            return Ok(false);
        }
        if let Some(v) = cache.get(&p) {
            return Ok(*v);
        }
        let v = month_regime(ctx, org, p)?.is_some_and(|m| m.preferential);
        cache.insert(p, v);
        Ok(v)
    };
    // The opening income of the year: up to its date, so taken once the day before it is reached.
    let opening = diia_limit_opening::of_year(ctx, org, year)?
        .filter(|o| o.date.pred_opt().is_some_and(|eve| eve <= through));
    let mut all: Vec<(Id, Amount)> = extra.to_vec();
    let mut entered: BTreeMap<String, Amount> = BTreeMap::new();
    if let Some(o) = &opening {
        for (employee, amount) in &o.income {
            all.push((*employee, *amount));
            *entered
                .entry(Employee::load(ctx, employee)?.person_key())
                .or_insert(Amount::ZERO) += *amount;
        }
    }
    let pay = preferential_pay(ctx, org, through, exclude, &all, &mut months)?;
    let mut lines: Vec<LimitLine> = pay
        .into_iter()
        .map(|(person_key, p)| LimitLine {
            before_start: entered.get(&person_key).copied(),
            person_key,
            employee: p.employee,
            name: p.name,
            income: p.amount,
            excess: (p.amount - limit).max_of(Amount::ZERO),
        })
        .collect();
    lines.sort_by_cached_key(|l| engine::catalog::uk_sort_key(&l.name));
    let before_start = match before_start(ctx, org, through)? {
        Some((start, from, to)) => {
            let mut missing = Vec::new();
            for l in lines.iter().filter(|l| l.before_start.is_none()) {
                // Engaged on the start or later: no income of this agent before it.
                if engaged_before(ctx, org, &l.person_key, from, to)? {
                    missing.push(l.name.clone());
                }
            }
            Some(BeforeStart {
                start,
                from,
                to,
                opening: opening.map(|o| o.number),
                missing,
            })
        }
        None => None,
    };
    Ok(Some(LimitControl {
        year,
        limit_eur,
        rate,
        limit,
        lines,
        before_start,
    }))
}

/// Whether the resident had a relationship with the person `person_key` on any day of `from..=to`
/// (the year before the start of accounting). This means the employment of any of the person's
/// records by the timeline of the orders and the cards ([`Timeline`]), or a civil-law or gig
/// contract in force then (its «Строк з»–«Строк по»). This is the one answer to when the
/// relationship with a specialist started: a worker hired by an order after the start, or a gig
/// specialist whose contract starts on it, had no income from this resident before it. An
/// individual with no known start date (no employment, no contract) is listed, because the program
/// cannot tell whether data is missing.
fn engaged_before(
    ctx: &dyn PostingReads,
    org: &Id,
    person_key: &str,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<bool> {
    let records: Vec<Employee> = Employee::list(ctx, org)?
        .into_iter()
        .filter(|e| e.person_key() == person_key)
        .collect();
    let mut known = false;
    for e in &records {
        let tl = Timeline::load(ctx, org, e)?;
        if tl.employed_any(from, to) {
            return Ok(true);
        }
        known |= tl.employment_start(kernel::dates::OPEN_END).is_some();
    }
    if ctx.app().catalog_meta(GPH_CONTRACT).is_some() {
        let f = GphContractData::F;
        for c in ctx.catalog_items(GPH_CONTRACT, Some(org))? {
            if c.is_group {
                continue;
            }
            let Some(emp) = c.data.read(f.employee)? else {
                continue;
            };
            if !records.iter().any(|e| e.id == emp.id()) {
                continue;
            }
            let (Some(c_from), Some(c_to)) = (c.data.read(f.from)?, c.data.read(f.to)?) else {
                continue;
            };
            if c_from <= to && c_to >= from {
                return Ok(true);
            }
            known = true;
        }
    }
    Ok(!known)
}

/// The part of the year of `through` that precedes the start of accounting in this database
/// ([`engine::closing::accounting_start`]). It returns
/// `(start, 1 January, the day before the start or `through`)` when the year began before the start
/// and a month of it before the start was at 5 %. A resident that acquired the status in the month
/// before the start or later had no preferential income before it (ПКУ пп. 170.14¹.2: 5 % applies
/// from the month after acquiring), so nothing is missing.
fn before_start(
    ctx: &dyn PostingReads,
    org: &Id,
    through: NaiveDate,
) -> Result<Option<(NaiveDate, NaiveDate, NaiveDate)>> {
    // saturate: 1 January of the year of a date always exists
    let jan1 = NaiveDate::from_ymd_opt(through.year(), 1, 1).unwrap_or(through);
    let Some(start) = engine::closing::accounting_start(ctx, org)?.filter(|s| *s > jan1) else {
        return Ok(None);
    };
    // saturate: the start is after 1 January, so it has a day before
    let eve = start.pred_opt().unwrap_or(start).min(through);
    // The status is taken on the date of the control: the first month at 5 % is the month after
    // acquiring it.
    let Some(regime) = month_regime(ctx, org, Period::of(through))? else {
        return Ok(None);
    };
    if Period::of(regime.status_date) >= Period::of(eve) {
        return Ok(None);
    }
    Ok(Some((start, jan1, eve)))
}

/// The note of the report. The limit belongs to the person, over all the residents (ЗІР 103.02
/// № 40122, a position of the tax authority, not a norm: «Розмір 240 тисяч євро … застосовується до
/// сукупного доходу по усім гіг-контрактам»), but chekchek counts only what this organization
/// accrued.
pub const OWN_INCOME_ONLY: &str = "Враховано лише дохід, нарахований цією організацією. Ліміт 240 000 € — на особу за календарний рік за всіма доходами у вигляді зарплати й винагороди за гіг-контрактами від резидентів Дія Сіті разом (так пояснює ДПС: ЗІР, категорія 103.02, № 40122 — позиція податкового органу, не норма): дохід спеціаліста від інших резидентів програма не знає.";

/// The notice about the specialists without opening income ([`BeforeStart::missing`]), shared by
/// the closing step and the limit report. `None` if nobody is missing.
pub fn before_start_notice(b: &BeforeStart) -> Option<engine::notice::Notice> {
    if b.missing.is_empty() {
        return None;
    }
    let text = format!(
        "Облік у програмі ведеться з {}: дохід за {}–{} не враховано — {}. Ліміт річний (пп. 170.14¹.3 ПКУ), тож без цього доходу перевищення програма може не побачити. Внесіть документом «Дохід спеціалістів Дія Сіті до початку обліку» (Зарплата) дохід за ставкою 5 %, нарахований цим спеціалістам з 1 січня, — з додатка 4ДФ попередньої програми (ознаки 101 і 102 з податком 5 %); без доходу за ставкою 18 % за пп. 170.14¹.4–170.14¹.6. «Початкові дані для середнього заробітку» до ліміту не беруться: у них інша база й немає ставки ПДФО",
        kernel::format_date_ua(b.start),
        kernel::format_date_ua(b.from),
        kernel::format_date_ua(b.to),
        b.missing.join(", "),
    );
    Some(engine::notice::Notice::new(
        crate::payroll::rules::notices::PayrollNotice::DiiaLimitBeforeStart,
        text + ".",
    ))
}

/// Text of the warning about the excess of the limit.
pub fn limit_message(c: &LimitControl, l: &LimitLine) -> String {
    format!(
        "{}: дохід спеціаліста Дія Сіті за {} рік {} перевищує річний ліміт {} € ({} грн за курсом НБУ {} на 1 січня) на {} грн. {}",
        l.name,
        c.year,
        fmt_amount(l.income),
        group(c.limit_eur),
        fmt_amount(c.limit),
        // The NBU format «48,9000» (`FxRate: Display`).
        c.rate,
        fmt_amount(l.excess),
        if crate::payroll::domain::diia_decisions::LIMIT_AGENT_WITHHOLDS_EXCESS {
            "З частини понад ліміт утримується ПДФО 18 %."
        } else {
            "Податковий агент і далі утримує ПДФО 5 %; дохід понад ліміт оподатковується за ставкою 18 % — особа декларує його сама (пп. 170.14¹.3 ПКУ)."
        }
    )
}

/// Warnings of an accrual document (payroll, gig act) about the annual limit for the employees
/// of `rows` (`(employee, preferential income of the document)`), when month `p` is preferential.
pub fn limit_warnings(
    ctx: &dyn PostingReads,
    doc: &Document,
    p: Period,
    rows: &[(Id, Amount)],
    field: &str,
) -> Result<Vec<engine::notice::Notice>> {
    if rows.is_empty() || preferential_rate(ctx, &doc.org, p)?.is_none() {
        return Ok(Vec::new());
    }
    let Some(c) = limit_control(
        ctx,
        &doc.org,
        p.last_day().max(doc.date),
        Some(AnyDocRef(doc.id)),
        rows,
    )?
    else {
        return Ok(Vec::new());
    };
    let mut persons = std::collections::BTreeSet::new();
    for (e, _) in rows {
        persons.insert(Employee::load(ctx, e)?.person_key());
    }
    let mut out = Vec::new();
    for l in c.lines.iter().filter(|l| l.excess.is_positive()) {
        if persons.contains(&l.person_key) {
            // There is one rule for the limit: the month closing warns with the same code
            // (`payroll.diia_limit_exceeded`, ПКУ пп. 170.14¹.3).
            out.push(engine::notice::Notice::on(
                crate::payroll::rules::notices::PayrollClosingNotice::DiiaLimitExceeded,
                FieldError::new(field, limit_message(&c, l)),
            ));
        }
    }
    Ok(out)
}
