//! Report `hr.staffing` «Штатна розстановка»: division › position › employees on a
//! date.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::kinds::Division;
use engine::prelude::*;
use engine::typed::{FieldSet, Ref, ReportParams, ReportRowValues, TypedRow};

use crate::domain::text::fmt_date;
use crate::hr::reports::common::{OrgParams, dec_cell, name, read_params};
use crate::hr::reports::hr_personnel_history;

/// The parameters of «Штатна розстановка».
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct StaffingParams {
    #[field(flatten)]
    pub org: OrgParams,
    #[field(label = "На дату")]
    pub date: NaiveDate,
    #[field(label = "Підрозділ")]
    pub division: Option<Ref<Division>>,
}

/// A row of «Штатна розстановка»: a division (level 0), a position of the staffing table (1) or an
/// employee in it (2), and the totals. Staff units are decimals without trailing zeros («0.5»); a
/// zero amount is left blank.
#[derive(engine::typed::ReportRow, Debug, Clone, PartialEq, Default)]
pub struct StaffingRow {
    #[column(label = "Підрозділ, посада, працівник")]
    pub name: Option<String>,
    #[column(label = "Код КП")]
    pub classifier_code: Option<String>,
    #[column(label = "Штатних одиниць", kind = "decimal")]
    pub units: Option<String>,
    #[column(label = "Оклад")]
    pub salary: Option<Amount>,
    #[column(label = "Фонд на місяць")]
    pub monthly_fund: Option<Amount>,
    #[column(label = "Зайнято", kind = "decimal")]
    pub occupied: Option<String>,
    #[column(label = "Тимчасово відсутні", kind = "decimal")]
    pub temporarily_absent: Option<String>,
    #[column(label = "Вакантно", kind = "decimal")]
    pub vacant: Option<String>,
    #[column(label = "Табельний номер")]
    pub tab_number: Option<String>,
    #[column(label = "Вид зайнятості")]
    pub employment: Option<String>,
    #[column(label = "Працює з")]
    pub since: Option<NaiveDate>,
}

/// A money cell of a flow column: a zero is left blank (`ReportRow::amount`).
fn flow(a: Amount) -> Option<Amount> {
    (!a.is_zero()).then_some(a)
}

/// `hr.staffing` «Штатна розстановка»: division › position › employees on a date.
pub struct Staffing;

impl Report for Staffing {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("hr.staffing", "Штатна розстановка").params(StaffingParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: StaffingParams = read_params(params)?;
        let (org, date) = (p.org.id(), p.date);
        let division = p.division.map(|r| r.id());
        let (doc, rows) = crate::hr::queries::staffing::vacancies(ctx, &org, date)?;
        let mut result = ReportResult::new(
            "Штатна розстановка",
            match &doc {
                Some(d) => format!(
                    "на {}; штатний розпис {} з {}",
                    fmt_date(date),
                    d.number,
                    d.header
                        .read(
                            crate::hr::documents::staff_schedule::StaffScheduleHeader::F
                                .effective_date
                        )?
                        .map(fmt_date)
                        // saturate: text for the user: a missing value shows as empty text
                        .unwrap_or_default()
                ),
                None => format!("на {}; штатного розпису немає", fmt_date(date)),
            },
            StaffingRow::columns(),
        );
        let mut by_div: BTreeMap<
            String,
            (Option<Id>, Vec<crate::hr::queries::staffing::VacancyRow>),
        > = BTreeMap::new();
        for r in rows {
            if division.is_some() && r.division != division {
                continue;
            }
            let key = name(ctx, r.division);
            by_div
                .entry(key)
                .or_insert_with(|| (r.division, Vec::new()))
                .1
                .push(r);
        }
        let (mut tu, mut to, mut ta, mut tv, mut tf) = (
            Decimal::ZERO,
            Decimal::ZERO,
            Decimal::ZERO,
            Decimal::ZERO,
            Amount::ZERO,
        );
        for (div_name, (_, positions)) in by_div {
            let (mut u, mut o, mut a, mut v, mut f) = (
                Decimal::ZERO,
                Decimal::ZERO,
                Decimal::ZERO,
                Decimal::ZERO,
                Amount::ZERO,
            );
            let mut children = Vec::new();
            for r in positions {
                u += r.units.value();
                o += r.occupied.value();
                a += r.temporarily_absent.value();
                v += crate::hr::queries::staffing::free_units(&r);
                f += r.monthly_fund;
                let position = StaffingRow {
                    name: Some(format!(
                        "{}{}",
                        name(ctx, r.position),
                        if r.outside {
                            " (поза штатним розписом)"
                        } else {
                            ""
                        }
                    )),
                    classifier_code: Some(r.classifier_code.clone()),
                    units: Some(dec_cell(r.units.value())),
                    salary: flow(r.salary),
                    monthly_fund: flow(r.monthly_fund),
                    occupied: Some(dec_cell(r.occupied.value())),
                    temporarily_absent: Some(dec_cell(r.temporarily_absent.value())),
                    vacant: Some(dec_cell(r.vacant.value())),
                    ..StaffingRow::default()
                };
                let mut row = ReportRow::of(1, &position);
                for h in &r.holders {
                    let holder = StaffingRow {
                        name: Some(format!(
                            "{}{}",
                            h.name,
                            if h.absent {
                                " — тимчасово відсутній"
                            } else if h.replaced {
                                " — заміщується"
                            } else {
                                ""
                            }
                        )),
                        tab_number: Some(h.tab_number.clone()),
                        occupied: Some(dec_cell(h.rate.value())),
                        salary: flow(h.salary),
                        employment: Some(
                            crate::hr::model::catalogs::employee::EMPLOYMENT_TYPES
                                .iter()
                                .find(|t| t.0 == h.employment)
                                // saturate: text for the user: a missing value shows as empty text
                                .map_or("", |t| t.1)
                                .to_string(),
                        ),
                        since: h.since,
                        ..StaffingRow::default()
                    };
                    row = row.child(ReportRow::of(2, &holder).drill(
                        StaffingRow::F.name,
                        hr_personnel_history::drill(org, Ref::new(h.employee)),
                    ));
                }
                children.push(row);
            }
            let head = StaffingRow {
                name: Some(div_name),
                units: Some(dec_cell(u)),
                monthly_fund: flow(f),
                occupied: Some(dec_cell(o)),
                temporarily_absent: Some(dec_cell(a)),
                vacant: Some(dec_cell(v)),
                ..StaffingRow::default()
            };
            let mut group = ReportRow::of(0, &head).style(RowStyle::Group);
            for c in children {
                group = group.child(c);
            }
            tu += u;
            to += o;
            ta += a;
            tv += v;
            tf += f;
            result.rows.push(group);
        }
        result.totals = StaffingRow {
            units: Some(dec_cell(tu)),
            occupied: Some(dec_cell(to)),
            temporarily_absent: Some(dec_cell(ta)),
            vacant: Some(dec_cell(tv)),
            // The totals keep a zero fund («0,00»).
            monthly_fund: Some(tf),
            ..StaffingRow::default()
        }
        .cells();
        Ok(result)
    }
}
