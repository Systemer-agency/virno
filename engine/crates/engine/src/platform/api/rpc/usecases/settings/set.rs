//! `settings.set {code, value, org?}` — changes a program setting: a declared code and a value of
//! its unit within its bounds (or a variant of a choice). `org` sets the value for one
//! organization, for a setting of level `ORGANIZATION`. A value outside the bounds is an error of
//! field `value` (1001). Every change is recorded in the journal of changes (before and after).

use serde_json::Value;

use super::{SettingRow, SettingWritten};
use crate::ctx::WriteCtx;
use crate::error::{Error, Result};
use crate::usecase::{Code, Command};

crate::input! {
    #[derive(Debug)]
    pub struct SettingsSetInput {
        code: ["trim", "required", "string"],
        value: "required",
        org: "uuid",
    }
}

pub struct SettingsSet;

impl Command for SettingsSet {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "settings.set";
    /// Changing a setting of the program.
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::SETTINGS);
    const DESCRIPTION: &'static str = "Зміна налаштування програми";
    const DETAILS: &'static str =
        "value — у одиниці налаштування, у межах min…max; org — лише для рівня ORGANIZATION.";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("code", "Код налаштування"),
        ("value", "Значення"),
        ("org", "Організація"),
    ];
    type Input = SettingsSetInput;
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

    fn execute(&self, input: SettingsSetInput, ctx: &mut WriteCtx<'_>) -> Result<SettingWritten> {
        let org = input.org.map(|o| o.into_inner());
        ctx.set_setting(&input.code, org.as_ref(), &input.value)?;
        Ok(SettingWritten {
            code: Code::new(input.code.trim())?,
            org,
        })
    }
}
