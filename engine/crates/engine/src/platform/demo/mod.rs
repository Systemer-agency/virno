//! Demo templates assembled from module parts, with the volume layer on top.
//!
//! A demo template (`demo.template.list` of the application crate `mod-demo`) is the story of a
//! fictional company. Every module writes its own part of it (the documents of its types, the calls
//! of its methods) in its `setup/demo/` folder and registers the part here:
//!
//! ```ignore
//! app.demo(DemoPart::month("demo_trade", 520, "Закупівлі місяця", purchases));
//! app.demo(DemoPart::day("demo_trade", 300, "Продажі дня", sales));       // volume
//! ```
//!
//! The application crate keeps the list of templates, creates the organization and the shared
//! master data of the core catalogs, and runs the parts of a template in their **explicit order**
//! (`order`), which is the part's position in the template's story, not a date. Two parts of one
//! template with the same stage and order fail `build`.
//!
//! **Two layers** (`demo.seed {volume}`, [`Volume`]):
//! * `OFF` (the default): the story alone, without the volume layer. The [`DemoStage::Setup`] parts
//!   run once, then the [`DemoStage::Month`] parts for every seeded month, each stage by `order`;
//!   [`DemoPart::volume`] parts, [`DemoStage::Day`] parts and the anchors ([`DemoPart::on_day`])
//!   are ignored;
//! * `SMOKE` / `FULL`: a calendar from January of the template's first year to the cutoff
//!   ([`SeedPlan`]). First the setup parts (story and volume, by order); then, for every day of
//!   every month, the Day parts and the Month parts anchored to that day; then, for a month wholly
//!   inside the cutoff, the un-anchored Month parts and the closing of the month; and after
//!   December the closing of the year ([`Slot`], [`DemoPart::runs`]). A story Month part runs in
//!   the months of the story only ([`StoryMonths`]) unless it says it handles the later years
//!   itself ([`DemoPart::multi_year`], with [`Demo::once`], [`Demo::yearly`], [`Demo::since`]).
//!
//! The parts share the objects of the template through the session ([`Demo`]): the master data by
//! role (`demo.r("bank.current")`, set with [`Demo::set_ref`]), values that one part leaves for a
//! later one ([`Demo::put`], [`Demo::get`], [`Demo::push`]; the typed lists of the volume layer are
//! in [`vol`]) and the taxes due ([`TaxDue`]), which the part that computed them leaves for the
//! part that pays them. So a part never spells the codes of another module's catalogs, documents or
//! methods: it asks the core or the session. A volume part draws its numbers from a named
//! deterministic stream ([`Demo::rng`]) and its names and codes from the generators
//! ([`generators`]).
//!
//! **The demo people** ([`people`]): a part adds fictional people in the roles of the seed with the
//! password [`DEMO_PASSWORD`] (`Demo::people`), so a tester can log in as each role.

pub mod generators;
pub mod handover;
pub mod members;
pub mod people;
pub mod plan;
mod reference;
pub mod rng;
pub mod state;
pub mod template;
pub mod vol;

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, NaiveDate};
use kernel::{Amount, Id, Period};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub use handover::{
    FormerKey, Handover, IncomingInvoice, InvoiceOfAct, PfuClaim, ReverseChargeReceipt,
    StatementMonth, VatTopup,
};
pub use members::{DemoMember, DemoMembers, member};
pub use people::{DEMO_PASSWORD, DemoPerson};
pub use plan::{Cursor, Cutoff, SeedPlan, StoryMonths, Volume};

pub use rng::DemoRng;
pub use state::{DemoSessions, DemoState};
pub use template::{
    DEMO_FOP3, DEMO_IT_DIIA, DEMO_PRODUCTION, DEMO_TRADE, DEMO_TRADE_RETAIL, DemoTemplate,
};

use crate::app::App;
use crate::ctx::WriteCtx;
use crate::document::DocFilter;
use crate::error::{Error, Result};

/// The version of the volume-layer generators, part of every [`Demo::rng`] stream and of the saved
/// session. Bump it for a deliberate reshuffle of the generated data (`demo.extend` rejects a
/// database of another version).
///
/// A bump also makes «Дозаповнити» reject every full demo database of the users, including those on
/// a test server, so the gate `upgrade` fails on it
/// (`upgrade::a_volume_demo_base_of_the_previous_release_goes_on_after_the_upgrade`,
/// `upgrade::a_volume_base_is_closed_again_by_the_server_after_its_start`). Other changes of the
/// generators keep the version: a database begun by an older build continues with the new
/// generators. The prebuilt images need no bump, because their key holds the version of the program
/// (`server::demo_image::Manifest::mismatch`).
pub const GEN_VERSION: u32 = 1;

/// The session value ([`Demo::put`]) that says the seeding is closing again the months that an
/// upgrade of chekchek made «потребує перезакриття» (`mod-demo`, `scenario::calendar`); it holds
/// the first month the seeding reopened. While it is set, the seeding is not complete
/// (`infobase.list` → «не дозаповнено»), whatever its cursor. The seeding removes it once every
/// month before the cursor is closed again.
pub const RECLOSING: &str = "demo.reclosing";

/// When a part runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DemoStage {
    /// Policy, rates, master data and opening balances: once, before the first seeded month.
    Setup,
    /// The volume of a day: every calendar day of every seeded month, volume modes only
    /// ([`DemoPart::day`]; the day being run is [`Demo::today_of_run`]).
    Day,
    /// The operations of a month, for every seeded month in order ([`Demo::month`]).
    Month,
}

/// The day of the month an anchored Month part runs on in volume modes ([`DemoPart::on_day`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DemoDay {
    /// Day `n` (the last day of a shorter month: `Of(31)` runs on 30.04 and 28.02).
    Of(u32),
    /// The last day of the month.
    Last,
    /// A pay day: day `n`, or the nearest working day before it if `n` is a day off in the
    /// production calendar of the build (ч. 2 ст. 115 КЗпП;
    /// `meta::base_date::working_on_or_before`, the port `WorkCalendar`, or the weekdays without
    /// it). So when the 5th is a Sunday, the demo companies pay the wages due on the 5th on Friday
    /// the 3rd.
    PayDay(u32),
}

impl DemoDay {
    /// The day of `period` that the anchor names. `working` tells whether a day is a working day;
    /// only [`DemoDay::PayDay`] asks it.
    pub fn date_in(
        self,
        period: Period,
        working: &mut dyn FnMut(NaiveDate) -> Result<bool>,
    ) -> Result<NaiveDate> {
        let last = period.last_day();
        // saturate: a day clamped into the month is a day of it
        let nth = |n: u32| last.with_day(n.clamp(1, last.day())).unwrap_or(last);
        match self {
            DemoDay::Of(n) => Ok(nth(n)),
            DemoDay::Last => Ok(last),
            DemoDay::PayDay(n) => {
                crate::platform::meta::base_date::working_on_or_before(nth(n), working)
            }
        }
    }

    /// The part anchored to this day runs on `date`; `working` as in [`DemoDay::date_in`].
    pub fn falls_on(
        self,
        date: NaiveDate,
        working: &mut dyn FnMut(NaiveDate) -> Result<bool>,
    ) -> Result<bool> {
        // A pay day is never after the day it names nor two weeks before it, so the calendar is
        // asked only about those days.
        if let DemoDay::PayDay(n) = self {
            let last = Period::of(date).last_day();
            let named = n.clamp(1, last.day());
            if date.day() > named || date.day() + 14 < named {
                return Ok(false);
            }
        }
        Ok(self.date_in(Period::of(date), working)? == date)
    }
}

/// Where the calendar is when it picks the parts to run ([`DemoPart::runs`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// Once before the months.
    Setup,
    /// A calendar day (volume modes).
    Day(NaiveDate),
    /// The end of a month wholly inside the cutoff, before its closing.
    MonthEnd,
}

/// The body of a part.
pub type DemoRun = fn(&mut Demo<'_, '_>) -> Result<()>;

/// A part of a demo template written by a module.
#[derive(Clone, Copy)]
pub struct DemoPart {
    /// Code of the template (`demo_trade`, …).
    pub template: &'static str,
    pub stage: DemoStage,
    /// Position in the stage: the parts of a template run by it, unique per template and stage.
    pub order: u32,
    /// What the part does (for the timeline and the messages of `build`).
    pub label: &'static str,
    pub run: DemoRun,
    /// The day a Month part runs on in volume modes ([`DemoPart::on_day`]); ignored with the
    /// volume off.
    pub anchor: Option<DemoDay>,
    /// A part of the volume layer: runs only when the volume is on ([`DemoPart::volume`]).
    pub volume: bool,
    /// A story Month part that handles the later years itself ([`DemoPart::multi_year`]).
    pub multi_year: bool,
    /// A part that writes the labels of management accounting ([`DemoPart::labels`]).
    pub labels: bool,
}

impl DemoPart {
    const fn new(
        template: &'static str,
        stage: DemoStage,
        order: u32,
        label: &'static str,
        run: DemoRun,
    ) -> Self {
        DemoPart {
            template,
            stage,
            order,
            label,
            run,
            anchor: None,
            volume: false,
            multi_year: false,
            labels: false,
        }
    }

    /// A part that runs once, before the months.
    pub const fn setup(
        template: &'static str,
        order: u32,
        label: &'static str,
        run: DemoRun,
    ) -> Self {
        DemoPart::new(template, DemoStage::Setup, order, label, run)
    }

    /// A part that runs in every seeded month ([`Demo::month`]).
    pub const fn month(
        template: &'static str,
        order: u32,
        label: &'static str,
        run: DemoRun,
    ) -> Self {
        DemoPart::new(template, DemoStage::Month, order, label, run)
    }

    /// A volume part that runs on every calendar day of every seeded month (volume modes only). It
    /// reads the day with [`Demo::today_of_run`] and decides for itself whether the day has
    /// documents (a weekend, a holiday).
    pub const fn day(
        template: &'static str,
        order: u32,
        label: &'static str,
        run: DemoRun,
    ) -> Self {
        let mut part = DemoPart::new(template, DemoStage::Day, order, label, run);
        part.volume = true;
        part
    }

    /// Anchors a Month part to a day. In volume modes it runs on that day, after the Day parts of
    /// the day (the salaries of the 5th are paid on the 5th, before the documents of the 6th); with
    /// the volume off it runs in `order`. Only for Month parts.
    pub const fn on_day(mut self, day: DemoDay) -> Self {
        self.anchor = Some(day);
        self
    }

    /// Marks a part of the volume layer, which runs only with `volume` `SMOKE` or `FULL` (a Setup
    /// part of the volume master data, a Month part of a volume routine). Day parts are volume
    /// parts already.
    pub const fn volume(mut self) -> Self {
        self.volume = true;
        self
    }

    /// Marks a story Month part that handles the years after the story year itself (with
    /// [`Demo::once`], [`Demo::yearly`], [`Demo::since`], [`Demo::prev_period`]), so in volume
    /// modes it runs in every seeded month. Without this mark a story Month part runs only in the
    /// months of the story ([`StoryMonths`]), so a part that is not yet multi-year never repeats
    /// its one-off events in a later year.
    pub const fn multi_year(mut self) -> Self {
        self.multi_year = true;
        self
    }

    /// Marks a part that writes the labels of management accounting: the types of R, their values
    /// and their rules, on accounts where the values are a set and never the cost object of an
    /// entry. A type that may be a cost object counts if its rules keep it off 23, as «Проєкт» of
    /// `demo_it_diia` on 92 and 703. The gate A/B enforces this: run B on the database without the
    /// part must give the same regulated books. The part does not run in a database seeded without
    /// labels ([`SeedPlan::labels`], `demo.seed {analytics: false}`), and the parts after it find
    /// none of its refs (they post without the labels).
    pub const fn labels(mut self) -> Self {
        self.labels = true;
        self
    }

    /// Whether the part runs in a seeding with or without the labels of R ([`SeedPlan::labels`]): a
    /// part of the labels runs only with them, every other part in both.
    pub const fn runs_with_labels(&self, labels: bool) -> bool {
        labels || !self.labels
    }

    /// Whether the part runs in `slot` with `volume` (labels are checked separately, by
    /// [`DemoPart::runs_with_labels`]). `in_story` says whether the running month is a month of the
    /// story, `working` whether a day is a working day (for a pay day anchor, [`DemoDay::PayDay`]).
    pub fn runs(
        &self,
        volume: Volume,
        slot: Slot,
        in_story: bool,
        working: &mut dyn FnMut(NaiveDate) -> Result<bool>,
    ) -> Result<bool> {
        let on = volume.is_on();
        if self.volume && !on {
            return Ok(false);
        }
        let this_month = !on || self.volume || self.multi_year || in_story;
        Ok(match (self.stage, slot) {
            (DemoStage::Setup, Slot::Setup) => true,
            (DemoStage::Day, Slot::Day(_)) => on,
            (DemoStage::Month, Slot::Day(date)) => match self.anchor {
                Some(a) if on && this_month => a.falls_on(date, working)?,
                Some(_) | None => false,
            },
            (DemoStage::Month, Slot::MonthEnd) => this_month && (!on || self.anchor.is_none()),
            _ => false,
        })
    }

    /// What is wrong with the declaration of the part (checked by `demo_part`).
    fn problem(&self) -> Option<String> {
        if self.anchor.is_some() && self.stage != DemoStage::Month {
            return Some("only a Month part is anchored to a day".into());
        }
        if let Some(DemoDay::Of(n) | DemoDay::PayDay(n)) = self.anchor
            && !(1..=31).contains(&n)
        {
            return Some(format!("anchor day {n} is not a day of a month"));
        }
        if self.stage == DemoStage::Day && !self.volume {
            return Some("a Day part is a volume part".into());
        }
        if self.multi_year && self.stage != DemoStage::Month {
            return Some("only a Month part is multi-year".into());
        }
        None
    }
}

impl std::fmt::Debug for DemoPart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DemoPart")
            .field("template", &self.template)
            .field("stage", &self.stage)
            .field("order", &self.order)
            .field("label", &self.label)
            .field("anchor", &self.anchor)
            .field("volume", &self.volume)
            .field("multi_year", &self.multi_year)
            .field("labels", &self.labels)
            .finish_non_exhaustive()
    }
}

/// A registered part and the module that registered it.
#[derive(Debug, Clone)]
pub struct DemoPartInfo {
    pub part: DemoPart,
    pub module: String,
}

/// The extension slot with the registered parts, in registration order.
#[derive(Default)]
struct DemoParts(Vec<DemoPartInfo>);

impl crate::app::ModuleBuilder<'_> {
    /// A part of a demo template of the module. A second part of the same template, stage and
    /// order makes `build` fail with both modules named.
    // surface: A part of a demo template of the module
    pub fn demo(&mut self, part: DemoPart) -> &mut Self {
        let app = self.app();
        let module = app.current_module.clone();
        if let Some(problem) = part.problem() {
            app.errors.push(format!(
                "demo template `{}`: {module} «{}»: {problem}",
                part.template, part.label
            ));
            return self;
        }
        let parts = app.slot_mut::<DemoParts>();
        let clash = parts
            .0
            .iter()
            .find(|p| {
                p.part.template == part.template
                    && p.part.stage == part.stage
                    && p.part.order == part.order
            })
            .map(|p| format!("{} «{}»", p.module, p.part.label));
        match clash {
            Some(other) => app.errors.push(format!(
                "demo template `{}`: {:?} order {} is taken twice: by {other} and by {module} «{}»",
                part.template, part.stage, part.order, part.label
            )),
            None => parts.0.push(DemoPartInfo { part, module }),
        }
        self
    }
}

/// The data that a module adds to every card of a catalog type that a demo makes through
/// [`Demo::catalog`], in the same save: the core's card gets the data of the module's extension
/// (the person card with its military registration). A second save of the card would switch
/// `PRAGMA query_only` again (`demo_volume::invariants`, the budget of the statements prepared
/// again).
#[derive(Debug, Clone, Copy)]
pub struct DemoCard {
    pub catalog_type: &'static str,
    /// Adds to the data of the card before its save.
    pub fill: fn(&mut Demo<'_, '_>, &mut crate::fields::Row) -> Result<()>,
}

/// The extension slot with the registered card fillers, in registration order.
#[derive(Default)]
struct DemoCards(Vec<DemoCard>);

impl crate::app::ModuleBuilder<'_> {
    /// Registers the filler of the cards that a demo makes of one type ([`DemoCard`]).
    // surface: the verb demo_card — a module adds its extension's data to a card that a demo makes,
    // in the card's first save (the person card with its military registration); a second save
    // would switch query_only again
    pub fn demo_card(&mut self, card: DemoCard) -> &mut Self {
        self.app().slot_mut::<DemoCards>().0.push(card);
        self
    }
}

impl App {
    /// The fillers of the cards that a demo makes of type `catalog_type`, in registration order.
    pub fn demo_cards(&self, catalog_type: &str) -> Vec<DemoCard> {
        match self.slot::<DemoCards>() {
            Some(cards) => cards
                .0
                .iter()
                .filter(|c| c.catalog_type == catalog_type)
                .copied()
                .collect(),
            // No module fills a card.
            None => Vec::new(),
        }
    }

    /// The parts of `template` by stage and `order`: the setup parts, the day parts, the month
    /// parts.
    pub fn demo_parts(&self, template: &str) -> Vec<&DemoPartInfo> {
        let mut parts: Vec<&DemoPartInfo> = self
            .demo_all_parts()
            .iter()
            .filter(|p| p.part.template == template)
            .collect();
        parts.sort_by_key(|p| (p.part.stage, p.part.order));
        parts
    }

    /// Every registered part, in registration order.
    pub fn demo_all_parts(&self) -> &[DemoPartInfo] {
        // saturate: a build without demo parts has none
        self.slot::<DemoParts>().map_or(&[], |p| &p.0)
    }

    /// Whether method `name` runs the parts of the demo templates ([`Demo::run_part`]), that is,
    /// whether it is one of the demo data module's methods that run them: the seeding and its next
    /// steps ([`crate::app::DemoSeeder::runs_parts`]). Its step holds the writer as a part does
    /// (`LONG_DEMO_PART`, `crate::platform::steps`) and so says its `x-hold` (derived at `build`):
    /// both follow from this one fact.
    pub fn runs_demo_parts(&self, name: &str) -> bool {
        self.demo_seeder().is_some_and(|d| d.runs_parts(name))
    }
}

/// A tax that the part that computed it leaves for the part that pays it (the bank payment of the
/// cash module); dues are kept in the order they are due.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaxDue {
    pub date: NaiveDate,
    /// The account it is paid from.
    pub account: Id,
    /// The tax (catalog `tax`).
    pub tax: Id,
    /// The amount exactly as the document gets it (a string or an [`Amount`]).
    pub amount: Value,
    /// The purpose of the payment, when the payer must not compose it.
    pub purpose: Option<String>,
}

/// `TaxDue::new` takes the tax as a `Ref` of its catalog, so it lives in
/// `engine::accounting::demo`, which knows the markers of the core.
impl TaxDue {
    pub fn purpose(mut self, purpose: impl Into<String>) -> Self {
        self.purpose = Some(purpose.into());
        self
    }

    /// The amount as a number (a string or a number of the value).
    pub fn amount_value(&self) -> Result<Amount> {
        let text = match &self.amount {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            other @ (Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_)) => {
                return Err(Error::internal(format!("некоректна сума податку {other}")));
            }
        };
        text.parse()
            .map_err(|_| Error::internal(format!("некоректна сума податку «{text}»")))
    }
}

/// Sums the dues per `(date, account, tax)`, in the order of their first appearance: one payment
/// per tax and day in volume modes. The purpose is kept when every due of the group has the same
/// one.
pub fn aggregate_dues(dues: Vec<TaxDue>) -> Result<Vec<TaxDue>> {
    let mut out: Vec<TaxDue> = Vec::new();
    for due in dues {
        let amount = due.amount_value()?;
        match out
            .iter_mut()
            .find(|o| (o.date, o.account, o.tax) == (due.date, due.account, due.tax))
        {
            Some(o) => {
                o.amount = serde_json::to_value(o.amount_value()? + amount)?;
                if o.purpose != due.purpose {
                    o.purpose = None;
                }
            }
            None => out.push(due),
        }
    }
    Ok(out)
}

/// The seeding session of a template: the transaction, the plan and the running month, the
/// organization and what the parts share.
pub struct Demo<'c, 'a> {
    pub ctx: &'c mut WriteCtx<'a>,
    pub template: &'static str,
    /// The year of the running month (the story year in the setup stage).
    pub year: i32,
    /// The first and the last month of the story in the story year: 1..=12 for a whole year, or the
    /// months of a template with a span (`demo_it_diia`: 10..=12).
    pub first: u32,
    pub through: u32,
    /// The month of the running part (0 in the setup stage).
    pub month: u32,
    pub org: Id,
    plan: SeedPlan,
    story: StoryMonths,
    cursor: Cursor,
    /// The day of the running Day part or anchored Month part.
    running: Option<NaiveDate>,
    refs: BTreeMap<String, Id>,
    values: BTreeMap<String, Value>,
    dues: Vec<TaxDue>,
    kept_open: BTreeSet<Period>,
}

impl<'c, 'a> Demo<'c, 'a> {
    /// The session of the story of `year` seeded over `months` with the volume off (seeding without
    /// the volume layer).
    pub fn new(
        ctx: &'c mut WriteCtx<'a>,
        template: &'static str,
        year: i32,
        months: std::ops::RangeInclusive<u32>,
        org: Id,
    ) -> Self {
        let (first, through) = (*months.start(), *months.end());
        let period = |m: u32| {
            Period::new(year, m.clamp(1, 12)).unwrap_or_else(|_| Period::of(NaiveDate::MIN))
        };
        let plan = SeedPlan {
            start: period(first),
            through: Cutoff::Month(period(through)),
            volume: Volume::Off,
            labels: true,
        };
        let story = StoryMonths {
            year,
            first,
            through,
        };
        Demo::with_plan(ctx, template, org, plan, story)
    }

    /// The session of a seeding that follows `plan`, with its story told in `story`.
    pub fn with_plan(
        ctx: &'c mut WriteCtx<'a>,
        template: &'static str,
        org: Id,
        plan: SeedPlan,
        story: StoryMonths,
    ) -> Self {
        Demo {
            ctx,
            template,
            year: story.year,
            first: story.first,
            through: story.through,
            month: 0,
            org,
            plan,
            story,
            cursor: Cursor::at(plan.start),
            running: None,
            refs: BTreeMap::new(),
            values: BTreeMap::new(),
            dues: Vec::new(),
            kept_open: BTreeSet::new(),
        }
    }

    /// The session without the parts that write the labels of management accounting
    /// ([`SeedPlan::labels`], `demo.seed {analytics: false}`).
    pub fn without_labels(mut self) -> Self {
        self.plan.labels = false;
        self
    }

    /// Runs the parts of the template registered for `stage` with the volume off: the setup
    /// parts, or the month parts of the running month ([`Demo::run_slot`] for the calendar).
    pub fn run_stage(&mut self, stage: DemoStage) -> Result<()> {
        match stage {
            DemoStage::Setup => self.run_slot(Slot::Setup),
            DemoStage::Month => self.run_slot(Slot::MonthEnd),
            DemoStage::Day => {
                let day = self.today_of_run();
                self.run_slot(Slot::Day(day))
            }
        }
    }

    /// The parts of the template that run in `slot` ([`DemoPart::runs`]), sorted by stage and
    /// order: in a day, the Day parts, then the Month parts anchored to that day.
    pub fn slot_parts(&self, slot: Slot) -> Result<Vec<DemoPart>> {
        let in_story = self.month != 0 && self.story.contains(self.running_period()?);
        let volume = self.plan.volume;
        let read = self.ctx.read();
        let mut working = |d: NaiveDate| crate::platform::meta::base_date::is_working_day(&read, d);
        let mut out = Vec::new();
        for p in self.ctx.app().demo_parts(self.template) {
            if p.part.runs_with_labels(self.plan.labels)
                && p.part.runs(volume, slot, in_story, &mut working)?
            {
                out.push(p.part);
            }
        }
        Ok(out)
    }

    /// Runs the parts of the template that run in `slot` ([`Demo::slot_parts`]).
    pub fn run_slot(&mut self, slot: Slot) -> Result<()> {
        let runs = self.slot_parts(slot)?;
        let started = std::time::Instant::now();
        for &part in &runs {
            self.run_part(part)?;
        }
        self.slot_logged(slot, started);
        Ok(())
    }

    /// Logs (debug, volume modes) the cost of the parts of `slot` run since `started`, a step of
    /// the calendar. A driver that runs a day part by part logs what it ran of the day.
    pub fn slot_logged(&self, slot: Slot, started: std::time::Instant) {
        if self.plan.volume.is_on() {
            tracing::debug!(
                template = self.template,
                slot = ?slot,
                // saturate: a log line: a duration above u64 milliseconds is capped
                ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                "demo slot"
            );
        }
    }

    /// Runs one part. In volume modes it logs the part's run time (trace) and, if the part fails,
    /// the part and the day (warn).
    pub fn run_part(&mut self, part: DemoPart) -> Result<()> {
        let volume = self.plan.volume;
        let started = std::time::Instant::now();
        // The part runs as the module that registered it (the guard of the modules' tables).
        // Template, stage and order identify a part; a part that the build does not list runs as a
        // module that owns no table.
        let app = self.ctx.app();
        let module = app
            .demo_parts(self.template)
            .into_iter()
            .find(|p| p.part.stage == part.stage && p.part.order == part.order);
        let acting = match module {
            Some(p) => app.acting_of(&p.module),
            None => {
                crate::platform::acting::Acting::Module(crate::platform::manifest::ModuleId::NONE)
            }
        };
        let result = crate::platform::acting::enter(acting, || (part.run)(self));
        // No cursor can split a part, so the step that ran it may hold the writer as long as a part
        // of the demo data may (`LONG_DEMO_PART`; the jobs of the demo data declare a step, which
        // the engine widens, so a module names no long class). The warning for a step over its
        // budget names the part (`steps::holds`): in the log with its day, in `/health` by its
        // template label only.
        crate::platform::steps::note_part();
        crate::platform::steps::note_unit(started.elapsed(), Some(part.label), || {
            let when = match self.running {
                Some(day) => day.to_string(),
                None if self.month == 0 => format!("налаштування {}", self.year),
                None => format!("кінець місяця {:04}-{:02}", self.year, self.month),
            };
            format!("частина демо-даних «{}», {when}", part.label)
        });
        if volume.is_on() {
            tracing::trace!(
                template = self.template,
                part = part.label,
                // saturate: a log line: a duration above u64 milliseconds is capped
                ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                "demo part"
            );
        }
        if let Err(e) = result {
            if volume.is_on() {
                // Which part of which day stopped the seeding: for the log of `seed-demo`,
                // `demo-image build` and the server (the answer keeps the error as it is).
                tracing::warn!(
                    template = self.template,
                    part = part.label,
                    order = part.order,
                    day = ?self.running,
                    month = self.month,
                    year = self.year,
                    "demo part failed: {e}"
                );
            }
            return Err(e);
        }
        Ok(())
    }

    // ---- the calendar (for the driver) -----------------------------------------------------

    /// The driver enters a month. `day` is the running day of a Day slot, `None` for the setup
    /// stage and the month end.
    pub fn enter(&mut self, period: Option<Period>, day: Option<NaiveDate>) {
        match period {
            Some(p) => {
                self.year = p.year();
                self.month = p.month();
            }
            None => {
                self.year = self.story.year;
                self.month = 0;
            }
        }
        self.running = day;
    }

    /// How far the calendar has come.
    pub fn cursor(&self) -> Cursor {
        self.cursor
    }

    pub fn set_cursor(&mut self, cursor: Cursor) {
        self.cursor = cursor;
    }

    /// Continues the calendar to another cutoff (`demo.extend`).
    pub fn extend_to(&mut self, through: Cutoff) {
        self.plan.through = through;
    }

    // ---- the plan --------------------------------------------------------------------------

    pub fn plan(&self) -> &SeedPlan {
        &self.plan
    }

    /// The volume mode of the seeding.
    pub fn volume(&self) -> Volume {
        self.plan.volume
    }

    pub fn story(&self) -> StoryMonths {
        self.story
    }

    /// The year the story is told in (the first year of the calendar).
    pub fn story_year(&self) -> i32 {
        self.story.year
    }

    /// The last date the seeding reaches: the last day of the last seeded month, or the cutoff
    /// day.
    pub fn last_date(&self) -> NaiveDate {
        self.plan.through.last_date()
    }

    /// The running month (an internal error in the setup stage).
    pub fn running_period(&self) -> Result<Period> {
        Period::new(self.year, self.month)
            .map_err(|_| Error::internal("демо-шаблон: поза місяцем календаря"))
    }

    /// The month before the running one, across the year boundary.
    pub fn prev_period(&self) -> Result<Period> {
        Ok(self.running_period()?.prev())
    }

    /// The story year and its month `month`: a one-off event of the story.
    pub fn once(&self, month: u32) -> bool {
        self.year == self.story.year && self.month == month
    }

    /// Whether the running month is month `month` of any year, for a yearly event (the annual
    /// profit tax in March, the annual VAT share in December).
    pub fn yearly(&self, month: u32) -> bool {
        self.month == month
    }

    /// From month `month` of the story year on (a routine that starts in the story).
    pub fn since(&self, month: u32) -> bool {
        self.month != 0
            && (self.year > self.story.year
                || (self.year == self.story.year && self.month >= month))
    }

    /// Whether month `month` of the story year is a month of this database, so a one-off event of
    /// the story told in that month happened in chekchek. A database from 1 July has no story
    /// before July: a loan received in March is not repaid in December.
    pub fn told(&self, month: u32) -> bool {
        month >= self.story.first
    }

    /// The running month is the first month of the story.
    pub fn is_first_month(&self) -> bool {
        self.year == self.story.year && self.month == self.story.first
    }

    /// The number of months from the first month of the story to the running one, across years (0
    /// for the first one and any earlier one). With the volume off it is the index among the seeded
    /// months.
    pub fn index(&self) -> u32 {
        self.months_since(self.story.year, self.story.first)
    }

    /// The number of months from the start of the calendar ([`SeedPlan::start`]) to the running
    /// one. It differs from [`Demo::index`] for a template whose story is told in the last months.
    pub fn calendar_index(&self) -> u32 {
        self.months_since(self.plan.start.year(), self.plan.start.month())
    }

    fn months_since(&self, year: i32, month: u32) -> u32 {
        match (Period::new(year, month), self.running_period()) {
            // saturate: the demo: a period not after the running one has a count of months that fits; none otherwise
            (Ok(from), Ok(now)) => u32::try_from(from.months_until(now)).unwrap_or(0),
            _ => 0,
        }
    }

    /// The running day: the day of a Day part or an anchored Month part, the last day of the
    /// month for a Month part at the month end, the day before the calendar in the setup stage.
    pub fn today_of_run(&self) -> NaiveDate {
        if let Some(day) = self.running {
            return day;
        }
        match self.running_period() {
            Ok(p) => p.last_day(),
            Err(_) => self
                .plan
                .start
                .first_day()
                .pred_opt()
                // saturate: the day before the first of a month in range exists
                .unwrap_or(NaiveDate::MIN),
        }
    }

    /// A named deterministic stream for the running day. It depends only on the template,
    /// [`GEN_VERSION`], `stream` and [`Demo::today_of_run`], not on what other generators drew.
    /// Name streams `<module>.<what>` (`trade.sales`).
    pub fn rng(&self, stream: &str) -> DemoRng {
        let day = self.today_of_run().format("%Y-%m-%d").to_string();
        DemoRng::from_key(&[self.template, &GEN_VERSION.to_string(), stream, &day])
    }

    /// `per_month` at the scale of the volume mode (100 ‰ for `SMOKE`, at least 1; 0 with the
    /// volume off).
    pub fn scaled(&self, per_month: u32) -> u32 {
        self.plan.volume.scaled(per_month)
    }

    // The reads of the core's registers (`stock_on_hand`, `money_on`) and `predefined` are in
    // `engine::accounting::demo`, because they read the records of the core.

    // ---- shared objects -------------------------------------------------------------------

    /// Names an object of the template by its role (`bank.current`, `cp.alfa`, …).
    pub fn set_ref(&mut self, role: &str, id: Id) {
        self.refs.insert(role.to_string(), id);
    }

    /// The object with the role `role`; a role that no part has set is an internal error of the
    /// template.
    pub fn r(&self, role: &str) -> Result<Id> {
        self.find_ref(role).ok_or_else(|| {
            Error::internal(format!(
                "демо-шаблон {}: немає об'єкта «{role}»",
                self.template
            ))
        })
    }

    pub fn find_ref(&self, role: &str) -> Option<Id> {
        self.refs.get(role).copied()
    }

    /// Leaves a value for a later part (replaces the previous one).
    pub fn put(&mut self, key: &str, value: impl Serialize) -> Result<()> {
        self.values
            .insert(key.to_string(), serde_json::to_value(value)?);
        Ok(())
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.values.get(key)
    }

    /// The value of `key`, or an internal error of the template.
    pub fn need(&self, key: &str) -> Result<&Value> {
        self.get(key).ok_or_else(|| {
            Error::internal(format!(
                "демо-шаблон {}: немає значення «{key}»",
                self.template
            ))
        })
    }

    /// Takes a value away (`None` when no part left it).
    pub fn take(&mut self, key: &str) -> Option<Value> {
        self.values.remove(key)
    }

    /// Leaves a typed value for a part of another module ([`handover`]; replaces the previous).
    pub fn leave<T: Handover>(&mut self, value: &T) -> Result<()> {
        self.put(T::KEY, value)
    }

    /// Takes the typed value that a part of another module left, or `None` if none did. A value of
    /// another shape is an internal error of the template.
    pub fn take_handover<T: Handover>(&mut self) -> Result<Option<T>> {
        let Some(v) = self.take(T::KEY) else {
            return Ok(None);
        };
        serde_json::from_value(v).map(Some).map_err(|e| {
            Error::internal(format!(
                "демо-шаблон {}: значення «{}» не прочитано: {e}",
                self.template,
                T::KEY
            ))
        })
    }

    /// Whether a part left a typed value.
    pub fn has_handover<T: Handover>(&self) -> bool {
        self.values.contains_key(T::KEY)
    }

    /// Appends a typed value to the list of its kind ([`handover`]) for a part of another module.
    pub fn push_handover<T: Handover>(&mut self, value: &T) -> Result<()> {
        self.push(T::KEY, value)
    }

    /// Takes the whole list of typed values that the parts left, empty if none did. A value of
    /// another shape is an internal error of the template.
    pub fn take_handovers<T: Handover>(&mut self) -> Result<Vec<T>> {
        let Some(v) = self.take(T::KEY) else {
            return Ok(Vec::new());
        };
        serde_json::from_value(v).map_err(|e| {
            Error::internal(format!(
                "демо-шаблон {}: список «{}» не прочитано: {e}",
                self.template,
                T::KEY
            ))
        })
    }

    /// Puts the list of typed values back, replacing it; does nothing when `values` is empty.
    pub fn put_handovers<T: Handover>(&mut self, values: &[T]) -> Result<()> {
        if values.is_empty() {
            return Ok(());
        }
        self.put(T::KEY, values)
    }

    /// Appends a value to the list `key`.
    pub fn push(&mut self, key: &str, value: impl Serialize) -> Result<()> {
        let v = serde_json::to_value(value)?;
        match self
            .values
            .entry(key.to_string())
            .or_insert_with(|| Value::Array(Vec::new()))
        {
            Value::Array(a) => a.push(v),
            Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::String(_)
            | Value::Object(_) => {
                return Err(Error::internal(format!(
                    "демо-шаблон {}: «{key}» не є списком",
                    self.template
                )));
            }
        }
        Ok(())
    }

    /// The list `key` (empty when no part pushed to it).
    pub fn list(&self, key: &str) -> Vec<Value> {
        self.get(key)
            .and_then(Value::as_array)
            .cloned()
            // saturate: the demo: a value without the list has no entries
            .unwrap_or_default()
    }

    /// The list `key` read as `T` (empty when no part pushed to it).
    pub fn list_of<T: DeserializeOwned>(&self, key: &str) -> Result<Vec<T>> {
        match self.get(key) {
            None => Ok(Vec::new()),
            Some(v) => serde_json::from_value(v.clone()).map_err(|e| {
                Error::internal(format!(
                    "демо-шаблон {}: список «{key}» не прочитано: {e}",
                    self.template
                ))
            }),
        }
    }

    /// Leaves a tax for the part that pays it.
    pub fn owe(&mut self, due: TaxDue) {
        self.dues.push(due);
    }

    /// The taxes due and not yet paid, in the order they were left. A payout checks them before it
    /// spends the money they will take, because a part pays them later with their dates.
    pub fn dues(&self) -> &[TaxDue] {
        &self.dues
    }

    /// Takes the taxes due, in the order they were left.
    pub fn take_dues(&mut self) -> Vec<TaxDue> {
        std::mem::take(&mut self.dues)
    }

    /// The driver does not close `month` of the running year after its operations: a part
    /// closes it later itself.
    pub fn keep_open(&mut self, month: u32) {
        if let Ok(p) = Period::new(self.year, month) {
            self.kept_open.insert(p);
        }
    }

    pub fn is_kept_open(&self, month: u32) -> bool {
        Period::new(self.year, month).is_ok_and(|p| self.kept_open.contains(&p))
    }

    /// Whether `period`, a month of any year, is kept open.
    pub fn is_period_kept_open(&self, period: Period) -> bool {
        self.kept_open.contains(&period)
    }

    // ---- dates ----------------------------------------------------------------------------

    pub fn date(&self, month: u32, day: u32) -> Result<NaiveDate> {
        NaiveDate::from_ymd_opt(self.year, month, day)
            .ok_or_else(|| Error::internal(format!("некоректна дата {day}.{month}.{}", self.year)))
    }

    /// The day of the opening balances: the day before the calendar of a volume database, otherwise
    /// the day before the first month of the story. That is 31 December of the year before for a
    /// story from January, 30 June for a database whose accounting starts on 1 July
    /// (`demo.seed {accountingStart: "MID_YEAR"}`), and 30 September for the three months of
    /// `demo_it_diia`.
    pub fn opening_day(&self) -> Result<NaiveDate> {
        let first = if self.plan.volume.is_on() {
            self.plan.start.first_day()
        } else {
            self.date(self.first, 1)?
        };
        first
            .pred_opt()
            .ok_or_else(|| Error::internal("день вступних залишків"))
    }

    /// The month of the opening balances ([`Demo::opening_day`]), whose salaries and taxes the
    /// opening leaves unpaid.
    pub fn opening_period(&self) -> Result<Period> {
        Ok(Period::of(self.opening_day()?))
    }

    /// The day from which a version of the accounting policy of the demo year is written: 1 January
    /// of [`Demo::year`], or the first day of accounting on the card (`accountingStartDate`) if
    /// that is later. A legal entity whose card has this start keeps its typical policy from that
    /// day (`policy::record_for_new`), which would shadow an earlier version (a database from 1
    /// July, `demo.seed {accountingStart: "MID_YEAR"}`).
    pub fn policy_from(&self) -> Result<NaiveDate> {
        let january = self.date(1, 1)?;
        Ok(match self.accounting_start()? {
            Some(start) => start.max(january),
            None => january,
        })
    }

    /// The first day of accounting on the card of the organization (`accountingStartDate`): `None`
    /// for a database whose books run from the earliest date (a story from January, the three
    /// months of `demo_it_diia`), the day for a database from 1 July. A setup document that takes
    /// effect with the start (the staffing table, the settings of production) is dated on it, not
    /// before.
    pub fn accounting_start(&self) -> Result<Option<NaiveDate>> {
        match self.ctx.read().catalog_item_opt(&self.org)? {
            Some(o) => crate::fields::Fields::get_date(&o.data, "accountingStartDate"),
            None => Ok(None),
        }
    }

    /// Whether the running month is the first month after the opening balances
    /// ([`Demo::opening_day`]), in which the wages and taxes that the opening left unpaid are paid:
    /// January of a story from January, July of a database from 1 July, the first month of the
    /// calendar of a volume database. Never true in the setup stage (no running month). A date
    /// outside the calendar is an error, not «another month».
    pub fn after_opening(&self) -> Result<bool> {
        if self.month == 0 {
            return Ok(false);
        }
        Ok(self.running_period()? == self.opening_period()?.next())
    }

    /// Day `day` of the running month.
    pub fn day(&self, day: u32) -> Result<NaiveDate> {
        self.date(self.month, day)
    }

    /// The day of the running month that `anchor` names. It is the day an anchored part runs on
    /// with the volume on; with the volume off the part dates its documents by the same rule
    /// ([`DemoDay::PayDay`]: the working day before a day off, by the production calendar).
    pub fn day_of(&self, anchor: DemoDay) -> Result<NaiveDate> {
        let read = self.ctx.read();
        anchor.date_in(self.running_period()?, &mut |d| {
            crate::platform::meta::base_date::is_working_day(&read, d)
        })
    }

    pub fn period(&self, month: u32) -> Result<Period> {
        Period::new(self.year, month).map_err(|_| Error::internal("некоректний місяць"))
    }

    pub fn last_day(&self, month: u32) -> Result<NaiveDate> {
        Ok(self.period(month)?.last_day())
    }

    /// The seeded months end with December: the year is closed at the end.
    pub fn whole_year(&self) -> bool {
        self.through == 12
    }

    // ---- calls ----------------------------------------------------------------------------

    /// Calls a registered RPC method inside the current transaction, without running the
    /// calculators (`WriteCtx::call_handler`); a method no module registered is an internal
    /// error of the template.
    pub fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        call(self.ctx, method, params)
    }

    pub fn catalog(&mut self, catalog_type: &str, name: &str, mut data: Value) -> Result<Id> {
        let fillers = self.ctx.read().app().demo_cards(catalog_type);
        if let Value::Object(row) = &mut data {
            for filler in fillers {
                (filler.fill)(self, row)?;
            }
        }
        let item = self.call(
            "catalog.save",
            json!({"type": catalog_type, "item": {"name": name, "data": data}}),
        )?;
        id_of(&item)
    }

    pub fn by_code(&self, catalog_type: &str, code: &str) -> Result<Id> {
        Ok(self.ctx.require_catalog_by_code(catalog_type, code)?.id)
    }

    /// Saves and posts a document; returns the stored document.
    pub fn post(
        &mut self,
        doc_type: &str,
        date: NaiveDate,
        header: Value,
        tables: Value,
    ) -> Result<Value> {
        let doc = json!({"type": doc_type, "org": self.org, "date": date,
                         "header": header, "tables": tables});
        self.post_json(doc)
    }

    /// Like [`post`](Self::post) with a comment of the document.
    pub fn post_commented(
        &mut self,
        doc_type: &str,
        date: NaiveDate,
        comment: &str,
        header: Value,
        tables: Value,
    ) -> Result<Value> {
        let doc = json!({"type": doc_type, "org": self.org, "date": date, "comment": comment,
                         "header": header, "tables": tables});
        self.post_json(doc)
    }

    /// Makes a new draft of `doc_type` (`doc.new`, with the defaults of the form), merges in
    /// `header`, replaces `tables`, runs what the form runs by itself on such a draft
    /// ([`run_form_commands`], [`FormRun::Typed`]), then saves and posts it.
    pub fn post_new(
        &mut self,
        doc_type: &str,
        date: NaiveDate,
        header: Value,
        tables: Value,
    ) -> Result<Value> {
        let mut doc = self.call(
            "doc.new",
            json!({"type": doc_type, "org": self.org, "date": date}),
        )?;
        if let Value::Object(h) = header {
            for (k, v) in h {
                doc["header"][k] = v;
            }
        }
        if let Value::Object(t) = tables {
            for (k, v) in t {
                doc["tables"][k] = v;
            }
        }
        let doc = run_form_commands(self.ctx, doc, FormRun::Typed)?;
        self.post_json(doc)
    }

    pub fn post_json(&mut self, doc: Value) -> Result<Value> {
        self.call("doc.save", json!({"doc": doc, "post": true}))
    }

    /// A new draft «на підставі» another document, as the form opens it: with the commands its
    /// type runs on a new draft ([`run_form_commands`]).
    pub fn based_on(&mut self, doc_type: &str, source: Id) -> Result<Value> {
        let draft = self.call(
            "doc.new",
            json!({"type": doc_type, "org": self.org, "basedOn": source}),
        )?;
        run_form_commands(self.ctx, draft, FormRun::New)
    }

    /// Closes a month (with the period lock); an unsuccessful closing stops the seeding with
    /// the diagnostics of the failed step.
    pub fn close_month(&mut self, month: u32) -> Result<()> {
        let period = self.period(month)?;
        let started = std::time::Instant::now();
        let r = self.call(
            "closing.month.close",
            json!({"org": self.org, "period": period}),
        )?;
        if self.plan.volume.is_on() {
            tracing::debug!(
                template = self.template,
                %period,
                // saturate: a log line: a duration above u64 milliseconds is capped
                ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                "demo month closing"
            );
        }
        if r["closed"] != json!(true) {
            return Err(Error::business(format!(
                "Демо-дані не створено: не вдалося закрити {}: {}",
                period.label_ua(),
                failure_text(self.ctx.app(), &r)?
            )));
        }
        Ok(())
    }

    /// The number of documents of the organization, including the system closing documents.
    pub fn document_count(&self) -> Result<i64> {
        // Exact for a template of any volume: reads only the heads, no rows.
        let heads = self.ctx.all_document_heads(&DocFilter {
            org: Some(self.org),
            ..Default::default()
        })?;
        i64::try_from(heads.len()).map_err(|e| Error::internal(e.to_string()))
    }
}

/// When the form runs the commands of a type by itself ([`run_form_commands`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormRun {
    /// A new draft as `doc.new` gave it: the commands marked `onNew`.
    New,
    /// A draft whose fields were typed in: the draft is recalculated first, then the commands
    /// marked `onChange` run over it (what the form reruns after accepted changes). Commands marked
    /// only `onNew` do not run: the form runs them on the new draft, before anything is typed, so
    /// the typed values (the rows of «Заява зі скаргою (Д6)») stay as they were typed.
    Typed,
}

/// Runs what the form does by itself with a draft: the commands of its type that it runs on a new
/// draft (`onNew`) and on an accepted change of a field (`onChange`). These are what the type
/// computes from the history of the books (the lines of «Уточнюючий розрахунок з ПДВ», the amounts
/// of «Операція з виведення капіталу»), which `doc.new`, `doc.recalculate` and `doc.save` do not
/// read. Each available command (`availableActions[].enabled`) runs by its own request `{doc}`, in
/// the order of the metadata; a document it returns replaces the draft, and header values it
/// returns are merged into it. The generators of the demo databases and of the samples build their
/// documents as the accountant does in the form.
pub fn run_form_commands(ctx: &mut WriteCtx<'_>, mut doc: Value, run: FormRun) -> Result<Value> {
    let ty = doc
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::internal(format!("документ без типу: {doc}")))?
        .to_string();
    let commands: Vec<(String, Vec<String>)> = match ctx.app().document_meta(&ty) {
        Some(m) => m
            .commands
            .iter()
            .filter(|c| match run {
                FormRun::New => c.on_new,
                FormRun::Typed => !c.on_change.is_empty(),
            })
            .map(|c| (c.method.clone(), c.needs.clone()))
            .collect(),
        None => Vec::new(),
    };
    if commands.is_empty() {
        return Ok(doc);
    }
    if run == FormRun::Typed {
        doc = call(ctx, "doc.recalculate", json!({"doc": doc, "changed": []}))?;
    }
    for (method, needs) in commands {
        // A method called from code answers without `availableActions` (code reads it, not a form,
        // `decorate_document`): the generator has every permission, so the command is available
        // unless a field it needs is blank, which is the check the form makes.
        let enabled = match doc.get("availableActions").and_then(Value::as_array) {
            Some(actions) => actions
                .iter()
                .find(|x| x.get("id").and_then(Value::as_str) == Some(method.as_str()))
                // saturate(own_value): never damaged — the server's own `availableActions` writes `enabled` as a
                // JSON boolean; an action listed without it is available (the shape of the answer)
                .is_some_and(|x| x.get("enabled").and_then(Value::as_bool).unwrap_or(true)),
            None => needs.iter().all(|f| {
                !crate::platform::meta::fields::value::is_blank(
                    doc.get("header").and_then(|h| h.get(f)),
                )
            }),
        };
        if !enabled {
            continue;
        }
        let answer = call(ctx, &method, json!({"doc": doc.clone()}))?;
        if answer.get("header").is_some() {
            doc = answer;
        } else if let (Some(values), Some(header)) = (
            answer.as_object(),
            doc.get_mut("header").and_then(Value::as_object_mut),
        ) {
            for (k, v) in values {
                if !v.is_null() {
                    header.insert(k.clone(), v.clone());
                }
            }
        }
    }
    Ok(doc)
}

/// Calls a registered RPC method inside the current transaction (see [`Demo::call`]).
pub fn call(ctx: &mut WriteCtx<'_>, method: &str, params: Value) -> Result<Value> {
    if ctx.app().rpc_method(method).is_none() {
        return Err(Error::internal(format!(
            "метод «{method}» не зареєстровано"
        )));
    }
    ctx.call_handler(method, params)
}

/// Identifier in the `id` field of a response.
pub fn id_of(v: &Value) -> Result<Id> {
    v.get("id")
        .and_then(Value::as_str)
        // saturate(own_value): the demo: the server's own answer; a value without an id is reported
        // just below (ok_or_else)
        .and_then(|s| Id::parse(s).ok())
        .ok_or_else(|| Error::internal(format!("у відповіді немає ідентифікатора: {v}")))
}

/// Amount in a field of a response (missing or empty → zero).
pub fn amount_of(v: &Value, key: &str) -> Result<Amount> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(Amount::ZERO),
        Some(Value::String(s)) if s.is_empty() => Ok(Amount::ZERO),
        Some(Value::String(s)) => s
            .parse()
            .map_err(|_| Error::internal(format!("некоректна сума «{s}» у полі {key}"))),
        Some(other) => Err(Error::internal(format!(
            "некоректна сума {other} у полі {key}"
        ))),
    }
}

/// An identifier in a value (a JSON string).
pub fn id_in(v: &Value) -> Result<Id> {
    v.as_str()
        // saturate(own_value): the demo: the server's own answer; a value that is no id is reported
        // just below (ok_or_else)
        .and_then(|s| Id::parse(s).ok())
        .ok_or_else(|| Error::internal(format!("некоректний ідентифікатор {v}")))
}

/// The part of the answer of `closing.month.close` (and of each of the `months` of
/// `closing.year.close`) that says why closing failed.
#[derive(Deserialize)]
struct ClosingFailure {
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    notices: Vec<crate::error::FieldError>,
    #[serde(default)]
    months: Vec<ClosingFailure>,
}

/// Human-readable text of a failed closing: the error and the errors of the steps. It reads the
/// answer of `closing.month.close` (`error`, and `notices` whose field is the code of the step) or
/// the last month of `closing.year.close`. `app` supplies the step names. An answer of another
/// shape is an error.
pub fn failure_text(app: &crate::App, r: &Value) -> Result<String> {
    let answer = ClosingFailure::deserialize(r)?;
    let month = match answer.months.last() {
        Some(last) => last,
        None => &answer,
    };
    let mut parts: Vec<String> = Vec::new();
    for e in [&answer.error, &month.error].into_iter().flatten() {
        if !parts.contains(e) {
            parts.push(e.clone());
        }
    }
    for n in &month.notices {
        match app.closing_steps().iter().find(|s| s.code() == n.field) {
            Some(step) => parts.push(format!("{}: {}", step.label(), n.message)),
            // A notice of the whole closing, not of a step.
            None => parts.push(n.message.clone()),
        }
    }
    Ok(if parts.is_empty() {
        "закриття не виконано".to_string()
    } else {
        parts.join("; ")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{AppBuilder, Module};
    use rust_decimal::Decimal;

    fn nothing(_: &mut Demo<'_, '_>) -> Result<()> {
        Ok(())
    }

    struct Parts(&'static str, &'static [(DemoStage, u32)]);

    impl Module for Parts {
        fn manifest(&self) -> crate::platform::manifest::Manifest {
            crate::platform::manifest::Manifest::new(self.0, self.0)
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
        }
        fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
            let mut app = m.app().core();
            for &(stage, order) in self.1 {
                app.demo(DemoPart::new("demo_x", stage, order, "крок", nothing));
            }
        }
    }

    #[test]
    fn parts_run_by_stage_and_order_whoever_registered_them() {
        let app = AppBuilder::new()
            .module(Parts(
                "b",
                &[(DemoStage::Month, 20), (DemoStage::Setup, 30)],
            ))
            .module(Parts(
                "a",
                &[(DemoStage::Month, 10), (DemoStage::Setup, 40)],
            ))
            .build()
            .unwrap();
        let seen: Vec<(DemoStage, u32, &str)> = app
            .demo_parts("demo_x")
            .iter()
            .map(|p| (p.part.stage, p.part.order, p.module.as_str()))
            .collect();
        assert_eq!(
            seen,
            [
                (DemoStage::Setup, 30, "b"),
                (DemoStage::Setup, 40, "a"),
                (DemoStage::Month, 10, "a"),
                (DemoStage::Month, 20, "b"),
            ]
        );
        assert!(app.demo_parts("demo_y").is_empty());
        assert_eq!(app.demo_all_parts().len(), 4);
    }

    #[test]
    fn an_order_taken_twice_fails_the_build() {
        let err = match AppBuilder::new()
            .module(Parts(
                "a",
                &[(DemoStage::Month, 10), (DemoStage::Setup, 10)],
            ))
            .module(Parts("b", &[(DemoStage::Month, 10)]))
            .build()
        {
            Err(e) => e.to_string(),
            Ok(_) => panic!("must fail"),
        };
        assert!(
            err.contains(
                "demo template `demo_x`: Month order 10 is taken twice: by a «крок» and by b «крок»"
            ),
            "{err}"
        );
    }

    #[test]
    fn the_same_part_for_several_templates() {
        struct Both;
        impl Module for Both {
            fn manifest(&self) -> crate::platform::manifest::Manifest {
                crate::platform::manifest::Manifest::new("both", "both")
                    .applies_to_all("тестова реєстрація")
                    .version("0.1.0")
            }
            fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
                for template in ["demo_a", "demo_b"] {
                    m.demo(DemoPart {
                        template,
                        ..DemoPart::month("", 10, "крок", nothing)
                    });
                }
            }
        }
        let app = AppBuilder::new().module(Both).build().unwrap();
        assert_eq!(app.demo_parts("demo_a").len(), 1);
        assert_eq!(app.demo_parts("demo_b")[0].part.template, "demo_b");
    }

    /// The modules of a template: those of its parts and the members (`members.rs`), in the
    /// order of the application, without the application crate of the demo.
    #[test]
    fn the_modules_of_a_template_are_those_of_its_parts_and_its_members() {
        struct Member;
        impl Module for Member {
            fn manifest(&self) -> crate::platform::manifest::Manifest {
                crate::platform::manifest::Manifest::new("member", "member")
                    .applies_to_all("тестова реєстрація")
                    .version("0.1.0")
            }
            fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
                m.contribute::<DemoMembers>(member("demo_x", "відбиток місяця"));
                m.contribute::<DemoMembers>(member("demo_y", "відбиток місяця"));
            }
        }
        let app = AppBuilder::new()
            .module(Parts("app", &[(DemoStage::Setup, 1)]))
            .module(Member)
            .module(Parts("b", &[(DemoStage::Month, 20)]))
            .module(Parts("idle", &[]))
            .build()
            .unwrap();
        assert_eq!(app.demo_modules("demo_x", "app"), ["member", "b"]);
        assert_eq!(app.demo_modules("demo_y", "app"), ["member"]);
        assert!(app.demo_modules("demo_z", "app").is_empty());
    }

    #[test]
    fn helpers_read_amounts_and_ids() {
        let v =
            json!({"id": "01a189b6-79ee-7540-bcae-7be494607874", "t": {"vat": "12.50", "e": ""}});
        assert!(id_of(&v).is_ok());
        assert!(id_in(&v["id"]).is_ok());
        assert!(id_of(&json!({})).is_err());
        assert_eq!(
            amount_of(&v["t"], "vat").unwrap(),
            Amount::new(Decimal::new(1250, 2))
        );
        assert_eq!(amount_of(&v["t"], "e").unwrap(), Amount::ZERO);
        assert_eq!(amount_of(&v["t"], "missing").unwrap(), Amount::ZERO);
        assert!(amount_of(&json!({"x": "abc"}), "x").is_err());
        assert!(amount_of(&json!({"x": 5}), "x").is_err());
    }

    #[test]
    fn failure_text_lists_error_diagnostics() {
        let t = crate::testing::TestApp::new();
        let r = json!({"closed": false, "error": "Крок завершився помилкою", "notices": [
            {"field": "close_income_expense", "message": "немає рахунку"}]});
        let label = t
            .app
            .closing_steps()
            .iter()
            .find(|s| s.code() == "close_income_expense")
            .map(|s| s.label().to_string())
            .unwrap();
        assert_eq!(
            failure_text(&t.app, &r).unwrap(),
            format!("Крок завершився помилкою; {label}: немає рахунку")
        );
        // A year: its last month.
        let year = json!({"closed": false, "months": [r]});
        assert_eq!(
            failure_text(&t.app, &year).unwrap(),
            failure_text(&t.app, &r).unwrap()
        );
        assert_eq!(
            failure_text(&t.app, &json!({})).unwrap(),
            "закриття не виконано"
        );
        assert!(failure_text(&t.app, &json!({"notices": "не перелік"})).is_err());
    }

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    /// The weekdays, as the calendar without a provider.
    fn weekdays(d: NaiveDate) -> Result<bool> {
        Ok(kernel::dates::is_weekday(d))
    }

    #[test]
    fn which_parts_run_where() {
        let story = DemoPart::month("demo_x", 10, "історія", nothing);
        let routine = story.multi_year();
        let salaries = story.on_day(DemoDay::Of(5));
        let volume_month = story.volume();
        let day = DemoPart::day("demo_x", 10, "день", nothing);
        let setup = DemoPart::setup("demo_x", 10, "майстер-дані", nothing);
        let volume_setup = setup.volume();
        let (fifth, sixth) = (Slot::Day(d("2026-03-05")), Slot::Day(d("2026-03-06")));
        let off = Volume::Off;
        let on = Volume::Smoke;
        // off: the story alone, with anchors ignored and no Day or volume parts
        assert!(
            story
                .runs(off, Slot::MonthEnd, true, &mut weekdays)
                .unwrap()
        );
        assert!(
            salaries
                .runs(off, Slot::MonthEnd, true, &mut weekdays)
                .unwrap()
        );
        assert!(!salaries.runs(off, fifth, true, &mut weekdays).unwrap());
        assert!(!day.runs(off, fifth, true, &mut weekdays).unwrap());
        assert!(
            !volume_month
                .runs(off, Slot::MonthEnd, true, &mut weekdays)
                .unwrap()
        );
        assert!(
            setup.runs(off, Slot::Setup, false, &mut weekdays).unwrap()
                && !volume_setup
                    .runs(off, Slot::Setup, false, &mut weekdays)
                    .unwrap()
        );
        // on: Day parts every day, anchored parts on their day only
        assert!(
            day.runs(on, fifth, false, &mut weekdays).unwrap()
                && day.runs(on, sixth, true, &mut weekdays).unwrap()
        );
        assert!(
            salaries.runs(on, fifth, true, &mut weekdays).unwrap()
                && !salaries.runs(on, sixth, true, &mut weekdays).unwrap()
        );
        assert!(
            !salaries
                .runs(on, Slot::MonthEnd, true, &mut weekdays)
                .unwrap()
        );
        assert!(
            volume_setup
                .runs(on, Slot::Setup, false, &mut weekdays)
                .unwrap()
        );
        // A story part outside the months of the story only when it is multi-year.
        assert!(story.runs(on, Slot::MonthEnd, true, &mut weekdays).unwrap());
        assert!(
            !story
                .runs(on, Slot::MonthEnd, false, &mut weekdays)
                .unwrap()
        );
        assert!(
            routine
                .runs(on, Slot::MonthEnd, false, &mut weekdays)
                .unwrap()
        );
        assert!(!salaries.runs(on, fifth, false, &mut weekdays).unwrap());
        assert!(
            volume_month
                .runs(on, Slot::MonthEnd, false, &mut weekdays)
                .unwrap()
        );
        // stages do not mix
        assert!(
            !story.runs(on, Slot::Setup, true, &mut weekdays).unwrap()
                && !setup.runs(on, Slot::MonthEnd, true, &mut weekdays).unwrap()
        );
        assert!(!day.runs(on, Slot::MonthEnd, true, &mut weekdays).unwrap());
        // A part with the labels of R runs only in a database seeded with them
        // (`demo.seed {analytics}`), the other parts whatever the flag.
        let labels = story.multi_year().labels();
        assert!(labels.runs_with_labels(true) && !labels.runs_with_labels(false));
        assert!(story.runs_with_labels(true) && story.runs_with_labels(false));
    }

    #[test]
    fn anchors_fall_on_their_day() {
        let on = |a: DemoDay, day: &str| a.falls_on(d(day), &mut weekdays).unwrap();
        assert!(on(DemoDay::Of(31), "2026-02-28"));
        assert!(on(DemoDay::Of(31), "2026-04-30"));
        assert!(!on(DemoDay::Of(31), "2026-03-30"));
        assert!(on(DemoDay::Last, "2028-02-29"));
        assert!(!on(DemoDay::Last, "2028-02-28"));
        assert!(on(DemoDay::Of(5), "2026-11-05"));
        // ч. 2 ст. 115 КЗпП: 05.04.2026 is a Sunday, so the pay day is Friday 03.04.2026; a working
        // 5th is its own pay day; a plain day anchor ignores days off
        assert!(on(DemoDay::PayDay(5), "2026-04-03"));
        assert!(!on(DemoDay::PayDay(5), "2026-04-05"));
        assert!(!on(DemoDay::PayDay(5), "2026-04-04"));
        assert!(on(DemoDay::PayDay(5), "2026-11-05"));
        assert!(on(DemoDay::Of(5), "2026-04-05"));
        let period = Period::new(2026, 9).unwrap();
        // 05.09.2026 is a Saturday
        assert_eq!(
            DemoDay::PayDay(5).date_in(period, &mut weekdays).unwrap(),
            d("2026-09-04")
        );
    }

    #[test]
    fn wrong_declarations_fail_the_build() {
        struct Wrong;
        impl Module for Wrong {
            fn manifest(&self) -> crate::platform::manifest::Manifest {
                crate::platform::manifest::Manifest::new("wrong", "wrong")
                    .applies_to_all("тестова реєстрація")
                    .version("0.1.0")
            }
            fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
                let mut app = m.app().core();
                app.demo(DemoPart::setup("demo_x", 1, "майстер", nothing).on_day(DemoDay::Last))
                    .demo(DemoPart::month("demo_x", 2, "нуль", nothing).on_day(DemoDay::Of(0)))
                    .demo(DemoPart::setup("demo_x", 3, "роки", nothing).multi_year());
            }
        }
        let err = match AppBuilder::new().module(Wrong).build() {
            Err(e) => e.to_string(),
            Ok(_) => panic!("must fail"),
        };
        assert!(
            err.contains("only a Month part is anchored to a day"),
            "{err}"
        );
        assert!(
            err.contains("anchor day 0 is not a day of a month"),
            "{err}"
        );
        assert!(err.contains("only a Month part is multi-year"), "{err}");
    }

    #[test]
    fn dues_add_up_per_day_account_and_tax() {
        let day = d("2026-03-10");
        let bank = Id::from_u128(1);
        let (pdfo, esv) = (
            crate::typed::Ref::new(Id::from_u128(2)),
            crate::typed::Ref::new(Id::from_u128(3)),
        );
        let dues = vec![
            TaxDue::new(day, bank, pdfo, "100.10")
                .unwrap()
                .purpose("ПДФО"),
            TaxDue::new(day, bank, esv, "50").unwrap(),
            TaxDue::new(day, bank, pdfo, Amount::new(Decimal::new(20090, 2)))
                .unwrap()
                .purpose("ПДФО"),
            TaxDue::new(d("2026-03-11"), bank, pdfo, "1").unwrap(),
        ];
        let out = aggregate_dues(dues).unwrap();
        assert_eq!(out.len(), 3);
        assert_eq!(
            out[0].amount_value().unwrap(),
            Amount::new(Decimal::new(30100, 2))
        );
        assert_eq!(out[0].purpose.as_deref(), Some("ПДФО"));
        assert_eq!(out[1].tax, esv.id());
        let v = serde_json::to_value(&out[0]).unwrap();
        assert_eq!(serde_json::from_value::<TaxDue>(v).unwrap(), out[0]);
    }

    #[test]
    fn a_tax_due_keeps_the_amount_as_given() {
        let d = NaiveDate::from_ymd_opt(2026, 3, 10).unwrap();
        let due = TaxDue::new(d, Id::new(), crate::typed::Ref::new(Id::new()), "36000")
            .unwrap()
            .purpose("Податок");
        assert_eq!(due.amount, json!("36000"));
        assert_eq!(due.purpose.as_deref(), Some("Податок"));
    }
}
