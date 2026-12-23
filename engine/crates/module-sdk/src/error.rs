//! The error type of the contract: the host returns it when it rejects a call, and a module's
//! handler returns it too. It is plain data (`Serialize + Deserialize`), so it can cross a
//! serialization boundary unchanged. The host translates it to a core error on the wire (the kind
//! determines the JSON-RPC code). The message is for the user, in Ukrainian.

use serde::{Deserialize, Serialize};

/// The kind of error, which determines the error code on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SdkErrorKind {
    /// The input of a call is invalid; [`SdkError::fields`] names the fields.
    Invalid,
    /// The user has no right to do this.
    Forbidden,
    /// The requested object does not exist.
    NotFound,
    /// The call is refused by a rule of the core (a closed period, a document already posted, …).
    Refused,
    /// A defect of the module or of the host: the message names it for the developer.
    Internal,
}

/// An error of a field of the input: its path (`params.period.from`) and the message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct FieldError {
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SdkError {
    pub kind: SdkErrorKind,
    /// The message for the user, in Ukrainian.
    pub message: String,
    /// All field errors together ([`SdkErrorKind::Invalid`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<FieldError>,
}

impl SdkError {
    pub fn new(kind: SdkErrorKind, message: impl Into<String>) -> Self {
        SdkError {
            kind,
            message: message.into(),
            fields: Vec::new(),
        }
    }

    /// Invalid input, with all field errors.
    pub fn invalid(fields: Vec<FieldError>) -> Self {
        SdkError {
            kind: SdkErrorKind::Invalid,
            message: "Некоректні параметри".to_string(),
            fields,
        }
    }

    /// A defect in the module or in the host.
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(SdkErrorKind::Internal, message)
    }
}

impl std::fmt::Display for SdkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)?;
        for e in &self.fields {
            write!(f, "; {}: {}", e.path, e.message)?;
        }
        Ok(())
    }
}

impl std::error::Error for SdkError {}

impl From<serde_json::Error> for SdkError {
    /// A value that does not read as the type the module expects: a defect of the module or of
    /// the contract, not of the user.
    fn from(e: serde_json::Error) -> Self {
        SdkError::internal(format!("дані не відповідають контракту module-sdk: {e}"))
    }
}
