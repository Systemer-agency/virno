//! A test service for the kit: three custom rules, a refinement and common labels.

use livr::util::is_no_value;
use livr::{CompileCtx, Ctx, Outcome, Rule, SchemaError, Value, rule_fn};

use crate::messages::Problem;
use crate::rules::{CodeText, CustomRule, Inputs, RuleInfo, RuleSchema};

/// The number of [`INPUTS`] rules, including the LIVR 2.5 ones.
pub const OWN_AND_LIVR_25: usize = 3 + crate::rules::LIVR_25_RULES.len();

/// `even`: an even whole number (a number or a string), output as a canonical string.
pub fn even(_args: &[Value], _ctx: &mut CompileCtx<'_>) -> Result<impl Rule + use<>, SchemaError> {
    Ok(rule_fn(|value: &Value, _ctx: &Ctx<'_>| {
        if is_no_value(value) {
            return Outcome::Valid;
        }
        let text = match value {
            Value::String(s) => s.clone(),
            other @ (Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::Array(_)
            | Value::Object(_)) => other.to_string(),
        };
        match text.parse::<u64>() {
            Ok(n) if n % 2 == 0 => Outcome::Value(Value::String(n.to_string())),
            Ok(_) | Err(_) => Outcome::code("NOT_EVEN"),
        }
    }))
}

/// `code`: three Latin letters.
fn code(_args: &[Value], _ctx: &mut CompileCtx<'_>) -> Result<impl Rule + use<>, SchemaError> {
    Ok(rule_fn(|value: &Value, _ctx: &Ctx<'_>| match value {
        v if is_no_value(v) => Outcome::Valid,
        Value::String(s) if s.len() == 3 && s.bytes().all(|b| b.is_ascii_alphabetic()) => {
            Outcome::Valid
        }
        Value::Null
        | Value::Bool(_)
        | Value::Number(_)
        | Value::String(_)
        | Value::Array(_)
        | Value::Object(_) => Outcome::code("WRONG_CODE"),
    }))
}

/// `tag`: a word of Latin letters, with its own code.
fn tag(_args: &[Value], _ctx: &mut CompileCtx<'_>) -> Result<impl Rule + use<>, SchemaError> {
    Ok(rule_fn(|value: &Value, _ctx: &Ctx<'_>| match value {
        v if is_no_value(v) => Outcome::Valid,
        Value::String(s) if s.bytes().all(|b| b.is_ascii_alphabetic()) => Outcome::Valid,
        Value::Null
        | Value::Bool(_)
        | Value::Number(_)
        | Value::String(_)
        | Value::Array(_)
        | Value::Object(_) => Outcome::code("WRONG_TAG"),
    }))
}

const RULES: &[CustomRule] = &[
    CustomRule {
        info: RuleInfo::own("even", "Парне ціле число", &["NOT_EVEN"]),
        check: |args, ctx| Ok(Box::new(even(args, ctx)?)),
        texts: &[&CodeText {
            code: "NOT_EVEN",
            text: |p| format!("непарне число {}", p.value_text()),
        }],
        schema: RuleSchema::Component(
            "Even",
            || serde_json::json!({"type": "string", "pattern": "^[0-9]*[02468]$"}),
        ),
    },
    CustomRule {
        info: RuleInfo::own("code", "Код з трьох латинських літер", &["WRONG_CODE"]),
        check: |args, ctx| Ok(Box::new(code(args, ctx)?)),
        texts: &[&CodeText {
            code: "WRONG_CODE",
            text: |p| format!("код «{}» має бути з 3 латинських літер", p.value_text()),
        }],
        schema: RuleSchema::Passthrough,
    },
    CustomRule {
        info: RuleInfo::own("tag", "Слово латинськими літерами", &["WRONG_TAG"]),
        check: |args, ctx| Ok(Box::new(tag(args, ctx)?)),
        texts: &[&CodeText {
            code: "WRONG_TAG",
            text: |_| "некоректний тег".into(),
        }],
        schema: RuleSchema::Passthrough,
    },
];

/// The pattern for a code of three capital letters.
const CODE_PATTERN: &str = "^[A-Z]{3}$";

/// For `like` with [`CODE_PATTERN`], the message says what a code looks like.
fn refine(p: &Problem<'_>) -> Option<String> {
    match p.code() {
        "WRONG_FORMAT"
            if p.rule(&["like"])
                .is_some_and(|(_, args)| args.as_str() == Some(CODE_PATTERN)) =>
        {
            Some("очікується код з трьох великих літер".into())
        }
        _ => None,
    }
}

/// The common labels of the tests.
fn common(name: &str) -> Option<&'static str> {
    Some(match name {
        "org" => "Організація",
        "from" => "Початок періоду",
        "to" => "Кінець періоду",
        "id" => "Ідентифікатор",
        "doc" => "Документ",
        "code" => "Код",
        "name" => "Найменування",
        "amount" => "Сума",
        "qty" => "Кількість",
        "limit" => "Кількість рядків",
        "post" => "Провести",
        "bankAccount" => "Банківський рахунок",
        "codes" => "Коди",
        "kind" => "Вид",
        "status" => "Стан",
        _ => return None,
    })
}

/// The label for a path, taken from its last segment.
pub fn label_of(path: &str) -> Option<String> {
    let name = match path.rsplit_once('.') {
        Some((_, name)) => name,
        None => path,
    };
    common(name).map(str::to_string)
}

/// The input language of the tests.
pub const INPUTS: Inputs = Inputs::new(RULES).refine(refine).common_labels(common);

/// A service for the tests of descriptions, the registry and the proof of access: its extension
/// says whether a method is public, its handler echoes the params, and only [`service::check`]
/// makes its key.
pub mod service {
    use serde_json::{Value, json};

    use crate::describe::{Audience, Paging, Stability, Workflow};
    use crate::method::{Checked, Declared, Described, Host, Method};

    /// The service.
    pub struct Service;

    /// What the service adds: whether a method needs no actor.
    #[derive(Debug, Clone, PartialEq)]
    pub struct Ext {
        pub public: bool,
    }

    impl Host for Service {
        type Ext = Ext;
        type Handler = fn(&Value) -> Value;
        type Actor<'m> = &'m str;
        type Key<'m> = Key<'m>;
        type Ctx<'c> = ();
        type Out = Value;

        fn invoke(handler: &Self::Handler, _ctx: &mut (), params: Value) -> Value {
            handler(&params)
        }
    }

    /// The key of the service: its fields are private, and only [`check`] makes it.
    pub struct Key<'m> {
        method: &'m Method<Service>,
        actor: &'m str,
        params: Value,
    }

    impl<'m> Checked<'m, Service> for Key<'m> {
        fn into_parts(self) -> (&'m Method<Service>, &'m str, Value) {
            (self.method, self.actor, self.params)
        }
    }

    /// The access check of the service: a public method for anybody, another one for a named
    /// actor.
    pub fn check<'m>(
        method: &'m Method<Service>,
        actor: &'m str,
        params: Value,
    ) -> Option<Key<'m>> {
        (method.ext().public || !actor.is_empty()).then_some(Key {
            method,
            actor,
            params,
        })
    }

    /// The handler of [`Echo`].
    pub fn echo(params: &Value) -> Value {
        params.clone()
    }

    /// [`echo`] as the handler of the service.
    pub const ECHO: fn(&Value) -> Value = echo;

    /// `test.echo {text}`.
    pub struct Echo;

    impl Described for Echo {
        type Ext = Ext;
        type Error = Declared;
        const NAME: &'static str = "test.echo";
        const DESCRIPTION: &'static str = "Повертає параметри";
        const DETAILS: &'static str = "";
        const LABELS: &'static [(&'static str, &'static str)] = &[("text", "Текст")];
        const HINTS: &'static [(&'static str, &'static str)] = &[];
        const AUDIENCE: Audience = Audience::Public;
        const STABILITY: Stability = Stability::Stable;
        const SINCE: &'static str = "1.0.0";
        const WORKFLOW: Workflow = Workflow::NONE;
        const PAGING: Option<Paging> = None;
        const TITLE: Option<&'static str> = None;
        const ERRORS: &'static [Declared] = &[Declared::refused("TOO_LOUD")];

        fn input() -> Value {
            json!({"text": ["required", "string"]})
        }

        fn objects() -> &'static [crate::ObjectParam] {
            &[]
        }

        fn result() -> Option<Value> {
            Some(json!({"type": "object"}))
        }

        fn ext() -> Ext {
            Ext { public: false }
        }
    }
}
