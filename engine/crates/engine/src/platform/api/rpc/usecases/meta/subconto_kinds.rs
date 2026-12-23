//! `meta.subcontoKinds` — subconto kinds (account analytics).

use crate::app::App;
use crate::app::SubcontoKind;
use crate::error::Result;
use crate::platform::artifacts::{Artifact, OfBuild};
use crate::usecase::NoInput;

pub struct MetaSubcontoKinds;

impl Artifact for MetaSubcontoKinds {
    const NAME: &'static str = "meta.subcontoKinds";
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Anonymous;
    const DESCRIPTION: &'static str = "Види аналітики";
    type Input = NoInput;
    type Output = Vec<SubcontoKind>;
    type Scope = OfBuild;
    type Speed = crate::usecase::Fast;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn build(&self, _input: NoInput, app: &App) -> Result<Vec<SubcontoKind>> {
        Ok(app.subconto_kinds().cloned().collect())
    }
}
