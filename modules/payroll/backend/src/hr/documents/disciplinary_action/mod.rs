//! Document `hr.disciplinary_action` «Дисциплінарне стягнення»: the action, its deadlines and the
//! information register `hr.disciplinary`. Removal is in
//! [`crate::hr::documents::disciplinary_removal`], and the state of the actions on a date is in
//! [`crate::hr::queries::discipline`].
//!
//! КЗпП (zakon.rada.gov.ua/laws/show/322-08, ред. від 23.10.2026):
//! * ст. 147: only a reprimand or a dismissal (other actions only under statutes on discipline);
//! * ст. 148: «безпосередньо за виявленням проступку, але не пізніше одного місяця з дня його
//!   виявлення, не рахуючи часу звільнення працівника від роботи у зв'язку з тимчасовою
//!   непрацездатністю або перебування його у відпустці», and not later than six months from the day
//!   the misconduct was committed;
//! * ст. 149: written explanations come first (or an act recording a refusal, by practice); one
//!   action per misconduct, announced in an order and communicated to the employee against
//!   signature (the current text has no three-day term);
//! * ст. 151: the action ends a year after the day it was imposed if there is no new action; it may
//!   be removed earlier; while it is in force, no incentives are applied (ч. 3);
//! * ст. 241-1: a term in months or years ends on the corresponding date.

pub mod model;
pub mod print {
    pub mod disciplinary_order;
}

pub use model::{DisciplinaryActionHeader, DisciplinaryBasis, DisciplinaryKind};

use crate::hr::rules::notices::HrDocNotice as N;
use chrono::{Days, NaiveDate};
use engine::document::Phase;
use engine::kinds::Employee as EmployeeKind;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{AnyDocRef, DocDraft, DocInvariants, FieldSet, Ref, TypedRow};

use crate::domain::text::fmt_date;
use crate::hr::documents::common::PersonFields;
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::model::norms;
use crate::hr::queries::discipline::{add_months, valid_to};
use crate::hr::queries::employment::{AbsenceKind, Absences, Timeline};
use crate::hr::registers::hr_disciplinary::DisciplinaryRecord;
use crate::hr::registers::info_write;

pub const DISCIPLINARY_ACTION: &str = "hr.disciplinary_action";
pub const ACTIVE: &str = "hr.disciplinaryAction.list";

/// The deadlines of ст. 148 КЗпП.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Deadline {
    /// One month from the discovery, extended by the days of sickness and vacation in it.
    pub month: NaiveDate,
    /// Six months from the misconduct.
    pub six_months: NaiveDate,
    /// Days of sickness and vacation that extended the month.
    pub excluded: u32,
}

impl Deadline {
    /// The last date an action may be imposed.
    pub fn last(&self) -> NaiveDate {
        self.month.min(self.six_months)
    }
}

/// Computes the deadlines. `excluded(from, to)` returns the days of sickness or vacation in
/// `from..=to`; the month is extended by them until it is stable (a vacation may begin in the
/// extended part).
pub fn deadline(
    violation: NaiveDate,
    discovery: NaiveDate,
    apply_months: i64,
    max_months: i64,
    excluded: impl Fn(NaiveDate, NaiveDate) -> u32,
) -> Deadline {
    let base = add_months(discovery, apply_months);
    let start = discovery + Days::new(1);
    let mut end = base;
    let mut days = 0;
    for _ in 0..24 {
        days = if end >= start {
            excluded(start, end)
        } else {
            0
        };
        let next = base + Days::new(u64::from(days));
        if next == end {
            break;
        }
        end = next;
    }
    Deadline {
        month: end,
        six_months: add_months(violation, max_months),
        excluded: days,
    }
}

/// Absences that do not count in the month of ст. 148: temporary disability and any vacation.
fn suspends_term(k: AbsenceKind) -> bool {
    matches!(
        k,
        AbsenceKind::Sick
            | AbsenceKind::PaidVacation
            | AbsenceKind::UnpaidVacation
            | AbsenceKind::UnpaidMandatory
            | AbsenceKind::ChildCare
            | AbsenceKind::Maternity
    )
}

/// The deadline of an action document (`None` while its dates are incomplete).
pub fn deadline_of(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<Deadline>> {
    let f = DisciplinaryActionHeader::F;
    let (Some(emp), Some(violation), Some(discovery)) = (
        doc.header.read(f.employee)?,
        doc.header.read(f.violation_date)?,
        doc.header.read(f.discovery_date)?,
    ) else {
        return Ok(None);
    };
    let emp = emp.id();
    let absences = Absences::load_of(ctx, &doc.org, &[emp], Some(AnyDocRef(doc.id)))?;
    let apply = i64::from(norms::keys::DISCIPLINARY_APPLY_MONTHS.on(ctx, discovery)?);
    let max = i64::from(norms::keys::DISCIPLINARY_MAX_MONTHS.on(ctx, violation)?);
    Ok(Some(deadline(violation, discovery, apply, max, |f, t| {
        absences.days_of(&emp, f, t, suspends_term)
    })))
}

pub(crate) fn employee_on_doc_date() -> ChoiceParam {
    crate::hr::documents::common::employed_on_doc_date(
        "Працівник «{value}» не працює в організації на дату наказу",
    )
}

pub(crate) fn check_employed(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    employee: Option<Ref<EmployeeKind>>,
    errors: &mut Vec<FieldError>,
) -> Result<Option<Employee>> {
    // An action and its removal keep the employee in the same field.
    let field = PersonFields::F.employee;
    let Some(e) = employee else {
        return Ok(None);
    };
    let emp = Employee::load(ctx, &e.id())?;
    let tl = Timeline::load(ctx, &doc.org, &emp)?;
    if !tl.is_employed_on(doc.date) {
        errors.push(field.error(format!(
            "Працівник «{}» не працює в організації на {}",
            emp.name,
            fmt_date(doc.date)
        )));
    }
    Ok(Some(emp))
}

engine::document_kind!(
    /// «Дисциплінарне стягнення».
    pub DisciplinaryAction = DISCIPLINARY_ACTION
);

impl DocumentType for DisciplinaryAction {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            DISCIPLINARY_ACTION,
            "Дисциплінарне стягнення",
            "Дисциплінарні стягнення",
        )
        .number_prefix("ДС-")
        .printable()
        // Groups are set on the fields; the employee and the kind make up the action itself.
        .fields(DisciplinaryActionHeader::field_metas())
    }

    fn new_draft(
        &self,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        _b: Option<&Document>,
    ) -> Result<()> {
        let date = doc.date;
        doc.header
            .write(DisciplinaryActionHeader::F.discovery_date, date);
        Ok(())
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let f = DisciplinaryActionHeader::F;
        doc.header.unset(f.excluded_days);
        doc.header.unset(f.apply_deadline);
        doc.header.unset(f.valid_to);
        if doc.header.read(f.kind)? != Some(DisciplinaryKind::Dismissal) {
            doc.header.unset(f.dismissal_basis);
        }
        if let Some(d) = deadline_of(ctx, doc)? {
            doc.header
                .write(f.excluded_days, kernel::Days::new(i64::from(d.excluded)));
            doc.header.write(f.apply_deadline, d.last());
        }
        let to = valid_to(ctx, doc.date)?;
        doc.header.write(f.valid_to, to);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = DisciplinaryActionHeader::read(&doc.header)?;
        let mut set = MovementSet::new();
        let record = DisciplinaryRecord {
            employee: h.employee,
            action: Ref::new(doc.id),
            kind: Some(h.kind.code().to_string()),
            from: Some(doc.date),
            to: Some(valid_to(ctx, doc.date)?),
            active: true,
            removed_by: None,
        };
        set.info(info_write(&record, doc.org, doc.date));
        Ok(set)
    }

    /// Not yet communicated to the employee against signature (ст. 149 КЗпП).
    fn check(
        &self,
        _ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        let announced = DisciplinaryActionHeader::F.announced_on;
        if doc.header.read(announced)?.is_none() {
            out.notice(Notice::on(
                N::DisciplinaryAnnouncementMissing,
                FieldError::new(
                    announced.name(),
                    "Ознайомте працівника з наказом під розписку і внесіть дату (ст. 149 КЗпП)",
                ),
            ));
        }
        Ok(())
    }
}

fn norm(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// The invariants of the disciplinary action (`engine::typed::DocInvariants`): the employee is
/// employed on the date of the order; the dates of the misconduct; the terms of ст. 148; the
/// explanations of ст. 149; the basis of a dismissal; and one action per misconduct. The order is
/// read as a draft; a malformed value is an error of its field and stops the document's own checks.
impl DocInvariants for DisciplinaryAction {
    type Reading = DocDraft<DisciplinaryAction>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let (f, h, date) = (DisciplinaryActionHeader::F, &doc.header, doc.doc.date);
        let emp = check_employed(ctx, &doc.doc, h.employee, errors)?;
        let (violation, discovery) = (h.violation_date, h.discovery_date);
        if let (Some(v), Some(d)) = (violation, discovery)
            && d < v
        {
            errors.push(
                f.discovery_date
                    .error("Проступок не може бути виявлено раніше, ніж його вчинено"),
            );
        }
        if let Some(d) = discovery
            && date < d
        {
            errors.push(FieldError::new(
                "date",
                format!(
                    "Наказ від {} раніший за дату виявлення проступку {}",
                    fmt_date(date),
                    fmt_date(d)
                ),
            ));
        }
        if let (Some(v), Some(d), Some(dl)) = (violation, discovery, deadline_of(ctx, &doc.doc)?)
            && date > dl.last()
        {
            let mut parts = Vec::new();
            if date > dl.month {
                parts.push(format!(
                    "не пізніше одного місяця з дня виявлення ({}){} — до {}",
                    fmt_date(d),
                    if dl.excluded > 0 {
                        format!(
                            ", не рахуючи {} дн. тимчасової непрацездатності й відпусток",
                            dl.excluded
                        )
                    } else {
                        String::new()
                    },
                    fmt_date(dl.month)
                ));
            }
            if date > dl.six_months {
                parts.push(format!(
                    "не пізніше шести місяців з дня вчинення ({}) — до {}",
                    fmt_date(v),
                    fmt_date(dl.six_months)
                ));
            }
            errors.push(FieldError::new(
                "date",
                format!(
                    "Строк застосування стягнення минув: {} (ст. 148 КЗпП); наказ — не пізніше {}",
                    parts.join("; "),
                    fmt_date(dl.last())
                ),
            ));
        }
        if h.explanation_date.is_none() && h.refusal_act_date.is_none() {
            errors.push(f.explanation_date.error(
                "До застосування стягнення потрібні письмові пояснення працівника або акт про відмову їх дати (ч. 1 ст. 149 КЗпП)",
            ));
        }
        if h.kind == Some(DisciplinaryKind::Dismissal) && h.dismissal_basis.is_none() {
            errors.push(
                f.dismissal_basis
                    .error("Вкажіть підставу звільнення (п. 3, 4, 7, 8 ст. 40 або ст. 41 КЗпП)"),
            );
        }
        if let Some(a) = h.announced_on
            && a < date
        {
            errors.push(
                f.announced_on
                    .error("Ознайомити з наказом можна не раніше дати наказу"),
            );
        }
        // ч. 2 ст. 149: one action for one misconduct
        if let (Some(emp), Some(v)) = (&emp, violation) {
            // saturate: text for the user: a missing value shows as empty text
            let text = norm(h.violation.as_deref().unwrap_or_default());
            let others = ctx.find::<DisciplinaryAction>(&DocFilter {
                org: Some(doc.doc.org),
                status: Some(DocStatus::Posted),
                include_deleted: Some(false),
                ascending: true,
                ..Default::default()
            })?;
            for other in others.iter().filter(|o| o.doc.id != doc.doc.id) {
                if other.header.employee.id() == emp.id
                    && other.header.violation_date == v
                    && norm(&other.header.violation) == text
                {
                    errors.push(f.violation.error(format!(
                        "За цей проступок уже застосовано стягнення {} від {}: за кожне порушення — лише одне стягнення (ч. 2 ст. 149 КЗпП)",
                        other.doc.number,
                        fmt_date(other.doc.date)
                    )));
                }
            }
        }
        Ok(())
    }
}

/// Registers the document type and its print forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(DisciplinaryAction)
        .place("hr", 85)
        .print(print::disciplinary_order::DisciplinaryOrder)
        .typed::<DisciplinaryAction>()
        .invariants();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        kernel::parse_date(s).unwrap()
    }

    #[test]
    fn month_is_extended_by_sickness() {
        // Violation 01.09, discovered 02.09, sick 10–19.09 (10 days).
        let sick = |f: NaiveDate, t: NaiveDate| {
            let (a, b) = (f.max(d("2026-09-10")), t.min(d("2026-09-19")));
            if a > b {
                0
            } else {
                (b - a).num_days() as u32 + 1
            }
        };
        let dl = deadline(d("2026-09-01"), d("2026-09-02"), 1, 6, sick);
        assert_eq!(dl.month, d("2026-10-12"));
        assert_eq!(dl.excluded, 10);
        assert_eq!(dl.six_months, d("2027-03-01"));
        assert_eq!(dl.last(), d("2026-10-12"));
    }

    #[test]
    fn extension_reaches_a_vacation_in_the_extended_part() {
        // For example: discovered on 01.03, the month runs to 01.04; sick 25.03–31.03 (7) → 08.04;
        // a vacation 05–10.04 inside the extension (4 days up to 08.04, then 6) → 14.04.
        let absent = |f: NaiveDate, t: NaiveDate| {
            let mut n = 0;
            for (a, b) in [
                (d("2026-03-25"), d("2026-03-31")),
                (d("2026-04-05"), d("2026-04-10")),
            ] {
                let (x, y) = (f.max(a), t.min(b));
                if x <= y {
                    n += (y - x).num_days() as u32 + 1;
                }
            }
            n
        };
        let dl = deadline(d("2026-02-20"), d("2026-03-01"), 1, 6, absent);
        assert_eq!(dl.month, d("2026-04-14"));
        assert_eq!(dl.excluded, 13);
    }

    #[test]
    fn year_ends_on_the_corresponding_date() {
        assert_eq!(add_months(d("2026-10-05"), 12), d("2027-10-05"));
        assert_eq!(add_months(d("2026-01-31"), 1), d("2026-02-28"));
    }
}
