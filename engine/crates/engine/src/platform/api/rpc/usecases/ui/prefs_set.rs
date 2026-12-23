//! `ui.prefs.set {values}` — changes the user's preferences (`null` removes a key).

use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::ui_prefs::{UiPrefs, prefs_json};
use crate::usecase::Command;

crate::input! {
    #[derive(Debug)]
    pub struct UiPrefsSetInput {
        values: ["required", "object"],
    }
    objects { values: crate::platform::prefs::UiPrefValues }
}

pub struct UiPrefsSet;

impl Command for UiPrefsSet {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Preferences;
    const NAME: &'static str = "ui.prefs.set";
    /// The user's own interface settings.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Зміна налаштувань користувача (null — видалити)";
    const AUDIENCE: crate::usecase::Audience = crate::usecase::Audience::Client;
    /// Not in the journal of changes: personal interface settings, not accounting data.
    const AUDIT: crate::usecase::AuditPolicy = crate::usecase::AuditPolicy::Skip;
    /// The preferences are stored in the database, so this is a write, though not a journaled one:
    /// a read-only agent token must not leave a trace there.
    const LABELS: &'static [(&'static str, &'static str)] = &[("values", "Налаштування")];
    type Input = UiPrefsSetInput;
    type Output = ();

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<UiPrefs>()
    }

    fn respond(&self, _done: &(), ctx: &dyn crate::InteractiveReads) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(prefs_json(ctx.ui_prefs(None)?))?)
    }

    fn execute(&self, input: UiPrefsSetInput, ctx: &mut WriteCtx<'_>) -> Result<()> {
        ctx.set_ui_prefs(&input.values)
    }
}
