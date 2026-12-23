//! A param whose values are the codes of one list: the input declares `{"one_of": DocStatus}`, the
//! codes come from the enum ([`CodeEnum::CODES`]) and the handler gets the enum value ([`OneOf`]),
//! never a string it has to match again.
//!
//! ```ignore
//! engine::input! {
//!     pub struct ListInput {
//!         status: {"one_of": DocStatus},
//!         kinds: {"list_of": ["required", {"one_of": LinkKind}]},
//!     }
//! }
//! // input.status: Option<OneOf<DocStatus>>, *status — the DocStatus
//! ```
//!
//! `input!` checks such a field with the rule `code_of_<list>` ([`code_of`]): the built-in `one_of`
//! of the codes (its error codes and texts), with the typed value as the output. What the method
//! publishes turns it back into `{"one_of": [<codes>]}` ([`rpc_kit::with_codes`]), so the client
//! and an agent see standard LIVR. A rule built at run time (the rules of a metadata processor or
//! of a document form) writes [`one_of`], which also gives the codes of the enum.

use std::fmt;
use std::ops::Deref;

use livr::{CompileCtx, ConvertError, Ctx, FromLivr, FromLivrRef, Registry, Rule, SchemaError};
use livr::{Value, rule_fn};
use serde::{Serialize, Serializer};

use crate::codes::CodeEnum;

pub use rpc_kit::CodeRule;

/// The value of a param `{"one_of": T}`: a code from the list `T` that passed the rule, as a value
/// of the enum. It dereferences to that value (`*input.status` is the `DocStatus`) and serializes
/// as its code. Only the `livr` conversion can create one.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct OneOf<T>(T);

impl<T: Copy> OneOf<T> {
    /// The value of the enum.
    pub fn get(self) -> T {
        self.0
    }
}

impl<T> Deref for OneOf<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T: fmt::Debug> fmt::Debug for OneOf<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl<T: CodeEnum> Serialize for OneOf<T> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.0.code())
    }
}

impl<T: CodeEnum> FromLivrRef for OneOf<T> {
    fn from_livr_ref(value: &Value) -> Result<Self, ConvertError> {
        // The rule has passed only a code of the list: anything else is a defect of the rule, which
        // `livr` reports as a conversion error of the field.
        value
            .as_str()
            .and_then(T::parse)
            .map(OneOf)
            .ok_or_else(|| ConvertError::new("a code of the list"))
    }
}

impl<T: CodeEnum> FromLivr for OneOf<T> {
    fn from_livr(value: Value) -> Result<Self, ConvertError> {
        Self::from_livr_ref(&value)
    }
}

/// The `input!` rule `code_of_<list>` for `{"one_of": T}`: the built-in `one_of` over
/// [`CodeEnum::CODES`]. It has the same checks and error codes (`NOT_ALLOWED_VALUE`) and also skips
/// an empty value. It takes no arguments.
pub fn code_of<T: CodeEnum>(
    args: &[Value],
    _ctx: &mut CompileCtx<'_>,
) -> Result<impl Rule + use<T>, SchemaError> {
    if !args.is_empty() {
        return Err(SchemaError::new(
            "the rule of a list of codes takes no arguments: `{\"one_of\": Enum}`",
        ));
    }
    let chain = CompileCtx::new(Registry::builtin()).compile_field(&one_of::<T>())?;
    Ok(rule_fn(move |value: &Value, ctx: &Ctx<'_>| {
        chain.check(value, ctx)
    }))
}

/// `{"one_of": [<codes of T>]}`: the rule of a param of the list `T` in a schema built at run time
/// (a literal list of codes in a `one_of` is the violation `literal-codes`).
pub fn one_of<T: CodeEnum>() -> Value {
    serde_json::json!({ "one_of": T::CODES })
}

/// The `enum` of a JSON Schema of a value of the list `T` or `null`: the codes of `T`, then `null`
/// (`{"type": ["string", "null"], "enum": codes_or_null::<Side>()}`).
pub fn codes_or_null<T: CodeEnum>() -> Value {
    Value::Array(
        T::CODES
            .iter()
            .map(|c| Value::String((*c).to_string()))
            .chain([Value::Null])
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;
    use crate::document::DocStatus;
    use serde_json::json;

    crate::input! {
        #[derive(Debug)]
        pub struct ByStatus {
            status: ["required", {"one_of": DocStatus}],
            other: {"one_of": DocStatus},
            many: {"list_of": ["required", {"one_of": DocStatus}]},
        }
    }

    #[test]
    fn a_param_of_a_list_is_the_value_of_its_enum() {
        let input = ByStatus::validate(&json!({"status": "POSTED", "many": ["DRAFT"]})).unwrap();
        assert_eq!(*input.status, DocStatus::Posted);
        assert_eq!(input.other, None);
        assert_eq!(
            input
                .many
                .unwrap()
                .iter()
                .map(|c| c.get())
                .collect::<Vec<_>>(),
            vec![DocStatus::Draft]
        );
    }

    #[test]
    fn a_code_off_the_list_is_the_error_of_one_of() {
        let errors = ByStatus::validate(&json!({"status": "SENT"})).unwrap_err();
        let livr::Errors::Fields(fields) = errors else {
            panic!("field errors expected")
        };
        assert_eq!(fields["status"].as_code(), Some("NOT_ALLOWED_VALUE"));
    }

    #[test]
    fn the_published_schema_says_the_codes_of_the_enum() {
        let schema = <ByStatus as crate::usecase::Validate>::schema();
        assert_eq!(
            schema["status"],
            json!(["required", {"one_of": DocStatus::CODES}])
        );
        assert_eq!(schema["other"], json!({"one_of": DocStatus::CODES}));
        assert_eq!(
            schema["many"],
            json!({"list_of": ["required", {"one_of": DocStatus::CODES}]})
        );
    }
}
