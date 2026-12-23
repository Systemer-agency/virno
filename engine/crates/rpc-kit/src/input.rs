//! The input of a method: the params of a call checked by LIVR rules, with all field errors at
//! once, each named by the label of its field.

use serde_json::{Map, Value, json};

use crate::field::FieldError;
use crate::messages::{FieldLabel, strip_indexes, translate};
use crate::rules::Inputs;

/// Why the params of a call are not an input of the method.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputError {
    /// The params are not an object of named fields (an array, a string, a number): a protocol
    /// error of JSON-RPC (−32602), [`InputError::NOT_OBJECT`].
    NotObject,
    /// Fields that failed their rules, all of them at once, in schema order (1001).
    Fields(Vec<FieldError>),
}

impl InputError {
    /// The text of [`InputError::NotObject`].
    pub const NOT_OBJECT: &'static str = "параметри мають бути об'єктом з іменованими полями";
}

/// `null` params are an empty object; anything but an object is [`InputError::NotObject`].
#[inline]
pub fn object_params(params: Value) -> Result<Value, InputError> {
    match params {
        Value::Null => Ok(Value::Object(Map::new())),
        v @ Value::Object(_) => Ok(v),
        Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            Err(InputError::NotObject)
        }
    }
}

/// What an input check knows: the input language of the service, the labels of the method's fields
/// for the messages and the service itself ([`InputCtx::host`]).
#[derive(Clone, Copy)]
pub struct InputCtx<'a> {
    inputs: &'a Inputs,
    labels: &'a [(&'static str, &'static str)],
    /// `Send + Sync`: the context lives across the awaits in a handler of an async service (the
    /// assistant), so the handler's future stays `Send`.
    host: Option<&'a (dyn std::any::Any + Send + Sync)>,
}

impl<'a> InputCtx<'a> {
    /// A context with the labels of the method's fields: `(path, label)` by path without list
    /// indexes (`"codes.kind"`) or by field name.
    #[inline]
    pub fn new(inputs: &'a Inputs, labels: &'a [(&'static str, &'static str)]) -> Self {
        InputCtx {
            inputs,
            labels,
            host: None,
        }
    }

    /// Adds the service `host` (the build of the program) to the context of an input check. The
    /// type of an object param whose check needs what the build declares (the modules' parts of the
    /// wizard draft) reads it with [`InputCtx::host`] ([`crate::ParsedObject::errors_in`]).
    #[inline]
    #[must_use]
    pub fn with_host(self, host: &'a (dyn std::any::Any + Send + Sync)) -> Self {
        InputCtx {
            host: Some(host),
            ..self
        }
    }

    /// The service the input is checked for, as type `H`; `None` if the check has no service (a
    /// test, a tool) or the service is of another type.
    #[inline]
    pub fn host<H: 'static>(&self) -> Option<&'a H> {
        self.host.and_then(|h| h.downcast_ref::<H>())
    }

    /// The input language of the service.
    #[inline]
    pub fn inputs(&self) -> &'a Inputs {
        self.inputs
    }

    /// A parameter's label for messages: the method's own label for the path (without list indexes,
    /// e.g. `codes.kind`) or for the field name, then the common labels of the service
    /// ([`Inputs::common_labels`]); `None` if unknown (the message then names the parameter).
    pub fn label(&self, path: &str) -> Option<String> {
        let plain = strip_indexes(path);
        let name = match plain.rsplit_once('.') {
            Some((_, name)) => name,
            None => plain.as_str(),
        };
        self.labels
            .iter()
            .find(|(p, _)| *p == plain)
            .or_else(|| self.labels.iter().find(|(p, _)| *p == name))
            .map(|(_, l)| (*l).to_string())
            .or_else(|| {
                self.inputs
                    .common_label
                    .and_then(|common| common(name))
                    .map(str::to_string)
            })
    }

    /// LIVR errors of `data` validated with `schema`: one Ukrainian message per invalid field,
    /// in the order of the schema, with paths like `goods[2].qty`.
    pub fn livr_error(&self, errors: &livr::Errors, schema: &Value, data: &Value) -> InputError {
        match errors {
            livr::Errors::Format => InputError::NotObject,
            livr::Errors::Fields(_) => InputError::Fields(self.field_errors(errors, schema, data)),
        }
    }

    /// LIVR errors as field messages labelled by [`InputCtx::label`]; an item of a list gets the
    /// row prefix «<label of the list>, рядок N».
    pub fn field_errors(
        &self,
        errors: &livr::Errors,
        schema: &Value,
        data: &Value,
    ) -> Vec<FieldError> {
        translate(self.inputs, errors, schema, data, &|path, list_row| {
            FieldLabel {
                label: self.label(path),
                row: list_row.map(|(list, index)| {
                    let list_label = match self.label(list) {
                        Some(label) => label,
                        None => format!("«{}»", strip_indexes(list)),
                    };
                    format!("{list_label}, рядок {}", index + 1)
                }),
                hint: None,
            }
        })
    }
}

/// The input of a method, checked from the params of a call (`{}` if the call had none).
///
/// Types declared with `livr::schema!` implement it; an input whose rules depend on the data
/// implements it by hand.
pub trait Input: Sized {
    /// Checks and cleans the params, reporting all field errors at once ([`InputCtx::livr_error`]).
    fn check(params: Value, ctx: &InputCtx<'_>) -> Result<Self, InputError>;

    /// The LIVR schema of the input as JSON, published by `rpc.discover`; `null` when the input
    /// has no fixed schema.
    fn schema() -> Value {
        Value::Null
    }
}

impl<T: livr::Schema> Input for T {
    fn check(params: Value, ctx: &InputCtx<'_>) -> Result<Self, InputError> {
        <T as livr::Schema>::validate(&params)
            .map_err(|errors| ctx.livr_error(&errors, &schema_of::<T>(), &params))
    }

    fn schema() -> Value {
        schema_of::<T>()
    }
}

/// The schema of a typed input as JSON.
pub fn schema_of<T: livr::Schema>() -> Value {
    // `livr::schema!` writes `SCHEMA` from the schema it compiled, so it parses; `livr` 0.2 gives
    // no parsed schema to take instead.
    // saturate: `livr::schema!` writes SCHEMA from the schema it compiled, so it always parses; the null schema describes no constraints
    serde_json::from_str(T::SCHEMA).unwrap_or(Value::Null)
}

/// The input of a method without params: anything the call sends is ignored.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NoInput;

impl Input for NoInput {
    fn check(_params: Value, _ctx: &InputCtx<'_>) -> Result<Self, InputError> {
        Ok(NoInput)
    }

    fn schema() -> Value {
        json!({})
    }
}

/// The params of a call as the input `I`: [`object_params`], then [`Input::check`].
pub fn check<I: Input>(params: Value, ctx: &InputCtx<'_>) -> Result<I, InputError> {
    I::check(object_params(params)?, ctx)
}

/// The code for a params key that is not a field of the input: the same as the program's
/// (`engine::platform::meta::unknown_keys::UNKNOWN_FIELD`).
pub const UNKNOWN_FIELD: &str = "UNKNOWN_FIELD";

/// The top-level keys of `params` that are not fields of the typed input `S`, as field errors in
/// the order of the params: «Невідоме поле «…»», [`UNKNOWN_FIELD`], and the pointer of the key as
/// one token (RFC 6901: `a.b` is `/a.b`, `a/b` is `/a~1b`). LIVR rules drop such a key silently, so
/// this step runs before them. Anything but an object has no keys.
pub fn unknown_fields<S: livr::Schema>(params: &Value) -> Vec<FieldError> {
    let Value::Object(map) = params else {
        return Vec::new();
    };
    map.keys()
        .filter(|key| !S::FIELDS.iter().any(|field| field.name() == key.as_str()))
        .map(|key| {
            let token = key.replace('~', "~0").replace('/', "~1");
            FieldError::new(key.clone(), format!("Невідоме поле «{key}»"))
                .with_code(UNKNOWN_FIELD)
                .with_pointer(format!("/{token}"))
        })
        .collect()
}

/// The params of a call as the typed input `S`, checked strictly: [`object_params`], then all field
/// errors at once, first the unknown top-level keys ([`unknown_fields`]), then the rules of the
/// schema ([`check`]).
pub fn check_strict<S: livr::Schema>(params: Value, ctx: &InputCtx<'_>) -> Result<S, InputError> {
    let params = object_params(params)?;
    let mut errors = unknown_fields::<S>(&params);
    match <S as Input>::check(params, ctx) {
        Ok(input) if errors.is_empty() => Ok(input),
        Ok(_) => Err(InputError::Fields(errors)),
        Err(InputError::Fields(fields)) => {
            errors.extend(fields);
            Err(InputError::Fields(errors))
        }
        Err(InputError::NotObject) => Err(InputError::NotObject),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic, reason = "tests")]

    use super::*;
    use crate::testing::INPUTS;

    livr::schema! {
        #[rule(even = crate::testing::even, output = crate::Valid<u64>)]
        #[derive(Debug)]
        pub struct EchoInput {
            org: ["required", "uuid"],
            count: "even",
            post: "boolean",
            rows: {"list_of_objects": {
                qty: ["required", "integer"],
                kind: {"one_of": ["GOODS", "SERVICE"]},
            }},
        }
    }

    const LABELS: &[(&str, &str)] = &[("rows", "Рядки"), ("rows.kind", "Вид рядка")];

    fn ctx() -> InputCtx<'static> {
        InputCtx::new(&INPUTS, LABELS)
    }

    #[test]
    fn a_valid_input_is_typed() {
        let input: EchoInput = check(
            json!({"org": "0190a0f0-1234-7abc-8def-0123456789ab", "count": "4", "post": "1",
                   "rows": [{"qty": 2}], "extra": 1}),
            &ctx(),
        )
        .unwrap();
        assert_eq!(*input.count.unwrap(), 4);
        assert_eq!(input.post, Some(true));
        assert_eq!(input.rows.map(|r| r.len()), Some(1));
        // Null params are an empty object.
        let err = check::<EchoInput>(Value::Null, &ctx()).unwrap_err();
        let InputError::Fields(errors) = err else {
            panic!("{err:?}");
        };
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].message, "Не заповнено поле «Організація»");
    }

    #[test]
    fn every_field_error_is_reported_at_once() {
        let err = check::<EchoInput>(
            json!({"count": 3, "post": "так", "rows": [{"qty": "2"}, {"kind": "x"}]}),
            &ctx(),
        )
        .unwrap_err();
        let InputError::Fields(errors) = err else {
            panic!("{err:?}");
        };
        let fields: Vec<(&str, &str)> = errors
            .iter()
            .map(|e| (e.field.as_str(), e.message.as_str()))
            .collect();
        assert_eq!(
            fields,
            vec![
                ("org", "Не заповнено поле «Організація»"),
                ("count", "Параметр «count»: непарне число 3"),
                (
                    "post",
                    "Поле «Провести»: очікується так/ні (true або false)"
                ),
                (
                    "rows[1].qty",
                    "Рядки, рядок 2: не заповнено поле «Кількість»"
                ),
                (
                    "rows[1].kind",
                    "Рядки, рядок 2: поле «Вид рядка»: недопустиме значення «x» (допустимі: GOODS, SERVICE)"
                ),
            ]
        );
    }

    #[test]
    fn params_must_be_an_object() {
        assert_eq!(
            check::<EchoInput>(json!([1]), &ctx()).unwrap_err(),
            InputError::NotObject
        );
        assert_eq!(
            check::<NoInput>(json!("x"), &ctx()).unwrap_err(),
            InputError::NotObject
        );
        assert_eq!(check::<NoInput>(json!({"a": 1}), &ctx()), Ok(NoInput));
        assert_eq!(NoInput::schema(), json!({}));
        assert_eq!(EchoInput::schema()["org"], json!(["required", "uuid"]));
    }

    /// A key that is not a field of the input is reported with the other errors, before them, with
    /// its code and the pointer of the key as one token; the plain check drops it.
    #[test]
    fn a_strict_check_names_every_unknown_key_first() {
        let params = json!({"count": 3, "owner": "boris", "a.b": 1, "x/y": 2,
                            "org": "0190a0f0-1234-7abc-8def-0123456789ab"});
        let err = check_strict::<EchoInput>(params.clone(), &ctx()).unwrap_err();
        let InputError::Fields(errors) = err else {
            panic!("{err:?}");
        };
        assert_eq!(errors.len(), 4, "{errors:?}");
        assert_eq!(errors[3].field, "count", "the rules after the unknown keys");
        assert_eq!(errors[3].message, "Параметр «count»: непарне число 3");
        let got: Vec<(&str, &str, Option<&str>, Option<&str>)> = errors
            .iter()
            .take(3)
            .map(|e| {
                (
                    e.field.as_str(),
                    e.message.as_str(),
                    e.code.as_deref(),
                    e.pointer.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            got,
            vec![
                (
                    "owner",
                    "Невідоме поле «owner»",
                    Some(UNKNOWN_FIELD),
                    Some("/owner")
                ),
                (
                    "a.b",
                    "Невідоме поле «a.b»",
                    Some(UNKNOWN_FIELD),
                    Some("/a.b")
                ),
                (
                    "x/y",
                    "Невідоме поле «x/y»",
                    Some(UNKNOWN_FIELD),
                    Some("/x~1y")
                ),
            ]
        );
        // Only unknown keys: still rejected; no unknown keys: the input, as the plain check returns
        // it.
        let only = json!({"org": "0190a0f0-1234-7abc-8def-0123456789ab", "extra": 1});
        assert!(matches!(
            check_strict::<EchoInput>(only.clone(), &ctx()),
            Err(InputError::Fields(e)) if e.len() == 1 && e[0].field == "extra"
        ));
        assert!(check::<EchoInput>(only, &ctx()).is_ok());
        let clean = json!({"org": "0190a0f0-1234-7abc-8def-0123456789ab", "count": "4"});
        assert_eq!(
            *check_strict::<EchoInput>(clean, &ctx())
                .unwrap()
                .count
                .unwrap(),
            4
        );
        // Null params are an empty object; anything else is no object.
        assert!(matches!(
            check_strict::<EchoInput>(Value::Null, &ctx()),
            Err(InputError::Fields(e)) if e.len() == 1 && e[0].field == "org"
        ));
        assert_eq!(
            check_strict::<EchoInput>(json!([1]), &ctx()).unwrap_err(),
            InputError::NotObject
        );
        assert!(unknown_fields::<EchoInput>(&json!("x")).is_empty());
    }

    /// The labels: the method's by path, then by name, then the common ones of the service, else
    /// none; a list without a label is named by its path.
    #[test]
    fn labels_of_paths() {
        let c = ctx();
        assert_eq!(c.label("rows[3].kind").as_deref(), Some("Вид рядка"));
        assert_eq!(c.label("rows").as_deref(), Some("Рядки"));
        assert_eq!(c.label("x.org").as_deref(), Some("Організація"));
        assert_eq!(c.label("zeta"), None);
        let none = InputCtx::new(&INPUTS, &[]);
        let schema = json!({"items": {"list_of": "integer"}});
        let data = json!({"items": [1, "a"]});
        let errors = livr::Validator::builder(&schema)
            .build()
            .unwrap()
            .validate(&data)
            .unwrap_err();
        assert_eq!(
            none.field_errors(&errors, &schema, &data)[0].message,
            "«items», рядок 2: параметр «items[1]»: очікується ціле число"
        );
        // A service without common labels names the parameter.
        let bare = Inputs::new(&[]);
        assert_eq!(InputCtx::new(&bare, &[]).label("org"), None);
    }
}
