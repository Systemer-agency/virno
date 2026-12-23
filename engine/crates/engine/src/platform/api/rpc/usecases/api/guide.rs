//! `api.guide {topic?}` returns recipes: without a topic, the list; with one, its steps (the
//! methods in order with payload templates, what to save from each result and what to expect). An
//! accounting scenario proves every recipe, and a test runs it against a demo database. `readOnly`
//! says whether every step only reads (`x-effect: NONE`) and is computed from the build's methods.
//! An unknown topic returns 1004 with the nearest topics.

use serde_json::Value;

use crate::app::App;
use crate::error::Result;
use crate::platform::api::openrpc::caller::Sight;
use crate::platform::api::openrpc::discovery;
use crate::platform::api::openrpc::document;
use crate::platform::artifacts::{Artifact, OfCaller, Src};
use crate::usecase::ErrorCode;

crate::input! {
    #[derive(Debug)]
    pub struct ApiGuideInput {
        topic: ["trim", "string", {"max_length": 200}],
    }
}

pub struct ApiGuide;

impl Artifact for ApiGuide {
    const NAME: &'static str = "api.guide";
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Anonymous;
    const DESCRIPTION: &'static str =
        "Рецепти типових завдань: перелік або кроки з викликами й шаблонами параметрів";
    const LABELS: &'static [(&'static str, &'static str)] = &[("topic", "Рецепт")];
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Scope = OfCaller;
    type Speed = crate::usecase::Fast;
    type Input = ApiGuideInput;
    type Output = Value;

    fn build(&self, input: ApiGuideInput, src: Src<'_>) -> Result<Value> {
        let doc = document(src.app());
        let topic = input.topic.as_deref().filter(|t| !t.is_empty());
        match super::caller(&src)? {
            None => discovery::guide(&doc, topic),
            Some(caller) => Sight::new(&doc, caller).guide(topic),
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
                "items": {"type": "array", "description": "Без topic: рецепти {topic, label, module, steps, readOnly}; readOnly: true — кожен крок лише читає (x-effect NONE), рецепт виконує токен READ"},
                "available": {"const": false},
                "reason": {"type": "string"},
                "guide": {"type": "object", "description": "З topic: {topic, label, module, summary, demo, proof, norms, notes, steps: [{title, call, params, save, expect, note}]}"},
                "readOnly": {"type": "boolean", "description": "З topic: рецепт лише читає — обчислено з x-effect методів його кроків"},
                "templates": {"type": "string"},
                "next": {"type": "string"},
            },
        }))
    }
}
