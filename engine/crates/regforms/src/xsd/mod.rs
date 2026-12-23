//! A pure-Rust validator for the XSD subset that the DPS schemas use. Without libxml2, the
//! application stays a single static binary.

pub mod body;
mod kind;
mod load;
mod model;
pub mod pattern;
mod validate;
mod value;

pub use kind::FieldKind;
pub use load::{SchemaLoadError, load};
pub use model::*;
pub use validate::{Violation, ViolationKind, validate};
pub use value::{Failure, Num, check as check_value, describe as describe_type};
