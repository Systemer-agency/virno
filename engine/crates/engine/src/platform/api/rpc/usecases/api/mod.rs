//! `api.*`: progressive discovery of the API for people and LLM agents, as projections of the
//! single OpenRPC document (`crate::platform::api::openrpc`). Every level is an artifact of the
//! build and the caller's rights (`platform::artifacts`), kept per caller, with `ifNoneMatch` like
//! every artifact; its content still names `apiHash`, the fingerprint of the full document, which
//! every level passes to `buildId`. `api.prompt` gives the same knowledge as a ready-made
//! instruction for an LLM agent.

mod guide;
mod method;
mod module;
mod overview;
mod prompt;
mod schema;
mod search;

pub use guide::{ApiGuide, ApiGuideInput};
pub use method::{ApiMethod, ApiMethodInput};
pub use module::{ApiModule, ApiModuleInput};
pub use overview::ApiOverview;
pub use prompt::{ApiPrompt, ApiPromptInput};
pub use schema::{ApiSchema, ApiSchemaInput};
pub use search::{ApiSearch, ApiSearchInput};

use serde_json::Value;

use crate::app::{App, CoreBuilder};
use crate::error::Result;
use crate::platform::api::openrpc::caller::Caller;
use crate::platform::api::openrpc::{ApiCatalog, document};
use crate::platform::artifacts::Src;

/// The caller of a level: `None` without a database and for «Система» (the description of the
/// build).
fn caller<'a>(src: &Src<'a>) -> Result<Option<Caller<'a>>> {
    match src.ctx() {
        Some(ctx) => Caller::of(ctx),
        None => Ok(None),
    }
}

/// What every level passes to `buildId`: the fingerprint (`apiHash`) of the full document that each
/// level projects.
fn fingerprint(app: &App) -> Result<Option<Value>> {
    Ok(Some(Value::String(document(app).hash.clone())))
}

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    // The slot keeps the document of the build once computed `ReportSpec` of a build without the
    // report builder (the builder replaces it by its type).
    ApiCatalog::of(app.app()).schema("ReportSpec", crate::usecase::refs::report_spec_stub);
    app.artifact(ApiOverview)
        .artifact(ApiModule)
        .artifact(ApiMethod)
        .artifact(ApiSchema)
        .artifact(ApiSearch)
        .artifact(ApiGuide)
        .artifact(ApiPrompt);
}
