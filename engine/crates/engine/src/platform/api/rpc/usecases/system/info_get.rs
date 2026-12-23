//! `system.info.get` — the version, the database, the modules and the business date. An artifact of
//! the build and the date (`platform::artifacts`), answered without a database and kept until
//! midnight; the server adds what it knows about the caller and itself (`server::rpc`).

use chrono::NaiveDate;
use serde::Serialize;
use serde_json::{Value, json};

use crate::app::{App, ModuleInfo};
use crate::error::Result;
use crate::platform::artifacts::{Artifact, OfBuild};
use crate::usecase::NoInput;

/// The program version, the database and the modules of the build.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfoOutput {
    pub version: String,
    pub db_path: Option<String>,
    pub modules: Vec<ModuleInfo>,
    pub today: NaiveDate,
}

pub struct SystemInfoGet;

impl Artifact for SystemInfoGet {
    const NAME: &'static str = "system.info.get";
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Anonymous;
    const DESCRIPTION: &'static str = "Версія, шлях до бази, модулі, поточна дата";
    const TODAY: bool = true;
    type Scope = OfBuild;
    type Speed = crate::usecase::Fast;
    type Input = NoInput;
    type Output = SystemInfoOutput;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn build(&self, _input: NoInput, app: &App) -> Result<SystemInfoOutput> {
        Ok(SystemInfoOutput {
            version: app.version().to_string(),
            db_path: app.db_path().map(str::to_string),
            modules: app.modules().to_vec(),
            today: app.today(),
        })
    }

    /// The answer without the date.
    fn fingerprint(&self, app: &App) -> Result<Option<Value>> {
        Ok(Some(json!({
            "version": app.version(),
            "dbPath": app.db_path(),
            "modules": serde_json::to_value(app.modules())?,
        })))
    }
}
