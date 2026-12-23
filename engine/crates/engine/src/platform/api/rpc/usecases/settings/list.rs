//! `settings.list {module?, org?}` — the program settings: for each, its declaration (code, label,
//! description, owner module, group, unit, default, bounds, variants, level), its current value and
//! whether it is changed. With `org`, the values of that organization (its own take precedence over
//! the database values); without it, the database values.

use serde::Serialize;
use serde_json::Value;

use crate::error::{Error, Result};
use crate::platform::settings::{SettingDef, SettingOrigin};
use crate::usecase::Query;
use kernel::Id;

crate::input! {
    #[derive(Debug)]
    pub struct SettingsListInput {
        module: ["trim", "string"],
        org: "uuid",
    }
}

/// A setting of `settings.list`.
//
//
// A setting in `settings.list`: its declaration, the labels of its group and unit, the module that
// declared it, its current value, where the value comes from and who changed it and when.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SettingRow {
    #[serde(flatten)]
    pub def: SettingDef,
    pub group_label: &'static str,
    pub unit_label: &'static str,
    // The module that declared the setting.
    pub module: String,
    // The current value (`60`, `true`, `"BY_TERM"`).
    pub value: Value,
    // Whether the value is a stored one rather than the default.
    pub changed: bool,
    // `DEFAULT`, `BASE` or `ORGANIZATION`.
    pub origin: SettingOrigin,
    // When the stored value was written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    // Who wrote it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_by: Option<String>,
}

impl SettingRow {
    /// The row of `def` with its current value (for `org`).
    pub(crate) fn of(
        ctx: &dyn crate::InteractiveReads,
        def: &SettingDef,
        org: Option<&Id>,
    ) -> Result<Self> {
        let module = ctx
            .app()
            .setting_owner(def.code)
            .ok_or_else(|| Error::internal(format!("налаштування «{}» без власника", def.code)))?
            .to_string();
        let current = ctx.setting_value(def, org)?;
        let updated_by = match (&current.updated_at, current.updated_by) {
            (Some(_), by) => Some(ctx.user_name(by.as_ref())?),
            (None, _) => None,
        };
        Ok(SettingRow {
            def: *def,
            group_label: def.group.label(),
            unit_label: def.unit.label(),
            module,
            value: current.value,
            changed: current.origin != SettingOrigin::Default,
            origin: current.origin,
            updated_at: current.updated_at,
            updated_by,
        })
    }
}

pub struct SettingsList;

impl Query for SettingsList {
    const NAME: &'static str = "settings.list";
    /// Everyone can see the program settings.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Налаштування програми: типове й поточне значення";
    const DETAILS: &'static str = "Звичка програми без закону за нею; проводок і податків не змінює. org — значення організації для рівня ORGANIZATION.";
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("module", "Модуль"), ("org", "Організація")];
    type Speed = crate::usecase::Fast;
    type Input = SettingsListInput;
    type Output = Vec<SettingRow>;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: SettingsListInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<Vec<SettingRow>> {
        let org = input.org.map(|o| o.into_inner());
        if let Some(org) = &org {
            let is_org = match ctx.catalog_item_opt(org)? {
                Some(item) => item.catalog_type == "organization",
                None => false,
            };
            if !is_org {
                return Err(Error::field("org", "Організацію не знайдено в цій базі"));
            }
        }
        let app = ctx.app();
        let mut out = Vec::new();
        for def in app.setting_defs() {
            if let Some(m) = &input.module
                && app.setting_owner(def.code) != Some(m.as_str())
            {
                continue;
            }
            out.push(SettingRow::of(ctx, def, org.as_ref())?);
        }
        Ok(out)
    }
}
