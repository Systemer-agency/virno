//! `demo.template.list {}` → `[{code, label, description, available, reason?, years, defaultYear,
//! periods: [{year, from, to, partial, workingPeriodHint, label}], workingPeriodHint, orgName,
//! modules}]`: the demo companies that a database can be created from. A template that no
//! registered module writes a part of comes with `available: false` and the reason; the current
//! year is offered up to the last finished month (`partial: true`).
//!
//! The result is an artifact of the build and the date (`engine::artifacts`): it reads no database,
//! so the server lists the templates before the login (`infobase.template.list`) without a
//! connection.

use engine::App;
use engine::artifacts::{Artifact, OfBuild};
use engine::prelude::*;
use engine::usecase::Access;

use crate::templates::{self, TemplateInfo};

pub struct TemplateList;

impl Artifact for TemplateList {
    const NAME: &'static str = "demo.template.list";
    const DESCRIPTION: &'static str = "Шаблони демо-підприємств для нової бази";
    /// The list describes the program, not the data of the database: anyone who has logged in may
    /// read it (the server lists the same templates before the login, `infobase.template.list`).
    const ACCESS: Access = Access::Public;
    const DETAILS: &'static str = "Шаблони демо-підприємств для нової бази: доступність, роки (поточний — до останнього завершеного місяця), робочий період після створення.";
    const TODAY: bool = true;
    type Scope = OfBuild;
    type Speed = engine::usecase::Fast;
    type Input = NoInput;
    type Output = Vec<TemplateInfo>;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn build(&self, _input: NoInput, app: &App) -> Result<Vec<TemplateInfo>> {
        Ok(templates::list(app.today(), |t| {
            templates::modules_of(app, t)
        }))
    }

    /// The templates as of a fixed day: what the build says about them, without the date.
    fn fingerprint(&self, app: &App) -> Result<Option<serde_json::Value>> {
        let day = chrono::NaiveDate::from_ymd_opt(2026, 1, 1)
            .ok_or_else(|| engine::Error::internal("день відбитка шаблонів"))?;
        Ok(Some(serde_json::to_value(templates::list(day, |t| {
            templates::modules_of(app, t)
        }))?))
    }
}
