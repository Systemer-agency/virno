//! `ui.prefs.get {keys?}` — the user's preferences (all of them without `keys`).

use crate::error::Result;
use crate::ui_prefs::{UiPrefs, prefs_json};
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct UiPrefsGetInput {
        keys: {"list_of": ["required", "string"]},
    }
}

pub struct UiPrefsGet;

impl Query for UiPrefsGet {
    const NAME: &'static str = "ui.prefs.get";
    /// The user's own interface settings.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Налаштування користувача в базі";
    const AUDIENCE: crate::usecase::Audience = crate::usecase::Audience::Client;
    const LABELS: &'static [(&'static str, &'static str)] = &[("keys", "Ключі налаштувань")];
    type Speed = crate::usecase::Fast;
    type Input = UiPrefsGetInput;
    type Output = UiPrefs;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: UiPrefsGetInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<UiPrefs> {
        Ok(prefs_json(ctx.ui_prefs(input.keys.as_deref())?))
    }
}
