//! The «Зарплата» indicators for wage payment deadlines (plan «Робоче місце ділянки»):
//!
//! * **«Зарплату не нараховано»** (Зп-1): a past month of the year with employees but no posted
//!   «Нарахування зарплати» (the months of the closing rule `payroll.month_accrued`, counted as of
//!   today). From the 1st of the next month it is a warning with the latest payment day (ч. 1, 2
//!   ст. 115 КЗпП: seven days after the month; if that is a day off, the day before), and after
//!   that day an error.
//! * **«Зарплату не виплачено вчасно»** (Зп-2): the unpaid salary for a month and for the first
//!   half of a month whose latest day has passed (the 7th of the next month; the 22nd of the month
//!   itself): the number of persons and the amount, an error. A payment pays the earliest deadline
//!   first.
//! * **«Відпустку не оплачено»** (Зп-6; «оплата відпустки», not «відпускні», in the names, per the
//!   dictionary of terms): vacation pay unpaid after its latest day (the day before the start, or
//!   the working day before it if that is a day off; ч. 1, 2 ст. 115 КЗпП), or with that day within
//!   the panel's horizon: «до початку відпустки, якщо інше не передбачено законодавством, трудовим
//!   або колективним договором» (ч. 1 ст. 21 Закону «Про відпустки», ч. 5 ст. 115 КЗпП). Always a
//!   warning, because the program does not know another deadline set by a contract.
//!
//! The unpaid lots and their deadlines are those of the report «Строки виплати зарплати»
//! ([`crate::payroll::queries::pay_terms`]): the tile and the report read the same lots on the same
//! day. A tile names no person, only the number of persons and the amount.

use engine::Severity;
use engine::access::{Perm, ProcAction};
use engine::platform::api::target::Target;
use engine::prelude::*;
use engine::review::{ReviewCtx, SignalMeta, SignalScope, SignalSource, SignalValue};
use engine::sections::Section;

use super::signals::{capitalized, report};
use crate::domain::text::fmt_date;
use crate::hr::Calendar;
use crate::payroll::queries::pay_terms::{DueLot, Term, month_due, persons, unpaid_on};
use crate::payroll::reports::pay_terms::{PAY_TERMS, what};
use crate::payroll::rules::coverage::{accrued_months, staff};

/// The code of «Зарплату не нараховано».
pub const SALARY_NOT_ACCRUED: &str = "payroll.salary_not_accrued";
/// The code of «Зарплату не виплачено вчасно».
pub const SALARY_OVERDUE: &str = "payroll.salary_overdue";
/// The code of «Відпустку не оплачено».
pub const VACATION_PAY_UNPAID: &str = "payroll.vacation_pay_unpaid";

const CALCULATE: &str = "payroll.calculate";
const CALCULATE_SUBJECTS: &[Perm] = &[Perm::processor(CALCULATE, ProcAction::View)];
const PAY_TERMS_SUBJECTS: &[Perm] = &[Perm::report(PAY_TERMS)];

fn count_of(n: usize) -> u32 {
    // saturate: a line count is shown as is; it cannot exceed u32::MAX
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// A month without the payroll and its latest day of the payment.
type MonthDue = (Period, Date);

/// The unpaid lots of the organization of `scope` as of today ([`unpaid_on`]), read once per
/// `review.signal.list` call: «Зарплату не виплачено вчасно» and «Відпустку не оплачено» share them
/// (through the call memo; nothing is kept after the call).
fn unpaid(ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<std::rc::Rc<Vec<DueLot>>> {
    let key = format!("{SALARY_OVERDUE}:{}:{}", scope.org, scope.today);
    let shared: std::rc::Rc<std::result::Result<std::rc::Rc<Vec<DueLot>>, String>> =
        ctx.check().shared_typed(&key, || {
            unpaid_on(&ctx.read(), &scope.org, scope.today)
                .map(std::rc::Rc::new)
                .map_err(|e| e.to_string())
        });
    match shared.as_ref() {
        Ok(lots) => Ok(lots.clone()),
        Err(e) => Err(Error::internal(e.clone())),
    }
}

/// «Зарплату не нараховано» (Зп-1).
struct SalaryNotAccrued;

impl SignalSource for SalaryNotAccrued {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            SALARY_NOT_ACCRUED,
            "Зарплату не нараховано",
            "Минулі місяці цього року, у яких працюють працівники, без проведеного документа \
             «Нарахування зарплати»: зарплату за місяць виплачують не пізніше семи днів після \
             його закінчення, а якщо цей день вихідний — напередодні (ч. 1, 2 ст. 115 КЗпП); після \
             цього дня — прострочено",
            CALCULATE_SUBJECTS,
        )
        .task("Нарахувати зарплату")
        .place(Section::Payroll, 20)
        .today()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        let last = Period::of(scope.today).prev();
        let mut first = last.year_start();
        if let Some(start) = engine::closing::accounting_start(&read, &scope.org)? {
            first = first.max(Period::of(start));
        }
        let accrued = accrued_months(&read, &scope.org, first, last)?;
        let cal = Calendar::load(&read)?;
        // (month, its latest day of the payment)
        let mut months: Vec<MonthDue> = Vec::new();
        // Reads the staff timelines once for all the months of the year.
        let staff = staff(&read, &scope.org)?;
        let mut p = first;
        while p <= last {
            if !accrued.contains(&p)
                && staff
                    .iter()
                    .any(|(_, tl)| tl.employed_any(p.first_day(), p.last_day()))
            {
                months.push((p, month_due(&read, &cal, p)?));
            }
            p = p.next();
        }
        let (late, due): (Vec<&MonthDue>, Vec<&MonthDue>) =
            months.iter().partition(|(_, d)| *d < scope.today);
        let names = |ms: &[&MonthDue]| {
            ms.iter()
                .map(|(p, _)| p.label_ua())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut parts = Vec::new();
        if let Some((_, d)) = late.first() {
            parts.push(format!(
                "строк виплати минув: {}, найдавніший — {}",
                names(&late),
                fmt_date(*d)
            ));
        }
        if let Some((_, d)) = due.first() {
            parts.push(format!(
                "{} — виплатіть не пізніше {}",
                names(&due),
                fmt_date(*d)
            ));
        }
        let severity = if late.is_empty() {
            Severity::Warning
        } else {
            Severity::Error
        };
        let mut v = SignalValue::new(
            count_of(months.len()),
            capitalized(parts.join("; ")),
            severity,
            // Opens the oldest month the tile counts, not the working period: the screen shows the
            // month the tile names first (the plan's rule: what the tile counts is what its target
            // shows).
            Target::Processor {
                code: CALCULATE.to_string(),
                period: months.first().map(|(p, _)| *p),
            },
        );
        if let Some((_, d)) = months.first() {
            v = v.date(*d).overdue(count_of(late.len()));
        }
        Ok(v)
    }
}

/// For the lots whose latest day has passed: the number of persons, the amount and the oldest day.
fn summary(lots: &[&DueLot]) -> (u32, Amount, Option<Date>) {
    let amount = lots.iter().map(|l| l.lot.debt).sum();
    (
        count_of(persons(lots)),
        amount,
        lots.iter().map(|l| l.due).min(),
    )
}

/// «Зарплату не виплачено вчасно» (Зп-2).
struct SalaryOverdue;

impl SignalSource for SalaryOverdue {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            SALARY_OVERDUE,
            "Зарплату не виплачено вчасно",
            "Працівники, яким не виплачено зарплату за місяць після 7-го числа наступного місяця \
             або зарплату за першу половину місяця після 22-го числа (з вихідного — напередодні; \
             ч. 1–3 ст. 115 КЗпП), і сума невиплаченого; виплата з названим місяцем спершу \
             погашає цей місяць, виплата без місяця — нарахування з найранішим граничним днем \
             виплати",
            PAY_TERMS_SUBJECTS,
        )
        .task("Виплатити зарплату")
        .place(Section::Payroll, 30)
        .today()
        // Reads the payroll settlement lots from the start, with all the accruals: 80–200 ms on a
        // large database (shared with its pair), above the 50 ms of a light signal.
        .heavy()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let all = unpaid(ctx, scope)?;
        let late: Vec<&DueLot> = all
            .iter()
            .filter(|l| matches!(l.term, Term::Month(_) | Term::FirstHalf(_)))
            .filter(|l| l.late_on(scope.today))
            .collect();
        let (count, amount, oldest) = summary(&late);
        let mut whats: Vec<String> = Vec::new();
        for l in &late {
            let w = what(l);
            if !whats.contains(&w) {
                whats.push(w);
            }
        }
        let text = match oldest {
            Some(d) => format!(
                "Найдавніший строк — {}: {}",
                fmt_date(d),
                whats.join("; ").to_lowercase()
            ),
            None => String::new(),
        };
        let mut v = SignalValue::new(
            count,
            text,
            Severity::Error,
            report(PAY_TERMS, &[("date", Value::from(scope.today.to_string()))]),
        );
        if let Some(d) = oldest {
            v = v.date(d).amount(amount).overdue(count);
        }
        Ok(v)
    }
}

/// «Відпустку не оплачено» (Зп-6).
struct VacationPayUnpaid;

impl SignalSource for VacationPayUnpaid {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            VACATION_PAY_UNPAID,
            "Відпустку не оплачено",
            "Оплачувані відпустки, оплату яких не виплачено, а останній день перед початком \
             відпустки (з вихідного — робочий день перед ним, ч. 1, 2 ст. 115 КЗпП) минув або \
             настане в горизонті панелі: оплату відпустки виплачують до початку відпустки, якщо \
             інше не передбачено законодавством, трудовим або колективним договором (ч. 1 ст. 21 \
             Закону «Про відпустки», ч. 5 ст. 115 КЗпП)",
            PAY_TERMS_SUBJECTS,
        )
        .task("Виплатити відпускні")
        .place(Section::Payroll, 40)
        .today()
        // Reads the payroll settlement lots from the start, with all the accruals: 80–200 ms on a
        // large database (shared with its pair), above the 50 ms of a light signal.
        .heavy()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let today = scope.today;
        let horizon = kernel::dates::add_days(today, scope.horizon_days);
        let all = unpaid(ctx, scope)?;
        let (mut late, mut soon): (Vec<&DueLot>, Vec<&DueLot>) = (Vec::new(), Vec::new());
        for l in all.iter().filter(|l| matches!(l.term, Term::Vacation(_))) {
            if l.late_on(today) {
                late.push(l);
            } else if l.due <= horizon {
                soon.push(l);
            }
        }
        let mut parts = Vec::new();
        if let Some(l) = late.first() {
            parts.push(format!(
                "строк виплати минув — {}, найдавніший — {}",
                persons(&late),
                fmt_date(l.due)
            ));
        }
        if let Some(l) = soon.first() {
            parts.push(format!(
                "виплатіть не пізніше {} — {}",
                fmt_date(l.due),
                persons(&soon)
            ));
        }
        let both: Vec<&DueLot> = late.iter().chain(soon.iter()).copied().collect();
        let (count, amount, first) = summary(&both);
        // A contract may set another term of the vacation pay, which the program does not know
        // (ч. 1 ст. 21 Закону «Про відпустки»): a warning, never an error.
        let mut v = SignalValue::new(
            count,
            capitalized(parts.join("; ")),
            Severity::Warning,
            report(PAY_TERMS, &[("date", Value::from(today.to_string()))]),
        );
        if let Some(d) = first {
            v = v.date(d).amount(amount).overdue(count_of(persons(&late)));
        }
        Ok(v)
    }
}

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.signals(SalaryNotAccrued);
    m.signals(SalaryOverdue);
    m.signals(VacationPayUnpaid);
}
