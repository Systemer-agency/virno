//! Document `hr.military_call_up` «Призов на військову службу» (ч. 3 ст. 119 КЗпП; the call-up is a
//! legal event of its own, separate from `hr.suspension`). The job and the position are kept «на
//! строк до його [особливого періоду] закінчення або до дня фактичного звільнення», so the order
//! usually has no end date; the return is the same type with the event «Повернення до роботи після
//! військової служби».
//!
//! The average earnings: ч. 3 ст. 119 КЗпП kept them from 01.04.2014 (Закон № 1169-VII) to
//! 18.07.2022 (Закон № 2352-IX; since 19.07.2022 only the job and the position are kept), by the
//! norm `hr.military_service_keeps_average` ([`norms`]). The days with the average kept are paid by
//! the monthly payroll with the kind `military_average`, like the days of a business trip (Порядок
//! № 100, п. 1 пп. «ї», п. 2, 8; [`crate::payroll::documents::average_payment`]); the other days
//! are not paid and are excluded from the averages. The employment continues, so the month stays
//! complete for the ESV minimum. The timesheet shows ІН.

pub mod model;
pub mod norms;
pub mod print {
    pub mod military_call_up_order;
}

pub use model::{CallUpEvent, MilitaryCallUpHeader, ServiceKind};

use engine::prelude::*;
use engine::typed::{AnyDocRef, DocDraft, DocInvariants, FieldSet, TypedRow};

use crate::hr::documents::common::check_absence;
use crate::hr::queries::employment::{AbsenceKind, Absences, OPEN_END, doc_types};

engine::document_kind!(
    /// «Призов на військову службу» (ч. 3 ст. 119 КЗпП): the job and the position are kept, and the
    /// average earnings until 18.07.2022 (the norm `hr.military_service_keeps_average`).
    pub MilitaryCallUp = doc_types::MILITARY_CALL_UP
);

impl DocumentType for MilitaryCallUp {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            doc_types::MILITARY_CALL_UP,
            "Призов на військову службу",
            "Призови на військову службу",
        )
        .number_prefix("ВС-")
        .printable()
        .fields(MilitaryCallUpHeader::field_metas())
    }

    /// Fills «Середній заробіток зберігається по» with the last day of the first span of the
    /// service with the average kept (ч. 3 ст. 119 КЗпП before Закон № 2352-IX), and clears the end
    /// date of an event that is not a call-up.
    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let f = MilitaryCallUpHeader::F;
        doc.header.unset(f.average_kept_until);
        // «Дата закінчення» is a field of a call-up only (shown for it alone). A return has no end
        // date, because its first working day ends the open call-up (ч. 3 ст. 119 КЗпП), so a date
        // left over from the call-up form is cleared, not kept hidden in the body.
        if matches!(doc.header.read(f.event)?, Some(e) if e != CallUpEvent::CallUp) {
            doc.header.unset(f.end_date);
        }
        let (Some(event), Some(from)) = (doc.header.read(f.event)?, doc.header.read(f.start_date)?)
        else {
            return Ok(());
        };
        if event != CallUpEvent::CallUp {
            return Ok(());
        }
        // ч. 3 ст. 119 КЗпП: without an end date the service runs on
        let to = match doc.header.read(f.end_date)? {
            Some(e) => e,
            None => OPEN_END,
        };
        if let Some(until) = norms::kept_until(ctx, from, to)? {
            doc.header.write(f.average_kept_until, until);
        }
        Ok(())
    }

    fn post(&self, _ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
        // The absence is read from the document; the average is accrued by the monthly payroll.
        Ok(MovementSet::new())
    }
}

/// Checks «Повернення до роботи»: the employee has a call-up without an end date that started
/// before the day of return and that no other return has ended yet. The open call-up may be split
/// into the days with the average kept and the days without it ([`Absences::load`]), so its start
/// is that of its first span.
fn check_return(
    ctx: &dyn PostingReads,
    doc: &Document,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let f = MilitaryCallUpHeader::F;
    let (Some(emp), Some(on)) = (doc.header.read(f.employee)?, doc.header.read(f.start_date)?)
    else {
        return Ok(());
    };
    let absences = Absences::load(ctx, &doc.org, Some(AnyDocRef(doc.id)))?;
    let emp = emp.id();
    let open = absences
        .of(&emp)
        .filter(|a| {
            a.open_end
                && matches!(
                    a.kind,
                    AbsenceKind::Mobilization | AbsenceKind::MilitaryAverage
                )
        })
        .any(|open| {
            absences
                .of(&emp)
                .filter(|a| a.doc == open.doc)
                .map(|a| a.from)
                .min()
                .is_some_and(|from| from < on)
        });
    if !open {
        errors.push(FieldError::new(
            f.start_date.name(),
            "Немає призову на військову службу без дати закінчення, що почався до цієї дати: повернення до роботи завершує саме його (ч. 3 ст. 119 КЗпП)",
        ));
    }
    Ok(())
}

/// The invariants of the call-up (`engine::typed::DocInvariants`): a return to work
/// ends an open call-up; a call-up is an absence checked against the employment and the other
/// absences.
impl DocInvariants for MilitaryCallUp {
    type Reading = DocDraft<MilitaryCallUp>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        match doc.header.event {
            Some(CallUpEvent::Return) => check_return(ctx, &doc.doc, errors),
            // A malformed event is an error of its field; the period is still checked.
            Some(CallUpEvent::CallUp) | None => check_absence(ctx, &doc.doc, errors, true),
        }
    }
}

/// Registers the document type and its print form.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(MilitaryCallUp)
        .place("hr", 59)
        .print(print::military_call_up_order::MilitaryCallUpOrder)
        .typed::<MilitaryCallUp>()
        .invariants();
}
