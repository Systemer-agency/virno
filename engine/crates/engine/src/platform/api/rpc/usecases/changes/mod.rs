//! `changes.*` — the database change feed for clients that poll it
//! ([`crate::platform::change_feed`]).

mod since;

pub use since::{ChangesSince, ChangesSinceInput, ChangesSinceOutput, MAX_WATCH};

use crate::app::CoreBuilder;

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(ChangesSince);
}
