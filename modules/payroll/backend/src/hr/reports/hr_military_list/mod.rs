//! Report `hr.military_list` «Список персонального військового обліку»: the staff
//! on military registration on a date, in the groups of п. 36 of Порядок № 1487 (додаток 5:
//! 18 columns), printed by the form `hr.military_list_print`.

pub mod print {
    pub mod military_list_print;
}

use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::{FieldSet, ReportRowValues};
use kernel::OnDate;

use crate::domain::text::fmt_date;
use crate::hr::documents::tck_notice::person_of;
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::model::catalogs::person::{MilitaryCategory, StaffKind, military_row_on, person_hr};
use crate::hr::queries::employment::Timeline;
use crate::hr::registers::hr_tck_notices::NOTICE_REGISTER;
use crate::hr::registers::payroll_hr::{HR_REGISTER, HrTermsRecord, TermsEvent};
use crate::hr::reports::common::{OnDateParams, read_params};
use engine::core_catalogs::PersonData;
use engine::typed::TypedRow;

/// The groups of the personal military registration lists (п. 36 Порядку № 1487), in the order of
/// the lists: separate lists of officers, of soldiers, sergeants and petty officers, of women and
/// of conscripts; reservists join the group of their rank category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ListGroup {
    Officers,
    Soldiers,
    Women,
    Conscripts,
}

impl ListGroup {
    /// The title of the list.
    pub fn label(self) -> &'static str {
        match self {
            ListGroup::Officers => "Офіцерський склад",
            ListGroup::Soldiers => "Рядовий, сержантський і старшинський склад",
            ListGroup::Women => "Жінки",
            ListGroup::Conscripts => "Призовники",
        }
    }
}

/// The group of a person, by the category and the rank category in the card's table «Військовий
/// облік», and by the sex.
fn list_group(
    category: Option<MilitaryCategory>,
    staff_kind: Option<StaffKind>,
    female: bool,
) -> ListGroup {
    if category == Some(MilitaryCategory::Conscript) {
        ListGroup::Conscripts
    } else if female {
        ListGroup::Women
    } else if staff_kind == Some(StaffKind::Officer) {
        ListGroup::Officers
    } else {
        ListGroup::Soldiers
    }
}

/// A row of the list (додаток 5, 18 columns, and the list of п. 36).
#[derive(engine::typed::ReportRow, Debug, Clone, PartialEq)]
pub struct MilitaryListRow {
    #[column(label = "Список (п. 36)")]
    pub group: String,
    /// Within the list.
    #[column(label = "№ з/п")]
    pub n: i64,
    #[column(label = "Категорія обліку")]
    pub category: String,
    #[column(label = "Військове звання")]
    pub rank: String,
    #[column(label = "Прізвище, ім'я, по батькові")]
    pub name: String,
    #[column(label = "Дата народження")]
    pub birth_date: Option<NaiveDate>,
    #[column(label = "Номер облікового запису в Реєстрі")]
    pub registry_number: String,
    #[column(label = "РНОКПП")]
    pub rnokpp: String,
    #[column(label = "ВОС")]
    pub vos: String,
    #[column(label = "Військово-обліковий документ")]
    pub vod: String,
    #[column(label = "Паспорт")]
    pub passport: String,
    #[column(label = "Місце проживання")]
    pub address: String,
    #[column(label = "ТЦК та СП")]
    pub tck: String,
    #[column(label = "Строк відстрочки (бронювання)")]
    pub deferral: String,
    #[column(label = "Спеціальний облік")]
    pub special_record: String,
    #[column(label = "Відомості про службу")]
    pub service_info: String,
    #[column(label = "Мобілізаційне розпорядження")]
    pub mobilization: String,
    #[column(label = "Посада, дата і номер наказу")]
    pub position: String,
    #[column(label = "Повідомлення до ТЦК")]
    pub notice: String,
}

/// `hr.military_list` «Список персонального військового обліку» (додаток 5 Порядку № 1487 у ред.
/// постанови № 916 зі змінами № 812): the persons on registration who work on the date, by the
/// groups of п. 36. Within a group come first those with mobilization orders (п. 36), then the
/// reserved (п. 43), then the rest, by name. Графа 14 is the term of the reservation (for the
/// others, the deferral); графа 17 is the position with the order of the hire or of the last
/// transfer.
pub struct MilitaryList;

impl Report for MilitaryList {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            "hr.military_list",
            "Список персонального військового обліку",
        )
        .params(OnDateParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: OnDateParams = read_params(params)?;
        let (org, date) = (p.org.id(), p.date);
        let mut result = ReportResult::new(
            "Список персонального військового обліку",
            format!(
                "на {} (додаток 5 Порядку № 1487; групи — п. 36)",
                fmt_date(date)
            ),
            MilitaryListRow::columns(),
        );
        // (group, priority, name) → row
        let mut rows: Vec<((ListGroup, u8, String), MilitaryListRow)> = Vec::new();
        for emp in Employee::list(ctx, &org)? {
            if emp.employment.is_contractor() {
                continue;
            }
            let tl = Timeline::load(ctx, &org, &emp)?;
            let Some(terms) = tl.terms_on(date).map(OnDate::into_value) else {
                continue;
            };
            let person = person_of(ctx, &emp)?;
            let Some(m) = military_row_on(&person, date)? else {
                continue;
            };
            if !m.category.is_some_and(MilitaryCategory::is_liable) {
                continue;
            }
            let history = ctx.info_history(HR_REGISTER, Some(&org), &[&emp.id.to_string()])?;
            let event_is = |r: &&engine::info::InfoRecord, events: &[TermsEvent]| {
                r.period <= date && HrTermsRecord::event_of(r).is_some_and(|e| events.contains(&e))
            };
            let hire = history
                .iter()
                .rev()
                .find(|r| event_is(r, &[TermsEvent::Hire]));
            // графа 17: «посада, дата та номер наказу … (останнього переведення, переміщення)»
            let last_order = history
                .iter()
                .rev()
                .find(|r| event_is(r, &[TermsEvent::Hire, TermsEvent::Transfer]));
            let order = last_order
                .and_then(|r| r.recorder)
                .map(|id| ctx.document(&id))
                .transpose()?
                .map(|d| format!("наказ {} від {}", d.number, fmt_date(d.date)))
                // saturate: text for the user: a missing value shows as empty text
                .unwrap_or_default();
            // In графа 14, a reserved employee has the term of the reservation (Перелік до додатка
            // 5), others have the deferral of the card.
            let reserved =
                crate::hr::queries::military::reservation_on(ctx, &org, emp.reference(), date)?
                    .filter(|r| r.status == "GRANTED" && r.valid_to.is_none_or(|v| v >= date));
            let deferral = match &reserved {
                Some(r) => match r.valid_to {
                    Some(v) => format!("заброньовано до {}", fmt_date(v)),
                    None => "заброньовано".to_string(),
                },
                None => {
                    // saturate: a report or a read method shows a missing value as empty (0 /
                    // blank); it writes nothing to the books
                    let basis = m.deferral_basis.clone().unwrap_or_default();
                    match m.deferral_to {
                        Some(t) if !basis.is_empty() => format!("{basis} до {}", fmt_date(t)),
                        Some(t) => format!("до {}", fmt_date(t)),
                        None => basis,
                    }
                }
            };
            let p = PersonData::F;
            let hr = person_hr(&person)?;
            let female = crate::hr::person_sex(&person)?.is_female();
            let group = list_group(m.category, m.staff_kind, female);
            let mobilization = m.mobilization_order_date;
            let priority = if mobilization.is_some() {
                0
            } else if reserved.is_some() {
                1
            } else {
                2
            };
            // In графа 11 goes the declared (registered) place of residence, else the actual one.
            // saturate: a report or a read method shows a missing value as empty (0 / blank); it
            // writes nothing to the books
            let address = match hr.address_registered.clone().unwrap_or_default() {
                // saturate: a report or a read method shows a missing value as empty (0 /
                // blank); it writes nothing to the books
                a if a.is_empty() => hr.address_actual.clone().unwrap_or_default(),
                a => a,
            };
            let notice_src = match hire.as_ref().and_then(|r| r.recorder) {
                Some(src) => ctx
                    .info_history(NOTICE_REGISTER, Some(&org), &[&src.to_string()])?
                    .into_iter()
                    .last()
                    .and_then(|r| r.recorder),
                None => None,
            };
            let notice = notice_src
                .map(|id| ctx.document(&id))
                .transpose()?
                .map(|d| format!("{} від {}", d.number, fmt_date(d.date)))
                // saturate: text for the user: a missing value shows as empty text
                .unwrap_or_default();
            let position = terms
                .position
                .map(|p| ctx.repr(&p.to_string()))
                .transpose()?
                // saturate: a report or a read method shows a missing value as empty (0 /
                // blank); it writes nothing to the books
                .unwrap_or_default();
            // saturate: a report or a read method shows a missing value as empty (0 /
            // blank); it writes nothing to the books
            let text = |v: &Option<String>| v.clone().unwrap_or_default();
            let row = MilitaryListRow {
                group: group.label().to_string(),
                n: 0,
                // saturate: text for the user: a missing value shows as empty text
                category: m.category.map_or("", |c| c.label()).to_string(),
                rank: text(&m.rank),
                name: emp.name.clone(),
                birth_date: person.data.read(p.birth_date)?,
                registry_number: text(&m.registry_number),
                rnokpp: emp.rnokpp.clone(),
                vos: text(&m.vos),
                vod: format!("{} {}", text(&m.vod_number), text(&m.vod_issued_by))
                    .trim()
                    .to_string(),
                passport: [
                    // saturate: a blank value means it was not entered (none / 0 / empty), as the
                    // form shows it
                    person.data.read(p.passport)?.unwrap_or_default(),
                    text(&hr.passport_issued_by),
                    // saturate: text for the user: a missing value shows as empty text
                    hr.passport_issue_date.map(fmt_date).unwrap_or_default(),
                ]
                .into_iter()
                .filter(|x| !x.is_empty())
                .collect::<Vec<_>>()
                .join(", "),
                address,
                tck: m
                    .tck
                    .map(|t| ctx.repr(&t.id().to_string()))
                    .transpose()?
                    // saturate: a report or a read method shows a missing value as empty (0 /
                    // blank); it writes nothing to the books
                    .unwrap_or_default(),
                deferral,
                special_record: if m.special_record.is_some_and(|b| b) {
                    "так"
                } else {
                    ""
                }
                .to_string(),
                service_info: text(&m.service_info),
                // saturate: text for the user: a missing value shows as empty text
                mobilization: mobilization.map(fmt_date).unwrap_or_default(),
                position: format!("{position}; {order}"),
                notice,
            };
            rows.push((
                (group, priority, engine::catalog::uk_sort_key(&emp.name)),
                row,
            ));
        }
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        // numbered within each list
        let mut n = 0;
        let mut current = None;
        for ((group, _, _), mut row) in rows {
            if current != Some(group) {
                current = Some(group);
                n = 0;
            }
            n += 1;
            row.n = n;
            result.rows.push(ReportRow::of(0, &row));
        }
        Ok(result)
    }
}

/// Registers the report and its print forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.report(MilitaryList)
        .place("hr", 70)
        .print(print::military_list_print::MilitaryListPrint);
}
