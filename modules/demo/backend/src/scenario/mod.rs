//! The driver of the templates (`engine::demo`): `demo.seed` checks the template, its modules and
//! the year, creates the organization of the template, runs the setup parts, then every seeded
//! month (its parts in order and the closing of the month), and closes the year at the end. For the
//! current year it seeds January to the last finished month, closes those months and leaves the
//! year open.
//!
//! Every part goes through the same RPC methods as the client (`catalog.save`, `doc.new`,
//! `doc.save`, `payroll.calculate`, `closing.month.close` …), so the demo exercises exactly what a
//! user does by hand. `demo.seed` is a long write. Its steps run the units of the seeding (a part,
//! the closing of a month, the end), each step in its own transaction within the step budget
//! ([`Session`], [`run_story`], [`run_setup`]). Between the steps the seeding session travels in
//! the cursor of the task, and a database seeded in any number of steps is the same as one seeded
//! at once, because the parts are functions of the session and the database.

pub mod calendar;

use engine::accounting::catalogs::ActivityRow;
use engine::core_catalogs::OrganizationData;
use engine::demo::{Cutoff, Demo, DemoState, Slot, Volume};
use engine::kinds::{Kved, Organization};
use engine::prelude::*;
use engine::typed::{Body, Kind, Ref, TableId, TypedRow};
use serde::{Deserialize, Serialize};

use crate::templates::{self, Template};

/// Result of `demo.seed` and `demo.extend` (the field docs are terse: the schema is published
/// twice in `rpc.discover`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "DemoSeedSummary")]
#[serde(rename_all = "camelCase")]
pub struct SeedSummary {
    pub org: Id,
    pub template: String,
    pub year: i32,
    /// The last seeded month (`YYYY-MM`).
    pub last_month: String,
    /// The story year is closed.
    pub year_closed: bool,
    pub documents: i64,
    pub closed_months: i64,
    /// `SMOKE` / `FULL`; absent with `volume: "OFF"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume: Option<Volume>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub through: Option<String>,
    /// The last seeded date; `demo.extend` continues from the next day.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    /// `true` once it is seeded up to the cutoff; if `false`, call `demo.extend` again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub complete: Option<bool>,
    /// The days of the cursor's month are done, and its closing is the next step.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub month_end: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counts: Option<SeedCounts>,
}

engine::receipt! {
    /// What a volume database holds (a part of the receipt of `demo.seed` / `demo.extend`).
    #[derive(PartialEq, Eq, schemars::JsonSchema)]
    #[schemars(rename = "DemoSeedCounts")]
    pub struct SeedCounts {
        pub documents: i64,
        pub counterparties: i64,
        pub items: i64,
        pub employees: i64,
    }
}

engine::receipt! {
    /// The receipt of `demo.seed` and `demo.extend`: what the call seeded, as the codes, months,
    /// dates and counts that it computed while holding the writer. Counting a database is a scan,
    /// so the response ([`Seeded::summary`]) is built from the receipt, not read again.
    #[derive(PartialEq, Eq)]
    pub struct Seeded {
        pub org: Id,
        pub template: engine::usecase::Code,
        pub year: i64,
        pub last_month: Period,
        pub year_closed: bool,
        pub documents: i64,
        pub closed_months: i64,
        /// `SMOKE` / `FULL`; `None` with the volume off.
        pub volume: Option<engine::usecase::Code>,
        pub from: Option<Period>,
        /// The cutoff (`YYYY-MM` or `YYYY-MM-DD`).
        pub through: Option<engine::usecase::Code>,
        pub cursor: Option<Date>,
        pub complete: Option<bool>,
        pub month_end: Option<bool>,
        pub counts: Option<SeedCounts>,
    }
}

impl Seeded {
    /// The response of the call: the summary of the seeded database (`DemoSeedSummary`).
    pub fn summary(&self) -> Result<SeedSummary> {
        Ok(SeedSummary {
            org: self.org,
            template: self.template.as_str().to_string(),
            // The receipt holds the year that the seeding took as `i32`, so it converts back.
            year: i32::try_from(self.year).map_err(Error::internal)?,
            last_month: self.last_month.to_string(),
            year_closed: self.year_closed,
            documents: self.documents,
            closed_months: self.closed_months,
            volume: self.volume.as_ref().and_then(|v| Volume::parse(v.as_str())),
            from: self.from.map(|p| p.to_string()),
            through: self.through.as_ref().map(|t| t.as_str().to_string()),
            cursor: self.cursor.map(|d| d.format("%Y-%m-%d").to_string()),
            complete: self.complete,
            month_end: self.month_end,
            counts: self.counts.clone(),
        })
    }
}

/// Returns the template `code` if some module of the application writes its parts
/// ([`templates::modules_of`]).
pub fn usable(app: &App, code: &str) -> Result<&'static Template> {
    let template = templates::find(code)
        .ok_or_else(|| Error::field("template", format!("Невідомий шаблон демо-даних «{code}»")))?;
    if templates::modules_of(app, template).is_empty() {
        return Err(Error::business(format!(
            "Для демо-даних «{}» потрібні модулі: {}",
            template.label,
            templates::NO_MODULES
        )));
    }
    Ok(template)
}

/// Where a seeding stands between the steps of `demo.seed`: its session and the next unit. The unit
/// is a part of the setup (`month` 0), a part of a month of the story, that month's closing (`part`
/// past the parts of the month) or the end (`month` past the story). A volume database runs its
/// setup the same way, then its calendar from the session it saves (`sys_demo_sessions`,
/// [`extend_part`]).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub template: String,
    pub org: Id,
    pub state: DemoState,
    /// The month whose parts run next (0 means the setup).
    pub month: u32,
    /// The number of units of that month that are done: its parts, then its closing.
    pub part: u32,
}

/// What the units of a step came to: the session to go on with, or the end of the seeding.
pub enum Ran<T> {
    More(Box<Session>),
    Done(T),
}

/// Returns the month of the story year `year` up to which template `code` is seeded
/// ([`templates::seeded_months`], or [`templates::story_limit`] with `through`), and the year. The
/// months are the same whatever day the steps run. Errors name the field.
pub fn story_span(
    template: &Template,
    year: Option<i32>,
    through: Option<&str>,
    start: templates::Start,
    today: Date,
) -> Result<(i32, u32)> {
    let (year, month) = match through {
        Some(through) => templates::story_limit(template, year, through, today)
            .map_err(|(field, message)| Error::field(field, message))?,
        None => {
            let year = year.unwrap_or_else(|| templates::template_default_year(template, today));
            if !(templates::FIRST_YEAR..=templates::LAST_YEAR).contains(&year) {
                return Err(Error::field(
                    "year",
                    format!(
                        "Демо-дані можна створити за {}–{} роки",
                        templates::FIRST_YEAR,
                        templates::LAST_YEAR
                    ),
                ));
            }
            let month = templates::seeded_months(template, year, today)
                .map_err(|m| Error::field("year", m))?;
            (year, month)
        }
    };
    if month < start.month() {
        return Err(Error::field(
            "accountingStart",
            format!(
                "Демо-дані з початком обліку 01.{:02}.{year} потребують завершених місяців від цієї дати: останній засіяний місяць — {year}-{month:02}",
                start.month()
            ),
        ));
    }
    Ok((year, month))
}

/// The first month of the story of `template` seeded to month `through` from `start`. A database
/// that starts on 1 July (`templates::Start::MidYear`) tells the months from July only, because the
/// organization's books in the program begin there (the opening balances on 30 June, which the
/// parts date with `Demo::opening_day`), whatever months the template's story has before.
fn story_first(template: &Template, through: u32, start: templates::Start) -> u32 {
    match start {
        templates::Start::YearStart => templates::first_month(template, through),
        templates::Start::MidYear => start.month(),
    }
}

/// The units of the story of `template` for `year` up to month `through` from `start`, with or
/// without the parts of the labels of R (`labels`): the setup parts, the parts and the closing of
/// every month, and the end. They measure the progress of `demo.seed`.
pub fn story_units(
    app: &App,
    template: &Template,
    through: u32,
    start: templates::Start,
    labels: bool,
) -> Result<u64> {
    let count = |slot: Slot| -> Result<u64> {
        let mut working = |_: Date| Ok(true);
        let mut n = 0;
        for p in app.demo_parts(template.code) {
            if p.part.runs_with_labels(labels)
                && p.part.runs(Volume::Off, slot, true, &mut working)?
            {
                n += 1;
            }
        }
        Ok(n)
    };
    let months = u64::from((through + 1).saturating_sub(story_first(template, through, start)));
    Ok(count(Slot::Setup)? + months * (count(Slot::MonthEnd)? + 1) + 1)
}

/// The first unit of the story of `template` for `year` up to month `through` from `start`: the
/// organization of the template (a second seeding is rejected) and the session of the story, with
/// or without the parts of the labels of R (`labels`, [`Demo::without_labels`]).
pub fn begin_story(
    ctx: &mut WriteCtx<'_>,
    template: &'static Template,
    year: i32,
    through: u32,
    start: templates::Start,
    labels: bool,
) -> Result<Session> {
    let org = (template.organization)(ctx, Volume::Off, start.date(year))?;
    let first = story_first(template, through, start);
    let mut demo = Demo::new(ctx, template.code, year, first..=through, org);
    if !labels {
        demo = demo.without_labels();
    }
    check_parts(&demo, template)?;
    Ok(Session {
        template: template.code.to_string(),
        org,
        state: demo.state(),
        month: 0,
        part: 0,
    })
}

/// Runs the units of the story from `at` while `more` lets the next one start (the first one always
/// does): its setup parts, then every seeded month (its parts in order and its closing, except
/// December, which is closed with the year, and a month that a part keeps open) and the end (the
/// year closed, the summary). Returns where it stopped, or the receipt, and the number of units
/// run.
pub fn run_story(
    ctx: &mut WriteCtx<'_>,
    at: Session,
    more: &mut dyn FnMut(u32) -> bool,
) -> Result<(Ran<Seeded>, u32)> {
    let template = usable(ctx.app(), &at.template)?;
    let mut demo = Demo::restore(ctx, template.code, at.org, at.state);
    let (mut month, mut part) = (at.month, at.part);
    let mut units = 0;
    loop {
        if units > 0 && !more(units) {
            let session = Session {
                template: at.template,
                org: at.org,
                state: demo.state(),
                month,
                part,
            };
            return Ok((Ran::More(Box::new(session)), units));
        }
        if month > demo.through {
            return Ok((Ran::Done(finish(&mut demo)?), units + 1));
        }
        demo.month = month;
        let slot = if month == 0 {
            Slot::Setup
        } else {
            Slot::MonthEnd
        };
        let parts = demo.slot_parts(slot)?;
        let index = usize::try_from(part).map_err(Error::internal)?;
        if let Some(&p) = parts.get(index) {
            demo.run_part(p)?;
            part += 1;
            units += 1;
            continue;
        }
        if month > 0 {
            // The parts of the month are done; its closing is a separate unit.
            if month < 12 && !demo.is_kept_open(month) {
                demo.close_month(month)?;
            }
            units += 1;
        }
        month = if month == 0 { demo.first } else { month + 1 };
        part = 0;
    }
}

/// A template has parts (the modules it needs are those of its parts, [`templates::modules_of`]).
fn check_parts(demo: &Demo<'_, '_>, template: &Template) -> Result<()> {
    if demo.ctx.app().demo_parts(template.code).is_empty() {
        return Err(Error::internal(format!(
            "шаблон «{}» не має сценарію",
            template.code
        )));
    }
    Ok(())
}

/// Closes the year (`closing.year.close`) and summarizes the seeded organization. The current
/// year seeded up to the last finished month is not closed: the client opens on its last
/// seeded month (`ui.prefs` `workingPeriod`), the following months stay open.
fn finish(demo: &mut Demo<'_, '_>) -> Result<Seeded> {
    let (org, year) = (demo.org, demo.year);
    if demo.whole_year() {
        calendar::close_year(demo, year)?;
    } else {
        let period = demo.period(demo.through)?;
        demo.call("ui.prefs.set", crate::rpc::ui_prefs_set(period, org)?)?;
    }
    let status = demo.call("closing.month.list", crate::rpc::month_statuses(org, year)?)?;
    let closed_months = status["months"]
        .as_array()
        .map(|m| m.iter().filter(|m| m["status"] == "CLOSED").count())
        // saturate: demo database: the generator's own value, not an accounting fact
        .unwrap_or(0);
    let documents = demo.document_count()?;
    demo.ctx
        .notify(engine::audit::AuditEntity::System, org, "DEMO");
    Ok(Seeded {
        org,
        template: engine::usecase::Code::new(demo.template)?,
        year: i64::from(year),
        last_month: demo.period(demo.through)?,
        year_closed: demo.whole_year(),
        documents,
        // saturate: demo database: the generator's own value, not an accounting fact
        closed_months: i64::try_from(closed_months).unwrap_or(0),
        volume: None,
        from: None,
        through: None,
        cursor: None,
        complete: None,
        month_end: None,
        counts: None,
    })
}

/// The cutoff of a volume seeding of `template`: `through` (`YYYY-MM` / `YYYY-MM-DD`) or
/// yesterday; not before the calendar, not today or later. Errors name the field `through`.
pub fn cutoff(template: &Template, through: Option<&str>, today: Date) -> Result<Cutoff> {
    let cutoff = match through.map(str::trim).filter(|s| !s.is_empty()) {
        None => Cutoff::yesterday(today),
        Some(text) => Cutoff::parse(text).ok_or_else(|| {
            Error::field(
                "through",
                format!("Межа демо-даних «{text}»: очікується РРРР-ММ або РРРР-ММ-ДД"),
            )
        })?,
    };
    let start = templates::volume_start(template);
    if cutoff.last_date() < start.first_day() {
        return Err(Error::field(
            "through",
            format!(
                "Демо-дані шаблону «{}» з обсягом починаються з {}: межа {cutoff} раніша",
                template.label,
                start.label_ua()
            ),
        ));
    }
    if cutoff.last_date() >= today {
        return Err(Error::field(
            "through",
            format!(
                "Межа демо-даних {cutoff} — не пізніше вчорашнього дня ({})",
                // saturate: demo database: the generator's own value, not an accounting fact
                today.pred_opt().unwrap_or(today).format("%d.%m.%Y")
            ),
        ));
    }
    if cutoff.period().year() > templates::LAST_YEAR {
        return Err(Error::field(
            "through",
            format!("Демо-дані можна створити до {} року", templates::LAST_YEAR),
        ));
    }
    Ok(cutoff)
}

/// The first unit of a volume seeding of `template` to `through`: the organization (a second
/// seeding is rejected) and the session, whose calendar starts in January of the template's first
/// year. The setup parts are next ([`run_setup`]).
pub fn begin_volume(
    ctx: &mut WriteCtx<'_>,
    template: &'static Template,
    volume: Volume,
    through: Cutoff,
    labels: bool,
) -> Result<Session> {
    let plan = engine::demo::SeedPlan {
        start: templates::volume_start(template),
        through,
        volume,
        labels,
    };
    let story = templates::story_months(template, through);
    let org = (template.organization)(ctx, volume, None)?;
    let mut demo = Demo::with_plan(ctx, template.code, org, plan, story);
    check_parts(&demo, template)?;
    demo.enter(None, None);
    Ok(Session {
        template: template.code.to_string(),
        org,
        state: demo.state(),
        month: 0,
        part: 0,
    })
}

/// Runs the setup parts of a volume seeding (story and volume, by order) from `at` while `more`
/// lets the next one start (the first one always does). Returns where it stopped or, once every
/// part is done, saves the session for the calendar (`demo.extend`, [`extend_part`]); also returns
/// the number of parts run.
pub fn run_setup(
    ctx: &mut WriteCtx<'_>,
    at: Session,
    more: &mut dyn FnMut(u32) -> bool,
) -> Result<(Ran<()>, u32)> {
    let template = usable(ctx.app(), &at.template)?;
    let mut demo = Demo::restore(ctx, template.code, at.org, at.state);
    demo.enter(None, None);
    let parts = demo.slot_parts(Slot::Setup)?;
    let mut units = 0;
    let skip = usize::try_from(at.part).map_err(Error::internal)?;
    for (part, &p) in (at.part..).zip(parts.iter().skip(skip)) {
        if units > 0 && !more(units) {
            let session = Session {
                template: at.template,
                org: at.org,
                state: demo.state(),
                month: 0,
                part,
            };
            return Ok((Ran::More(Box::new(session)), units));
        }
        demo.run_part(p)?;
        units += 1;
    }
    crate::session::save(&mut demo)?;
    Ok((Ran::Done(()), units))
}

/// Returns where the volume seeding of the database stands before `demo.extend` to `through`
/// (yesterday by default): the last date whose parts have run and the last date of the cutoff. This
/// is the plan of the task (its progress in days).
pub fn extend_span(ctx: &ReadCtx<'_>, through: Option<&str>) -> Result<(Date, Date)> {
    let saved = session_of(ctx)?;
    let template = templates::find(&saved.template).ok_or_else(|| {
        Error::field(
            "template",
            format!("Невідомий шаблон демо-даних «{}»", saved.template),
        )
    })?;
    let through = cutoff(template, through, ctx.today())?;
    Ok((saved.state.cursor.done_through(), through.last_date()))
}

/// The session of the database's volume seeding, made by the generator of this program.
fn session_of(ctx: &ReadCtx<'_>) -> Result<crate::session::Saved> {
    let saved = crate::session::load(ctx)?;
    let Some(saved) = saved.into_iter().next() else {
        return Err(Error::business(
            "У базі немає демо-даних з обсягом: продовжити можна лише базу, створену з обсягом «smoke» або «full» (demo.seed {volume})",
        ));
    };
    if saved.gen_version != engine::demo::GEN_VERSION {
        return Err(Error::business(format!(
            "Демо-базу створено генератором версії {}, а ця програма має версію {}: продовжити її не можна, створіть демо-базу заново",
            saved.gen_version,
            engine::demo::GEN_VERSION
        )));
    }
    Ok(saved)
}

/// Continues the volume seeding of the database to `through` (yesterday by default) within `limit`,
/// as a step of `demo.extend`: whole months, days, or what fits in a time budget, with the same
/// database whichever; the session is saved. Returns what it did; the summary is
/// [`extend_summary`].
pub fn extend_part(
    ctx: &mut WriteCtx<'_>,
    through: Option<&str>,
    limit: calendar::Limit,
) -> Result<calendar::Ran> {
    let saved = session_of(&ctx.read())?;
    let template = usable(ctx.app(), &saved.template)?;
    let through = cutoff(template, through, ctx.today())?;
    let mut demo = Demo::restore(ctx, template.code, saved.org, saved.state);
    if through.last_date() > demo.plan().through.last_date() {
        demo.extend_to(through);
    }
    let ran = calendar::run(&mut demo, limit)?;
    crate::session::save(&mut demo)?;
    Ok(ran)
}

/// The summary of the database's volume seeding after the last step of `demo.extend` (`complete`
/// means its cutoff is reached). The counts scan the database, once a task.
pub fn extend_summary(ctx: &mut WriteCtx<'_>, complete: bool) -> Result<Seeded> {
    let saved = session_of(&ctx.read())?;
    let template = usable(ctx.app(), &saved.template)?;
    let mut demo = Demo::restore(ctx, template.code, saved.org, saved.state);
    volume_summary(&mut demo, complete)
}

/// The summary of a volume database after a call: the story year and whether it is closed, the
/// closed months of every year of the calendar, the counts and the cursor. The client opens on the
/// month of the cursor (`ui.prefs` `workingPeriod`).
fn volume_summary(demo: &mut Demo<'_, '_>, complete: bool) -> Result<Seeded> {
    let org = demo.org;
    let plan = *demo.plan();
    let done = demo.cursor().done_through();
    let month_end = demo.cursor().month_end_pending();
    let last = if done < plan.start.first_day() {
        plan.start
    } else {
        Period::of(done)
    };
    demo.call("ui.prefs.set", crate::rpc::ui_prefs_set(last, org)?)?;
    // Counts the closings recorded in the years of the calendar. `closing.month.list` would
    // recompute the fingerprint of every closed month (seconds a year on a full database, after
    // every month of `demo.extend`), and a month that the seeding closed has not changed since.
    let closed_months = i64::try_from(
        engine::closing::recorded_closed_months(&demo.ctx.read(), &org)?
            .into_iter()
            .filter(|p| (plan.start.year()..=last.year()).contains(&p.year()))
            .count(),
    )
    // saturate: demo database: the generator's own value, not an accounting fact
    .unwrap_or(0);
    // The story year is closed once the calendar has passed its December (closing.year.close).
    let story_closed = Date::from_ymd_opt(demo.story_year(), 12, 31)
        .is_some_and(|d| done > d || (done == d && !month_end));
    let documents = demo.document_count()?;
    let count = |demo: &Demo<'_, '_>, catalog: &str| -> Result<i64> {
        // saturate: demo database: the generator's own value, not an accounting fact
        Ok(i64::try_from(demo.ctx.read().catalog_items(catalog, None)?.len()).unwrap_or(0))
    };
    let counts = SeedCounts {
        documents,
        counterparties: count(demo, "counterparty")?,
        items: count(demo, "item")?,
        employees: count(demo, "employee")?,
    };
    demo.ctx
        .notify(engine::audit::AuditEntity::System, org, "DEMO");
    Ok(Seeded {
        org,
        template: engine::usecase::Code::new(demo.template)?,
        year: i64::from(demo.story_year()),
        last_month: last,
        year_closed: story_closed,
        documents,
        closed_months,
        volume: Some(engine::usecase::Code::new(plan.volume.code())?),
        from: Some(plan.start),
        through: Some(engine::usecase::Code::new(plan.through.to_string())?),
        cursor: Some(done),
        complete: Some(complete),
        month_end: Some(month_end),
        counts: Some(counts),
    })
}

/// Returns the organization with ЄДРПОУ / РНОКПП `code`, if the database has it.
fn find_org(ctx: &ReadCtx<'_>, code: &str) -> Result<Option<Id>> {
    for o in ctx.catalog_items(Organization::CODE, None)? {
        if o.data.read(OrganizationData::F.edrpou)?.as_deref() == Some(code) {
            return Ok(Some(o.id));
        }
    }
    Ok(None)
}

/// Rejects a second seeding of the same template (its organization is already in the database).
/// Both the plan of `demo.seed`, before its task starts, and the step that creates the organization
/// call it.
pub fn refuse_twice(ctx: &ReadCtx<'_>, code: &str, name: &str) -> Result<()> {
    if find_org(ctx, code)?.is_some() {
        return Err(Error::business(format!(
            "Демо-дані вже створено: організація {name} є в базі. Щоб створити їх заново, скиньте базу (system.reset {{seedDemo: true}})"
        )));
    }
    Ok(())
}

/// The activity kinds of the organization of a template (the table `activities` of the card): the
/// classes of the core classifier `kved` by their codes, the first one being the main one.
pub(crate) fn activities(ctx: &ReadCtx<'_>, codes: &[&str]) -> Result<Vec<Body>> {
    let f = ActivityRow::F;
    let mut rows = Vec::new();
    // A class that is missing from the catalog (the set `engine.kved` of the reference data pack is
    // not loaded) is left out. The demo database is made without it, and the signal of the review
    // says why.
    let mut first = true;
    for code in codes {
        let Some(class) = ctx.catalog_by_code(Kved::CODE, code)? else {
            continue;
        };
        rows.push(
            Body::new()
                .set(f.kved, Ref::new(class.id))
                .set(f.main, first),
        );
        first = false;
    }
    Ok(rows)
}

/// The kinds of activity of an organization card (the table part of `organization.data`).
pub(crate) const ACTIVITIES: TableId<ActivityRow> = TableId::new(
    engine::accounting::catalogs::ACTIVITIES,
    || "Види діяльності",
);

/// Creates the organization of a template (the card of the core catalog `organization`) after
/// refusing a second seeding.
pub(crate) fn organization(
    ctx: &mut WriteCtx<'_>,
    code: &str,
    name: &str,
    data: Body,
    start: Option<Date>,
) -> Result<Id> {
    refuse_twice(&ctx.read(), code, name)?;
    // A database that does not start on 1 January (`templates::Start`) keeps its start date on the
    // card.
    let data = match start {
        Some(d) => data.set(
            engine::core_catalogs::OrganizationData::F.accounting_start_date,
            d,
        ),
        None => data,
    };
    let params = crate::rpc::catalog_save(Organization::CODE, None, name, data)?;
    let item = engine::demo::call(ctx, "catalog.save", params)?;
    engine::demo::id_of(&item)
}
