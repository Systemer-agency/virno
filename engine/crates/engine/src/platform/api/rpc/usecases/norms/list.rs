//! `norms.list {date?}` — the legal norms. For each declared norm and each family of codes it gives
//! the owner (the module that declared it), the form, the kind of a version's text and its unit,
//! the group, what a date without a version means, the variants of a choice and the columns of a
//! list, and the explanation rules that read it (`readBy`). For its row in the list of norms it
//! also gives the state on `date` (the business date by default; `effective`, computed the same way
//! as `norms.effective.get`), whether the accountant has their own version (`hasOwnVersion`) and
//! whether the caller may write a version of it (`availableActions`: `set`, disabled with the
//! reason if the caller lacks write permission).

use serde::Serialize;

use super::effective_get::{NormEffective, effective_of};
use crate::error::Result;
use crate::platform::ledger::norms::{NormDef, NormVersion, Origin};
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct NormsListInput {
        date: "date",
    }
}

/// A calculation rule that reads a norm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct NormReader {
    /// The code of the rule (`payroll.esv`).
    pub code: String,
    pub label: String,
    /// The module that registered the rule.
    pub owner: String,
}

/// A norm of `norms.list`.
//
//
// A norm in `norms.list`: its description, the accountant-facing labels of its group and unit, the
// module that declared it and, for a family of codes, the code prefix; the rules that read it, its
// state on the date and the flag of an accountant's version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NormListItem {
    #[serde(flatten)]
    pub def: NormDef,
    pub group_label: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit_label: Option<&'static str>,
    /// The module that declared the norm.
    pub owner: String,
    /// The code prefix of a family.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefix: Option<&'static str>,
    /// The calculation rules that read the norm («які розрахунки її беруть»).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub read_by: Vec<NormReader>,
    /// The norm on the date (not for a family).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effective: Option<NormEffective>,
    /// The accountant has a version of the norm that is not withdrawn («ваша версія»).
    pub has_own_version: bool,
    /// What the caller may do with the norm: `set` («Нова версія», not for a family), disabled with
    /// the reason if the caller lacks write permission.
    #[serde(rename = "availableActions", skip_serializing_if = "Vec::is_empty")]
    pub available_actions: Vec<crate::actions::AvailableAction>,
}

impl NormListItem {
    fn of(def: NormDef, owner: &str, prefix: Option<&'static str>) -> Self {
        NormListItem {
            def,
            group_label: def.group.label(),
            unit_label: def.unit.map(|u| u.label()),
            owner: owner.to_string(),
            prefix,
            read_by: Vec::new(),
            effective: None,
            has_own_version: false,
            available_actions: Vec::new(),
        }
    }
}

pub struct NormsList;

impl Query for NormsList {
    const NAME: &'static str = "norms.list";
    /// Anyone who has logged in can read the norms.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Норми законодавства і їхній стан на дату";
    const LABELS: &'static [(&'static str, &'static str)] = &[("date", "На дату")];
    type Speed = crate::usecase::Fast;
    type Input = NormsListInput;
    type Output = Vec<NormListItem>;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: NormsListInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<Vec<NormListItem>> {
        let app = ctx.app();
        let date = match input.date {
            Some(d) => d.into_inner(),
            None => ctx.today(),
        };
        let stored = ctx.norm_version_rows(None)?;
        let of_code = |code: &str| -> &[NormVersion] {
            // `stored` is sorted by code: the versions of one code are one run
            let start = stored.partition_point(|v| v.code.as_str() < code);
            let end = stored.partition_point(|v| v.code.as_str() <= code);
            &stored[start..end]
        };
        let set = super::closed_months::write_refusal(ctx, "norms.versions.set");
        let mut out: Vec<NormListItem> = Vec::new();
        for d in app.norm_defs() {
            // Every declared norm has a declaring module (`ModuleBuilder::norms`).
            let owner = app.norm_owner(d.code).ok_or_else(|| {
                crate::error::Error::internal(format!("норма «{}» без власника", d.code))
            })?;
            let mut item = NormListItem::of(*d, owner, None);
            let versions = of_code(d.code);
            item.effective = Some(effective_of(d, versions, date));
            item.has_own_version = versions
                .iter()
                .any(|v| v.origin == Origin::User && !v.withdrawn);
            item.available_actions = vec![crate::actions::AvailableAction::of("set", set.clone())];
            item.read_by = app
                .calc_rules()
                .iter()
                .filter(|r| r.norm_codes.iter().any(|c| c == d.code))
                .map(|r| NormReader {
                    code: r.code.clone(),
                    label: r.label.clone(),
                    owner: r.owner.clone(),
                })
                .collect();
            out.push(item);
        }
        for (family, owner) in app.norm_families() {
            out.push(NormListItem::of(family.def, owner, Some(family.prefix)));
        }
        Ok(out)
    }
}
