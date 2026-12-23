//! Report `hr.pfu_labour_records` «Відомості про трудову діяльність для реєстру застрахованих осіб»
//! (ст. 48 КЗпП).

use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::{FieldSet, ReportRowValues, TypedRow};
use kernel::OnDate;

use crate::domain::text::fmt_date;
use crate::hr::documents::dismissal::DismissalHeader;
use crate::hr::documents::incentive_order;
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::model::catalogs::person::person_hr;
use crate::hr::model::catalogs::position::classifier_code;
use crate::hr::queries::employment::{AbsenceKind, Absences, Timeline};
use crate::hr::queries::events::{self, HrEventKind};
use crate::hr::registers::payroll_hr::TermsEvent;
use crate::hr::reports::common::{RangeParams, order_text, read_params};

/// A row of the report: a record of the work activity (ст. 48 КЗпП).
#[derive(engine::typed::ReportRow, Debug, Clone, PartialEq)]
pub struct LabourRecordRow {
    #[column(label = "Дата")]
    pub date: NaiveDate,
    #[column(label = "Запис")]
    pub event: String,
    #[column(label = "Працівник")]
    pub name: String,
    #[column(label = "РНОКПП")]
    pub rnokpp: String,
    #[column(label = "Наказ (номер, дата)")]
    pub order: String,
    #[column(label = "Формулювання")]
    pub wording: String,
    /// «так» / «ні».
    #[column(label = "Паперова трудова книжка")]
    pub paper_book: String,
}

impl LabourRecordRow {
    /// The row with the drill to its order.
    fn report_row(&self, order: Id) -> ReportRow {
        ReportRow::of(0, self).drill(Self::F.order, Drill::document(order))
    }
}

/// `hr.pfu_labour_records` «Відомості про трудову діяльність для реєстру застрахованих осіб».
pub struct PfuLabourRecords;

impl Report for PfuLabourRecords {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            "hr.pfu_labour_records",
            "Відомості про трудову діяльність для реєстру застрахованих осіб",
        )
        .params(RangeParams::field_metas())
        .sortable(false)
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: RangeParams = read_params(params)?;
        let org = p.org.id();
        let (from, to) = p.range()?;
        let mut result = ReportResult::new(
            "Відомості про трудову діяльність для реєстру застрахованих осіб",
            format!(
                "{}–{}; для внесення на порталі ПФУ і в паперову трудову книжку на вимогу працівника (ст. 48 КЗпП) — не обмін з ПФУ",
                fmt_date(from),
                fmt_date(to)
            ),
            LabourRecordRow::columns(),
        );
        let mut rows: Vec<(NaiveDate, String, ReportRow)> = Vec::new();
        let paper = |emp: &Employee| -> Result<String> {
            let paper = person_hr(&emp.person_card(ctx)?)?
                .labor_book_paper
                .is_some_and(|b| b);
            Ok(if paper { "так" } else { "ні" }.to_string())
        };
        let position_text = |id: Option<Id>| -> Result<String> {
            let Some(id) = id else {
                return Ok(String::new());
            };
            let Ok(Some(item)) = ctx.catalog_item_opt(&id) else {
                return Ok(String::new());
            };
            let code = classifier_code(&item.data)?;
            Ok(if code.is_empty() {
                format!("«{}»", item.name)
            } else {
                format!("«{}» (код КП {code})", item.name)
            })
        };
        for e in events::events(ctx, &org, from, to, None, &[])? {
            let Some(kind) = e.event.and_then(HrEventKind::terms) else {
                continue;
            };
            let Some(Ok(emp)) = e.employee.map(|id| Employee::load(ctx, &id)) else {
                continue;
            };
            if emp.employment.is_contractor() {
                continue;
            }
            let Ok(doc) = ctx.document(&e.doc) else {
                continue;
            };
            let tl = Timeline::load(ctx, &org, &emp)?;
            let (date, event, wording) = match kind {
                TermsEvent::Hire => {
                    let t = tl.terms_on(e.effective_date).map(OnDate::into_value);
                    (
                        e.effective_date,
                        "Прийняття на роботу",
                        format!(
                            "Прийнято на посаду {}",
                            position_text(t.and_then(|t| t.position).or(emp.position))?
                        ),
                    )
                }
                TermsEvent::Transfer => {
                    // A change of salary or rate alone is not a record of work activity.
                    if !e
                        .changes
                        .iter()
                        .any(|c| c.field == "position" || c.field == "division")
                    {
                        continue;
                    }
                    let t = tl.terms_on(e.effective_date).map(OnDate::into_value);
                    (
                        e.effective_date,
                        "Переведення",
                        format!(
                            "Переведено на посаду {}",
                            position_text(t.and_then(|t| t.position))?
                        ),
                    )
                }
                TermsEvent::Dismissal => {
                    // saturate: calendar arithmetic on a date the program accepts
                    // (kernel::MIN_YEAR…MAX_YEAR) cannot fail; the fallback is never taken
                    let last = e.effective_date.pred_opt().unwrap_or(e.effective_date);
                    let f = DismissalHeader::F;
                    let basis = doc.header.read(f.basis_code)?;
                    // saturate: a blank reason is not entered (empty), as the form shows it
                    let reason = doc.header.read(f.reason)?.unwrap_or_default();
                    let text = match basis.and_then(crate::payroll::termination_text) {
                        Some(t) => t.to_string(),
                        None => reason.trim().to_string(),
                    };
                    (last, "Звільнення", format!("Звільнено: {text}"))
                }
            };
            let row = LabourRecordRow {
                date,
                event: event.to_string(),
                name: emp.name.clone(),
                rnokpp: emp.rnokpp.clone(),
                order: order_text(&doc),
                wording,
                paper_book: paper(&emp)?,
            };
            rows.push((date, doc.number.clone(), row.report_row(doc.id)));
        }
        // ч. 2 ст. 20 Закону № 2464-VI: the insurer reports both the suspension and the resumption
        // of an employment contract. These are the start of the suspension and the day after its
        // last day by the law (`effectiveEnd`, абз. 2 ч. 2 ст. 13 Закону № 2136-IX), with the
        // number and date of the same order. An early resumption («Відновлення дії трудового
        // договору», абз. 5 ч. 1 ст. 13) is reported as its first day of work, with the order of
        // the renewal.
        let renewals = crate::hr::documents::suspension_renewal::renewals(ctx, &org, None)?;
        for a in Absences::load(ctx, &org, None)?
            .list
            .iter()
            .filter(|a| a.kind == AbsenceKind::Suspension)
        {
            let Ok(emp) = Employee::load(ctx, &a.employee) else {
                continue;
            };
            let doc = ctx.document(&a.doc)?;
            let resumed = kernel::dates::next_day(a.to);
            let renewal = match renewals
                .iter()
                .find(|r| r.suspension == a.doc && r.resume == resumed)
            {
                Some(r) => Some(ctx.document(&r.doc)?),
                None => None,
            };
            for (date, event, wording) in [
                (
                    a.from,
                    "Призупинення дії трудового договору",
                    "Призупинено дію трудового договору (ст. 13 Закону № 2136-IX)",
                ),
                (
                    resumed,
                    "Поновлення дії трудового договору",
                    "Поновлено дію трудового договору (ст. 13 Закону № 2136-IX)",
                ),
            ] {
                if date < from || to < date {
                    continue;
                }
                let by = match &renewal {
                    Some(r) if date == resumed => r,
                    Some(_) | None => &doc,
                };
                let row = LabourRecordRow {
                    date,
                    event: event.to_string(),
                    name: emp.name.clone(),
                    rnokpp: emp.rnokpp.clone(),
                    order: order_text(by),
                    wording: wording.to_string(),
                    paper_book: paper(&emp)?,
                };
                rows.push((date, by.number.clone(), row.report_row(by.id)));
            }
        }
        // ч. 3 ст. 48, ст. 144 КЗпП: incentives are entered in the paper labour book on request.
        let line = incentive_order::IncentiveLine::F;
        for (d, r) in incentive_order::incentives(ctx, &org, from, to)? {
            let Some(e) = r.read(line.employee)?.map(|e| e.id()) else {
                continue;
            };
            let Ok(emp) = Employee::load(ctx, &e) else {
                continue;
            };
            // saturate: a blank reason is not entered (empty), as the form shows it
            let reason = r.read(line.reason)?.unwrap_or_default();
            let row = LabourRecordRow {
                date: d.date,
                event: "Заохочення".into(),
                name: emp.name.clone(),
                rnokpp: emp.rnokpp.clone(),
                order: order_text(&d),
                wording: format!(
                    "{}{}",
                    incentive_order::row_kind_label(&r)?,
                    if reason.trim().is_empty() {
                        String::new()
                    } else {
                        format!(" {}", reason.trim())
                    }
                ),
                paper_book: paper(&emp)?,
            };
            rows.push((d.date, d.number.clone(), row.report_row(d.id)));
        }
        rows.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
        result.rows = rows.into_iter().map(|r| r.2).collect();
        Ok(result)
    }
}
