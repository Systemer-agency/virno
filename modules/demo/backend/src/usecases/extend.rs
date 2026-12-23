//! `demo.extend {through?, months?, days?, budgetMs?}` continues the database's volume data
//! (`demo.seed {volume: "SMOKE" | "FULL"}`) from its cursor to `through` (`YYYY-MM` or
//! `YYYY-MM-DD`, yesterday by default): at most `months` months and at most `days` steps (a step is
//! a day or the end of a month, that is, its closing), and no step starts after `budgetMs`
//! milliseconds of the task. It is a long write (M6, `engine::platform::steps`): its steps run one
//! after another, each in its own transaction within the budget of a step (`Hold::Step`; the least
//! a step takes is a part of a day, of a month end or of a closing: `Cursor::part`; a step that
//! closes a month holds the writer as a month of the closing does). The users of the database work
//! between the steps. The stop falls between two parts and is never a cutoff, so a database
//! extended in any number of steps is the same as one seeded at once.

use engine::access::ADMIN_BASES;
use engine::prelude::*;
use engine::usecase::{Access, Budget, Consent, Hold, Job, Next, Plan, Scope, StopReason};
use serde::{Deserialize, Serialize};

use crate::scenario::calendar::Limit;

engine::input! {
    #[derive(Debug)]
    pub struct DemoExtendInput {
        through: ["trim", "string"],
        months: ["integer", {"min_number": 0}],
        days: ["integer", {"min_number": 1}],
        budgetMs: ["integer", {"min_number": 1}],
    }
}

pub struct DemoExtend;

/// Where the extension is: what the steps so far did, against the limits of the task.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtendCursor {
    /// The last date whose parts had run when the task started.
    from: Date,
    /// The last date whose parts have run.
    at: Date,
    months: u32,
    steps: u32,
    spent_ms: u64,
    /// A step has run (`calendar::Limit::continued`).
    #[serde(default)]
    stepped: bool,
}

/// An input limit as a count.
fn count(field: &str, value: Option<i64>) -> Result<Option<u32>> {
    value
        .map(|m| {
            u32::try_from(m).map_err(|_| {
                Error::field(field, format!("Значення {m} поза допустимим діапазоном"))
            })
        })
        .transpose()
}

impl Job for DemoExtend {
    const NAME: &'static str = "demo.extend";
    /// Why there is no screen for it (`x-apiOnly`).
    const API_ONLY: Option<&'static str> = Some(
        "Демо-базу з екрана «Бази» продовжує метод рівня сервера infobase.demo.extend; цей — для агента в межах відкритої бази",
    );
    const DESCRIPTION: &'static str = "Продовжити демо-базу з обсягом до вказаної дати";
    /// The next months of the volume database: the same action on the database as `demo.seed`.
    const ACCESS: Access = Access::special(&ADMIN_BASES);
    /// The database has no volume seeding, or one from another generator version.
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[engine::usecase::ErrorCode::Business];
    const DETAILS: &'static str = "Довга операція: продовжує базу з обсягом від курсора до through (типово — вчора) кроками — частинами днів і кінця місяця, закриттями, кожен крок — окрема транзакція; між кроками інші люди бази працюють. До months місяців, до days кроків; після budgetMs мс задачі новий крок не починається. complete: false — викликати ще. Стан і поступ — job.get, скасування — job.cancel (зроблені кроки лишаються).";
    const TITLE: Option<&'static str> = Some("Продовження демо-даних");
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("through", "Демо-дані до"),
        ("months", "Місяців за виклик"),
        ("days", "Кроків за виклик"),
        ("budgetMs", "Мс на виклик"),
    ];
    const CONSENT: Consent = Consent::Ask("Дозаповнити демо-базу до вказаної дати");
    /// The next steps of the seeding are operations of «База» in the journal of changes.
    const AUDIT_KIND: Option<engine::audit::AuditKind> = Some(engine::audit::AuditKind::Base);
    /// Thousands of documents of a fictional company: an action on the database.
    const EFFECT: WriteEffect = WriteEffect::Admin;
    /// A step, like that of `demo.seed` (see its doc): the engine widens a step that ran a part of
    /// the template to `LONG_DEMO_PART` and derives `x-hold` from the same; a module names no long
    /// class.
    const STEP_HOLD: Hold = Hold::Step;
    type Input = DemoExtendInput;
    type Cursor = ExtendCursor;
    /// The receipt: the codes, months, dates and counts of the seeding.
    type Output = crate::Seeded;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<crate::SeedSummary>()
    }

    /// A summary of the seeded database, built from the receipt (the counts come from a scan of the
    /// database).
    fn respond(&self, done: &crate::Seeded, _ctx: &dyn InteractiveReads) -> Result<Value> {
        Ok(serde_json::to_value(done.summary()?)?)
    }

    /// The whole database: the seeding is not scoped to an organization's months.
    fn scope(&self, _input: &DemoExtendInput) -> Scope {
        Scope::default()
    }

    /// The days from the database's cursor to the cutoff (the progress counts dates).
    fn plan(&self, input: &DemoExtendInput, ctx: &ReadCtx<'_>) -> Result<Plan<ExtendCursor>> {
        let (from, through) = crate::scenario::extend_span(ctx, input.through.as_deref())?;
        Ok(Plan {
            // saturate: a span of days, not negative
            total: u64::try_from((through - from).num_days().max(0)).unwrap_or(0),
            start: ExtendCursor {
                from,
                at: from,
                months: 0,
                steps: 0,
                spent_ms: 0,
                stepped: false,
            },
        })
    }

    /// No other write can break a condition of the seeding: what the database holds is the
    /// seeding's own.
    fn precheck(
        &self,
        _input: &DemoExtendInput,
        _at: &ExtendCursor,
        _ctx: &ReadCtx<'_>,
    ) -> Result<std::result::Result<(), StopReason>> {
        Ok(Ok(()))
    }

    fn step(
        &self,
        input: &DemoExtendInput,
        mut at: ExtendCursor,
        ctx: &mut WriteCtx<'_>,
        budget: &Budget,
    ) -> Result<Next<ExtendCursor, crate::Seeded>> {
        let months = count("months", input.months)?;
        let days = count("days", input.days)?;
        let total = count("budgetMs", input.budget_ms)?.map(u64::from);
        let left = |limit: Option<u32>, done: u32| limit.map(|l| l.saturating_sub(done));
        // The limits of the task are used up: returns the summary of what is seeded.
        let spent = left(months, at.months) == Some(0)
            || left(days, at.steps) == Some(0)
            || total.is_some_and(|t| at.spent_ms >= t);
        if spent {
            return Ok(Next::Done(crate::scenario::extend_summary(ctx, false)?));
        }
        let allowance = budget
            .allowance()
            // saturate: an allowance never reaches u32::MAX days
            .map(|a| u32::try_from(a).unwrap_or(u32::MAX));
        let steps = match (left(days, at.steps), allowance) {
            (Some(d), Some(a)) => Some(d.min(a)),
            (d, a) => d.or(a),
        };
        let mut share = budget.time_limit();
        if let Some(t) = total {
            let rest = std::time::Duration::from_millis(t - at.spent_ms);
            // The remaining budget of the task also bounds the step: the smaller of the two
            // applies.
            share = Some(match share {
                Some(s) => s.min(rest),
                None => rest,
            });
        }
        let ran = crate::scenario::extend_part(
            ctx,
            input.through.as_deref(),
            Limit {
                months: left(months, at.months),
                days: steps,
                budget: share,
                continued: at.stepped,
            },
        )?;
        at.stepped = true;
        at.months += ran.months;
        at.steps += ran.steps;
        // saturate: a step never runs u64::MAX ms
        at.spent_ms += u64::try_from(budget.elapsed().as_millis()).unwrap_or(u64::MAX);
        at.at = crate::scenario::extend_span(&ctx.read(), input.through.as_deref())?.0;
        if ran.complete {
            return Ok(Next::Done(crate::scenario::extend_summary(ctx, true)?));
        }
        Ok(Next::More(at))
    }

    /// The days seeded since the start.
    fn progress(&self, at: &ExtendCursor) -> Option<u64> {
        // saturate: a span of days, not negative
        u64::try_from((at.at - at.from).num_days().max(0)).ok()
    }
}
