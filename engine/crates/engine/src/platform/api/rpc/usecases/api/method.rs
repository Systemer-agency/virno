//! `api.method {name}` returns one method: its Method Object from the OpenRPC document (params,
//! result, errors, `x-*`), the components it references, what to do on each error and the methods
//! of the same entity. An unknown name returns 1004 with the nearest names.

use serde_json::Value;

use crate::app::App;
use crate::error::Result;
use crate::platform::api::openrpc::caller::Sight;
use crate::platform::api::openrpc::discovery;
use crate::platform::api::openrpc::document;
use crate::platform::artifacts::{Artifact, OfCaller, Src};
use crate::usecase::ErrorCode;
use kernel::count::page_bound;

crate::input! {
    #[derive(Debug)]
    pub struct ApiMethodInput {
        name: ["trim", "required", "string", {"max_length": 200}],
        exampleFrom: ["integer", {"min_number": 0}, {"max_number": 1000}],
    }
}

pub struct ApiMethod;

impl Artifact for ApiMethod {
    const NAME: &'static str = "api.method";
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Anonymous;
    const DESCRIPTION: &'static str =
        "Повний опис методу: параметри, результат, помилки з підказками, пов'язані методи";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("name", "Назва методу"),
        ("exampleFrom", "Приклади з номера"),
    ];
    const HINTS: &'static [(&'static str, &'static str)] = &[(
        "exampleFrom",
        "Номер першого прикладу у відповіді (успішні, потім помилки, з 0): решту прикладів, які не вмістилися в бюджет відповіді, дає виклик з examplesOmitted.next. Без exampleFrom відповідь великого методу може не мати жодного прикладу — тоді вони лише за exampleFrom (examplesOmitted.next)",
    )];
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Scope = OfCaller;
    type Speed = crate::usecase::Fast;
    type Input = ApiMethodInput;
    type Output = Value;

    fn build(&self, input: ApiMethodInput, src: Src<'_>) -> Result<Value> {
        let doc = document(src.app());
        let from = input.example_from.map(page_bound);
        match super::caller(&src)? {
            None => discovery::method_from(&doc, &input.name, from),
            Some(caller) => Sight::new(&doc, caller).method(&input.name, from),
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
                "method": {"type": "object", "description": "Method Object (OpenRPC 1.4.1)"},
                "available": {"type": "boolean"},
                "reason": {"type": "string"},
                "need": {"type": "object"},
                "objects": {"type": "array", "items": {"type": "string"}},
                "cases": {"type": "array"},
                "components": {"type": "object", "properties": {"schemas": {"type": "object"}, "errors": {"type": "object"}, "tags": {"type": "object"}}},
                "errorHints": {"type": "object"},
                "related": {"type": "array"},
                "deferredSchemas": {"type": "array", "items": {"type": "string"}, "description": "Схеми, на які посилаються компоненти відповіді, але яких у ній немає (велика модель метаданих): api.schema {ref: \"schema:<Name>\"}"},
                "schemaRefs": {"type": "array", "items": {"type": "string"}, "description": "Усі схеми, на які посилається відповідь, але яких немає в components: готові значення для api.schema {ref} (catalog:<type>, doc:<type>, schema:<Name>)"},
                "examplesOmitted": {"type": "object", "description": "Приклади, що не вмістилися в бюджет відповіді: скільки і виклик, що дає решту",
                    "required": ["examples", "errorExamples", "next"],
                    "properties": {"examples": {"type": "integer"}, "errorExamples": {"type": "integer"}, "next": {"type": "string"}}},
            },
        }))
    }
}
