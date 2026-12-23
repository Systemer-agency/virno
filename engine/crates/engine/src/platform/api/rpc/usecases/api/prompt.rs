//! `api.prompt {transport}` returns a ready-made instruction for an LLM agent: what the system is,
//! the discovery ladder (`api.overview` → `api.guide`, the read-only recipes first, or `api.search`
//! → `api.method` → `api.schema`; never the whole `rpc.discover`), the conventions and the safety
//! rules. The text is generated from the API description of this build
//! (`crate::platform::api::openrpc::prompt`), not written by hand. `transport: "HTTP"` adds how to
//! call `POST {{url}}` with `Authorization: Bearer {{token}}` (the client fills in the two
//! placeholders); a way provided by a channel of the composition (`ApiCatalog::prompt_way`) adds
//! what the channel says about calling through it. A build names and accepts only the ways it has.

use crate::app::App;
use crate::error::{Error, FieldError, Result};
use crate::platform::api::openrpc::prompt::{self, Prompt, Transport};
use crate::platform::api::openrpc::{document, prompt_ways};
use crate::platform::artifacts::{Artifact, OfBuild};
use crate::usecase::result_schema_of;

crate::input! {
    #[derive(Debug)]
    pub struct ApiPromptInput {
        // The values are the ways of the build (`prompt::codes`): the document publishes them as
        // `one_of`, the use case checks them.
        transport: ["required", "string"],
    }
}

pub struct ApiPrompt;

/// The label of the `transport` param.
const LABEL: &str = "Спосіб підключення";

impl Artifact for ApiPrompt {
    const NAME: &'static str = "api.prompt";
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Anonymous;
    const DESCRIPTION: &'static str =
        "Інструкція для ШІ-агента: знайомство з API, домовленості, безпека, спосіб виклику";
    const DETAILS: &'static str = "Текст українською, згенерований з опису API цієї збірки: система (як в api.overview), сходинки знайомства (api.overview → api.guide або api.search → api.method → api.schema, без повного rpc.discover), рецепти, що лише читають, домовленості та правила безпеки (агент діє від імені людини, токен «лише читання», x-irreversible, помилка 1007). `HTTP` — текст з підстановками `{{url}}` і `{{token}}`, які заповнює клієнт; інші значення `transport` (якщо вони є в цій збірці) — способи каналів агентів, без підстановок.";
    const LABELS: &'static [(&'static str, &'static str)] = &[(prompt::PARAM, LABEL)];
    const SINCE: &'static str = crate::usecase::API_NEXT;
    type Scope = OfBuild;
    type Speed = crate::usecase::Fast;
    type Input = ApiPromptInput;
    type Output = Prompt;

    fn build(&self, input: ApiPromptInput, app: &App) -> Result<Prompt> {
        let doc = document(app);
        let ways = prompt_ways(app);
        let code = input.transport.as_str();
        let transport = Transport::parse(code, ways).ok_or_else(|| {
            // Rejects with the `one_of` error, as the document publishes the param.
            let codes = prompt::codes(ways);
            let mut e = FieldError::new(
                prompt::PARAM,
                format!(
                    "Поле «{LABEL}»: недопустиме значення «{code}» (допустимі: {})",
                    codes.join(", ")
                ),
            )
            .with_code("NOT_ALLOWED_VALUE");
            e.rule = Some("one_of".into());
            e.params = Some(serde_json::json!(codes));
            Error::Validation { messages: vec![e] }
        })?;
        Ok(prompt::prompt(&doc, transport))
    }

    fn result_schema() -> Option<serde_json::Value> {
        result_schema_of::<Prompt>()
    }

    fn fingerprint(&self, app: &App) -> Result<Option<serde_json::Value>> {
        super::fingerprint(app)
    }
}
