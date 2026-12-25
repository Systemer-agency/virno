//! The databases of the server: the sample companies, made at the start, and the copies of the
//! visitors, made from their files and deleted when nobody uses them.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use engine::kernel::Id;
use engine::{App, Error};
use serde_json::{Value, json};
use server::auth::Caller;
use server::directory::CatalogDirectory;
use server::jobs::{JobEnv, JobKind, Live, Progress, Server, ServiceJob};
use server::paths::Layout;
use server::registry::{BaseEntry, now_rfc3339};
use server::services::Services;

use crate::companies::Company;
use crate::limits::Sample;
use crate::{Guests, folder, random_text};

/// The client name of the server's own calls ([`Keeper::prepare`]).
pub const AGENT: &str = "virno-demo";

/// How often the copies nobody uses are looked for.
const ROUND: Duration = Duration::from_secs(30);

/// The work of the extension: it prepares the sample companies, then deletes the old copies.
pub struct Keeper {
    guests: Arc<Guests>,
    server: Server,
    waiting: Vec<Company>,
}

impl Keeper {
    pub fn new(guests: Arc<Guests>, server: Server) -> Keeper {
        let mut waiting = Company::ALL.to_vec();
        waiting.reverse();
        Keeper {
            guests,
            server,
            waiting,
        }
    }

    /// Makes the sample `company` through the methods of the program, like an administrator of a
    /// server: a database from the template with an administrator nobody is, the two users of the
    /// visitors, and the file the copies are made from.
    fn prepare(&self, live: &Live, company: Company) -> Result<Sample, String> {
        let password = random_text()?;
        let made = call(
            live,
            None,
            "infobase.create",
            json!({
                "name": company.name(),
                "template": company.template(),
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
        let file = sample_file(dir.layout(), company)?;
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
            base,
            viewer,
            owner,
            file,
            size,
        })
    }
}

fn sample_file(layout: &Layout, company: Company) -> Result<PathBuf, String> {
    let dir = folder::samples_dir(layout);
    std::fs::create_dir_all(&dir).map_err(|e| format!("тека прикладів: {e}"))?;
    let file = dir.join(format!("{}.db", company.code()));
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
        if let Some(company) = self.waiting.last().copied() {
            match self.prepare(&live, company) {
                Ok(sample) => {
                    tracing::info!(
                        company = company.code(),
                        bytes = sample.size,
                        "демо: приклад готовий"
                    );
                    self.guests.desk().prepared(company, sample);
                    self.waiting.pop();
                    return Progress::Again(Duration::ZERO);
                }
                Err(e) => {
                    tracing::error!(company = company.code(), "демо: приклад не створено: {e}");
                    discard_unfinished(live.services(), company);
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
/// name.
fn discard_unfinished(services: &Services, company: Company) {
    let left = services
        .bases()
        .and_then(CatalogDirectory::registry)
        .map(|r| {
            r.bases
                .iter()
                .find(|b| b.name == company.name())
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
