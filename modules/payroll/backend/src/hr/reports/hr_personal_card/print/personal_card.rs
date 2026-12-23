//! `hr.personal_card`: «Особова картка працівника», типова форма № П-2 (наказ Держкомстату та
//! Міністерства оборони України від 25.12.2009 № 495/656). The print target is the report
//! `hr.personal_card` with the parameters `{org, employee, date}` (there is no print target
//! «catalog item» yet); the data is [`crate::hr::queries::card::hr_personal_card`].
//!
//! Sections by the form of the order № 495/656 (checked):
//! * the head: the date of filling, personnel number, РНОКПП, sex, kind of work, the employment
//!   contract;
//! * I «Загальні відомості», пп. 1–12 of the form: name, birth, citizenship, education,
//!   post-graduate training (to be filled in by hand), last place of work, tenure (general; the
//!   tenure for the long-service allowance is filled in by hand), the date and reason of the last
//!   dismissal and the pension (by hand), marital status and family, addresses, passport;
//! * II «Відомості про військовий облік»: the row of the person's table `military` in force on the
//!   date (Порядок № 1487);
//! * III «Професійна освіта на виробництві (за рахунок підприємства-роботодавця)»: lines to fill in
//!   by hand;
//! * IV «Призначення і переведення»: the HR orders in the register `payroll.hr` with the terms from
//!   them;
//! * V «Відпустки»: the vacations in the year of the date and the unused days by kind;
//! * «Додаткові відомості» (a line of the form, not a section): the deadlines of the contract and
//!   the probation, the insurance record, the foreign languages;
//! * «Дата і причина звільнення (підстава)».

use chrono::{Datelike, NaiveDate};
use engine::people::person::{Citizenship, Sex};
use engine::prelude::*;
use engine::typed::TypedRow;
use kernel::OnDate;
use print::data::{self, Align, Col, Table};
use print::format;
use serde::Serialize;

use crate::hr::documents::dismissal::DismissalHeader;
use crate::hr::documents::vacation::VacationHeader;
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::model::catalogs::person::{
    EDUCATION_LEVELS, FITNESS, MARITAL, MILITARY_CATEGORIES, STAFF_KINDS,
};
use crate::hr::print::common::{data_value, enum_label, hr_officer, item_name};
use crate::hr::queries::card::{PersonalCard, Ymd};
use crate::hr::queries::employment::{AbsenceKind, Absences, Timeline};
use crate::hr::reports::common::read_params;
use crate::hr::reports::hr_personal_card::PersonalCardParams;
use crate::print::common::{hryvnias, org_block, position_text, source, terms_on};

pub const PERSONAL_CARD: &str = "hr.personal_card";
pub const PERSONAL_CARD_REPORT: &str = "hr.personal_card";

const TEMPLATE: &str = include_str!("../../../../../templates/personal_card.typ");

/// Reference of the standard form П-2 (наказ Держкомстату та Міноборони від 25.12.2009
/// № 495/656).
pub fn form_ref_p2() -> Value {
    json!([
        "Типова форма № П-2",
        "ЗАТВЕРДЖЕНО",
        "наказом Держкомстату та Міністерства",
        "оборони України",
        "від 25.12.2009 № 495/656",
    ])
}

fn s(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => if *b { "так" } else { "ні" }.to_string(),
        other @ (Value::Number(_) | Value::Array(_) | Value::Object(_)) => other.to_string(),
    }
}

/// `ДД.ММ.РРРР` of an ISO date of the JSON (empty for none).
fn date_of(v: &Value) -> String {
    v.as_str()
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        .and_then(|d| d.parse::<NaiveDate>().ok())
        .map(format::date)
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        .unwrap_or_default()
}

/// «3 р. 2 міс. 1 дн.» of a stage (empty for none).
fn ymd_text(v: &Ymd) -> String {
    format!("{} р. {} міс. {} дн.", v.years, v.months, v.days)
}

/// Section I of the data of `personal_card.typ`.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct GeneralData {
    name: String,
    birth_date: String,
    birth_place: String,
    citizenship: String,
    education: Value,
    last_job: String,
    stage_general: String,
    marital: String,
    family: Value,
    address_actual: String,
    address_registered: String,
    phone: String,
    passport: String,
}

/// «Дата і причина звільнення (підстава)».
#[derive(Serialize, Debug, Clone, PartialEq)]
struct DismissalData {
    date: String,
    reason: String,
    order: String,
}

/// The data of the template `personal_card.typ`.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct PersonalCardData {
    frame: Value,
    form_ref: Value,
    org: Value,
    subtitle: &'static str,
    /// The «label — value» lines in the form's head.
    head: Vec<[String; 2]>,
    contract: Vec<[String; 2]>,
    general: GeneralData,
    military: Value,
    history: Value,
    vacations: Value,
    balances: Value,
    extra: Vec<String>,
    dismissal: Option<DismissalData>,
    signatures: Vec<Value>,
}

fn rows_of(v: &Value) -> Vec<&Value> {
    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
    // checked when posted)
    v.as_array().map(|a| a.iter().collect()).unwrap_or_default()
}

/// Pads a table with `n` blank lines, to be filled in by hand when there is no data.
fn pad_blank(t: &mut Table, rows: usize, cols: usize) {
    for _ in 0..rows {
        t.row(vec![String::new(); cols]);
    }
}

/// Section I; the person card (`person`) is read by its keys.
fn general(card: &PersonalCard) -> GeneralData {
    let p = &card.person;
    let mut edu = Table::new(vec![
        Col::text("Рівень освіти", 2),
        Col::text("Назва освітнього закладу", 3),
        Col::text("Диплом (свідоцтво), серія, номер", 2),
        Col::fixed("Рік закінчення", 16, Align::Center),
        Col::text("Спеціальність (професія), кваліфікація за дипломом", 3),
    ])
    .size(75);
    for r in rows_of(&p["education"]) {
        let spec = [s(&r["specialty"]), s(&r["qualification"])]
            .into_iter()
            .filter(|x| !x.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        edu.row(vec![
            enum_label(EDUCATION_LEVELS, &s(&r["level"])),
            s(&r["institution"]),
            s(&r["diploma"]),
            s(&r["year"]),
            spec,
        ]);
    }
    if rows_of(&p["education"]).is_empty() {
        pad_blank(&mut edu, 1, 5);
    }
    edu.fit_width(data::PORTRAIT_WIDTH_MM);
    let mut family = Table::new(vec![
        Col::text("Ступінь родинного зв'язку", 2),
        Col::text("Прізвище, ім'я, по батькові", 4),
        Col::fixed("Рік народження", 22, Align::Center),
    ])
    .size(75);
    for r in rows_of(&p["family"]) {
        family.row(vec![s(&r["relation"]), s(&r["name"]), s(&r["birthYear"])]);
    }
    if rows_of(&p["family"]).is_empty() {
        pad_blank(&mut family, 2, 3);
    }
    family.fit_width(data::PORTRAIT_WIDTH_MM);
    // The last place of work before this employer is the latest row of the table `tenure` of the
    // person.
    let last_job = rows_of(&p["tenure"])
        .into_iter()
        .max_by_key(|r| s(&r["to"]))
        .map(|r| {
            [s(&r["employer"]), s(&r["position"])]
                .into_iter()
                .filter(|x| !x.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        })
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        .unwrap_or_default();
    let passport = [
        s(&p["passport"]),
        s(&p["passportIssuedBy"]),
        date_of(&p["passportIssueDate"]),
    ];
    let passport = match passport {
        [n, by, d] if !n.is_empty() => {
            let mut t = n;
            if !by.is_empty() {
                t.push_str(&format!(", виданий {by}"));
            }
            if !d.is_empty() {
                t.push_str(&format!(" {d}"));
            }
            t
        }
        _ => String::new(),
    };
    let citizenship = match Citizenship::parse(&s(&p["citizenship"])) {
        Some(Citizenship::Ukraine) => "громадянин(ка) України".to_string(),
        Some(Citizenship::Foreign) => "іноземець (особа без громадянства)".to_string(),
        // print: a value that was not entered leaves a blank cell of the form
        None => String::new(),
    };
    let actual = s(&p["addressActual"]);
    let registered = match s(&p["addressRegistered"]) {
        // An object of the parts or an old line (C1: the address is a composite field).
        r if r.is_empty() => p
            .as_object()
            .map(|d| engine::core_catalogs::address_text(d, "address"))
            // saturate: print: a missing or unreadable value prints as a blank cell (the document was
            // checked when posted)
            .unwrap_or_default(),
        r => r,
    };
    GeneralData {
        name: card.employee.name.clone(),
        birth_date: date_of(&p["birthDate"]),
        birth_place: s(&p["birthPlace"]),
        citizenship,
        education: edu.to_json(),
        last_job,
        stage_general: ymd_text(&card.tenure.general),
        marital: enum_label(MARITAL, &s(&p["maritalStatus"])),
        family: family.to_json(),
        address_actual: if actual.is_empty() {
            registered.clone()
        } else {
            actual
        },
        address_registered: registered,
        phone: s(&p["phone"]),
        passport,
    }
}

/// Section II: the military registration on the date.
fn military(ctx: &ReadCtx<'_>, card: &PersonalCard) -> Result<Value> {
    // The row of the table «Військовий облік» of the person card is read by its keys.
    let Some(m) = card.military.as_ref().filter(|m| !m.is_null()) else {
        return Ok(Value::Null);
    };
    let tck = engine::stored_id(
        m["tck"].as_str(),
        "поле «ТЦК та СП» військового обліку картки",
    )?;
    let tck = match tck {
        Some(id) => item_name(ctx, Some(id))?,
        None => String::new(),
    };
    let vod = [s(&m["vodNumber"]), date_of(&m["vodDate"])]
        .into_iter()
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join(" від ");
    Ok(json!([
        [
            "Категорія обліку",
            enum_label(MILITARY_CATEGORIES, &s(&m["category"]))
        ],
        ["Склад", enum_label(STAFF_KINDS, &s(&m["staffKind"]))],
        ["Військове звання", s(&m["rank"])],
        ["Військово-облікова спеціальність (ВОС) №", s(&m["vos"])],
        [
            "Придатність до військової служби",
            enum_label(FITNESS, &s(&m["fitness"]))
        ],
        ["Номер облікового запису в Реєстрі", s(&m["registryNumber"])],
        ["Військово-обліковий документ", vod],
        ["ТЦК та СП, у якому перебуває на обліку", tck],
        [
            "Перебування на спеціальному обліку",
            if m["specialRecord"] == true {
                "так"
            } else {
                "ні"
            }
        ],
        ["Відстрочка до", date_of(&m["deferralTo"])],
    ]))
}

/// Section IV: the HR orders (hire, transfers, salary changes) with the terms they set.
fn appointments(
    ctx: &ReadCtx<'_>,
    card: &Value,
    tl: &Timeline,
    emp: &Employee,
) -> Result<(Value, Option<DismissalData>)> {
    let mut t = Table::new(vec![
        Col::fixed("Дата", 18, Align::Center),
        Col::text("Назва структурного підрозділу", 3),
        Col::text("Професія, посада", 3),
        Col::fixed("Код за КП", 15, Align::Center),
        Col::fixed("Розряд (оклад), грн", 22, Align::Right),
        Col::text("Підстава, наказ №", 3),
        Col::fixed("Підпис працівника", 20, Align::Center),
    ])
    .size(75)
    .numbers();
    let mut dismissal = None;
    let mut n = 0;
    for h in rows_of(&card["history"]) {
        let event = s(&h["event"]);
        let Some(at) = h["effectiveDate"]
            .as_str()
            // saturate: print: a missing or unreadable value prints as a blank cell (the document was
            // checked when posted)
            .and_then(|d| d.parse::<NaiveDate>().ok())
        else {
            continue;
        };
        if event == "ABSENCE" {
            continue;
        }
        let order = format!("наказ № {} від {}", s(&h["number"]), date_of(&h["date"]));
        if event == "DISMISSAL" {
            let doc_id = engine::stored_id(h["doc"].as_str(), "документ події кадрової історії")?;
            let reason = match doc_id {
                Some(id) => {
                    let d = ctx.document(&id)?;
                    let f = DismissalHeader::F;
                    match d
                        .header
                        .read(f.basis_code)?
                        .and_then(crate::payroll::termination_text)
                    {
                        Some(text) => text.to_string(),
                        // saturate: print: a blank reason prints as a blank cell of the form
                        None => d.header.read(f.reason)?.unwrap_or_default(),
                    }
                }
                None => String::new(),
            };
            // saturate: print: a missing or unreadable value prints as a blank cell (the document was
            // checked when posted)
            let last_day = at.pred_opt().unwrap_or(at);
            dismissal = Some(DismissalData {
                date: format::date(last_day),
                reason,
                order,
            });
            continue;
        }
        n += 1;
        let terms = terms_on(tl, emp, at);
        let (position, code) = position_text(ctx, terms.position.or(emp.position))?;
        let division = item_name(ctx, terms.division.or(emp.division))?;
        t.row(vec![
            format::date(at),
            division,
            position,
            code,
            format::amount(terms.salary),
            // The kind of the order (the first part of the summary), the changes are the columns.
            format!(
                "{} ({order})",
                s(&h["summary"])
                    .split(';')
                    .next()
                    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                    // checked when posted)
                    .unwrap_or_default()
                    .trim()
            ),
            String::new(),
        ]);
    }
    if n == 0 {
        pad_blank(&mut t, 2, 7);
    }
    t.fit_width(data::PORTRAIT_WIDTH_MM);
    Ok((t.to_json(), dismissal))
}

/// Section V: the vacations of the year of the date and the unused days by kind.
fn vacations(
    ctx: &ReadCtx<'_>,
    org: &Id,
    emp: &Employee,
    card: &Value,
    date: NaiveDate,
) -> Result<(Value, Value)> {
    let mut t = Table::new(vec![
        Col::text("Вид відпустки", 4),
        Col::text("За який період", 3),
        Col::fixed("Дата початку відпустки", 22, Align::Center),
        Col::fixed("Дата закінчення відпустки", 22, Align::Center),
        Col::text("Підстава, наказ №", 2),
    ])
    .size(75)
    .numbers();
    let (from, to) = (
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        NaiveDate::from_ymd_opt(date.year(), 1, 1).unwrap_or(date),
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        kernel::dates::year_last_day(date.year()).unwrap_or(date),
    );
    let mut list: Vec<_> = Absences::load(ctx, org, None)?
        .of(&emp.id)
        .filter(|a| a.to >= from && a.from <= to)
        .filter(|a| {
            matches!(
                a.kind,
                AbsenceKind::PaidVacation
                    | AbsenceKind::UnpaidVacation
                    | AbsenceKind::UnpaidMandatory
                    | AbsenceKind::ChildCare
                    | AbsenceKind::Maternity
            )
        })
        .cloned()
        .collect();
    list.sort_by_key(|a| a.from);
    for a in &list {
        let d = ctx.document(&a.doc)?;
        let f = VacationHeader::F;
        // A blank kind means the kind of the absence; a kind that the form does not offer gets no
        // label (only the offered codes have labels); a damaged one is an error of the field.
        let label = match d.header.read(f.vacation_kind)? {
            None => a.kind.label().to_string(),
            Some(k) => enum_label(crate::hr::documents::vacation::VACATION_KINDS, k.code()),
        };
        let period = match (
            d.header.read(f.work_year_from)?,
            d.header.read(f.work_year_to)?,
        ) {
            (Some(f), Some(t)) => format!("з {} по {}", format::date(f), format::date(t)),
            _ => String::new(),
        };
        t.row(vec![
            label,
            period,
            format::date(a.from),
            format::date(a.to),
            format!("наказ № {} від {}", d.number, format::date(d.date)),
        ]);
    }
    if list.is_empty() {
        pad_blank(&mut t, 2, 5);
    }
    t.fit_width(data::PORTRAIT_WIDTH_MM);
    let balances: Vec<Value> = rows_of(&card["vacations"]["totals"])
        .into_iter()
        .filter(|k| !s(&k["balance"]).is_empty())
        .map(|k| {
            // saturate: print: a missing or unreadable value prints as a blank cell (the document was
            // checked when posted)
            let days = s(&k["balance"]).parse::<Decimal>().unwrap_or_default();
            json!([
                s(&k["kindLabel"]),
                format!("{} к. дн.", format::decimal(days, 0, 2))
            ])
        })
        .collect();
    Ok((t.to_json(), Value::Array(balances)))
}

/// «Особова картка працівника (П-2)».
pub struct PersonalCardForm;

impl PrintForm for PersonalCardForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(PERSONAL_CARD, "Особова картка працівника (П-2)")
            .report(PERSONAL_CARD_REPORT)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Report { params, .. } = input else {
            return Err(Error::internal(
                "«Особова картка працівника» друкується зі звіту «Особова картка працівника (П-2)»",
            ));
        };
        let p: PersonalCardParams = read_params(params)?;
        let (org_id, date) = (p.org.id(), p.date);
        let emp = Employee::load(ctx, &p.employee.id())?;
        let org = ctx.organization(&org_id, date)?;
        let card = crate::hr::queries::card::personal_card(ctx, &org_id, &emp, date)?;
        // The personnel events and the vacation rights (of the queries) are read as their JSON.
        let card_json = serde_json::to_value(&card)?;
        let tl = Timeline::load(ctx, &org_id, &emp)?;
        let e = &card.employee;
        let (history, dismissal) = appointments(ctx, &card_json, &tl, &emp)?;
        let (vacation_rows, balances) = vacations(ctx, &org_id, &emp, &card_json, date)?;
        let mut extra: Vec<String> = card.deadlines.iter().map(|d| d.label.clone()).collect();
        // The insurance record and the languages are not points of розділ I of the form.
        extra.push(format!(
            "Страховий стаж: {}",
            ymd_text(&card.tenure.insurance)
        ));
        let languages = s(&card.person["languages"]);
        if !languages.is_empty() {
            extra.push(format!("Знання іноземних мов: {languages}"));
        }
        if let Some(t) = tl.terms_on(date).map(OnDate::into_value) {
            extra.push(format!(
                "Умови праці на {}: оклад {}, ставка {}",
                format::date(date),
                hryvnias(t.salary),
                crate::print::common::rate_text(t.rate.value())
            ));
        }
        let title = "Особова картка працівника";
        let sex = match Sex::parse(&s(&card.person["sex"])) {
            Some(Sex::Male) => "чоловіча",
            Some(Sex::Female) => "жіноча",
            // print: a value that was not entered leaves a blank cell of the form
            None => "",
        };
        let line = |label: &str, value: String| [label.to_string(), value];
        let data = PersonalCardData {
            frame: data::report_frame(
                title,
                &format!("{}, на {}", emp.name, format::date(date)),
                false,
            ),
            form_ref: form_ref_p2(),
            org: org_block(&org),
            subtitle: "",
            head: vec![
                line("Дата заповнення", format::date(date)),
                line("Табельний номер", e.tab_number.clone()),
                line("РНОКПП", e.rnokpp.clone()),
                line("Стать", sex.to_string()),
                line("Вид роботи", e.employment_name.clone()),
            ],
            contract: vec![
                line("Трудовий договір", e.contract_kind_name.clone()),
                line(
                    "Дата укладення (прийняття на роботу)",
                    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                    // checked when posted)
                    e.hire_date.map(format::date).unwrap_or_default(),
                ),
                line("Дата закінчення", date_of(&e.contract_end)),
            ],
            general: general(&card),
            military: military(ctx, &card)?,
            history,
            vacations: vacation_rows,
            balances,
            extra,
            dismissal,
            signatures: vec![
                hr_officer(ctx, &org_id, date, "Працівник кадрової служби")?,
                data::signature(
                    "Працівник",
                    "",
                    &engine::kernel::SignatoryName::of(&emp.name),
                ),
            ],
        };
        let data = data_value(&data);
        let file = format!("{title} {} на {}", emp.name.trim(), format::date(date));
        Ok(source(TEMPLATE, data, file))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_helpers() {
        assert_eq!(date_of(&json!("2026-11-05")), "05.11.2026");
        assert_eq!(date_of(&Value::Null), "");
        assert_eq!(
            ymd_text(&Ymd {
                years: 3,
                months: 2,
                days: 1
            }),
            "3 р. 2 міс. 1 дн."
        );
        assert_eq!(form_ref_p2()[0], json!("Типова форма № П-2"));
    }
}
