//! The personal file of an employee («Особова справа», `hr.personalCard.get`, the length of
//! service) and the data of the personal card П-2 (типова форма № П-2, наказ Держкомстату і
//! Міноборони від 25.12.2009 № 495/656).
//!
//! Length of service: the periods of the person's `tenure` table (insurance / general) are united
//! with the employment periods in the organizations of the database, overlaps counted once, in
//! years, months and days: full years, then full months, then the remaining days (правило ПФУ «30
//! днів = місяць, 12 місяців = рік», unverified). The percentage of sick pay follows пп. 1–4 ч. 1
//! ст. 17 Закону № 1105-XIV, with the bands of the norm `payroll.sick_pay_scale` on the date: 50 %
//! «до трьох років», 60 % «від трьох до п'яти», 70 % «від п'яти до восьми», 100 % «понад вісім»;
//! exactly 3 and 5 years give the higher percentage, and exactly 8 gives 70 %.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use engine::prelude::*;
use kernel::OnDate;
use schemars::JsonSchema;
use serde::Serialize;

use crate::domain::text::fmt_date;
use engine::kinds::Organization;
use engine::people::person::Person;
use engine::typed::{FieldEnum, Kind, Ref, TypedRow};

use crate::hr::model::catalogs::employee::{ContractKind, EMPLOYEE, Employee};
use crate::hr::model::catalogs::person::{self, TENURE, TenureRow};
use crate::hr::queries::employment::{Absences, Timeline};
use crate::hr::queries::{events, vacation_rights};
use crate::hr::registers::payroll_hr::{HR_REGISTER, HrTermsRecord};

/// The personal file of an employee on a date (`hr.personalCard.get`, the data of the personal card
/// П-2).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "HrPersonalCard")]
pub struct PersonalCard {
    pub employee: CardEmployee,
    /// The card of the natural person (its fields as `meta.catalogTypes` describes `person`) with
    /// its `name`; every employee has one.
    pub person: Value,
    /// The employment terms in force on the date (or the last ones).
    pub terms: Option<CardTerms>,
    /// The personnel events of the employee.
    pub history: Vec<crate::hr::queries::events::HrEvent>,
    /// The vacation rights by working years.
    pub vacations: crate::hr::queries::vacation_rights::Rights,
    /// Absences in the year of the date.
    pub absences: Vec<CardAbsence>,
    /// The military registration row of the person card in force on the date.
    pub military: Option<Value>,
    /// The person's tenure on the date.
    pub tenure: Tenure,
    /// The end dates of a fixed-term contract and of the probation.
    pub deadlines: Vec<CardDeadline>,
}

/// The employee record of the personal file.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "HrPersonalCardEmployee")]
pub struct CardEmployee {
    pub id: Id,
    pub name: String,
    pub tab_number: String,
    pub rnokpp: String,
    /// `MAIN`, `INTERNAL_COMBO`, `EXTERNAL_COMBO`, `GPH`, `GIG`.
    pub employment: String,
    #[serde(rename = "employment$")]
    pub employment_name: String,
    pub hire_date: Option<NaiveDate>,
    pub dismissal_date: Option<NaiveDate>,
    /// The kind of the labour contract of the last personnel order (or of the card).
    pub contract_kind: Value,
    #[serde(rename = "contractKind$")]
    pub contract_kind_name: String,
    pub contract_end: Value,
    pub probation_end: Value,
    /// The natural person of the record.
    pub person: Id,
}

/// The employment terms of the personal file.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "HrPersonalCardTerms")]
pub struct CardTerms {
    pub division: Option<Id>,
    #[serde(rename = "division$")]
    pub division_name: Option<String>,
    pub position: Option<Id>,
    #[serde(rename = "position$")]
    pub position_name: Option<String>,
    pub salary: Amount,
    pub rate: String,
    pub schedule: Option<Id>,
}

/// An absence in the personal file (vacations, sick leaves, suspensions, business trips).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "HrPersonalCardAbsence")]
pub struct CardAbsence {
    pub doc: Id,
    pub number: String,
    pub kind: String,
    pub from: NaiveDate,
    pub to: NaiveDate,
}

/// A deadline in the personal file.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "HrPersonalCardDeadline")]
pub struct CardDeadline {
    /// `contract`, `probation`.
    pub kind: String,
    pub date: NaiveDate,
    pub label: String,
}

/// A stage in years, months and days.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, JsonSchema)]
#[schemars(rename = "HrTenureYmd")]
pub struct Ymd {
    pub years: i64,
    pub months: i64,
    pub days: i64,
}

impl Ymd {
    pub fn text(&self) -> String {
        format!("{} р. {} міс. {} дн.", self.years, self.months, self.days)
    }

    /// Whole years as a decimal fraction (for the bands of ст. 17).
    fn at_least_years(&self, y: i64) -> bool {
        self.years >= y
    }
}

/// The calendar span of one period in years, months and days (`to` inclusive).
fn span(from: NaiveDate, to: NaiveDate) -> (i64, i64, i64) {
    // saturate: calendar arithmetic on a date the program accepts (kernel::MIN_YEAR…MAX_YEAR)
    // cannot fail; the fallback is never taken
    let end = to.succ_opt().unwrap_or(to);
    let mut months = i64::from(Period::of(from).months_until(Period::of(end)));
    if end.day() < from.day() {
        months -= 1;
    }
    // saturate: an open end (no «по» date) is treated as the date it is compared with
    let anchor = kernel::Months::of_count(months).after(from).unwrap_or(from);
    let days = (end - anchor).num_days();
    (months / 12, months % 12, days)
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "HrTenurePeriod")]
pub struct TenurePeriod {
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// `card`: the person's table; `employment`: an employment in the database.
    #[serde(rename = "source")]
    #[schemars(with = "String")]
    pub origin: TenureOrigin,
    pub employer: String,
}

/// Where a period of the tenure comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TenureOrigin {
    /// The tenure table of the person card.
    Card,
    /// An employment in the database.
    Employment,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "HrTenure")]
pub struct Tenure {
    pub insurance: Ymd,
    pub general: Ymd,
    pub ours: Ymd,
    pub sick_percent: i64,
    pub periods: Vec<TenurePeriod>,
}

/// Union length of periods: calendar years and months of the merged periods summed.
fn union_ymd(mut periods: Vec<(NaiveDate, NaiveDate)>, on: NaiveDate) -> Ymd {
    periods.retain(|(f, _)| *f <= on);
    for p in periods.iter_mut() {
        p.1 = p.1.min(on);
    }
    periods.sort();
    let mut merged: Vec<(NaiveDate, NaiveDate)> = Vec::new();
    for (f, t) in periods {
        if let Some(last) = merged.last_mut()
            // saturate: calendar arithmetic on a date the program accepts (kernel::MIN_YEAR…MAX_YEAR)
            // cannot fail; the fallback is never taken
            && f <= last.1.succ_opt().unwrap_or(last.1)
        {
            last.1 = last.1.max(t);
            continue;
        }
        merged.push((f, t));
    }
    let (mut y, mut m, mut d) = (0i64, 0i64, 0i64);
    for (f, t) in merged {
        let (a, b, c) = span(f, t);
        y += a;
        m += b;
        d += c;
    }
    m += d / 30;
    d %= 30;
    y += m / 12;
    m %= 12;
    Ymd {
        years: y,
        months: m,
        days: d,
    }
}

/// ч. 1 ст. 17 Закону № 1105-XIV (before 2023, ч. 1 ст. 24): the percentage that the insurance
/// tenure `t` reaches in the bands of the norm `payroll.sick_pay_scale` in force on `on`. «від N»
/// includes N, while the last band, «понад вісім років», starts strictly above its bound (exactly 3
/// → 60 %, 5 → 70 %, 8 → 70 %).
pub fn sick_percent(ctx: &dyn PostingReads, t: &Ymd, on: NaiveDate) -> Result<i64> {
    use rust_decimal::prelude::ToPrimitive;
    // Before 01.01.2015 the scale was 60 / 80 / 100 % with another average: not computed.
    let (scale, mut bands) = crate::payroll::sick_pay_bands_on(ctx, on)?;
    bands.sort_by_key(|b| b.tenure_from_years);
    let top = bands.last().map(|b| b.tenure_from_years);
    let reaches = |from: u32| {
        let from = i64::from(from);
        if Some(from) == top.map(i64::from) && from > 0 {
            t.years > from || (t.years == from && (t.months > 0 || t.days > 0))
        } else {
            t.at_least_years(from)
        }
    };
    let band = bands
        .iter()
        .rev()
        .find(|b| reaches(b.tenure_from_years))
        .ok_or_else(|| {
            Error::business(format!(
                "Норма «{}» на {} не має смуги для страхового стажу {} р.",
                scale,
                kernel::format_date_ua(on),
                t.years
            ))
        })?;
    band.percent.value().to_i64().ok_or_else(|| {
        Error::internal(format!(
            "норма «{}»: відсоток {}",
            scale,
            band.percent.value()
        ))
    })
}

/// A person's tenure on a date (`hr.tenure.get`). `person` is a person card: the use case checks
/// it, and the personal file passes the employee's person.
pub fn tenure(
    ctx: &ReadCtx<'_>,
    person: Ref<Person>,
    on: NaiveDate,
    org: Option<&Id>,
) -> Result<Tenure> {
    tenure_of(ctx, &Employments::load(ctx, org)?, person, on)
}

/// The labour employments of the base by the person, for the tenure of many people in one read of
/// the cards.
pub(crate) struct Employments(BTreeMap<Id, Vec<(Id, Employee)>>);

impl Employments {
    /// Of the organization, or of every organization of the base.
    pub(crate) fn load(ctx: &ReadCtx<'_>, org: Option<&Id>) -> Result<Employments> {
        let orgs: Vec<Id> = match org {
            Some(o) => vec![*o],
            None => ctx
                .catalog_items(Organization::CODE, None)?
                .into_iter()
                .map(|o| o.id)
                .collect(),
        };
        let mut out: BTreeMap<Id, Vec<(Id, Employee)>> = BTreeMap::new();
        for o in orgs {
            for e in ctx.catalog_items(EMPLOYEE, Some(&o))? {
                // Every record has its person.
                let emp = Employee::from_item(&e)?;
                if !emp.employment.is_contractor() {
                    out.entry(emp.person.id()).or_default().push((o, emp));
                }
            }
        }
        Ok(Employments(out))
    }
}

fn tenure_of(
    ctx: &ReadCtx<'_>,
    employments: &Employments,
    person: Ref<Person>,
    on: NaiveDate,
) -> Result<Tenure> {
    let card = ctx.catalog_item_of(engine::people::PERSON, &person.id())?;
    let mut periods = Vec::new();
    let mut insurance = Vec::new();
    let mut general = Vec::new();
    let row = TenureRow::F;
    for r in card
        .data
        .get(TENURE)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
    {
        let (Some(f), Some(t)) = (r.read(row.from)?, r.read(row.to)?) else {
            continue;
        };
        // A blank flag counts as set (the default of the row).
        if r.read(row.insurance)?.is_none_or(|b| b) {
            insurance.push((f, t));
        }
        if r.read(row.general)?.is_none_or(|b| b) {
            general.push((f, t));
        }
        periods.push(TenurePeriod {
            from: f,
            to: t,
            origin: TenureOrigin::Card,
            // saturate: a blank employer means it was not entered (empty), as the form shows it
            employer: r.read(row.employer)?.unwrap_or_default(),
        });
    }
    let mut ours = Vec::new();
    for (o, emp) in employments.0.get(&person.id()).into_iter().flatten() {
        let tl = Timeline::load(ctx, o, emp)?;
        for s in &tl.segments {
            // saturate: an open end (no «по» date) is treated as the date it is compared with
            let t = s.to.unwrap_or(on);
            ours.push((s.from, t));
            insurance.push((s.from, t));
            general.push((s.from, t));
        }
        for (f, t) in merge(
            tl.segments
                .iter()
                // saturate: an open end (no «по» date) is treated as the date it is compared with
                .map(|s| (s.from, s.to.unwrap_or(on)))
                .collect(),
        ) {
            periods.push(TenurePeriod {
                from: f,
                to: t,
                origin: TenureOrigin::Employment,
                employer: ctx.repr(&o.to_string())?,
            });
        }
    }
    let ins = union_ymd(insurance, on);
    Ok(Tenure {
        sick_percent: sick_percent(ctx, &ins, on)?,
        insurance: ins,
        general: union_ymd(general, on),
        ours: union_ymd(ours, on),
        periods,
    })
}

/// The percent of the sick pay the tenure the base knows gives for an incapacity that begins on
/// `start` (ч. 1 ст. 17 Закону № 1105-XIV): the tenure on the day before it. `None` — the tenure is
/// not known: the person card has no insurance periods before the employment, and the employment
/// alone does not reach the full pay. The employment is then only a part of the tenure, and the
/// lower percent it gives has no ground.
pub(crate) fn offered_sick_percent(
    ctx: &ReadCtx<'_>,
    emp: &Employee,
    start: NaiveDate,
) -> Result<Option<i64>> {
    // The employments in every organization of the base are insurance tenure.
    let employments = Employments::load(ctx, None)?;
    let known = known_tenure(ctx, &employments, emp, kernel::dates::prev_day(start))?;
    Ok(known.map(|t| t.sick_percent))
}

/// The tenure on the end of `on` the percent of the sick pay may rest on: the periods entered in
/// the person card, or the employment in the base alone when it already gives the full pay. `None`:
/// not known ([`offered_sick_percent`]).
pub(crate) fn known_tenure(
    ctx: &ReadCtx<'_>,
    employments: &Employments,
    emp: &Employee,
    on: NaiveDate,
) -> Result<Option<Tenure>> {
    let known = tenure_of(ctx, employments, emp.person, on)?;
    let entered = known.insurance != known.ours;
    Ok((entered || known.sick_percent == FULL_PERCENT).then_some(known))
}

/// The full pay: a longer tenure gives no more.
pub(crate) const FULL_PERCENT: i64 = 100;

fn merge(mut v: Vec<(NaiveDate, NaiveDate)>) -> Vec<(NaiveDate, NaiveDate)> {
    v.sort();
    let mut out: Vec<(NaiveDate, NaiveDate)> = Vec::new();
    for (f, t) in v {
        if let Some(l) = out.last_mut()
            // saturate: calendar arithmetic on a date the program accepts (kernel::MIN_YEAR…MAX_YEAR)
            // cannot fail; the fallback is never taken
            && f <= l.1.succ_opt().unwrap_or(l.1)
        {
            l.1 = l.1.max(t);
            continue;
        }
        out.push((f, t));
    }
    out
}

/// The label of a code of `E`; empty for an unknown code.
fn code_label<E: FieldEnum>(code: &str) -> String {
    // saturate: text for the user: a missing value shows as empty text
    E::parse(code).map_or(String::new(), |k| k.label().to_string())
}

/// The aggregate behind the screen «Особова справа» and the form П-2.
pub fn personal_card(
    ctx: &ReadCtx<'_>,
    org: &Id,
    emp: &Employee,
    date: NaiveDate,
) -> Result<PersonalCard> {
    let item = ctx.catalog_item_of(EMPLOYEE, &emp.id)?;
    let tl = Timeline::load(ctx, org, emp)?;
    let person = emp.person_card(ctx)?;
    let terms = tl
        .terms_on(date)
        .map(OnDate::into_value)
        .or_else(|| tl.last_terms(date).map(OnDate::into_value))
        .map(|t| CardTerms {
            division: t.division.or(emp.division),
            division_name: t
                .division
                .or(emp.division)
                // saturate: text for the user: a missing value shows as empty text
                .map(|d| ctx.repr(&d.to_string()).unwrap_or_default()),
            position: t.position.or(emp.position),
            position_name: t
                .position
                .or(emp.position)
                // saturate: text for the user: a missing value shows as empty text
                .map(|p| ctx.repr(&p.to_string()).unwrap_or_default()),
            salary: t.salary,
            rate: t.rate.value().normalize().to_string(),
            schedule: t.schedule.or(emp.work_schedule),
        });
    let records = ctx.info_history(HR_REGISTER, Some(org), &[&emp.id.to_string()])?;
    let latest = |k: &str| -> Value {
        records
            .iter()
            .rev()
            .filter(|r| r.period <= date)
            .find_map(|r| {
                r.value
                    .get(k)
                    .filter(|v| !v.is_null() && v.as_str() != Some(""))
                    .cloned()
            })
            .or_else(|| item.data.get(k).cloned())
            // saturate: an absent key of the stored JSON reads as null (not entered)
            .unwrap_or(Value::Null)
    };
    let rec = HrTermsRecord::F;
    let contract_kind = latest(rec.contract_kind.name());
    let contract_end = latest(rec.contract_end.name());
    let all_absences = Absences::load(ctx, org, None)?;
    // ч. 3 ст. 27 КЗпП: the days the employee did not work do not count toward the term, so the end
    // date the order states moves by them (`crate::hr::queries::probation`).
    let probation_end = match latest(rec.probation_end.name())
        .as_str()
        // saturate: an empty «Випробування до» means no probation; the order writes only a date
        // there
        .and_then(|s| s.parse::<NaiveDate>().ok())
    {
        Some(order_end) => {
            let start = tl.employment_start(date);
            let (end, _) = crate::hr::queries::probation::probation_end(
                ctx,
                &all_absences,
                &emp.id,
                start,
                order_end,
            )?;
            json!(end)
        }
        None => latest(rec.probation_end.name()),
    };
    let history = events::events(
        ctx,
        org,
        NaiveDate::MIN,
        NaiveDate::MAX,
        Some(emp.reference()),
        &[],
    )?;
    let vacations = vacation_rights::employee_rights(ctx, org, emp, &tl, date)?;
    // saturate: calendar arithmetic on a date the program accepts (kernel::MIN_YEAR…MAX_YEAR)
    // cannot fail; the fallback is never taken
    let year_start = NaiveDate::from_ymd_opt(date.year(), 1, 1).unwrap_or(date);
    // saturate: calendar arithmetic on a date the program accepts (kernel::MIN_YEAR…MAX_YEAR)
    // cannot fail; the fallback is never taken
    let year_end = kernel::dates::year_last_day(date.year()).unwrap_or(date);
    let absences: Vec<CardAbsence> = all_absences
        .of(&emp.id)
        .filter(|a| a.to >= year_start && a.from <= year_end)
        .map(|a| CardAbsence {
            doc: a.doc,
            number: a.number.clone(),
            kind: if a.open_end {
                format!("{} (без дати закінчення)", a.kind.label())
            } else {
                a.kind.label().to_string()
            },
            from: a.from,
            to: a.to.min(year_end),
        })
        .collect();
    let military = person::military_on(&person, date)?;
    let tenure = tenure(ctx, emp.person, date, None)?;
    let mut deadlines = Vec::new();
    for (kind, v, label) in [
        ("contract", &contract_end, "Строк трудового договору"),
        ("probation", &probation_end, "Випробування"),
    ] {
        // saturate: the program wrote this value itself (an id, a date, a code in its own JSON); an
        // unreadable one is treated as missing
        if let Some(d) = v.as_str().and_then(|s| s.parse::<NaiveDate>().ok()) {
            deadlines.push(CardDeadline {
                kind: kind.to_string(),
                date: d,
                label: format!("{label} до {}", fmt_date(d)),
            });
        }
    }
    // A blank kind means «Безстроковий» (the default of the order); an unknown code has no label.
    let contract_kind_name = match contract_kind.as_str() {
        Some(code) => ContractKind::parse(code),
        None => Some(ContractKind::Indefinite),
    }
    .map(|k| k.label().to_string())
    // saturate: text for the user: a missing value shows as empty text
    .unwrap_or_default();
    Ok(PersonalCard {
        employee: CardEmployee {
            id: emp.id,
            name: emp.name.clone(),
            tab_number: emp.code.clone(),
            rnokpp: emp.rnokpp.clone(),
            employment: emp.employment.code().to_string(),
            employment_name: FieldEnum::label(emp.employment).to_string(),
            hire_date: tl.employment_start(date),
            dismissal_date: tl.employment_end(date),
            contract_kind,
            contract_kind_name,
            contract_end,
            probation_end,
            person: emp.person.id(),
        },
        person: {
            let mut d = person.data.clone();
            // Adds the names to the references in the rows of its tables (`tck$` of the military
            // records), so that the client never lists a catalog to name an id.
            if let Some(meta) = ctx.app().catalog_meta(&person.catalog_type) {
                for t in &meta.tables {
                    if let Some(Value::Array(rows)) = d.get_mut(&t.name) {
                        for row in rows.iter_mut() {
                            if let Value::Object(row) = row {
                                ctx.enrich_row(&t.fields, row)?;
                            }
                        }
                    }
                }
            }
            d.insert("name".into(), json!(person.name));
            Value::Object(d)
        },
        terms,
        history,
        vacations,
        absences,
        military: military.map(Value::Object),
        tenure,
        deadlines,
    })
}

/// Lines `(section, field, value)` of the card for the report `hr.personal_card`.
pub fn lines(card: &Value) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let s = |v: &Value| match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other @ (Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_)) => {
            other.to_string()
        }
    };
    // A date as people read it: «14.03.1972».
    let day = |v: &Value| {
        let text = s(v);
        // saturate: not a date (an empty value): the text as it is
        kernel::parse_date(&text).map_or(text, kernel::format_date_ua)
    };
    let e = &card["employee"];
    let p = &card["person"];
    let mut push = |sec: &str, f: &str, v: String| out.push((sec.to_string(), f.to_string(), v));
    push(
        "I. Загальні відомості",
        "Прізвище, ім'я, по батькові",
        s(&e["name"]),
    );
    push(
        "I. Загальні відомості",
        "Табельний номер",
        s(&e["tabNumber"]),
    );
    push("I. Загальні відомості", "РНОКПП", s(&e["rnokpp"]));
    push(
        "I. Загальні відомості",
        "Дата народження",
        day(&p["birthDate"]),
    );
    push(
        "I. Загальні відомості",
        "Місце народження",
        s(&p["birthPlace"]),
    );
    push("I. Загальні відомості", "Вид роботи", s(&e["employment$"]));
    push(
        "I. Загальні відомості",
        "Трудовий договір",
        s(&e["contractKind$"]),
    );
    for ed in p["education"].as_array().into_iter().flatten() {
        push(
            "I. Загальні відомості",
            "Освіта",
            format!(
                "{} {} {}",
                code_label::<person::EducationLevel>(&s(&ed["level"])),
                s(&ed["institution"]),
                s(&ed["year"])
            )
            .trim()
            .to_string(),
        );
    }
    if let Some(m) = card["military"].as_object() {
        // saturate: a missing key or an empty list adds nothing, so the total is zero
        let get = |k: &str| m.get(k).map(s).unwrap_or_default();
        push(
            "II. Відомості про військовий облік",
            "Категорія обліку",
            code_label::<person::MilitaryCategory>(&get("category")),
        );
        push(
            "II. Відомості про військовий облік",
            "Військове звання",
            get("rank"),
        );
        push("II. Відомості про військовий облік", "ВОС", get("vos"));
    }
    for h in card["history"].as_array().into_iter().flatten() {
        if h["event"] != "ABSENCE" {
            push(
                "IV. Призначення і переведення",
                &day(&h["effectiveDate"]),
                format!("{} ({})", s(&h["summary"]), s(&h["number"])),
            );
        }
    }
    for a in card["absences"].as_array().into_iter().flatten() {
        push(
            "V. Відпустки",
            &day(&a["from"]),
            format!(
                "{} {}–{} ({})",
                s(&a["kind"]),
                day(&a["from"]),
                day(&a["to"]),
                s(&a["number"])
            ),
        );
    }
    out
}
