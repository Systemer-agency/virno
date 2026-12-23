//! The closing plan: what the server will do to close, re-close or reopen a month, step by step,
//! with whether each step can run and why not. The plan is the only place that holds the order
//! rules of the closing screen: the screen shows it word for word and runs it, and has no rules of
//! its own (client-side rules would drift: adding the months that «потребує перезакриття» to
//! «Закрити 12 місяців», for example, makes the server reject the first of them).
//!
//! * **To close** a month `T` ([`PlanGoal::Close`]), the server's rules of `closing.month.close`
//!   ([`super::orchestrator`]) must hold for every month closed on the way: a month is closed after
//!   the last closed one or is the last closed one (re-closed), and the month before it, if closed,
//!   is current. So the plan is:
//!   * nothing closed yet: close the months from the first month of the year of `T` (or of the
//!     start of accounting) to `T`;
//!   * `T` after the last closed month `L`: close `L+1..=T`; when `L` «потребує перезакриття» and
//!     the run of such months ending at `L` begins at `S`, reopen `S+1` (which reopens `S+1..=L`),
//!     re-close `S`, then close `S+1..=T` («Відкрити лютий, перезакрити січень і закрити 11
//!     місяців»);
//!   * `T` closed and «потребує перезакриття»: the same, from the run ending at `T` through the
//!     last closed month: the closings that the reopening cancels are made again, so none is lost;
//!   * `T` closed and current: nothing to close (before later closings, the rejection of
//!     `closing.month.close` itself);
//!   * `T` before the first closed month and not closed: reopen the first closed month, then close
//!     from the first month of the year of `T` through the last closed one.
//!
//!   A month before the start of accounting, or one that has not begun, cannot be closed: the plan
//!   has no steps and says why (the rejections of `closing.month.close` itself).
//! * **To reopen** `T` ([`PlanGoal::Reopen`]): one step that reopens `T` and every later closed
//!   month, with the reason it needs in a year with filed statements.
//!
//! The plan runs one step per call (`closing.plan.step`, [`step`]): a call holds the database for
//! one reopening or one closing, as the chain after an upgrade does ([`super::after_update`]). A
//! call runs only the first step of the plan that the server builds now, and only if the caller's
//! plan is that plan ([`ClosingPlan::code`]): the rest of a plan is the plan built again after its
//! first step, so a plan the accountant confirmed runs to the end unless the books changed in the
//! meantime. The journal of the run is in the database (`sys_core_base_meta`, [`key`]): the months
//! that a stopped plan left open say so on the screen ([`opened_note`]), and the rebuilt plan says
//! how far the run got. Stopping between steps leaves every closed month closed.

use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;
use kernel::{Id, Period};
use serde::{Deserialize, Serialize};

use super::filed_year::reason_needed;
use super::orchestrator::{
    ClosingState, PeriodRow, ReopenReport, after_start, begun, check_order, load_rows,
    stalenesses_of,
};
use super::usecases::done::{MonthCloseDone, MonthClosed, code_of as code_text, of_code};
use crate::accounting::format::{period_genitive, period_title};
use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::{Error, Result};
use crate::usecase::{Code, Messages};

/// What a plan is for (`goal` of `closing.plan.get`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema, crate::CodeEnum,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "ClosingPlanGoal")]
pub enum PlanGoal {
    /// Close (or re-close) the month.
    #[value(code = "CLOSE")]
    Close,
    /// Reopen the month.
    #[value(code = "REOPEN")]
    Reopen,
}

/// The kind of a plan step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "ClosingPlanStepKind")]
pub enum PlanStepKind {
    /// `closing.month.reopen`: the month and every later closed month.
    Open,
    /// `closing.month.close` of the last closed month: its steps again.
    Reclose,
    /// `closing.month.close` of the month after the last closed one.
    Close,
}

impl PlanStepKind {
    fn letter(self) -> char {
        match self {
            PlanStepKind::Open => 'O',
            PlanStepKind::Reclose => 'R',
            PlanStepKind::Close => 'C',
        }
    }
}

/// A step of a plan. Built only by [`build`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingPlanStep")]
pub struct PlanStep {
    kind: PlanStepKind,
    period: Period,
    /// «Відкрити лютий 2026 — скасувати закриття лютого–листопада 2026».
    label: String,
    /// `OPEN`: the months it reopens, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    reopens: Vec<Period>,
    /// Why the step cannot run (the refusal of its method).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    blocked: Option<String>,
    /// `OPEN` of a year with filed statements: the reason is required (`reason`), and why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reason_needed: Option<String>,
}

impl PlanStep {
    pub fn kind(&self) -> PlanStepKind {
        self.kind
    }

    pub fn period(&self) -> Period {
        self.period
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn reopens(&self) -> &[Period] {
        &self.reopens
    }

    pub fn blocked(&self) -> Option<&str> {
        self.blocked.as_deref()
    }
}

/// How far a plan run got (from the journal in the database).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingPlanProgress")]
pub struct PlanProgress {
    /// The plan as it was confirmed («Відкрити лютий, перезакрити січень і закрити 11 місяців»).
    pub label: String,
    /// Steps done.
    pub done: usize,
    /// Steps of the plan as confirmed.
    pub total: usize,
    /// Why the run stopped (a closing failed); absent if the accountant stopped it or it is still
    /// running.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped: Option<String>,
}

/// The plan of `closing.plan.get`. Built only by [`build`]; [`step`] runs only such a plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingPlan")]
pub struct ClosingPlan {
    org: Id,
    period: Period,
    goal: PlanGoal,
    /// The steps in order; empty if there is nothing to do (`blocked` says why).
    steps: Vec<PlanStep>,
    /// Every step can run.
    feasible: bool,
    /// Why the plan cannot run (or has nothing to do).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    blocked: Option<String>,
    /// The command of the plan: «Закрити місяць», «Відкрити лютий, перезакрити січень і закрити
    /// 11 місяців».
    label: String,
    /// What the plan does, for the confirmation.
    text: String,
    /// The plan for `closing.plan.step`: its goal, its month and its steps.
    code: String,
    /// How far a plan run for this month got, if one began and stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    progress: Option<PlanProgress>,
}

impl ClosingPlan {
    pub fn org(&self) -> Id {
        self.org
    }

    pub fn period(&self) -> Period {
        self.period
    }

    pub fn goal(&self) -> PlanGoal {
        self.goal
    }

    pub fn steps(&self) -> &[PlanStep] {
        &self.steps
    }

    pub fn feasible(&self) -> bool {
        self.feasible
    }

    pub fn blocked(&self) -> Option<&str> {
        self.blocked.as_deref()
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    /// Why the plan's command cannot run (`availableActions`); `None` if it can.
    pub fn refusal(&self) -> Option<String> {
        if self.feasible && !self.steps.is_empty() {
            None
        } else {
            Some(
                self.blocked
                    .clone()
                    .unwrap_or_else(|| "Зараз недоступно".to_string()),
            )
        }
    }
}

// ---- the books the plan reads ---------------------------------------------------------------

/// Whether each closed month is stale, read once per year of closed months (the closed months of
/// a year cost one reading of the ledger, [`stalenesses_of`]).
pub(crate) struct StaleMonths<'r> {
    rows: &'r [PeriodRow],
    known: BTreeMap<Period, bool>,
    years: BTreeSet<i32>,
}

impl<'r> StaleMonths<'r> {
    pub(crate) fn new(rows: &'r [PeriodRow]) -> Self {
        StaleMonths {
            rows,
            known: BTreeMap::new(),
            years: BTreeSet::new(),
        }
    }

    /// Stores stalenesses already read (`closing.month.list` reads its year); `whole` means they
    /// cover every closed month of `year`.
    pub(crate) fn seed(
        &mut self,
        year: i32,
        whole: bool,
        stale: impl IntoIterator<Item = (Period, bool)>,
    ) {
        self.known.extend(stale);
        if whole {
            self.years.insert(year);
        }
    }

    /// Whether the closed month `period` «потребує перезакриття» (`false` for a month not
    /// closed).
    pub(crate) fn stale(&mut self, ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<bool> {
        if let Some(s) = self.known.get(&period) {
            return Ok(*s);
        }
        if self.years.insert(period.year()) {
            let year: Vec<&PeriodRow> = self
                .rows
                .iter()
                .filter(|r| r.state == ClosingState::Closed && r.period.year() == period.year())
                .collect();
            let stale = stalenesses_of(ctx, org, &year)?;
            for (row, s) in year.iter().zip(stale) {
                self.known.insert(row.period, !s.is_current());
            }
        }
        // Every closed month of a year that has been read is known, so one that is not known is not
        // closed and not stale.
        Ok(match self.known.get(&period) {
            Some(stale) => *stale,
            None => false,
        })
    }
}

/// The closing state of an organization that the plan is built on.
pub(crate) struct Books<'r> {
    pub(crate) org: Id,
    /// The closed months, in order.
    pub(crate) closed: Vec<Period>,
    pub(crate) start: Option<NaiveDate>,
    pub(crate) today: NaiveDate,
    pub(crate) lock: Option<NaiveDate>,
    pub(crate) stale: StaleMonths<'r>,
}

impl<'r> Books<'r> {
    pub(crate) fn of(ctx: &ReadCtx<'_>, org: &Id, rows: &'r [PeriodRow]) -> Result<Self> {
        Ok(Books::with(
            org,
            rows,
            super::accounting_start(ctx, org)?,
            // now: today only serves the books' «the month has begun» guard (it is compared,
            // nothing is read as of that date)
            ctx.today(),
            ctx.lock_date(org)?,
        ))
    }

    /// The books of `rows` with the start of accounting, today and the lock date already read.
    pub(crate) fn with(
        org: &Id,
        rows: &'r [PeriodRow],
        start: Option<NaiveDate>,
        today: NaiveDate,
        lock: Option<NaiveDate>,
    ) -> Self {
        Books {
            org: *org,
            closed: rows
                .iter()
                .filter(|r| r.state == ClosingState::Closed)
                .map(|r| r.period)
                .collect(),
            start,
            today,
            lock,
            stale: StaleMonths::new(rows),
        }
    }

    fn is_closed(&self, p: Period) -> bool {
        self.closed.contains(&p)
    }

    /// Whether the closed month `p` «потребує перезакриття», reading that month alone if its year
    /// has not been read yet (`closing.year.close` asks about one month; a plan walks a year).
    pub(crate) fn stale_single(&mut self, ctx: &ReadCtx<'_>, p: Period) -> Result<bool> {
        if !self.is_closed(p) {
            return Ok(false);
        }
        if let Some(s) = self.stale.known.get(&p) {
            return Ok(*s);
        }
        let Some(row) = self
            .stale
            .rows
            .iter()
            .find(|r| r.period == p && r.state == ClosingState::Closed)
        else {
            return Ok(false);
        };
        let stale = !stalenesses_of(ctx, &self.org, &[row])?
            .first()
            .is_none_or(|s| s.is_current());
        self.stale.known.insert(p, stale);
        Ok(stale)
    }

    fn stale(&mut self, ctx: &ReadCtx<'_>, p: Period) -> Result<bool> {
        if !self.is_closed(p) {
            return Ok(false);
        }
        let org = self.org;
        self.stale.stale(ctx, &org, p)
    }

    /// The first month of the run of closed months «потребує перезакриття» that ends at `at`
    /// (`None` if `at` is not such a month).
    fn stale_run(&mut self, ctx: &ReadCtx<'_>, at: Period) -> Result<Option<Period>> {
        let mut first = None;
        let mut p = at;
        while self.stale(ctx, p)? {
            first = Some(p);
            let prev = p.prev();
            if prev == p {
                break;
            }
            p = prev;
        }
        Ok(first)
    }

    /// The first month to close when nothing before `target` is closed: January of its year, or the
    /// month of the start of accounting if that is later.
    fn first_to_close(&self, target: Period) -> Result<Period> {
        let january = Period::new(target.year(), 1).map_err(|e| Error::internal(e.to_string()))?;
        Ok(match self.start.map(Period::of) {
            Some(start) if start > january => start.min(target),
            _ => january,
        })
    }
}

/// A step before it is described.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Raw {
    /// Reopen the month and the later closed months through the last one.
    Open(Period, Period),
    Reclose(Period),
    Close(Period),
}

/// The steps that close `target`, or why it cannot be closed (the rules of the module doc).
fn close_steps(
    ctx: &ReadCtx<'_>,
    books: &mut Books<'_>,
    target: Period,
) -> Result<std::result::Result<Vec<Raw>, String>> {
    let closed_target = books.is_closed(target);
    if let Some(why) =
        super::orchestrator::refusal(after_start(books.start, target, || Ok(closed_target)))?
    {
        return Ok(Err(why));
    }
    if let Some(why) = super::orchestrator::refusal(begun(books.today, target))? {
        return Ok(Err(why));
    }
    let (Some(first), Some(last)) = (books.closed.first().copied(), books.closed.last().copied())
    else {
        let from = books.first_to_close(target)?;
        return Ok(Ok(from.through(target).map(Raw::Close).collect()));
    };
    if closed_target && !books.stale(ctx, target)? {
        // A current closed month has nothing to close: the screen never offered «Закрити місяць» on
        // it. Before later closings, the rejection of `closing.month.close` itself applies.
        if let Some(why) = super::orchestrator::refusal(check_order(&books.closed, target))? {
            return Ok(Err(why));
        }
        return Ok(Err(format!(
            "{} уже закрито, і дані місяця після закриття не змінювались: закривати його ще раз не потрібно",
            period_title(target)
        )));
    }
    if !closed_target && target < first {
        // A month before the first closing: the closings from it are cancelled and made again.
        let from = books.first_to_close(target)?;
        let mut steps = vec![Raw::Open(first, last)];
        steps.extend(from.through(last.max(target)).map(Raw::Close));
        return Ok(Ok(steps));
    }
    // The month whose closing must be current for the rest: the last closed month before a month to
    // close, or the target itself if it is closed.
    let (anchor, end) = if closed_target {
        (target, last.max(target))
    } else {
        (last, target)
    };
    let mut steps = Vec::new();
    match books.stale_run(ctx, anchor)? {
        Some(s) if s < last => {
            steps.push(Raw::Open(s.next(), last));
            steps.push(Raw::Reclose(s));
            steps.extend(s.next().through(end).map(Raw::Close));
        }
        Some(s) => {
            steps.push(Raw::Reclose(s));
            steps.extend(s.next().through(end).map(Raw::Close));
        }
        None => steps.extend(last.next().through(end).map(Raw::Close)),
    }
    Ok(Ok(steps))
}

/// Why closing `target` by the plan (`closing.month.close`) cannot run (`availableActions.close` of
/// `closing.month.list`): the plan has no steps or has a step that cannot run. `None` if it can.
pub(crate) fn close_refusal(
    ctx: &ReadCtx<'_>,
    books: &mut Books<'_>,
    target: Period,
) -> Result<Option<String>> {
    Ok(match close_steps(ctx, books, target)? {
        Err(why) => Some(why),
        Ok(steps) if steps.is_empty() => {
            Some(format!("{}: закривати нічого", period_title(target)))
        }
        Ok(steps) => {
            let mut why = None;
            for s in &steps {
                why = step_blocked(books, *s)?;
                if why.is_some() {
                    break;
                }
            }
            why
        }
    })
}

/// Why a step cannot run, by the rules of its method.
fn step_blocked(books: &Books<'_>, step: Raw) -> Result<Option<String>> {
    match step {
        Raw::Open(..) => Ok(None),
        Raw::Reclose(p) | Raw::Close(p) => {
            let closed = books.is_closed(p);
            super::orchestrator::refusal(
                after_start(books.start, p, || Ok(closed)).and_then(|()| begun(books.today, p)),
            )
        }
    }
}

// ---- the words of a plan ---------------------------------------------------------------------

/// «місяць», «місяці», «місяців» of `n`.
fn months_word(n: usize) -> &'static str {
    let (tens, ones) = (n % 100, n % 10);
    if (11..=14).contains(&tens) {
        "місяців"
    } else if ones == 1 {
        "місяць"
    } else if (2..=4).contains(&ones) {
        "місяці"
    } else {
        "місяців"
    }
}

/// The name of month `p` in the label of a plan for `target`: «лютий», with the year when it is
/// not the year of the target («грудень 2025»).
fn month_name(p: Period, target: Period) -> String {
    let label = p.label_ua();
    if p.year() != target.year() {
        return label;
    }
    // «лютий 2026» → «лютий»
    match label.split_once(' ') {
        Some((month, _)) => month.to_string(),
        None => label,
    }
}

/// «лютого–листопада 2026», «лютого 2026», «листопада 2025 – лютого 2026».
fn months_genitive(from: Period, to: Period) -> String {
    if from == to {
        return period_genitive(from);
    }
    if from.year() == to.year() {
        // «лютого 2026» → «лютого»
        let first = match period_genitive(from).split_once(' ') {
            Some((month, _)) => month.to_string(),
            None => period_genitive(from),
        };
        return format!("{first}–{}", period_genitive(to));
    }
    format!("{} – {}", period_genitive(from), period_genitive(to))
}

/// «лютий–листопад 2026», «лютий 2026».
fn months_nominative(from: Period, to: Period) -> String {
    if from == to {
        return from.label_ua();
    }
    if from.year() == to.year() {
        return format!("{}–{}", month_name(from, to), to.label_ua());
    }
    format!("{} – {}", from.label_ua(), to.label_ua())
}

fn upper_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// The command name of a plan with `steps` for `target`.
fn plan_label(steps: &[Raw], target: Period) -> String {
    let opens: Vec<Period> = steps
        .iter()
        .filter_map(|s| match s {
            Raw::Open(p, _) => Some(*p),
            Raw::Reclose(_) | Raw::Close(_) => None,
        })
        .collect();
    let recloses: Vec<Period> = steps
        .iter()
        .filter_map(|s| match s {
            Raw::Reclose(p) => Some(*p),
            Raw::Open(..) | Raw::Close(_) => None,
        })
        .collect();
    let closes: Vec<Period> = steps
        .iter()
        .filter_map(|s| match s {
            Raw::Close(p) => Some(*p),
            Raw::Open(..) | Raw::Reclose(_) => None,
        })
        .collect();
    match (opens.as_slice(), recloses.as_slice(), closes.len()) {
        ([], [], 1) => return "Закрити місяць".to_string(),
        ([], [_], 0) => return "Перезакрити місяць".to_string(),
        ([], [], n) => return format!("Закрити {n} {}", months_word(n)),
        _ => {}
    }
    let mut parts: Vec<String> = Vec::new();
    parts.extend(
        opens
            .iter()
            .map(|p| format!("відкрити {}", month_name(*p, target))),
    );
    parts.extend(
        recloses
            .iter()
            .map(|p| format!("перезакрити {}", month_name(*p, target))),
    );
    match closes.as_slice() {
        [] => {}
        [one] => parts.push(format!("закрити {}", month_name(*one, target))),
        many => parts.push(format!(
            "закрити {} {}",
            many.len(),
            months_word(many.len())
        )),
    }
    let text = match parts.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} і {last}", rest.join(", ")),
        None => String::new(),
    };
    upper_first(&text)
}

/// What a plan of `steps` does, for the confirmation.
fn plan_text(books: &Books<'_>, steps: &[Raw], target: Period) -> String {
    let mut out: Vec<String> = Vec::new();
    for step in steps {
        if let Raw::Open(p, last) = step {
            let lock = match books.lock.filter(|l| *l >= p.first_day()) {
                Some(_) => format!(
                    ", а дата заборони змін тимчасово стане {}",
                    kernel::format_date_ua(kernel::dates::prev_day(p.first_day()))
                ),
                None => String::new(),
            };
            out.push(format!(
                "Спершу буде відкрито {}: це скасує закриття {}{lock}.",
                p.label_ua(),
                months_genitive(*p, *last)
            ));
        }
    }
    let recloses: Vec<Period> = steps
        .iter()
        .filter_map(|s| match s {
            Raw::Reclose(p) => Some(*p),
            Raw::Open(..) | Raw::Close(_) => None,
        })
        .collect();
    for p in &recloses {
        out.push(format!(
            "{} потребує перезакриття: його буде закрито ще раз.",
            period_title(*p)
        ));
    }
    let closes: Vec<Period> = steps
        .iter()
        .filter_map(|s| match s {
            Raw::Close(p) => Some(*p),
            Raw::Open(..) | Raw::Reclose(_) => None,
        })
        .collect();
    if let (Some(first), Some(last)) = (closes.first(), closes.last())
        && closes.len() > 1
    {
        out.push(format!(
            "Місяці закриваються послідовно, по одному: {}.",
            months_nominative(*first, *last)
        ));
    }
    if steps.len() > 1 {
        out.push(
            "Якщо закрити якийсь місяць не вдасться, план зупиниться на ньому. Зупинити план можна й після будь-якого місяця: закриті місяці лишаться закритими."
                .to_string(),
        );
    }
    if out.is_empty() {
        out.push(format!("Буде закрито {}.", target.label_ua()));
    }
    out.join(" ")
}

/// A plan step with its wording.
fn describe(ctx: &ReadCtx<'_>, books: &Books<'_>, step: Raw) -> Result<PlanStep> {
    let blocked = step_blocked(books, step)?;
    Ok(match step {
        Raw::Open(p, last) => {
            let reopens: Vec<Period> = books.closed.iter().copied().filter(|c| *c >= p).collect();
            let label = if reopens.len() > 1 {
                format!(
                    "Відкрити {} — скасувати закриття {}",
                    p.label_ua(),
                    months_genitive(p, last)
                )
            } else {
                format!("Відкрити {}", p.label_ua())
            };
            PlanStep {
                kind: PlanStepKind::Open,
                period: p,
                label,
                reopens,
                blocked,
                reason_needed: reason_needed(ctx, &books.org, p.first_day(), last.last_day())?,
            }
        }
        Raw::Reclose(p) => PlanStep {
            kind: PlanStepKind::Reclose,
            period: p,
            label: format!("Перезакрити {}", p.label_ua()),
            reopens: Vec::new(),
            blocked,
            reason_needed: None,
        },
        Raw::Close(p) => PlanStep {
            kind: PlanStepKind::Close,
            period: p,
            label: format!("Закрити {}", p.label_ua()),
            reopens: Vec::new(),
            blocked,
            reason_needed: None,
        },
    })
}

/// The code of a plan: its goal, its month and its steps.
fn code_of(goal: PlanGoal, target: Period, steps: &[PlanStep]) -> String {
    let mut out = format!("{}:{target}", goal.code());
    for s in steps {
        out.push(';');
        out.push(s.kind.letter());
        out.push_str(&s.period.to_string());
    }
    out
}

/// The plan of `goal` for the month `period` of `org` (`closing.plan.get`).
pub fn build(ctx: &ReadCtx<'_>, org: &Id, period: Period, goal: PlanGoal) -> Result<ClosingPlan> {
    super::orchestrator::ensure_org(ctx, org)?;
    let rows = load_rows(ctx, org)?;
    let mut books = Books::of(ctx, org, &rows)?;
    let (raw, blocked) = match goal {
        PlanGoal::Close => match close_steps(ctx, &mut books, period)? {
            Ok(steps) => (steps, None),
            Err(why) => (Vec::new(), Some(why)),
        },
        PlanGoal::Reopen => match books.closed.last().copied() {
            Some(last) if books.is_closed(period) => (vec![Raw::Open(period, last)], None),
            _ => (
                Vec::new(),
                Some(format!(
                    "{} не закрито: відкривати нічого",
                    period_title(period)
                )),
            ),
        },
    };
    let steps: Vec<PlanStep> = raw
        .iter()
        .map(|s| describe(ctx, &books, *s))
        .collect::<Result<_>>()?;
    let blocked = blocked.or_else(|| steps.iter().find_map(|s| s.blocked.clone()));
    let label = match goal {
        PlanGoal::Close if raw.is_empty() => "Закрити місяць".to_string(),
        PlanGoal::Close => plan_label(&raw, period),
        PlanGoal::Reopen => match steps.first().map(|s| s.reopens.len()) {
            Some(n) if n > 1 => format!("Відкрити {n} {}", months_word(n)),
            _ => "Відкрити місяць".to_string(),
        },
    };
    let text = match goal {
        PlanGoal::Close if raw.is_empty() => String::new(),
        PlanGoal::Close => plan_text(&books, &raw, period),
        PlanGoal::Reopen => match steps.first().map(|s| s.reopens.as_slice()) {
            Some([_, .., last]) => format!(
                "Разом з {} буде відкрито пізніші закриті місяці: закриття {} буде скасовано.",
                period_instrumental(period),
                months_genitive(period.next(), *last)
            ),
            Some(_) => format!("Закриття {} буде скасовано.", period_genitive(period)),
            None => String::new(),
        },
    };
    let progress = load(ctx, org)?
        .filter(|j| j.goal == goal && j.period == period && j.done < j.total)
        .map(|j| j.progress());
    Ok(ClosingPlan {
        org: *org,
        period,
        goal,
        feasible: blocked.is_none() && !steps.is_empty(),
        code: code_of(goal, period, &steps),
        steps,
        blocked,
        label,
        text,
        progress,
    })
}

/// «січнем 2026» (for «разом з січнем 2026»).
fn period_instrumental(p: Period) -> String {
    let name = match p.month() {
        1 => "січнем",
        2 => "лютим",
        3 => "березнем",
        4 => "квітнем",
        5 => "травнем",
        6 => "червнем",
        7 => "липнем",
        8 => "серпнем",
        9 => "вереснем",
        10 => "жовтнем",
        11 => "листопадом",
        _ => "груднем",
    };
    format!("{name} {}", p.year())
}

// ---- running a plan --------------------------------------------------------------------------

/// The prefix of the `sys_core_base_meta` key that stores a plan run ([`key`]).
pub const KEY_PREFIX: &str = "closing.plan.";

/// The `sys_core_base_meta` key of a plan run for `org`.
pub fn key(org: &Id) -> String {
    format!("{KEY_PREFIX}{org}")
}

/// A plan run as stored in the database.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Journal {
    goal: PlanGoal,
    period: Period,
    label: String,
    total: usize,
    done: usize,
    /// The months the run reopened and has not closed again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    opened: Vec<Period>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stopped: Option<String>,
}

impl Journal {
    fn progress(&self) -> PlanProgress {
        PlanProgress {
            label: self.label.clone(),
            done: self.done,
            total: self.total,
            stopped: self.stopped.clone(),
        }
    }
}

fn load(ctx: &ReadCtx<'_>, org: &Id) -> Result<Option<Journal>> {
    use rusqlite::OptionalExtension;
    let text: Option<String> = ctx
        .conn()
        .prepare_cached("SELECT value FROM sys_core_base_meta WHERE key = ?1")?
        .query_row([key(org)], |r| r.get(0))
        .optional()?;
    Ok(match text {
        Some(t) => Some(serde_json::from_str(&t)?),
        None => None,
    })
}

fn save(ctx: &WriteCtx<'_>, org: &Id, journal: &Journal) -> Result<()> {
    let text = serde_json::to_string(journal)?;
    crate::platform::base_meta::put(ctx.conn(), &key(org), &text)
}

fn remove(ctx: &WriteCtx<'_>, org: &Id) -> Result<()> {
    crate::platform::base_meta::remove(ctx.conn(), &key(org))
}

/// Why the open month `period` of `org` is waiting: a plan run reopened it and stopped before
/// closing it again (`closing.month.list` → `note`). `None` if it is not such a month.
pub(crate) fn opened_note(journal: Option<&OpenedBy>, period: Period) -> Option<(String, String)> {
    let j = journal?;
    if !j.opened.contains(&period) {
        return None;
    }
    let stopped = match &j.stopped {
        Some(why) => format!(" Його зупинила помилка: {why}"),
        None => " Його зупинено.".to_string(),
    };
    Some((
        "Відкрито планом закриття".to_string(),
        format!(
            "Місяць відкрив план «{}» для {} (виконано {} з {} кроків), і закрити його ще не встигли.{stopped} «Закрити місяць» на {} продовжить план: програма покаже, що лишилось",
            j.label,
            period_genitive(j.period),
            j.done,
            j.total,
            j.period.label_ua(),
        ),
    ))
}

/// The months a stopped run of a plan of `org` left open (for [`opened_note`]).
pub(crate) struct OpenedBy {
    period: Period,
    label: String,
    done: usize,
    total: usize,
    opened: Vec<Period>,
    stopped: Option<String>,
}

/// The plan run of `org` that left months open, if any.
pub(crate) fn opened_by(ctx: &ReadCtx<'_>, org: &Id) -> Result<Option<OpenedBy>> {
    Ok(load(ctx, org)?
        .filter(|j| !j.opened.is_empty())
        .map(|j| OpenedBy {
            period: j.period,
            label: j.label,
            done: j.done,
            total: j.total,
            opened: j.opened,
            stopped: j.stopped,
        }))
}

/// What a step of a plan did (`closing.plan.step`).
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingPlanStepReport")]
pub struct StepReport {
    pub org: Id,
    pub period: Period,
    /// The step done.
    pub step: PlanStep,
    /// For `CLOSE` and `RECLOSE`: the closing of the month (`closed: false` means it failed and the
    /// plan stopped); its steps come from `closing.month.get`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub month: Option<MonthClosed>,
    /// `OPEN`: the months reopened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reopened: Option<ReopenReport>,
    /// Steps done of the plan as confirmed, and their number.
    pub done: usize,
    pub total: usize,
    /// The next step, if the plan goes on, and the plan code for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<PlanStep>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

crate::receipt! {
    /// A step of a plan in a receipt: its kind, its month and the months it reopens; its words
    /// are made of them ([`PlanStepRef::step`]).
    pub struct PlanStepRef {
        pub kind: Code,
        pub period: Period,
        pub reopens: Vec<Period>,
    }
}

impl PlanStepRef {
    fn of(s: &PlanStep) -> Result<PlanStepRef> {
        Ok(PlanStepRef {
            kind: code_text(&s.kind)?,
            period: s.period,
            reopens: s.reopens.clone(),
        })
    }

    /// The step with its wording; `reason_needed` says why a reopening needs a reason.
    fn step(&self, reason_needed: Option<String>) -> Result<PlanStep> {
        let kind: PlanStepKind = of_code(&self.kind)?;
        let p = self.period;
        let label = match kind {
            PlanStepKind::Open => match self.reopens.as_slice() {
                [_, .., last] => format!(
                    "Відкрити {} — скасувати закриття {}",
                    p.label_ua(),
                    months_genitive(p, *last)
                ),
                _ => format!("Відкрити {}", p.label_ua()),
            },
            PlanStepKind::Reclose => format!("Перезакрити {}", p.label_ua()),
            PlanStepKind::Close => format!("Закрити {}", p.label_ua()),
        };
        Ok(PlanStep {
            kind,
            period: p,
            label,
            reopens: self.reopens.clone(),
            blocked: None,
            reason_needed,
        })
    }
}

/// The reason an opening needs, as a notice of the field `reasonNeeded`.
fn reason_notices(s: &PlanStep) -> Messages {
    Messages::new(
        s.reason_needed
            .iter()
            .map(|r| crate::error::FieldError::new("reasonNeeded", r.as_str()))
            .collect(),
    )
}

crate::receipt! {
    /// What `closing.plan.step` did: the step and the reopening or closing it ran, the journal of
    /// the plan, and the remainder of the plan built after the step (`rest`, empty if none; the
    /// steps of a remainder that can run are never blocked). A step's wording is built from its
    /// kind and months; why a reopening needs a reason is a notice.
    pub struct PlanStepDone {
        pub org: Id,
        pub period: Period,
        pub goal: Code,
        pub step: PlanStepRef,
        pub step_reason: Messages,
        pub month: Option<MonthCloseDone>,
        pub reopened: Option<ReopenReport>,
        pub done: usize,
        pub total: usize,
        pub rest: Vec<PlanStepRef>,
        pub next_reason: Messages,
    }
}

impl StepReport {
    /// Builds the response from a receipt.
    pub fn of(done: &PlanStepDone) -> Result<StepReport> {
        let reason = |n: &Messages| n.iter().next().map(|e| e.message.clone());
        let goal: PlanGoal = of_code(&done.goal)?;
        let rest = done
            .rest
            .iter()
            .enumerate()
            .map(|(i, s)| {
                s.step(if i == 0 {
                    reason(&done.next_reason)
                } else {
                    None
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(StepReport {
            org: done.org,
            period: done.period,
            step: done.step.step(reason(&done.step_reason))?,
            month: done.month.as_ref().map(MonthClosed::of).transpose()?,
            reopened: done.reopened.clone(),
            done: done.done,
            total: done.total,
            code: (!rest.is_empty()).then(|| code_of(goal, done.period, &rest)),
            next: rest.into_iter().next(),
        })
    }
}

/// The params of `closing.month.close` of a step.
#[derive(Serialize)]
struct CloseParams {
    org: Id,
    period: Period,
    lock: bool,
}

/// The params of `closing.month.reopen` of a step.
#[derive(Serialize)]
struct ReopenParams {
    org: Id,
    period: Period,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

/// Runs the first step of `plan` (`closing.plan.step`): the reopening or closing of one month.
/// `lock` makes the closings set the lock date; `reason` is the reason for a reopening (the journal
/// records it, and a year with filed statements requires it).
pub fn step(
    ctx: &mut WriteCtx<'_>,
    plan: &ClosingPlan,
    lock: bool,
    reason: Option<&str>,
) -> Result<PlanStepDone> {
    let org = plan.org;
    let Some(first) = plan.steps.first().cloned() else {
        return Err(Error::business(plan.blocked.clone().unwrap_or_else(|| {
            format!("{}: виконувати нічого", period_title(plan.period))
        })));
    };
    if let Some(why) = plan.blocked.as_ref().filter(|_| !plan.feasible) {
        return Err(Error::business(why.clone()));
    }
    // The journal of this plan continues; a different plan starts a new one.
    let mut journal = match load(&ctx.read(), &org)? {
        Some(j) if j.goal == plan.goal && j.period == plan.period && j.done < j.total => j,
        // The months an earlier run left open stay listed until they are closed.
        earlier => Journal {
            goal: plan.goal,
            period: plan.period,
            label: plan.label.clone(),
            total: plan.steps.len(),
            done: 0,
            opened: match earlier {
                Some(j) => j.opened,
                None => Vec::new(),
            },
            stopped: None,
        },
    };
    journal.stopped = None;
    let (month, reopened) = match first.kind {
        PlanStepKind::Open => {
            // Uses the accountant's reason. The plan names itself only where no reason is required:
            // a year with filed statements needs the accountant's own (without it the reopening
            // returns 1001 for the field `reason`).
            let given = reason.map(str::trim).filter(|r| !r.is_empty());
            let reason = match (given, &first.reason_needed) {
                (Some(r), _) => Some(r.to_string()),
                (None, None) => Some(format!("План закриття: {}", plan.label)),
                (None, Some(_)) => None,
            };
            let report: ReopenReport = serde_json::from_value(ctx.call_method(
                "closing.month.reopen",
                serde_json::to_value(ReopenParams {
                    org,
                    period: first.period,
                    reason,
                })?,
            )?)?;
            if plan.goal == PlanGoal::Close {
                for p in &report.reopened {
                    if !journal.opened.contains(p) {
                        journal.opened.push(*p);
                    }
                }
            }
            (None, Some(report))
        }
        PlanStepKind::Reclose | PlanStepKind::Close => {
            let report: MonthClosed = serde_json::from_value(ctx.call_method(
                "closing.month.close",
                serde_json::to_value(CloseParams {
                    org,
                    period: first.period,
                    lock,
                })?,
            )?)?;
            if report.closed {
                journal.opened.retain(|p| *p != first.period);
            } else {
                journal.stopped = Some(
                    report
                        .error
                        .clone()
                        .unwrap_or_else(|| format!("{} не закрито", first.period.label_ua())),
                );
            }
            (Some(report), None)
        }
    };
    let failed = month.as_ref().is_some_and(|m| !m.closed);
    if !failed {
        journal.done = journal.done.saturating_add(1);
    }
    // The remainder: the plan built again after the step.
    let rest = if failed {
        None
    } else {
        Some(build(&ctx.read(), &org, plan.period, plan.goal)?)
    };
    let rest: Vec<PlanStep> = match rest {
        Some(r) if r.feasible => r.steps,
        _ => Vec::new(),
    };
    if rest.is_empty() && !failed {
        journal.done = journal.total.max(journal.done);
    }
    // A month closed again by any way is not left open by the plan.
    let closed_now = super::recorded_closed_months(&ctx.read(), &org)?;
    journal.opened.retain(|p| !closed_now.contains(p));
    if journal.opened.is_empty() && (rest.is_empty() || failed) {
        remove(ctx, &org)?;
    } else {
        save(ctx, &org, &journal)?;
    }
    Ok(PlanStepDone {
        org,
        period: plan.period,
        goal: code_text(&plan.goal)?,
        step_reason: reason_notices(&first),
        step: PlanStepRef::of(&first)?,
        month: month.as_ref().map(MonthCloseDone::of_answer).transpose()?,
        reopened,
        done: journal.done,
        total: journal.total,
        next_reason: match rest.first() {
            Some(next) => reason_notices(next),
            // No step left: no reason to give.
            None => Messages::default(),
        },
        rest: rest.iter().map(PlanStepRef::of).collect::<Result<_>>()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(y: i32, m: u32) -> Period {
        Period::new(y, m).unwrap()
    }

    #[test]
    fn labels_name_the_plan() {
        let t = p(2026, 12);
        let mut steps = vec![Raw::Open(p(2026, 2), p(2026, 11)), Raw::Reclose(p(2026, 1))];
        steps.extend(p(2026, 2).through(t).map(Raw::Close));
        assert_eq!(
            plan_label(&steps, t),
            "Відкрити лютий, перезакрити січень і закрити 11 місяців"
        );
        assert_eq!(plan_label(&[Raw::Close(t)], t), "Закрити місяць");
        assert_eq!(plan_label(&[Raw::Reclose(t)], t), "Перезакрити місяць");
        assert_eq!(
            plan_label(&[Raw::Close(p(2026, 11)), Raw::Close(t)], t),
            "Закрити 2 місяці"
        );
        assert_eq!(
            plan_label(&[Raw::Reclose(p(2026, 11)), Raw::Close(t)], t),
            "Перезакрити листопад і закрити грудень"
        );
        assert_eq!(
            plan_label(
                &[Raw::Reclose(p(2025, 12)), Raw::Close(p(2026, 1))],
                p(2026, 1)
            ),
            "Перезакрити грудень 2025 і закрити січень"
        );
    }

    #[test]
    fn months_in_words() {
        assert_eq!(months_word(1), "місяць");
        assert_eq!(months_word(3), "місяці");
        assert_eq!(months_word(11), "місяців");
        assert_eq!(months_word(21), "місяць");
        assert_eq!(
            months_genitive(p(2026, 2), p(2026, 11)),
            "лютого–листопада 2026"
        );
        assert_eq!(
            months_nominative(p(2026, 2), p(2026, 12)),
            "лютий–грудень 2026"
        );
        assert_eq!(period_instrumental(p(2026, 1)), "січнем 2026");
    }
}
