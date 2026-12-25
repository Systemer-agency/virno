//! Document `hr.vacation` «Відпустка» (наказ за типовою формою № П-3). A paid vacation accrues the
//! vacation pay itself (the Порядок № 100 average, split by the months of the vacation) with PDFO
//! and the military levy, so that it is paid before the vacation starts (see
//! [`crate::payroll::interim`]). The monthly payroll adds these amounts to the month's income and
//! charges ESV on them.

mod contractor;
pub mod model;
pub mod rights;
pub mod print {
    pub mod vacation_order;
}

use chrono::NaiveDate;
use engine::document::Phase;
use engine::explain::Subject;
use engine::prelude::*;
use engine::typed::{AnyDocRef, DocDraft, DocInvariants, TypedRow};
use kernel::Percent;
use kernel::trace::{Calc, Reason, Source, Unit, Val};
use rust_decimal_macros::dec;

pub use model::{AdditionalGround, VacationHeader, VacationKind, VacationTables};
pub use rights::VacationPartRow;

use crate::domain::count::Tally;
use crate::domain::text::fmt_date;
use crate::hr::documents::common::{
    average_gap_warning_through, check_absence, event_bound, load_employee_opt,
    preview_inputs_through, put_withholdings, stamped_through,
};
use crate::hr::model::calendar::{Calendar, calendar_days, split_by_month};
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::queries::employment::{Timeline, doc_types};
use crate::hr::rules::notices::HrDocNotice as N;
use crate::payroll::PayrollNotice;
use crate::payroll::explain_average as rule;
use crate::payroll::interim;
use crate::payroll::{AccrualRow, T_ACCRUALS};
use crate::payroll::{Average, Kinds, kind_codes};
use crate::payroll::{average_pay_t, split_by_days_t, zero_t};
use engine::notice::Notice;

/// The vacation pay of month `i` of a vacation spread over the months of `parts` (their days), with
/// its trace (rule `payroll.vacation_pay`). Порядок № 100, п. 7: the unrounded daily average × the
/// days of the vacation is the vacation pay, rounded once; every month but the last is
/// `round2(average × days of the month)` and the last one the rest, so that the months add up to
/// the pay of all the days.
fn vacation_part_t(c: &mut Calc, avg: &Average, parts: &[u32], i: usize) -> Val {
    let hundred = c.operand("percent", dec!(100), Unit::Percent, Source::Constant);
    if parts.len() == 1 {
        let n = c.days("days", i64::from(parts[0]), || {
            Source::field(format!("{T_ACCRUALS}/0/days"))
        });
        return avg.pay_t(c, &n, &hundred);
    }
    let a = avg.child_t(c);
    let all: u32 = parts.iter().sum();
    let n = c.days("days", i64::from(all), || {
        Source::field(VacationHeader::F.days.name())
    });
    let total = average_pay_t(c, &a, &n, &hundred);
    let days: Vec<Val> = parts
        .iter()
        .enumerate()
        .map(|(k, d)| {
            c.days("days", i64::from(*d), move || {
                Source::field(format!("{T_ACCRUALS}/{k}/days"))
            })
        })
        .collect();
    let list = split_by_days_t(c, &total, &a, &days);
    if i + 1 == parts.len() {
        let t = total.amount();
        c.note(|| Reason::new(crate::payroll::AVG_LAST_PART_REST).param("total", t));
    }
    // saturate: an optional value that was not entered means none (0 / empty), as the form shows it
    list.into_iter().nth(i).unwrap_or(total)
}

/// The Порядок № 100 average for the vacation of `doc` starting on `start` (п. 2 абз. 1: the 12
/// calendar months before the month of the vacation, regardless of the date of the document), with
/// the accrual history read through the eve of the vacation ([`event_bound`]). A vacation posted on
/// 25.05 for June before the May payroll has a preliminary average without May (for its warning see
/// [`crate::payroll::Average::unaccrued_warning`]); posted again after that payroll, it has the
/// final one with May (п. 3 абз. 2, п. 7 абз. 1). The document, its warnings, the vacation granted
/// in advance and the print read the same average.
pub(crate) fn vacation_average(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    emp: &Employee,
    start: NaiveDate,
) -> Result<Average> {
    // The gaps are the warnings of the document (`average_gap_warning_through`).
    preview_inputs_through(ctx, doc, emp, event_bound(doc, start), |i| {
        i.order_100(ctx, start).map(|r| r.preliminary())
    })
}

/// Like [`vacation_average`], with what the stamp of the fill's calculation keeps
/// ([`crate::domain::average_stamp`]): the warnings about gaps in its base on `avgDaily` (those of
/// the open document) and the fingerprint of the base.
fn vacation_average_stamped(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    emp: &Employee,
    start: NaiveDate,
) -> Result<(Average, Vec<FieldError>, Vec<serde_json::Value>)> {
    preview_inputs_through(ctx, doc, emp, event_bound(doc, start), |i| {
        let r = i.order_100(ctx, start)?;
        let prints = i.base_print(r.average())?.into_iter().collect();
        Ok((
            r.gap_warnings(VacationHeader::F.avg_daily.name()),
            prints,
            r,
        ))
    })
    .map(|(gaps, prints, r)| (r.preliminary(), gaps, prints))
}

engine::document_kind!(
    /// «Відпустка».
    pub Vacation = doc_types::VACATION
);

/// Kinds of vacations (Закон «Про відпустки»): the offered values of
/// [`VacationKind`].
pub const VACATION_KINDS: &[(&str, &str)] = VacationKind::OPTIONS;

/// Whether a document's vacation is paid at the Order 100 average. A blank kind counts as paid, as
/// in `vacation_absence_kind`; a damaged one is an error on the field.
fn doc_is_paid(doc: &Document) -> Result<bool> {
    Ok(doc_kind(doc)?.is_none_or(VacationKind::is_paid))
}

/// A document's vacation kind; `None` if blank.
fn doc_kind(doc: &Document) -> Result<Option<VacationKind>> {
    doc.header.read(VacationHeader::F.vacation_kind)
}

/// Vacations paid by the Order 100 average.
pub fn vacation_is_paid(kind: &str) -> bool {
    crate::hr::queries::employment::vacation_absence_kind(kind)
        == crate::hr::queries::employment::AbsenceKind::PaidVacation
}

impl DocumentType for Vacation {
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
            DocumentTypeMeta::of(doc_types::VACATION, "Відпустка", "Відпустки")
                .total_labels(&[
                    engine::meta::total_labels::TOTAL,
                    ("accrued", "Нараховано"),
                    ("pdfo", "ПДФО"),
                    ("militaryLevy", "Військовий збір"),
                    ("toPay", "До виплати"),
                ])
                .keywords(&["відпускні", "середньоденна зарплата"])
                .moves(&[
                    "payroll.accruals",
                    "payroll.taxes",
                    "payroll.deductions",
                    "payroll.settlements",
                    "hr.vacation_days",
                ])
                .number_prefix("ВД-")
                .printable()
                .header_of::<VacationHeader>()
                .tables_of::<VacationTables>(),
        )
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        compute(ctx, doc)
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let mut set = MovementSet::new();
        if doc_is_paid(doc)? {
            interim::post(ctx, doc, &mut set)?;
        }
        crate::hr::documents::vacation::rights::post_vacation(ctx, doc, &mut set)?;
        Ok(set)
    }

    /// [`Phase::Edit`]: warns that the withholdings stored behind the rows of a paid vacation no longer match them, with the same text posting rejects with ([`interim::stale_warning`]), by a bounded read.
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
        if let Some(e) = contractor::no_right(ctx, doc)? {
            out.notice(Notice::on(N::VacationOfContractor, e));
        }
        if doc_is_paid(doc)? {
            out.notices(interim::stale_warning(ctx, doc)?);
        }
        Ok(())
    }

    /// Warns about the annual main vacation of the first working year taken before six months of
    /// continuous work (ч. 1, 5 ст. 10 Закону «Про відпустки») and about a vacation beyond the days
    /// earned in proportion to the time worked (granted in advance: on a dismissal before the end
    /// of the working year the pay for those days may be deducted, ст. 127 КЗпП). The rights and
    /// the days used read the earlier documents, and the average reads the accruals, so these are
    /// warnings of the posting, not of the form.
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
        out.notices(crate::hr::documents::vacation::rights::vacation_warnings(
            ctx, doc,
        )?);
        // The base period reaches months before the start of accounting with no earnings (Порядок
        // № 100, п. 2) or months not accrued yet, so the average is preliminary (п. 7 абз. 1).
        let f = VacationHeader::F;
        if doc_is_paid(doc)?
            && let Some(start) = doc.header.read(f.start_date)?
        {
            // The stamp of the fill still holds, so its warnings stand and the average is neither
            // computed nor stale.
            match stamped_through(ctx, doc, event_bound(doc, start))?
                .and_then(|w| PayrollNotice::of_messages(&w.base))
            {
                Some(notices) => {
                    out.notices(notices);
                }
                None => {
                    out.notices(crate::payroll::PayrollNotice::kept(
                        average_gap_warning_through(
                            ctx,
                            doc,
                            f.avg_daily.name(),
                            event_bound(doc, start),
                            |i| {
                                i.order_100(ctx, start)
                                    .map(|r| r.gap_warnings(f.avg_daily.name()))
                            },
                        )?,
                    )?);
                    // Covers a document posted with a preliminary average whose month has since
                    // been accrued.
                    if let Some(stale) = crate::hr::documents::average_check::warning(ctx, doc)? {
                        out.notice(Notice::on(
                            PayrollNotice::AverageStale,
                            FieldError::new(stale.field, stale.message),
                        ));
                    }
                }
            }
        }
        let Some(u) = AnnualUsage::of(ctx, doc, false)? else {
            return Ok(());
        };
        if u.used > u.allowed() {
            return Ok(());
        }
        if u.years == 1 && u.start < u.six_months() {
            out.notice(Notice::on(N::VacationFirstYearBeforeSixMonths, FieldError::new(
                f.start_date.name(),
                format!(
                    "Відпустка за перший робочий рік починається до спливу шести місяців безперервної роботи ({}): ч. 1 ст. 10 Закону «Про відпустки» допускає це лише для працівників, названих у ч. 5 ст. 10 (жінки перед відпусткою у зв'язку з вагітністю та пологами або після неї, особи до 18 років, особи з інвалідністю, сумісники разом з відпусткою за основним місцем роботи тощо), або за згодою сторін",
                    fmt_date(u.six_months())
                ),
            )));
        }
        let env = crate::payroll::CalcEnv::load(ctx, doc.org)?;
        let tl = Timeline::load(ctx, &doc.org, &u.employee)?;
        let earned = crate::payroll::vacation_balance(&env, &u.employee, &tl, u.start)?.entitled;
        if u.used > earned {
            out.notice(Notice::on(N::VacationInAdvance, FieldError::new(
                f.end_date.name(),
                format!(
                    "Відпустку надано авансом: на {} пропорційно відпрацьованому часу належить {} к. дн., а з цим документом надано {}. У разі звільнення до кінця робочого року за дні, надані авансом, можливе утримання (ст. 127 КЗпП)",
                    fmt_date(u.start),
                    earned,
                    u.used
                ),
            )));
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
    let f = VacationHeader::F;
    crate::hr::documents::vacation::rights::fill_vacation_parts(ctx, doc)?;
    doc.header.unset(f.days);
    doc.header.unset(f.avg_daily);
    doc.header.unset(f.amount);
    doc.header.unset(f.pdfo);
    doc.header.unset(f.military_levy);
    doc.header.unset(f.to_pay);
    doc.header.unset(f.calculation);
    interim::clear(doc);
    // A fill that computes no average leaves no calculation stamp.
    crate::domain::average_stamp::clear(doc);
    // The ground of the annual additional vacation is by default the longest right.
    crate::hr::documents::vacation::rights::fill_additional_ground(ctx, doc)?;
    let (Some(start), Some(end)) = (doc.header.read(f.start_date)?, doc.header.read(f.end_date)?)
    else {
        return Ok(());
    };
    if end < start {
        return Ok(());
    }
    let cal = Calendar::load(ctx)?;
    let unpaid = !doc_is_paid(doc)?;
    // An unpaid leave counts every calendar day; a paid vacation does not count the public holidays
    // (ст. 5 Закону «Про відпустки»).
    let days = if unpaid {
        calendar_days(start, end)
    } else {
        cal.days_without_holidays(start, end)
    };
    doc.header.write(f.days, kernel::Days::new(i64::from(days)));
    if unpaid {
        return Ok(());
    }
    let Some(emp) = load_employee_opt(ctx, doc)? else {
        return Ok(());
    };
    let kinds = Kinds::load(ctx)?;
    let kind = kinds.by_code(kind_codes::VACATION)?;
    let (avg, gaps, prints) = vacation_average_stamped(ctx, doc, &emp, start)?;
    let ex = ctx.explain();
    let mut rows = Vec::new();
    let mut traces = Vec::new();
    let months: Vec<_> = split_by_month(start, end)
        .into_iter()
        .map(|(action, f, t)| (action, f, t, cal.days_without_holidays(f, t)))
        .filter(|m| m.3 > 0)
        .collect();
    let parts: Vec<u32> = months.iter().map(|m| m.3).collect();
    for (i, &(action, f, t, days)) in months.iter().enumerate() {
        // The vacation pay of the month with its trace (rule `payroll.vacation_pay`):
        // `average × days × 100 / 100` (Порядок № 100, п. 7). The last of several months gets the
        // rest of the pay of all the days.
        let mut c = ex.calc();
        let v = vacation_part_t(&mut c, &avg, &parts, i);
        let mut row = AccrualRow::new(emp.reference(), kind.reference(), action, v.amount());
        row.from = Some(f);
        row.to = Some(t);
        row.days = i64::from(days);
        row.base = Some(avg.daily);
        row.percent = Some(Percent::new(dec!(100)));
        row.note = format!(
            "Відпустка {}–{}: {}",
            fmt_date(f),
            fmt_date(t),
            avg.explain()
        );
        rows.push(row);
        traces.push(c.finish(rule::VACATION_PAY, &v));
    }
    // The vacation pay of the document: the sum of its months.
    let mut c = ex.calc();
    let parts: Vec<_> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            c.amount("amount", r.amount, move || {
                Source::field(format!("{T_ACCRUALS}/{i}/amount"))
            })
        })
        .collect();
    let total = match parts.as_slice() {
        [] => zero_t(&mut c),
        [one] => one.clone(),
        many => {
            let s = c.sum(many);
            c.as_unit(s, Unit::Money)
        }
    };
    let amount = total.amount();
    interim::retax(ctx, doc, &rows)?;
    put_withholdings(doc);
    doc.header.write(f.avg_daily, avg.daily);
    doc.header.write(f.amount, amount);
    doc.header.write(f.calculation, avg.explain());
    for (i, trace) in traces.into_iter().enumerate() {
        ex.put(|| Subject::cell(T_ACCRUALS, i, "amount"), trace);
    }
    ex.put(
        || Subject::field(f.amount.name()),
        c.finish(rule::VACATION_PAY, &total),
    );
    if ex.is_on() {
        ex.put(|| Subject::field(f.avg_daily.name()), avg.shown_trace());
    }
    // The last write: the stamp is of the document filled.
    crate::domain::average_stamp::put(
        doc,
        prints,
        crate::domain::average_stamp::CalcWarnings {
            base: gaps,
            ..Default::default()
        },
    )
}

/// The days of a document's annual main vacation beyond the days of the working years begun by its
/// start (the whole vacation of the current working year may be granted in advance, ст. 6, 10
/// Закону «Про відпустки»). Used by the rejection of the document and by the rule
/// `payroll.vacation_days_balance` (`crate::payroll::rules::vacation_days`).
pub(crate) struct AnnualExcess {
    pub employee: Id,
    pub used: i64,
    pub allowed: i64,
    pub message: String,
}

/// The [`AnnualExcess`] of an annual vacation document; `None` if it is within the right.
///
/// `chronological`: counts only the vacations that start no later than this one. The rule judges a
/// posted vacation by the right on its start, while the rejection of a new document counts every
/// posted vacation.
pub(crate) fn annual_excess(
    ctx: &dyn engine::PostingReads,
    doc: &Document,
    chronological: bool,
) -> Result<Option<AnnualExcess>> {
    let Some(u) = AnnualUsage::of(ctx, doc, chronological)? else {
        return Ok(None);
    };
    if u.used <= u.allowed() {
        return Ok(None);
    }
    Ok(Some(AnnualExcess {
        employee: u.employee.id,
        used: u.used,
        allowed: u.allowed(),
        message: format!(
            "Щорічна основна відпустка — {} к. дн. за робочий рік (ст. 6 Закону «Про відпустки»): за {} з {} належить не більше {} к. дн., а з цим документом надано {}",
            u.per_year,
            u.years_text(),
            fmt_date(u.employment_start),
            u.allowed(),
            u.used
        ),
    }))
}

/// Days of the annual main vacation granted to an employee since the start of the continuous
/// employment, with the vacation of a document (ст. 6, 10 Закону «Про відпустки»).
struct AnnualUsage {
    employee: Employee,
    employment_start: NaiveDate,
    /// Start date of the document's vacation.
    start: NaiveDate,
    /// Working years begun by the start of the vacation (the first one is 1).
    years: i64,
    /// Days granted by the posted annual vacations and the document, without public holidays.
    used: i64,
    allowed_days: i64,
    per_year: i64,
    /// The months of continuous work before the vacation of the first working year (ч. 5 ст. 10
    /// Закону «Про відпустки», `hr.vacation_first_year_months`) on the employment start.
    first_year_months: u32,
}

impl AnnualUsage {
    fn of(ctx: &dyn PostingReads, doc: &Document, chronological: bool) -> Result<Option<Self>> {
        let f = VacationHeader::F;
        if doc_kind(doc)? != Some(VacationKind::Annual) {
            return Ok(None);
        }
        let (Some(start), Some(end), Some(employee)) = (
            doc.header.read(f.start_date)?,
            doc.header.read(f.end_date)?,
            load_employee_opt(ctx, doc)?,
        ) else {
            return Ok(None);
        };
        if end < start {
            return Ok(None);
        }
        let tl = Timeline::load(ctx, &doc.org, &employee)?;
        let Some(employment_start) = tl.employment_start(start) else {
            return Ok(None);
        };
        let cal = Calendar::load(ctx)?;
        let mut used = i64::from(cal.days_without_holidays(start, end));
        let docs = ctx.all_documents(&DocFilter {
            org: Some(doc.org),
            types: Some(vec![doc_types::VACATION.into()]),
            status: Some(DocStatus::Posted),
            include_deleted: Some(false),
            ..Default::default()
        })?;
        for d in docs.iter().filter(|d| d.id != doc.id) {
            if d.header.read(f.employee)?.map(|r| r.id()) != Some(employee.id)
                || doc_kind(d)? != Some(VacationKind::Annual)
            {
                continue;
            }
            if let (Some(from), Some(to)) =
                (d.header.read(f.start_date)?, d.header.read(f.end_date)?)
                && from >= employment_start
                && to >= from
                && (!chronological || from <= start)
            {
                used += i64::from(cal.days_without_holidays(from, to));
            }
        }
        // Working years begun on the start: the n-th year starts on the anniversary of the
        // employment start.
        let mut years = 1u32;
        while kernel::dates::checked_add_years(employment_start, years).is_some_and(|a| a <= start)
        {
            years += 1;
        }
        // The days of the working years begun (ст. 6: 24, 26, 30, 31 or by the collective
        // agreement; working years shifted by ст. 9).
        let subject = crate::hr::queries::vacation_rights::Subject::load(
            ctx,
            &doc.org,
            &employee,
            &tl,
            Some(AnyDocRef(doc.id)),
            start,
        )?;
        let wy = crate::hr::queries::vacation_rights::work_years(ctx, &subject, start)?;
        let mut allowed = 0i64;
        for y in &wy {
            allowed +=
                crate::hr::queries::vacation_rights::year_annual_days(ctx, &doc.org, &subject, y)?;
        }
        let begun = wy.iter().tally();
        let years = begun.max(i64::from(years));
        // ч. 1 ст. 6 Закону «Про відпустки»: the annual main vacation in force on the start
        let annual_days = || -> Result<i64> {
            Ok(crate::hr::model::norms::keys::ANNUAL_LEAVE_DAYS
                .on(ctx, start)?
                .get())
        };
        let per_year = if wy.is_empty() {
            annual_days()?
        } else {
            allowed / begun
        };
        let first_year_months =
            crate::hr::model::norms::keys::VACATION_FIRST_YEAR_MONTHS.on(ctx, employment_start)?;
        Ok(Some(AnnualUsage {
            first_year_months,
            employee,
            employment_start,
            start,
            years,
            used,
            allowed_days: if wy.is_empty() {
                annual_days()? * years
            } else {
                allowed
            },
            per_year,
        }))
    }

    /// The days allowed for the working years begun: the whole vacation of the current working
    /// year may be granted in advance.
    fn allowed(&self) -> i64 {
        self.allowed_days
    }

    fn six_months(&self) -> NaiveDate {
        self.employment_start
            .checked_add_months(chrono::Months::new(self.first_year_months))
            // saturate: calendar arithmetic on a date the program accepts
            // (kernel::MIN_YEAR…MAX_YEAR) cannot fail; the fallback is never taken
            .unwrap_or(self.employment_start)
    }

    fn years_text(&self) -> String {
        if self.years == 1 {
            "перший робочий рік".to_string()
        } else {
            format!("робочі роки з першого по {}-й", self.years)
        }
    }
}

/// Invariants of the vacation (`engine::typed::DocInvariants`): the absence checked against the
/// employment and the other absences, the annual days, the rights ([`rights`]) and the date of the
/// vacation pay. The document is read as a draft; a malformed value is an error on its field and
/// stops the document's own checks.
impl DocInvariants for Vacation {
    type Reading = DocDraft<Vacation>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        if let Some(e) = contractor::no_right(ctx, &doc.doc)?
            && !contractor::posted_before(ctx, &doc.doc)?
        {
            errors.push(e);
            return Ok(());
        }
        check_absence(ctx, &doc.doc, errors, true)?;
        // Under ст. 6 Закону «Про відпустки» and ст. 12 Закону № 2136-IX (martial law), the annual
        // main vacation is 24 calendar days per working year.
        let f = VacationHeader::F;
        if let Some(excess) = annual_excess(ctx, &doc.doc, false)? {
            errors.push(f.end_date.error(excess.message));
        }
        rights::validate_vacation(ctx, doc, errors)?;
        if doc_is_paid(&doc.doc)?
            && let Some(start) = doc.header.start_date
            && doc.doc.date > start
        {
            errors.push(FieldError::new(
                "date",
                format!(
                    "Відпускні нараховуються до початку відпустки ({}): дата документа не може бути пізнішою",
                    fmt_date(start)
                ),
            ));
        }
        Ok(())
    }
}

/// Registers the document type and its print forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(Vacation)
        .print(print::vacation_order::VacationOrder)
        .typed::<Vacation>()
        .invariants()
        // Legally posted without records (a source document of the payroll calculation: the accrual
        // writes its records): `engine.posted_has_movements`.
        .legal_path("engine.posted_has_movements");
}
