//! `demo.seed {template?, year?, volume?, through?, months?, accountingStart?, analytics?}` creates
//! the company of a template (`demo.template.list`; `demo_trade` by default).
//!
//! * `volume: "OFF"` (the default) is the story: a year of operations in every module it needs,
//!   closing the months and the year (by default the last finished year); the current year is
//!   seeded up to the last finished month and is not closed. The answer has no volume fields.
//!   `through: "YYYY-MM"` is the last month of the story (a finished month; its year is the year of
//!   the demo, closed only with December): the same database on any later day
//!   (`templates::story_limit`).
//! * `volume: "SMOKE" | "FULL"` is the story plus the volume layer on a calendar from January of
//!   the template's first year to `through` (`YYYY-MM` or `YYYY-MM-DD`, yesterday by default);
//!   `months` limits the months of this call (0: the setup only), and `demo.extend` continues.
//!   `year` is not given with a volume.
//! * `accountingStart: "MID_YEAR"` keeps the books in the program from 1 July of the year
//!   (`templates::Start`): the opening balances on 30 June, the months from July; the story only (a
//!   volume database starts in January of the template's first year).
//! * `analytics: false` gives the same database without the parts that write the labels of
//!   management accounting (the types of R with their values and rules where they are sets, not
//!   cost objects, `engine::demo::DemoPart::labels`; `demo_it_diia`: «Проєкти»): the run B of the
//!   gate A/B of a case on a demo database (the same regulated numbers without the module
//!   «Проєкти»). If absent, it is `true`.

//!
//!
//! A long write (M6, `engine::platform::steps`): the call starts a task whose steps run the units
//! of the seeding (a part, the closing of a month, the end), each step in its own transaction
//! within the budget of a step (`Hold::Step`; a step that closes a month holds the writer as a
//! month of the closing does). The users of the database work between the steps. Invalid parameters
//! and a second seeding are rejected before the task starts. When called from code
//! (`system.reset {seedDemo}`), the steps are savepoints of the caller's transaction.
use engine::access::ADMIN_BASES;
use engine::demo::{Cutoff, Volume};
use engine::prelude::*;
use engine::usecase::{Access, Budget, Consent, Hold, Job, Next, Plan, Scope, StopReason};
use serde::{Deserialize, Serialize};

use crate::scenario::{self, Ran, Session};
use crate::templates::{self, DemoTemplate, Start};

engine::input! {
    #[derive(Debug)]
    pub struct DemoSeedInput {
        template: ["trim", {"one_of": DemoTemplate}],
        year: "integer",
        volume: ["trim", {"one_of": Volume}],
        through: ["trim", "string"],
        months: ["integer", {"min_number": 0}],
        accountingStart: ["trim", {"one_of": Start}],
        analytics: [{"default": true}, "boolean"],
    }
}

/// The seeding's title in the journal of changes.
pub const SEED_TITLE: &str = "Заповнено демо-даними";

pub struct DemoSeed;

/// The parameters as the plan resolved them: the same seeding regardless of the day its steps run.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SeedSpec {
    /// The story of `year` up to month `through` (volume off).
    #[serde(rename_all = "camelCase")]
    Story {
        template: String,
        year: i32,
        through: u32,
        mid_year: bool,
        /// Whether the parts of the labels of R run (`analytics`).
        #[serde(default = "labels_on")]
        labels: bool,
    },
    /// A volume database up to the cutoff `through`; at most `months` months of its calendar.
    #[serde(rename_all = "camelCase")]
    Volume {
        template: String,
        volume: Volume,
        through: String,
        months: Option<u32>,
        /// Whether the parts of the labels of R run (`analytics`).
        #[serde(default = "labels_on")]
        labels: bool,
    },
}

/// The `labels` default for a spec saved before the field existed.
fn labels_on() -> bool {
    true
}

/// Where the seeding is between its steps.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeedCursor {
    spec: SeedSpec,
    /// The session of the story or of the setup of a volume database; `None` if there is nothing
    /// yet (the first step creates the organization), or if the calendar of a volume database runs
    /// from the session it saved.
    session: Option<Box<Session>>,
    /// A volume database: the setup is done and the calendar is running.
    calendar: bool,
    /// Units done (the story) or days seeded (a volume database).
    done: u64,
    /// Calendar months finished (a volume database; compared with `months`).
    months: u32,
    /// A step of the calendar has run (`calendar::Limit::continued`).
    #[serde(default)]
    stepped: bool,
}

/// Checks and resolves the parameters, reporting field errors before the task starts.
fn resolve(input: &DemoSeedInput, ctx: &ReadCtx<'_>) -> Result<(SeedSpec, u64)> {
    let code = input
        .template
        // saturate: no template: the trading company, the default of the method (its schema)
        .map_or(DemoTemplate::Trade, |t| t.get())
        .code();
    // Checked before anything else in the parameters: without the reference data no template is
    // seeded.
    if let Some(why) = ctx.app().demo_data_refusal_in(ctx)? {
        return Err(Error::business(why));
    }
    // saturate: no volume: the story of a year
    let volume = input.volume.map(|v| v.get()).unwrap_or_default();
    // saturate: no start: from 1 January
    let start = input.accounting_start.map(|s| s.get()).unwrap_or_default();
    if volume.is_on() {
        if start != Start::YearStart {
            return Err(Error::field(
                "accountingStart",
                "Демо-дані з обсягом починаються з 1 січня першого року шаблону: початок обліку посеред року — лише без обсягу (volume: OFF)",
            ));
        }
        if input.year.is_some() {
            return Err(Error::field(
                "year",
                "Рік задається лише без обсягу (volume: OFF): демо-дані з обсягом починаються з першого року шаблону",
            ));
        }
        let months = input
            .months
            .map(|m| {
                u32::try_from(m).map_err(|_| {
                    Error::field(
                        "months",
                        format!("Кількість місяців {m} поза допустимим діапазоном"),
                    )
                })
            })
            .transpose()?;
        let template = scenario::usable(ctx.app(), code)?;
        let through = scenario::cutoff(template, input.through.as_deref(), ctx.today())?;
        scenario::refuse_twice(ctx, template.org_code, template.org_name)?;
        let from = templates::volume_start(template).first_day();
        let days = (through.last_date() - from).num_days() + 1;
        let spec = SeedSpec::Volume {
            template: code.to_string(),
            volume,
            through: through.to_string(),
            months,
            labels: input.analytics,
        };
        // saturate: a span of days, not negative
        return Ok((spec, u64::try_from(days.max(0)).unwrap_or(0)));
    }
    if input.months.is_some() {
        return Err(Error::field(
            "months",
            "Кількість місяців задається лише з обсягом демо-даних (volume: SMOKE або FULL)",
        ));
    }
    let year = input
        .year
        .map(|y| {
            i32::try_from(y)
                .map_err(|_| Error::field("year", format!("Рік {y} поза допустимим діапазоном")))
        })
        .transpose()?;
    let template = scenario::usable(ctx.app(), code)?;
    let (year, through) =
        scenario::story_span(template, year, input.through.as_deref(), start, ctx.today())?;
    scenario::refuse_twice(ctx, template.org_code, template.org_name)?;
    let units = scenario::story_units(ctx.app(), template, through, start, input.analytics)?;
    let spec = SeedSpec::Story {
        template: code.to_string(),
        year,
        through,
        mid_year: start == Start::MidYear,
        labels: input.analytics,
    };
    Ok((spec, units))
}

impl Job for DemoSeed {
    const NAME: &'static str = "demo.seed";
    const DESCRIPTION: &'static str = "Заповнити базу демо-даними: рік операцій вигаданого підприємства із закриттям місяців і року";
    /// Thousands of documents of a fictional company in this database: an action on the database,
    /// like `system.reset`, which calls it (`special:admin_bases`).
    const ACCESS: Access = Access::special(&ADMIN_BASES);
    /// The demo data exist already (or the template is unknown).
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[engine::usecase::ErrorCode::Business];
    const DETAILS: &'static str = "Рік операцій вигаданого підприємства шаблону (назви й роки — demo.template.list) із закриттям місяців і року (поточний рік — до останнього завершеного місяця, без закриття року); through (РРРР-ММ) — останній місяць операцій, будь-який завершений місяць: та сама база в будь-який наступний день; рік закривається лише з межею грудня. З обсягом (smoke — удесятеро менше, full — повний): та сама історія й сотні згенерованих документів кожного виду від першого року шаблону до through (типово — вчора), місяць межі відкритий; months — місяців за виклик, далі — demo.extend. accountingStart: YEAR_START — облік з 1 січня (типово), MID_YEAR — з 1 липня року демо-даних (лише без обсягу): вступні залишки на 30 червня, місяці з липня, перший рік у програмі неповний. analytics: false — та сама база без частин, що заводять аналітику управлінського обліку (у demo_it_diia — вид «Проєкт», його значення й правило): документи проводяться без неї, регламентовані числа ті самі; типово true. Довга операція: кроками — частинами шаблону, закриттями місяців, кожен крок — окрема транзакція; між кроками інші люди бази працюють. Стан і поступ — job.get, скасування — job.cancel (зроблені кроки лишаються).";
    const TITLE: Option<&'static str> = Some("Заповнення демо-даними");
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("template", "Шаблон демо-даних"),
        ("year", "Рік демо-даних"),
        ("volume", "Обсяг демо-даних"),
        ("through", "Демо-дані до"),
        ("months", "Місяців за виклик"),
        ("accountingStart", "Початок обліку"),
        ("analytics", "Аналітика управлінського обліку"),
    ];
    const CONSENT: Consent = Consent::Ask("Заповнити базу демонстраційними даними за рік");
    /// The seeding is an operation of «База» in the journal of changes.
    const AUDIT_KIND: Option<engine::audit::AuditKind> = Some(engine::audit::AuditKind::Base);
    /// Thousands of documents of a fictional company: an action on the database.
    const EFFECT: WriteEffect = WriteEffect::Admin;
    /// A step: the parts of the template share its budget. The engine widens a step that ran a part
    /// to `LONG_DEMO_PART` (`engine::platform::demo::Demo::run_part`: one part that no cursor
    /// divides holds the writer up to the measured budget of that class; over it, a warning names
    /// the part), and a closing of a month inside it to the class of `closing.month.close`
    /// (`engine::platform::steps::note_nested`); `x-hold` is derived from the same
    /// (`engine::app::App::runs_demo_parts`). A module names no long class.
    const STEP_HOLD: Hold = Hold::Step;
    type Input = DemoSeedInput;
    type Cursor = SeedCursor;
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

    /// The whole database: a new organization and its books.
    fn scope(&self, _input: &DemoSeedInput) -> Scope {
        Scope::default()
    }

    /// The parameters checked, a second seeding refused; the units of the story or the days of the
    /// calendar (the progress).
    fn plan(&self, input: &DemoSeedInput, ctx: &ReadCtx<'_>) -> Result<Plan<SeedCursor>> {
        let (spec, total) = resolve(input, ctx)?;
        Ok(Plan {
            total,
            start: SeedCursor {
                spec,
                session: None,
                calendar: false,
                done: 0,
                months: 0,
                stepped: false,
            },
        })
    }

    /// What the database holds is the seeding's own: no other write can break a condition of the
    /// seeding.
    fn precheck(
        &self,
        _input: &DemoSeedInput,
        _at: &SeedCursor,
        _ctx: &ReadCtx<'_>,
    ) -> Result<std::result::Result<(), StopReason>> {
        Ok(Ok(()))
    }

    fn step(
        &self,
        _input: &DemoSeedInput,
        mut at: SeedCursor,
        ctx: &mut WriteCtx<'_>,
        budget: &Budget,
    ) -> Result<Next<SeedCursor, crate::Seeded>> {
        // The first unit of a step always runs; the next ones while the budget lets them.
        let mut more = |units: u32| !budget.enough(u64::from(units));
        match at.spec.clone() {
            SeedSpec::Story {
                template,
                year,
                through,
                mid_year,
                labels,
            } => {
                let session = match at.session.take() {
                    Some(s) => *s,
                    None => {
                        let template = scenario::usable(ctx.app(), &template)?;
                        let start = if mid_year {
                            Start::MidYear
                        } else {
                            Start::YearStart
                        };
                        scenario::begin_story(ctx, template, year, through, start, labels)?
                    }
                };
                let (ran, units) = scenario::run_story(ctx, session, &mut more)?;
                at.done += u64::from(units);
                match ran {
                    Ran::More(s) => {
                        at.session = Some(s);
                        Ok(Next::More(at))
                    }
                    Ran::Done(seeded) => Ok(Next::Done(seeded)),
                }
            }
            SeedSpec::Volume {
                template,
                volume,
                through,
                months,
                labels,
            } => {
                if !at.calendar {
                    let session = match at.session.take() {
                        Some(s) => *s,
                        None => {
                            let template = scenario::usable(ctx.app(), &template)?;
                            let cutoff = Cutoff::parse(&through).ok_or_else(|| {
                                Error::internal(format!("межа демо-даних «{through}»"))
                            })?;
                            scenario::begin_volume(ctx, template, volume, cutoff, labels)?
                        }
                    };
                    match scenario::run_setup(ctx, session, &mut more)?.0 {
                        Ran::More(s) => {
                            at.session = Some(s);
                            return Ok(Next::More(at));
                        }
                        Ran::Done(()) => at.calendar = true,
                    }
                    if months == Some(0) {
                        return Ok(Next::Done(scenario::extend_summary(ctx, false)?));
                    }
                    if budget.enough(1) {
                        return Ok(Next::More(at));
                    }
                }
                let left = months.map(|m| m.saturating_sub(at.months));
                let ran = scenario::extend_part(
                    ctx,
                    Some(&through),
                    crate::scenario::calendar::Limit {
                        months: left,
                        days: budget
                            .allowance()
                            // saturate: an allowance never reaches u32::MAX days
                            .map(|a| u32::try_from(a).unwrap_or(u32::MAX)),
                        budget: budget.time_limit(),
                        continued: at.stepped,
                    },
                )?;
                at.stepped = true;
                at.months += ran.months;
                let (seeded, _) = scenario::extend_span(&ctx.read(), Some(&through))?;
                let from =
                    templates::volume_start(scenario::usable(ctx.app(), &template)?).first_day();
                // saturate: the seeded day is never before the first
                at.done = u64::try_from((seeded - from).num_days() + 1).unwrap_or(0);
                if ran.complete || left.is_some_and(|l| ran.months >= l) {
                    return Ok(Next::Done(scenario::extend_summary(ctx, ran.complete)?));
                }
                Ok(Next::More(at))
            }
        }
    }

    /// Story units done, or days of a volume database seeded.
    fn progress(&self, at: &SeedCursor) -> Option<u64> {
        Some(at.done)
    }

    /// Every step of the seeding is the same line of the journal, the seeding (`params.job` ties
    /// them together).
    fn step_title(&self, _input: &DemoSeedInput, _at: &SeedCursor) -> Option<String> {
        Some(SEED_TITLE.to_string())
    }
}
