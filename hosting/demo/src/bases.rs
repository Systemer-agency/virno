//! The databases of the server: the sample companies, made at the start and again when a month
//! ends, and the copies of the visitors, made from their files and deleted when nobody uses them.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use engine::kernel::{Date, Id};
use engine::{App, Error};
use serde_json::{Value, json};
use server::auth::Caller;
use server::directory::CatalogDirectory;
use server::jobs::{JobEnv, JobKind, Live, Progress, Server, ServiceJob};
use server::paths::Layout;
use server::registry::{BaseEntry, now_rfc3339};
use server::services::Services;
use server::templates::Template;

use crate::companies::{Company, Story};
use crate::limits::Sample;
use crate::{Guests, folder, random_text};

/// The client name of the server's own calls ([`Keeper::prepare`]).
pub const AGENT: &str = "virno-demo";

/// How often the copies nobody uses are looked for.
const ROUND: Duration = Duration::from_secs(30);

/// The work of the extension: it prepares the sample companies, keeps their months fresh and
/// deletes the old copies.
pub struct Keeper {
    guests: Arc<Guests>,
    server: Server,
    /// The business date the samples were last looked at.
    day: Option<Date>,
    /// The companies to look at on that date.
    waiting: Vec<Company>,
}

impl Keeper {
    pub fn new(guests: Arc<Guests>, server: Server) -> Keeper {
        Keeper {
            guests,
            server,
            day: None,
            waiting: Vec::new(),
        }
    }

    /// Makes the sample `company` when there is none or its months are no longer the newest. The
    /// old sample serves the visitors until the new one is ready.
    fn refresh(&self, live: &Live, company: Company) -> Result<(), String> {
        let story = story(live, company)?;
        let old = self.guests.desk().sample(company).cloned();
        if old.as_ref().is_some_and(|s| s.story == story) {
            return Ok(());
        }
        if let Some(old) = &old {
            free_name(live.services(), &old.base, company)?;
        }
        let sample = self.prepare(live, company, story)?;
        tracing::info!(
            company = company.code(),
            through = %story.through,
            bytes = sample.size,
            "демо: приклад готовий"
        );
        self.guests.desk().prepared(company, sample);
        if let Some(old) = old {
            delete(live.services(), &old.base);
            server::paths::discard_file(&old.file);
        }
        Ok(())
    }

    /// Makes the sample `company` through the methods of the program, like an administrator of a
    /// server: a database from the template with an administrator nobody is, the two users of the
    /// visitors, and the file the copies are made from.
    fn prepare(&self, live: &Live, company: Company, story: Story) -> Result<Sample, String> {
        let password = random_text()?;
        let made = call(
            live,
            None,
            "infobase.create",
            json!({
                "name": company.name(),
                "template": company.template(),
                "year": story.year,
                "firstUser": {"name": "Адміністратор демо", "password": password},
                "serverPassword": self.guests.password.expose(),
            }),
        )?;
        let text = |v: &Value, key: &str| {
            v[key]
                .as_str()
                .map(str::to_string)
                .ok_or_else(|| format!("у відповіді немає {key}"))
        };
        let base = text(&made, "id")?;
        let token = text(&made, "token")?;
        let user = |name: &str, role: &str| -> Result<Id, String> {
            let made = call(
                live,
                Some(&token),
                "user.create",
                json!({"name": name, "password": random_text()?, "roles": [role]}),
            )?;
            Id::parse(&text(&made, "id")?).map_err(|e| e.to_string())
        };
        let owner = user("Гість демо", "administrator")?;
        let viewer = user("Глядач демо", "viewer")?;
        call(live, Some(&token), "auth.logout", json!({}))?;
        let services = live.services();
        let dir = services.bases().map_err(|e| e.to_string())?;
        let file = sample_file(dir.layout(), company, story)?;
        let source = dir.file_of(&base).map_err(|e| e.to_string())?;
        services
            .pool
            .with_closed(&base, || {
                let conn = store::open(&source)?;
                let copied = store::backup_into(&conn, &file);
                server::pool::close(conn);
                copied
            })
            .map_err(|e| format!("файл прикладу: {e}"))?;
        let size = std::fs::metadata(&file).map_err(|e| e.to_string())?.len();
        Ok(Sample {
            story,
            base,
            viewer,
            owner,
            file,
            size,
        })
    }
}

/// The months the sample `company` must have today.
fn story(live: &Live, company: Company) -> Result<Story, String> {
    let offered = call(live, None, "infobase.template.list", json!({}))?;
    let templates: Vec<Template> = serde_json::from_value(offered).map_err(|e| e.to_string())?;
    templates
        .iter()
        .find(|t| t.code == company.template())
        .and_then(|t| Story::newest(&t.periods))
        .ok_or_else(|| format!("шаблон {} не пропонує жодного року", company.template()))
}

/// Gives the name of the old sample `base` to the one that replaces it.
fn free_name(services: &Services, base: &str, company: Company) -> Result<(), String> {
    services
        .bases()
        .and_then(|dir| {
            dir.update(|r| {
                if let Some(entry) = r.get_mut(base) {
                    entry.name = format!("{} (минулий місяць)", company.name());
                }
                Ok(())
            })
        })
        .map_err(|e| format!("назва попереднього прикладу: {e}"))
}

/// A file of its own for each month: copies are made from the old one until the new one is ready.
fn sample_file(layout: &Layout, company: Company, story: Story) -> Result<PathBuf, String> {
    let dir = folder::samples_dir(layout);
    std::fs::create_dir_all(&dir).map_err(|e| format!("тека прикладів: {e}"))?;
    let file = dir.join(format!("{}-{}.db", company.code(), story.through));
    // What a failed attempt left.
    server::paths::discard_file(&file);
    Ok(file)
}

impl ServiceJob for Keeper {
    fn kind(&self) -> JobKind {
        JobKind::Extension
    }

    fn base(&self) -> Option<String> {
        None
    }

    fn run(&mut self, env: &JobEnv<'_>) -> Progress {
        let Some(live) = self.server.live() else {
            return Progress::Done;
        };
        let today = live.app().today();
        if self.day != Some(today) {
            self.day = Some(today);
            self.waiting = Company::ALL.into_iter().rev().collect();
        }
        if let Some(company) = self.waiting.last().copied() {
            match self.refresh(&live, company) {
                Ok(()) => {
                    self.waiting.pop();
                    return Progress::Again(Duration::ZERO);
                }
                Err(e) => {
                    tracing::error!(company = company.code(), "демо: приклад не створено: {e}");
                    let kept = self.guests.desk().sample(company).map(|s| s.base.clone());
                    discard_unfinished(live.services(), company, kept.as_deref());
                }
            }
        }
        let old = self
            .guests
            .desk()
            .expired(Instant::now(), &self.guests.limits);
        for base in old {
            if env.stopping() {
                break;
            }
            delete(live.services(), &base);
        }
        Progress::Again(ROUND)
    }
}

/// Deletes the database an unfinished [`Keeper::prepare`] left, so the next attempt may use its
/// name; never `kept`, the sample the visitors have.
fn discard_unfinished(services: &Services, company: Company, kept: Option<&str>) {
    let left = services
        .bases()
        .and_then(CatalogDirectory::registry)
        .map(|r| {
            r.bases
                .iter()
                .find(|b| b.name == company.name() && kept != Some(b.id.as_str()))
                .map(|b| b.id.clone())
        });
    match left {
        Ok(Some(id)) => delete(services, &id),
        Ok(None) => {}
        Err(e) => tracing::warn!("демо: перелік баз не прочитано: {e}"),
    }
}

/// A call of the program by its own server.
fn call(live: &Live, token: Option<&str>, method: &str, params: Value) -> Result<Value, String> {
    let caller = Caller {
        token: token.map(str::to_string),
        agent: AGENT.to_string(),
        ..Caller::local()
    };
    let message = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let answer = live
        .dispatch_blocking(&message.to_string(), &caller)
        .response
        .ok_or_else(|| format!("{method}: немає відповіді"))?;
    match answer.get("result") {
        Some(result) => Ok(result.clone()),
        None => Err(format!("{method}: {}", answer["error"])),
    }
}

/// A new copy: its database and file.
pub struct Made {
    pub id: String,
    pub file: PathBuf,
}

/// Makes the database of copy `number` from the file of `sample`.
pub fn copy(
    app: &App,
    services: &Services,
    company: Company,
    sample: &Sample,
    number: u64,
) -> Result<Made, Error> {
    let dir = services.bases()?;
    let layout = dir.layout();
    let name = format!("{} № {number}", company.name());
    let id = dir.with_registry(|r| {
        let id = r.fresh_id(layout, &name);
        std::fs::create_dir_all(layout.base_dir(&id)).map_err(|e| no_copy(&e))?;
        Ok(id)
    })?;
    let file = layout.base_file(&id);
    let made = server::jobs::check_space(&layout.base_dir(&id), sample.size)
        .map_err(|e| no_copy(&e))
        .and_then(|()| std::fs::copy(&sample.file, &file).map_err(|e| no_copy(&e)))
        .and_then(|_| {
            let now = now_rfc3339();
            let mut conn = store::open_with(&file, store::OpenOptions::durable())?;
            let entry = BaseEntry {
                id: id.clone(),
                name: name.clone(),
                file: Layout::base_file_relative(&id),
                template: company.template().to_string(),
                template_year: None,
                created_at: now.clone(),
                last_opened_at: Some(now),
                app_version_created: env!("CARGO_PKG_VERSION").into(),
                schema_version: CatalogDirectory::schema_version(&conn),
                seeding: None,
            };
            let renewed = renew(app, &mut conn, &entry);
            server::pool::close(conn);
            renewed?;
            dir.update(|r| {
                r.bases.push(entry);
                Ok(())
            })
        });
    match made {
        Ok(()) => Ok(Made { id, file }),
        Err(e) => {
            server::paths::discard_dir(&layout.base_dir(&id));
            Err(e)
        }
    }
}

/// The copy is a database of its own: its identity, its generation, no session of the sample.
fn renew(app: &App, conn: &mut store::Connection, entry: &BaseEntry) -> Result<(), Error> {
    app.prepare_connection(conn)?;
    engine::platform::base_meta::set_identity(
        conn,
        &engine::platform::base_meta::Identity {
            id: &entry.id,
            name: &entry.name,
            template: &entry.template,
        },
    )?;
    server::catalog::end_sessions_of_copy(conn)?;
    app.record_base_replaced(conn, engine::Actor::system(), "copied")?;
    Ok(())
}

fn no_copy(e: &dyn std::fmt::Display) -> Error {
    tracing::error!("демо: копію не створено: {e}");
    Error::business("Копію демо зараз не вдалося створити. Спробуйте за кілька хвилин")
}

/// Deletes the database `id` with its backups, without the trash.
pub fn delete(services: &Services, id: &str) {
    let gone = services.bases().and_then(|dir| {
        services.pool.with_closed(id, || {
            dir.update(|r| {
                r.remove(id);
                Ok(())
            })?;
            server::paths::discard_dir(&dir.layout().base_dir(id));
            let backups = dir.layout().backups_dir(id);
            if backups.exists() {
                server::paths::discard_dir(&backups);
            }
            Ok(())
        })
    });
    match gone {
        Ok(()) => tracing::info!(base = id, "демо: копію видалено"),
        Err(e) => tracing::warn!(base = id, "демо: копію не видалено: {e}"),
    }
}
