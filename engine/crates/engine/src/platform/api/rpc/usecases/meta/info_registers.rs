//! `meta.infoRegisters` — periodic information registers declared by the modules
//! (`InfoRegisterDef`): dimensions, values, whether records belong to an organization.

use crate::app::App;
use crate::error::Result;
use crate::info_meta::InfoRegisterDef;
use crate::platform::artifacts::{Artifact, OfBuild};
use crate::usecase::NoInput;

pub struct MetaInfoRegisters;

impl Artifact for MetaInfoRegisters {
    const NAME: &'static str = "meta.infoRegisters";
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Anonymous;
    const DESCRIPTION: &'static str = "Регістри відомостей";
    type Input = NoInput;
    type Output = Vec<InfoRegisterDef>;
    type Scope = OfBuild;
    type Speed = crate::usecase::Fast;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn build(&self, _input: NoInput, app: &App) -> Result<Vec<InfoRegisterDef>> {
        Ok(app.info_register_defs().cloned().collect())
    }
}
