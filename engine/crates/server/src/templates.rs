//! Templates for creating a database: `empty` and the demo companies.
//!
//! The list comes from the demo module's `demo.template.list` if the module registers that method;
//! otherwise the server describes the templates itself: `demo_trade` (the existing `demo.seed`) is
//! available, and `demo_production` and `demo_fop3` are announced as «Буде в наступній версії». By
//! default the demo year is the last finished year (the demo module's `defaultYear`). The server's
//! own list offers the years from 2025 to the previous year; the demo module may also offer the
//! current year seeded up to the last finished month (`periods[].partial`), so that months that
//! have not come yet are never closed.

use chrono::{Datelike, NaiveDate};
use engine::demo::{Cutoff, DemoTemplate, Volume};
use engine::kernel::Period;
use engine::{App, Error};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The demo seeder methods of the build (the extension point `engine::app::DemoMethods`,
/// contributed by the demo module). The server seeds and lists the templates through them and names
/// no module. `None` if the build has no demo module (or its seeder is not registered).
pub fn seeder(app: &App) -> Option<&engine::app::DemoSeeder> {
    app.demo_seeder()
        .filter(|d| app.rpc_method(&d.seed).is_some())
}

/// The seeder of the demo data (`demo.seed` of the demo module).
pub fn seed_method(app: &App) -> Result<&str, Error> {
    seeder(app).map(|d| d.seed.as_str()).ok_or_else(no_seeder)
}

/// The method for the next steps of a volume database (the demo module's `demo.extend`).
pub fn extend_method(app: &App) -> Result<&str, Error> {
    seeder(app)
        .and_then(|d| d.extend.as_deref())
        .filter(|m| app.rpc_method(m).is_some())
        .ok_or_else(no_seeder)
}

/// The list of the demo templates (`demo.template.list` of the demo module), when it is
/// registered.
pub fn templates_method(app: &App) -> Option<&str> {
    app.demo_seeder()
        .map(|d| d.templates.as_str())
        .filter(|m| app.rpc_method(m).is_some())
}

fn no_seeder() -> Error {
    Error::business("Модуль демо-даних не підключено")
}

/// The template of an empty database (only the chart of accounts and reference data).
pub const EMPTY: &str = "empty";
/// The demo trading company (the existing `demo.seed`).
pub const DEMO_TRADE: &str = DemoTemplate::Trade.code();

/// The template a database is created from (`infobase.create {template}`): an empty database or any
/// template of the demo module ([`DemoTemplate`]; `infobase.template.list` tells whether it is
/// available in this build). [`BaseTemplate::of`] matches every demo template, so a new one does
/// not compile until the server has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum BaseTemplate {
    #[value(code = EMPTY)]
    Empty,
    #[value(code = DemoTemplate::Trade.code())]
    Trade,
    #[value(code = DemoTemplate::TradeRetail.code())]
    TradeRetail,
    #[value(code = DemoTemplate::Production.code())]
    Production,
    #[value(code = DemoTemplate::Fop3.code())]
    Fop3,
    #[value(code = DemoTemplate::ItDiia.code())]
    ItDiia,
}

impl BaseTemplate {
    pub const fn of(template: DemoTemplate) -> BaseTemplate {
        match template {
            DemoTemplate::Trade => BaseTemplate::Trade,
            DemoTemplate::TradeRetail => BaseTemplate::TradeRetail,
            DemoTemplate::Production => BaseTemplate::Production,
            DemoTemplate::Fop3 => BaseTemplate::Fop3,
            DemoTemplate::ItDiia => BaseTemplate::ItDiia,
        }
    }
}

/// What `infobase.reset {mode}` leaves behind: an empty database or a demo company of `template`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum ResetMode {
    #[value(code = EMPTY)]
    Empty,
    #[value(code = "template")]
    Template,
}
/// First demo year.
pub const FIRST_DEMO_YEAR: i32 = 2025;

/// A template as `demo.template.list` returns it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "BaseTemplate")]
pub struct Template {
    pub code: String,
    pub label: String,
    pub description: String,
    /// The company in three short lines, to help someone who sees the program for the first time
    /// choose; absent in the server's own list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<TemplateCard>,
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default)]
    pub years: Vec<i32>,
    /// The working period the client opens after creation (`YYYY-MM`) for the default year.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_period_hint: Option<String>,
    /// The year seeded when the request names none (the last finished year); `None` means the last
    /// of `years`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_year: Option<i32>,
    /// Every offered year with its seeded months and working period (from the demo module's
    /// `demo.template.list`); empty in the server's own list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub periods: Vec<TemplatePeriod>,
    /// The database with the volume layer (`volume: "FULL"` of `infobase.create`), absent if the
    /// template offers none; `image` means a prebuilt image ships with this build.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<TemplateVolume>,
}

/// The company of a template in three short lines (`demo.template.list` → `card`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "BaseTemplateCard")]
pub struct TemplateCard {
    /// What the company does.
    pub business: String,
    /// Its taxation and whether it pays VAT.
    pub taxation: String,
    /// Whose work the example resembles and what it shows.
    pub suits: String,
}

/// What a template's volume database holds (`demo.template.list` → `volume`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "BaseTemplateVolume")]
pub struct TemplateVolume {
    /// The first month of the calendar (`YYYY-MM`).
    pub from: String,
    /// The default cutoff: yesterday.
    pub through: String,
    /// The working period after creation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_period_hint: Option<String>,
    /// What the database will contain, for the creation dialog.
    #[serde(default)]
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimate: Option<VolumeEstimate>,
    /// A prebuilt image is shipped (`data/demo/<template>.oblikdemo`): only the days after it
    /// are seeded.
    #[serde(default)]
    pub image: bool,
}

/// The size of a full volume database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "BaseTemplateVolumeEstimate")]
pub struct VolumeEstimate {
    /// Documents, about.
    pub documents: u32,
    /// Months of the calendar, the open month of the cutoff included.
    pub months: u32,
}

/// How far a volume database is seeded: the client calls `infobase.demo.extend` until `complete`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "BaseSeeding")]
pub struct Seeding {
    /// `SMOKE` / `FULL`.
    pub volume: String,
    /// The first month of the calendar.
    pub from: String,
    /// The requested cutoff, else yesterday.
    pub through: String,
    /// The last seeded date (the day before `from` after the setup).
    pub cursor: String,
    /// Whether the database is seeded up to `through`.
    pub complete: bool,
    /// Months up to `through`, the open one included.
    pub months: u32,
    /// Months done (a month whose closing is next does not count).
    pub months_done: u32,
    /// The days of the cursor's month are done, its closing is the next step (absent: no).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub month_end: bool,
    /// Whether the database started from a prebuilt image.
    #[serde(default)]
    pub image: bool,
    /// The `through` of `infobase.create`; absent means yesterday.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested: Option<String>,
}

impl Seeding {
    /// How far the saved session `state` is seeded towards `target` (never earlier than the plan's
    /// own cutoff).
    pub fn of(
        state: &engine::demo::DemoState,
        target: Cutoff,
        requested: Option<&str>,
        image: bool,
    ) -> Seeding {
        let start = state.plan.start;
        let target = if target.last_date() < state.plan.through.last_date() {
            state.plan.through
        } else {
            target
        };
        let done = state.cursor.done_through();
        let month_end = state.cursor.month_end_pending();
        // Re-closing the months that an upgrade made «потребує перезакриття» is part of seeding:
        // the client continues until it is done (`engine::demo::RECLOSING`).
        let complete = done >= target.last_date()
            && !month_end
            && !state.values.contains_key(engine::demo::RECLOSING);
        // saturate: a target before the start leaves no months to seed, so zero
        let months = u32::try_from(start.months_until(target.period()) + 1).unwrap_or(0);
        let months_done = if done < start.first_day() {
            0
        } else {
            let p = Period::of(done);
            let whole = !month_end && (done == p.last_day() || done >= target.last_date());
            // saturate: a cursor that is before the start counts no months done, zero
            u32::try_from(start.months_until(p) + i32::from(whole)).unwrap_or(0)
        };
        Seeding {
            volume: state.plan.volume.code().to_string(),
            from: start.to_string(),
            through: target.to_string(),
            cursor: done.format("%Y-%m-%d").to_string(),
            complete,
            months,
            months_done: months_done.min(months),
            month_end,
            image,
            requested: requested.map(str::to_string),
        }
    }
}

/// The volume of `infobase.create` / `infobase.reset` (`OFF` means the story, returned as `None`).
pub fn parse_volume(volume: Option<Volume>) -> Option<Volume> {
    volume.filter(|v| v.is_on())
}

/// The cutoff a volume database is seeded to: `through` (`YYYY-MM` / `YYYY-MM-DD`), else yesterday;
/// an invalid one is 1001 on `through`.
pub fn target(through: Option<&str>, today: NaiveDate) -> Result<Cutoff, Error> {
    match through.map(str::trim).filter(|t| !t.is_empty()) {
        None => Ok(Cutoff::yesterday(today)),
        Some(t) => Cutoff::parse(t).ok_or_else(|| {
            Error::field(
                "through",
                format!("Межа демо-даних «{t}»: очікується РРРР-ММ або РРРР-ММ-ДД"),
            )
        }),
    }
}

/// The year of a story database limited to `through` (`infobase.create {through}` without a volume,
/// `YYYY-MM`): the year of the limit, which `year`, if given, must match. The demo module checks
/// the month (`demo.seed {through}`: a finished month the template can seed).
pub fn story_year(code: &str, year: Option<i64>, through: &str) -> Result<i32, Error> {
    if code == EMPTY {
        return Err(Error::field(
            "through",
            "Межа демо-даних задається лише для демо-шаблону",
        ));
    }
    let t = through.trim();
    let bad = || {
        Error::field(
            "through",
            format!(
                "Межа демо-даних без обсягу — місяць у форматі РРРР-ММ (останній місяць операцій), а не «{t}»"
            ),
        )
    };
    let y = match t.split_once('-') {
        Some((y, m)) if y.len() == 4 && m.len() == 2 => y.parse::<i32>().map_err(|_| bad())?,
        _ => return Err(bad()),
    };
    if let Some(year) = year
        && year != i64::from(y)
    {
        return Err(Error::field(
            "through",
            format!("Межа {t} не належить до {year} року демо-даних"),
        ));
    }
    Ok(y)
}

/// Checks that a volume database can be made from template `code`: it is available and offers a
/// volume.
pub fn check_volume(templates: &[Template], code: &str, year: Option<i64>) -> Result<(), Error> {
    if code == EMPTY {
        return Err(Error::field(
            "volume",
            "Обсяг даних задається лише для демо-шаблону",
        ));
    }
    resolve(templates, code, None)?;
    if year.is_some() {
        return Err(Error::field(
            "year",
            "Рік задається лише для короткого прикладу (volume: OFF): демо-дані з обсягом починаються з першого року шаблону",
        ));
    }
    let t = templates.iter().find(|t| t.code == code);
    if t.is_none_or(|t| t.volume.is_none()) {
        return Err(Error::field(
            "volume",
            "Цей шаблон не пропонує демо-даних з обсягом",
        ));
    }
    Ok(())
}

/// Sets up a volume database in a freshly initialized one:
/// `demo.seed {template, volume, through, months: 0}` creates the organization, the master data and
/// the opening balances; the months follow via `demo.extend` ([`extend`]).
pub fn seed_volume_setup(
    app: &App,
    conn: &mut Connection,
    code: &str,
    volume: Volume,
    through: Option<&str>,
) -> Result<(), Error> {
    let mut params = json!({"template": code, "volume": volume.code(), "months": 0});
    if let Some(t) = through {
        params["through"] = json!(t);
    }
    app.call(conn, seed_method(app)?, params)?;
    // Seeding writes bypass the change feed (`App::is_seeding_method`), so whatever was kept of
    // this database is forgotten (`engine::artifacts`).
    app.forget_base_artifacts(conn);
    Ok(())
}

/// How far database `conn` is seeded towards `requested` (yesterday if `None`); `None` for a
/// database without volume seeding. While a `demo.extend` task runs, the seeding is not complete,
/// whatever its saved session says: the first step of re-closing the months after an upgrade may
/// not have been committed yet ([`STEP_WAIT`]), and nothing else tells of it.
pub fn seeding_of(
    app: &App,
    conn: &Connection,
    requested: Option<&str>,
    today: NaiveDate,
    image: bool,
) -> Result<Option<Seeding>, Error> {
    let Some(state) = crate::demo_image::session_state(app, conn) else {
        return Ok(None);
    };
    let target = target(requested, today)?;
    let mut seeding = Seeding::of(&state, target, requested, image);
    // A build without `demo.extend` has no task to run.
    if seeding.complete && extend_method(app).is_ok() {
        seeding.complete = running_extend(app, conn)?.is_none();
    }
    Ok(Some(seeding))
}

/// How long `infobase.demo.extend` waits for seeding steps before answering with how far they got.
/// The client shows progress at this pace while the steps continue on the server queue, each in its
/// own transaction within a step's budget (the smallest step is a part of a day, a month-end part
/// or a closing).
pub const STEP_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// The `demo.extend` task of database `conn` towards `requested` (yesterday if `None`): the running
/// one, or a new one started in one short transaction (`engine::platform::steps`). Its steps run
/// afterwards, each in its own transaction; the days done stay done whatever happens next.
pub fn start_extend(
    app: &App,
    conn: &mut Connection,
    actor: &engine::Actor,
    requested: Option<&str>,
) -> Result<engine::kernel::Id, Error> {
    let method = extend_method(app)?;
    if let Some(running) = running_extend(app, conn)? {
        return Ok(running);
    }
    let mut params = json!({});
    if let Some(t) = requested {
        params["through"] = json!(t);
    }
    let called = app.call_as_later(conn, actor, method, params)?;
    engine::platform::steps::pending(&called.answer)
        .ok_or_else(|| Error::internal(format!("{method} не почав задачу")))
}

/// The running `demo.extend` task of database `conn`, if any.
pub fn running_extend(app: &App, conn: &Connection) -> Result<Option<engine::kernel::Id>, Error> {
    let method = extend_method(app)?;
    Ok(engine::platform::steps::with_state(
        conn,
        engine::platform::storage::tables::JobState::Running,
    )?
    .into_iter()
    .find(|r| r.method == method)
    .map(|r| r.id))
}

/// A year of a template with the months it seeds (`demo.template.list` → `periods`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "BaseTemplatePeriod")]
pub struct TemplatePeriod {
    pub year: i32,
    /// First and last seeded month (`YYYY-MM`).
    pub from: String,
    pub to: String,
    /// `true` for the current year seeded up to the last finished month.
    #[serde(default)]
    pub partial: bool,
    /// The working period the client opens after creation (`YYYY-MM`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_period_hint: Option<String>,
    /// What the database will contain, for the creation dialog.
    #[serde(default)]
    pub label: String,
}

/// The years a demo can be seeded for, as of `today_year`.
pub fn demo_years(today_year: i32) -> Vec<i32> {
    let last = (today_year - 1).max(FIRST_DEMO_YEAR);
    (FIRST_DEMO_YEAR..=last).collect()
}

/// The server's own description of the demo templates (used when the demo module has no
/// `demo.template.list`).
pub fn builtin(app: &App) -> Vec<Template> {
    let years = demo_years(app.today().year());
    let default_year = years.last().copied();
    let trade_available = seeder(app).is_some();
    let planned = |code: &str, label: &str, description: &str| Template {
        code: code.into(),
        label: label.into(),
        description: description.into(),
        card: None,
        available: false,
        reason: Some("Буде в наступній версії".into()),
        years: years.clone(),
        working_period_hint: None,
        default_year,
        periods: Vec::new(),
        volume: None,
    };
    vec![
        Template {
            code: DEMO_TRADE.into(),
            label: "ТОВ «Приклад Трейд» (торгівля)".into(),
            description: "Оптова торгівля, платник ПДВ, ФІФО, загальна система оподаткування, податок на прибуток щокварталу; документи за рік, 12 закритих місяців і закриття року".into(),
            card: None,
            available: trade_available,
            reason: (!trade_available).then(|| "Модуль демо-даних не підключено".into()),
            years: years.clone(),
            working_period_hint: default_year.map(|y| format!("{y}-12")),
            default_year,
            periods: Vec::new(),
            volume: None,
        },
        planned(
            "demo_production",
            "ТОВ «Приклад Виробництво» (виробництво)",
            "Виробництво хлібобулочних виробів, платник ПДВ, середньозважена собівартість, рахунки 20/23/26/91",
        ),
        planned(
            "demo_fop3",
            "ФОП Тестова О. І. (група 3)",
            "ФОП на єдиному податку групи 3 (5 %), неплатник ПДВ, послуги, один найманий працівник",
        ),
    ]
}

/// The templates: from `demo.template.list` when the demo module has it, else [`builtin`].
pub fn list(app: &App) -> Result<Vec<Template>, Error> {
    if let Some(method) = templates_method(app) {
        // Serves a build artifact (`engine::artifacts`), so no database is needed.
        let v = match app.serve_artifact(method, json!({})) {
            Some(served) => served?.into_value()?,
            None => return Err(Error::internal(format!("{method} — не артефакт збірки"))),
        };
        // `[…]` or `{"templates": […]}`
        let items = match v {
            Value::Array(_) => v,
            // saturate: an object without «templates» is an empty list of templates
            Value::Object(mut o) => o.remove("templates").unwrap_or(Value::Array(Vec::new())),
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
                Value::Array(Vec::new())
            }
        };
        let mut templates: Vec<Template> = serde_json::from_value(items)
            .map_err(|e| Error::internal(format!("{method} повернув неочікувані дані: {e}")))?;
        // Marks whether this build ships a prebuilt image for the full database.
        for t in &mut templates {
            if let Some(v) = &mut t.volume {
                v.image = Cutoff::parse(&v.through).is_some_and(|target| {
                    crate::demo_image::find(&t.code, Volume::Full, target).is_some()
                });
            }
        }
        refuse_without_reference_data(app, &mut templates);
        return Ok(templates);
    }
    Ok(builtin(app))
}

/// Without the reference data packs no template is seeded, and the templates say so with the
/// reason. The exception is one whose full database ships as an image: its data are in the image,
/// and its short example is rejected by [`check_reference_data`]. This is not part of the demo
/// module's artifact, because the packs change while the server runs («Завантажити пакет з файлу»).
fn refuse_without_reference_data(app: &App, templates: &mut [Template]) {
    let Some(why) = app.demo_data_refusal() else {
        return;
    };
    for t in templates {
        if t.available && t.volume.as_ref().is_none_or(|v| !v.image) {
            t.available = false;
            t.reason = Some(why.clone());
        }
    }
}

/// Rejects a database of template `code`, before its file is created, if the reference data packs
/// it is seeded from are missing. The empty database needs none, and neither does a database copied
/// from an image.
pub fn check_reference_data(app: &App, code: &str, from_image: bool) -> Result<(), Error> {
    if code == EMPTY || from_image {
        return Ok(());
    }
    match app.demo_data_refusal() {
        Some(why) => Err(Error::field("template", why)),
        None => Ok(()),
    }
}

/// Checks that `code` can be used for a new database or a reset, and resolves the year (the
/// template's `defaultYear`, else the last allowed one). `empty` takes no year.
pub fn resolve(
    templates: &[Template],
    code: &str,
    year: Option<i64>,
) -> Result<Option<i32>, Error> {
    if code == EMPTY {
        return Ok(None);
    }
    let Some(t) = templates.iter().find(|t| t.code == code) else {
        return Err(Error::field(
            "template",
            format!("Невідомий шаблон «{code}»"),
        ));
    };
    if !t.available {
        return Err(Error::field(
            "template",
            format!(
                "Шаблон «{}» недоступний: {}",
                t.label,
                // saturate: a template without a reason of being unavailable is shown as not yet implemented
                t.reason.as_deref().unwrap_or("ще не реалізовано")
            ),
        ));
    }
    let Some(&last_year) = t.years.last() else {
        return Err(Error::field("year", "Для шаблону не задано жодного року"));
    };
    let default_year = t
        .default_year
        .filter(|y| t.years.contains(y))
        // saturate: a template without a default year (or whose default is not among its years) takes its last year
        .unwrap_or(last_year);
    let year = match year {
        None => default_year,
        // saturate: a year that does not fit i32 is not one of the template's years, and the
        // rejection below names the allowed years
        Some(y) => match i32::try_from(y).ok().filter(|y| t.years.contains(y)) {
            Some(y) => y,
            None => {
                let years: Vec<String> = t.years.iter().map(i32::to_string).collect();
                return Err(Error::field(
                    "year",
                    format!("Рік демо-даних має бути одним із: {}", years.join(", ")),
                ));
            }
        },
    };
    Ok(Some(year))
}

/// Seeds a freshly initialized (or reset) database with template `code` for `year`, up to the month
/// `through` (`YYYY-MM`) if given. `demo_trade` is the existing `demo.seed {year}`; other templates
/// of the demo module get `demo.seed {template, year}`. Then calls [`apply_working_period`].
pub fn seed(
    app: &App,
    conn: &mut Connection,
    templates: &[Template],
    code: &str,
    year: i32,
    through: Option<&str>,
) -> Result<(), Error> {
    let mut params = if code == DEMO_TRADE {
        json!({"year": year})
    } else {
        json!({"template": code, "year": year})
    };
    if let Some(t) = through {
        params["through"] = json!(t);
    }
    app.call(conn, seed_method(app)?, params)?;
    app.forget_base_artifacts(conn);
    apply_working_period(app, conn, templates.iter().find(|t| t.code == code), year)
}

/// The demo's working period for `year`: the hint for that year in `periods` (the last seeded month
/// of a partial current year), else the month of the template's hint (`YYYY-MM`, December by
/// default) in the chosen year.
pub fn working_period(template: Option<&Template>, year: i32) -> String {
    if let Some(hint) = template
        .and_then(|t| t.periods.iter().find(|p| p.year == year))
        .and_then(|p| p.working_period_hint.as_deref())
        .filter(|h| h.starts_with(&format!("{year:04}-")))
    {
        return hint.to_string();
    }
    let month = template
        .and_then(|t| t.working_period_hint.as_deref())
        .and_then(|h| h.split_once('-'))
        // saturate: a hint with a non-numeric month gives no month, and the filter below drops it
        .and_then(|(_, m)| m.parse::<u32>().ok())
        .filter(|m| (1..=12).contains(m))
        // saturate: a template without a valid month in its working-period hint puts the working period at December
        .unwrap_or(12);
    format!("{year:04}-{month:02}")
}

/// Makes the client open on the demo: unless the demo module set them itself, the database's user
/// preferences (`ui.prefs`) get the demo's working period and its only organization. Without
/// `ui.prefs` (an older engine) nothing is done.
pub fn apply_working_period(
    app: &App,
    conn: &mut Connection,
    template: Option<&Template>,
    year: i32,
) -> Result<(), Error> {
    if app.rpc_method("ui.prefs.set").is_none() || app.rpc_method("ui.prefs.get").is_none() {
        return Ok(());
    }
    let (prefs, _) = app.call(conn, "ui.prefs.get", json!({}))?;
    // saturate: preferences without a «values» key are the object itself
    let prefs = prefs.get("values").cloned().unwrap_or(prefs);
    let mut values = serde_json::Map::new();
    if prefs.get("workingPeriod").is_none_or(Value::is_null) {
        values.insert(
            "workingPeriod".into(),
            json!(working_period(template, year)),
        );
    }
    if prefs.get("selectedOrg").is_none_or(Value::is_null) {
        let (orgs, _) = app.call(conn, "catalog.list", json!({"type": "organization"}))?;
        if let Some([org]) = orgs["items"].as_array().map(Vec::as_slice) {
            values.insert("selectedOrg".into(), org["id"].clone());
        }
    }
    if !values.is_empty() {
        app.call(conn, "ui.prefs.set", json!({"values": values}))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The progress of a seeding stopped inside a month: on a day, before the closing.
    #[test]
    fn seeding_counts_a_month_whose_closing_is_next_as_not_done() {
        let p = |y, m| Period::new(y, m).unwrap();
        let state = |cursor: engine::demo::Cursor| engine::demo::DemoState {
            gen_version: engine::demo::GEN_VERSION,
            plan: engine::demo::SeedPlan {
                start: p(2025, 1),
                through: Cutoff::Month(p(2025, 3)),
                volume: Volume::Full,
                labels: true,
            },
            cursor,
            story: engine::demo::StoryMonths {
                year: 2025,
                first: 1,
                through: 12,
            },
            refs: Default::default(),
            values: Default::default(),
            dues: Vec::new(),
            kept_open: Default::default(),
        };
        let target = Cutoff::Month(p(2025, 3));
        let of = |c| Seeding::of(&state(c), target, None, false);
        use engine::demo::Cursor;
        let day = of(Cursor::on(p(2025, 2), 14));
        assert_eq!((day.cursor.as_str(), day.months_done), ("2025-02-14", 1));
        assert!(!day.month_end && !day.complete);
        let closing = of(Cursor::on(p(2025, 3), 31));
        assert_eq!((closing.months_done, closing.months), (2, 3));
        assert!(closing.month_end && !closing.complete);
        let parts = of(Cursor {
            end: 2,
            ..Cursor::on(p(2025, 3), 31)
        });
        assert!(parts.month_end && !parts.complete);
        let done = of(Cursor::at(p(2025, 4)));
        assert_eq!((done.cursor.as_str(), done.months_done), ("2025-03-31", 3));
        assert!(!done.month_end && done.complete);
    }

    #[test]
    fn current_year_is_never_offered() {
        assert_eq!(demo_years(2026), vec![2025]);
        assert_eq!(demo_years(2028), vec![2025, 2026, 2027]);
        assert_eq!(demo_years(2025), vec![2025]);
    }

    fn trade(years: Vec<i32>) -> Vec<Template> {
        vec![Template {
            code: DEMO_TRADE.into(),
            label: "Трейд".into(),
            description: String::new(),
            card: None,
            available: true,
            reason: None,
            years,
            working_period_hint: None,
            default_year: None,
            periods: Vec::new(),
            volume: None,
        }]
    }

    #[test]
    fn working_period_is_the_hinted_month_of_the_chosen_year() {
        let mut ts = trade(vec![2025, 2026]);
        assert_eq!(working_period(ts.first(), 2025), "2025-12");
        ts[0].working_period_hint = Some("2026-06".into());
        assert_eq!(working_period(ts.first(), 2025), "2025-06");
        assert_eq!(working_period(None, 2027), "2027-12");
        // The current year seeded up to September opens on September.
        ts[0].periods = vec![TemplatePeriod {
            year: 2026,
            from: "2026-01".into(),
            to: "2026-09".into(),
            partial: true,
            working_period_hint: Some("2026-09".into()),
            label: String::new(),
        }];
        assert_eq!(working_period(ts.first(), 2026), "2026-09");
        assert_eq!(working_period(ts.first(), 2025), "2025-06");
    }

    #[test]
    fn the_default_year_of_the_template_wins_over_the_last_one() {
        let mut ts = trade(vec![2025, 2026]);
        ts[0].default_year = Some(2025);
        assert_eq!(resolve(&ts, DEMO_TRADE, None).unwrap(), Some(2025));
        assert_eq!(resolve(&ts, DEMO_TRADE, Some(2026)).unwrap(), Some(2026));
        // The demo module's answer is read with its periods.
        let v = json!([{"code": "demo_trade", "label": "Т", "description": "", "available": true,
            "years": [2025, 2026], "defaultYear": 2025, "orgName": "ТОВ",
            "card": {"business": "Торгівля", "taxation": "Загальна", "suits": "Для ТОВ"},
            "periods": [{"year": 2026, "from": "2026-01", "to": "2026-09", "partial": true,
                         "workingPeriodHint": "2026-09", "label": "2026 рік: січень–вересень"}]}]);
        let parsed: Vec<Template> = serde_json::from_value(v).unwrap();
        assert_eq!(parsed[0].default_year, Some(2025));
        assert_eq!(parsed[0].card.as_ref().unwrap().business, "Торгівля");
        assert!(parsed[0].periods[0].partial);
        assert_eq!(working_period(parsed.first(), 2026), "2026-09");
    }

    #[test]
    fn template_and_year_are_checked() {
        let ts = trade(vec![2025, 2026]);
        assert_eq!(resolve(&ts, EMPTY, Some(1999)).unwrap(), None);
        assert_eq!(resolve(&ts, DEMO_TRADE, None).unwrap(), Some(2026));
        assert_eq!(resolve(&ts, DEMO_TRADE, Some(2025)).unwrap(), Some(2025));
        let err = resolve(&ts, DEMO_TRADE, Some(2027)).unwrap_err();
        assert_eq!(err.code(), 1001);
        assert!(err.to_string().contains("одним із: 2025, 2026"), "{err}");
        assert_eq!(resolve(&ts, "demo_x", None).unwrap_err().code(), 1001);
        let mut off = trade(vec![2025]);
        off[0].available = false;
        off[0].reason = Some("Буде в наступній версії".into());
        let err = resolve(&off, DEMO_TRADE, None).unwrap_err();
        assert!(err.to_string().contains("Буде в наступній версії"), "{err}");
    }
}
