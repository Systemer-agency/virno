//! The accounting policy of module sections (`engine::policy_checks`): the platform's generic
//! record, options and issues, and the accounting core's checks. A section is read only through its
//! typed structure (`AccountingPolicy::section`).

pub use crate::accounting::policy::{PolicyCheck, PolicyCheckFn, PolicyCheckRequest, PolicyChecks};
pub use crate::platform::policy::*;
