//! `ui.*` — user preferences stored in the database, and interface targets (`ui.target.resolve`: a
//! screen named as data).

mod prefs_get;
mod prefs_set;
mod target_resolve;

pub use prefs_get::{UiPrefsGet, UiPrefsGetInput};
pub use prefs_set::{UiPrefsSet, UiPrefsSetInput};
pub use target_resolve::{TargetResolution, UiTargetResolve, UiTargetResolveParams};

use crate::app::CoreBuilder;

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(UiPrefsGet)
        .usecase(UiPrefsSet)
        .usecase(UiTargetResolve);
}
