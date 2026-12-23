//! `meta.registers` — accumulation registers with the module that registered each one.

use serde::Serialize;

use crate::app::App;
use crate::error::Result;
use crate::platform::artifacts::{Artifact, OfBuild};
use crate::platform::ledger::registers::RegisterDef;
use crate::usecase::NoInput;

/// A register of `meta.registers`: its definition and its module (`App::register_module`).
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RegisterInfo {
    #[serde(flatten)]
    pub def: RegisterDef,
    pub module: String,
}

pub struct MetaRegisters;

impl Artifact for MetaRegisters {
    const NAME: &'static str = "meta.registers";
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Anonymous;
    const DESCRIPTION: &'static str = "Регістри накопичення";
    type Input = NoInput;
    type Output = Vec<RegisterInfo>;
    type Scope = OfBuild;
    type Speed = crate::usecase::Fast;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn build(&self, _input: NoInput, app: &App) -> Result<Vec<RegisterInfo>> {
        Ok(app
            .register_defs()
            .map(|def| RegisterInfo {
                module: app
                    .register_module(&def.code)
                    // saturate: a register no module declares is of the core (an empty module)
                    .unwrap_or_default()
                    .to_string(),
                def: def.clone(),
            })
            .collect())
    }
}
