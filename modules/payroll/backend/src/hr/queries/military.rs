//! Read queries of an organization's military registration (Порядок військового обліку, постанова
//! КМУ від 30.12.2022 № 1487): who is liable and registered on a date, the reconciliations with the
//! ТЦК and their deadline, the reservation of employees and its salary criterion, the rows of the
//! journal of checks and of the control report, and the closing diagnostics.

use crate::hr::model::catalogs::critical_decision::CriticalDecision;
use crate::hr::rules::notices::HrClosingNotice;
use chrono::{Datelike, NaiveDate};
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{Ref, ReportRowValues, TypedRow};
use kernel::dates;

use crate::domain::text::fmt_date;
use crate::hr::documents::military_reconciliation::{
    DiscrepancyRow, MILITARY_RECONCILIATION, MilitaryReconciliationHeader, ReconciliationKind,
    T_DISCREPANCIES,
};
use crate::hr::documents::reservation::{RESERVATION, RESERVATIONS_REGISTER, ReservationStatus};
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::model::catalogs::person::{MilitaryCategory, MilitaryRow, military_on};
use crate::hr::model::norms::keys as norms_keys;
use crate::hr::queries::employment::Timeline;
use crate::hr::registers::hr_reservations::ReservationRecord;
use crate::hr::reports::hr_military_control::{
    MilitaryControlRow, STATE_LABEL, tone_of, with_tone,
};
use crate::model::settings::EXPIRING_SOON_DAYS;
use crate::payroll::{Kinds, WageFund};

pub const RECONCILIATION_DEADLINE: &str = norms_keys::RECONCILIATION_DEADLINE.code();

pub(crate) fn label(values: &[(&str, &str)], code: &str) -> String {
    values
        .iter()
        .find(|v| v.0 == code)
        .map_or_else(|| code.to_string(), |v| v.1.to_string())
}

pub(crate) fn person_item(ctx: &dyn engine::BoundedReads, emp: &Employee) -> Result<CatalogItem> {
    emp.person_card(ctx)
}

/// Staff employees working on a date who are on military registration: `(employee, row)`.
pub fn registered_on(ctx: &ReadCtx<'_>, org: &Id, date: NaiveDate) -> Result<Vec<(Employee, Row)>> {
    let mut out = Vec::new();
    for emp in Employee::list(ctx, org)? {
        if emp.employment.is_contractor() {
            continue;
        }
        if !Timeline::load(ctx, org, &emp)?.is_employed_on(date) {
            continue;
        }
        let person = person_item(ctx, &emp)?;
        if let Some(m) = military_on(&person, date)?
            && liable_row(&m)?
        {
            out.push((emp, m));
        }
    }
    Ok(out)
}

/// Posted reconciliations of `from..=to`.
pub fn reconciliations(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<Document>> {
    if ctx.app().document_meta(MILITARY_RECONCILIATION).is_none() {
        return Ok(Vec::new());
    }
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![MILITARY_RECONCILIATION.into()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    Ok(docs
        .into_iter()
        .filter(|d| d.date >= from && d.date <= to)
        .collect())
}

/// The deadline of the reconciliation with the ТЦК in the year of `date` (п. 46 Порядку
/// № 1487: 1 December; the parameter `hr.military_reconciliation_deadline` as `MM-DD`).
pub fn reconciliation_deadline(ctx: &ReadCtx<'_>, date: NaiveDate) -> Result<Option<NaiveDate>> {
    // Before the redaction of постанова № 812 the Порядок had no fixed term in the year.
    let Some(mmdd) = norms_keys::RECONCILIATION_DEADLINE.on(ctx, date)? else {
        return Ok(None);
    };
    mmdd.split_once('-')
        .and_then(|(m, d)| Some((m.trim().parse().ok()?, d.trim().parse().ok()?)))
        .and_then(|(m, d)| NaiveDate::from_ymd_opt(date.year(), m, d))
        .map(Some)
        .ok_or_else(|| {
            Error::internal(format!(
                "норма «{}» має значення «{mmdd}», а не день і місяць ММ-ДД",
                norms_keys::RECONCILIATION_DEADLINE.code()
            ))
        })
}

/// The state of the reconciliations in the year of `date`.
#[derive(Debug, Clone, PartialEq)]
pub struct ReconciliationDue {
    /// No reconciliation with the ТЦК (or electronic) in the year and the date is from 01.11.
    pub tck_missing: bool,
    pub deadline: NaiveDate,
    /// No internal check in the year and the date is from the deadline.
    pub internal_missing: bool,
}

pub fn reconciliation_due(
    ctx: &ReadCtx<'_>,
    org: &Id,
    date: NaiveDate,
) -> Result<Option<ReconciliationDue>> {
    if registered_on(ctx, org, date)?.is_empty() {
        return Ok(None);
    }
    let year_start = dates::first_day_of_year(date);
    let year_end = dates::last_day_of_year(date);
    let done = reconciliations(ctx, org, year_start, year_end)?;
    let Some(deadline) = reconciliation_deadline(ctx, date)? else {
        return Ok(None);
    };
    let warn_from = deadline
        .checked_sub_months(chrono::Months::new(1))
        // saturate: calendar arithmetic on a date the program accepts (kernel::MIN_YEAR…MAX_YEAR)
        // cannot fail; the fallback is never taken
        .unwrap_or(deadline);
    // A blank kind counts as none; a damaged one is an error of the field.
    let has = |pred: fn(ReconciliationKind) -> bool| -> Result<bool> {
        for d in &done {
            if d.date <= date
                && d.header
                    .read(MilitaryReconciliationHeader::F.kind)?
                    .is_some_and(pred)
            {
                return Ok(true);
            }
        }
        Ok(false)
    };
    Ok(Some(ReconciliationDue {
        tck_missing: date >= warn_from && !has(ReconciliationKind::with_tck)?,
        deadline,
        internal_missing: date >= deadline && !has(|k| k == ReconciliationKind::Internal)?,
    }))
}

/// The reservation record of an employee in force on a date.
#[derive(Debug, Clone, PartialEq)]
pub struct ReservationState {
    pub status: String,
    pub valid_to: Option<NaiveDate>,
    pub decision: Option<Id>,
    pub doc: Option<Id>,
}

pub fn reservation_on(
    ctx: &ReadCtx<'_>,
    org: &Id,
    employee: Ref<engine::kinds::Employee>,
    date: NaiveDate,
) -> Result<Option<ReservationState>> {
    let Some(r) = ctx.slice_last(
        RESERVATIONS_REGISTER,
        Some(org),
        date,
        &[&employee.to_string()],
    )?
    else {
        return Ok(None);
    };
    // The values of the record: a blank one counts as none; a damaged one is an error of its field.
    let f = ReservationRecord::F;
    let empty = Row::new();
    // saturate: the program wrote this value itself (an id, a date, a code in its own JSON); an
    // unreadable one is treated as missing
    let v = r.value.as_object().unwrap_or(&empty);
    Ok(Some(ReservationState {
        status: v.read_or_default(f.status)?,
        valid_to: v.read(f.valid_to)?,
        decision: v.read(f.decision)?.map(|d| d.id()),
        doc: v.read(f.doc)?.map(|d| d.id()),
    }))
}

/// The salary of the month for the reservation criterion: the accruals of `p` (all documents, retro
/// included) that are wages in the meaning of the law. Since абз. 3 п. 8 Порядку № 76 says
/// «нарахована щомісячна заробітна плата» and does not say what it consists of, the term of ст. 2
/// Закону «Про оплату праці» applies: the basic and the additional wage and the incentive and
/// compensation payments, as in the wage fund of Інструкція зі статистики заробітної плати № 5
/// (розд. 2: the vacation pay is in it, пп. 2.2.12). The payments of розд. 3 (sick pay, п. 3.2,
/// 3.3; maternity; severance; one-off aid) are not wages.
pub fn month_salary(ctx: &ReadCtx<'_>, org: &Id, p: Period) -> Result<Vec<(Id, Amount)>> {
    let kinds = Kinds::load(ctx)?;
    let f = crate::payroll::AccrualMove::F;
    let rows = ctx.turnovers(
        crate::payroll::ACCRUALS,
        org,
        p.first_day(),
        // The accruals for the month of action recorded any time later (retro included).
        kernel::dates::open_end(),
        &DimFilter::new().dim(f.action_period, &p),
        &[f.employee.name(), f.kind.name()],
        Periodicity::None,
    )?;
    let mut out: Vec<(Id, Amount)> = Vec::new();
    for r in rows {
        let (Some(e), Some(k)) = (
            engine::stored_id(r.dim(f.employee.name()), "вимір «Працівник» регістра")?,
            engine::stored_id(r.dim(f.kind.name()), "вимір «Вид нарахування» регістра")?,
        ) else {
            continue;
        };
        let Some(kind) = kinds.get(&k) else { continue };
        if kind.wage_fund == WageFund::Outside {
            continue;
        }
        let a = r.net_amount(f.amount.name())?;
        match out.iter_mut().find(|x| x.0 == e) {
            Some(x) => x.1 += a,
            None => out.push((e, a)),
        }
    }
    Ok(out)
}

/// The minimum wage on a date, the base of the multiples in the reservation criteria.
pub fn min_wage_on(ctx: &ReadCtx<'_>, date: NaiveDate) -> Result<Amount> {
    crate::payroll::min_wage(ctx, date)
}

/// The salary threshold of a reserved employee for the month: multiple × minimum wage on the
/// first day of the month.
pub fn salary_threshold(ctx: &ReadCtx<'_>, p: Period) -> Result<(Decimal, Amount)> {
    // Before абз. 3 п. 8 Порядку № 76 (01.12.2024) the Порядок set no threshold of the salary.
    let Some(mult) = norms_keys::RESERVATION_SALARY_MULT.on(ctx, p.first_day())? else {
        return Ok((Default::default(), Amount::ZERO));
    };
    let mult = mult.exact().decimal();
    let mzp = min_wage_on(ctx, p.first_day())?;
    Ok((mult, Amount::new(mzp.decimal() * mult)))
}

/// The salary threshold for the month of an employee reserved by `decision`: [`salary_threshold`],
/// except that an enterprise whose decision is marked «Територія бойових дій або тимчасово
/// окупована» takes the multiple of the exception (абз. 4 п. 8 Порядку № 76, the norm
/// `hr.reservation_mult_exceptions`).
pub fn threshold_of(ctx: &ReadCtx<'_>, p: Period, decision: Option<Id>) -> Result<Amount> {
    let (general, threshold) = salary_threshold(ctx, p)?;
    if threshold.is_zero() || !combat_territory(ctx, decision)? {
        return Ok(threshold);
    }
    match norms_keys::reservation_mult_exception(
        ctx,
        p.first_day(),
        norms_keys::ReservationException::CombatTerritory,
        norms_keys::ReservationCriterion::Salary,
    )? {
        // The minimum wage of the month is the general threshold over its multiple.
        Some(m) => Ok(Amount::new(threshold.decimal() / general * m.decimal())),
        None => Ok(threshold),
    }
}

/// Whether the decision on the criticality is marked «Територія бойових дій або тимчасово
/// окупована».
pub fn combat_territory(ctx: &ReadCtx<'_>, decision: Option<Id>) -> Result<bool> {
    let Some(d) = decision else {
        return Ok(false);
    };
    let f = crate::hr::model::catalogs::critical_decision::CriticalDecisionData::F;
    Ok(match ctx.catalog_item_opt(&d)? {
        Some(item) => item.data.read(f.combat_territory)? == Some(true),
        None => false,
    })
}

/// Why the enterprise of `decision` is exempt from the criterion on `date`: it is a Дія Сіті
/// resident on `regime_on` (by the organization's tax regime), or the decision has a kind in
/// «Виняток з порогу зарплати заброньованих». Either counts only when the norm
/// `hr.reservation_salary_exemptions` lists the kind for the criterion on `date` (абз. 3 п. 8
/// Порядку № 76 for the salary of the reserved, абз. 2 пп. 6 п. 2 Критеріїв for the average
/// salary). `None` means the criterion applies; the text names the kind, for the explanation.
pub fn exemption_of(
    ctx: &ReadCtx<'_>,
    org: &Id,
    decision: Option<Ref<CriticalDecision>>,
    date: NaiveDate,
    regime_on: NaiveDate,
    criterion: norms_keys::ReservationCriterion,
) -> Result<Option<String>> {
    use norms_keys::{ReservationExemption, reservation_exempt};
    if ctx.tax_regime(org, regime_on)?.is_resident()
        && reservation_exempt(ctx, date, ReservationExemption::DiiaCity, criterion)?
    {
        return Ok(Some("резидент Дія Сіті".into()));
    }
    let Some(d) = decision else {
        return Ok(None);
    };
    let f = crate::hr::model::catalogs::critical_decision::CriticalDecisionData::F;
    let Some(kind) = ctx
        .catalog_item_opt(&d.id())?
        .map(|item| item.data.read(f.salary_exemption))
        .transpose()?
        .flatten()
    else {
        return Ok(None);
    };
    if !reservation_exempt(ctx, date, kind.norm_code(), criterion)? {
        return Ok(None);
    }
    let label = kind.label();
    let mut chars = label.chars();
    Ok(Some(match chars.next() {
        Some(c) => c.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }))
}

/// A decimal as written in Ukrainian text: `2,5`.
pub fn comma(d: Decimal) -> String {
    d.normalize().to_string().replace('.', ",")
}

/// A line of the journal of military registration checks (додаток 21 Порядку № 1487): one
/// reconciliation document.
#[derive(engine::typed::ReportRow, Debug, Clone, PartialEq)]
pub struct JournalRow {
    #[column(label = "Дата перевірки (звіряння)")]
    pub date: NaiveDate,
    #[column(label = "Посада, ініціали та прізвище особи, яка провела перевірку (звіряння)")]
    pub checked_by: String,
    #[column(label = "Результати перевірки (звіряння), недоліки, висновки та пропозиції")]
    pub result: String,
    #[column(label = "Рішення керівника")]
    pub decision: String,
    #[column(label = "Відмітка про усунення виявлених недоліків")]
    pub fixed: String,
    #[column(label = "Вид")]
    pub kind: String,
    #[column(label = "Документ")]
    pub document: String,
}

pub fn journal_columns() -> Vec<Column> {
    JournalRow::columns()
}

/// The person who checked the lists, as the column of the journal names them: «Найменування посади,
/// ініціали (ініціал власного імені) та прізвище особи, яка провела перевірку (звіряння)» (додаток
/// 9 до Порядку № 1487, графа 2). The form belongs to a normative act, so its wording is followed;
/// whether the edition of the form puts «ініціал власного імені» before the surname is
/// **(unverified)**. The result is the position on the date of the check («Фізична особа —
/// підприємець» for the entrepreneur himself) and «О. Коваль» from the person card
/// ([`kernel::PrescribedBlank::MilitaryJournal`]). It is blank if there is no person (a draft) or
/// the record is gone.
fn checker(ctx: &ReadCtx<'_>, d: &Document) -> Result<String> {
    let f = MilitaryReconciliationHeader::F;
    // A draft without the person prints a blank cell to be filled in by hand.
    let Some(person) = d.header.read(f.checked_by)? else {
        return Ok(String::new());
    };
    let Some(s) = engine::people::person_signatory(ctx, &d.org, Some(person), d.date)? else {
        return Ok(String::new());
    };
    let name = kernel::SignatoryName::on_blank(&s.full(), kernel::PrescribedBlank::MilitaryJournal);
    Ok([s.position.trim(), name.as_str()]
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" "))
}

/// One line of the journal for a reconciliation document.
pub fn journal_row(ctx: &ReadCtx<'_>, d: &Document) -> Result<ReportRow> {
    let f = MilitaryReconciliationHeader::F;
    let text =
        |id: engine::typed::FieldId<String, _>| -> Result<String> { d.header.read_or_default(id) };
    let kind = d
        .header
        .read(f.kind)?
        .map(|k| k.label().to_string())
        // saturate: text for the user: a missing value shows as empty text
        .unwrap_or_default();
    let tck = d
        .header
        .read(f.tck)?
        .map(|t| ctx.repr(&t.id().to_string()))
        .transpose()?
        // saturate: an optional value that was not entered means none (0 / empty), as the form
        // shows it
        .unwrap_or_default();
    let mut open = 0;
    for r in d.rows(T_DISCREPANCIES) {
        if !r.read(DiscrepancyRow::F.fixed)?.is_some_and(|b| b) {
            open += 1;
        }
    }
    let total = d.rows(T_DISCREPANCIES).len();
    let mut result = text(f.result)?.trim().to_string();
    if total > 0 {
        let s = format!("розбіжностей: {total}, не виправлено: {open}");
        result = if result.is_empty() {
            s
        } else {
            format!("{result}; {s}")
        };
    }
    let fixed = match d.header.read(f.fixed_on)? {
        Some(f) => format!("усунуто {}", fmt_date(f)),
        None if total > 0 && open == 0 => "усунуто".into(),
        None => String::new(),
    };
    let stamped = d
        .header
        .read(f.stamped_on)?
        .map(|s| format!("; витяг «звірено» від {}", fmt_date(s)))
        // saturate: text for the user: a missing value shows as empty text
        .unwrap_or_default();
    let row = JournalRow {
        date: d.date,
        checked_by: checker(ctx, d)?,
        result,
        decision: text(f.decision)?,
        fixed,
        kind: format!(
            "{kind}{}{stamped}",
            if tck.is_empty() {
                String::new()
            } else {
                format!(" ({tck})")
            }
        ),
        document: format!("{} від {}", d.number, fmt_date(d.date)),
    };
    Ok(ReportRow::of(0, &row).drill(JournalRow::F.document, Drill::document(d.id)))
}

/// Additional rows of `hr.military_control`: the reconciliations of the year,
/// deferrals and reservations that end within the setting [`EXPIRING_SOON_DAYS`] (30 days by
/// default).
pub fn control_rows(ctx: &ReadCtx<'_>, org: &Id, date: NaiveDate) -> Result<Vec<ReportRow>> {
    // The cells of the report's columns, by its row; only those that a check has.
    let c = MilitaryControlRow::F;
    let (check, name, deadline) = (c.check.name(), c.name.name(), c.deadline.name());
    let mut out = Vec::new();
    if let Some(due) = reconciliation_due(ctx, org, date)? {
        if due.tck_missing {
            let error = date > due.deadline;
            out.push(
                with_tone(
                    ReportRow::new(0)
                        .cell(check, "Звіряння з ТЦК")
                        .cell(deadline, due.deadline),
                    tone_of(error),
                )
                .put(&STATE_LABEL, &
                        format!(
                            "за {} рік звіряння не проведено: для ТЦК іншої території — не пізніше {} (п. 46 Порядку № 1487); для свого ТЦК — за графіком звіряння, не рідше одного разу на рік (абз. 13 п. 34)",
                            date.year(),
                            fmt_date(due.deadline)
                        ),
                    ),
            );
        }
        if due.internal_missing {
            out.push(
                with_tone(
                    ReportRow::new(0).cell(check, "Внутрішня перевірка"),
                    tone_of(false),
                )
                .put(&STATE_LABEL, &
                        format!(
                            "за {} рік не перевірено списки за військово-обліковими документами (п. 34 Порядку № 1487)",
                            date.year()
                        ),
                    ),
            );
        }
    }
    let soon = kernel::dates::add_days(date, EXPIRING_SOON_DAYS.get(ctx)?.get());
    for (emp, m) in registered_on(ctx, org, date)? {
        if let Some(to) = m.read(MilitaryRow::F.deferral_to)?
            && to <= soon
        {
            out.push(
                with_tone(
                    ReportRow::new(0)
                        .cell(check, "Відстрочка")
                        .cell(name, &emp.name)
                        .cell(deadline, to),
                    tone_of(to < date),
                )
                .put(
                    &STATE_LABEL,
                    &if to < date {
                        format!(
                            "відстрочка закінчилася {}: оновіть облікові дані",
                            fmt_date(to)
                        )
                    } else {
                        format!("відстрочка спливає {}", fmt_date(to))
                    },
                ),
            );
        }
        if let Some(st) = reservation_on(ctx, org, emp.reference(), date)?
            && st.status == ReservationStatus::Granted.code()
            && let Some(to) = st.valid_to
            && to <= soon
        {
            let mut row = with_tone(
                ReportRow::new(0)
                    .cell(check, "Бронювання")
                    .cell(name, &emp.name)
                    .cell(deadline, to),
                tone_of(to < date),
            )
            .put(
                &STATE_LABEL,
                &if to < date {
                    format!("строк бронювання минув {}", fmt_date(to))
                } else {
                    format!("бронювання спливає {}", fmt_date(to))
                },
            );
            if let Some(d) = st.doc {
                row = row.drill(name, Drill::document(d));
            }
            out.push(row);
        }
    }
    Ok(out)
}

/// Closing diagnostics: `tck_reconciliation_missing`, `reservation_salary_low`.
pub fn diagnostics(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<Vec<Diagnostic>> {
    let mut out = Vec::new();
    let end = period.last_day();
    if let Some(due) = reconciliation_due(ctx, org, end)?
        && due.tck_missing
    {
        out.push(
            Diagnostic::from(
                Notice::new(
                    HrClosingNotice::TckReconciliationMissing,
                format!(
                    "За {} рік не проведено звіряння військового обліку з ТЦК: для ТЦК іншої території — не пізніше {} (п. 46), для свого ТЦК — за графіком",
                    end.year(),
                    fmt_date(due.deadline)
                ),
            )
                .cause("абз. 13 п. 34, пп. 45, 46 Порядку № 1487: звіряння зі своїм ТЦК — за графіком, не рідше одного разу на рік; для ТЦК іншої території — не пізніше 1 грудня"),
            )
            .until(due.deadline),
        );
    }
    // абз. 3 п. 8 Порядку № 76: exempt enterprises (a resident of Дія Сіті, or the kinds of the
    // norm `hr.reservation_salary_exemptions` marked in the decision) have no threshold.
    if ctx.app().document_meta(RESERVATION).is_some() {
        let salaries = month_salary(ctx, org, period)?;
        let (_, threshold) = salary_threshold(ctx, period)?;
        if threshold.is_positive() {
            for emp in Employee::list(ctx, org)? {
                let Some(st) = reservation_on(ctx, org, emp.reference(), end)? else {
                    continue;
                };
                if st.status != ReservationStatus::Granted.code()
                    || st.valid_to.is_some_and(|v| v < period.first_day())
                {
                    continue;
                }
                if exemption_of(
                    ctx,
                    org,
                    st.decision.map(Ref::new),
                    period.first_day(),
                    end,
                    norms_keys::ReservationCriterion::Salary,
                )?
                .is_some()
                {
                    continue;
                }
                let threshold = threshold_of(ctx, period, st.decision)?;
                let salary = salaries
                    .iter()
                    .find(|x| x.0 == emp.id)
                    // saturate: an optional value that was not entered means none (0 / empty), as the form
                    // shows it
                    .map_or(Amount::ZERO, |x| x.1);
                if salary < threshold {
                    out.push(
                        Notice::new(
                            HrClosingNotice::ReservationSalaryLow,
                            format!(
                                "Зарплата заброньованого «{}» за {} — {} менше порогу {}: ризик анулювання бронювання",
                                emp.name,
                                period.label_ua(),
                                crate::domain::text::fmt_amount(salary),
                                crate::domain::text::fmt_amount(threshold)
                            ),
                        )
                        .cause("абз. 3 п. 8 Порядку бронювання, постанова КМУ № 76 (поріг — норма «Бронювання: мінімальна зарплата працівника, кількість МЗП» з датою дії)")
                        .into(),
                    );
                }
            }
        }
    }
    Ok(out)
}

/// Whether a man born on `birth` is subject to military registration on `on`: from the year in
/// which he turns 17 (ч. 3 ст. 14 Закону № 2232-XII — взяття на облік призовників) until the age
/// limit of the reserve, 60 years (ч. 2–4 ст. 28; 65 only for the higher officers, whose rank the
/// card may not show). On the day he reaches the limit he is removed from registration (абз. 1
/// п. 35 Порядку № 1487). The bounds are the dated norms `hr.military_registration_age_from` and
/// `hr.military_reserve_age_limit`. Before 01.04.2014 the limit depended on the rank (ст. 28 as
/// worded before), so it is not in force: the program excludes nobody by age, and the accountant
/// marks it by hand ([`crate::hr::model::norms::keys::MILITARY_AGE_LIMIT_BEFORE_2014`]).
pub fn of_military_age(
    ctx: &dyn engine::BoundedReads,
    birth: NaiveDate,
    on: NaiveDate,
) -> Result<bool> {
    Ok(MilitaryAges::on(ctx, on)?.admit(birth, on))
}

/// The bounds of [`of_military_age`] on a date: the age from which a man is registered, counted
/// from the year in which he reaches it, and the age limit of the reserve (`None` if it is not in
/// force, and then nobody is excluded by age).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MilitaryAges {
    pub from: u32,
    pub limit: Option<u32>,
}

impl MilitaryAges {
    /// The bounds in force on `on` (the norms `hr.military_registration_age_from`,
    /// `hr.military_reserve_age_limit`).
    pub fn on(ctx: &dyn engine::BoundedReads, on: NaiveDate) -> Result<Self> {
        use crate::hr::model::norms;
        Ok(Self {
            from: norms::keys::MILITARY_AGE_FROM.on(ctx, on)?,
            limit: norms::keys::MILITARY_AGE_LIMIT.on(ctx, on)?,
        })
    }

    /// Whether a man born on `birth` is within these ages on `on`.
    pub fn admit(self, birth: NaiveDate, on: NaiveDate) -> bool {
        let below_limit = match self.limit {
            Some(limit) => {
                i64::from(crate::hr::model::person::age_on(birth, on)) < i64::from(limit)
            }
            None => true,
        };
        i64::from(on.year() - birth.year()) >= i64::from(self.from) && below_limit
    }
}

/// What the employer's military registration requires of an employment record on a date. The
/// control report «Контроль військового обліку», the hire warning ([`military_data_missing`]) and
/// the demo data all use this one rule. The registration covers employees (not a contractor or a
/// gig specialist), citizens of Ukraine (ст. 1 Закону № 2232-XII) and, by the sex on the card, men
/// (a woman only with a medical or pharmaceutical speciality or of her own will, ч. 11 ст. 1, which
/// the program does not know), from the year they turn 17 to the age limit of the reserve
/// ([`of_military_age`]). An unknown birth date or sex does not exclude the person: the card is
/// asked for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MilitaryDuty {
    /// Not subject to the registration of the employer.
    NotSubject,
    /// A row of «Військовий облік» is in force on the date (any category, «Не перебуває на
    /// військовому обліку» included).
    Recorded,
    /// A man within the ages who has no «Військовий облік» row.
    Missing,
    /// No birth date on the card, so it is unknown whether the person is within the ages.
    NoBirthDate,
    /// No sex on the card, so it is unknown whether the person is a man.
    NoSex,
}

impl MilitaryDuty {
    /// The card lacks something the registration needs.
    pub fn asks_for_data(self) -> bool {
        matches!(self, Self::Missing | Self::NoBirthDate | Self::NoSex)
    }
}

/// [`MilitaryDuty`] of `emp` on `on`.
pub fn military_duty(
    ctx: &dyn engine::BoundedReads,
    emp: &Employee,
    on: NaiveDate,
) -> Result<MilitaryDuty> {
    if emp.employment.is_contractor() {
        return Ok(MilitaryDuty::NotSubject);
    }
    if military_on(&person_item(ctx, emp)?, on)?.is_some() {
        return Ok(MilitaryDuty::Recorded);
    }
    let info = crate::hr::model::person::PersonInfo::of(ctx, emp)?;
    let sex = match info.sex {
        crate::hr::model::person::PersonSex::Card(sex) => Some(sex),
        crate::hr::model::person::PersonSex::Unknown => None,
    };
    person_duty(
        info.citizen_ua,
        sex,
        info.birth_date,
        || MilitaryAges::on(ctx, on),
        on,
    )
}

/// The [`MilitaryDuty`] of a person card that has no «Військовий облік» row, judged by the card
/// alone: a citizen of Ukraine, a man by the card, within the ages ([`MilitaryAges`], read only
/// when the age decides); an unknown birth date or sex asks for it. [`military_duty`] adds the
/// employment; the demo data reads it for a card before its first save (`setup::demo::military`).
pub fn person_duty(
    citizen_ua: bool,
    sex: Option<engine::accounting::people::person::Sex>,
    birth: Option<NaiveDate>,
    ages: impl FnOnce() -> Result<MilitaryAges>,
    on: NaiveDate,
) -> Result<MilitaryDuty> {
    use engine::accounting::people::person::Sex;
    if !citizen_ua || sex == Some(Sex::Female) {
        return Ok(MilitaryDuty::NotSubject);
    }
    Ok(match birth {
        None => MilitaryDuty::NoBirthDate,
        Some(birth) if !ages()?.admit(birth, on) => MilitaryDuty::NotSubject,
        Some(_) if sex.is_some() => MilitaryDuty::Missing,
        Some(_) => MilitaryDuty::NoSex,
    })
}

/// The warning (not an error) about an employee hired on `on` without military registration data in
/// the person card. Such an employee is left out of the notice to the ТЦК
/// ([`crate::hr::documents::tck_notice::pending`] takes only persons who are on military
/// registration), so the program has to say it. It is shown when registration is possible: a
/// citizen of Ukraine on a staff contract; not a woman by the card (a woman is registered only with
/// a medical or pharmaceutical speciality or of her own will — ч. 11 ст. 1 Закону № 2232-XII —
/// which the program does not know); by the birth date of the card, from the year of 17 (ч. 3
/// ст. 14 Закону № 2232-XII) to the age limit of the reserve, 60 (ч. 2–4 ст. 28); an unknown sex or
/// birth date does not exclude the employee. Any row of the table «Військовий облік» in force on
/// `on`, «Не перебуває на військовому обліку» included, counts as the data filled in. The notice of
/// a hire is due within 7 days of the order (`hr.tck_notice_days`, абз. 5 п. 34 Порядку № 1487:
/// «подання у семиденний строк з дня видання наказу про прийняття на роботу … повідомлень про зміну
/// облікових даних»).
pub fn military_data_missing(
    ctx: &dyn engine::BoundedReads,
    emp: &Employee,
    on: NaiveDate,
) -> Result<Option<Notice>> {
    use crate::hr::model::norms;
    if !military_duty(ctx, emp, on)?.asks_for_data() {
        return Ok(None);
    }
    // The term of the hire notice on the date (`hr.tck_notice_days`). For a date before the first
    // version, the warning has no term: the data still have to be filled in.
    let notice = match norms::keys::TCK_NOTICE_DAYS.version(ctx, on)? {
        Some((days, _)) => {
            let days = days.get();
            let term = if days == 7 {
                "семиденний".to_string()
            } else {
                format!("{days}-денний")
            };
            format!(
                ": повідомлення до ТЦК про прийняття подається в {term} строк з дня видання наказу (абз. 5 п. 34 Порядку військового обліку, постанова КМУ № 1487)"
            )
        }
        None => String::new(),
    };
    let name = person_item(ctx, emp)?.name;
    Ok(Some(Notice::new(
        HrClosingNotice::MilitaryDataMissing,
        format!(
            "У картці фізичної особи «{name}» не заповнено дані військового обліку на {}. Якщо працівник — призовник, військовозобов'язаний або резервіст, внесіть облікові дані з військово-облікового документа в таблицю «Військовий облік»{notice}. Якщо працівник не перебуває на військовому обліку, зазначте це в тій самій таблиці",
            fmt_date(on)
        ),
    )))
}

/// Whether a category on military registration needs a notice (Порядок № 1487, п. 34); an unknown
/// or blank code does not.
pub fn liable(category: &str) -> bool {
    MilitaryCategory::parse(category).is_some_and(liable_category)
}

/// A category on military registration that needs a notice (Порядок № 1487, п. 34).
pub fn liable_category(category: MilitaryCategory) -> bool {
    match category {
        MilitaryCategory::Conscript | MilitaryCategory::Liable | MilitaryCategory::Reservist => {
            true
        }
        MilitaryCategory::Removed | MilitaryCategory::Excluded | MilitaryCategory::NotLiable => {
            false
        }
    }
}

/// Whether a row of «Військовий облік» is of a category that needs a notice ([`liable`]).
pub fn liable_row(row: &Row) -> Result<bool> {
    Ok(row
        .read(MilitaryRow::F.category)?
        .is_some_and(liable_category))
}
