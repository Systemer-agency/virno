//! Translates errors between the core and the contract. When the host rejects a call, the module's
//! handler gets an [`SdkError`] of the matching kind. When a handler returns an error, the client
//! gets a core error; if the handler passed on a rejection from the host, it is the original core
//! error ([`Origins`]), so error 1007 for a missing right keeps its data.

use engine::error::Error;
use module_sdk::SdkError;
use module_sdk::error::{FieldError, SdkErrorKind};

/// Converts a core error to a contract error.
pub fn to_sdk(e: &Error) -> SdkError {
    let kind = match e {
        Error::Validation { messages } => {
            return SdkError {
                kind: SdkErrorKind::Invalid,
                message: e.to_string(),
                fields: messages
                    .iter()
                    .map(|m| FieldError {
                        path: m.field.clone(),
                        message: m.message.clone(),
                    })
                    .collect(),
            };
        }
        Error::InvalidParams(_) => SdkErrorKind::Invalid,
        Error::Auth { .. } => SdkErrorKind::Forbidden,
        Error::NotFound { .. } => SdkErrorKind::NotFound,
        Error::PeriodLocked { .. }
        | Error::InsufficientStock { .. }
        | Error::Conflict { .. }
        | Error::Business(_)
        | Error::Refused { .. }
        // Stored data the core cannot read: a refusal naming the field (ZR-D), not a fault.
        | Error::Damaged { .. }
        | Error::Busy { .. } => SdkErrorKind::Refused,
        Error::MethodNotFound(_)
        | Error::Internal(_)
        | Error::Fatal(_)
        | Error::Integrity { .. } => SdkErrorKind::Internal,
    };
    SdkError::new(kind, e.to_string())
}

/// Converts a contract error that did not come from the core to a core error.
fn to_core(e: SdkError, module: &str) -> Error {
    match e.kind {
        SdkErrorKind::Invalid if e.fields.is_empty() => Error::business(e.message),
        SdkErrorKind::Invalid => Error::Validation {
            messages: e
                .fields
                .into_iter()
                .map(|f| engine::error::FieldError::new(f.path, f.message))
                .collect(),
        },
        SdkErrorKind::Forbidden | SdkErrorKind::Refused => Error::business(e.message),
        SdkErrorKind::NotFound => Error::not_found(module, "", e.message),
        SdkErrorKind::Internal => Error::internal(format!("модуль «{module}»: {}", e.message)),
    }
}

/// The core errors the host returned to the handlers of one call, so that the same error can be
/// given back.
#[derive(Default)]
pub struct Origins(Vec<(SdkError, Error)>);

impl Origins {
    /// Converts `e` to a contract error and remembers it.
    pub fn refused(&mut self, e: Error) -> SdkError {
        let sdk = to_sdk(&e);
        self.0.push((sdk.clone(), e));
        sdk
    }

    /// The core error for what a handler of `module` returned: the original one if the handler
    /// passed it on, otherwise a translation by its kind.
    pub fn back(&self, e: SdkError, module: &str) -> Error {
        match self.0.iter().rev().find(|(sdk, _)| *sdk == e) {
            Some((_, core)) => core.clone(),
            None => to_core(e, module),
        }
    }
}
