//! `meta.documentTypes {code?}` — document types with their fields, tables and the LIVR rules of
//! the document object (`livr: {save, post}`, see `usecase::meta_schema`). With `code`, only that
//! type, the same element as in the full list (`[]` if the build has no such type). The full list
//! is ≈ 1,4 МБ, over the MCP channel's result limit (256 КБ); one type is tens of КБ. The schema is
//! the same for every caller («Чого не видно — того немає»), so neither form filters by rights.

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::app::App;
use crate::error::Result;
use crate::meta::DocumentTypeMeta;
use crate::platform::artifacts::{Artifact, OfBuild};
use crate::usecase::meta_schema::document_rules;

/// The LIVR rules of a document object: to save it (draft) and to post it.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct DocumentLivr {
    #[schemars(with = "crate::usecase::refs::LivrSchema")]
    pub save: Map<String, Value>,
    #[schemars(with = "crate::usecase::refs::LivrSchema")]
    pub post: Map<String, Value>,
}

/// A document type of `meta.documentTypes`: its metadata and its LIVR rules.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct DocumentTypeInfo {
    #[serde(flatten)]
    pub meta: DocumentTypeMeta,
    pub livr: DocumentLivr,
}

impl DocumentTypeInfo {
    pub fn of(meta: &DocumentTypeMeta) -> Self {
        let mut rules = document_rules(meta);
        let mut take = |k: &str| match rules.get_mut(k).map(Value::take) {
            Some(Value::Object(m)) => m,
            _ => Map::new(),
        };
        DocumentTypeInfo {
            livr: DocumentLivr {
                save: take("save"),
                post: take("post"),
            },
            meta: meta.clone(),
        }
    }
}

crate::input! {
    #[derive(Debug)]
    pub struct MetaDocumentTypesInput {
        // The rule of a code of the model, as in `ui.target.resolve` (`target::Rule::Code`; a test
        // keeps them equal).
        code: ["string", {"max_length": 100}, {"like": "^[A-Za-z][A-Za-z0-9_.]*$"}],
    }
}

pub struct MetaDocumentTypes;

impl Artifact for MetaDocumentTypes {
    const NAME: &'static str = "meta.documentTypes";
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Anonymous;
    const DESCRIPTION: &'static str = "Типи документів з правилами LIVR (livr.save, livr.post)";
    const LABELS: &'static [(&'static str, &'static str)] = &[("code", "Код типу документа")];
    const HINTS: &'static [(&'static str, &'static str)] =
        &[("code", "Лише цей тип (масив з одного або порожній)")];
    type Input = MetaDocumentTypesInput;
    type Output = Vec<DocumentTypeInfo>;
    type Scope = OfBuild;
    type Speed = crate::usecase::Fast;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn build(&self, input: MetaDocumentTypesInput, app: &App) -> Result<Vec<DocumentTypeInfo>> {
        Ok(app
            .document_metas()
            .filter(|m| input.code.as_ref().is_none_or(|c| m.code == *c))
            .map(DocumentTypeInfo::of)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::platform::api::target::Rule;
    use crate::usecase::Validate;

    /// `code` is checked by the shared rule for model codes (`target::Rule::Code`).
    #[test]
    fn the_code_has_the_rule_of_a_code_of_the_model() {
        assert_eq!(
            MetaDocumentTypesInput::schema(),
            json!({"code": Rule::Code.livr()})
        );
    }
}
