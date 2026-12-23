//! Long writes: [`Job`], a write in steps.
//!
//! **A write holds the writer of a database no longer than the budget of its class** ([`Hold`]): a
//! user's call gets [`Hold::Click`]; a step of a long operation that splits its work by a budget
//! gets [`Hold::Step`]; closing a month, setting up an organization or a part of a demo data
//! template gets [`Hold::Long`], a closed list of the core ([`LongHold`] has no constructor outside
//! the engine); a service write gets [`Hold::Memo`]. A hold over the budget fails in tests; in
//! production it is a warning and a metric (`crate::platform::steps::holds`, `server::logging`).
//!
//! **A write longer than a call is a [`Job`]**: closing a year, reposting a range, the demo data.
//! Its method starts it in the transaction of the call (reserving the area, reading the plan,
//! writing the task row to `sys_core_jobs`). Every later step is a separate transaction that writes
//! the cursor, the progress and the state, and before each step the conditions and the rights of
//! the user who started the job are checked again (`crate::platform::steps`). Between steps the
//! writer is free, so the other users of the database can work.
//!
//! This is the only copy of the contract types for long writes (`Hold`, `LongHold`, `Scope`,
//! `Plan`, `StopReason`, `Budget`, `Next`, `Job`; [`super::Command::HOLD`] names [`Hold`]). The
//! machinery needs a few things beyond that contract: [`LongHold`] is sealed (a module cannot name
//! a long hold), [`Budget`] knows when its step began, the input of a job is kept as its validated
//! params (an `input!` type has no serde), the precheck reads through a [`ReadCtx`] (the closing
//! plan is a computation, not a bounded read), and a job carries the descriptive constants of a
//! [`super::Command`].

use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use serde_json::Value;

use super::{
    API_BASELINE, Access, AgentPolicy, Audience, CommandReceipt, Consent, ErrorCode, Stability,
    Validate, Workflow, WriteEffect,
};
use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::Result;
use crate::platform::api::interactive::InteractiveReads;

/// How long a write may hold the writer of a database. The budgets are for x86; on the Raspberry Pi
/// of the stand they are ×2,2 ([`Hold::budget_on`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// ≤ 200 ms: every writing call by a user.
    Click,
    /// ≤ 1 s: a call that posted a document whose type its metadata declares heavy
    /// ([`crate::meta::DocumentTypeMeta::heavy_posting`]: a row per employee, such as the payroll
    /// of a month and its first half; measured 0,31–0,43 s for a staff of ≈ 200 people, within the
    /// second allowed for a heavy document). No method declares this class (a compile-time assert,
    /// `usecase::method`): the engine widens the class of a call that posted such a document
    /// (`crate::platform::steps::note_heavy`).
    Heavy,
    /// ≤ 1 s: a step of a [`Job`] that splits its work by the budget (a repost, an import, the demo
    /// data). Only a job declares it ([`Job::STEP_HOLD`]); a use case with it does not compile (a
    /// compile-time assert, `usecase::method`).
    Step,
    /// A closed list of the core, measured by kind ([`LongHold`]).
    Long(LongHold),
    /// ≤ 5 ms: a reset of what is remembered, a service write.
    Memo,
}

/// The long holds of the core ([`Hold::Long`]): units of the books that no budget can split.
/// Sealed: only the engine can name one (`engine-seal`: `long_hold_in_module`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LongHold(LongKind);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LongKind {
    MonthClosing,
    OrgSetup,
    DemoPart,
}

impl LongHold {
    /// A month of the closing: one accounting operation (≈ 14 s on the largest database).
    pub(crate) const MONTH_CLOSING: LongHold = LongHold(LongKind::MonthClosing);
    /// Setting up an organization (the chart, the policy and the opening balances in one go).
    pub(crate) const ORG_SETUP: LongHold = LongHold(LongKind::OrgSetup);
    /// A part of a demo data template: a unit of a module's generator (the salary payment of a day,
    /// the payroll of a month, a part of the end of a month) that no cursor can split, because its
    /// state lives in the module that owns it and the next part reads what it wrote. No job
    /// declares this class: the demo data jobs declare [`Hold::Step`] and split the parts by its
    /// budget, and the engine widens a step that ran a part to this class
    /// (`crate::platform::demo::Demo::run_part`, `crate::platform::steps::note_part`). So one part
    /// may hold the writer up to the measured budget of the class; beyond that, the warning names
    /// the part (`crate::platform::steps::holds`). The `x-hold` of these jobs is derived from the
    /// same fact (`crate::app::App::runs_demo_parts`).
    pub(crate) const DEMO_PART: LongHold = LongHold(LongKind::DemoPart);

    /// The code of the kind (`x-hold`).
    pub const fn code(self) -> &'static str {
        match self.0 {
            LongKind::MonthClosing => "LONG_MONTH_CLOSING",
            LongKind::OrgSetup => "LONG_ORG_SETUP",
            LongKind::DemoPart => "LONG_DEMO_PART",
        }
    }
}

/// The budget of [`LongHold::DEMO_PART`], measured in a release build (`seed-demo --volume full`,
/// the time of every part from `RUST_LOG=engine::platform::demo=trace`, on 32 cores at a load of
/// 29–49). `demo_it_diia` through 2026-11 has 4 188 parts; the longest takes 15,3 с (the volume day
/// of the staff of ≈ 200 people: hires, leaves, the advance, the acts and the payments of the day),
/// and the payroll of a month takes 7,8–8,7 с. `demo_trade` through 2025-03 has 1 280 parts; the
/// longest takes 2,8 с (the registration in ЄРПН). 20 с is the longest plus a third; making these
/// parts faster is a matter for the speed of posting, not for this class.
const DEMO_PART_BUDGET: Duration = Duration::from_secs(20);

impl Hold {
    /// The budget of the class on x86.
    pub const fn budget(self) -> Duration {
        match self {
            Hold::Click => Duration::from_millis(200),
            Hold::Heavy | Hold::Step => Duration::from_secs(1),
            Hold::Long(LongHold(LongKind::MonthClosing)) => Duration::from_secs(30),
            Hold::Long(LongHold(LongKind::OrgSetup)) => Duration::from_secs(10),
            Hold::Long(LongHold(LongKind::DemoPart)) => DEMO_PART_BUDGET,
            Hold::Memo => Duration::from_millis(5),
        }
    }

    /// The wider of two classes: the one with the larger budget.
    pub fn wider(self, other: Hold) -> Hold {
        if other.budget() > self.budget() {
            other
        } else {
            self
        }
    }

    /// The budget on a machine `slower` times slower than x86 (the Pi: 2,2).
    pub fn budget_on(self, slower: f64) -> Duration {
        self.budget().mul_f64(slower.max(1.0))
    }

    /// The code of the class (`x-hold`, the request log).
    pub const fn code(self) -> &'static str {
        match self {
            Hold::Click => "CLICK",
            Hold::Heavy => "HEAVY",
            Hold::Step => "STEP",
            Hold::Long(l) => l.code(),
            Hold::Memo => "MEMO",
        }
    }

    /// Every class a method declares, for explaining the codes of `x-hold`. [`Hold::Heavy`] is not
    /// among them: it is the class of a call that posted a heavy document type, and no method
    /// declares it. Private to the engine like the constants of [`LongHold`]; otherwise a module
    /// could take a long class from the list (`engine-seal`: `long_hold_in_module`).
    pub(crate) const ALL: [Hold; 6] = [
        Hold::Click,
        Hold::Step,
        Hold::Long(LongHold::MONTH_CLOSING),
        Hold::Long(LongHold::ORG_SETUP),
        Hold::Long(LongHold::DEMO_PART),
        Hold::Memo,
    ];

    /// The class by its code ([`Hold::code`]), for tests only (the feature `test-stubs`). In a
    /// product build a module cannot obtain a long class, not even at run time (`engine-seal`:
    /// `long_hold_in_module`).
    #[cfg(any(test, feature = "test-stubs"))]
    pub fn of_code(code: &str) -> Option<Hold> {
        Hold::ALL.into_iter().find(|h| h.code() == code)
    }

    /// A short Ukrainian explanation of the code for `rpc.discover`.
    pub const fn explain(self) -> &'static str {
        match self {
            Hold::Click => "Звичайний виклик: до 200 мс",
            // Not a code of `x-hold` (no method declares it, [`Hold::ALL`]); it appears in the
            // request log, `writeHoldClass`.
            Hold::Heavy => "Проведення важкого документа (рядок на людину штату): до 1 с",
            Hold::Step => "Крок довгої операції, що ділить роботу за бюджетом: до 1 с",
            Hold::Long(LongHold(LongKind::MonthClosing)) => {
                "Закриття одного місяця — одна облікова операція: до 30 с, інші записи чекають"
            }
            Hold::Long(LongHold(LongKind::OrgSetup)) => {
                "Створення організації (план рахунків, облікова політика): до 10 с, інші записи чекають"
            }
            Hold::Long(LongHold(LongKind::DemoPart)) => {
                "Крок демо-даних: частини шаблону ділить бюджет кроку, одна неподільна частина — до 20 с, інші записи чекають"
            }
            Hold::Memo => "Службовий запис: до 5 мс",
        }
    }
}

/// The area a [`Job`] reserves: an organization and its months. While the job runs, anybody else
/// who tries to close or reopen those months or to change the lock date of the organization is
/// rejected with the text of the job. Posting documents there is not rejected: it is ordinary work,
/// and the check of the conditions before every step sees it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Scope {
    pub org: Option<kernel::Id>,
    pub months: Vec<kernel::Period>,
}

impl Scope {
    /// Whether the area includes month `period` of organization `org` (an area without an
    /// organization includes every organization).
    pub fn holds(&self, org: &kernel::Id, period: kernel::Period) -> bool {
        self.org.is_none_or(|o| o == *org) && self.months.contains(&period)
    }

    /// Whether the area includes any month of `org` from `from` through `through` (both inclusive;
    /// `None` means no bound), the months that a change of the lock date locks or unlocks.
    pub fn holds_between(
        &self,
        org: &kernel::Id,
        from: Option<kernel::Period>,
        through: Option<kernel::Period>,
    ) -> bool {
        self.org.is_none_or(|o| o == *org)
            && self
                .months
                .iter()
                .any(|m| from.is_none_or(|f| *m >= f) && through.is_none_or(|t| *m <= t))
    }

    /// Whether two areas share a month of an organization.
    pub fn overlaps(&self, other: &Scope) -> bool {
        let orgs = match (self.org, other.org) {
            (Some(a), Some(b)) => a == b,
            _ => true,
        };
        orgs && self.months.iter().any(|m| other.months.contains(m))
    }
}

/// The plan of a [`Job`]: how many steps and where the first starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan<C> {
    pub total: u64,
    pub start: C,
}

/// Why a [`Job`] stopped before a step (a condition broken by another write, a right revoked): a
/// Ukrainian text the screen of the task shows.
#[derive(Debug, Clone, PartialEq, Eq)]
#[repr(transparent)]
pub struct StopReason(pub String);

/// The budget of one step of a [`Job`] (its [`Hold`]): when the step began and how many units of
/// work (the documents of a repost) it may take. A step that splits its work stops taking more once
/// [`Budget::enough`]. The allowance follows what the steps of the same task have cost so far
/// (`crate::platform::steps`: the whole hold of a step, including its work, journal, seal and
/// commit, divided by the units it took), so a step keeps the writer within its class with a
/// margin. The first step of a task has nothing measured yet and works for a quarter of the budget.
/// A step of a fixed size ([`Budget::fixed`], an application built with `CoreBuilder::step_units`)
/// takes its units regardless of the time, so the steps and what they write are the same on every
/// run and machine. Only tests build one: both exist only with the feature `test-stubs`, which only
/// `[dev-dependencies]` turn on (`cargo xtask check-deps`), so a production build has no fixed
/// step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Budget {
    pub hold: Hold,
    started: Instant,
    allowance: Option<u64>,
    slower: f64,
    /// The step takes [`Budget::allowance`] units regardless of the time ([`Budget::fixed`]).
    fixed: bool,
}

impl Budget {
    /// The budget of a step of class `hold` that begins now, with nothing measured (on x86).
    pub fn start(hold: Hold) -> Budget {
        Budget::paced(hold, None, 1.0)
    }

    /// The budget of a step that begins now: at most `allowance` units (`None` if nothing is
    /// measured yet), on a machine `slower` times slower than x86 ([`Hold::budget_on`]).
    pub fn paced(hold: Hold, allowance: Option<u64>, slower: f64) -> Budget {
        Budget {
            hold,
            started: Instant::now(),
            allowance,
            slower,
            fixed: false,
        }
    }

    /// The budget of a step of class `hold` that takes `units` units of work (at least one)
    /// regardless of the time: no clock decides where it stops ([`Budget::time_limit`] is `None`).
    /// For tests only (the feature `test-stubs`, [`Budget`]).
    #[cfg(any(test, feature = "test-stubs"))]
    pub fn fixed(hold: Hold, units: u64) -> Budget {
        Budget {
            allowance: Some(units.max(1)),
            fixed: true,
            ..Budget::start(hold)
        }
    }

    /// How long the step has run.
    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// The units the step may take (`None` if nothing is measured yet).
    pub fn allowance(&self) -> Option<u64> {
        self.allowance
    }

    /// Whether the step should take no more work after `taken` units: the allowance is reached, or
    /// the work alone has used its share of the budget. The share is three quarters with an
    /// allowance (a safety net for a unit much more expensive than the measured ones) and a quarter
    /// without one (the journal, the seal and the commit of a step grow with its work and are not
    /// measured yet).
    pub fn enough(&self, taken: u64) -> bool {
        self.allowance.is_some_and(|a| taken >= a)
            || self.time_limit().is_some_and(|t| self.elapsed() >= t)
    }

    /// How long the work of the step may run ([`Budget::share`]); `None` for a step of a fixed
    /// size ([`Budget::fixed`]): its units alone bound it.
    pub fn time_limit(&self) -> Option<Duration> {
        (!self.fixed).then(|| self.share())
    }

    /// How long the work of the step may run: three quarters of the budget of its class with an
    /// allowance, a quarter without one ([`Budget::enough`]).
    pub fn share(&self) -> Duration {
        let budget = self.hold.budget_on(self.slower);
        match self.allowance {
            Some(_) => budget.mul_f64(0.75),
            None => budget / 4,
        }
    }
}

/// What a step of a [`Job`] gave: the cursor of the next step, or the result of the whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next<C, O> {
    More(C),
    Done(O),
}

/// A long write (module docs; the machinery is in `crate::platform::steps`): steps with a cursor,
/// each a short transaction of [`Job::STEP_HOLD`], with the area reserved and the conditions and
/// the rights of the user who started it checked again before every step. A job is registered with
/// [`crate::app::ModuleBuilder::job`]. Its method starts it (`x-kind: JOB`), `job.get` shows it and
/// `job.cancel` stops it. **It is the only way to write for longer than one call**. Its constants
/// are those of a [`super::Command`]; it has no dry run (`x-dryRun: NEVER`), because a dry run
/// would hold the writer for the whole operation, which is the very thing a job avoids.
pub trait Job: Send + Sync + 'static {
    /// See [`super::Command::NAME`].
    const NAME: &'static str;
    /// See [`super::Command::DESCRIPTION`].
    const DESCRIPTION: &'static str;
    /// See [`super::Command::DETAILS`].
    const DETAILS: &'static str = "";
    /// See [`super::Command::ACCESS`]: checked when the job starts and again before every step.
    const ACCESS: Access;
    /// See [`super::Command::AGENT`].
    const AGENT: AgentPolicy = AgentPolicy::ByEffect;
    /// See [`super::Command::EFFECT`]: required, without the variant «nothing».
    const EFFECT: WriteEffect;
    /// The journal group of its steps; `None` derives it from the method name.
    const AUDIT_KIND: Option<crate::audit::AuditKind> = None;
    /// The hold of one step.
    const STEP_HOLD: Hold;
    /// See [`super::Command::LABELS`].
    const LABELS: &'static [(&'static str, &'static str)] = &[];
    /// See [`super::Command::HINTS`].
    const HINTS: &'static [(&'static str, &'static str)] = &[];
    /// See [`super::Command::ERRORS`].
    const ERRORS: &'static [ErrorCode] = &[];
    /// See [`super::Command::AUDIENCE`].
    const AUDIENCE: Audience = Audience::Public;
    /// See [`super::Command::STABILITY`].
    const STABILITY: Stability = Stability::Stable;
    /// See [`super::Command::SINCE`].
    const SINCE: &'static str = API_BASELINE;
    /// See [`super::Command::WORKFLOW`].
    const WORKFLOW: Workflow = Workflow::NONE;
    /// See [`super::Command::TITLE`]: also the title of the task («Закриття року[ {year}]»).
    const TITLE: Option<&'static str> = None;
    /// See [`super::Command::CONSENT`].
    const CONSENT: Consent = Consent::None;
    /// See [`super::Command::API_ONLY`].
    const API_ONLY: Option<&'static str> = None;
    /// The input, validated when the job starts and again before every step, from the params kept
    /// with the task.
    type Input: Validate;
    /// Where the next step begins (with what the steps so far gathered for the result).
    type Cursor: Serialize + DeserializeOwned;
    /// The receipt of the whole job ([`CommandReceipt`]): kept with the task, the full answer
    /// made from it by [`Job::respond`] (`job.get`, and the answer of its method).
    type Output: CommandReceipt;

    /// The JSON Schema of the full answer ([`Job::respond`]).
    fn result_schema() -> Option<Value> {
        None
    }

    /// Builds the full response of the job from its receipt, reading a snapshot (see
    /// [`super::Command::respond`]). By default it returns the receipt itself.
    fn respond(&self, done: &Self::Output, ctx: &dyn InteractiveReads) -> Result<Value> {
        let _ = ctx;
        Ok(serde_json::to_value(done)?)
    }

    /// The area the operation reserves.
    fn scope(&self, input: &Self::Input) -> Scope;

    /// The plan, read as a computation; an error rejects the start (nothing is reserved).
    fn plan(&self, input: &Self::Input, ctx: &ReadCtx<'_>) -> Result<Plan<Self::Cursor>>;

    /// Checks the conditions of the step at `at` again before it runs: `Err(StopReason)` stops the
    /// job (what the steps so far did remains).
    fn precheck(
        &self,
        input: &Self::Input,
        at: &Self::Cursor,
        ctx: &ReadCtx<'_>,
    ) -> Result<std::result::Result<(), StopReason>>;

    /// One step from `from`, within `budget`.
    fn step(
        &self,
        input: &Self::Input,
        from: Self::Cursor,
        ctx: &mut WriteCtx<'_>,
        budget: &Budget,
    ) -> Result<Next<Self::Cursor, Self::Output>>;

    /// The work done when the next step begins at `at`, in the units of [`Plan::total`] (for a
    /// repost, documents); `None` if the plan counts steps.
    fn progress(&self, at: &Self::Cursor) -> Option<u64> {
        let _ = at;
        None
    }

    /// The Ukrainian title of the journal operation for the step at `at`; `None` uses the
    /// description with the step number.
    fn step_title(&self, input: &Self::Input, at: &Self::Cursor) -> Option<String> {
        let _ = (input, at);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A part of the demo data has a separate long class, measured and wider than a step (a month
    /// of the closing is wider still), and the explanation of `x-hold` gives the measured number. A
    /// step splits its work by the budget of its declared class ([`Budget::share`]).
    #[test]
    fn a_part_of_the_demo_data_is_a_long_class_wider_than_a_step() {
        let part = Hold::Long(LongHold::DEMO_PART);
        assert_eq!(Hold::of_code("LONG_DEMO_PART"), Some(part));
        assert_eq!(part.budget(), DEMO_PART_BUDGET);
        assert_eq!(Hold::Step.wider(part), part);
        let month = Hold::Long(LongHold::MONTH_CLOSING);
        assert_eq!(part.wider(month), month);
        assert!(
            part.explain()
                .contains(&format!("до {} с", DEMO_PART_BUDGET.as_secs())),
            "{}",
            part.explain()
        );
        assert_eq!(Budget::start(Hold::Step).share(), Hold::Step.budget() / 4);
        assert_eq!(
            Budget::paced(Hold::Step, Some(3), 2.0).share(),
            Hold::Step.budget().mul_f64(2.0 * 0.75)
        );
    }

    /// A step of a fixed size takes its units, at least one, regardless of the time: no clock stops
    /// it.
    #[test]
    fn a_step_of_a_fixed_size_is_bounded_by_its_units_alone() {
        let b = Budget::fixed(Hold::Step, 3);
        std::thread::sleep(Hold::Step.budget() / 4 + Duration::from_millis(20));
        assert_eq!(b.time_limit(), None);
        assert_eq!(b.allowance(), Some(3));
        assert!(!b.enough(2));
        assert!(b.enough(3));
        assert_eq!(Budget::fixed(Hold::Step, 0).allowance(), Some(1));
        // A paced step is bounded by its share of the budget too.
        assert_eq!(
            Budget::start(Hold::Step).time_limit(),
            Some(Hold::Step.budget() / 4)
        );
    }
}
