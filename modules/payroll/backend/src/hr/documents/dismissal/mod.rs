//! Document `hr.dismissal` «Звільнення» (наказ за типовою формою № П-4). It closes the employment
//! in `payroll.hr` and itself accrues the compensation for unused vacation (КЗпП ч. 1 ст. 83, Закон
//! «Про відпустки» ч. 1 ст. 24: for all unused days; the average follows Порядок № 100, п. 2
//! абз. 1–2, п. 7), so that it is paid on the day of dismissal (ч. 1 ст. 116 КЗпП: the deadline
//! only; see [`crate::payroll::interim`]). Its additional rules are in [`validate`], and dismissal
//! as a disciplinary action is in [`disciplinary`].

pub mod disciplinary;
pub mod rights;
pub mod print {
    pub mod dismissal_amounts_notice;
    pub mod dismissal_order;
}
pub mod model;
pub mod norms;
pub mod validate;

pub use model::{DismissalBasis, DismissalHeader};

use crate::hr::rules::notices::HrDocNotice as N;
use chrono::{Days, NaiveDate};
use engine::document::BasedOnCheck;
use engine::document::Phase;
use engine::explain::Subject;
use engine::kinds::Employee as EmployeeKind;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{AnyDocRef, DocDraft, DocInvariants, FieldSet, Ref, TypedRow};
use kernel::Days as DayCount;
use kernel::Exact;
use kernel::FractionalDays;
use kernel::trace::{Calc, Source, Trace};

use crate::domain::text::{fmt_amount, fmt_date};
use crate::hr::documents::common::{
    average_gap_warning, header_employee, load_employee_opt, preview_inputs, put_withholdings,
};
use crate::hr::documents::disciplinary_action::DisciplinaryAction;
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::model::policy::{HrPolicy, VacationDaysRounding};
use crate::hr::queries::employment::{Absences, Timeline, doc_types};
use crate::hr::queries::vacation_rights::round_days;
use crate::hr::registers::payroll_hr::{HrTermsRecord, TermsEvent};
use crate::hr::registers::{DocId, info_write};
use crate::payroll::explain_average as rule;
use crate::payroll::interim;
use crate::payroll::{AccrualRow, T_ACCRUALS};
use crate::payroll::{Kinds, kind_codes};

engine::document_kind!(
    /// «Звільнення».
    pub Dismissal = doc_types::DISMISSAL
);

impl DocumentType for Dismissal {
    /// Judges a posted document whose average the accruals of its base period no longer give
    /// (`average_check`): once per saved version, kept as the verdict of the document.
    fn judges(&self) -> bool {
        true
    }

    fn judge(&self, ctx: &dyn PostingReads, doc: &Document) -> Result<engine::DocJudgement> {
        crate::hr::documents::average_check::judge(ctx, doc)
    }

    fn meta(&self) -> DocumentTypeMeta {
        interim::with_tables(
            DocumentTypeMeta::of(doc_types::DISMISSAL, "Звільнення", "Звільнення")
.total_labels(&[engine::meta::total_labels::TOTAL, ("accrued", "Нараховано"), ("pdfo", "ПДФО"), ("militaryLevy", "Військовий збір"), ("toPay", "До виплати")]).moves(&["payroll.accruals", "payroll.taxes", "payroll.deductions", "payroll.settlements", "hr.vacation_days"])
                .number_prefix("ЗВЛ-")
                .printable()
                // A dismissal as a disciplinary action (ст. 147 КЗпП).
                .based_on_optional(&[crate::hr::documents::disciplinary_action::DISCIPLINARY_ACTION])
                // A dismissal as a disciplinary action follows the order of that action (ст. 147,
                // 149 КЗпП) and cannot be dated before it.
                .base_date(
                    BaseDate::consumes("звільняють за вже застосованим стягненням (ст. 147, 149 КЗпП)")
                        .field(DismissalHeader::F.disciplinary_action.name())
                        .message("Наказ «{base}» пізніший за наказ про звільнення від {date}: {reason}. Оберіть стягнення не пізніше {date} або змініть дату наказу про звільнення"),
                )
                // The action fills the employee and its own field «Дисциплінарне стягнення», which
                // validation checks against the employee.
                .base_side_none("the disciplinary action only fills the employee and the field «Дисциплінарне стягнення», which the validation checks against the employee of the dismissal")
                // Groups are set on the header fields; the employee, the last working day and the
                // article are the dismissal itself.
                .fields(DismissalHeader::field_metas()),
        )
    }

    fn based_on_check(
        &self,
        _ctx: &dyn engine::InteractiveReads,
        src: &Document,
    ) -> Result<BasedOnCheck> {
        crate::hr::documents::dismissal::disciplinary::dismissal_based_on_check(src)
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        compute(ctx, doc)
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = DismissalHeader::read(&doc.header)?;
        let mut set = MovementSet::new();
        set.info(info_write(
            &dismissal_record(doc, h.employee),
            doc.org,
            h.dismissal_date + Days::new(1),
        ));
        interim::post(ctx, doc, &mut set)?;
        crate::hr::documents::dismissal::rights::post_dismissal(ctx, doc, &mut set)?;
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
        // Warns if the stored withholdings are behind the rows; posting rejects the document with
        // the same text.
        out.notices(interim::stale_warning(ctx, doc)?);
        out.notices(crate::hr::documents::dismissal::disciplinary::dismissal_warnings(doc)?);
        out.notices(severance_warnings(ctx, doc)?);
        // ст. 83 КЗпП, ст. 24 Закону «Про відпустки»: on dismissal the compensation is paid for
        // all unused days
        let f = DismissalHeader::F;
        let days = unused_days(doc)?;
        let proposed = proposed_days(ctx, doc)?;
        // A fractional balance: how the policy rounded it.
        if let (Some(exact), Some(whole)) = (proposed_exact(doc)?, proposed)
            && FractionalDays::from(DayCount::new(whole)) != exact
        {
            let up = days_rounding(ctx, doc)? == VacationDaysRounding::Up;
            out.notice(Notice::on(
                N::DismissalDaysRounded,
                FieldError::new(
                    f.unused_vacation_days.name(),
                    format!(
                        "Залишок {} → до компенсації {whole} (облікова політика, п. 10.10: {})",
                        exact.format_ua(),
                        if up {
                            "округлення вгору — значення «Угору»; арифметичне — «Арифметично»"
                        } else {
                            "арифметичне округлення; округлення вгору — значення «Угору»"
                        }
                    ),
                ),
            ));
        }
        if let Some(proposed) = proposed
            && days < proposed
        {
            out.notice(Notice::on(N::DismissalFewerCompensationDays, FieldError::new(
                f.unused_vacation_days.name(),
                format!(
                    "Компенсується {days} з {} відпустки за залишком: при звільненні компенсацію виплачують за всі невикористані дні (ст. 83 КЗпП, ст. 24 Закону «Про відпустки»). Перевірте залишок або кількість днів",
                    kernel::words::counted(
                        proposed.unsigned_abs(),
                        ["невикористаного дня", "невикористаних днів", "невикористаних днів"]
                    )
                ),
            )));
        }
        // ст. 116 КЗпП: all sums owed are paid on the day of dismissal. So what was accrued earlier
        // and is still unpaid is named, so that a payment «за місяць» does not leave it behind.
        if let (Some(date), Some(emp)) = (
            doc.header.read(f.dismissal_date)?,
            doc.header.read(f.employee)?,
        ) {
            let bound = if doc.seq > 0 {
                MomentBound::Before(doc.moment())
            } else {
                MomentBound::end_of_day(doc.date)
            };
            let owed = crate::payroll::payslip_owed(ctx, &doc.org, emp, bound)?;
            if owed.is_positive() {
                out.notice(Notice::on(N::DismissalOwedUnpaid, FieldError::new(
                    f.dismissal_date.name(),
                    format!(
                        "Працівникові не виплачено {} грн, нарахованих раніше (рахунки 661, 663). При звільненні всі належні суми виплачуються в день звільнення, {} (ст. 116 КЗпП): включіть їх у виплату разом з остаточним розрахунком",
                        crate::domain::text::fmt_amount(owed),
                        kernel::format_date_ua(date)
                    ),
                )));
            }
        }
        Ok(())
    }

    /// Warnings that read the books and other orders (warnings of the posting, not of the form):
    /// the average of a posted order gone stale, the earlier disciplinary action, the guarantees of
    /// ст. 184 КЗпП (the absences), the vacation rights and the gaps of the average earnings.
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
        // While the stamp of the fill holds, its warnings are used: the averages are not computed
        // again and are not stale.
        let stamped = crate::hr::documents::common::stamped(ctx, doc)?;
        // Catches a document posted with a preliminary average whose base month is accrued now.
        if stamped.is_none()
            && let Some(stale) = crate::hr::documents::average_check::warning(ctx, doc)?
        {
            out.notices(crate::payroll::PayrollNotice::kept(vec![stale])?);
        }
        out.notices(
            crate::hr::documents::dismissal::disciplinary::earlier_action_warnings(ctx, doc)?,
        );
        out.notices(crate::hr::documents::dismissal::validate::dismissal_warnings(ctx, doc)?);
        out.notices(crate::hr::documents::dismissal::rights::dismissal_rights_warnings(ctx, doc)?);
        let f = DismissalHeader::F;
        // The payroll of the month is posted: the storno of the days granted in advance waits for
        // that payroll calculated again.
        if let (Some(date), Some(advance)) = (
            doc.header.read(f.dismissal_date)?,
            doc.header
                .read(f.advance_vacation_days)?
                .filter(|d| d.is_positive()),
        ) && doc.header.read(f.no_advance_storno)? != Some(true)
            && !doc
                .header
                .read(f.basis_code)?
                .is_some_and(DismissalBasis::keeps_advance_vacation)
        {
            out.notices(crate::payroll::late_dismissal_notice(
                ctx,
                doc,
                date,
                &advance.format_ua(),
                f.advance_vacation_days.name(),
            )?);
        }
        let days = unused_days(doc)?;
        // The base periods of the compensation and the severance reach months before the start of
        // accounting that have no earnings (Порядок № 100, п. 2).
        if let Some(date) = doc.header.read(f.dismissal_date)? {
            if days > 0 {
                let gaps = match &stamped {
                    Some(w) => w.base.clone(),
                    None => average_gap_warning(ctx, doc, f.avg_daily.name(), |i| {
                        i.order_100(ctx, date)
                            .map(|r| r.gap_warnings(f.avg_daily.name()))
                    })?,
                };
                out.notices(crate::payroll::PayrollNotice::kept(gaps)?);
                if let Some(emp) = load_employee_opt(ctx, doc)? {
                    let tl =
                        Timeline::load_excluding(ctx, &doc.org, &emp, Some(AnyDocRef(doc.id)))?;
                    let r = if tl.is_employed_on(date) {
                        Some(crate::hr::queries::vacation_rights::rights(
                            ctx,
                            &doc.org,
                            &emp,
                            &tl,
                            date,
                            Some(AnyDocRef(doc.id)),
                        )?)
                    } else {
                        None
                    };
                    out.notices(
                        crate::hr::documents::vacation_compensation::calc::before_2024_gap_warning(
                            ctx,
                            doc,
                            r.as_ref(),
                            date,
                            days,
                            days_rounding(ctx, doc)?,
                            f.compensation.name(),
                        )?,
                    );
                }
            }
            if doc
                .header
                .read(f.severance_months)?
                .is_some_and(|m| m > Exact::ZERO)
            {
                let gaps = match &stamped {
                    Some(w) => w.sums.clone(),
                    None => average_gap_warning(ctx, doc, f.avg_monthly.name(), |i| {
                        i.order_100_other(ctx, date)
                            .map(|x| x.0.gap_warnings(f.avg_monthly.name()))
                    })?,
                };
                out.notices(crate::payroll::PayrollNotice::kept(gaps)?);
            }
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
    let f = DismissalHeader::F;
    let before = proposed_days(ctx, doc)?;
    crate::hr::documents::dismissal::rights::propose_dismissal_days(ctx, doc)?;
    // The compensated days follow the balance (ст. 83 КЗпП, ст. 24 Закону «Про відпустки»:
    // compensation for all unused days); the default 0 would leave the compensation empty until the
    // accountant retyped the balance. A value the accountant typed (other than the previous
    // proposal) stays.
    if let Some(now) = proposed_days(ctx, doc)? {
        let typed = doc.header.read(f.unused_vacation_days)?.map(DayCount::get);
        // No value yet, or the previous proposal untouched.
        let follows = match (typed, before) {
            (None, _) => true,
            (Some(t), Some(b)) => t == b,
            (Some(_), None) => false,
        };
        if follows {
            doc.header.write(f.unused_vacation_days, DayCount::new(now));
        }
    }
    // ст. 44 КЗпП: the minimum for the basis on the dismissal date is proposed as the number of
    // average monthly earnings unless the accountant has typed another one (a number the document
    // proposed earlier follows the basis and the date).
    let severance = propose_severance(ctx, doc)?;
    let basis_in_force = match (
        doc.header.read(f.basis_code)?,
        doc.header.read(f.dismissal_date)?,
    ) {
        (Some(basis), Some(date)) => norms::basis_not_in_force(ctx, basis, date)?.is_none(),
        _ => true,
    };
    // The calculated fields are calculated anew.
    doc.header.unset(f.severance_min_wages);
    doc.header.unset(f.min_wage);
    doc.header.unset(f.avg_daily);
    doc.header.unset(f.compensation);
    doc.header.unset(f.avg_monthly);
    doc.header.unset(f.severance);
    doc.header.unset(f.pdfo);
    doc.header.unset(f.military_levy);
    doc.header.unset(f.to_pay);
    doc.header.unset(f.calculation);
    interim::clear(doc);
    // A fill that computes no average leaves no calculation stamp.
    crate::domain::average_stamp::clear(doc);
    let (Some(emp), Some(date)) = (
        load_employee_opt(ctx, doc)?,
        doc.header.read(f.dismissal_date)?,
    ) else {
        return Ok(());
    };
    let days = unused_days(doc)?;
    let months = doc.header.read_or_default(f.severance_months)?;
    // A severance in average monthly earnings is requested (ст. 44 КЗпП).
    let by_months = months > Exact::ZERO;
    let kinds = Kinds::load(ctx)?;
    let ex = ctx.explain();
    let mut rows = Vec::new();
    // Collects what the calculation stamp keeps: the gaps of the averages and their bases.
    let (mut daily_gaps, mut monthly_gaps, mut prints) = (None, None, Vec::new());
    let mut notes = Vec::new();
    // The traces to put once the rows are written: (subject, trace).
    let mut traces: Vec<(Subject, Option<Trace>)> = Vec::new();
    // The minimum of the basis: the number ст. 44 КЗпП writes («тримісячного», «шестимісячний»),
    // read from the norm `hr.severance_minimums`.
    if ex.is_on()
        && let Some(m) = doc.header.read(f.severance_months_min)?
    {
        let mut c = Calc::on();
        let v = c.coef(f.severance_months_min.name(), m.into(), || Source::Constant);
        traces.push((
            Subject::field(f.severance_months_min.name()),
            c.finish(rule::SEVERANCE, &v),
        ));
    }
    if days > 0 {
        let kind = kinds.by_code(kind_codes::VACATION_COMPENSATION)?;
        // The compensation (rule `payroll.vacation_compensation`), a calculation shared with
        // «Компенсація відпустки»: since 12.09.2023 the days earned by 31.12.2023 are computed from
        // the payments of 2023, in a separate row (абз. 2 п. 2 Порядку № 100).
        let tl = Timeline::load_excluding(ctx, &doc.org, &emp, Some(AnyDocRef(doc.id)))?;
        let r = if tl.is_employed_on(date) {
            Some(crate::hr::queries::vacation_rights::rights(
                ctx,
                &doc.org,
                &emp,
                &tl,
                date,
                Some(AnyDocRef(doc.id)),
            )?)
        } else {
            None
        };
        let c = crate::hr::documents::vacation_compensation::calc::compensate(
            ctx,
            doc,
            &emp,
            r.as_ref(),
            date,
            days,
            days_rounding(ctx, doc)?,
            (
                f.unused_vacation_days.name(),
                f.compensation.name(),
                f.avg_daily.name(),
            ),
            rows.len(),
            kind.id,
        )?;
        // Перелік № 146, п. 12 пп. 2: the compensation is outside the alimony base, except for a
        // vacation not used over several (working) years.
        let years = compensated_work_years(ctx, doc, &emp, date, days)?;
        for mut row in c.rows {
            if years > 1 {
                row.alimony_base = Some(true);
                row.note = row.note.replacen(
                    " невикористаної відпустки",
                    &format!(
                        " невикористаної відпустки за {years} робочі роки (входить у базу аліментів)"
                    ),
                    1,
                );
            }
            rows.push(row);
        }
        if ex.is_on() {
            traces.extend(c.traces);
        }
        doc.header.write(f.avg_daily, c.avg_daily);
        doc.header.write(f.compensation, c.amount);
        notes.extend(c.notes);
        daily_gaps = c.gaps;
        prints.extend(c.prints);
    }
    if let Some(norms::SeveranceRow {
        kind: norms::SeveranceKind::MinWages,
        value,
        basis,
    }) = severance
    {
        // ст. 44 КЗпП: for п. 3 ст. 36 it is «у розмірі двох мінімальних заробітних плат», the ones
        // in force on the day of dismissal (ч. 1 ст. 116 КЗпП: the day of the payment).
        let kind = kinds.by_code(kind_codes::SEVERANCE)?;
        let key = engine::norms::keys::MIN_WAGE;
        let min_wage = key.on(ctx, date)?;
        let source = match key.version(ctx, date)? {
            Some((_, v)) => Source::norm(key.code(), v.valid_from, v.legal_ref),
            None => Source::Input,
        };
        let mut c = Calc::on();
        let w = c.amount("minWage", min_wage, || source.clone());
        // The number from the row of the norm `hr.severance_minimums`, kept in its field.
        let k = c.coef(f.severance_min_wages.name(), value.into(), || {
            Source::field(f.severance_min_wages.name())
        });
        let v = c.mul(&w, &k);
        let v = c.money(&v);
        let amount = v.amount();
        let trace = c.finish(rule::SEVERANCE, &v);
        let i = rows.len();
        if ex.is_on() {
            traces.push((Subject::field(f.severance.name()), trace.clone()));
            traces.push((Subject::cell(T_ACCRUALS, i, "amount"), trace));
            // The minimum wage of the dismissal date and the number ст. 44 writes («двох»).
            let mut c = Calc::on();
            let w = c.amount("minWage", min_wage, || source);
            traces.push((
                Subject::field(f.min_wage.name()),
                c.finish(rule::SEVERANCE, &w),
            ));
            let mut c = Calc::on();
            let k = c.coef(f.severance_min_wages.name(), value.into(), || {
                Source::Constant
            });
            traces.push((
                Subject::field(f.severance_min_wages.name()),
                c.finish(rule::SEVERANCE, &k),
            ));
        }
        let mut row = AccrualRow::new(emp.reference(), kind.reference(), Period::of(date), amount);
        row.to = Some(date);
        row.base = Some(min_wage);
        row.note = format!(
            "Вихідна допомога ({}): {} × мінімальна заробітна плата {}",
            basis.article(),
            value,
            fmt_amount(min_wage)
        );
        rows.push(row);
        doc.header.write(f.severance_min_wages, i64::from(value));
        doc.header.write(f.min_wage, min_wage);
        doc.header.write(f.severance, amount);
        notes.push(format!(
            "вихідна допомога {} × {} = {} (мінімальна заробітна плата на {}, ст. 44 КЗпП)",
            fmt_amount(min_wage),
            value,
            fmt_amount(amount),
            fmt_date(date)
        ));
    } else if by_months && basis_in_force {
        // ст. 44 КЗпП: severance in average monthly earnings (Порядок № 100, п. 2, 8)
        let kind = kinds.by_code(kind_codes::SEVERANCE)?;
        // The gaps are the warnings of the document (`average_gap_warning`), which the calculation
        // stamp keeps with the fingerprint of the base.
        let (avg, monthly, gaps, print) = preview_inputs(ctx, doc, &emp, |i| {
            let (r, monthly) = i.order_100_other(ctx, date)?;
            let print = i.base_print(r.average())?;
            let gaps = r.gap_warnings(f.avg_monthly.name());
            Ok((r.preliminary(), monthly, gaps, print))
        })?;
        monthly_gaps = Some(gaps);
        prints.extend(print);
        // The severance with its trace (rule `payroll.severance`): `round2(monthly × months)`, the
        // average monthly earnings nested.
        let mut c = Calc::on();
        let mut n = c.nested();
        let m = avg.monthly_t(&mut n);
        let m = c.child("monthly", n.finish(avg.rule(), &m), &m);
        let k = c.coef(f.severance_months.name(), months.decimal(), || {
            Source::field(f.severance_months.name())
        });
        let v = c.mul(&m, &k);
        let v = c.money(&v);
        let amount = v.amount();
        let trace = c.finish(rule::SEVERANCE, &v);
        let (shown_monthly, shown_months, shown) = trace
            .as_ref()
            .map(crate::payroll::explain_average::severance_line)
            // saturate: an optional value that was not entered means none (0 / empty), as the form
            // shows it
            .unwrap_or((monthly.decimal(), months.decimal(), amount));
        let i = rows.len();
        if ex.is_on() {
            traces.push((Subject::field(f.avg_monthly.name()), avg.monthly_trace()));
            traces.push((Subject::field(f.severance.name()), trace.clone()));
            traces.push((Subject::cell(T_ACCRUALS, i, "amount"), trace));
        }
        let mut row = AccrualRow::new(emp.reference(), kind.reference(), Period::of(date), amount);
        row.to = Some(date);
        row.base = Some(monthly);
        row.note = format!(
            "Вихідна допомога: {} середнього місячного заробітку {}; {}",
            months.decimal().normalize(),
            fmt_amount(monthly),
            avg.explain()
        );
        rows.push(row);
        doc.header.write(f.avg_monthly, monthly);
        doc.header.write(f.severance, amount);
        // Shows the unrounded average monthly earnings, so that the product gives the sum.
        notes.push(format!(
            "вихідна допомога {} × {} = {}",
            crate::domain::text::fmt_exact(shown_monthly),
            shown_months.normalize(),
            fmt_amount(shown)
        ));
    }
    if rows.is_empty() {
        return Ok(());
    }
    interim::retax(ctx, doc, &rows)?;
    put_withholdings(doc);
    doc.header.write(f.calculation, notes.join("; "));
    for (subject, trace) in traces {
        ex.put(subject, trace);
    }
    // This is the last write, so the stamp covers the filled document. It is written only if the
    // fill computed every average that the open document warns by: the 12 months for the
    // compensation (unused days) and the 2 months for the severance in average monthly earnings.
    let base = match (days > 0, daily_gaps) {
        (true, None) => return Ok(()),
        (_, gaps) => gaps.into_iter().flatten().collect(),
    };
    let sums = match (by_months, monthly_gaps) {
        (true, None) => return Ok(()),
        (_, gaps) => gaps.into_iter().flatten().collect(),
    };
    crate::domain::average_stamp::put(
        doc,
        prints,
        crate::domain::average_stamp::CalcWarnings {
            base,
            sums,
            ..Default::default()
        },
    )
}

/// The severance for the basis on the dismissal date (the norm `hr.severance_minimums`): `None`
/// without a basis, a date or a severance. Its minimum in average monthly earnings goes to
/// `severanceMonthsMin` and is proposed in `severanceMonths` while that field holds the previous
/// proposal or nothing (a number the accountant typed stays: ст. 44 sets only the minimum).
fn propose_severance(
    ctx: &dyn engine::BoundedReads,
    doc: &mut Document,
) -> Result<Option<norms::SeveranceRow>> {
    let f = DismissalHeader::F;
    let before = doc.header.read(f.severance_months_min)?;
    let row = match (
        doc.header.read(f.basis_code)?,
        doc.header.read(f.dismissal_date)?,
    ) {
        // A basis that did not exist in law on the date gets no severance; the invariant reports
        // its error (the averages of a date before the norms are not computed).
        (Some(basis), Some(date)) if norms::basis_not_in_force(ctx, basis, date)?.is_none() => {
            norms::severance_of(ctx, basis, date)?
        }
        _ => None,
    };
    let minimum = match row {
        Some(norms::SeveranceRow {
            kind: norms::SeveranceKind::AvgMonthsMin,
            value,
            ..
        }) => Some(value),
        Some(norms::SeveranceRow {
            kind: norms::SeveranceKind::MinWages,
            ..
        })
        | None => None,
    };
    let typed = doc.header.read(f.severance_months)?;
    let follows = match (typed, before) {
        (None, _) => true,
        (Some(t), Some(b)) => t == Exact::new(Decimal::from(b)),
        (Some(_), None) => false,
    };
    if follows {
        match minimum {
            Some(m) => doc
                .header
                .write(f.severance_months, Exact::new(Decimal::from(m))),
            None => doc.header.unset(f.severance_months),
        }
    }
    match minimum {
        Some(m) => doc.header.write(f.severance_months_min, i64::from(m)),
        None => doc.header.unset(f.severance_months_min),
    }
    Ok(row)
}

/// Warnings about the severance in minimum wages (п. 3 ст. 36 КЗпП). Under ч. 3 ст. 119, a
/// called-up employee keeps the job during the special period, so this basis is only for those the
/// guarantee does not cover (the norm `hr.military_service_keeps_job`). Also the sum the document
/// computed, so that the accountant sees it is not a number of average earnings.
fn severance_warnings(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<Notice>> {
    let f = DismissalHeader::F;
    let mut out = Vec::new();
    let (Some(basis), Some(date)) = (
        doc.header.read(f.basis_code)?,
        doc.header.read(f.dismissal_date)?,
    ) else {
        return Ok(out);
    };
    if basis == DismissalBasis::Art36P3 && norms::MILITARY_SERVICE_KEEPS_JOB.in_force(ctx, date)? {
        out.push(Notice::on(N::DismissalConscriptGuarantee, FieldError::new(
            f.basis_code.name(),
            format!(
                "Під час особливого періоду за працівником, призваним на військову службу, зберігаються місце роботи і посада (ч. 3 ст. 119 КЗпП) — звільнення за «{}» можливе, лише якщо ця гарантія на нього не поширюється",
                basis.article()
            ),
        )));
    }
    if let Some(norms::SeveranceRow {
        kind: norms::SeveranceKind::MinWages,
        value,
        ..
    }) = norms::severance_of(ctx, basis, date)?
        && let Some(sum) = doc.header.read(f.severance)?
    {
        out.push(Notice::on(
            N::DismissalSeverancePay,
            FieldError::new(
                f.severance.name(),
                format!(
                    "Вихідна допомога — {}: {} (ст. 44 КЗпП)",
                    min_wages_words(value),
                    engine::format::amount(sum)
                ),
            ),
        ));
    }
    Ok(out)
}

/// «дві мінімальні заробітні плати» for `n`.
fn min_wages_words(n: u32) -> String {
    format!(
        "{} {}",
        ::print::words::number_in_words(u64::from(n), ::print::words::Gender::Feminine),
        ::print::words::plural(
            u64::from(n),
            [
                "мінімальна заробітна плата",
                "мінімальні заробітні плати",
                "мінімальних заробітних плат"
            ]
        )
    )
}

/// The exact unused days of the balance (`unusedVacationDaysProposed`), when there are any.
fn proposed_exact(doc: &Document) -> Result<Option<FractionalDays>> {
    Ok(doc
        .header
        .read(DismissalHeader::F.unused_vacation_days_proposed)?
        .map(FractionalDays::positive_part))
}

/// The unused days that the balance suggests: whole days, rounded by the policy
/// `hr.vacationDaysRounding` on the dismissal date (`ARITHMETIC`, the default, rounds half up; `UP`
/// rounds up). The accepted method: no automatic rounding up by default.
fn proposed_days(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<i64>> {
    let Some(exact) = proposed_exact(doc)? else {
        return Ok(None);
    };
    let rounding = days_rounding(ctx, doc)?;
    Ok(round_days(exact, rounding)
        .whole_days()
        .map(kernel::Days::get))
}

/// The policy `hr.vacationDaysRounding` on the dismissal date (the date of the order without it).
pub(crate) fn days_rounding(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<VacationDaysRounding> {
    // While the last working day is blank, the policy of the order date applies (a damaged date is
    // an error of the field).
    let on = match doc.header.read(DismissalHeader::F.dismissal_date)? {
        Some(d) => d,
        None => doc.date,
    };
    Ok(HrPolicy::for_org(ctx, &doc.org, on)?.vacation_days_rounding)
}

/// The compensated unused days on the form (blank means none; a damaged value is an error of the
/// field).
fn unused_days(doc: &Document) -> Result<i64> {
    Ok(doc
        .header
        .read(DismissalHeader::F.unused_vacation_days)?
        // saturate: blank days are none (0), as the form shows them
        .map_or(0, DayCount::get))
}

/// The record of `payroll.hr` that closes the employment the day after the last working day: the
/// event and the number of the order only (the stored value `{"event", "number"}`).
fn dismissal_record(doc: &Document, employee: Ref<EmployeeKind>) -> HrTermsRecord {
    HrTermsRecord {
        employee,
        order: DocId(doc.id),
        event: Some(TermsEvent::Dismissal),
        kind: None,
        division: None,
        position: None,
        salary: None,
        work_rate: None,
        work_schedule: None,
        contract_kind: None,
        contract_end: None,
        probation_end: None,
        replaces_employee: None,
        end_date: None,
        indexation_raise: false,
        return_of_temp: false,
        number: Some(doc.number.clone()),
    }
}

/// The number of working years whose unused days a dismissal compensates. The days are taken from
/// the balances of the working years in order (FIFO, as the posting of the dismissal does,
/// [`crate::hr::documents::dismissal::rights::post_dismissal`]); 1 if the balances are unknown.
fn compensated_work_years(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    emp: &Employee,
    date: NaiveDate,
    days: i64,
) -> Result<usize> {
    let tl = Timeline::load_excluding(ctx, &doc.org, emp, Some(AnyDocRef(doc.id)))?;
    if !tl.is_employed_on(date) {
        return Ok(1);
    }
    let r = crate::hr::queries::vacation_rights::rights(
        ctx,
        &doc.org,
        emp,
        &tl,
        date,
        Some(AnyDocRef(doc.id)),
    )?;
    let mut left = crate::hr::queries::vacation_rights::whole(days);
    let mut years = 0;
    let positive = |y: &crate::hr::queries::vacation_rights::YearBalance| -> FractionalDays {
        y.kinds.iter().map(|k| k.balance.positive_part()).sum()
    };
    for y in r.working_years() {
        if !left.is_positive() {
            break;
        }
        // The days of ст. 19 of the calendar years that start in the working year count with it, as
        // they did while the leave was granted for a working year.
        let balance: FractionalDays = positive(y)
            + r.children_years()
                .filter(|c| y.from <= c.from && c.from <= y.to)
                .map(positive)
                .sum::<FractionalDays>();
        if balance.is_positive() {
            years += 1;
            left -= balance.min_of(left);
        }
    }
    Ok(years.max(1))
}

/// The invariants of the dismissal order (`engine::typed::DocInvariants`): the days and the
/// severance, the month of the compensation, the employment on the last working day, the guarantees
/// ([`validate`]), the disciplinary action ([`disciplinary`]) and the absences after the dismissal.
/// The order is read as a draft; a malformed value is an error of its field and stops the
/// document's own checks.
impl DocInvariants for Dismissal {
    type Reading = DocDraft<Dismissal>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let (f, h) = (DismissalHeader::F, &doc.header);
        // saturate: an optional value that was not entered means none (0 / empty), as the form
        // shows it
        let days = h.unused_vacation_days.unwrap_or_default();
        if days.get() < 0 {
            errors.push(
                f.unused_vacation_days
                    .error("Кількість днів відпустки не може бути від'ємною"),
            );
        }
        // saturate: an optional value that was not entered means none (0 / empty), as the form
        // shows it
        let months = h.severance_months.unwrap_or_default();
        if months < Exact::ZERO {
            errors.push(
                f.severance_months
                    .error("Кількість середніх місячних заробітків не може бути від'ємною"),
            );
        }
        // The basis exists on the dismissal date (the norm `hr.dismissal_bases`) and its severance
        // (ст. 44 КЗпП, the norm `hr.severance_minimums`).
        if let (Some(basis), Some(date)) = (h.basis_code, h.dismissal_date) {
            if let Some(later) = norms::basis_not_in_force(ctx, basis, date)? {
                errors.push(f.basis_code.error(match later {
                    Some(v) => format!(
                        "Підстава «{}» діє з {}{}",
                        basis.article(),
                        fmt_date(v.valid_from),
                        if v.act.is_empty() {
                            String::new()
                        } else {
                            format!(" ({})", v.act)
                        }
                    ),
                    None => format!(
                        "Підстави «{}» на {} у законі немає",
                        basis.article(),
                        fmt_date(date)
                    ),
                }));
            }
            match norms::severance_of(ctx, basis, date)? {
                Some(norms::SeveranceRow {
                    kind: norms::SeveranceKind::AvgMonthsMin,
                    value,
                    ..
                }) if months < Exact::new(Decimal::from(value)) => {
                    errors.push(f.severance_months.error(format!(
                        "За цією підставою вихідна допомога — не менше {} (ст. 44 КЗпП)",
                        norms::at_least_words(value)
                    )));
                }
                Some(norms::SeveranceRow {
                    kind: norms::SeveranceKind::MinWages,
                    value,
                    ..
                }) if !months.is_zero() => {
                    errors.push(f.severance_months.error(format!(
                        "За цією підставою вихідна допомога — {} (ст. 44 КЗпП), документ рахує її сам: кількість середніх місячних заробітків не заповнюється",
                        min_wages_words(value)
                    )));
                }
                Some(_) | None => {}
            }
        }
        if let Some(date) = h.dismissal_date
            && (days.is_positive() || months > Exact::ZERO || h.severance_min_wages.is_some())
            && Period::of(date) != Period::of(doc.doc.date)
        {
            errors.push(FieldError::new(
                "date",
                format!(
                    "Компенсація відпустки нараховується в місяці звільнення: дата документа має належати місяцю {}",
                    Period::of(date).label_ua()
                ),
            ));
        }
        if let (Some(emp), Some(date)) = (
            header_employee(ctx, &doc.doc.org, h.employee, errors)?,
            h.dismissal_date,
        ) {
            let tl =
                Timeline::load_excluding(ctx, &doc.doc.org, &emp, Some(AnyDocRef(doc.doc.id)))?;
            if !tl.is_employed_on(date) {
                errors.push(f.dismissal_date.error(format!(
                    "Працівник «{}» не працює в організації {}",
                    emp.name,
                    fmt_date(date)
                )));
            }
            validate::validate_dismissal(ctx, doc, &emp, date, errors)?;
            disciplinary::validate_dismissal(ctx, doc, &emp, date, errors)?;
            let absences = Absences::load(ctx, &doc.doc.org, None)?;
            // An open mobilization ends with the employment (ст. 119 ч. 3 КЗпП: «до дня фактичного
            // звільнення»).
            for a in absences.of(&emp.id).filter(|a| a.to > date && !a.open_end) {
                errors.push(f.dismissal_date.error(format!(
                    "Після дати звільнення триває {} {} ({}): скоротіть її або змініть дату звільнення",
                    a.kind.label(),
                    a.number,
                    a.period_text()
                )));
            }
        }
        Ok(())
    }
}

/// Registers the document type and its print forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    // The norms of the dismissal bases and of the severance. Their built-in versions are in
    // `norms/hr.yaml`, which the HR model registers (`hr::model::register`).
    m.norms(norms::DEFS);
    m.document(Dismissal)
        .print(print::dismissal_order::DismissalOrder)
        .print(print::dismissal_amounts_notice::DismissalAmountsNotice)
        .typed::<Dismissal>()
        .invariants()
        .based_on::<DisciplinaryAction>();
}
