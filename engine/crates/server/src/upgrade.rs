//! Upgrades the databases of a data directory after a program upgrade, so that the user does not
//! notice it.
//!
//! Upgrading a database only when somebody opens it would make the login screen of a full demo
//! database wait 10–53 s for the migrations and seeders (longer on a Raspberry Pi), close to the
//! minute the client waits, and would leave the closed months that a release made «потребує
//! перезакриття» to the accountant. So the server does both itself, in the background, right after
//! it starts ([`start`]: `ledgerd serve --data-dir`, `ledgerd app`), as jobs of the process queue
//! ([`crate::jobs`], priority `UserOperation`):
//!
//! 1. **The migrations of every database** that is not current for this build, one database at a
//!    time, through the pool (opened as a request opens it: the `before-upgrade` copy, the
//!    migrations and seeders, the database identity). Which databases wait is known before the
//!    server answers its first request (a look at the migrations and seeders of each file,
//!    milliseconds per database). A call to a database that waits or is being upgraded does not
//!    open it on the call's thread: it immediately gets 1009 `UPGRADING` «База оновлюється після
//!    оновлення програми…» (`rpc`, [`Upgrades::refuses`]), the client repeats it and says why, and
//!    that database is upgraded next. The server journal records each upgraded database
//!    (`BASE_UPGRADED`).
//! 2. **Months closed again after the upgrade** (`reclose`: the flag `--reclose-after-update`,
//!    `OBLIK_RECLOSE_AFTER_UPDATE`; on in `ledgerd app`, off in `ledgerd serve` unless the stand
//!    turns it on). For every database of the catalog and every organization in it, the server runs
//!    the chain of `closing.afterUpdate.step` (`engine::closing::after_update`): the months are
//!    reopened from the last closed one back to the first whose built-in norm changed, then closed
//!    again one by one. Each step is a separate call on the database's write connection, so
//!    requests to the database wait for at most one closing, not for the whole chain. **Only when
//!    the norms changed**: a database keeps the key of the norms it was last re-closed for
//!    (`sys_core_base_meta.reclosed_for`, [`reclose_key`]: the revision of the built-in norm
//!    versions and the versions of the closing steps), so a server restart, or an upgrade that
//!    changed neither, closes nothing again. A few databases are processed in parallel, each
//!    holding a permit for heavy work (`crate::jobs::HeavyPermits`: every core but one, as far as
//!    memory allows). A month the accountant changed after the closing, or whose changed norm has
//!    the accountant's own version, is left to the accountant with the reason, together with the
//!    later months; the months before it are closed again. The journal records this as done with
//!    the month, the reason and `did` (`LEFT`, `STOPPED`; only `FAILED`, a month that did not
//!    close, is `REFUSED`), and the database state shows it in the database list of the login
//!    screen. The database stays usable meanwhile. A demo database with volume whose months are
//!    closed again is «дозаповнено» again in that list.
//!
//! **A database of another build** (the program build is part of a database's revision,
//! `engine::App::revision`) waits too, even with no new migration or seeder: opening it rebuilds
//! every derived declaration (the totals, the projections, the marks), and the verdicts of the old
//! code are gone. After every program update the derived data are rebuilt, and a read that needs
//! them waits, showing the rebuild progress; there is no second way of reading. The progress is the
//! message of the database state ([`rebuilding_text`]: «Перебудова підсумків бази: 3 з 14 — «Сальдо
//! рахунків»»), which the database list shows while calls to the database are rejected with 1009
//! and repeated by the client.
//!
//! The state of each database ([`BaseUpgrade`]) is in `infobase.list` (`bases[].upgrade`) and
//! `GET /health` (`upgrade`), so a stand or a test can wait for `upgrade.running: false` without
//! making client calls. `ledgerd bases reclose-after-update` runs step 2 from the console
//! ([`reclose_directory`]).

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use engine::closing::usecases::{AfterUpdateDid, AfterUpdateStep};
use engine::error::BusyKind;
use engine::kernel::{Id, Period};
use engine::{App, Error};
use rusqlite::Connection;
use serde::Serialize;
use serde_json::{Value, json};

use crate::AppState;
use crate::catalog::journal::{Action, Event, Via};
use crate::directory::{CatalogDirectory, OpenPolicy};
use crate::jobs::Live;

/// What happens to a database after the server starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum UpgradeState {
    /// Waits for its turn.
    Waiting,
    /// Its migrations and seeders run.
    Upgrading,
    /// Its stale months are closed again.
    Reclosing,
    /// Done (`reclosed`, `left`).
    Done,
    /// The database could not be upgraded (`message`).
    Failed,
}

/// The state of a database after server start (`infobase.list` → `bases[].upgrade`).
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "BaseUpgrade")]
pub struct BaseUpgrade {
    pub state: UpgradeState,
    /// For the user: what is being done now, or why it failed.
    pub message: String,
    /// How many months the chain being closed again has (`RECLOSING`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub months: Option<usize>,
    /// Of them closed again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub done: Option<usize>,
    /// The months closed again after the upgrade (`YYYY-MM`, for all organizations).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reclosed: Vec<String>,
    /// Why stale months were left: the accountant closes them again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left: Vec<String>,
}

impl BaseUpgrade {
    fn new(state: UpgradeState, message: impl Into<String>) -> BaseUpgrade {
        BaseUpgrade {
            state,
            message: message.into(),
            months: None,
            done: None,
            reclosed: Vec::new(),
            left: Vec::new(),
        }
    }
}

/// The message for a database that waits or is being upgraded (the 1009 rejection of its calls).
pub const UPGRADING_TEXT: &str = "База оновлюється після оновлення програми. Зачекайте кілька хвилин: програма відкриє її сама, щойно оновлення закінчиться";

/// The states of this process's databases ([`start`]).
#[derive(Default)]
pub struct Upgrades {
    inner: Mutex<Inner>,
    /// Set while some database waits or is being upgraded; only then does [`Upgrades::refuses`]
    /// look into the map.
    pending: AtomicBool,
}

#[derive(Default)]
struct Inner {
    bases: BTreeMap<String, BaseUpgrade>,
    /// Databases that a call asked for while they waited; they are upgraded first.
    wanted: Vec<String>,
    /// The background work runs.
    running: bool,
    /// The migrations of every waiting database are done (the [`Upgrading`] job has ended).
    upgraded: bool,
    /// The re-closings queued and not ended yet.
    reclosing: usize,
}

impl Upgrades {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The state of database `id`; `None` if nothing happened to it after the start.
    pub fn of(&self, id: &str) -> Option<BaseUpgrade> {
        self.lock().bases.get(id).cloned()
    }

    /// Whether a call to database `id` is rejected now (1009 `UPGRADING`) because the database is
    /// waiting for its migrations or running them. A waiting database that is asked for is upgraded
    /// next.
    pub fn refuses(&self, id: &str) -> bool {
        if !self.pending.load(Ordering::Relaxed) {
            return false;
        }
        let mut inner = self.lock();
        match inner.bases.get(id).map(|b| b.state) {
            Some(UpgradeState::Waiting) => {
                if !inner.wanted.iter().any(|w| w == id) {
                    inner.wanted.push(id.to_string());
                }
                true
            }
            Some(UpgradeState::Upgrading) => true,
            Some(UpgradeState::Reclosing | UpgradeState::Done | UpgradeState::Failed) | None => {
                false
            }
        }
    }

    /// The rejection of a call to a database that is being upgraded.
    pub fn refusal() -> Error {
        Error::Busy {
            kind: BusyKind::Upgrading,
            retry_after_ms: BusyKind::Upgrading.retry_after_ms(),
        }
    }

    fn set(&self, id: &str, b: BaseUpgrade) {
        let mut inner = self.lock();
        inner.bases.insert(id.to_string(), b);
        self.update_pending(&inner);
    }

    fn change(&self, id: &str, f: impl FnOnce(&mut BaseUpgrade)) {
        let mut inner = self.lock();
        if let Some(b) = inner.bases.get_mut(id) {
            f(b);
        }
        self.update_pending(&inner);
    }

    fn update_pending(&self, inner: &Inner) {
        let pending = inner
            .bases
            .values()
            .any(|b| matches!(b.state, UpgradeState::Waiting | UpgradeState::Upgrading));
        self.pending.store(pending, Ordering::Relaxed);
    }

    /// The next database to upgrade: one a call asked for, otherwise the first one waiting.
    fn next_waiting(&self) -> Option<String> {
        let mut inner = self.lock();
        let waiting = |inner: &Inner, id: &str| {
            inner
                .bases
                .get(id)
                .is_some_and(|b| b.state == UpgradeState::Waiting)
        };
        while let Some(id) = inner.wanted.first().cloned() {
            inner.wanted.remove(0);
            if waiting(&inner, &id) {
                return Some(id);
            }
        }
        inner
            .bases
            .iter()
            .find(|(_, b)| b.state == UpgradeState::Waiting)
            .map(|(id, _)| id.clone())
    }

    fn set_running(&self, running: bool) {
        self.lock().running = running;
    }

    /// The work after the start is under way (`/health` → `upgrade.running`).
    pub fn running(&self) -> bool {
        self.lock().running
    }

    /// Waits until the post-start work ends; returns `false` if it takes longer than `timeout` (for
    /// a stand and tests).
    pub fn wait_done(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while self.running() {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        true
    }

    /// One job of the work after the start ended: the migrations (`upgraded`) or a re-closing.
    fn ended(&self, upgraded: bool) {
        let mut inner = self.lock();
        if upgraded {
            inner.upgraded = true;
        } else {
            inner.reclosing = inner.reclosing.saturating_sub(1);
        }
        if inner.upgraded && inner.reclosing == 0 {
            inner.running = false;
        }
    }

    /// The `upgrade` field of `GET /health`:
    /// `{running, waiting, upgrading, reclosing, done, failed, bases: [{id, state}]}`. A stand (or
    /// a test) waits for `running: false`.
    pub fn health(&self) -> Value {
        let inner = self.lock();
        let count = |s: UpgradeState| inner.bases.values().filter(|b| b.state == s).count();
        let bases: Vec<Value> = inner
            .bases
            .iter()
            .map(|(id, b)| json!({"id": id, "state": b.state}))
            .collect();
        json!({
            "running": inner.running,
            "waiting": count(UpgradeState::Waiting),
            "upgrading": count(UpgradeState::Upgrading),
            "reclosing": count(UpgradeState::Reclosing),
            "done": count(UpgradeState::Done),
            "failed": count(UpgradeState::Failed),
            "bases": bases,
        })
    }
}

/// The default of `--reclose-after-update` / `OBLIK_RECLOSE_AFTER_UPDATE`: on for the desktop (the
/// accountant's own computer, so the upgrade goes unnoticed), off for `ledgerd serve` (the server
/// administrator decides; the testers' stand turns it on).
pub fn reclose_by_default(profile: crate::profile::ServerProfile) -> bool {
    match profile {
        crate::profile::ServerProfile::Desktop => true,
        crate::profile::ServerProfile::Server | crate::profile::ServerProfile::Single => false,
    }
}

/// Starts the post-upgrade work (see the module doc). Which databases wait is decided here, before
/// the server answers; the migrations and re-closings run as jobs of the process queue. Returns
/// `false` if there is nothing to do (no catalog, as with `serve --db`, or no database waits and no
/// re-closing is requested).
pub fn start(state: &AppState, reclose: bool) -> bool {
    start_on(state.services(), state.app(), state.job_server(), reclose)
}

/// [`start`] for the services of a running server. `server.referenceData.applyAll` applies a new
/// reference data pack to every database of the catalog this way: a database for which there is a
/// newer pack is not current (`App::is_current`), and the queue brings it up to date as after an
/// upgrade.
pub fn start_on(
    services: &crate::services::Services,
    app: &App,
    server: crate::jobs::Server,
    reclose: bool,
) -> bool {
    // `serve --db` has no catalog: nothing to upgrade in the background
    let Ok(dir) = services.bases() else {
        return false;
    };
    let registry = match dir.registry() {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!("перелік баз не прочитано: оновлення баз після запуску пропущено: {e}");
            return false;
        }
    };
    let migrate = matches!(dir.policy(), OpenPolicy::MigrateOnOpen { .. });
    let mut waiting = 0_usize;
    for e in &registry.bases {
        if migrate && dir.needs_upgrade(app, &e.id) {
            services.upgrades.set(
                &e.id,
                BaseUpgrade::new(UpgradeState::Waiting, UPGRADING_TEXT),
            );
            waiting += 1;
        }
    }
    if waiting == 0 && !reclose {
        return false;
    }
    {
        let mut inner = services.upgrades.lock();
        inner.running = true;
        inner.upgraded = false;
        inner.reclosing = 0;
    }
    tracing::info!(
        bases = registry.bases.len(),
        waiting,
        reclose,
        "оновлення баз після запуску"
    );
    if !services.jobs.submit(Upgrading {
        server,
        reclose,
        busy: BTreeMap::new(),
    }) {
        services.upgrades.set_running(false);
        return false;
    }
    true
}

/// The key of this build's norms, for which a post-upgrade re-closing is done
/// (`sys_core_base_meta.reclosed_for`): the revision of the built-in norm versions (the seeder
/// `engine.norms_sync`) and the versions of the closing steps. The chain reopens months only for
/// changed norms (`engine::closing::after_update`), and a new version of a step closes a month
/// differently.
pub fn reclose_key(app: &App) -> String {
    use sha2::Digest;
    let mut h = sha2::Sha256::new();
    h.update(engine::platform::ledger::norm_data::revision(app.builtin_norm_versions()).as_bytes());
    h.update([0x1e]);
    for (code, version) in engine::closing::fingerprint::step_versions(app) {
        h.update(code.as_bytes());
        h.update([0x1f]);
        h.update(version.to_be_bytes());
        h.update([0x1e]);
    }
    hex::encode(&h.finalize()[..8])
}

/// The key stored in a database file ([`reclose_key`]), read without opening the database in the
/// pool (through a read-only connection to its file); `None` if there is none or the file cannot be
/// read.
fn stored_reclose_key(path: &std::path::Path) -> Option<String> {
    let conn = store::profile::open(
        path,
        store::profile::Profile::Inspect(Duration::from_secs(5)),
    )
    .ok()?;
    if !store::table_exists(&conn, engine::storage::tables::BASE_META).ok()? {
        return None;
    }
    match engine::platform::base_meta::reclosed_for(&conn) {
        Ok(key) => key,
        Err(e) => {
            // A database whose key cannot be read is closed again (the chain works out what to do).
            tracing::debug!("ключ перезакриття бази не прочитано: {e}");
            None
        }
    }
}

/// Runs the migrations of the waiting databases, one per slice (those a call asked for first), then
/// queues the re-closings (one job per database).
struct Upgrading {
    server: crate::jobs::Server,
    reclose: bool,
    /// How many times opening a database found it busy (another copy of the server is rebuilding
    /// it): the database waits and is tried again after a pause.
    busy: BTreeMap<String, u32>,
}

impl crate::jobs::ServiceJob for Upgrading {
    fn kind(&self) -> crate::jobs::JobKind {
        crate::jobs::JobKind::Upgrade
    }
    fn base(&self) -> Option<String> {
        None
    }
    fn needs(&self) -> crate::jobs::Needs {
        crate::jobs::Needs {
            heavy: true,
            disk: None,
        }
    }
    fn run(&mut self, env: &crate::jobs::JobEnv<'_>) -> crate::jobs::Progress {
        let Some(live) = self.server.live() else {
            return crate::jobs::Progress::Done;
        };
        let services = live.services();
        let Ok(dir) = services.bases() else {
            services.upgrades.ended(true);
            return crate::jobs::Progress::Done;
        };
        if !env.stopping()
            && let Some(id) = services.upgrades.next_waiting()
        {
            let tries = self.busy.entry(id.clone()).or_insert(0);
            let busy = upgrade_one(&live, dir, &id, *tries < BUSY_TRIES);
            if busy {
                *tries += 1;
                return crate::jobs::Progress::Again(BUSY_PAUSE);
            }
            return crate::jobs::Progress::Again(Duration::ZERO);
        }
        if self.reclose && !env.stopping() {
            queue_reclosings(&live, dir, &self.server);
        }
        services.upgrades.ended(true);
        crate::jobs::Progress::Done
    }
}

/// Queues a re-closing for every database of the catalog whose norms key differs from this build's
/// ([`reclose_key`]), newest databases first.
fn queue_reclosings(live: &Live, dir: &CatalogDirectory, server: &crate::jobs::Server) {
    let services = live.services();
    let registry = match dir.registry() {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!("перелік баз не прочитано: перезакриття після оновлення пропущено: {e}");
            return;
        }
    };
    let key = reclose_key(live.app());
    for e in registry.bases.iter().rev() {
        if services
            .upgrades
            .of(&e.id)
            .is_some_and(|b| b.state == UpgradeState::Failed)
        {
            continue;
        }
        let path = dir.layout().resolve(&e.file);
        if stored_reclose_key(&path).as_deref() == Some(key.as_str()) {
            continue;
        }
        services.upgrades.lock().reclosing += 1;
        let queued = services
            .jobs
            .submit(Reclosing::new(server.clone(), &e.id, &e.name, &key));
        if !queued {
            services.upgrades.ended(false);
        }
    }
}

/// Re-closes one database after an upgrade: one step of its chain per slice, each with a permit for
/// heavy work; a busy database is tried again after a pause.
struct Reclosing {
    server: crate::jobs::Server,
    id: String,
    name: String,
    key: String,
    run: RecloseRun,
    /// The database's state before its re-closing (taken in the first slice).
    before: Option<Option<BaseUpgrade>>,
    seen: bool,
    busy: u32,
}

impl Reclosing {
    fn new(server: crate::jobs::Server, id: &str, name: &str, key: &str) -> Reclosing {
        Reclosing {
            server,
            id: id.to_string(),
            name: name.to_string(),
            key: key.to_string(),
            run: RecloseRun::default(),
            before: None,
            seen: false,
            busy: 0,
        }
    }

    /// The end of the job with `result`: the state, the journal, the key of the norms.
    fn end(&mut self, live: &Live, result: Result<Vec<OrgReclose>, Error>) {
        let services = live.services();
        if let Ok(dir) = services.bases() {
            let before = self.before.take().flatten();
            if finish_reclose(live, dir, &self.id, &self.name, before, result) {
                let app = live.app();
                let kept = services.with_base_background(app, &self.id, |conn| {
                    engine::platform::base_meta::set_reclosed_for(conn, &self.key)?;
                    Ok(())
                });
                if let Err(e) = kept {
                    tracing::warn!(base = %self.id, "ключ перезакриття не записано: {e}");
                }
            }
        }
        services.upgrades.ended(false);
    }
}

impl crate::jobs::ServiceJob for Reclosing {
    fn kind(&self) -> crate::jobs::JobKind {
        crate::jobs::JobKind::Reclose
    }
    fn base(&self) -> Option<String> {
        Some(self.id.clone())
    }
    fn needs(&self) -> crate::jobs::Needs {
        crate::jobs::Needs {
            heavy: true,
            disk: None,
        }
    }
    fn run(&mut self, env: &crate::jobs::JobEnv<'_>) -> crate::jobs::Progress {
        let Some(live) = self.server.live() else {
            return crate::jobs::Progress::Done;
        };
        if env.stopping() {
            // The server is stopping: the chain continues at the next start (`reclosed_for` is not
            // written).
            live.services().upgrades.ended(false);
            return crate::jobs::Progress::Done;
        }
        let services = live.services();
        if self.before.is_none() {
            self.before = Some(services.upgrades.of(&self.id));
        }
        let app = live.app();
        let (id, upgrades, seen) = (&self.id, &services.upgrades, &mut self.seen);
        let stepped = self.run.step(
            app,
            &mut |f| services.with_base_background(app, id, |conn| f(conn)),
            &mut |p| note_reclose_step(upgrades, id, seen, p),
        );
        match stepped {
            Ok(Stepped::More) => {
                self.busy = 0;
                crate::jobs::Progress::Again(Duration::ZERO)
            }
            Ok(Stepped::Finished) => {
                let orgs = std::mem::take(&mut self.run).into_orgs();
                self.end(&live, Ok(orgs));
                crate::jobs::Progress::Done
            }
            Err(Error::Busy { .. }) if self.busy < BUSY_TRIES => {
                self.busy += 1;
                crate::jobs::Progress::Again(BUSY_PAUSE)
            }
            Err(e) => {
                self.end(&live, Err(e));
                crate::jobs::Progress::Done
            }
        }
    }
}

/// Upgrades database `id` through the pool (opening it as a request does) and records the result.
/// Returns `true` if the database was busy and waits again (with `wait_busy`): another copy of the
/// server holds it and is rebuilding it for the same build
/// (`a_second_process_does_not_open_a_base_while_another_rebuilds_it`), so the database is shown as
/// «оновлюється», not «Базу не оновлено», until that copy commits.
fn upgrade_one(state: &Live, dir: &CatalogDirectory, id: &str, wait_busy: bool) -> bool {
    let services = state.services();
    let upgrades = &services.upgrades;
    upgrades.change(id, |b| b.state = UpgradeState::Upgrading);
    let (before, name) = match dir.entry(id) {
        Ok(e) => (e.schema_version, e.name),
        // Deleted meanwhile: opening it below reports that.
        Err(_) => (None, String::new()),
    };
    let started = Instant::now();
    // Opening a database of another build rebuilds every derived declaration; the progress becomes
    // the database state, which the client shows while calls to the database wait (1009
    // `UPGRADING`).
    let progress = state.clone();
    let base = id.to_string();
    let opened = engine::storage::tiers::observe_rebuild(
        Box::new(move |step| {
            progress
                .services()
                .upgrades
                .change(&base, |b| b.message = rebuilding_text(step));
        }),
        || {
            services.with_base_background(state.app(), id, |conn| {
                Ok(CatalogDirectory::schema_version(conn))
            })
        },
    );
    let took = started.elapsed();
    match opened {
        Ok(after) => {
            tracing::info!(
                base = id,
                ms = millis(took),
                "базу оновлено до версії програми"
            );
            dir.record(
                &Event::new(Action::BaseUpgraded, Via::Start)
                    .base(id, &name)
                    .details(json!({
                        "version": env!("CARGO_PKG_VERSION"),
                        "schemaBefore": before,
                        "schemaAfter": after,
                        "ms": millis(took),
                    })),
            );
            upgrades.set(
                id,
                BaseUpgrade::new(UpgradeState::Done, "Базу оновлено до версії програми"),
            );
            false
        }
        Err(Error::Busy { .. }) if wait_busy => {
            tracing::info!(
                base = id,
                "база зайнята іншою копією програми: оновлення — пізніше"
            );
            upgrades.set(id, BaseUpgrade::new(UpgradeState::Waiting, UPGRADING_TEXT));
            true
        }
        Err(e) => {
            tracing::warn!(base = id, "базу не оновлено: {e}");
            dir.record(
                &Event::new(Action::BaseUpgraded, Via::Start)
                    .base(id, &name)
                    .details(json!({"reason": e.to_string()}))
                    .refused(),
            );
            upgrades.set(
                id,
                BaseUpgrade::new(UpgradeState::Failed, format!("Базу не оновлено: {e}")),
            );
            false
        }
    }
}

/// The state message of a database whose opening rebuilds the totals and other data derived from
/// its documents and books (`engine::storage::tiers::RebuildStep`): what is being rebuilt now, and
/// out of how many.
pub fn rebuilding_text(step: engine::storage::tiers::RebuildStep) -> String {
    format!(
        "{UPGRADING_TEXT}. Перебудова підсумків бази: {} з {} — «{}»",
        step.done + 1,
        step.total,
        step.title
    )
}

/// Milliseconds of `d`, for the journal (saturating).
fn millis(d: Duration) -> u64 {
    d.as_secs()
        .saturating_mul(1000)
        .saturating_add(u64::from(d.subsec_millis()))
}

/// What the post-upgrade re-closing did with one organization of a database.
#[derive(Debug, Clone, Default)]
pub struct OrgReclose {
    pub org: Option<Id>,
    pub org_name: String,
    /// The months closed again, in order.
    pub months: Vec<Period>,
    /// The stale months were left, or the chain ended early: the month and why.
    pub left: Option<(Period, String)>,
    /// How the chain ended if [`OrgReclose::left`] is set: `LEFT` (months left to the accountant)
    /// and `STOPPED` (the accountant reopened a month) are normal, while `FAILED` (a month did not
    /// close) is a rejection in the journal.
    pub ended: Option<AfterUpdateDid>,
    pub took: Duration,
}

/// An organization whose months [`reclose_base`] closes again, and its name.
#[derive(serde::Deserialize)]
struct OrgRow {
    org: Id,
    name: String,
}

/// One progress step of [`reclose_base`].
pub struct Progress<'a> {
    pub org_name: &'a str,
    pub step: &'a AfterUpdateStep,
}

/// One call on a database connection.
pub type BaseCall<'a> = dyn FnMut(&mut Connection) -> Result<Value, Error> + 'a;
/// Runs one call on a database connection: the pool's write connection (the server) or the
/// console's.
pub type WithBase<'a> = dyn FnMut(&mut BaseCall<'_>) -> Result<Value, Error> + 'a;

/// What [`reclose_directory`] did with one database.
pub struct BaseReclose {
    pub id: String,
    pub name: String,
    /// The organizations, or why the database could not be opened.
    pub result: Result<Vec<OrgReclose>, Error>,
}

/// How many times a step that found the database busy (1009) is retried, with a pause between
/// tries.
const BUSY_TRIES: u32 = 60;
/// The pause before retrying a step that found the database busy.
const BUSY_PAUSE: Duration = Duration::from_secs(2);

/// Runs the chains of all organizations of a database ([`engine::closing::after_update`]) step by
/// step. Each [`RecloseRun::step`] is one call: first it reads the organizations, then each call
/// runs one step of the current organization's chain (`closing.afterUpdate.step` as «Система») on a
/// connection that `with` provides for that call. The queue job ([`Reclosing`]) runs one step per
/// slice, with a heavy-work permit for that step only (a re-closing never holds a permit for a
/// whole database); the console runs the steps back to back ([`reclose_base`]).
#[derive(Default)]
pub struct RecloseRun {
    /// The organizations left to process (`None` if not read yet).
    orgs: Option<std::collections::VecDeque<OrgRow>>,
    /// The organization under way, its chain so far and when it began.
    current: Option<(Id, OrgReclose, Instant)>,
    done: Vec<OrgReclose>,
}

/// What a step of a [`RecloseRun`] came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stepped {
    /// More steps to go.
    More,
    /// Every organization is done.
    Finished,
}

impl RecloseRun {
    /// Makes one call on the database. An error (including 1009 `BUSY`) leaves the run unchanged,
    /// so the same step is tried again.
    pub fn step(
        &mut self,
        app: &App,
        with: &mut WithBase<'_>,
        progress: &mut dyn FnMut(Progress<'_>),
    ) -> Result<Stepped, Error> {
        let Some(orgs) = self.orgs.as_mut() else {
            let read = with(&mut |conn| {
                let ctx = engine::ReadCtx::new(app, conn);
                let mut out = Vec::new();
                for org in engine::closing::after_update::organizations(&ctx)? {
                    let name = match ctx.catalog_item_opt(&org)? {
                        Some(i) => i.name,
                        // A chain of an organization that was deleted afterwards (its rows stay) is
                        // named by its id.
                        None => org.to_string(),
                    };
                    out.push(json!({"org": org, "name": name}));
                }
                Ok(Value::Array(out))
            })?;
            let orgs: Vec<OrgRow> = serde_json::from_value(read)?;
            self.orgs = Some(orgs.into());
            return Ok(Stepped::More);
        };
        if self.current.is_none() {
            let Some(OrgRow { org, name }) = orgs.pop_front() else {
                return Ok(Stepped::Finished);
            };
            let started = OrgReclose {
                org: Some(org),
                org_name: name,
                ..OrgReclose::default()
            };
            self.current = Some((org, started, Instant::now()));
        }
        let Some((org, done, started)) = self.current.as_mut() else {
            return Ok(Stepped::More);
        };
        let org = *org;
        let v = with(&mut |conn| {
            Ok(app
                .call_as(
                    conn,
                    engine::Actor::system(),
                    "closing.afterUpdate.step",
                    json!({"org": org}),
                )?
                .0)
        })?;
        let step: AfterUpdateStep = serde_json::from_value(v)?;
        progress(Progress {
            org_name: &done.org_name,
            step: &step,
        });
        match (step.did, step.period, step.reason.clone()) {
            (AfterUpdateDid::Closed, Some(p), _) => done.months.push(p),
            (
                AfterUpdateDid::Left | AfterUpdateDid::Failed | AfterUpdateDid::Stopped,
                Some(p),
                reason,
            ) => {
                done.left = Some((
                    p,
                    reason.unwrap_or_else(|| "причину не названо".to_string()),
                ));
                done.ended = Some(step.did);
            }
            _ => {}
        }
        if !step.more {
            done.took = started.elapsed();
            if let Some((_, finished, _)) = self.current.take() {
                self.done.push(finished);
            }
        }
        Ok(Stepped::More)
    }

    /// The outcome for each organization.
    pub fn into_orgs(self) -> Vec<OrgReclose> {
        self.done
    }
}

/// Runs a [`RecloseRun`] to the end, on a connection that `with` provides for each call (used by
/// the console: `ledgerd bases reclose-after-update`). A step that found the database busy is
/// retried after a pause.
pub fn reclose_base(
    app: &App,
    with: &mut WithBase<'_>,
    progress: &mut dyn FnMut(Progress<'_>),
) -> Result<Vec<OrgReclose>, Error> {
    let mut run = RecloseRun::default();
    let mut tries = 0;
    loop {
        match run.step(app, with, progress) {
            Ok(Stepped::Finished) => return Ok(run.into_orgs()),
            Ok(Stepped::More) => tries = 0,
            Err(Error::Busy { .. }) if tries < BUSY_TRIES => {
                tries += 1;
                std::thread::sleep(BUSY_PAUSE);
            }
            Err(e) => return Err(e),
        }
    }
}

/// The message to the user about an unfinished chain: «ТОВ «Альфа»: березень 2025 — …».
fn left_text(o: &OrgReclose) -> Option<String> {
    o.left.as_ref().map(|(p, reason)| {
        if o.org_name.is_empty() {
            format!("{}: {reason}", p.label_ua())
        } else {
            format!("{}, {}: {reason}", o.org_name, p.label_ua())
        }
    })
}

/// Records the re-closing of database `id` in the server journal, one row per organization whose
/// months were closed again or left to the accountant (`DONE`, with the left month and the reason
/// in the details) or whose chain ended at a month that did not close (`REFUSED`).
pub fn record_reclose(
    catalog: &crate::catalog::Catalog,
    via: Via,
    id: &str,
    name: &str,
    orgs: &[OrgReclose],
) {
    for o in orgs {
        if o.months.is_empty() && o.left.is_none() {
            continue;
        }
        let months: Vec<String> = o.months.iter().map(Period::to_string).collect();
        let mut details = json!({
            "org": o.org,
            "orgName": o.org_name,
            "months": months,
            "ms": millis(o.took),
        });
        let mut event = Event::new(Action::BaseReclosed, via).base(id, name);
        if let Some((p, reason)) = &o.left {
            details["period"] = json!(p.to_string());
            details["reason"] = json!(reason);
            if let Some(did) = o.ended {
                details["did"] = json!(did);
            }
            if o.ended == Some(AfterUpdateDid::Failed) {
                event = event.refused();
            }
        }
        catalog.record(&event.details(details));
    }
}

/// Updates the state of database `id` in the database list after a step of its re-closing. Only a
/// reopening or a closing counts as progress (a chain left to the accountant reports that at every
/// start without doing any work). `seen` is set once a step of work has been reported.
fn note_reclose_step(upgrades: &Upgrades, id: &str, seen: &mut bool, p: Progress<'_>) {
    let s = p.step;
    if !matches!(s.did, AfterUpdateDid::Reopened | AfterUpdateDid::Closed) {
        return;
    }
    if !*seen && s.months > 0 {
        *seen = true;
        if upgrades.of(id).is_none() {
            upgrades.set(id, BaseUpgrade::new(UpgradeState::Reclosing, String::new()));
        }
    }
    if s.months == 0 {
        return;
    }
    let at = match s.period {
        Some(p) => p.label_ua(),
        None => String::new(),
    };
    let message = if s.did == AfterUpdateDid::Reopened {
        format!("Програма перезакриває місяці після оновлення: відкрито {at}")
    } else {
        format!(
            "Програма перезакриває місяці після оновлення: закрито {at} ({} з {})",
            s.done, s.months
        )
    };
    upgrades.change(id, |b| {
        b.state = UpgradeState::Reclosing;
        b.message = message;
        b.months = Some(s.months);
        b.done = Some(s.done);
        if s.did == AfterUpdateDid::Closed
            && let Some(p) = s.period
        {
            b.reclosed.push(p.to_string());
        }
    });
}

/// Records the outcome of re-closing database `id` after the upgrade (`before` is its earlier
/// state): the journal, the state in the database list, the seeding of a demo database. Returns
/// `true` if the chain of every organization ended (closed again or left to the accountant), so the
/// database is done for this norms key.
fn finish_reclose(
    state: &Live,
    dir: &CatalogDirectory,
    id: &str,
    name: &str,
    before: Option<BaseUpgrade>,
    result: Result<Vec<OrgReclose>, Error>,
) -> bool {
    let upgrades = &state.services().upgrades;
    match result {
        Ok(orgs) => {
            record_reclose(dir.catalog(), Via::Start, id, name, &orgs);
            let reclosed: usize = orgs.iter().map(|o| o.months.len()).sum();
            let left: Vec<String> = orgs.iter().filter_map(left_text).collect();
            if reclosed > 0 {
                tracing::info!(
                    base = id,
                    months = reclosed,
                    "місяці перезакрито після оновлення"
                );
            }
            // Also when no month was closed again: the trial closings may have kept them all.
            refresh_seeding(state, dir, id);
            for l in &left {
                tracing::warn!(base = id, "перезакриття після оновлення лишено: {l}");
            }
            if reclosed == 0 && left.is_empty() {
                // Nothing to do: the migration state, if any, stays unchanged.
                return true;
            }
            let message = match (reclosed, left.is_empty()) {
                (0, _) => {
                    "Програма лишила місяці бухгалтерові: перезакрити їх автоматично не можна"
                        .to_string()
                }
                (n, true) => format!("Програма перезакрила місяці після оновлення: {n}"),
                (n, false) => format!(
                    "Програма перезакрила місяці після оновлення: {n}; решту лишила бухгалтерові"
                ),
            };
            let mut b = before.unwrap_or_else(|| BaseUpgrade::new(UpgradeState::Done, ""));
            b.state = UpgradeState::Done;
            b.message = message;
            b.months = None;
            b.done = None;
            b.reclosed = match upgrades.of(id) {
                Some(u) => u.reclosed,
                None => Vec::new(),
            };
            b.left = left;
            upgrades.set(id, b);
            true
        }
        Err(e) => {
            match before {
                // A database that the start did not upgrade and cannot open (another format epoch,
                // a missing file): opening it reports why.
                None => tracing::info!(base = id, "базу не відкрито для перезакриття: {e}"),
                Some(mut b) => {
                    tracing::warn!(base = id, "місяці не перезакрито після оновлення: {e}");
                    b.state = UpgradeState::Done;
                    b.message = format!("Місяці не перезакрито після оновлення: {e}");
                    upgrades.set(id, b);
                }
            }
            false
        }
    }
}

/// Restores the seeding state of a demo database with volume whose months were closed again
/// (`directory::mark_reclosing` marked it «не дозаповнено» while they needed a re-closing): its
/// session judges the seeding again, up to the same cutoff.
fn refresh_seeding(state: &Live, dir: &CatalogDirectory, id: &str) {
    let Ok(entry) = dir.entry(id) else {
        return;
    };
    let Some(stored) = entry.seeding.clone() else {
        return;
    };
    let Some(target) = engine::demo::Cutoff::parse(&stored.through) else {
        return;
    };
    let app = state.app();
    let seeding = state.services().with_base_background(app, id, |conn| {
        // Months a partial chain left open or stale are not seeded yet: «Дозаповнити демо-дані»
        // closes them (`closing.afterUpdate.step {all: true}` continues the chain).
        let ctx = engine::ReadCtx::new(app, conn);
        let left = engine::closing::after_update::any_running(&ctx)?
            || engine::closing::any_month_changed_by_the_program(&ctx)?;
        Ok(crate::demo_image::session_state(app, conn).map(|s| {
            let mut seeding = crate::templates::Seeding::of(
                &s,
                target,
                stored.requested.as_deref(),
                stored.image,
            );
            seeding.complete &= !left;
            seeding
        }))
    });
    match seeding {
        Ok(Some(s)) if s.complete != stored.complete => {
            let r = dir.update(|r| {
                if let Some(e) = r.get_mut(id) {
                    e.seeding = Some(s);
                }
                Ok(())
            });
            if let Err(e) = r {
                tracing::warn!(base = id, "стан заповнення бази не записано в каталог: {e}");
            }
        }
        Ok(_) => {}
        Err(e) => tracing::warn!(base = id, "стан заповнення бази не прочитано: {e}"),
    }
}

/// `ledgerd bases reclose-after-update`: brings every database of the data directory (or just
/// `only`) up to this build ([`crate::directory::open_upgraded`], with the copy made first) and
/// closes its months again (step 2 of the module doc) on a separate connection; the server journal
/// records it (`CONSOLE`). `progress` is called for every step. It is safe while a server works on
/// the directory: each step takes the write lock of the database, and the server runs this same
/// chain.
pub fn reclose_directory(
    app: &App,
    layout: &crate::paths::Layout,
    only: Option<&str>,
    progress: &mut dyn FnMut(&str, Progress<'_>),
) -> Result<Vec<BaseReclose>, Error> {
    let catalog = crate::catalog::Catalog::open(layout)?;
    let registry = catalog.registry()?;
    if let Some(id) = only
        && registry.get(id).is_none()
    {
        return Err(Error::not_found(
            "infobase",
            id,
            format!("Базу «{id}» не знайдено в реєстрі баз (див. ledgerd bases list)"),
        ));
    }
    let mut out = Vec::new();
    for e in registry
        .bases
        .iter()
        .filter(|e| only.is_none_or(|id| id == e.id))
    {
        let path = layout.resolve(&e.file);
        let result = crate::directory::open_upgraded(app, &path, &e.name, Some((layout, &e.id)))
            .and_then(|(mut conn, _)| {
                let r = reclose_base(app, &mut |f| f(&mut conn), &mut |p| progress(&e.id, p));
                crate::pool::close(conn);
                r
            });
        if let Ok(orgs) = &result {
            record_reclose(&catalog, Via::Console, &e.id, &e.name, orgs);
        }
        out.push(BaseReclose {
            id: e.id.clone(),
            name: e.name.clone(),
            result,
        });
    }
    Ok(out)
}

/// The console text about the months left unclosed for one organization.
pub fn left_line(o: &OrgReclose) -> Option<String> {
    left_text(o)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::journal::Outcome;

    fn org(months: &[&str], left: Option<(&str, AfterUpdateDid)>) -> OrgReclose {
        OrgReclose {
            org: None,
            org_name: "ТОВ «Альфа»".into(),
            months: months.iter().map(|m| m.parse().expect("period")).collect(),
            left: left.map(|(p, _)| (p.parse().expect("period"), "причина".to_string())),
            ended: left.map(|(_, d)| d),
            took: Duration::ZERO,
        }
    }

    /// Months left to the accountant, either all of them or those after the earlier months were
    /// closed again, and a chain the accountant stopped are journaled as done, with the month, the
    /// reason and how the chain ended. Only a month that did not close is a rejection; otherwise
    /// the journal would show the usual course of things as a red «Відмовлено».
    #[test]
    fn months_left_to_the_accountant_are_not_a_refusal_in_the_journal() {
        let dir = tempfile::tempdir().expect("dir");
        let catalog =
            crate::catalog::Catalog::open_file(&dir.path().join("catalog.db")).expect("catalog");
        record_reclose(
            &catalog,
            Via::Start,
            "b1",
            "База",
            &[
                org(
                    &["2026-07", "2026-08"],
                    Some(("2026-09", AfterUpdateDid::Left)),
                ),
                org(&[], Some(("2026-07", AfterUpdateDid::Left))),
                org(&["2026-07"], Some(("2026-08", AfterUpdateDid::Stopped))),
                org(&[], Some(("2026-07", AfterUpdateDid::Failed))),
                org(&["2026-07"], None),
                org(&[], None),
            ],
        );
        let rows = catalog
            .read(crate::catalog::journal::list)
            .expect("journal");
        let got: Vec<(Outcome, Option<Value>, Option<Value>)> = rows
            .iter()
            .map(|r| {
                let d = r.event.details.clone().unwrap_or_default();
                (
                    r.event.outcome,
                    d.get("did").cloned(),
                    d.get("period").cloned(),
                )
            })
            .collect();
        assert_eq!(
            got,
            vec![
                (Outcome::Done, Some(json!("LEFT")), Some(json!("2026-09"))),
                (Outcome::Done, Some(json!("LEFT")), Some(json!("2026-07"))),
                (
                    Outcome::Done,
                    Some(json!("STOPPED")),
                    Some(json!("2026-08"))
                ),
                (
                    Outcome::Refused,
                    Some(json!("FAILED")),
                    Some(json!("2026-07"))
                ),
                (Outcome::Done, None, None),
            ],
            "{rows:#?}"
        );
    }
}
