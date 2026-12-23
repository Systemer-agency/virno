//! `api.schema {ref, purpose?}` returns one component on demand: a document body `doc:<type>`
//! (`purpose: POST`: with the fields required for posting), a catalog item `catalog:<type>`
//! (`ITEM`: of an element, not a group), report params `report:<code>`, a shared schema
//! `schema:<Name>` (`Amount`, `Document` …), error data `error:<KEY>` or a calculation rule
//! `calcRule:<code>` (the schema of its explanation, with the rule in `x-calcRule`). `$ref`s inside
//! point to `#/components/schemas/<Name>`, and those schemas are included. An unknown ref returns
//! 1004.

use serde_json::Value;

use crate::app::App;
use crate::error::Result;
use crate::platform::api::openrpc::caller::Sight;
use crate::platform::api::openrpc::discovery;
use crate::platform::api::openrpc::document;
use crate::platform::artifacts::{Artifact, OfCaller, Src};
use crate::usecase::ErrorCode;

use crate::platform::api::openrpc::bodies::Purpose;

crate::input! {
    #[derive(Debug)]
    pub struct ApiSchemaInput {
        "ref": ["trim", "required", "string", {"max_length": 200}],
        purpose: ["trim", {"one_of": Purpose}],
    }
}

pub struct ApiSchema;

impl Artifact for ApiSchema {
    const NAME: &'static str = "api.schema";
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Anonymous;
    const DESCRIPTION: &'static str = "Схема: тіло документа, елемент довідника, параметри звіту, форма ДПС, спільна схема або дані помилки";
    const DETAILS: &'static str = "Схема на вимогу: тіло документа doc:<type>, елемент довідника catalog:<type>, параметри звіту report:<code>, форма ДПС regform:<form>, рух регістра register:<code>, спільна схема schema:<Name>, дані помилки error:<KEY>, правило розрахунку calcRule:<code> (схема пояснення й правило в x-calcRule; які правила пояснюють документ — x-calcRules у doc:<type>); livr — правила LIVR параметрів.";
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("ref", "Посилання на схему"), ("purpose", "Призначення")];
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Scope = OfCaller;
    type Speed = crate::usecase::Fast;
    type Input = ApiSchemaInput;
    type Output = Value;

    fn build(&self, input: ApiSchemaInput, src: Src<'_>) -> Result<Value> {
        let doc = document(src.app());
        let purpose = input.purpose.map(|p| p.get().code());
        match super::caller(&src)? {
            None => discovery::schema(&doc, &input.r#ref, purpose),
            Some(caller) => Sight::new(&doc, caller).schema(&input.r#ref, purpose),
        }
    }

    fn fingerprint(&self, app: &App) -> Result<Option<Value>> {
        super::fingerprint(app)
    }

    fn result_schema() -> Option<Value> {
        Some(serde_json::json!({
            "type": "object",
            "required": ["apiHash"],
            "properties": {
                "apiHash": {"type": "string"},
                "accessHash": {"type": "string"},
                "actions": {"type": "array"},
                "ref": {"type": "string"},
                "title": {},
                "module": {},
                "schema": {"type": "object", "description": "JSON Schema draft-07"},
                "components": {"type": "object"},
                "related": {"type": "array"},
                "livr": {"type": "object", "description": "ref: livr — версія LIVR, назви правил і власні правила сервера (customRules)"},
                "deferredSchemas": {"type": "array", "items": {"type": "string"}, "description": "Схеми, на які посилаються компоненти відповіді, але яких у ній немає (велика модель метаданих): api.schema {ref: \"schema:<Name>\"}"},
            },
        }))
    }
}
