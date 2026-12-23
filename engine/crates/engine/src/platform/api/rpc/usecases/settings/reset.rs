//! `settings.reset {code, org?}` — returns a program setting to its default. The value stored in
//! the database (or for organization `org`) is removed, and the setting then reads the default from
//! its declaration (for an organization, the database value if there is one). A setting already at
//! its default is left as is, with no journal record.

use serde_json::Value;

use super::{SettingRow, SettingWritten};
use crate::ctx::WriteCtx;
use crate::error::{Error, Result};
use crate::usecase::{Code, Command};

crate::input! {
    #[derive(Debug)]
    pub struct SettingsResetInput {
        code: ["trim", "required", "string"],
        org: "uuid",
    }
}

pub struct SettingsReset;

impl Command for SettingsReset {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "settings.reset";
    /// Returning the default of a setting of the program.
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::SETTINGS);
    const DESCRIPTION: &'static str = "Повернення налаштуванню програми типового значення";
    const DETAILS: &'static str =
        "Записане значення зникає; org — значення організації (тоді діє значення бази).";
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("code", "Код налаштування"), ("org", "Організація")];
    type Input = SettingsResetInput;
    type Output = SettingWritten;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<SettingRow>()
    }

    /// The setting as `settings.list` shows it, read after the commit.
    fn respond(&self, done: &SettingWritten, ctx: &dyn crate::InteractiveReads) -> Result<Value> {
        let def = ctx
            .app()
            .setting_def(done.code.as_str())
            .ok_or_else(|| Error::internal("налаштування без опису"))?;
        Ok(serde_json::to_value(SettingRow::of(
            ctx,
            &def,
            done.org.as_ref(),
        )?)?)
    }

    fn execute(&self, input: SettingsResetInput, ctx: &mut WriteCtx<'_>) -> Result<SettingWritten> {
        let org = input.org.map(|o| o.into_inner());
        ctx.reset_setting(&input.code, org.as_ref())?;
        Ok(SettingWritten {
            code: Code::new(input.code.trim())?,
            org,
        })
    }
}
