//! The response of a dry run (`dryRun: true`), the same for every method: the dispatcher's envelope
//! around the method's result. `components.schemas.DryRunAnswer` of `rpc.discover` is this type, so
//! a key of the response and its description come from one declaration.

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use super::usecases::doc::{DocGlRow, DocRegisterMovements};

/// The response to a call with `dryRun: true`: the change was made with all checks and then rolled
/// back.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(deny_unknown_fields)]
pub struct DryRunAnswer {
    /// Always `true`: nothing is saved.
    pub dry_run: bool,
    /// The method's result, as described by its own schema.
    pub result: Value,
    /// The objects the call would change.
    pub changes: Vec<DryRunChange>,
    /// The entries and the movements of every document the call would save or post.
    pub postings: Vec<DryRunPosting>,
}

/// An object a dry run would change.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct DryRunChange {
    /// The kind of the object (`audit.kind.list` → `entities`).
    pub entity: String,
    pub id: String,
    /// `SAVED`, `POSTED`, `UNPOSTED`, `CHANGED`, …
    pub action: String,
}

/// The entries and the movements of one document of a dry run (as `doc.movements.get`).
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct DryRunPosting {
    /// The id of the document.
    pub document: String,
    pub label: String,
    /// `DRAFT` or `POSTED`.
    pub status: crate::document::DocStatus,
    #[schemars(with = "Vec<DocGlRow>")]
    pub gl: Value,
    #[schemars(with = "Vec<DocRegisterMovements>")]
    pub registers: Value,
}
