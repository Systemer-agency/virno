//! `setup.profileDefault.get {kind, taxSystem?, singleTaxRate?, vatPayer?, diiaCityResident?,
//! reportingFramework?, enterpriseCategory?, profile?, date?}` returns the typical values of a new
//! organization for the profile in the draft of the «Нова організація» wizard. These are the policy
//! options the wizard asks about, by their own declaration (`PolicyOption::default_for`: production
//! → the weighted average, a new legal entity → classes 8 and 9); the profile flags by the kind of
//! person; and the flags that switch something on for the profile of the draft
//! (`App::card_flags_switching`, the rule of the organization card). The wizard asks only about
//! those flags: a ФОП also has «Є власне виробництво» and «Є основні засоби і НМА», and a ФОП of
//! the 1st group has no «Є наймані працівники» (пп. 1 п. 291.4 ПКУ). The client itself keeps no
//! typical value and no rule about the kind of person.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::accounting::catalogs::{OrgKind, OrgTaxSystem};
use crate::accounting::setup::defaults::{DraftProfile, defaults_of};
use crate::accounting::tax_profile::{OrgTax, Rate3};
use crate::error::Result;
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct SetupDefaultsInput {
        kind: ["required", {"one_of": OrgKind}],
        taxSystem: {"one_of": OrgTaxSystem},
        singleTaxRate: {"one_of": WizardRate},
        vatPayer: "boolean",
        diiaCityResident: "boolean",
        reportingFramework: "string",
        enterpriseCategory: "string",
        profile: "object",
        date: "date",
    }
    by_metadata { profile: crate::usecase::refs::ProfileFlags }
}

/// The rates of the 3rd group that the wizard offers a new organization (`singleTaxRate`): 3 % and
/// 5 %. The 2 % of martial law is a rate of the past (пп. 9.5 п. 9 підрозд. 8 розд. XX ПКУ).
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
enum WizardRate {
    #[value(code = Rate3::Vat3.code())]
    Vat3,
    #[value(code = Rate3::NoVat5.code())]
    NoVat5,
}

impl WizardRate {
    fn rate(self) -> Rate3 {
        match self {
            WizardRate::Vat3 => Rate3::Vat3,
            WizardRate::NoVat5 => Rate3::NoVat5,
        }
    }
}

/// The typical values of the draft.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "SetupDefaults")]
pub struct SetupDefaultsOutput {
    /// The policy options that the wizard asks about, in the shape of the policy record
    /// (`{"inventoryMethod": …, "costs": {"scheme": …}}`); an option without a typical value is
    /// absent.
    pub policy: serde_json::Map<String, Value>,
    /// The profile flags by the kind of person (`hasEmployees`).
    pub profile: BTreeMap<String, bool>,
    /// The codes of the profile flags that switch something on for the profile of the draft
    /// (`hasProduction`), in the order of the card's flags. The wizard asks only about them, as the
    /// organization card shows only them.
    pub switching_flags: Vec<String>,
}

pub struct ProfileDefaultGet;

impl Query for ProfileDefaultGet {
    const NAME: &'static str = "setup.profileDefault.get";
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::processor("main.setup", crate::platform::access::ProcAction::View);
    const DESCRIPTION: &'static str = "Типові опції облікової політики й ознаки профілю нової організації за профілем; ознаки, які для профілю щось вмикають";
    const AUDIENCE: crate::usecase::Audience = crate::usecase::Audience::Client;
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("kind", "Вид суб'єкта"),
        ("taxSystem", "Система оподаткування"),
        ("singleTaxRate", "Ставка єдиного податку"),
        ("vatPayer", "Платник ПДВ"),
        ("diiaCityResident", "Резидент Дія Сіті"),
        ("reportingFramework", "Склад фінансової звітності"),
        ("enterpriseCategory", "Категорія підприємства"),
        ("profile", "Ознаки профілю"),
        ("date", "Дата початку обліку"),
    ];
    type Speed = crate::usecase::Fast;
    type Input = SetupDefaultsInput;
    type Output = SetupDefaultsOutput;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: SetupDefaultsInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<SetupDefaultsOutput> {
        let kind = input.kind.get();
        // The tax profile of the draft if it is a lawful one; otherwise no system is chosen, so no
        // fact about the system holds.
        let tax = input.tax_system.map(|s| s.get()).and_then(|system| {
            let rate = input.single_tax_rate.map(|r| r.get().rate());
            let vat = input
                .vat_payer
                .unwrap_or_else(|| rate.is_some_and(Rate3::chosen_with_vat));
            // saturate: an illegal combination has no fact of the system (the wizard refuses it on its step)
            OrgTax::of_parts(kind, system, rate, vat, None).ok()
        });
        let flags = input
            .profile
            // saturate: when no flags are given, the typical ones of the kind apply
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(k, v)| {
                // A damaged flag value is an error naming the flag, not a flag that is not given.
                let label = crate::accounting::catalogs::ORG_PROFILE_FLAGS
                    .iter()
                    .find(|(name, ..)| *name == k)
                    // saturate: a flag that is not among the card's flags has no label, so it is
                    // named by its key
                    .map_or(k.as_str(), |(_, label, ..)| *label);
                crate::fields::value::boolean(&k, label, Some(&v))
                    .transpose()
                    .map(|b| b.map(|b| (k.clone(), b)))
            })
            .collect::<crate::error::Result<_>>()?;
        let profile = DraftProfile {
            kind,
            tax,
            // saturate: not given means not a resident
            diia_resident: input.diia_city_resident.unwrap_or(false),
            flags,
            full_statements: input.reporting_framework.as_deref() == Some("FULL"),
            // The micro-enterprise category or statements; if neither is given, it is not known.
            micro: crate::accounting::setup::defaults::micro_of(
                input.enterprise_category.as_deref(),
                input.reporting_framework.as_deref(),
            ),
            date: input.date.map_or_else(|| ctx.app().today(), |d| *d),
        };
        let d = defaults_of(ctx.app(), &profile);
        Ok(SetupDefaultsOutput {
            policy: d.policy,
            profile: d.profile,
            switching_flags: ctx
                .app()
                .card_flags_switching(&profile)
                .into_iter()
                .map(|f| f.code().to_string())
                .collect(),
        })
    }
}
