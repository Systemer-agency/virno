//! «Податкова відпустка / звільнення за хворобою» (ПВ-), п. 295.5 ПКУ: a FOP of groups 1–2 without
//! employees pays no single tax (and no military levy, пп. 1.13 п. 16¹ підрозд. 10 розд. XX ПКУ)
//! for one month of vacation a year and for the months of an illness of 30 or more calendar days.
//!
//! For an illness across a month boundary: п. 295.5 says «за період хвороби», the single tax is
//! monthly, and the tax authority itself accrues the advances of groups 1–2 on the payer's
//! application (п. 295.2 ПКУ), so the calendar follows the authority's reading. The months in which
//! the illness began and continued are exempt, and the month in which it ended is paid (ЗІР,
//! категорія 107.01.05, № 40782; для військового збору — 126.05, № 43464; позиція, не норма). The
//! answer says nothing about an illness that began after the 20th, so the document warns.

use chrono::Datelike;
use engine::app::{ItemRef, Menu};
use engine::document::Phase;
use engine::notice::Notice;
use engine::prelude::*;

use crate::rules::notices::FopNotice;
use engine::typed::{AnyDocRef, DocDraft, DocFields, DocInvariants, DocTables, FieldSet, Kind};
use kernel::OnDate;

use crate::model::status::{Group, Timeline};
use crate::model::visibility::for_fop_groups_1_2_alone;
use crate::queries::staff;
use crate::registers::fop_holiday::{HolidayKind, HolidayRecord};

engine::document_kind!(
    /// «Податкова відпустка / звільнення від ЄП за хворобою».
    pub TaxHoliday = "fop.tax_holiday"
);
engine::typed_document!(TaxHoliday => header = TaxHolidayHeader, tables = TaxHolidayTables);

/// The header of «Податкова відпустка».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct TaxHolidayHeader {
    #[field(label = "Підстава", default_value(json!(HolidayKind::Vacation.code())))]
    pub kind: HolidayKind,
    #[field(label = "Хвороба з")]
    pub illness_from: Option<Date>,
    #[field(label = "Хвороба по")]
    pub illness_to: Option<Date>,
    #[field(label = "Листок непрацездатності (номер)")]
    pub sick_leave_number: Option<String>,
}

/// A month of the exemption.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct HolidayMonth {
    #[field(label = "Місяць")]
    pub period: Period,
}

/// The table parts of «Податкова відпустка».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct TaxHolidayTables {
    #[table(label = "Місяці звільнення")]
    pub months: Vec<HolidayMonth>,
}

pub struct TaxHolidayDoc;

/// The months of the document by rows: `None` for a blank month; a malformed one is the error of
/// its field.
fn months(doc: &Document) -> Result<Vec<(usize, Option<Period>)>> {
    Ok(doc
        .table_draft(TaxHolidayTables::F.months)
        .strict()?
        .iter()
        .enumerate()
        .map(|(i, r)| (i, r.period))
        .collect())
}

/// The name of the document type: the messages that name another document of the type say it
/// with its number («ПВ-000001» alone named two kinds).
const LABEL: &str = "Звільнення від сплати єдиного податку (відпустка, хвороба)";

impl DocumentType for TaxHolidayDoc {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(TaxHoliday::CODE, LABEL, "Податкові відпустки")
            .number_prefix("ЗЄП-")
            .header_of::<TaxHolidayHeader>()
            .tables_of::<TaxHolidayTables>()
    }

    /// An illness across months that began after the 20th: ЗІР № 40782 answers about one that began
    /// before the 20th and does not say how the tax authority exempts the month of a later start. A
    /// warning ([`Phase::Edit`]); the rules of posting are the structural invariants
    /// (`DocInvariants`), with nothing to withdraw.
    fn check(
        &self,
        _r: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        let h = TaxHolidayHeader::read_draft(&doc.header).strict()?;
        if h.kind != Some(HolidayKind::Illness) {
            return Ok(());
        }
        if let (Some(a), Some(b)) = (h.illness_from, h.illness_to)
            && a.day() > 20
            && Period::of(a) != Period::of(b)
        {
            out.notice(Notice::on(FopNotice::IllnessAfter20th, FieldError::new(
                TaxHolidayHeader::F.illness_from.name(),
                format!(
                    "Хвороба почалась {} — після 20 числа: як ДПС звільняє місяць початку такої хвороби, роз'яснення (ЗІР, категорія 107.01.05, № 40782) не каже — уточніть у ДПС, за які місяці нараховано авансові внески (п. 295.2 ПКУ)",
                    a.format("%d.%m.%Y")
                ),
            )));
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let timeline = Timeline::load(ctx, &doc.org)?;
        // The date window of the document's months.
        let periods: Vec<Period> = months(doc)?.into_iter().filter_map(|(_, p)| p).collect();
        let window = match (periods.iter().min(), periods.iter().max()) {
            (Some(first), Some(last)) => (first.first_day(), last.last_day()),
            _ => (doc.date, doc.date),
        };
        let staff = staff::employments(ctx, &doc.org, window.0, window.1)?;
        let kind = TaxHolidayHeader::read(&doc.header)?.kind;
        let mut set = MovementSet::new();
        for (_, p) in months(doc)? {
            let Some(p) = p else { continue };
            let status = timeline
                .single_on(p.last_day())
                .map(OnDate::into_value)
                .or(timeline.single_on(p.first_day()).map(OnDate::into_value));
            if !status.is_some_and(|s| s.group.is_some_and(Group::is_fixed)) {
                return Err(Error::business(format!(
                    "Звільнення від сплати єдиного податку на час відпустки чи хвороби мають лише платники першої і другої груп, які не використовують працю найманих осіб (п. 295.5 ПКУ). У {} ФОП не є платником єдиного податку груп 1–2",
                    month_locative(p)
                )));
            }
            if let Some(w) = staff::working_within(&staff, p.first_day(), p.last_day()).first() {
                return Err(Error::business(format!(
                    "Звільнення від сплати єдиного податку на час відпустки чи хвороби мають лише платники першої і другої груп, які не використовують працю найманих осіб (п. 295.5 ПКУ). У {} працював {}",
                    month_locative(p),
                    w.name
                )));
            }
            let record = HolidayRecord {
                month: p,
                doc: AnyDocRef(doc.id),
                kind: Some(kind),
            };
            set.info(crate::registers::info_write(
                &record,
                doc.org,
                p.first_day(),
            ));
        }
        Ok(set)
    }
}

/// «у липні 2026» — the locative of a month.
pub fn month_locative(p: Period) -> String {
    const M: [&str; 12] = [
        "січні",
        "лютому",
        "березні",
        "квітні",
        "травні",
        "червні",
        "липні",
        "серпні",
        "вересні",
        "жовтні",
        "листопаді",
        "грудні",
    ];
    format!("{} {}", M[usize::from(p.month_of().index0())], p.year())
}

/// The structural invariants of «Податкова відпустка» (`engine::typed::DocInvariants`): the months,
/// one vacation a year (п. 295.5 ПКУ), an illness of 30 days or more and its months. The pipeline
/// runs them on posting with the generic checks, all errors at once (1001).
impl DocInvariants for TaxHoliday {
    type Reading = DocDraft<TaxHoliday>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        e: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let months = TaxHolidayTables::F.months;
        let table = months.name();
        let h = &doc.header;
        let ms: Vec<(usize, Option<Period>)> = doc
            .tables
            .months
            .iter()
            .enumerate()
            .map(|(i, r)| (i, r.period))
            .collect();
        if ms.is_empty() {
            e.push(FieldError::new(table, "Вкажіть місяць (місяці) звільнення"));
        }
        if h.kind == Some(HolidayKind::Vacation) {
            if ms.len() > 1 {
                e.push(FieldError::new(
                    table,
                    "Звільнення на час відпустки — не більше одного календарного місяця на рік (п. 295.5 ПКУ)",
                ));
            }
            if let Some((_, Some(p))) = ms.first() {
                let posted = ctx.find::<TaxHoliday>(&DocFilter {
                    org: Some(doc.doc.org),
                    status: Some(DocStatus::Posted),
                    include_deleted: Some(false),
                    ..Default::default()
                })?;
                for other in posted.iter().filter(|d| d.doc.id != doc.doc.id) {
                    if other.header.kind != HolidayKind::Vacation {
                        continue;
                    }
                    if other
                        .tables
                        .months
                        .iter()
                        .any(|m| m.period.year() == p.year())
                    {
                        e.push(FieldError::new(
                            table,
                            format!(
                                "Звільнення на час відпустки за {} рік уже оформлено документом «{LABEL}» {} від {}: воно надається на один календарний місяць на рік (п. 295.5 ПКУ)",
                                p.year(),
                                other.doc.number,
                                kernel::format_date_ua(other.doc.date),
                            ),
                        ));
                    }
                }
            }
        } else {
            match (h.illness_from, h.illness_to) {
                (Some(a), Some(b)) => {
                    let days = engine::calendar::calendar_days_between(a, b);
                    if days < 30 {
                        e.push(FieldError::new(
                            TaxHolidayHeader::F.illness_to.name(),
                            format!(
                                "Звільнення діє за хворобу тривалістю 30 і більше календарних днів (п. 295.5 ПКУ); вказано {days}"
                            ),
                        ));
                    }
                    let end_month = Period::of(b);
                    let across = Period::of(a) != end_month;
                    for (i, p) in &ms {
                        if let Some(p) = p
                            && (p.last_day() < a || p.first_day() > b)
                        {
                            e.push(months.row_error(
                                *i,
                                HolidayMonth::F.period,
                                format!("{} не перетинається з періодом хвороби", p.label_ua()),
                            ));
                        } else if let Some(p) = p
                            && across
                            && *p == end_month
                        {
                            // The month the illness ended is paid (ЗІР № 40782, № 43464).
                            e.push(months.row_error(
                                *i,
                                HolidayMonth::F.period,
                                format!(
                                    "за {}, у якому хвороба закінчилась, єдиний податок і військовий збір сплачуються — звільнено місяці, у яких хвороба почалась і тривала (п. 295.5 ПКУ; так нараховує ДПС: ЗІР, категорії 107.01.05, № 40782, і 126.05, № 43464)",
                                    p.label_ua()
                                ),
                            ));
                        }
                    }
                }
                _ => e.push(FieldError::new(
                    TaxHolidayHeader::F.illness_from.name(),
                    "Вкажіть період хвороби за листком непрацездатності",
                )),
            }
        }
        Ok(())
    }
}

/// Registers the document type with its invariants.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(TaxHolidayDoc).typed::<TaxHoliday>().invariants();
    m.menu(Menu::place(
        ItemRef::of::<TaxHoliday>(),
        Placement::new("main", "documents", 62)
            .label("Звільнення від сплати ЄП")
            .visible(for_fop_groups_1_2_alone()),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locative() {
        assert_eq!(month_locative(Period::new(2026, 7).unwrap()), "липні 2026");
        assert_eq!(Period::new(2026, 7).unwrap().first_day().year(), 2026);
    }
}
