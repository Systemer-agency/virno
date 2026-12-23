//! `api.overview `: an agent's first call. It says what the system is, its concepts and
//! conventions, the errors and what to do next, the modules and namespaces with their counts, where
//! to start, and the recipes.

use crate::app::App;
use crate::error::Result;
use crate::platform::api::openrpc::caller::Sight;
use crate::platform::api::openrpc::discovery::{self, Overview};
use crate::platform::api::openrpc::document;
use crate::platform::artifacts::{Artifact, OfCaller, Src};
use crate::usecase::NoInput;
use crate::usecase::result_schema_of;

pub struct ApiOverview;

impl Artifact for ApiOverview {
    const NAME: &'static str = "api.overview";
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Anonymous;
    const DESCRIPTION: &'static str =
        "Огляд API: система, поняття, конвенції, помилки, модулі й рецепти — перший виклик";
    type Scope = OfCaller;
    type Speed = crate::usecase::Fast;
    type Input = NoInput;
    type Output = Overview;

    fn build(&self, _input: NoInput, src: Src<'_>) -> Result<Overview> {
        let doc = document(src.app());
        Ok(match super::caller(&src)? {
            None => discovery::overview(&doc),
            Some(caller) => Sight::new(&doc, caller).overview(),
        })
    }

    fn result_schema() -> Option<serde_json::Value> {
        result_schema_of::<Overview>()
    }

    fn fingerprint(&self, app: &App) -> Result<Option<serde_json::Value>> {
        super::fingerprint(app)
    }
}
