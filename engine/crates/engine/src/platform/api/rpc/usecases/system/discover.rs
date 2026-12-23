//! `rpc.discover` — the build's OpenRPC 1.4.1 document. It lists every method of the engine, the
//! modules and the server level with its params (a Content Descriptor per field, LIVR rules in
//! `x-livr`), result, errors, examples and `x-*` metadata, plus the components (shared types, the
//! bodies of documents, catalogs and reports, errors) and the root extensions (`x-livr` with the
//! custom LIVR rules, `x-modules`, `x-namespaces`, `x-model` …). This is the published form
//! (`ApiDocument::published`): the full document without the recipes (`x-guides`, served by
//! `api.guide`) and the calculation rules (`calcRule:<code>`, served by `api.schema`), which its
//! root names in `x-unpublished`. It is the same document as `docs/api/openrpc.json`
//! (`ledgerd api-docs`). Its `DESCRIPTION` names `x-unpublished` instead of «Повний документ».
//!
//! There is one document per build, not per server mode: a method that exists in only one mode says
//! so in `x-serverModes` (`infobase.*`: `APP`, `system.reset`: `SERVE`). The levels of progressive
//! discovery (`api.*`) are projections of it for an LLM agent's context.
//!
//! An artifact of the build (`platform::artifacts`): built, serialized and compressed once per
//! process and answered without a database. With `ifNoneMatch` it returns `{etag, value}` or
//! `{notModified, etag}`.

use serde_json::{Value, json};

use crate::app::App;
use crate::error::Result;
use crate::platform::api::openrpc::document;
use crate::platform::artifacts::{Artifact, OfBuild};
use crate::usecase::NoInput;

pub struct RpcDiscover;

impl Artifact for RpcDiscover {
    const NAME: &'static str = "rpc.discover";
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Anonymous;
    const DESCRIPTION: &'static str =
        "Документ OpenRPC 1.4 збірки; чого в ньому немає — x-unpublished";
    type Scope = OfBuild;
    type Speed = crate::usecase::Fast;
    type Input = NoInput;
    type Output = Value;

    fn build(&self, _input: NoInput, app: &App) -> Result<Value> {
        Ok(document(app).published().clone())
    }

    /// The published form is a projection of the full document: its `apiHash` (computed with the
    /// document) is the part of `buildId`, without serializing 3 MB for it.
    fn fingerprint(&self, app: &App) -> Result<Option<Value>> {
        Ok(Some(Value::String(document(app).hash.clone())))
    }

    fn result_schema() -> Option<Value> {
        Some(json!({
            "type": "object",
            "description": "Документ OpenRPC 1.4.1 (мета-схема — https://meta.open-rpc.org, spec/1.4/schema.json репозиторію open-rpc/spec); той самий, що docs/api/openrpc.json",
            "required": ["openrpc", "info", "methods"],
            "properties": {
                "openrpc": {"type": "string", "pattern": "^1\\.4\\.\\d+$"},
                "info": {"type": "object", "required": ["title", "version"]},
                "methods": {"type": "array", "items": {"type": "object", "required": ["name", "params", "result"]}},
                "components": {"type": "object"},
                "x-apiHash": {"type": "string"},
            },
        }))
    }
}
