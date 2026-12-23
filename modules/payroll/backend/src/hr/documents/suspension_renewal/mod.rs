//! Document `hr.suspension_renewal` «Відновлення дії трудового договору» (абз. 5, 8 ч. 1 ст. 13
//! Закону № 2136-IX): the employer cancels a suspension before the term of its order ends, and the
//! employee returns to work. «У разі прийняття рішення про скасування призупинення дії трудового
//! договору до припинення або скасування воєнного стану або до закінчення строку, встановленого у
//! наказі (розпорядженні) …, роботодавець повинен за 14 календарних днів до відновлення дії
//! трудового договору повідомити працівника про необхідність стати до роботи» (ред. Закону
//! № 4412-IX, з 14.06.2025; з 19.07.2022 — за 10 днів, ред. Закону № 2352-IX; the norm
//! `hr.suspension_resume_notice_days` as of the day of the notice).
//!
//! The document has no movements. The suspension absence ends the day before «Дата відновлення»
//! ([`crate::hr::documents::suspension::term::Order::last`]), and everything else follows from
//! that: the timesheet, the payroll (the days from the resumption are paid by salary, and the ESV
//! minimum still applies to the month), the 90 days of one party
//! ([`crate::hr::documents::suspension::term`]) and the records for the ПФУ («Поновлення дії
//! трудового договору» on that day with this order).

pub mod model;
pub mod print {
    pub mod renewal_order;
}

pub use model::SuspensionRenewalHeader;

use chrono::NaiveDate;
use engine::document::BasedOnCheck;
use engine::prelude::*;
use engine::typed::{
    DocDraft, DocInvariants, FieldSet, FromBasis, Ref, Remainder, Taken, TypedRow,
};

use crate::domain::text::fmt_date;
use crate::hr::Timeline;
use crate::hr::documents::common::header_employee;
use crate::hr::documents::suspension::norms::RESUME_NOTICE_DAYS;
use crate::hr::documents::suspension::{Suspension, SuspensionHeader, term};
use crate::hr::queries::employment::doc_types;

/// The code of the document type.
pub const SUSPENSION_RENEWAL: &str = "hr.suspension_renewal";

engine::document_kind!(
    /// «Відновлення дії трудового договору» (абз. 5 ч. 1 ст. 13 Закону № 2136-IX).
    pub SuspensionRenewal = SUSPENSION_RENEWAL
);

/// A posted renewal as the rule of the term reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Renewal {
    pub doc: Id,
    pub number: String,
    pub date: NaiveDate,
    /// The suspension order.
    pub suspension: Id,
    /// The first day of the work.
    pub resume: NaiveDate,
}

/// The posted renewals of the organization without the document `exclude` (none when the type is
/// not registered): the whole organization, for the reports.
pub fn renewals(
    ctx: &dyn PostingReads,
    org: &Id,
    exclude: Option<Ref<SuspensionRenewal>>,
) -> Result<Vec<Renewal>> {
    if ctx.app().document_meta(SUSPENSION_RENEWAL).is_none() {
        return Ok(Vec::new());
    }
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![SUSPENSION_RENEWAL.to_string()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    let mut out = Vec::new();
    for d in docs
        .iter()
        .filter(|d| exclude.is_none_or(|x| x.id() != d.id))
    {
        out.extend(renewal_of(d)?);
    }
    Ok(out)
}

/// Posted renewals of the suspension order `order`, except the document `exclude`, sorted by date.
/// Reads the index of links by its key (the field `suspension`), so the read is bounded by the
/// order.
pub fn renewals_of(
    ctx: &dyn engine::BoundedReads,
    order: Ref<Suspension>,
    exclude: Option<Ref<SuspensionRenewal>>,
) -> Result<Vec<Renewal>> {
    if ctx.app().document_meta(SUSPENSION_RENEWAL).is_none() {
        return Ok(Vec::new());
    }
    let docs = ctx.documents_referring(
        &order.id(),
        SUSPENSION_RENEWAL,
        SuspensionRenewalHeader::F.suspension.name(),
    )?;
    let mut out = Vec::new();
    for d in docs.iter().filter(|d| {
        d.status == DocStatus::Posted && !d.deletion_mark && exclude.is_none_or(|x| x.id() != d.id)
    }) {
        out.extend(renewal_of(d)?);
    }
    Ok(out)
}

/// The renewal that a document records; `None` if it has no order or no first working day.
fn renewal_of(d: &Document) -> Result<Option<Renewal>> {
    let f = SuspensionRenewalHeader::F;
    Ok(
        match (d.header.read(f.suspension)?, d.header.read(f.resume_date)?) {
            (Some(s), Some(resume)) => Some(Renewal {
                doc: d.id,
                number: d.number.clone(),
                date: d.date,
                suspension: s.id(),
                resume,
            }),
            _ => None,
        },
    )
}

impl DocumentType for SuspensionRenewal {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            SUSPENSION_RENEWAL,
            "Відновлення дії трудового договору",
            "Відновлення дії трудових договорів",
        )
        .number_prefix("ВТ-")
        .printable()
        .based_on_optional(&[doc_types::SUSPENSION])
        // A suspension is resumed after it was ordered (абз. 5 ч. 1 ст. 13 Закону № 2136-IX).
        .base_date(
            BaseDate::consumes("відновлюють дію договору, уже призупинену наказом (абз. 5 ч. 1 ст. 13 Закону № 2136-IX)")
                .field(SuspensionRenewalHeader::F.suspension.name())
                .message("Наказ про призупинення «{base}» пізніший за наказ про відновлення від {date}: {reason}. Оберіть наказ не пізніше {date} або змініть дату наказу"),
        )
        .base_side_none("the suspension only fills the employee, the field «Наказ про призупинення» (its choice is checked against the employee) and the way of the notice")
        .fields(SuspensionRenewalHeader::field_metas())
    }

    fn based_on_check(
        &self,
        _ctx: &dyn engine::InteractiveReads,
        _src: &Document,
    ) -> Result<BasedOnCheck> {
        Ok(BasedOnCheck::available().needs_post())
    }

    /// «Призупинення»: the number, the date and the term of the order.
    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let f = SuspensionRenewalHeader::F;
        doc.header.unset(f.suspension_info);
        if let Some(s) = doc.header.read(f.suspension)?
            && let Ok(src) = ctx.document(&s.id())
        {
            doc.header.write(f.suspension_info, suspension_text(&src)?);
        }
        Ok(())
    }

    fn post(&self, _ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
        // The end of the absence is read from the document, which has no movements.
        Ok(MovementSet::new())
    }
}

/// A suspension order as «ПТ-000001 від 30.09.2026, з 01.10.2026 по 29.12.2026».
pub fn suspension_text(src: &Document) -> Result<String> {
    let s = SuspensionHeader::F;
    let mut text = format!("{} від {}", src.number, fmt_date(src.date));
    if let (Some(start), Some(end)) = (src.header.read(s.start_date)?, src.header.read(s.end_date)?)
    {
        text.push_str(&format!(", з {} по {}", fmt_date(start), fmt_date(end)));
    }
    Ok(text)
}

/// The renewal's invariants (`engine::typed::DocInvariants`): the employee is employed on the date
/// of the order; the suspension is a posted order of this employee that no other renewal has
/// resumed; the resumption falls within its term under the law; the employee was notified in time.
impl DocInvariants for SuspensionRenewal {
    type Reading = DocDraft<SuspensionRenewal>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let (f, h) = (SuspensionRenewalHeader::F, &doc.header);
        let emp = header_employee(ctx, &doc.doc.org, h.employee, errors)?;
        if let Some(e) = &emp
            && !Timeline::load(ctx, &doc.doc.org, e)?.is_employed_on(doc.doc.date)
        {
            errors.push(f.employee.error(format!(
                "Працівник «{}» не працює в організації на {}",
                e.name,
                fmt_date(doc.doc.date)
            )));
        }
        let (Some(emp), Some(s)) = (emp, h.suspension.map(|r| r.id())) else {
            return Ok(());
        };
        let src = match ctx.document(&s) {
            Ok(d) if d.doc_type == doc_types::SUSPENSION && d.status == DocStatus::Posted => d,
            Ok(_) | Err(_) => {
                errors.push(f.suspension.error(format!(
                    "Наказ не знайдено серед проведених наказів про призупинення дії трудового договору «{}»",
                    emp.name
                )));
                return Ok(());
            }
        };
        if let Some(other) = renewals_of(ctx, Ref::new(s), Some(Ref::new(doc.doc.id)))?
            .into_iter()
            .next()
        {
            errors.push(f.suspension.error(format!(
                "Дію трудового договору за наказом {} уже відновлено наказом {} від {} з {}",
                src.number,
                other.number,
                fmt_date(other.date),
                fmt_date(other.resume)
            )));
            return Ok(());
        }
        let Some(resume) = h.resume_date else {
            return Ok(());
        };
        // Takes the term the order had before this renewal cut it short.
        let Some((order, t)) = term::term_of_except(ctx, &src, Some(Ref::new(doc.doc.id)))? else {
            return Ok(());
        };
        if resume <= order.start {
            errors.push(f.resume_date.error(format!(
                "Дата відновлення має бути пізнішою за початок призупинення {} (наказ {})",
                fmt_date(order.start),
                src.number
            )));
        } else if resume > t.end {
            errors.push(f.resume_date.error(format!(
                "Призупинення за наказом {} і так закінчується {}: з {} дія трудового договору відновлюється без окремого наказу (абз. 8 ч. 1, абз. 2 ч. 2 ст. 13 Закону № 2136-IX)",
                src.number,
                fmt_date(t.end),
                fmt_date(kernel::dates::next_day(t.end))
            )));
        }
        check_notice(ctx, &doc.doc, h.notice_date, resume, errors)
    }
}

/// абз. 5 ч. 1 ст. 13 Закону № 2136-IX: the employee is notified «за N календарних днів до
/// відновлення дії трудового договору». N is the norm `hr.suspension_resume_notice_days` on the day
/// of the notice (or on the date of the order while that day is not filled in); with no version
/// there is no rule.
fn check_notice(
    ctx: &dyn PostingReads,
    doc: &Document,
    notice: Option<NaiveDate>,
    resume: NaiveDate,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let f = SuspensionRenewalHeader::F;
    let on = match notice {
        Some(d) => d,
        None => doc.date,
    };
    let Some(days) = RESUME_NOTICE_DAYS.on(ctx, on)? else {
        return Ok(());
    };
    let days = days.get();
    let Some(notice) = notice else {
        errors.push(f.notice_date.error(format!(
            "Зазначте, коли працівника повідомлено про необхідність стати до роботи: не пізніше ніж за {days} календарних днів до відновлення (абз. 5 ч. 1 ст. 13 Закону № 2136-IX)"
        )));
        return Ok(());
    };
    let earliest = kernel::dates::add_days(notice, days);
    if resume < earliest {
        errors.push(f.resume_date.error(format!(
            "Працівника повідомляють про необхідність стати до роботи не пізніше ніж за {days} календарних днів до відновлення (абз. 5 ч. 1 ст. 13 Закону № 2136-IX): з повідомленням від {} дія трудового договору відновлюється не раніше {}",
            fmt_date(notice),
            fmt_date(earliest)
        )));
    }
    Ok(())
}

/// Fills «Відновлення дії трудового договору» на підставі a suspension: its employee, the reference
/// to it, and its way of exchanging information as the way of the notice.
impl FromBasis<Suspension> for SuspensionRenewal {
    fn from_basis(
        basis: &DocDraft<Suspension>,
        taken: &Taken,
        _r: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let f = SuspensionRenewalHeader::F;
        if let Some(e) = basis.header.employee {
            doc.header.write(f.employee, e);
        }
        doc.header
            .write(f.suspension, engine::typed::Link::new(basis.doc.id));
        if let Some(way) = basis.header.communication.clone()
            && !way.trim().is_empty()
        {
            doc.header.write(f.notice_way, way);
        }
        Ok(taken.whole())
    }
}

/// Registers the document type and its print form.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(SuspensionRenewal)
        .place("hr", 59)
        .print(print::renewal_order::RenewalOrder)
        .typed::<SuspensionRenewal>()
        .invariants()
        .based_on::<Suspension>();
}
