//! The «Потребує уваги» signals of «Закриття»: the closing state of the months as the screen
//! «Закриття місяця і року» and «Робочий стіл» show it. They use the same function
//! (`engine::closing::status`, the state of `closing.month.list`), never a separate count. The
//! three signals of one call read the months once (the memo of the call, [`months`]).
//!
//! * **«Незакриті місяці»**: the months from the start of accounting to the month before today
//!   whose state is «Відкрито» (`OPEN`), including those with a failed attempt. The month that has
//!   just ended is the current work of the area (`INFO`). An earlier unclosed month is a warning
//!   (`WARNING`), because the documents of the months after it rest on figures that are not final.
//!   No law sets a date for closing a month: the severity is the program's choice, not a deadline.
//! * **«Потребує перезакриття»**: closed months whose data changed after the closing
//!   (`NEEDS_RECLOSE`). The reports and declarations made from them no longer match the books, so
//!   this is an error, with the same severity as the remark `engine.closed_month_changed` of
//!   «Перевірка обліку».
//! * **«Закриття з помилкою»**: open months whose last closing attempt failed on a step (`failed`).
//!   The step's error stands in the way of the closing, so this is an error.
//!
//! The months begin at the start of accounting (the organization's `accountingStartDate` or the day
//! after the opening balances). Without one they begin with the first closed month, or else with
//! January of the current year: months before the books the program knows are not counted.

use std::rc::Rc;

use engine::Severity;
use engine::access::{Perm, ProcAction};
use engine::closing::{MonthState, MonthStatus, sections::MONTH_PROCESSOR};
use engine::platform::api::target::Target;
use engine::prelude::*;
use engine::review::{ReviewCtx, SignalMeta, SignalScope, SignalSource, SignalValue};
use engine::sections::Section;

/// The code of «Незакриті місяці».
pub const UNCLOSED: &str = "closing.unclosed_months";
/// The code of «Потребує перезакриття».
pub const NEEDS_RECLOSE: &str = "closing.months_need_reclose";
/// The code of «Закриття з помилкою».
pub const FAILED: &str = "closing.failed_closings";

/// Who sees them: the state of the months is `VIEW` of «Закриття місяця і року» (`closing_view`),
/// as `closing.month.list`.
const SUBJECTS: &[Perm] = &[Perm::processor(MONTH_PROCESSOR, ProcAction::View)];

/// How many months a text names one by one; above that it gives the count and the oldest month.
const NAMED: usize = 3;

/// Returns the months from the start of accounting to the month before `today`, in order, with
/// their closing state. They are read once per `review.signal.list` call and shared by the three
/// signals.
fn months(ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<Rc<Vec<MonthState>>> {
    let key = format!("{UNCLOSED}:{}:{}", scope.org, scope.today);
    let shared: Rc<std::result::Result<Vec<MonthState>, String>> = ctx
        .check()
        .shared_typed(&key, || read_months(ctx, scope).map_err(|e| e.to_string()));
    match shared.as_ref() {
        Ok(m) => Ok(Rc::new(m.clone())),
        Err(e) => Err(Error::internal(e.clone())),
    }
}

/// Reads [`months`] from the database: the state that `closing.month.list` gives for every month of
/// the range.
fn read_months(ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<Vec<MonthState>> {
    let read = ctx.read();
    let last = Period::of(scope.today).prev();
    let first = match engine::closing::accounting_start(&read, &scope.org)? {
        Some(start) => Period::of(start),
        None => engine::closing::recorded_closed_months(&read, &scope.org)?
            .into_iter()
            .min()
            .unwrap_or_else(|| Period::of(scope.today).year_start()),
    };
    // Reads the months of all years in one pass: the closings, their verdicts and the ledger are
    // read once, not once a year (the doubling of `read_budget`).
    engine::closing::states_of(&read, &scope.org, first, last)
}

/// The months named in a text: «лютий 2026, березень 2026», or the count and the oldest.
fn named(months: &[&MonthState], what: &str) -> String {
    let labels: Vec<String> = months.iter().map(|m| m.period.label_ua()).collect();
    match labels.first() {
        None => String::new(),
        Some(oldest) if labels.len() > NAMED => format!(
            "{what} {}, найдавніший — {oldest}",
            kernel::words::counted(labels.len(), ["місяць", "місяці", "місяців"])
        ),
        Some(_) => format!("{what}: {}", labels.join(", ")),
    }
}

/// The closing on the first of `months`.
fn target(months: &[&MonthState]) -> Target {
    Target::Closing {
        period: months.first().map(|m| m.period),
        year: None,
    }
}

/// Builds the value of a signal over the months `chosen` with the severity `severity`.
fn value(chosen: &[&MonthState], text: String, severity: Severity) -> Result<SignalValue> {
    let count = u32::try_from(chosen.len()).map_err(Error::internal)?;
    let mut v = SignalValue::new(count, text, severity, target(chosen));
    if let Some(m) = chosen.first() {
        v = v.date(m.period.first_day());
    }
    Ok(v)
}

/// Metadata of the three signals: they appear in «Закриття» (after the core's «Непроведені
/// документи» at 10), are evaluated as of today and are light, so every refresh counts them too. In
/// the steady state the state of a closed month is its stored verdict, which takes one comparison
/// of the change counters. A refresh that has to compute one escalates to a computation
/// (`ReadClass::Escalating` of `cost: LIGHT`, `engine::verdict::escalation`).
fn meta(code: &str, label: &str, task: &str, explain: &str, order: u32) -> SignalMeta {
    SignalMeta::new(code, label, explain, SUBJECTS)
        .task(task)
        .place(Section::Closing, order)
        .today()
}

/// «Незакриті місяці» (Зк-1).
struct Unclosed;

impl SignalSource for Unclosed {
    fn meta(&self) -> SignalMeta {
        meta(
            UNCLOSED,
            "Незакриті місяці",
            "Закрити місяці",
            "Місяці від початку обліку до попереднього включно, які ще не закрито, — і ті, \
             спробу закрити які зупинила помилка. Щойно завершений місяць — звичайна робота \
             ділянки; якщо не закрито й давніший, документи наступних місяців стоять на \
             неостаточних даних",
            20,
        )
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let months = months(ctx, scope)?;
        let open: Vec<&MonthState> = months
            .iter()
            .filter(|m| m.status == MonthStatus::Open)
            .collect();
        let previous = Period::of(scope.today).prev();
        let severity = if open.iter().any(|m| m.period < previous) {
            Severity::Warning
        } else {
            Severity::Info
        };
        value(&open, named(&open, "Не закрито"), severity)
    }
}

/// «Потребує перезакриття» (Зк-2).
struct NeedsReclose;

impl SignalSource for NeedsReclose {
    fn meta(&self) -> SignalMeta {
        meta(
            NEEDS_RECLOSE,
            "Потребує перезакриття",
            "Закрити змінені місяці ще раз",
            "Закриті місяці, дані яких змінилися після закриття (документи, курси, облікова \
             політика, норма законодавства): результати місяця, звітність і декларації за нього \
             вже не відповідають обліку, доки місяць не перезакрито",
            30,
        )
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let months = months(ctx, scope)?;
        let stale: Vec<&MonthState> = months
            .iter()
            .filter(|m| m.status == MonthStatus::NeedsReclose)
            .collect();
        value(
            &stale,
            named(&stale, "Потребує перезакриття"),
            Severity::Error,
        )
    }
}

/// «Закриття з помилкою» (Зк-3).
struct Failed;

impl SignalSource for Failed {
    fn meta(&self) -> SignalMeta {
        meta(
            FAILED,
            "Закриття з помилкою",
            "Виправити помилки закриття",
            "Місяці, остання спроба закрити які зупинилася на помилці кроку: місяць лишився \
             відкритим, причину й що виправити показує «Закриття місяця і року»",
            40,
        )
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let months = months(ctx, scope)?;
        let failed: Vec<&MonthState> = months
            .iter()
            .filter(|m| m.status == MonthStatus::Open && m.failed)
            .collect();
        value(
            &failed,
            named(&failed, "Закриття з помилкою"),
            Severity::Error,
        )
    }
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.signals(Unclosed);
    m.signals(NeedsReclose);
    m.signals(Failed);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn month(year: i32, m: u32) -> MonthState {
        MonthState {
            period: Period::new(year, m).unwrap(),
            label: String::new(),
            status: MonthStatus::Open,
            lock_date: None,
            doc_id: None,
            closed_at: None,
            failed: false,
            can_close: false,
            can_reopen: false,
            available_actions: Vec::new(),
            close_notice: None,
            note: None,
            diagnosed: false,
            diagnosed_at: None,
            summary: Default::default(),
            steps: None,
        }
    }

    /// Up to three months are named one by one; for more, the text gives their count, with the noun
    /// agreeing with it, and the oldest month.
    #[test]
    fn the_text_names_three_months_then_counts() {
        let all: Vec<MonthState> = (1..=5).map(|m| month(2026, m)).collect();
        let refs: Vec<&MonthState> = all.iter().collect();
        assert_eq!(named(&[], "Не закрито"), "");
        assert_eq!(
            named(&refs[..2], "Не закрито"),
            "Не закрито: січень 2026, лютий 2026"
        );
        assert_eq!(
            named(&refs[..4], "Не закрито"),
            "Не закрито 4 місяці, найдавніший — січень 2026"
        );
        assert_eq!(
            named(&refs, "Не закрито"),
            "Не закрито 5 місяців, найдавніший — січень 2026"
        );
    }
}
