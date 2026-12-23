//! `settings.*` — the settings of the program: their declarations with the current values, a change
//! and the return to the default.
//!
//! Reading is for everybody (`settings.list`, also the settings of a module in `api.module`). The
//! write (`settings.set`, `settings.reset`) is the separate right «Налаштування програми»
//! (`special:settings`) of the brick «Налаштування обліку» (`setup`): the methods declare it in
//! their `ACCESS`.

mod list;
mod reset;
mod set;

pub use list::{SettingRow, SettingsList, SettingsListInput};
pub use reset::{SettingsReset, SettingsResetInput};
pub use set::{SettingsSet, SettingsSetInput};

use crate::app::CoreBuilder;

crate::receipt! {
    /// What `settings.set` and `settings.reset` wrote: the setting and the organization
    /// of its value.
    pub struct SettingWritten {
        pub code: crate::usecase::Code,
        pub org: Option<kernel::Id>,
    }
}

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(SettingsList)
        .usecase(SettingsSet)
        .usecase(SettingsReset);
}
