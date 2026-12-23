//! `api.module {code, detail?}` returns a module (`vat`), an area or a namespace (`doc`, `closing`;
//! `ns.<code>` for the namespace alone): its methods one line each, its namespaces and its model
//! (document and catalog types, reports, registers, regulated reports, processors, the menu
//! sections where a user finds it). `detail: FULL` adds the Method Objects with the components they
//! reference or, for a module over the budget (the engine), says `fullByNamespace`. An unknown code
//! returns 1004 with the nearest codes.

use serde_json::Value;

use crate::app::App;
use crate::error::Result;
use crate::platform::api::openrpc::caller::Sight;
use crate::platform::api::openrpc::discovery;
use crate::platform::api::openrpc::document;
use crate::platform::artifacts::{Artifact, OfCaller, Src};
use crate::usecase::ErrorCode;

/// How much of a module `api.module` returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
enum Detail {
    /// The methods one line each, the namespaces and the model.
    #[value(code = "SUMMARY")]
    Summary,
    /// The full descriptions of the methods and the components.
    #[value(code = "FULL")]
    Full,
}

use crate::codes::CodeEnum;
use crate::platform::api::openrpc::discovery::ModuleKind;
use crate::usecase::MethodKind;

crate::input! {
    #[derive(Debug)]
    pub struct ApiModuleInput {
        code: ["trim", "required", "string", {"max_length": 200}],
        detail: ["trim", {"default": "SUMMARY"}, {"one_of": Detail}],
    }
}

pub struct ApiModule;

impl Artifact for ApiModule {
    const NAME: &'static str = "api.module";
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Anonymous;
    const DESCRIPTION: &'static str =
        "Модуль, область або простір методів: методи одним рядком, простори, модель даних";
    const DETAILS: &'static str = "Модуль, область модуля або простір методів: методи одним рядком, простори й модель даних; detail: FULL — повні описи методів. Модель: типи документів і довідників, звіти, регістри, форми ДПС, обробки (method — метод, який вона виконує), розділи меню, де модуль бачить людина, і налаштування програми з описом і типовим значенням (чим керуються пошук і нагадування модуля; поточні значення — settings.list). Код модуля дає методи модуля (стільки, скільки в api.overview.modules[].methods); простір іншого власника з тим самим кодом — alsoNamespace; ns.<код> — завжди лише простір.";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        (
            "code",
            "Код модуля, області або простору (ns.<код> — лише простір)",
        ),
        ("detail", "Докладність"),
    ];
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Scope = OfCaller;
    type Speed = crate::usecase::Fast;
    type Input = ApiModuleInput;
    type Output = Value;

    fn build(&self, input: ApiModuleInput, src: Src<'_>) -> Result<Value> {
        let doc = document(src.app());
        let full = input.detail.get() == Detail::Full;
        match super::caller(&src)? {
            None => discovery::module(&doc, &input.code, full),
            Some(caller) => Sight::new(&doc, caller).module(&input.code, full),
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
                "available": {"const": false},
                "reason": {"type": "string"},
                "code": {"type": "string"},
                "kind": {"enum": <ModuleKind as CodeEnum>::CODES},
                "label": {"type": "string"},
                "summary": {"type": "string"},
                "methods": {"type": "array", "items": {"type": "object", "required": ["name", "summary", "kind"],
                    "properties": {"name": {"type": "string"}, "summary": {"type": "string"},
                                   "kind": {"enum": <MethodKind as CodeEnum>::CODES, "description": "x-kind методу"},
                                   "effect": {"type": "string", "description": "x-effect методу, що записує дані (COMMAND, JOB); у QUERY — NONE, в ADMIN — ADMIN"},
                                   "confirm": {"const": true, "description": "x-confirmText: спершу спитайте людину"},
                                   "irreversible": {"const": true, "description": "x-irreversible: дію звичайним шляхом не відкотити"}}}},
                "refusals": {"type": "object", "description": "Недоступні методи за причинами: {ключ: {reason, need, methods}}"},
                "namespaces": {"type": "array", "description": "Простори методів модуля (якщо їх кілька): api.module {code} кожного",
                    "items": {"type": "object", "required": ["code", "label", "methods"],
                        "properties": {"code": {"type": "string"}, "label": {"type": "string"}, "methods": {"type": "integer"},
                                       "level": {"type": "string", "description": "Простір має власний рівень опису: його методи — лише в api.module {code: <level>} (ns.<код>), не в methods модуля"}}}},
                "alsoNamespace": {"type": "object", "description": "Простір іншого власника з тим самим кодом (closing.* ядра поруч із модулем closing): його методи — api.module {code: \"ns.<code>\"}",
                    "required": ["code", "label", "module", "methods"],
                    "properties": {"code": {"type": "string"}, "label": {"type": "string"}, "module": {"type": "string"}, "methods": {"type": "integer"}}},
                "clientMethods": {"type": "array", "items": {"type": "string"}, "description": "Службові методи інтерфейсу (x-audience CLIENT) модуля: опис — api.method"},
                "model": {"type": "object", "description": "documentTypes, catalogTypes, reports, registers, regforms, processors (обробки: code, label, section, method), sections (розділи меню: code, label), settings (налаштування програми: code, label, description, unit, default, min, max, choices, level; поточні значення — settings.list)"},
                "guides": {"type": "array", "items": {"type": "object", "required": ["topic", "label", "readOnly"],
                    "properties": {"topic": {"type": "string"}, "label": {"type": "string"}, "readOnly": {"type": "boolean", "description": "Кожен крок рецепта лише читає (x-effect NONE)"},
                                   "available": {"const": false}}}},
                "next": {"type": "string"},
                "openrpc": {"type": "object", "description": "detail: FULL — методи й компоненти"},
                "fullByNamespace": {"type": "boolean", "description": "detail: FULL модуля, більшого за бюджет: повні описи — api.module {code: <простір>, detail: FULL}"},
            },
        }))
    }
}
