//! `engine::closing`: the platform's closing step registry and the accounting core's closing
//! (`accounting::closing`): the orchestrator, the closing document, the fingerprint, the impact
//! report, the module hooks, the general steps, the order rules and an organization's start of
//! accounting.

pub use crate::accounting::closing::*;
pub use crate::platform::closing::*;
