//! Maternity leave and benefit: document `payroll.maternity_leave` («Допомога у зв'язку з
//! вагітністю та пологами»).
//!
//! * Duration (ст. 17 Закону «Про відпустки»; ч. 1 ст. 18 Закону № 1105-XIV, абз. 3: 90 + 90 days
//!   for the Chornobyl categories): 126 calendar days (70 before and 56 after childbirth), 140 for
//!   complicated childbirth or two or more children, 180 for persons affected by the Chornobyl
//!   disaster (parameters `maternity_days_*`). A prolongation is a separate document that refers to
//!   the first one and keeps its daily average, because it is one insured event.
//! * Benefit (ч. 1 ст. 19 Закону № 1105-XIV): 100 % of the average daily earnings regardless of the
//!   insurance tenure, by Порядок № 1266 (12 months before the month of the start), not more than
//!   the maximum ESV base of the last base month / 30,44 and not less than the minimum wage / 30,44
//!   (ч. 2 ст. 19; Порядок № 1266, п. 5); with an insurance tenure of less than 6 months, not more
//!   than 2 minimum wages / 30,44 (п. 2 ч. 4 ст. 12, п. 29 абз. 3)
//!   ([`crate::payroll::calc::average::AverageInputs::order_1266_maternity`]).
//! * The employer at the main place of work assigns and pays the benefit at the expense of the
//!   Pension Fund of Ukraine (ч. 1 і 3 ст. 22, ст. 26 Закону № 1105-XIV: the Fund finances the
//!   insurer on its заява-розрахунок within 3 working days). The monthly payroll of the month the
//!   leave starts accrues the whole benefit (п. 1 ч. 2 ст. 24: on the nearest payday after the
//!   assignment), split by the months of the leave ([`payroll_rows`]): Дт 378 (ПФУ) Кт 663. There
//!   is no PDFO or military levy (пп. 165.1.1 ПКУ); ESV at 22 % is at the employer's expense
//!   (абз. 7 п. 1 ч. 1 ст. 4, абз. 2 п. 1 ч. 1 ст. 7 Закону № 2464-VI) by the months of the leave
//!   (Інструкція № 449, розд. IV п. 2 пп. 2); Д1 category 42 (43 for a person with a disability) in
//!   the rows of the months; section I row 1.5 of the tax return; 4ДФ income code 128.
//!
//! The document records the absence (the salary is not paid for its days, the days are excluded
//! from the averages, Д5 category 5). The month still counts as complete for the ESV minimum: the
//! employment goes on and the benefit is a part of the base (Інструкція № 449, розд. III п. 2
//! пп. 6; ЗІР 201.04 № 39798).

pub mod print {
    pub mod maternity_calc;
}

use chrono::NaiveDate;
use engine::document::Phase;
use engine::explain::Subject;
use engine::prelude::*;
use kernel::Percent;
use kernel::trace::{Calc, DocRef, Reason, Source, Trace, Unit, Val, Value};
use rust_decimal_macros::dec;

use crate::domain::average_stamp::{self, CalcWarnings};
use crate::domain::text::fmt_date;
use crate::hr::Employee;
use crate::hr::{AbsenceKind, doc_types};
use crate::hr::{average_gap_warning, check_absence, load_employee_opt, preview_inputs};
use crate::hr::{calendar_days, split_by_month};
use crate::payroll::calc::average::{
    Average, AverageInputs, AverageResult, MonthCap, benefit_month_cap,
};
use crate::payroll::calc::{AccrualRow, Env};
use crate::payroll::domain::rules;
use crate::payroll::domain::rules::average::avg_reasons as r;
use crate::payroll::explain::average as rule;
use crate::payroll::model::catalogs::accrual_kind::kind_codes;
use crate::payroll::model::norms;
use crate::payroll::registers::payroll_accruals::history_bound;
use crate::payroll::rules::notices::PayrollNotice;
use engine::kinds;
use engine::links::Continues;
use engine::notice::Notice;
use engine::typed::{
    AnyDocRef, DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FieldEnum, Kind, Link,
    Ref, TableId, TypedRow,
};

use kernel::Days as DayCount;

engine::document_kind!(
    /// «Відпустка у зв'язку з вагітністю та пологами».
    pub MaternityLeave = crate::hr::doc_types::MATERNITY_LEAVE
);

engine::typed_document!(
    MaternityLeave => header = MaternityLeaveHeader, tables = MaternityLeaveTables, totals = MaternityTotals
);

/// The duration of the leave (ст. 17 Закону «Про відпустки»; the days are dated norms).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MaternityDuration {
    #[value(code = "NORMAL", label = "126 днів (70 + 56)")]
    Normal,
    #[value(
        code = "COMPLICATED",
        label = "140 днів (ускладнені пологи, двоє і більше дітей)"
    )]
    Complicated,
    #[value(
        code = "CHORNOBYL",
        label = "180 днів (постраждалі від Чорнобильської катастрофи)"
    )]
    Chornobyl,
    #[value(code = "PROLONGATION", label = "Продовження (додаткові дні за ЕЛН)")]
    Prolongation,
    /// Ч. 2 ст. 18 Закону № 1105-XIV: adoption (guardianship) of a child within two months of its
    /// birth. The benefit runs from the day of the adoption to the end of 56 (70) days counted from
    /// the birth (п. 5.11 Інструкції № 455).
    #[value(
        code = "ADOPTION",
        label = "Усиновлення (опіка) дитини до 2 місяців (ч. 2 ст. 18 Закону № 1105-XIV)"
    )]
    Adoption,
}

/// Durations of the leave: `(code, label)`.
pub const MATERNITY_DURATIONS: &[(&str, &str)] = MaternityDuration::OPTIONS;

/// The header of «Відпустка у зв'язку з вагітністю та пологами».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct MaternityLeaveHeader {
    // The main person has no role yet: the label «Працівниця» (ст. 179 КЗпП) is not a refinement of
    // the EMPLOYEE role's label «Працівник», and the field keeps its label.
    #[field(
        key,
        party(),
        label = "Працівниця",
        choice(crate::hr::works_on(
            Self::F.start_date.name(),
            "на дату початку відпустки"
        ))
    )]
    pub employee: Ref<kinds::Employee>,
    #[field(label = "Номер листка непрацездатності (ЕЛН)")]
    pub certificate: Option<String>,
    #[field(
        label = "Тривалість відпустки",
        default_value(json!(MaternityDuration::Normal.code()))
    )]
    pub duration: MaternityDuration,
    #[field(
        label = "Продовжує документ",
        ctor = reference(MaternityLeave::CODE),
        hint = "Для продовження: перший документ того самого страхового випадку",
        choice(
            ChoiceParam::field("employee", Self::F.employee.name())
                .message("{value} оформлено на іншу працівницю")
        ),
        choice(ChoiceParam::values("$status", &["POSTED"]).message("{value} не проведено")),
        choice(
            ChoiceParam::context("$dateBefore", ChoiceContextKey::Date)
                .message("{value} пізніший за документ продовження")
        )
    )]
    pub extends: Option<Link<Continues, MaternityLeave>>,
    #[field(label = "Дата початку", derived(crate::documents::follow::DOCUMENT_DATE_RULE, &["date"]))]
    pub start_date: NaiveDate,
    /// [`MaternityDuration::Adoption`]: the child's date of birth by the birth certificate. The days of the benefit are counted from it (п. 5.11 Інструкції № 455).
    #[field(
        label = "Дата народження дитини",
        hint = "Для усиновлення (опіки): за свідоцтвом про народження — 56 (70) днів допомоги відраховуються від неї"
    )]
    pub child_birth_date: Option<NaiveDate>,
    /// [`MaternityDuration::Adoption`]: the day of the adoption (guardianship), which is the first day of the benefit and the insured event.
    #[field(
        label = "Дата усиновлення (встановлення опіки)",
        hint = "Перший день допомоги усиновлювачу; не пізніше двох місяців з дня народження дитини (ч. 2 ст. 18 Закону № 1105-XIV)"
    )]
    pub adoption_date: Option<NaiveDate>,
    #[field(
        label = "Кількість усиновлених дітей",
        default_value(json!(1)),
        hint = "Для усиновлення (опіки): двоє і більше дітей — 70 днів від народження, одна — 56"
    )]
    pub children_count: Option<i64>,
    #[field(
        label = "Страховий стаж менше 6 місяців за останні 12 місяців",
        default_value(json!(false)),
        hint = "Середньоденна не вища за 2 мінімальні зарплати / 30,44 (ч. 4 ст. 12 Закону № 1105-XIV, п. 29 Порядку № 1266)"
    )]
    pub short_tenure: bool,
    #[field(
        label = "Календарних днів",
        hint = "Для продовження — кількість днів за ЕЛН; інакше заповнюється за тривалістю"
    )]
    pub days: Option<DayCount>,
    #[field(
        label = "Дата закінчення",
        read_only,
        computed,
        key,
        hint = "Рахується з дати початку і кількості календарних днів"
    )]
    pub end_date: Option<NaiveDate>,
    #[field(label = "Дата рішення комісії із соцстрахування")]
    pub commission_date: Option<NaiveDate>,
    #[field(label = "Дата заяви-розрахунку до ПФУ")]
    pub application_date: Option<NaiveDate>,
    #[field(label = "Номер заяви-розрахунку")]
    pub application_number: Option<String>,
    /// Порядок № 28-1 (постанова правління ПФУ від 19.08.2025), п. 11: повідомлення про виплату
    /// — не пізніше 30 календарних днів після зарахування коштів; дод. 1, розд. II, графа 18 —
    /// страховий стаж за останні 12 місяців (з реєстру застрахованих осіб).
    #[field(
        label = "Кошти ПФУ зараховано на окремий рахунок",
        hint = "Повідомлення про виплату — не пізніше 30 календарних днів після зарахування (п. 11 Порядку № 28-1)"
    )]
    pub funds_date: Option<NaiveDate>,
    #[field(label = "Повідомлення про виплату подано")]
    pub payment_notice_date: Option<NaiveDate>,
    #[field(
        label = "Стаж за останні 12 місяців, повних місяців",
        hint = "За реєстром застрахованих осіб: графа 18 розділу II заяви-розрахунку"
    )]
    pub tenure_months12: Option<i64>,
    #[field(
        label = "Середньоденна заробітна плата",
        read_only,
        hint = "Рахується із заробітку за 12 місяців перед місяцем настання страхового випадку (Порядок № 1266)"
    )]
    pub avg_daily: Option<Amount>,
    #[field(
        label = "Сума допомоги",
        read_only,
        hint = "Рахується: середньоденна заробітна плата × календарні дні відпустки"
    )]
    pub amount: Option<Amount>,
    #[field(
        label = "Розрахунок",
        ctor = text,
        read_only,
        computed,
        hint = "Заповнюється під час розрахунку документа: формули, середній заробіток і розрахунковий період"
    )]
    pub calculation: Option<String>,
    /// Stamp of the fill calculation: fingerprints of the base it read, and its warnings
    /// ([`crate::domain::average_stamp`]). Not a field of the form.
    #[field(no_meta)]
    pub average_stamp: Option<String>,
}

/// A row of «Розподіл за місяцями»: the benefit's part for one month of the leave.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct MaternityPartLine {
    #[field(label = "Місяць", read_only)]
    pub action_period: Option<Period>,
    #[field(label = "З", read_only)]
    pub date_from: Option<NaiveDate>,
    #[field(label = "По", read_only)]
    pub date_to: Option<NaiveDate>,
    /// Calendar days of the leave in that month.
    #[field(label = "Днів", read_only)]
    pub days: Option<DayCount>,
    #[field(label = "Сума", read_only, default)]
    pub amount: Amount,
}

/// The table parts of the document.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct MaternityLeaveTables {
    #[table(label = "Розподіл за місяцями")]
    pub parts: Vec<MaternityPartLine>,
}

/// The totals: the benefit.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct MaternityTotals {
    #[field(no_meta, default)]
    pub total: Amount,
}

pub const PARTS: TableId<MaternityPartLine, MaternityLeaveTables> = MaternityLeaveTables::F.parts;

/// The days of a duration by the dated norms. A prolongation has the days of its ЕЛН and is not
/// asked for them here; its fallback is the normal duration.
fn duration_days(
    ctx: &dyn engine::BoundedReads,
    duration: MaternityDuration,
    start: NaiveDate,
) -> Result<i64> {
    // ст. 17 Закону «Про відпустки»: 70 + 56, 70 + 70, 90 + 90 calendar days, as dated norms. If
    // there is no version on the date, the error is «Норму «…» на … не задано».
    let key = match duration {
        MaternityDuration::Complicated => norms::MATERNITY_DAYS_COMPLICATED,
        MaternityDuration::Chornobyl => norms::MATERNITY_DAYS_CHORNOBYL,
        MaternityDuration::Normal | MaternityDuration::Prolongation => norms::MATERNITY_DAYS_NORMAL,
        // The days of an adoption are counted from the birth ([`adoption_terms`]).
        MaternityDuration::Adoption => norms::MATERNITY_DAYS_ADOPTION,
    };
    Ok(key.on(ctx, start)?.get())
}

/// The terms of the benefit for the adoption (guardianship) of a child (ч. 2 ст. 18 Закону
/// № 1105-XIV). The last day of the benefit is the day of the birth + 56 (70 for two or more
/// children) − 1 calendar days, counted from the birth (п. 5.11 Інструкції № 455). The last day for
/// the adoption is the birth + 2 months (the same day number, ст. 253, 254 ЦК). The norms
/// `payroll.maternity_days_adoption*` and `payroll.maternity_adoption_window_months` are taken on
/// the day of the adoption.
pub struct AdoptionTerms {
    /// The days counted from the birth (56 or 70).
    pub days: i64,
    /// The last day of the benefit.
    pub end: NaiveDate,
    /// The adoption window in months, and its last day.
    pub window_months: u32,
    pub window_end: NaiveDate,
}

/// [`AdoptionTerms`] for a child born on `birth` and adopted on `adoption`, with `children` adopted
/// at once.
pub fn adoption_terms(
    ctx: &dyn engine::BoundedReads,
    birth: NaiveDate,
    adoption: NaiveDate,
    children: i64,
) -> Result<AdoptionTerms> {
    let key = if children >= 2 {
        norms::MATERNITY_DAYS_ADOPTION_MULTIPLE
    } else {
        norms::MATERNITY_DAYS_ADOPTION
    };
    let days = key.on(ctx, adoption)?.get();
    let window_months = norms::MATERNITY_ADOPTION_WINDOW_MONTHS.on(ctx, adoption)?;
    let months = i32::try_from(window_months).map_err(|_| {
        Error::internal(format!(
            "норма «{}»: {window_months} місяців — поза межами",
            norms::MATERNITY_ADOPTION_WINDOW_MONTHS.code()
        ))
    })?;
    Ok(AdoptionTerms {
        days,
        end: kernel::dates::add_days(birth, days - 1),
        window_months,
        window_end: kernel::dates::add_months(birth, months),
    })
}

/// The months of a term in the genitive, as the law words it («двох місяців»).
fn months_genitive(n: u32) -> String {
    match n {
        1 => "одного місяця".to_string(),
        2 => "двох місяців".to_string(),
        3 => "трьох місяців".to_string(),
        n => format!("{n} місяців"),
    }
}

/// A part of the benefit in one month of the leave.
#[derive(Debug, Clone, PartialEq)]
pub struct MaternityPart {
    pub action: Period,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub days: u32,
    pub amount: Amount,
}

/// Splits the benefit by month: each month gets `daily × days`, and the last one the rest. `daily`
/// is the unrounded daily average (Порядок № 1266), so the total is rounded once.
pub fn parts(start: NaiveDate, end: NaiveDate, daily: Decimal) -> (Amount, Vec<MaternityPart>) {
    let months = split_by_month(start, end);
    let total = rules::average_pay_exact(daily, i64::from(calendar_days(start, end)), dec!(100));
    let days: Vec<u32> = months
        .iter()
        .map(|(_, f, t)| calendar_days(*f, *t))
        .collect();
    let amounts = rules::split_by_days(total, daily, &days);
    let out = months
        .into_iter()
        .zip(days)
        .zip(amounts)
        .map(|(((action, from, to), days), amount)| MaternityPart {
            action,
            from,
            to,
            days,
            amount,
        })
        .collect();
    (total, out)
}

/// Applies the calendar month cap ([`MonthCap`]) to the parts: each part is `min(pay(days), cap)`,
/// where `pay` is the benefit for the days at the unrounded daily average, and the total is their
/// sum. `None` if no month reaches the cap: the parts then stay as [`parts`] gives them (the total
/// rounded once, the last part the rest).
pub fn capped_parts(
    list: &[MaternityPart],
    pay: impl Fn(u32) -> Amount,
    cap: Amount,
) -> Option<(Amount, Vec<MaternityPart>)> {
    let by_days: Vec<Amount> = list.iter().map(|p| pay(p.days)).collect();
    if !by_days.iter().any(|a| *a > cap) {
        return None;
    }
    let out: Vec<MaternityPart> = list
        .iter()
        .zip(by_days)
        .map(|(p, a)| MaternityPart {
            amount: a.min_of(cap),
            ..p.clone()
        })
        .collect();
    let total = out.iter().map(|p| p.amount).sum();
    Some((total, out))
}

/// The day of a leave's insured event: its own start, or for a prolongation the start of the first
/// document, since it is one insured event.
fn leave_event(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    start: NaiveDate,
) -> Result<NaiveDate> {
    let f = MaternityLeaveHeader::F;
    if let Some(first) = doc.header.read(f.extends)?
        && let Some(d) = ctx.document_opt(&first.id())?
        && let Some(first_start) = d.header.read(f.start_date)?
    {
        return Ok(first_start);
    }
    Ok(start)
}

/// The daily average of a leave: its own, or for a prolongation that of the first document, since
/// it is one insured event. The payment is computed from the unrounded average. For a prolongation
/// this is the first document's average recomputed on its first day, if that still gives the stored
/// kopeck value; otherwise it is the stored value.
enum LeaveAverage {
    Own(Average),
    First {
        /// The first document's average recomputed, if it gives the stored value.
        avg: Option<Average>,
        daily: Amount,
        doc: DocRef,
    },
}

impl LeaveAverage {
    /// The unrounded daily average the benefit is computed from.
    fn exact(&self) -> Decimal {
        match self {
            LeaveAverage::Own(avg) => avg.daily_exact(),
            LeaveAverage::First { avg: Some(avg), .. } => avg.daily_exact(),
            LeaveAverage::First { daily, .. } => daily.decimal(),
        }
    }

    /// The daily average to the kopeck (`avgDaily`).
    fn daily(&self) -> Amount {
        match self {
            LeaveAverage::Own(avg) => avg.daily,
            LeaveAverage::First { daily, .. } => *daily,
        }
    }

    /// The daily average in a benefit calculation: the nested `average`, or the field of the first
    /// document for a prolongation whose first average cannot be reproduced.
    fn average_t(&self, c: &mut Calc) -> Val {
        match self {
            LeaveAverage::Own(avg) => avg.child_t(c),
            LeaveAverage::First { avg, daily, doc } => {
                let v = match avg {
                    Some(avg) => avg.child_t(c),
                    None => c.operand("average", daily.decimal(), Unit::MoneyExact, || {
                        Source::document_field(doc.clone(), "avgDaily")
                    }),
                };
                let (daily, number) = (*daily, doc.number.clone());
                c.note(|| {
                    Reason::new(r::MATERNITY_FIRST_DOCUMENT)
                        .param("daily", daily)
                        .param("number", Value::text(number))
                });
                v
            }
        }
    }

    /// The trace of `avgDaily`: the average of Порядок № 1266 to the kopeck; none for a
    /// prolongation (the value of the first document).
    fn shown_trace(&self) -> Option<Trace> {
        match self {
            LeaveAverage::Own(avg) => avg.shown_trace(),
            LeaveAverage::First { .. } => None,
        }
    }

    /// The note of the average: the explanation of the average itself, or, for a prolongation, a
    /// text with the average and the number of the first document from the trace of the benefit
    /// (`trace`).
    fn note(&self, trace: Option<&Trace>) -> String {
        match self {
            LeaveAverage::Own(avg) => avg.explain(),
            LeaveAverage::First { .. } => {
                let reason = trace.and_then(|t| t.reason(r::MATERNITY_FIRST_DOCUMENT));
                let daily = reason
                    .and_then(|r| r.get("daily"))
                    .and_then(|v| v.decimal())
                    .map(Amount::new)
                    // saturate: an optional value that was not entered means none (0 / empty), as
                    // the form shows it
                    .unwrap_or(self.daily());
                let number = reason
                    .and_then(|r| r.get("number"))
                    .map(ToString::to_string)
                    // saturate: an optional value that was not entered means none (0 / empty), as
                    // the form shows it
                    .unwrap_or_default();
                format!(
                    "Середньоденна {} — з документа {number} (продовження того самого страхового випадку, середня не перераховується)",
                    crate::domain::text::fmt_amount(daily)
                )
            }
        }
    }
}

/// The benefit and its parts by month, with traces (rule `payroll.maternity_benefit`): the total
/// `average × days` is rounded once, the parts are `round2(average × days of the month)` and the
/// last one is the rest ([`rules::average::split_by_days_t`]). With the cap of a calendar month
/// (`cap`, [`capped_parts`]) every part is `min(round2(average × days), cap)` and the total is
/// their sum. `subject` selects the value: `None` the total, `Some(i)` the part `i`.
fn benefit_t(
    c: &mut Calc,
    avg: &LeaveAverage,
    days: i64,
    parts: &[u32],
    subject: Option<usize>,
    cap: Option<&MonthCap>,
) -> Val {
    let a = avg.average_t(c);
    if let Some(cap) = cap {
        let hundred = c.operand("percent", dec!(100), Unit::Percent, Source::Constant);
        let part_t = |c: &mut Calc, k: usize, d: u32| {
            let n = c.days("days", i64::from(d), move || {
                Source::field(format!("parts/{k}/days"))
            });
            let v = rules::average_pay_t(c, &a, &n, &hundred);
            cap.apply_t(c, &v)
        };
        return match subject {
            Some(i) => match parts.get(i) {
                Some(d) => part_t(c, i, *d),
                None => c.amount("total", Amount::ZERO, Source::Constant),
            },
            None => {
                let all: Vec<Val> = parts
                    .iter()
                    .enumerate()
                    .map(|(k, d)| part_t(c, k, *d))
                    .collect();
                let sum = c.sum(&all);
                c.as_unit(sum, Unit::Money)
            }
        };
    }
    let n = c.days("days", days, || Source::field("days"));
    let hundred = c.operand("percent", dec!(100), Unit::Percent, Source::Constant);
    let total = rules::average_pay_t(c, &a, &n, &hundred);
    let Some(i) = subject else {
        return total;
    };
    let part_days: Vec<Val> = parts
        .iter()
        .enumerate()
        .map(|(k, d)| {
            c.days("days", i64::from(*d), move || {
                Source::field(format!("parts/{k}/days"))
            })
        })
        .collect();
    let list = rules::average::split_by_days_t(c, &total, &a, &part_days);
    if i + 1 == parts.len() && parts.len() > 1 {
        let t = total.amount();
        c.note(|| Reason::new(r::MATERNITY_LAST_PART_REST).param("total", t));
    }
    // saturate: an optional value that was not entered means none (0 / empty), as
    // the form shows it
    list.into_iter().nth(i).unwrap_or(total)
}

/// The daily average of a leave: of the first document for a prolongation ([`LeaveAverage`]).
fn leave_average(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    inputs: &AverageInputs<'_>,
    start: NaiveDate,
) -> Result<LeaveAverage> {
    let f = MaternityLeaveHeader::F;
    if let Some(first) = doc.header.read(f.extends)?
        && let Some(d) = ctx.document_opt(&first.id())?
    {
        // saturate: a field of the document or its row: a blank or malformed value reads as not
        // entered; the typed check of the document reports a malformed one
        let daily = d.header.read(f.avg_daily)?.unwrap_or_default();
        let avg = match d.header.read(f.start_date)? {
            Some(first_start) => Some(
                inputs
                    .order_1266_maternity(
                        ctx,
                        first_start,
                        d.header.read(f.short_tenure)?.is_some_and(|b| b),
                    )?
                    .preliminary(),
            )
            .filter(|avg| avg.daily == daily),
            None => None,
        };
        return Ok(LeaveAverage::First {
            avg,
            daily,
            doc: DocRef::new(d.id, d.doc_type.clone(), d.number.clone(), d.date),
        });
    }
    // The gaps are the warnings of the document and its refusal to post.
    Ok(LeaveAverage::Own(
        own_average(ctx, doc, inputs, start)?.preliminary(),
    ))
}

/// The average on the first day of a leave that is not a prolongation, with the gaps in its base
/// period: Порядок № 1266 for the maternity benefit.
fn own_average(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    inputs: &AverageInputs<'_>,
    start: NaiveDate,
) -> Result<AverageResult> {
    let short_tenure = doc
        .header
        .read(MaternityLeaveHeader::F.short_tenure)?
        .is_some_and(|b| b);
    inputs.order_1266_maternity(ctx, start, short_tenure)
}

/// Warnings on `avgDaily` about the base period of the average of a leave that is not a
/// prolongation: its gaps and employment of less than a calendar month. The open document and the
/// stamp of its fill report the same ones.
fn base_warnings(
    ctx: &dyn engine::BoundedReads,
    result: &AverageResult,
    hired: Option<NaiveDate>,
    start: NaiveDate,
    date: NaiveDate,
) -> Result<Vec<FieldError>> {
    let field = MaternityLeaveHeader::F.avg_daily.name();
    let mut w = result.gap_warnings(field);
    if let Some(hired) = hired {
        w.push(
            Notice::on(
                PayrollNotice::EmployedUnderAMonth,
                FieldError::new(
                    field,
                    crate::payroll::documents::sick_leave::under_a_month_text(
                        ctx, hired, start, date, true,
                    )?,
                ),
            )
            .into_field_error(),
        );
    }
    Ok(w)
}

/// What the calculation stamp keeps about the average of a leave that is not a prolongation: the
/// fingerprint of its base and the warnings about its gaps ([`base_warnings`]). A prolongation has
/// none.
struct Based {
    prints: Vec<serde_json::Value>,
    warnings: Vec<FieldError>,
    refusal: Option<FieldError>,
}

/// Why a leave that is not a prolongation is not posted: less than a calendar month of employment
/// (the benefit is not assigned), or a month of its base period that was worked but is not accrued
/// yet.
fn refusal(
    ctx: &dyn engine::BoundedReads,
    result: &AverageResult,
    hired: Option<NaiveDate>,
    start: NaiveDate,
    date: NaiveDate,
) -> Result<Option<FieldError>> {
    let field = MaternityLeaveHeader::F.avg_daily.name();
    if let Some(hired) = hired {
        return Ok(Some(FieldError::new(
            field,
            crate::payroll::documents::sick_leave::under_a_month_text(
                ctx, hired, start, date, true,
            )?,
        )));
    }
    Ok(
        crate::payroll::documents::sick_leave::unaccrued_base_error(ctx, date, result, true)?
            .map(|text| FieldError::new(field, text)),
    )
}

/// Fills the document: the days, the end, the daily average, the benefit and its parts by month.
/// Returns the warnings of the benefit (the reasons with tone «warning» in the explanation of the
/// amount, [`crate::payroll::calc::average::pfu_daily_rounded`], the same rule as for the sick pay)
/// and what the calculation stamp keeps of the average ([`Based`]; `None` if nothing was computed,
/// or for a prolongation).
fn fill_benefit(
    ctx: &dyn engine::BoundedReads,
    doc: &mut Document,
) -> Result<(Vec<Reason>, Option<Based>)> {
    let f = MaternityLeaveHeader::F;
    doc.header.unset(f.end_date);
    doc.header.unset(f.avg_daily);
    doc.header.unset(f.amount);
    doc.header.unset(f.calculation);
    doc.tables.insert(PARTS.name().into(), Vec::new());
    let Some(start) = doc.header.read(f.start_date)? else {
        return Ok((Vec::new(), None));
    };
    // A blank duration counts as the normal one (the field has its default).
    let duration = doc
        .header
        .read(f.duration)?
        // saturate: the default choice of the field when it is not set (the default of its declaration)
        .unwrap_or(MaternityDuration::Normal);
    let days = if duration == MaternityDuration::Prolongation {
        doc.header
            .read(f.days)?
            // saturate: an optional value that was not entered means none (0 / empty), as
            // the form shows it
            .map_or(0, DayCount::get)
    } else if duration == MaternityDuration::Adoption {
        // ч. 2 ст. 18 Закону № 1105-XIV: the leave runs from the day of the adoption to the end of
        // the days counted from the birth. Without a birth or an adoption date there is nothing to
        // compute (the invariants name the fields).
        let birth = doc.header.read(f.child_birth_date)?;
        let adoption = doc.header.read(f.adoption_date)?;
        let children = doc.header.read(f.children_count)?;
        let (Some(birth), Some(adoption), Some(children)) = (birth, adoption, children) else {
            return Ok((Vec::new(), None));
        };
        let terms = adoption_terms(ctx, birth, adoption, children)?;
        let d = if terms.end < start {
            0
        } else {
            i64::from(calendar_days(start, terms.end))
        };
        doc.header.write(f.days, DayCount::new(d));
        d
    } else {
        let d = duration_days(ctx, duration, start)?;
        doc.header.write(f.days, DayCount::new(d));
        d
    };
    if days <= 0 {
        return Ok((Vec::new(), None));
    }
    let end = kernel::dates::add_days(start, days - 1);
    doc.header.write(f.end_date, end);
    let Some(emp) = load_employee_opt(ctx, doc)? else {
        return Ok((Vec::new(), None));
    };
    // Reads the history once: the average and, unless this is a prolongation, the gaps in its base
    // period and the fingerprint of the base (the calculation stamp).
    let prolongation = doc.header.read(f.extends)?.is_some();
    let date = doc.date;
    let (avg, based) = preview_inputs(ctx, doc, &emp, |i| {
        if prolongation {
            return Ok((leave_average(ctx, doc, i, start)?, None));
        }
        let result = own_average(ctx, doc, i, start)?;
        let hired = i.under_a_month(start);
        let based = Based {
            prints: i.base_print(result.average())?.into_iter().collect(),
            warnings: base_warnings(ctx, &result, hired, start, date)?,
            refusal: refusal(ctx, &result, hired, start, date)?,
        };
        Ok((LeaveAverage::Own(result.preliminary()), Some(based)))
    })?;
    let (mut total, mut list) = parts(start, end, avg.exact());
    // ч. 2 ст. 19 Закону № 1105-XIV: the benefit «у розрахунку на місяць» may not exceed the
    // maximum ESV base. The cap is applied if some month reaches it.
    let mut cap = benefit_month_cap(ctx, leave_event(ctx, doc, start)?)?;
    match cap.as_ref().and_then(|cap| {
        capped_parts(
            &list,
            |d| rules::average_pay_exact(avg.exact(), i64::from(d), dec!(100)),
            cap.amount(),
        )
    }) {
        Some((t, l)) => (total, list) = (t, l),
        None => cap = None,
    }
    let days_of: Vec<u32> = list.iter().map(|p| p.days).collect();
    // The total with its trace (the note is written from it).
    let mut c = Calc::on();
    let total_v = benefit_t(&mut c, &avg, days, &days_of, None, cap.as_ref());
    debug_assert_eq!(total_v.amount(), total);
    // The total is one product of the unrounded daily average (within its floor or cap of the day)
    // and all the days, although the Pension Fund may round the daily payment first. That gives a
    // warning, but not under the cap of a calendar month, which has its own reason.
    let warnings: Vec<Reason> = if cap.is_none() {
        crate::payroll::calc::average::pfu_daily_rounded(
            kernel::Exact::new(avg.exact()),
            avg.daily(),
            kernel::Percent::HUNDRED,
            days,
            total,
        )
        .into_iter()
        .collect()
    } else {
        Vec::new()
    };
    for w in &warnings {
        let w = w.clone();
        c.note(move || w);
    }
    let trace = c.finish(rule::MATERNITY_BENEFIT, &total_v);
    let note = avg.note(trace.as_ref());
    let daily = avg.daily();
    let pf = MaternityPartLine::F;
    let rows = list
        .iter()
        .map(|p| {
            let mut r = Row::new();
            r.write(pf.action_period, p.action);
            r.write(pf.date_from, p.from);
            r.write(pf.date_to, p.to);
            r.write(pf.days, DayCount::new(i64::from(p.days)));
            r.write(pf.amount, p.amount);
            r
        })
        .collect();
    doc.tables.insert(PARTS.name().into(), rows);
    doc.header.write(f.avg_daily, daily);
    doc.header.write(f.amount, total);
    doc.header.write(
        f.calculation,
        format!(
            "{note}; {} × {days} дн. = {}",
            // Shows the unrounded daily average, so that the product gives the amount (e.g.
            // «284,067017… × 126 дн.», not «284,07 × 126 дн.» = 35 792,82).
            crate::domain::text::fmt_exact(avg.exact()),
            crate::domain::text::fmt_amount(total)
        ),
    );
    let ex = ctx.explain();
    if ex.is_on() {
        ex.put(|| Subject::field(f.amount.name()), trace);
        for i in 0..list.len() {
            let mut c = Calc::on();
            let v = benefit_t(&mut c, &avg, days, &days_of, Some(i), cap.as_ref());
            ex.put(
                || Subject::cell(PARTS.name(), i, pf.amount.name()),
                c.finish(rule::MATERNITY_BENEFIT, &v),
            );
        }
        ex.put(|| Subject::field(f.avg_daily.name()), avg.shown_trace());
    }
    doc.totals.write(MaternityTotals::F.total, total);
    Ok((warnings, based))
}

/// The benefit warnings on the `amount` field, as its explanation gives them (the same rule as for
/// the sick pay): computed again from the current data, the way the fill computes them.
fn benefit_warnings(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Notice>> {
    let mut fresh = doc.clone();
    let (warnings, _) = fill_benefit(ctx, &mut fresh)?;
    benefit_notices(ctx, &warnings)
}

/// The benefit warnings as notices on `amount`, as its explanation gives them.
fn benefit_notices(ctx: &dyn engine::BoundedReads, warnings: &[Reason]) -> Result<Vec<Notice>> {
    let rule = ctx.app().calc_rule(rule::MATERNITY_BENEFIT);
    warnings
        .iter()
        .map(|w| {
            Ok(Notice::on(
                PayrollNotice::of_benefit_reason(w.code())?,
                FieldError::new(
                    MaternityLeaveHeader::F.amount.name(),
                    engine::explain::text::reason_text(w, rule),
                ),
            ))
        })
        .collect()
}

/// The fill of the form ([`DocumentType::fill`]) and the computation the check of a document paid
/// by an average repeats (`average_check`, `payroll.average_up_to_date`): one body over the
/// bounded reads.
pub(crate) fn compute(ctx: &dyn engine::BoundedReads, doc: &mut Document) -> Result<()> {
    match fill_benefit(ctx, doc)? {
        // The last write: the stamp is of the document filled.
        (warnings, Some(based)) => average_stamp::put(
            doc,
            based.prints,
            CalcWarnings {
                base: based.warnings,
                sums: benefit_notices(ctx, &warnings)?
                    .into_iter()
                    .map(Notice::into_field_error)
                    .collect(),
                refusal: based.refusal,
            },
        ),
        (_, None) => {
            average_stamp::clear(doc);
            Ok(())
        }
    }
}

/// «Відпустка у зв'язку з вагітністю та пологами».
pub struct MaternityLeaveType;

impl DocumentType for MaternityLeaveType {
    fn meta(&self) -> DocumentTypeMeta {
        let f = MaternityLeaveHeader::F;
        DocumentTypeMeta::of(
            doc_types::MATERNITY_LEAVE,
            "Відпустка у зв'язку з вагітністю та пологами",
            "Відпустки у зв'язку з вагітністю та пологами",
        )
        .total_labels(&[engine::meta::total_labels::TOTAL])
        .number_prefix("ДВ-")
        .printable()
        .header_of::<MaternityLeaveHeader>()
        // Groups: the employee and the duration are the leave itself. The adoption (guardianship)
        // of a child up to 2 months (ч. 2 ст. 18 Закону № 1105-XIV) is a basis of the benefit too.
        .facet(
            "Підстава",
            &[
                f.certificate.name(),
                f.extends.name(),
                f.child_birth_date.name(),
                f.adoption_date.name(),
                f.children_count.name(),
            ],
        )
        .facet(
            "Строки",
            &[f.start_date.name(), f.days.name(), f.end_date.name()],
        )
        .facet(
            "Сума",
            &[
                f.tenure_months12.name(),
                f.short_tenure.name(),
                f.avg_daily.name(),
                f.amount.name(),
                f.calculation.name(),
            ],
        )
        .facet(
            "Заява до ПФУ",
            &[
                f.commission_date.name(),
                f.application_date.name(),
                f.application_number.name(),
                f.funds_date.name(),
                f.payment_notice_date.name(),
            ],
        )
        .tables_of::<MaternityLeaveTables>()
    }

    fn new_draft(
        &self,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        _b: Option<&Document>,
    ) -> Result<()> {
        doc.header
            .write(MaternityLeaveHeader::F.start_date, doc.date);
        Ok(())
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        compute(ctx, doc)
    }

    /// Warnings about the leave itself, from bounded reads (the average is checked in
    /// [`Self::check_books`]). A prolongation takes the average of the first document.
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
        let f = MaternityLeaveHeader::F;
        if doc.header.read(f.start_date)?.is_none() {
            return Ok(());
        }
        // A prolongation takes the average of the first document.
        if doc.header.read(f.extends)?.is_some() {
            return Ok(());
        }
        out.notices(crate::payroll::documents::sick_leave::short_tenure_warning(
            doc,
        )?);
        Ok(())
    }

    /// The average reads the accruals of the base period (other documents), so these are checks of
    /// the posting, not of the form. Before the write, the document is not posted if there is less
    /// than a calendar month of employment or a month of the base period not accrued yet. After the
    /// write of a person's posting, it gives the gaps of the base period, the warnings of the
    /// benefit and «Розрахунок застарів». A fill stamp that still holds gives them without reading
    /// the base period again ([`average_stamp`]).
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != Phase::Commit {
            return Ok(());
        }
        let f = MaternityLeaveHeader::F;
        let Some(start) = doc.header.read(f.start_date)? else {
            return Ok(());
        };
        // The fields of a posted document were checked before the posting.
        if doc.header.read(f.extends)?.is_some() {
            return Ok(());
        }
        let short_tenure = doc.header.read(f.short_tenure)?.is_some_and(|b| b);
        let stamped = average_stamp::stamped(doc, |p| stamp_stands(ctx, doc, p))?;
        if !out.shows_warnings() {
            let refused = match stamped {
                Some(w) => w.refusal,
                None => {
                    let Some(emp) = load_employee_opt(ctx, doc)? else {
                        return Ok(());
                    };
                    let (result, hired) = preview_inputs(ctx, doc, &emp, |i| {
                        Ok((
                            i.order_1266_maternity(ctx, start, short_tenure)?,
                            i.under_a_month(start),
                        ))
                    })?;
                    refusal(ctx, &result, hired, start, doc.date)?
                }
            };
            if let Some(e) = refused {
                out.error(e);
            }
            return Ok(());
        }
        // If the fill stamp still holds, its warnings are used as the notices of the catalogue.
        match stamped.and_then(|w| PayrollNotice::of_messages(&[w.base, w.sums].concat())) {
            Some(notices) => {
                out.notices(notices);
            }
            None => {
                out.notices(crate::payroll::PayrollNotice::kept(average_gap_warning(
                    ctx,
                    doc,
                    f.avg_daily.name(),
                    |i| {
                        let result = i.order_1266_maternity(ctx, start, short_tenure)?;
                        base_warnings(ctx, &result, i.under_a_month(start), start, doc.date)
                    },
                )?)?);
                out.notices(benefit_warnings(ctx, doc)?);
            }
        }
        Ok(())
    }

    /// No movements: the monthly payroll of the month the leave starts accrues the benefit
    /// ([`payroll_rows`]).
    fn post(&self, _ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
        Ok(MovementSet::new())
    }
}

/// Monthly payroll rows of month `p` for the maternity leaves of an employee that start in it: the
/// parts of the benefit by the months of the leave, as the document calculated them (the last month
/// takes the rest). The kind «Допомога у зв'язку з вагітністю та пологами» posts Дт 378 (ПФУ) Кт
/// 663; its ESV goes to the months of the leave (Інструкція № 449, розд. IV п. 2 пп. 2: «за кожен
/// місяць окремо»).
pub fn payroll_rows(env: &Env<'_>, emp: &Employee, p: Period) -> Result<Vec<AccrualRow>> {
    Ok(payroll_rows_t(env, emp, p, false)?
        .into_iter()
        .map(|(row, _)| row)
        .collect())
}

/// [`payroll_rows`] with, when `on`, the traces of every row's values (rule
/// `payroll.maternity_benefit`) for the explanation of the fill (`DocumentType::explain_filled`,
/// origin `FILL`): the amount is the month's part in the leave document (`parts/<k>/amount`,
/// explained by that document), the days are its days, the daily average is its `avgDaily`, and the
/// percent is 100 (ст. 18 ч. 1 Закону № 1105-XIV).
pub fn payroll_rows_t(
    env: &Env<'_>,
    emp: &Employee,
    p: Period,
    on: bool,
) -> Result<Vec<(AccrualRow, crate::payroll::calc::salary::RowTraces)>> {
    let kind = env.kinds.by_code(kind_codes::MATERNITY)?;
    let mut out = Vec::new();
    for a in env
        .absences(&emp.id)?
        .of(&emp.id)
        .filter(|a| a.kind == AbsenceKind::Maternity && p.contains(a.from))
    {
        let doc = env.ctx.document(&a.doc)?;
        let f = MaternityLeaveHeader::F;
        let pf = MaternityPartLine::F;
        // saturate: a field of the document or its row: a blank or malformed value reads as not
        // entered; the typed check of the document reports a malformed one
        let daily = doc.header.read(f.avg_daily)?.unwrap_or_default();
        for (k, part) in doc.table_draft(PARTS).strict()?.into_iter().enumerate() {
            let (Some(action), Some(from), Some(to)) =
                (part.action_period, part.date_from, part.date_to)
            else {
                continue;
            };
            // saturate: an optional value that was not entered means none (0 / empty), as
            // the form shows it
            let amount = part.amount.unwrap_or_default();
            if amount.is_zero() {
                continue;
            }
            let doc_ref =
                || DocRef::new(doc.id, doc.doc_type.clone(), doc.number.clone(), doc.date);
            let mut c = crate::payroll::calc::salary::calc_of(on);
            let v = c.amount("part", amount, || {
                Source::document_field(
                    doc_ref(),
                    format!("{}/{k}/{}", PARTS.name(), pf.amount.name()),
                )
            });
            let mut row = AccrualRow::new(emp.reference(), kind.reference(), action, v.amount());
            row.from = Some(from);
            row.to = Some(to);
            // saturate: an optional value that was not entered means none (0 / empty), as
            // the form shows it
            row.days = part.days.map_or(0, DayCount::get);
            row.base = Some(daily);
            row.percent = Some(Percent::new(dec!(100)));
            row.source = Some(a.doc);
            row.note = format!(
                "Допомога по вагітності та пологах {} ({}–{}), коштом ПФУ: {}",
                doc.number,
                fmt_date(a.from),
                fmt_date(a.to),
                // saturate: text for the user: a missing value shows as empty text
                doc.header.read(f.calculation)?.unwrap_or_default()
            );
            let mut traces: crate::payroll::calc::salary::RowTraces = c
                .finish(rule::MATERNITY_BENEFIT, &v)
                .map(|t| ("amount", t))
                .into_iter()
                .collect();
            if on {
                let mut d = Calc::on();
                let n = d.days(
                    "days",
                    row.days,
                    Source::document_field(
                        doc_ref(),
                        format!("{}/{k}/{}", PARTS.name(), pf.days.name()),
                    ),
                );
                traces.extend(d.finish(rule::MATERNITY_BENEFIT, &n).map(|t| ("days", t)));
                let mut d = Calc::on();
                let a = d.operand(
                    "average",
                    daily.decimal(),
                    Unit::MoneyExact,
                    Source::document_field(doc_ref(), f.avg_daily.name()),
                );
                traces.extend(d.finish(rule::MATERNITY_BENEFIT, &a).map(|t| ("base", t)));
                let mut d = Calc::on();
                let pc = d.operand("percent", dec!(100), Unit::Percent, Source::Constant);
                traces.extend(
                    d.finish(rule::MATERNITY_BENEFIT, &pc)
                        .map(|t| ("percent", t)),
                );
            }
            out.push((row, traces));
        }
    }
    Ok(out)
}

/// Invariants of the maternity leave (`engine::typed::DocInvariants`): the insurance tenure; a
/// prolongation names the first document and its days; the first document is of the same employee
/// and the prolongation starts the day after it ends; the absence is checked against the employment
/// and the other absences. The leave and its first document are read as drafts: a malformed value
/// in a field read strictly is reported as that field's error and stops the document's own checks.
impl DocInvariants for MaternityLeave {
    type Reading = DocDraft<MaternityLeave>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        // The tenure fields are those of the sick leave (`check_tenure` reads the document).
        crate::payroll::documents::sick_leave::check_tenure(&doc.doc, errors)?;
        let (f, h) = (MaternityLeaveHeader::F, &doc.header);
        doc.strict_fields(&[f.extends.erased()], &[])?;
        if h.duration == Some(MaternityDuration::Prolongation) {
            doc.strict_fields(&[f.days.erased()], &[])?;
            if h.extends.is_none() {
                errors.push(f.extends.error(
                    "Для продовження вкажіть перший документ того самого страхового випадку",
                ));
            }
            if h.days.is_none_or(|d| !d.is_positive()) {
                errors.push(
                    f.days
                        .error("Для продовження вкажіть кількість календарних днів за ЕЛН"),
                );
            }
        }
        if let Some(first) = h.extends
            && let Some(d) = ctx.document_opt(&first.id())?
        {
            let first = engine::typed::draft_of::<MaternityLeave>(d);
            first.strict_fields(&[f.employee.erased()], &[])?;
            doc.strict_fields(&[f.employee.erased()], &[])?;
            if first.header.employee != h.employee {
                errors.push(
                    f.extends
                        .error("Документ, що продовжується, оформлено на іншу працівницю"),
                );
            }
            first.strict_fields(&[f.end_date.erased()], &[])?;
            doc.strict_fields(&[f.start_date.erased()], &[])?;
            if let (Some(end), Some(start)) = (first.header.end_date, h.start_date)
                && end.succ_opt() != Some(start)
            {
                errors.push(f.start_date.error(format!(
                    "Продовження починається наступного дня після закінчення першої частини ({})",
                    // saturate: calendar arithmetic on a date the program accepts
                    // (kernel::MIN_YEAR…MAX_YEAR) cannot fail; the fallback is never taken
                    fmt_date(end.succ_opt().unwrap_or(end))
                )));
            }
        }
        if h.duration == Some(MaternityDuration::Adoption) {
            check_adoption(ctx, doc, errors)?;
        }
        check_absence(ctx, &doc.doc, errors, false)
    }
}

/// Checks the benefit of an adoption (ч. 2 ст. 18 Закону № 1105-XIV): the birth and the adoption
/// are given, the adoption is within the window of months from the birth, the leave starts on the
/// day of the adoption and the days counted from the birth have not run out.
fn check_adoption(
    ctx: &dyn engine::BoundedReads,
    doc: &DocDraft<MaternityLeave>,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let (f, h) = (MaternityLeaveHeader::F, &doc.header);
    doc.strict_fields(
        &[
            f.child_birth_date.erased(),
            f.adoption_date.erased(),
            f.children_count.erased(),
            f.start_date.erased(),
        ],
        &[],
    )?;
    let (Some(birth), Some(adoption)) = (h.child_birth_date, h.adoption_date) else {
        if h.child_birth_date.is_none() {
            errors.push(f.child_birth_date.error(
                "Для усиновлення (опіки) вкажіть дату народження дитини за свідоцтвом про народження",
            ));
        }
        if h.adoption_date.is_none() {
            errors
                .push(f.adoption_date.error(
                    "Для усиновлення (опіки) вкажіть дату усиновлення (встановлення опіки)",
                ));
        }
        return Ok(());
    };
    let Some(children) = h.children_count else {
        errors.push(
            f.children_count
                .error("Для усиновлення (опіки) вкажіть кількість усиновлених дітей"),
        );
        return Ok(());
    };
    if children < 1 {
        errors.push(
            f.children_count
                .error("Кількість усиновлених дітей — щонайменше одна"),
        );
        return Ok(());
    }
    if adoption < birth {
        errors.push(
            f.adoption_date
                .error("Дата усиновлення (встановлення опіки) раніша за дату народження дитини"),
        );
        return Ok(());
    }
    let terms = adoption_terms(ctx, birth, adoption, children)?;
    if adoption > terms.window_end {
        errors.push(f.adoption_date.error(format!(
            "Допомога усиновлювачу виплачується, якщо дитину усиновлено (встановлено опіку) протягом {} з дня народження — до {} включно (ч. 2 ст. 18 Закону № 1105-XIV); дата усиновлення {}",
            months_genitive(terms.window_months),
            fmt_date(terms.window_end),
            fmt_date(adoption)
        )));
    } else if adoption > terms.end {
        errors.push(f.adoption_date.error(format!(
            "{} календарних днів від дня народження дитини ({}) скінчилися {}: допомоги за ч. 2 ст. 18 Закону № 1105-XIV немає",
            terms.days,
            fmt_date(birth),
            fmt_date(terms.end)
        )));
    }
    if let Some(start) = h.start_date
        && start != adoption
    {
        errors.push(f.start_date.error(format!(
            "Допомога усиновлювачу — з дня усиновлення (встановлення опіки): дата початку {}",
            fmt_date(adoption)
        )));
    }
    Ok(())
}

/// Registers the document type and its print forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(MaternityLeaveType)
        .place("hr", 55)
        .print(print::maternity_calc::MaternityCalc)
        .typed::<MaternityLeave>()
        .invariants();
    m.contribute::<engine::access::Grants>(MATERNITY_LEAVE_TO_PAYROLL_ACCOUNTANT);
}

/// «Відпустка у зв'язку з вагітністю та пологами» is listed in «Кадри», but the payroll accountant
/// enters it with the sick leaves, as in BAS, so the role «Бухгалтер із зарплати» creates, posts
/// and prints it (by design).
const MATERNITY_LEAVE_TO_PAYROLL_ACCOUNTANT: engine::access::Grant =
    engine::access::Grant::into_role(
        engine::access::roles::PAYROLL_ACCOUNTANT,
        &[engine::access::Part::doc::<MaternityLeave>(
            engine::access::Level::Work,
        )],
    );

/// Whether the fingerprints in the document's stamp still match the employee's current data
/// ([`AverageInputs::stands`], over the history the document reads, [`history_bound`]).
fn stamp_stands(
    ctx: &dyn PostingReads,
    doc: &Document,
    prints: &[serde_json::Value],
) -> Result<bool> {
    match doc.header.read(MaternityLeaveHeader::F.employee)? {
        Some(e) => AverageInputs::stands(
            ctx,
            &doc.org,
            e,
            history_bound(doc),
            Some(AnyDocRef(doc.id)),
            prints,
        ),
        None => Ok(false),
    }
}
