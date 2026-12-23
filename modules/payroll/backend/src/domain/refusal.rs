//! The rejections of the module's commands that carry a kind (`Error::refused`, `data.kind`): the
//! kinds a command declares (`ErrorCode::Refused`), and those a «Заповнити» command declares among
//! the rejections of its button press (`DocumentType::fill_press_refusals`).

use engine::prelude::*;
use serde::Serialize;

/// The data of a rejection that carries only its kind.
#[derive(Serialize)]
struct Kind {
    kind: &'static str,
}

/// The refusal 1006 `message` of the kind `kind`.
pub fn refused(message: String, kind: &'static str) -> Result<Error> {
    Ok(Error::refused(
        message,
        serde_json::to_value(Kind { kind })?,
    ))
}
