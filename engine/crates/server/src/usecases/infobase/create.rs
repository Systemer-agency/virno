//! `infobase.create {name, template, year?, volume?, through?, firstUser?, serverPassword}` →
//! `{id, seeding?}`: creates a database in `bases/<id>/oblik.db`, empty (chart of accounts and
//! reference data) or seeded from a demo template. It is a server action: it requires the server
//! administrator password (`crate::server_admin`, checked by the dispatcher), whoever calls and
//! from wherever. The server has no current database: the client then logs in (`firstUser` with a
//! password logs the creator in immediately, as «Адміністратор» of the database) and works in it
//! with the token.
//!
//! With `volume: "SMOKE" | "FULL"` the demo database has its months from January of the template's
//! first year to `through` (yesterday by default). No single call seeds them all: this one copies
//! the build's prebuilt image if there is one (`data/demo/<template>.oblikdemo`,
//! `crate::demo_image`), otherwise seeds only the setup, and returns `seeding`; the client then
//! calls `infobase.demo.extend` until `seeding.complete`.
//!
//! Without a volume, `through: "YYYY-MM"` is the last month of the story (a finished month, whose
//! year is the demo year), so the database comes out the same on any later day, for a check that
//! compares its numbers. The server journal entry of the creation records it next to the year.

use engine::Error;

use super::check_unique_name;
use crate::directory::{CatalogDirectory, io_error};
use crate::paths::Layout;
use crate::pool::close;
use crate::registry::{BaseEntry, now_rfc3339};
use crate::templates::{self, BaseTemplate};
use crate::usecases::{Ctx, ServerUseCase};
use engine::demo::Volume;

engine::input! {
    pub struct CreateInput {
        name: ["trim", "required", {"max_length": 100}],
        // `empty` and the demo module's templates; `infobase.template.list` tells whether a
        // template is available in this build
        template: ["trim", "required", {"one_of": BaseTemplate}],
        year: "positive_integer",
        // `OFF`: the story (one year, the default); `SMOKE` / `FULL`: a database with volume
        volume: ["trim", {"one_of": Volume}],
        through: ["trim", "string"],
        firstUser: {"nested_object": {
            name: ["trim", "required", "string", {"max_length": 100}],
            position: ["trim", "string", {"max_length": 100}],
            password: ["required", "string", {"max_length": 128}],
        }},
    }
}

/// `{id, token?, session?}`: with `firstUser`, the creator is logged in immediately.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
pub struct CreateOutput {
    pub id: String,
    // A `Secret`: serializing it marks the response, so it is never compressed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<engine::usecase::Secret<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<crate::auth::SessionView>,
    /// For a demo database with volume, how far it is seeded; continue with `infobase.demo.extend`
    /// until `complete`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seeding: Option<templates::Seeding>,
    /// The metadata fingerprint for the first user (as `auth.login` returns it).
    #[serde(rename = "metaHash", skip_serializing_if = "Option::is_none")]
    pub meta_hash: Option<String>,
}

#[derive(Default)]
pub struct Create;

impl ServerUseCase for Create {
    const NAME: &'static str = "infobase.create";
    const SECRET_PARAMS: &'static [&'static str] = &["firstUser.password"];
    const ACCESS: crate::usecases::ServerAccess =
        crate::usecases::ServerAccess::ServerAdmin(crate::usecases::Origin::Any);
    const DESCRIPTION: &'static str =
        "Створює базу, порожню або з демо-шаблону; з firstUser — першого користувача і вхід";
    const TITLE: Option<&'static str> = Some("Створення бази[ {name:quoted}]");
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        requires: &["infobase.template.list"],
        next: &["auth.login", "infobase.demo.extend"],
        ..engine::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const HINTS: &'static [(&'static str, &'static str)] = &[
        (
            "template",
            "empty — порожня база (план рахунків і довідники); демо-шаблони й чи доступні вони в цій збірці — infobase.template.list",
        ),
        (
            "volume",
            "off — рік історії (типово); full — кілька років, сотні документів кожного виду; smoke — удесятеро менше; без року, далі — infobase.demo.extend",
        ),
        (
            "through",
            "Межа демо-даних з обсягом: РРРР-ММ (місяць закрито) або РРРР-ММ-ДД (місяць відкритий); типово — вчора. Без обсягу — останній місяць операцій РРРР-ММ (завершений): та сама база в будь-який наступний день",
        ),
    ];
    type Input = CreateInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::Record);
    type Output = CreateOutput;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: CreateInput, ctx: &mut Ctx<'_>) -> Result<CreateOutput, Error> {
        let app = ctx.app();
        let dir = ctx.services().bases()?;
        // Only the server administrator may create a database: the dispatcher checked the password
        // (`ServerAccess::ServerAdmin`) before this call.
        if let Some(first) = &input.first_user {
            crate::server_admin::check_length("firstUser.password", &first.password)?;
        }
        let template = input.template.code();
        let available = super::templates(ctx)?;
        let volume = templates::parse_volume(input.volume.map(|v| v.get()));
        let through = input.through.as_deref().filter(|t| !t.is_empty());
        check_unique_name(&dir.registry()?, &input.name, None)?;
        let from_image = match volume {
            Some(v) if template != templates::EMPTY => {
                let target = templates::target(through, app.today())?;
                crate::demo_image::find(template, v, target).is_some()
            }
            Some(_) | None => false,
        };
        templates::check_reference_data(app, template, from_image)?;
        let year = match volume {
            Some(_) => {
                templates::check_volume(&available, template, input.year)?;
                None
            }
            None => match through {
                // The year of the limit; the demo module checks the month and the year itself.
                Some(t) => {
                    let year = templates::story_year(template, input.year, t)?;
                    templates::resolve(&available, template, None)?;
                    Some(year)
                }
                None => templates::resolve(&available, template, input.year)?,
            },
        };
        let story_through = through.filter(|_| volume.is_none());
        // The id is reserved by creating its directory under the registry lock; the database is
        // then created and seeded without the lock (a demo database takes seconds).
        let id = dir.with_registry(|r| {
            check_unique_name(r, &input.name, None)?;
            let id = r.fresh_id(dir.layout(), &input.name);
            std::fs::create_dir_all(dir.layout().base_dir(&id))
                .map_err(|e| io_error("створення теки бази", &e))?;
            Ok(id)
        })?;
        let seeded = match volume {
            Some(v) => create_volume(app, dir, &id, template, v, through),
            None => create_seeded(app, dir, &id, &available, template, year, story_through)
                .map(|c| (c, None)),
        };
        let caller = ctx.caller().clone();
        let services = ctx.services();
        let mut details = serde_json::json!({"template": template, "year": year,
                                             "volume": volume.map(|v| v.code())});
        if let Some(t) = story_through {
            details["through"] = serde_json::json!(t);
        }
        let event = super::event(
            ctx,
            crate::catalog::journal::Action::BaseCreated,
            &id,
            &input.name,
            details,
        );
        let registered = seeded.and_then(|(mut conn, seeding)| {
            let now = now_rfc3339();
            let entry = BaseEntry {
                id: id.clone(),
                name: input.name.clone(),
                file: Layout::base_file_relative(&id),
                template: template.to_string(),
                template_year: year,
                created_at: now.clone(),
                // The creation counts as an opening
                last_opened_at: Some(now),
                app_version_created: env!("CARGO_PKG_VERSION").into(),
                schema_version: CatalogDirectory::schema_version(&conn),
                seeding: seeding.clone(),
            };
            // Write the database identity into the database.
            if let Err(e) = super::write_identity(&conn, &entry) {
                close(conn);
                return Err(e);
            }
            // The first user and their session are created in the new database before it is added
            // to the registry, so once `infobase.list` shows it, it already has users (an anonymous
            // network caller cannot become the first user of somebody else's new database).
            let first = match &input.first_user {
                Some(first) => {
                    let made = crate::usecases::auth::first_user_create::create_first_on(
                        app,
                        &mut conn,
                        &first.name,
                        first.position.as_deref(),
                        &first.password,
                    )
                    .and_then(|user| {
                        crate::usecases::auth::open_session_on(
                            app,
                            services,
                            &mut conn,
                            &id,
                            &user,
                            &caller,
                            crate::usecases::auth::Verified::Created,
                        )
                    });
                    match made {
                        Ok(login) => Some(login),
                        Err(e) => {
                            close(conn);
                            return Err(e);
                        }
                    }
                }
                None => None,
            };
            close(conn);
            // Adds the database to the registry and writes the server journal row in one
            // transaction.
            dir.update_recording(&event, |r| {
                // Another database could take the name while this one was being seeded.
                check_unique_name(r, &input.name, None)?;
                r.remove(&id);
                r.bases.push(entry.clone());
                Ok(())
            })?;
            Ok((seeding, first))
        });
        let (seeding, first) = match registered {
            Ok(done) => done,
            Err(e) => {
                // A failed database leaves nothing behind.
                crate::paths::discard_dir(&dir.layout().base_dir(&id));
                return Err(e);
            }
        };
        tracing::info!(base = %id, template, volume = ?volume, "базу створено");
        let Some((token, info)) = first else {
            return Ok(CreateOutput {
                id,
                token: None,
                session: None,
                seeding,
                meta_hash: None,
            });
        };
        let login = crate::usecases::auth::logged_in(app, services, &id, token, &info);
        Ok(CreateOutput {
            id,
            token: Some(login.token),
            session: Some(login.session),
            seeding,
            meta_hash: login.meta_hash,
        })
    }
}

fn create_seeded(
    app: &engine::App,
    ib: &CatalogDirectory,
    id: &str,
    available: &[templates::Template],
    template: &str,
    year: Option<i32>,
    through: Option<&str>,
) -> Result<rusqlite::Connection, Error> {
    let mut conn = ib.create_file(app, id)?;
    if let Some(year) = year
        && let Err(e) = templates::seed(app, &mut conn, available, template, year, through)
    {
        close(conn);
        return Err(e);
    }
    Ok(conn)
}

/// Creates a volume database from `template`: copies and opens this build's prebuilt image if there
/// is one for the cutoff, otherwise creates a new database with the seeding setup.
/// `infobase.demo.extend` then adds the months.
fn create_volume(
    app: &engine::App,
    ib: &CatalogDirectory,
    id: &str,
    template: &str,
    volume: engine::demo::Volume,
    through: Option<&str>,
) -> Result<(rusqlite::Connection, Option<templates::Seeding>), Error> {
    let target = templates::target(through, app.today())?;
    if let Some((image, manifest)) = crate::demo_image::find(template, volume, target) {
        match open_image(app, ib, id, &image) {
            Ok(conn) => {
                tracing::info!(base = id, template, through = %manifest.through, "демо-базу скопійовано з образу");
                let seeding = templates::seeding_of(app, &conn, through, app.today(), true)?;
                return Ok((conn, seeding));
            }
            Err(e) => {
                tracing::warn!(base = id, image = %image.display(), "демо-образ не використано: {e}");
                crate::paths::discard_dir(&ib.layout().base_dir(id));
            }
        }
    }
    let mut conn = ib.create_file(app, id)?;
    if let Err(e) = templates::seed_volume_setup(app, &mut conn, template, volume, through) {
        close(conn);
        return Err(e);
    }
    let seeding = templates::seeding_of(app, &conn, through, app.today(), false)?;
    Ok((conn, seeding))
}

/// Unpacks the image into the file of database `id` and opens it, running this build's migrations.
fn open_image(
    app: &engine::App,
    ib: &CatalogDirectory,
    id: &str,
    image: &std::path::Path,
) -> Result<rusqlite::Connection, Error> {
    let dir = ib.layout().base_dir(id);
    std::fs::create_dir_all(&dir).map_err(|e| io_error("створення теки бази", &e))?;
    let file = ib.layout().base_file(id);
    crate::demo_image::unpack(image, &file)
        .map_err(|e| io_error("розпакування демо-образу", &e))?;
    let mut conn = store::open_with(&file, store::OpenOptions::durable())?;
    app.prepare_connection(&mut conn)?;
    app.init(&mut conn)?;
    // The image is a copy of one prepared database, so this database gets its own generation.
    app.record_base_replaced(&mut conn, engine::Actor::system(), "CREATED")?;
    Ok(conn)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The values of `template` the schema publishes are `empty` and the templates the demo
    /// module of the server lists (`demo.template.list`, read through the application, not the
    /// module's crate).
    #[test]
    fn template_values_are_the_demo_templates() {
        use engine::codes::CodeEnum;
        let app = crate::build_app_of(&edition_community::EDITION, None).expect("app");
        let templates = crate::templates::list(&app).expect("templates");
        let mut codes = vec![crate::templates::EMPTY];
        codes.extend(templates.iter().map(|t| t.code.as_str()));
        assert_eq!(BaseTemplate::CODES, codes.as_slice());
        let schema = <CreateInput as engine::usecase::Validate>::schema();
        assert_eq!(
            schema["template"][2]["one_of"],
            serde_json::json!(BaseTemplate::CODES)
        );
    }
}
