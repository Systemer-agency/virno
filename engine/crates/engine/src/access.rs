//! `engine::access`: the platform permissions (the catalog, the extension points, a user's view:
//! [`crate::platform::access`]) and the targets of the accounting core that a module may name in
//! them: the special permissions, bricks and seed roles of the core
//! ([`crate::accounting::access`]).

pub use crate::accounting::access::{
    ADMIN_BASES, ADMIN_USERS, AUDIT, NORM_CLOSED_PERIOD, PERIOD_LOCK, REPORT_VARIANTS, SETTINGS,
    SETUP, bricks, roles,
};
pub use crate::platform::access::*;
