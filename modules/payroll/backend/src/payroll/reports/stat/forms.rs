//! The indicators of the Держстат forms as data: the value of every row and column of the form
//! ([`StatForm`]), computed by one function per form ([`pv_monthly`], [`pv_quarterly`], [`borg3`]).
//! The reports `payroll.stat_1pv`, `payroll.stat_1pv_quarterly`, `payroll.stat_3borg` only render a
//! [`StatForm`] with the names of the rows ([`super::editions`]); the XML of the electronic forms
//! S0301016, S0301121, S0220104 (regforms) is built from the same structure. Money is in thousands
//! of hryvnias with one decimal; counts and hours are whole numbers ([`super::thousands`],
//! [`round_even`]).

use crate::hr::WorkRate;
use kernel::{Exact, Hours};
use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;
use engine::notice::Notice;
use engine::prelude::*;
use kernel::OnDate;
use kernel::{Form, FormLine, TaxPeriod, Year};

use crate::hr::{DismissalBasis, EmploymentType};
use crate::payroll::model::catalogs::accrual_kind::WageFund;
use crate::payroll::reports::stat::arrears::{Arrears, arrears};
use crate::payroll::reports::stat::editions::{
    self, BORG3, Borg3, Edition, PV_MONTHLY, PV_QUARTERLY, Pv1Monthly, Pv1Quarterly,
};
use crate::payroll::reports::stat::fund::{FundLine, MonthBy, lines};
use crate::payroll::reports::stat::hours::{LOST, MonthHours, month_hours};
use crate::payroll::reports::stat::staff::{Record, StatList, posted_of, round_even};
use crate::payroll::reports::stat::{even_digit, thousands};
use crate::payroll::rules::notices::PayrollStatNotice as N;

/// The values of a form `F` by line ([`FormLine<F>`]) and by column number of the form: a line of
/// one form cannot be put into another.
#[derive(Debug, Clone)]
pub struct StatForm<F: Form> {
    pub edition: &'static Edition,
    /// The first and the last month of the reporting period.
    pub first: Period,
    pub last: Period,
    /// `(row, column)` → value; a missing cell is blank on the form («×» or not kept).
    pub cells: BTreeMap<(FormLine<F>, u8), Decimal>,
    /// The block «Інформація щодо відсутності даних»: «Відсутнє явище, яке спостерігається».
    pub no_data: bool,
    /// The controls of the form and the explanations it asks for (notices of the catalogue).
    pub notices: Vec<Notice>,
    /// The deadline of the form ([`Edition::due_with_source`]).
    pub due: NaiveDate,
    /// How the deadline was set, for the subtitle of the report.
    pub due_note: String,
}

impl<F: Form> StatForm<F> {
    fn new(
        ctx: &dyn PostingReads,
        edition: &'static Edition,
        first: Period,
        last: Period,
    ) -> Result<Self> {
        let (due, source) = edition.due_with_source(ctx, last)?;
        Ok(StatForm {
            edition,
            first,
            last,
            cells: BTreeMap::new(),
            no_data: false,
            notices: Vec::new(),
            due,
            due_note: Edition::due_note(last, &source),
        })
    }

    fn put(&mut self, row: FormLine<F>, col: u8, v: impl Into<Decimal>) {
        self.cells.insert((row, col), v.into());
    }

    fn money(&mut self, row: FormLine<F>, col: u8, a: Amount) {
        self.put(row, col, thousands(a));
    }

    /// The value of a cell by the code of its line (from the tables of the form).
    pub fn get(&self, row: &str, col: u8) -> Option<Decimal> {
        self.cells
            .iter()
            .find(|((r, c), _)| r.as_str() == row && *c == col)
            .map(|(_, v)| *v)
    }

    /// The deadline of the form.
    pub fn due(&self) -> NaiveDate {
        self.due
    }
}

// ───────────────────────────── the start of accounting ─────────────────────────────

/// The first day of accounting in this database ([`engine::closing::accounting_start`]) if the
/// period starting with month `first` begins before it. The months before it were kept in the
/// previous program: the database has their personnel records (the hires are entered with their
/// dates) but no payroll, so a 1-ПВ of such a month would show the staff and the hours with a zero
/// wage fund.
fn start_within(ctx: &ReadCtx<'_>, org: &Id, first: Period) -> Result<Option<NaiveDate>> {
    Ok(engine::closing::accounting_start(ctx, org)?.filter(|s| first.first_day() < *s))
}

/// The rejection of a form for a period wholly before the start of accounting: an error on the
/// field «period», as for a period that no edition of the form covers (the form is not made for it
/// in this database).
fn before_start_error(form: &str, period: &str, start: NaiveDate) -> Error {
    Error::field(
        "period",
        format!(
            "{form} за {period}: облік у програмі ведеться з {}, а цей період — до початку обліку. Нарахувань зарплати за нього в базі немає, тоді як кадрові дані є: форма показала б працівників і відпрацьований час з нульовим фондом оплати праці. Звіт за період до початку обліку складіть за даними попередньої облікової програми",
            kernel::format_date_ua(start),
        ),
    )
}

/// A line of the quarterly № 1-ПВ (an open form: a code from the tables of the form, checked by the
/// general rule for a line code).
fn pv_line(code: &'static str) -> FormLine<Pv1Quarterly> {
    FormLine::of(code)
}

// ───────────────────────────── № 1-ПВ (місячна) ─────────────────────────────

/// The indicators of a month of № 1-ПВ with their sources (the lines of the accruals).
#[derive(Debug, Clone, Default)]
pub struct Monthly {
    pub fund_all: Amount,
    pub pdfo: Amount,
    pub average: Exact,
    pub average_rounded: i64,
    pub hours: Hours,
    pub fund_staff: Amount,
    pub lines: Vec<FundLine>,
    pub from_timesheet: bool,
}

impl Monthly {
    pub fn compute(ctx: &ReadCtx<'_>, org: &Id, list: &StatList, p: Period) -> Result<Self> {
        let lines = lines(ctx, org, list, p, p, MonthBy::Form)?;
        let fund_all = lines.iter().filter(|l| l.in_fund()).map(|l| l.amount).sum();
        let pdfo = lines.iter().filter(|l| l.in_fund()).map(|l| l.pdfo).sum();
        let fund_staff = lines
            .iter()
            .filter(|l| l.in_staff_fund())
            .map(|l| l.amount)
            .sum();
        let average = list.average(p, false);
        let h = month_hours(ctx, org, list, p)?;
        Ok(Monthly {
            fund_all,
            pdfo,
            average: Exact::new(average),
            average_rounded: round_even(average),
            hours: Hours::new(h.worked(|_| true).value()),
            fund_staff,
            lines,
            from_timesheet: h.from_timesheet,
        })
    }

    fn is_empty(&self) -> bool {
        self.fund_all.is_zero() && self.average_rounded == 0 && self.hours.is_zero()
    }
}

/// № 1-ПВ (місячна), розділ I, графа 1: 1020, 1030, 1040, 1060, 1070, the
/// controls (Роз'яснення розд. І п. 8) and the explanations against the previous month.
pub fn pv_monthly(
    ctx: &ReadCtx<'_>,
    org: &Id,
    p: Period,
) -> Result<(StatForm<Pv1Monthly>, Monthly)> {
    let ed = editions::edition(PV_MONTHLY, p)?;
    let start = start_within(ctx, org, p)?;
    if let Some(start) = start {
        return Err(before_start_error(ed.form, &p.label_ua(), start));
    }
    let list = StatList::load(ctx, org)?;
    let m = Monthly::compute(ctx, org, &list, p)?;
    let mut f = StatForm::new(ctx, ed, p, p)?;
    const L1020: FormLine<Pv1Monthly> = FormLine::of("1020");
    const L1030: FormLine<Pv1Monthly> = FormLine::of("1030");
    const L1040: FormLine<Pv1Monthly> = FormLine::of("1040");
    const L1060: FormLine<Pv1Monthly> = FormLine::of("1060");
    const L1070: FormLine<Pv1Monthly> = FormLine::of("1070");
    f.money(L1020, 1, m.fund_all);
    f.money(L1030, 1, m.pdfo);
    f.put(L1040, 1, m.average_rounded);
    f.put(L1060, 1, round_even(m.hours.value()));
    f.money(L1070, 1, m.fund_staff);
    f.no_data = m.is_empty();
    let (f20, f70) = (thousands(m.fund_all), thousands(m.fund_staff));
    if f70 > f20 {
        f.notices.push(Notice::new(
            N::StatFormControl,
            "Контроль: ряд. 1070 більший за ряд. 1020 — перевірте складові видів нарахувань",
        ));
    }
    if (m.average_rounded > 0) != (f70 > Decimal::ZERO) {
        f.notices.push(Notice::new(
            N::StatFormControl,
            "Контроль: середньооблікова (ряд. 1040) і фонд штатних (ряд. 1070) мають бути заповнені разом, крім випадків, передбачених законодавством",
        ));
    }
    // Checked on the sums, not on the thousands of the form: 29 182,30 of PDFO from a fund of
    // 162 123,93 (exactly 18 %) is 29,2 > 18 % × 162,1 = 29,178 after the rounding. The PDFO of
    // each employee is rounded to the kopeck, so the sum may exceed 18 % of the fund by half a
    // kopeck per person; the tolerance is one hryvnia.
    // п. 167.1 ПКУ: the rate of ПДФО in force in the month (`pdfo_rate`); before 01.01.2016 it is
    // not in force, and the payroll of those periods is rejected.
    let pdfo_rate = engine::norms::keys::PDFO_RATE
        .on(ctx, p.first_day())?
        .ok_or_else(|| Error::business(engine::norms::keys::PAYROLL_BEFORE_2016))?;
    let pdfo_limit = m.fund_all.decimal() * pdfo_rate.fraction() + Decimal::ONE;
    if f20 > Decimal::ZERO && m.pdfo.decimal() > pdfo_limit {
        f.notices.push(Notice::new(
            N::StatFormControl,
            format!(
                "Контроль: ПДФО (ряд. 1030) понад {} % фонду (ряд. 1020) — у фонд потрапив ПДФО із сум поза фондом оплати праці",
                pdfo_rate.value().normalize().to_string().replace('.', ",")
            ),
        ));
    }
    // A previous month before the start of accounting has no payroll in the database, so there is
    // nothing to compare with.
    if editions::edition(PV_MONTHLY, p.prev()).is_ok()
        && start_within(ctx, org, p.prev())?.is_none()
    {
        let prev = Monthly::compute(ctx, org, &list, p.prev())?;
        explanations(&mut f.notices, &m, &prev);
    }
    Ok((f, m))
}

/// The explanations the form asks for: against the previous month, the average number (1040)
/// changed by 25 % or more, or the average wage of a staff member (1070 / 1040 × 1000) by 10 % or
/// more.
fn explanations(out: &mut Vec<Notice>, m: &Monthly, prev: &Monthly) {
    let pct = |now: Decimal, before: Decimal| -> Option<Decimal> {
        // The explanations of the form are results of a form on labour, so they use the even digit
        // (Інструкція № 286, додаток, п. 3).
        (before > Decimal::ZERO).then(|| {
            even_digit(
                kernel::Exact::new((now - before) / before * Decimal::from(100)),
                1,
            )
            .decimal()
        })
    };
    if let Some(c) = pct(
        Decimal::from(m.average_rounded),
        Decimal::from(prev.average_rounded),
        // not-a-norm: form: the deviation threshold that a Держстат form (1-ПВ, 3-борг) asks to
        // explain: a control of the form, versioned with it
    ) && c.abs() >= Decimal::from(25)
    {
        out.push(Notice::new(
            N::StatDeviationExplanation,
            format!(
                "Пояснення до розділу I: середньооблікова кількість (ряд. 1040) змінилася на {c} % порівняно з попереднім місяцем ({} → {}) — вкажіть основну причину відхилення",
                prev.average_rounded, m.average_rounded
            ),
        ));
    }
    let avg = |x: &Monthly| {
        (x.average_rounded > 0).then(|| {
            thousands(x.fund_staff) / Decimal::from(x.average_rounded) * Decimal::ONE_THOUSAND
        })
    };
    if let (Some(now), Some(before)) = (avg(m), avg(prev))
        && let Some(c) = pct(now, before)
        // not-a-norm: form: the deviation threshold that a Держстат form (1-ПВ, 3-борг) asks to
        // explain: a control of the form, versioned with it
        && c.abs() >= Decimal::from(10)
    {
        out.push(Notice::new(
            N::StatDeviationExplanation,
            format!(
                "Пояснення до розділу I: середня заробітна плата штатного працівника (ряд. 1070 / ряд. 1040 × 1000) змінилася на {c} % ({} → {} грн) — вкажіть основну причину відхилення",
                even_digit(kernel::Exact::new(before), 0),
                even_digit(kernel::Exact::new(now), 0)
            ),
        ));
    }
}

// ──────────────────────────── № 1-ПВ (квартальна) ────────────────────────────

/// The category of a dismissal for rows 3050 / 3060 (Роз'яснення до 1-ПВ (кв.) від 28.11.2024
/// розд. II п. 4, 5) by the ground in the dismissal document. Unlike the turnover of Інструкція
/// № 286 п. 5.7.2 (`hr.turnover`), it puts the agreement of the parties in 3060.
pub fn dismissal_row(basis: DismissalBasis, good_reason: bool) -> Option<&'static str> {
    use DismissalBasis as B;
    match basis {
        // п. 1 ч. 1 ст. 40 КЗпП — «зміни в організації виробництва і праці … ліквідація,
        // реорганізація … скорочення чисельності або штату»
        B::Art40P1 | B::Art40P1Liquidation => Some("3050"),
        // «плинності кадрів (за власним бажанням, за угодою сторін, порушення трудової
        // дисципліни, ін.)»
        B::Art38 | B::Law2136Art4 if !good_reason => Some("3060"),
        B::Art38 | B::Law2136Art4 => None,
        // Every point of ст. 41 КЗпП has its own value, and all of them are listed here; пп. 11, 12
        // ст. 40 count with the unfitness and the breaches of discipline.
        B::Art36P1
        | B::Art40P2
        | B::Art40P3
        | B::Art40P4
        | B::Art40P7
        | B::Art40P8
        | B::Art40P11
        | B::Art40P12
        | B::Art41P1
        | B::Art41P1_1
        | B::Art41P1_2
        | B::Art41P2
        | B::Art41P3
        | B::Art41P4
        | B::Art41P4_1
        | B::Art41P5
        | B::Art41P6 => Some("3060"),
        B::Art36P2
        | B::Art36P3
        | B::Art36P5
        | B::Art36P6
        | B::Art36P7
        | B::Art36P8
        | B::Art36P8_2
        | B::Art36P8_3
        | B::Art38Violation
        | B::Art39Violation
        | B::Art40P5
        | B::Art40P6
        | B::Art45
        | B::Other => None,
    }
}

/// The quarter `quarter` of `year` for a quarterly form. A quarter outside 1–4 is the error
/// «Оберіть квартал» (`quarter`); a year outside the calendar, «Некоректний рік» (`year`).
pub fn stat_quarter(year: i32, quarter: u32) -> Result<TaxPeriod> {
    if !(1..=4).contains(&quarter) {
        return Err(Error::field("quarter", "Оберіть квартал"));
    }
    let year = Year::new(year).map_err(|_| Error::field("year", "Некоректний рік"))?;
    TaxPeriod::quarter(year, quarter).map_err(|_| Error::field("quarter", "Оберіть квартал"))
}

fn count(c: &mut [i64; 2], r: &Record) {
    c[0] += 1;
    if r.female {
        c[1] += 1;
    }
}

/// № 1-ПВ (квартальна), розділи I–IV. The program does not keep розділ V (колективні договори), so
/// its cells stay blank. Column 2 of розділ I and of 7010 is women; розділ II holds hours (1) and
/// persons (2); розділ IV the average number (1), the fund (2) and the hours (3).
pub fn pv_quarterly(ctx: &ReadCtx<'_>, org: &Id, q: TaxPeriod) -> Result<StatForm<Pv1Quarterly>> {
    let (first, last) = (q.start(), q.end());
    // saturate: a report or a read method shows a missing value as empty (0 / blank); it writes
    // nothing to the books
    let (year, quarter) = (first.year(), q.quarter_number().unwrap_or_default());
    let months: Vec<Period> = first.through(last).collect();
    let ed = editions::edition(PV_QUARTERLY, first)?;
    let start = start_within(ctx, org, first)?;
    if let Some(start) = start.filter(|s| *s > last.last_day()) {
        return Err(before_start_error(
            ed.form,
            &format!("{quarter} квартал {year} року"),
            start,
        ));
    }
    let list = StatList::load(ctx, org)?;
    let (from, to) = (first.first_day(), last.last_day());
    let mut f = StatForm::new(ctx, ed, first, last)?;
    // The women of розділи I, IV (графа 2, 3): the sex is a fact of the individual's card
    // (`hr::person_sex`; the card takes it from a valid РНОКПП when written). A card without it
    // counts as a man, and the form says so.
    let mut unset: Vec<String> = list
        .records
        .iter()
        .filter(|r| !r.tl.clip(from, to).is_empty() || !r.contracts.is_empty())
        .filter(|r| r.sex_unset)
        .map(|r| r.name.clone())
        .collect();
    unset.sort_by_cached_key(|n| (engine::catalog::uk_sort_key(n), n.clone()));
    unset.dedup();
    if !unset.is_empty() {
        f.notices.push(Notice::new(
            N::StatSexUnknown,
            format!(
                "Стать не вказано в картці фізичної особи: {}. У графах «жінки» (розділ I, графа 2; розділ IV, графи 2, 3) їх не враховано. Заповніть «Стать» у картці фізичної особи",
                unset.join(", ")
            ),
        ));
    }
    // In a quarter that starts before the accounting, the payroll of its first months is not in the
    // database but the personnel records are, so the form is made with a warning.
    if let Some(start) = start {
        let missing = Period::of(start).prev();
        let months = if missing == first {
            first.label_ua()
        } else {
            format!("{} – {}", first.label_ua(), missing.label_ua())
        };
        f.notices.push(Notice::new(N::StatBeforeAccounting, format!(
            "Облік у програмі ведеться з {}: нарахувань за {months} у базі немає. Фонд оплати праці (розділи III, IV, гр. 2) — лише з {}, а кількість працівників, середньооблікова (розділи I, IV, гр. 1) і відпрацьований час — за весь квартал, тож середня заробітна плата з цих даних занижена. Перед поданням доповніть показники даними попередньої облікової програми",
            kernel::format_date_ua(start),
            kernel::format_date_ua(start),
        )));
    }

    // розділ I: hires by the first day, dismissals by the day of leaving the list (п. 5.5)
    let dismissals = posted_of(ctx, org, "hr.dismissal")?;
    let mut s1 = [[0i64; 2]; 4]; // 3020, 3040, 3050, 3060 × (all, women)
    for r in list
        .records
        .iter()
        .filter(|r| r.emp.employment == EmploymentType::Main)
    {
        for (start, end) in StatList::spans(r) {
            if from <= start && start <= to {
                count(&mut s1[0], r);
            }
            let Some(end) = end else { continue };
            let leaves = list.leaves_list_on(end);
            if leaves < from || leaves > to {
                continue;
            }
            count(&mut s1[1], r);
            let mut doc = None;
            for d in dismissals.iter() {
                if d.header.get_id("employee")? == Some(r.emp.id)
                    && d.header.get_date("dismissalDate")? == Some(end)
                {
                    doc = Some(d);
                    break;
                }
            }
            let row = match doc {
                Some(d) => {
                    let basis = d.header.text_of("basisCode", "Стаття звільнення")?;
                    match DismissalBasis::parse(&basis) {
                        Some(b) => {
                            let good = d
                                .header
                                .flag_of("goodReason", "За власним бажанням з поважної причини")?;
                            dismissal_row(b, good)
                        }
                        None => None,
                    }
                }
                None => None,
            };
            match row {
                Some("3050") => count(&mut s1[2], r),
                Some("3060") => count(&mut s1[3], r),
                _ => {}
            }
        }
    }
    let on_day = |d: NaiveDate, pick: &dyn Fn(&Record) -> bool| -> [i64; 2] {
        let mut c = [0i64; 2];
        for r in list
            .records
            .iter()
            .filter(|r| list.on_list(r, d) && pick(r))
        {
            count(&mut c, r);
        }
        c
    };
    for (row, c) in ["3020", "3040", "3050", "3060"].into_iter().zip(s1) {
        f.put(pv_line(row), 1, c[0]);
        f.put(pv_line(row), 2, c[1]);
    }
    let s3070 = on_day(to, &|_| true);
    f.put(pv_line("3070"), 1, s3070[0]);
    f.put(pv_line("3070"), 2, s3070[1]);
    if quarter == 4 {
        // станом на 31 грудня (раз на рік у звіті за IV квартал)
        let s3080 = on_day(to, &|r| {
            r.emp.part_time
                || r.tl
                    .terms_on(to)
                    .map(OnDate::into_value)
                    .is_some_and(|t| t.rate < WorkRate::new(Decimal::ONE))
        });
        let s3090 = on_day(to, &|r| r.female && list.on_maternity(r, to));
        let s3100 = on_day(to, &|r| list.on_child_care(r, to));
        f.put(pv_line("3080"), 1, s3080[0]);
        f.put(pv_line("3080"), 2, s3080[1]);
        // графа 1 ряд. 3090 на бланку перекреслено
        f.put(pv_line("3090"), 2, s3090[1]);
        f.put(pv_line("3100"), 1, s3100[0]);
        f.put(pv_line("3100"), 2, s3100[1]);
    }
    // The balance of the list (Роз'яснення кв. розд. ІІ п. 6).
    let prev_end = first.prev().last_day();
    let prev3070 = on_day(prev_end, &|_| true);
    if prev3070[0] + s1[0][0] - s1[1][0] != s3070[0] {
        f.notices.push(Notice::new(N::StatFormControl, format!(
            "Контроль балансу: ряд. 3070 ({}) ≠ облікова кількість на {} ({}) + прийняті ({}) − звільнені ({}): працівника звільнено в останній робочий день кварталу або перед вихідними — він вибуває зі списку в наступному кварталі",
            s3070[0],
            crate::domain::text::fmt_date(prev_end),
            prev3070[0],
            s1[0][0],
            s1[1][0]
        )));
    }

    // In розділ II, a person counts once over the quarter.
    let mut hours: Vec<MonthHours> = Vec::new();
    for m in &months {
        hours.push(month_hours(ctx, org, &list, *m)?);
    }
    for &(code, row) in LOST {
        let mut persons = BTreeSet::new();
        let mut h = Decimal::ZERO;
        for mh in &hours {
            for ((p, c), v) in &mh.by_person {
                if c == code && *v > Decimal::ZERO {
                    h += *v;
                    persons.insert(p.clone());
                }
            }
        }
        f.put(pv_line(row), 1, round_even(h));
        f.put(pv_line(row), 2, persons.len());
    }

    // Builds розділ III: the fund of the staff by component (from the unrounded sums).
    let all = lines(ctx, org, &list, first, last, MonthBy::Form)?;
    let staff: Vec<&FundLine> = all.iter().filter(|l| l.in_staff_fund()).collect();
    let sum = |pick: &dyn Fn(&FundLine) -> bool| -> Amount {
        staff.iter().filter(|l| pick(l)).map(|l| l.amount).sum()
    };
    let basic = sum(&|l| l.fund == WageFund::Basic);
    let additional = sum(&|l| l.fund == WageFund::Additional);
    let incentive = sum(&|l| l.fund == WageFund::Incentive);
    // Algorithm R presents the fund, its components and their lines under the controls of the form
    // (5010 = 5020 + 5030 + 5060; 5030 ≥ 5040 + … + 5052; 5060 ≥ 5070 + 5080): the total from its
    // exact value, the difference going to a component, and the lines within their component.
    // «Від'ємних значень у формі немає» (Роз'яснення до № 1-ПВ (кв.), розд. І п. 7): a component or
    // a line negative for the quarter (a storno above the accruals) is 0 before the rounding, and
    // the total is the sum of the components shown, so 5010 = 5020 + 5030 + 5060 holds.
    let shown = |a: Amount| a.max(Amount::ZERO);
    let (basic, additional, incentive) = (shown(basic), shown(additional), shown(incentive));
    let by_row = |row: &str| shown(sum(&|l| l.fund_row.as_deref() == Some(row)));
    let section3: Vec<(&'static str, String, Amount)> = [
        ("5010", basic + additional + incentive),
        ("5020", basic),
        ("5030", additional),
        ("5040", by_row("5040")),
        ("5050", by_row("5050")),
        ("5051", by_row("5051")),
        ("5052", by_row("5052")),
        ("5060", incentive),
        ("5070", by_row("5070")),
        ("5080", by_row("5080")),
    ]
    .into_iter()
    .map(|(row, v)| (row, format!("A{row}"), v))
    .collect();
    let exact: Vec<(&str, Amount)> = section3.iter().map(|(_, t, v)| (t.as_str(), *v)).collect();
    let presented = regforms::presented::present(
        &exact,
        &crate::payroll::regforms::stat::s0301121_checks(),
        100,
        kernel::thousands::Half::ToEven,
    );
    for (row, tag, _) in &section3 {
        f.put(pv_line(row), 1, presented.presented(tag).decimal());
    }
    f.money(pv_line("5090"), 1, sum(&|l| l.unworked));

    // For розділ IV, the quarter's average is taken from the rounded monthly averages.
    let avg3 = |of: &dyn Fn(Period) -> Decimal| -> i64 {
        let s: i64 = months.iter().map(|m| round_even(of(*m))).sum();
        round_even(Decimal::from(s) / Decimal::from(months.len()))
    };
    let women = |person: &str| list.records.iter().any(|r| r.person == person && r.female);
    let non_staff_fund = |pick: &dyn Fn(EmploymentType) -> bool| -> Amount {
        all.iter()
            .filter(|l| l.in_fund() && pick(l.employment) && !l.in_staff_fund())
            .map(|l| l.amount)
            .sum()
    };
    f.put(pv_line("7010"), 1, avg3(&|m| list.average(m, true)));
    f.money(pv_line("7010"), 2, sum(&|l| l.female));
    f.put(
        pv_line("7010"),
        3,
        round_even(
            hours
                .iter()
                .map(|h| h.worked(|p| women(p)).value())
                .sum::<Decimal>(),
        ),
    );
    f.put(
        pv_line("7030"),
        1,
        avg3(&|m| list.non_staff_average(m, true)),
    );
    f.money(
        pv_line("7030"),
        2,
        non_staff_fund(&|e| e == EmploymentType::ExternalCombo),
    );
    f.put(
        pv_line("7040"),
        1,
        avg3(&|m| list.non_staff_average(m, false)),
    );
    f.money(pv_line("7040"), 2, non_staff_fund(&|e| e.is_contractor()));
    Ok(f)
}

// ──────────────────────────────── № 3-борг ───────────────────────────────────

/// № 3-борг (місячна) on the 1st of the month after `p`: 2010–2050.
///
/// The report is as of a date. A date before the start of accounting has no settlements in this
/// database, so it is rejected, like the months of № 1-ПВ before it; the report on the start itself
/// reads the opening balances. A previous report on a date before the start was made by the
/// previous program, so the deviation of ряд. 2010 (on the form, 25 % and more) is not measured
/// against a zero the database does not know: the notice says to compare with the filed report.
pub fn borg3(ctx: &ReadCtx<'_>, org: &Id, p: Period) -> Result<(StatForm<Borg3>, Arrears)> {
    let ed = editions::edition(BORG3, p)?;
    let date = p.next().first_day();
    let start = engine::closing::accounting_start(ctx, org)?;
    if let Some(start) = start.filter(|s| date < *s) {
        return Err(Error::field(
            "period",
            format!(
                "{} на {}: облік у програмі ведеться з {}, а дата звіту — до початку обліку. Розрахунків з працівниками на цю дату в базі немає: звіт показав би «відсутність даних». Звіт на дату до початку обліку складіть за даними попередньої облікової програми",
                ed.form,
                kernel::format_date_ua(date),
                kernel::format_date_ua(start),
            ),
        ));
    }
    let a = arrears(ctx, org, p)?;
    let mut f = StatForm::new(ctx, ed, p, p)?;
    const L2010: FormLine<Borg3> = FormLine::of("2010");
    const L2020: FormLine<Borg3> = FormLine::of("2020");
    const L2030: FormLine<Borg3> = FormLine::of("2030");
    const L2040: FormLine<Borg3> = FormLine::of("2040");
    const L2050: FormLine<Borg3> = FormLine::of("2050");
    f.money(L2010, 1, a.wages());
    f.money(L2020, 1, a.wages_previous_years());
    f.put(L2030, 1, a.persons());
    f.money(L2040, 1, a.sick_employer());
    // Роз'яснення розд. ІІ п. 13: only for the institutions paid from the budgets
    f.put(L2050, 1, 0);
    f.no_data = a.wages().is_zero() && a.sick_employer().is_zero();
    let prev_date = p.first_day();
    if let Some(start) = start.filter(|s| prev_date < *s) {
        f.notices.push(Notice::new(
            N::StatBeforeAccounting,
            format!(
                "Попередній звіт (на {}) — до початку обліку в програмі ({}): його в базі немає. Якщо ряд. 2010 змінився на 25 % і більше порівняно з поданим звітом, вкажіть основну причину відхилення",
                kernel::format_date_ua(prev_date),
                kernel::format_date_ua(start),
            ),
        ));
    } else if editions::edition(BORG3, p.prev()).is_ok() {
        let prev = arrears(ctx, org, p.prev())?;
        let (now, before) = (thousands(a.wages()), thousands(prev.wages()));
        let changed = if before > Decimal::ZERO {
            // not-a-norm: form: the deviation threshold that a Держстат form (1-ПВ, 3-борг) asks to
            // explain: a control of the form, versioned with it
            ((now - before) / before).abs() > Decimal::new(25, 2)
        } else {
            now > Decimal::ZERO
        };
        if changed {
            f.notices.push(Notice::new(
                N::StatDeviationExplanation,
                format!(
                    "Пояснення: сума заборгованості (ряд. 2010) змінилася більш ніж на 25 % порівняно з попереднім звітом ({before} → {now} тис. грн) — вкажіть основну причину відхилення"
                ),
            ));
        }
    }
    Ok((f, a))
}
