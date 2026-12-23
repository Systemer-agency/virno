//! Document `hr.suspension` «Призупинення дії трудового договору» (ст. 13 Закону № 2136-IX): the
//! employer does not give the work and the employee does not do it. The days are not paid and are
//! excluded from the averages; the employment goes on, so the month keeps the ESV minimum. The
//! call-up for military service is a document type of its own (`hr.military_call_up`).
//!
//! The redactions of the law are all versions of norms (`norms/hr.yaml`, [`norms`]):
//! - suspension exists from 24.03.2022 (`hr.suspension_allowed`) and only during martial law
//!   («Прикінцеві положення», п. 3; the norm `martial_law`): an order outside that period is an
//!   error;
//! - since 19.07.2022 the order names the reasons, the way information is exchanged and the
//!   conditions of the resumption (`hr.suspension_order_content`, by the date of the order);
//! - since 14.03.2026 suspensions on the initiative of one party last «сукупно … не більше ніж 90
//!   календарних днів» (`hr.suspension_one_side_max_days`). An order with a longer term loses its
//!   force the next day unless the parties agreed: [`term`] gives «Діє по (за законом)», the
//!   absence ends on that day and there is a warning. A new order of one party after all the days
//!   are used is an error. Orders issued before that date are handled by the norm
//!   `hr.suspension_count_before_limit`.

pub mod model;
pub mod norms;
pub mod term;
pub mod print {
    pub mod suspension_order;
}

pub use model::{SuspensionHeader, SuspensionInitiative};

use crate::hr::rules::notices::HrDocNotice as N;
use chrono::NaiveDate;
use engine::document::Phase;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{DocDraft, DocInvariants, FieldSet, Ref, TypedRow};
use kernel::Days;

use crate::domain::text::fmt_date;
use crate::hr::documents::common::check_absence;
// Martial law is a norm of the core (several areas read it).
use crate::hr::queries::employment::doc_types;
use engine::norms::keys::MARTIAL_LAW;

engine::document_kind!(
    /// «Призупинення дії трудового договору» (ст. 13 Закону № 2136-IX): the days are not paid and
    /// have no ESV, and they are excluded from the averages. The employment continues, so the month
    /// stays complete for the ESV minimum. The timesheet shows the days as ІН. They end on «Діє по
    /// (за законом)».
    pub Suspension = doc_types::SUSPENSION
);

impl DocumentType for Suspension {
    /// The withdrawal rule reads the posted renewals of this order (`suspension_renewal`, field
    /// `suspension`), found by the reference key, and rejects the withdrawal with «спершу скасуйте
    /// проведення наказу про відновлення».
    fn withdrawal_reads_referrers(&self) -> bool {
        true
    }

    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            doc_types::SUSPENSION,
            "Призупинення дії трудового договору",
            "Призупинення дії трудових договорів",
        )
        .number_prefix("ПТ-")
        .printable()
        .fields(SuspensionHeader::field_metas())
    }

    /// «Використано днів з ініціативи однієї сторони» and «Діє по (за законом)» among the posted
    /// orders of the employee ([`term::term_of`]).
    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let f = SuspensionHeader::F;
        doc.header.unset(f.used_days);
        doc.header.unset(f.effective_end);
        let Some((order, t)) = term::term_of(ctx, doc)? else {
            return Ok(());
        };
        if order.one_side && t.limit.is_some() {
            doc.header.write(f.used_days, Days::new(t.used));
        }
        if !t.spent {
            doc.header.write(f.effective_end, t.end);
        }
        Ok(())
    }

    /// An early resumption cuts the term of this order short, so it has to be unposted before this
    /// order (the renewals are other documents). An order of one party longer than the limit loses
    /// its force the day after «Діє по (за законом)» (абз. 2 ч. 2 ст. 13 Закону № 2136-IX); the
    /// days used by the earlier orders make the term, so the warning belongs to the posting, not to
    /// the form.
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Commit if out.shows_warnings() => {}
            Phase::Edit | Phase::Commit => return Ok(()),
            Phase::Withdraw => {
                if let Some(r) = crate::hr::documents::suspension_renewal::renewals_of(
                    ctx,
                    Ref::new(doc.id),
                    None,
                )?
                .into_iter()
                .next()
                {
                    out.error(FieldError::new(
                        SuspensionHeader::F.end_date.name(),
                        format!(
                            "Дію трудового договору за цим наказом достроково відновлено наказом {} від {}: спершу скасуйте проведення наказу про відновлення",
                            r.number,
                            fmt_date(r.date)
                        ),
                    ));
                }
                return Ok(());
            }
        }
        let Some((order, t)) = term::term_of(ctx, doc)? else {
            return Ok(());
        };
        let Some(limit) = t.limit.filter(|_| t.lapses(&order)) else {
            return Ok(());
        };
        // Three points on their fields: the rule, the days used, the day the order lapses.
        let f = SuspensionHeader::F;
        out.notice(Notice::on(N::SuspensionUnilateralLimit, FieldError::new(
            f.initiative.name(),
            format!(
                "Призупинення з ініціативи однієї сторони — сукупно не більше {} календарних днів під час воєнного стану (абз. 3 ч. 1 ст. 13 Закону № 2136-IX)",
                limit.days
            ),
        )));
        out.notice(Notice::on(
            N::SuspensionUnilateralLimit,
            FieldError::new(
                f.used_days.name(),
                if t.counted.is_empty() {
                    format!("Використано до цього наказу: {} дн.", t.used)
                } else {
                    format!(
                        "Використано до цього наказу: {} дн. (накази {})",
                        t.used,
                        t.counted.join(", ")
                    )
                },
            ),
        ));
        out.notice(Notice::on(N::SuspensionUnilateralLimit, FieldError::new(
            f.effective_end.name(),
            format!(
                "Наказ діє по {}, з {} він утрачає чинність і дія трудового договору відновлюється (абз. 2 ч. 2 ст. 13 Закону № 2136-IX). Щоб призупинити довше, позначте «Продовжено за згодою сторін»",
                fmt_date(t.end),
                fmt_date(kernel::dates::next_day(t.end))
            ),
        )));
        Ok(())
    }

    fn post(&self, _ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
        // The absence is read from the document; it has no movements.
        Ok(MovementSet::new())
    }
}

/// Where the martial law ends for a suspension of `start..=end` («Прикінцеві положення» п. 3
/// Закону № 2136-IX: the law is in force in the period of the martial law).
enum MartialBound {
    /// Martial law is in force on every day.
    Inside,
    /// Not in force on the start date; the last day of the martial law before it, if any.
    StartOutside(Option<NaiveDate>),
    /// In force on the start date, ends before the end date: its last day.
    EndsOn(NaiveDate),
}

/// The martial law over `start..=end` by the versions of the norm `martial_law`.
fn martial_bound(ctx: &dyn PostingReads, start: NaiveDate, end: NaiveDate) -> Result<MartialBound> {
    match MARTIAL_LAW.version(ctx, start)? {
        Some((true, _)) => {}
        Some((false, v)) => {
            let before = kernel::dates::prev_day(v.valid_from);
            let was = MARTIAL_LAW.version(ctx, before)?.is_some_and(|(on, _)| on);
            return Ok(MartialBound::StartOutside(was.then_some(before)));
        }
        None => return Ok(MartialBound::StartOutside(None)),
    }
    let mut starts: Vec<NaiveDate> = MARTIAL_LAW
        .versions(ctx)?
        .into_iter()
        .filter(|v| v.status.applies() && start < v.valid_from && v.valid_from <= end)
        .map(|v| v.valid_from)
        .collect();
    starts.sort();
    for from in starts {
        if MARTIAL_LAW.version(ctx, from)?.is_some_and(|(on, _)| !on) {
            return Ok(MartialBound::EndsOn(kernel::dates::prev_day(from)));
        }
    }
    Ok(MartialBound::Inside)
}

/// The first day of the switch `hr.suspension_allowed` (the entry into force of ст. 13), for the
/// text of the error.
fn allowed_from(ctx: &dyn PostingReads) -> Result<Option<NaiveDate>> {
    Ok(norms::SUSPENSION_ALLOWED
        .versions(ctx)?
        .into_iter()
        .filter(|v| v.status.applies() && v.value.trim() == "1")
        .map(|v| v.valid_from)
        .min())
}

/// Whether a text field is blank.
fn blank(v: Option<&String>) -> bool {
    v.is_none_or(|s| s.trim().is_empty())
}

/// Checks the rules of ст. 13 Закону № 2136-IX by the dates of the order (see above). `Ok(false)`
/// means the order is outside the law, so the other checks are not run.
fn check_law(
    ctx: &dyn PostingReads,
    doc: &DocDraft<Suspension>,
    errors: &mut Vec<FieldError>,
) -> Result<bool> {
    let f = SuspensionHeader::F;
    let h = &doc.header;
    let Some(start) = h.start_date else {
        return Ok(true);
    };
    if !norms::SUSPENSION_ALLOWED.in_force(ctx, start)? {
        let since = match allowed_from(ctx)? {
            Some(d) => format!(" з {}", fmt_date(d)),
            None => String::new(),
        };
        errors.push(FieldError::new(
            f.start_date.name(),
            format!(
                "Призупинення дії трудового договору запроваджено Законом № 2136-IX{since} (ст. 13): на {} його оформити не можна",
                fmt_date(start)
            ),
        ));
        return Ok(false);
    }
    // A draft without the end date: its error is that of the required field.
    let end = match h.end_date {
        Some(e) => e,
        None => start,
    };
    match martial_bound(ctx, start, end)? {
        MartialBound::Inside => {}
        MartialBound::StartOutside(last) => {
            errors.push(FieldError::new(
                f.start_date.name(),
                match last {
                    Some(d) => format!(
                        "Закон № 2136-IX діє лише в період воєнного стану («Прикінцеві положення», п. 3): призупинення можливе не пізніше {}",
                        fmt_date(d)
                    ),
                    None => "Закон № 2136-IX діє лише в період воєнного стану («Прикінцеві положення», п. 3): на дату початку призупинення він не діє".to_string(),
                },
            ));
            return Ok(false);
        }
        MartialBound::EndsOn(last) => errors.push(FieldError::new(
            f.end_date.name(),
            format!(
                "Закон № 2136-IX діє лише в період воєнного стану («Прикінцеві положення», п. 3): призупинення можливе не пізніше {} — останнього дня воєнного стану, і за згодою сторін теж (абз. 4 ч. 1 ст. 13)",
                fmt_date(last)
            ),
        )),
    }
    // ч. 2 ст. 13: what the order must say depends on the date of the order. Before 24.03.2022 the
    // norm is not in force, so nothing is required (there is no suspension then:
    // `SUSPENSION_ALLOWED` rejects it).
    if norms::SUSPENSION_ALLOWED.in_force(ctx, doc.doc.date)?
        && norms::ORDER_CONTENT.on(ctx, doc.doc.date)? == Some(norms::OrderContent::OrderRequisites)
    {
        for (field, value, text) in [
            (
                f.reasons.name(),
                h.reasons.as_ref(),
                "Зазначте причини призупинення, зокрема чому обидві сторони не можуть виконувати свої обов'язки (ч. 2 ст. 13 Закону № 2136-IX)",
            ),
            (
                f.communication.name(),
                h.communication.as_ref(),
                "Зазначте спосіб обміну інформацією з працівником (ч. 2 ст. 13 Закону № 2136-IX)",
            ),
            (
                f.resume_conditions.name(),
                h.resume_conditions.as_ref(),
                "Зазначте умови відновлення дії трудового договору (ч. 2 ст. 13 Закону № 2136-IX)",
            ),
        ] {
            if blank(value) {
                errors.push(FieldError::new(field, text));
            }
        }
    }
    let limit = term::limit_on(ctx, end)?;
    let agreed = h.agreement_extended == Some(true);
    if let Some(l) = limit
        && h.initiative.is_none()
    {
        errors.push(FieldError::new(
            f.initiative.name(),
            format!(
                "Зазначте, з чиєї ініціативи призупинено дію договору: з {} з ініціативи однієї сторони — сукупно не більше {} календарних днів під час воєнного стану (абз. 3 ч. 1 ст. 13 Закону № 2136-IX)",
                fmt_date(l.from),
                l.days
            ),
        ));
    }
    if agreed && blank(h.agreement_basis.as_ref()) {
        errors.push(FieldError::new(
            f.agreement_basis.name(),
            match limit {
                Some(l) => format!(
                    "Зазначте документ, яким сторони погодили строк понад {} днів (абз. 4 ч. 1 ст. 13 Закону № 2136-IX)",
                    l.days
                ),
                None => "Зазначте документ, яким сторони погодили строк призупинення (абз. 4 ч. 1 ст. 13 Закону № 2136-IX)".to_string(),
            },
        ));
    }
    if let Some((_, t)) = term::term_of(ctx, &doc.doc)?
        && t.spent
        && let Some(l) = t.limit
    {
        errors.push(FieldError::new(
            f.start_date.name(),
            format!(
                "Призупинення з ініціативи однієї сторони вже тривало {} календарних днів під час воєнного стану (накази {}): новий наказ без згоди сторін неможливий (абз. 3, 4 ч. 1 ст. 13 Закону № 2136-IX)",
                l.days,
                t.counted.join(", ")
            ),
        ));
    }
    Ok(true)
}

/// The invariants of the suspension (`engine::typed::DocInvariants`): the rules of
/// ст. 13 Закону № 2136-IX ([`check_law`]), then the absence checked against the employment and
/// the other absences.
impl DocInvariants for Suspension {
    type Reading = DocDraft<Suspension>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        if check_law(ctx, doc, errors)? {
            check_absence(ctx, &doc.doc, errors, true)?;
        }
        Ok(())
    }
}

/// Registers the document type, its norms and its print forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(Suspension)
        .place("hr", 58)
        .print(print::suspension_order::SuspensionOrder)
        .typed::<Suspension>()
        .invariants();
}
