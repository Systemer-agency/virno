//! Document `hr.vacation_compensation` «Компенсація відпустки»: the compensation of unused vacation
//! days without a dismissal, accrued by the document itself, as a dismissal does (a separate
//! accrual document of `crate::payroll::interim`; ЄСВ is charged by the monthly payroll of the
//! month of the document):
//! * `CONSCRIPTION`: ч. 2 ст. 24 Закону «Про відпустки», ч. 2 ст. 83 КЗпП (з 24.12.2023, Закон
//!   № 3494-IX; the norm `hr.conscription_vacation_compensation` on the date of the application).
//!   All the unused days of the annual vacations and of ст. 19 go to an employee called up for the
//!   military service, on an application filed no later than the last day of the month of the
//!   release from work (the order «Призов на військову службу»);
//! * `PART_REPLACEMENT`: ч. 5 ст. 24 (до 24.12.2023 — ч. 4), ч. 5 ст. 83 КЗпП. A part of the annual
//!   vacation of a working year is replaced, and the vacations granted in that year stay at least
//!   `hr.vacation_replacement_min_days` (24) calendar days; not for a minor (ч. 6 ст. 24).
//!
//! It is not a kind of «Відпустка»: a vacation is an absence with dates, a timesheet code, the ЄСВ
//! by months and the КТН 10 of Д1, and a compensation has none of them. The average follows Порядок
//! № 100, п. 2 абз. 1–2, п. 7 ([`calc`]).

pub mod calc;
pub mod model;
pub mod print {
    pub mod vacation_compensation_order;
}

pub use model::{CompensationBasis, ReplacedKind, VacationCompensationHeader};

use chrono::{Days, NaiveDate};
use engine::document::Phase;
use engine::prelude::*;

use crate::hr::rules::notices::HrDocNotice as N;
use engine::notice::Notice;
use engine::typed::{AnyDocRef, DocDraft, DocInvariants, FieldSet, Ref, RegisterRecord, TypedRow};
use kernel::Days as DayCount;
use kernel::FractionalDays;

use crate::domain::text::fmt_date;
use crate::hr::documents::common::{average_gap_warning, header_employee, put_withholdings};
use crate::hr::documents::military_call_up::{CallUpEvent, MilitaryCallUpHeader};
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::model::norms::keys as norms;
use crate::hr::model::policy::HrPolicy;
use crate::hr::queries::employment::{Timeline, doc_types};
use crate::hr::queries::vacation_rights::{Rights, kind_accumulates, rights, round_days, whole};
use crate::hr::registers::hr_vacation_days::{VACATION_DAYS, VacationDaysMove};
use crate::payroll::interim;
use crate::payroll::{Kinds, kind_codes};

engine::document_kind!(
    /// «Компенсація відпустки» (ч. 2, 5 ст. 24 Закону «Про відпустки»).
    pub VacationCompensation = doc_types::VACATION_COMPENSATION
);

impl DocumentType for VacationCompensation {
    /// A posted document whose average the accruals of its base period no longer produce
    /// (`average_check`) is judged once per saved version, and the result is kept as the verdict of
    /// the document.
    fn judges(&self) -> bool {
        true
    }

    fn judge(&self, ctx: &dyn PostingReads, doc: &Document) -> Result<engine::DocJudgement> {
        crate::hr::documents::average_check::judge(ctx, doc)
    }

    fn meta(&self) -> DocumentTypeMeta {
        interim::with_tables(
            DocumentTypeMeta::of(
                doc_types::VACATION_COMPENSATION,
                "Компенсація відпустки",
                "Компенсації відпусток",
            )
            .total_labels(&[
                engine::meta::total_labels::TOTAL,
                ("accrued", "Нараховано"),
                ("pdfo", "ПДФО"),
                ("militaryLevy", "Військовий збір"),
                ("toPay", "До виплати"),
            ])
            .moves(&[
                "payroll.accruals",
                "payroll.taxes",
                "payroll.deductions",
                "payroll.settlements",
                "hr.vacation_days",
            ])
            .number_prefix("КВД-")
            .printable()
            .fields(VacationCompensationHeader::field_metas()),
        )
    }

    fn new_draft(
        &self,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        _based_on: Option<&Document>,
    ) -> Result<()> {
        let date = doc.date;
        doc.header
            .write(VacationCompensationHeader::F.request_date, date);
        Ok(())
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        compute(ctx, doc)
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let mut set = MovementSet::new();
        interim::post(ctx, doc, &mut set)?;
        post_days(ctx, doc, &mut set)?;
        Ok(set)
    }

    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        // Checks the withholdings stored behind the rows; posting rejects them with the same text.
        out.notices(interim::stale_warning(ctx, doc)?);
        let f = VacationCompensationHeader::F;
        let days = days_of(doc)?;
        // ч. 2 ст. 24: «за всі не використані ними дні»
        if doc.header.read(f.basis)? == Some(CompensationBasis::Conscription)
            && let Some(proposed) = proposed_days(ctx, doc)?
            && days < proposed
        {
            out.notice(Notice::on(N::ConscriptCompensationFewerDays, FieldError::new(
                f.days.name(),
                format!(
                    "Компенсується {days} з {proposed} невикористаних днів: призваному на військову службу компенсацію виплачують за всі невикористані дні (ч. 2 ст. 24 Закону «Про відпустки»)"
                ),
            )));
        }
        Ok(())
    }

    /// Warnings that read the books and the other documents (warnings of the posting, not of the
    /// form): a stale average of a posted document, gaps in the average earnings and the days of
    /// the vacation rights before 2024.
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != Phase::Commit || !out.shows_warnings() {
            return Ok(());
        }
        // The stamp of the fill still holds, so its warnings stand and the averages are neither
        // computed nor stale.
        let stamped = crate::hr::documents::common::stamped(ctx, doc)?;
        // Covers a document posted with a preliminary average whose base month has since been
        // accrued.
        if stamped.is_none()
            && let Some(stale) = crate::hr::documents::average_check::warning(ctx, doc)?
        {
            out.notices(crate::payroll::PayrollNotice::kept(vec![stale])?);
        }
        let f = VacationCompensationHeader::F;
        let days = days_of(doc)?;
        if days > 0 {
            let date = doc.date;
            let gaps = match &stamped {
                Some(w) => w.base.clone(),
                None => average_gap_warning(ctx, doc, f.avg_daily.name(), |i| {
                    i.order_100(ctx, date)
                        .map(|r| r.gap_warnings(f.avg_daily.name()))
                })?,
            };
            out.notices(crate::payroll::PayrollNotice::kept(gaps)?);
            let r = match rights_of(ctx, doc)? {
                Some((_, r)) => Some(scoped_rights(doc, &r)?),
                None => None,
            };
            let rounding = HrPolicy::for_org(ctx, &doc.org, date)?.vacation_days_rounding;
            out.notices(calc::before_2024_gap_warning(
                ctx,
                doc,
                r.as_ref(),
                date,
                days,
                rounding,
                f.compensation.name(),
            )?);
        }
        Ok(())
    }
}

/// The fill of the form ([`DocumentType::fill`]) and the computation the check of a posted
/// document repeats (`average_check`): one body over the bounded reads.
pub(crate) fn compute(ctx: &dyn engine::BoundedReads, doc: &mut Document) -> Result<()> {
    // A decided overpayment keeps the sums.
    if crate::hr::documents::average_check::fill_decided(ctx, doc, |c| compute(ctx, c))?.is_some() {
        return Ok(());
    }
    let f = VacationCompensationHeader::F;
    let before = proposed_days(ctx, doc)?;
    doc.header.unset(f.unused_vacation_days_proposed);
    if let Some((_, r)) = rights_of(ctx, doc)? {
        let exact = balance(doc, &r)?;
        doc.header
            .write(f.unused_vacation_days_proposed, exact.normalized());
    }
    // The days follow the balance while the accountant has not typed another number (as the
    // dismissal).
    if let Some(now) = proposed_days(ctx, doc)? {
        let typed = doc.header.read(f.days)?.map(DayCount::get);
        let follows = match (typed, before) {
            (None, _) => true,
            (Some(t), Some(b)) => t == b,
            (Some(_), None) => false,
        };
        if follows {
            doc.header.write(f.days, DayCount::new(now));
        }
    }
    for k in [
        f.avg_daily.name(),
        f.compensation.name(),
        f.pdfo.name(),
        f.military_levy.name(),
        f.to_pay.name(),
        f.calculation.name(),
    ] {
        doc.header.remove(k);
    }
    interim::clear(doc);
    // A fill that computes no average leaves no calculation stamp.
    crate::domain::average_stamp::clear(doc);
    let days = days_of(doc)?;
    let Some(emp) = crate::hr::documents::common::load_employee_opt(ctx, doc)? else {
        return Ok(());
    };
    if days <= 0 {
        return Ok(());
    }
    let date = doc.date;
    let kinds = Kinds::load(ctx)?;
    let kind = kinds.by_code(kind_codes::VACATION_COMPENSATION)?;
    let rounding = HrPolicy::for_org(ctx, &doc.org, date)?.vacation_days_rounding;
    // The replaced part belongs to one working year, so its days earned by 31.12.2023 are those of
    // that year.
    let scoped = match rights_of(ctx, doc)? {
        Some((_, r)) => Some(scoped_rights(doc, &r)?),
        None => None,
    };
    let c = calc::compensate(
        ctx,
        doc,
        &emp,
        scoped.as_ref(),
        date,
        days,
        rounding,
        (f.days.name(), f.compensation.name(), f.avg_daily.name()),
        0,
        kind.id,
    )?;
    doc.header.write(f.avg_daily, c.avg_daily);
    doc.header.write(f.compensation, c.amount);
    interim::retax(ctx, doc, &c.rows)?;
    put_withholdings(doc);
    doc.header.write(f.calculation, c.notes.join("; "));
    let ex = ctx.explain();
    for (subject, trace) in c.traces {
        ex.put(subject, trace);
    }
    // This is the last write, so the stamp describes the filled document. It is written when the
    // fill computed the average that the open document warns by (the 12 months).
    match c.gaps {
        Some(gaps) => crate::domain::average_stamp::put(
            doc,
            c.prints,
            crate::domain::average_stamp::CalcWarnings {
                base: gaps,
                ..Default::default()
            },
        ),
        None => Ok(()),
    }
}

/// The compensated days on the form (0 if there are none).
fn days_of(doc: &Document) -> Result<i64> {
    Ok(match doc.header.read(VacationCompensationHeader::F.days)? {
        Some(d) => d.get(),
        None => 0,
    })
}

/// The document's call-up order, if it is a posted call-up of the employee.
fn call_up(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<Document>> {
    let f = VacationCompensationHeader::F;
    let Some(base) = doc.header.read(f.base_document)? else {
        return Ok(None);
    };
    let Some(d) = ctx.document_opt(&base.id())? else {
        return Ok(None);
    };
    let same = d
        .header
        .read(MilitaryCallUpHeader::F.employee)?
        .map(|e| e.id())
        == doc.header.read(f.employee)?.map(|e| e.id());
    let call = d.header.read(MilitaryCallUpHeader::F.event)? == Some(CallUpEvent::CallUp);
    Ok((same && call && d.status == DocStatus::Posted).then_some(d))
}

/// The first day of the release from work under the document's call-up.
fn released_on(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<NaiveDate>> {
    match call_up(ctx, doc)? {
        Some(d) => d.header.read(MilitaryCallUpHeader::F.start_date),
        None => Ok(None),
    }
}

/// The balance date: for a call-up, the last day before the release from work (the days are earned
/// up to it); for a replacement, the date of the document.
fn balance_day(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<NaiveDate> {
    let f = VacationCompensationHeader::F;
    Ok(match doc.header.read(f.basis)? {
        Some(CompensationBasis::Conscription) => {
            match released_on(ctx, doc)?.and_then(|d| d.checked_sub_days(Days::new(1))) {
                Some(d) => d,
                // No call-up yet (its error is the invariant's): the date of the order.
                None => doc.date,
            }
        }
        Some(CompensationBasis::PartReplacement) | None => doc.date,
    })
}

/// The employee's rights on the balance date, without this document.
fn rights_of(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<(Employee, Rights)>> {
    let Some(emp) = crate::hr::documents::common::load_employee_opt(ctx, doc)? else {
        return Ok(None);
    };
    let on = balance_day(ctx, doc)?;
    let tl = Timeline::load_excluding(ctx, &doc.org, &emp, Some(AnyDocRef(doc.id)))?;
    if !tl.is_employed_on(on) {
        return Ok(None);
    }
    let r = rights(ctx, &doc.org, &emp, &tl, on, Some(AnyDocRef(doc.id)))?;
    Ok(Some((emp, r)))
}

/// The balance the document compensates: all the accumulating kinds (a call-up), or the chosen
/// kind of the chosen working year (a replacement).
fn balance(doc: &Document, r: &Rights) -> Result<FractionalDays> {
    let f = VacationCompensationHeader::F;
    Ok(match doc.header.read(f.basis)? {
        Some(CompensationBasis::PartReplacement) => {
            let (Some(from), Some(kind)) = (
                doc.header.read(f.work_year_from)?,
                doc.header.read(f.right_kind)?,
            ) else {
                return Ok(FractionalDays::ZERO);
            };
            r.working_years()
                .filter(|y| y.from == from)
                .flat_map(|y| y.kinds.iter())
                .filter(|k| k.kind == kind.code())
                .map(|k| k.balance.positive_part())
                .sum()
        }
        Some(CompensationBasis::Conscription) | None => r.unused(),
    })
}

/// The rights the compensation takes its days from. A replacement uses only the chosen working year
/// and kind (the split by 31.12.2023 is of that year).
fn scoped_rights(doc: &Document, r: &Rights) -> Result<Rights> {
    let f = VacationCompensationHeader::F;
    Ok(match doc.header.read(f.basis)? {
        Some(CompensationBasis::PartReplacement) => {
            let from = doc.header.read(f.work_year_from)?;
            let kind = doc.header.read(f.right_kind)?.map(ReplacedKind::code);
            let mut r = r.clone();
            r.work_years.retain(|y| Some(y.from) == from && !y.calendar);
            for y in &mut r.work_years {
                y.kinds.retain(|k| Some(k.kind.as_str()) == kind);
            }
            r
        }
        Some(CompensationBasis::Conscription) | None => r.clone(),
    })
}

/// The proposed whole days: the balance rounded by the policy `hr.vacationDaysRounding`.
fn proposed_days(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<i64>> {
    let Some(exact) = doc
        .header
        .read(VacationCompensationHeader::F.unused_vacation_days_proposed)?
        .map(FractionalDays::positive_part)
    else {
        return Ok(None);
    };
    let rounding = HrPolicy::for_org(ctx, &doc.org, doc.date)?.vacation_days_rounding;
    Ok(round_days(exact, rounding).whole_days().map(DayCount::get))
}

/// Movements of a posted compensation: the compensated days (−) of `hr.vacation_days`. A call-up
/// takes them from the working years in order (FIFO, like a dismissal); a replacement takes them
/// from the chosen kind of the chosen year.
fn post_days(ctx: &dyn PostingReads, doc: &Document, set: &mut MovementSet) -> Result<()> {
    if ctx.app().register_def(VACATION_DAYS).is_err() {
        return Ok(());
    }
    let f = VacationCompensationHeader::F;
    let days = days_of(doc)?;
    let Some(eid) = doc.header.read(f.employee)? else {
        return Ok(());
    };
    if days <= 0 {
        return Ok(());
    }
    let mut left = whole(days);
    match doc.header.read(f.basis)? {
        Some(CompensationBasis::PartReplacement) => {
            if let (Some(from), Some(kind)) = (
                doc.header.read(f.work_year_from)?,
                doc.header.read(f.right_kind)?,
            ) {
                set.movement(
                    VacationDaysMove {
                        employee: Ref::new(eid.id()),
                        kind: kind.code().to_string(),
                        work_year: from,
                        days: left,
                    }
                    .expense(),
                );
            }
        }
        Some(CompensationBasis::Conscription) | None => {
            let Some((_, r)) = rights_of(ctx, doc)? else {
                return Ok(());
            };
            let mut last = None;
            for y in &r.work_years {
                for k in y.kinds.iter().filter(|k| kind_accumulates(&k.kind)) {
                    last = Some((y.from, k.kind.clone()));
                    let take = left.min_of(k.balance.positive_part());
                    if take.is_positive() {
                        set.movement(
                            VacationDaysMove {
                                employee: Ref::new(eid.id()),
                                kind: k.kind.clone(),
                                work_year: y.from,
                                days: take,
                            }
                            .expense(),
                        );
                        left -= take;
                    }
                }
            }
            if left.is_positive()
                && let Some((from, kind)) = last
            {
                set.movement(
                    VacationDaysMove {
                        employee: Ref::new(eid.id()),
                        kind,
                        work_year: from,
                        days: left,
                    }
                    .expense(),
                );
            }
        }
    }
    Ok(())
}

/// The last day of the month of `d`.
fn month_end(d: NaiveDate) -> NaiveDate {
    Period::of(d).last_day()
}

/// The invariants of the compensation (`engine::typed::DocInvariants`).
impl DocInvariants for VacationCompensation {
    type Reading = DocDraft<VacationCompensation>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let (f, h) = (VacationCompensationHeader::F, &doc.header);
        let d = &doc.doc;
        let days = match h.days {
            Some(d) => d.get(),
            None => 0,
        };
        if days < 0 {
            errors.push(f.days.error("Кількість днів не може бути від'ємною"));
        }
        let Some(emp) = header_employee(ctx, &d.org, h.employee, errors)? else {
            return Ok(());
        };
        let Some(applied) = h.request_date else {
            return Ok(());
        };
        if applied > d.date {
            errors.push(f.request_date.error(format!(
                "Дата заяви пізніша за дату наказу {}",
                fmt_date(d.date)
            )));
        }
        match h.basis {
            Some(CompensationBasis::Conscription) | None => {
                // Under ч. 2 ст. 24 Закону «Про відпустки» (Закон № 3494-IX) there is no right
                // before the norm. The norm is read on the date of the application, the fact it
                // ties the payment to.
                if !norms::CONSCRIPTION_VACATION_COMPENSATION.in_force(ctx, applied)? {
                    errors.push(f.request_date.error(
                        "Компенсацію без звільнення працівникові, призваному на військову службу, виплачують за заявою, поданою з дня набрання чинності ч. 2 ст. 24 Закону «Про відпустки» (Закон № 3494-IX, з 24.12.2023)",
                    ));
                }
                match released_on(ctx, d)? {
                    None => errors.push(f.base_document.error(
                        "Оберіть проведений наказ «Призов на військову службу» цього працівника (подія — призов)",
                    )),
                    Some(from) if applied > month_end(from) => {
                        errors.push(f.request_date.error(format!(
                            "Заяву про компенсацію невикористаної відпустки подають не пізніше останнього дня місяця, в якому працівника увільнено від роботи у зв'язку з призовом: до {} (ч. 2 ст. 24 Закону «Про відпустки», ч. 2 ст. 83 КЗпП)",
                            fmt_date(month_end(from))
                        )));
                    }
                    Some(_) => {}
                }
                if let Some((_, r)) = rights_of(ctx, d)? {
                    let rounding = HrPolicy::for_org(ctx, &d.org, d.date)?.vacation_days_rounding;
                    let max = match round_days(r.unused(), rounding).whole_days() {
                        Some(d) => d.get(),
                        None => 0,
                    };
                    if days > max {
                        errors.push(f.days.error(format!(
                            "Компенсувати можна не більше невикористаних днів: {max}"
                        )));
                    }
                }
            }
            Some(CompensationBasis::PartReplacement) => {
                check_replacement(ctx, doc, &emp, applied, days, errors)?;
            }
        }
        Ok(())
    }
}

/// Checks a replacement under ч. 5, 6 ст. 24 Закону «Про відпустки», ч. 5, 6 ст. 83 КЗпП: the
/// replaced days do not exceed the balance of the chosen kind in the working year; the full right
/// of the year (the accumulating annual kinds) minus the days replaced in it stays at least
/// `hr.vacation_replacement_min_days`; and there is no replacement for a minor (`hr.minor_age`).
fn check_replacement(
    ctx: &dyn PostingReads,
    doc: &DocDraft<VacationCompensation>,
    emp: &Employee,
    applied: NaiveDate,
    days: i64,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let (f, h, d) = (VacationCompensationHeader::F, &doc.header, &doc.doc);
    if let Some(birth) = crate::hr::model::person::PersonInfo::of(ctx, emp)?.birth_date
        && crate::hr::model::person::younger_than(
            birth,
            applied,
            norms::MINOR_AGE.on(ctx, applied)?,
        )
    {
        errors.push(f.employee.error(
            "Особам віком до вісімнадцяти років заміна відпустки грошовою компенсацією не допускається (ч. 6 ст. 24 Закону «Про відпустки»)",
        ));
        return Ok(());
    }
    let (Some(from), Some(kind)) = (h.work_year_from, h.right_kind) else {
        if h.work_year_from.is_none() {
            errors.push(
                f.work_year_from
                    .error("Оберіть робочий рік, частину відпустки за який замінюють"),
            );
        }
        if h.right_kind.is_none() {
            errors.push(f.right_kind.error("Оберіть вид щорічної відпустки"));
        }
        return Ok(());
    };
    let Some((_, r)) = rights_of(ctx, d)? else {
        return Ok(());
    };
    let Some(year) = r.working_years().find(|y| y.from == from) else {
        errors.push(f.work_year_from.error(format!(
            "Робочого року з {} у працівника немає",
            fmt_date(from)
        )));
        return Ok(());
    };
    let left = year
        .kinds
        .iter()
        .filter(|k| k.kind == kind.code())
        .map(|k| k.balance.positive_part())
        .sum::<FractionalDays>();
    if whole(days) > left {
        errors.push(f.days.error(format!(
            "Компенсувати можна не більше невикористаних днів робочого року: {}",
            left.normalized()
        )));
        return Ok(());
    }
    // The full right of the year: the annual main and additional kinds (ст. 19 is not a part of the
    // annual vacation).
    let annual: Vec<_> = year
        .kinds
        .iter()
        .filter(|k| {
            k.kind == ReplacedKind::Annual.code() || k.kind == ReplacedKind::Additional.code()
        })
        .collect();
    let entitled: FractionalDays = annual.iter().map(|k| k.entitled).sum();
    let replaced: FractionalDays = annual.iter().map(|k| k.compensated).sum();
    let stays = entitled - replaced - whole(days);
    let min = norms::VACATION_REPLACEMENT_MIN_DAYS.on(ctx, applied)?;
    if stays < whole(min.get()) {
        errors.push(f.days.error(format!(
            "Заміна частини щорічної відпустки грошовою компенсацією можлива, лише якщо надана тривалість щорічної та додаткових відпусток за робочий рік {}–{} лишається не менше {} календарних днів: після заміни {days} дн. — {} (ч. 5 ст. 24 Закону «Про відпустки», ч. 5 ст. 83 КЗпП)",
            fmt_date(year.from),
            fmt_date(year.to),
            min.get(),
            stays.normalized()
        )));
    }
    Ok(())
}

/// Registers the document type and its print form.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(VacationCompensation)
        .place("hr", 58)
        .print(print::vacation_compensation_order::VacationCompensationOrder)
        .typed::<VacationCompensation>()
        .invariants();
}
