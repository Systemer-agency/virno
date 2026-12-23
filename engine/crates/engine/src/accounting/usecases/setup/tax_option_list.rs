//! `setup.taxOption.list {kind, date?, registrationDate?}` returns the tax systems that the «Нове
//! підприємство» wizard offers to a kind of person, the rates of the 3rd group and what each system
//! forbids, from the profile rules (`ProfileRules`): the client keeps no list of systems, rates or
//! texts of the law. A rate is labelled with its percent on `date` (the start of the accounting;
//! today if not given) by the norm of the module that keeps it (`SetupStep::rate3_percent`). A
//! state registration within the accounting (`registrationDate` on or after `date`) leaves only the
//! rates the rules allow from it (no 3 %: пп. 298.1.2 абз. 2, пп. 4 п. 293.8 ПКУ) and says why
//! (`ratesRefusal`).

use schemars::JsonSchema;
use serde::Serialize;

use crate::accounting::catalogs::{OrgKind, OrgTaxSystem};
use crate::accounting::tax_profile::{
    DiiaDraft, OrgTax, ProfileDraft, ProfileField, ProfileNorms, ProfileRules, Rate3,
};
use crate::error::Result;
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct SetupTaxOptionsInput {
        kind: ["required", {"one_of": OrgKind}],
        date: "date",
        registrationDate: "date",
    }
}

/// A rate of the 3rd group of the single tax.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TaxRateOption {
    /// The code (`WITH_VAT`, `WITHOUT_VAT`).
    pub code: String,
    pub label: String,
    /// The payer at the rate is a VAT payer (п. 293.3 ПКУ).
    pub vat_payer: bool,
}

/// A tax system the kind of person may choose.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TaxSystemOption {
    /// The code of `organization.taxSystem`.
    pub code: String,
    pub label: String,
    /// The rates to choose from (the 3rd group); empty if there is no rate.
    pub rates: Vec<TaxRateOption>,
    /// Why a rate of the system is not offered (by the profile rules, the rate 3 % from the state
    /// registration); `None` if every rate is offered.
    pub rates_refusal: Option<String>,
    /// The VAT status is chosen separately (the general system); otherwise it follows the rate
    /// or is impossible.
    pub vat_choice: bool,
    /// Why the system excludes employees (the group 1); `None` if they are allowed.
    pub employees_refusal: Option<String>,
    /// Whether the «Резидент Дія Сіті» flag is offered with the system: the status adds no
    /// rejection by the profile rules to the system (for a legal entity; on the single tax there is
    /// a warning when the draft is checked, and the profit regime is that of the general system).
    pub diia_city: bool,
}

/// The options of the «Система оподаткування» step.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SetupTaxOptions {
    pub systems: Vec<TaxSystemOption>,
    /// Why the kind cannot be a Дія Сіті resident; `None` if it can.
    pub diia_city_refusal: Option<String>,
}

pub struct TaxOptionList;

/// The rates of the 3rd group that a new organization chooses from (the martial law rate ended on
/// 31.07.2023, so it is not a rate to start with).
const RATES: [Rate3; 2] = [Rate3::NoVat5, Rate3::Vat3];

fn rate_label(rate: Rate3) -> &'static str {
    match rate {
        Rate3::NoVat5 => "Ставка неплатника ПДВ (пп. 2 п. 293.3 ПКУ)",
        Rate3::Vat3 => "Ставка платника ПДВ (пп. 1 п. 293.3 ПКУ)",
        Rate3::Martial2 => "Ставка воєнного стану (п. 9 підрозд. 8 розд. XX ПКУ)",
    }
}

/// A rate's label with its percent on the date
/// (`"5 % доходу — неплатник ПДВ (пп. 2 п. 293.3 ПКУ)"`).
fn rate_label_with(rate: Rate3, percent: &str) -> String {
    match rate {
        Rate3::NoVat5 => format!("{percent} доходу — неплатник ПДВ (пп. 2 п. 293.3 ПКУ)"),
        Rate3::Vat3 => format!("{percent} доходу — платник ПДВ (пп. 1 п. 293.3 ПКУ)"),
        Rate3::Martial2 => {
            format!("{percent} доходу — ставка воєнного стану (п. 9 підрозд. 8 розд. XX ПКУ)")
        }
    }
}

fn draft(kind: OrgKind, system: OrgTaxSystem) -> ProfileDraft {
    draft_at(kind, system, false)
}

fn draft_at(kind: OrgKind, system: OrgTaxSystem, at_state_registration: bool) -> ProfileDraft {
    ProfileDraft {
        kind,
        system,
        rate: None,
        vat_payer: false,
        has_employees: false,
        diia: None,
        date: None,
        previous: None,
        at_state_registration,
        forced_transition: false,
        previous_registered_on: None,
    }
}

/// The options for a kind of person by the profile rules. `at_state_registration` means that the
/// profile begins at the state registration of a new organization (only the rates the rules allow
/// from it).
pub fn options_of(kind: OrgKind, at_state_registration: bool) -> SetupTaxOptions {
    let norms = ProfileNorms::default();
    // The order of the choice: the general system, then the groups from the 3rd down.
    let systems = [
        OrgTaxSystem::General,
        OrgTaxSystem::Single3,
        OrgTaxSystem::Single2,
        OrgTaxSystem::Single1,
    ]
    .into_iter()
    .filter(|s| OrgTax::of_parts(kind, *s, None, false, None).is_ok())
    // The general system of a ФОП is not created by the wizard yet: its status is entered by the
    // document «Податковий статус» (engine/docs/help «Обмеження»).
    .filter(|s| !(kind == OrgKind::Fop && *s == OrgTaxSystem::General))
    .map(|system| {
        let mut rates = Vec::new();
        let mut rates_refusal = None;
        if system == OrgTaxSystem::Single3 {
            for r in RATES {
                let verdict = ProfileRules::check(
                    &ProfileDraft {
                        rate: Some(r),
                        vat_payer: r.chosen_with_vat(),
                        ..draft_at(kind, system, at_state_registration)
                    },
                    &norms,
                );
                match verdict.errors().next() {
                    None => rates.push(TaxRateOption {
                        code: r.code().to_string(),
                        label: rate_label(r).to_string(),
                        vat_payer: r.chosen_with_vat(),
                    }),
                    Some(p) => {
                        rates_refusal.get_or_insert_with(|| p.message.clone());
                    }
                }
            }
        }
        let with_staff = ProfileRules::check(
            &ProfileDraft {
                has_employees: true,
                ..draft(kind, system)
            },
            &norms,
        );
        let employees_refusal = with_staff
            .errors()
            .find(|p| p.fields.contains(&ProfileField::HasEmployees))
            .map(|p| p.message.clone());
        let with_vat = ProfileRules::check(
            &ProfileDraft {
                vat_payer: true,
                ..draft(kind, system)
            },
            &norms,
        );
        let alone = ProfileRules::check(&draft(kind, system), &norms);
        let resident = ProfileRules::check(
            &ProfileDraft {
                diia: Some(DiiaDraft {
                    status_date: Some(chrono::NaiveDate::MIN),
                    special: false,
                }),
                ..draft(kind, system)
            },
            &norms,
        );
        TaxSystemOption {
            code: system.code().to_string(),
            label: system.label().to_string(),
            rates,
            rates_refusal,
            vat_choice: system == OrgTaxSystem::General && with_vat.tax.is_some(),
            employees_refusal,
            diia_city: resident.errors().count() == alone.errors().count(),
        }
    })
    .collect();
    let diia = ProfileRules::check(
        &ProfileDraft {
            diia: Some(DiiaDraft {
                status_date: Some(chrono::NaiveDate::MIN),
                special: false,
            }),
            ..draft(kind, OrgTaxSystem::General)
        },
        &norms,
    );
    SetupTaxOptions {
        systems,
        diia_city_refusal: diia
            .errors()
            .find(|p| p.fields.contains(&ProfileField::DiiaResident))
            .map(|p| p.message.clone()),
    }
}

impl Query for TaxOptionList {
    const NAME: &'static str = "setup.taxOption.list";
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::processor("main.setup", crate::platform::access::ProcAction::View);
    const DESCRIPTION: &'static str = "Системи оподаткування для виду суб'єкта";
    const AUDIENCE: crate::usecase::Audience = crate::usecase::Audience::Client;
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("kind", "Вид суб'єкта"),
        ("date", "Дата початку обліку"),
        ("registrationDate", "Дата державної реєстрації"),
    ];
    type Speed = crate::usecase::Fast;
    type Input = SetupTaxOptionsInput;
    type Output = SetupTaxOptions;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: SetupTaxOptionsInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<SetupTaxOptions> {
        // The rates of a new organization on its accounting start date, else on today.
        let on = input.date.map_or_else(|| ctx.app().today(), |d| *d);
        let at_state_registration = input
            .registration_date
            .is_some_and(|r| crate::accounting::tax_profile::begins_at_state_registration(*r, on));
        let mut options = options_of(input.kind.get(), at_state_registration);
        for rate in options.systems.iter_mut().flat_map(|s| s.rates.iter_mut()) {
            let Some(r) = Rate3::parse(&rate.code) else {
                continue;
            };
            let mut percent = None;
            for step in ctx.app().setup_steps() {
                if let Some(p) = step.rate3_percent(ctx, r.code(), on)? {
                    percent = Some(p);
                    break;
                }
            }
            if let Some(p) = percent {
                rate.label = rate_label_with(r, &p);
            }
        }
        Ok(options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(o: &SetupTaxOptions) -> Vec<&str> {
        o.systems.iter().map(|s| s.code.as_str()).collect()
    }

    #[test]
    fn the_systems_by_the_kind() {
        let legal = options_of(OrgKind::Legal, false);
        assert_eq!(codes(&legal), ["GENERAL", "SINGLE_3"]);
        assert!(legal.diia_city_refusal.is_none());
        let fop = options_of(OrgKind::Fop, false);
        assert_eq!(codes(&fop), ["SINGLE_3", "SINGLE_2", "SINGLE_1"]);
        assert!(fop.diia_city_refusal.is_some());
        let g1 = &fop.systems[2];
        assert!(g1.employees_refusal.is_some(), "the group 1 has no staff");
        assert!(fop.systems[1].employees_refusal.is_none());
        let g3 = &fop.systems[0];
        assert_eq!(g3.rates.len(), 2);
        assert!(g3.rates_refusal.is_none());
        assert!(!g3.vat_choice, "the rate decides the VAT");
        assert!(legal.systems[0].vat_choice);
        // Дія Сіті: a legal entity on both systems (the single tax with a warning),
        // a ФОП on none (ст. 5 Закону № 1667-IX)
        assert!(legal.systems.iter().all(|s| s.diia_city));
        assert!(fop.systems.iter().all(|s| !s.diia_city));
    }

    /// From the state registration the 3rd group is allowed only at 5 % (пп. 298.1.2 абз. 2, пп. 4
    /// п. 293.8 ПКУ): the profile rules decide, and the rejection says why.
    #[test]
    fn no_rate_3_from_the_state_registration() {
        for kind in [OrgKind::Fop, OrgKind::Legal] {
            let o = options_of(kind, true);
            let g3 = o.systems.iter().find(|s| s.code == "SINGLE_3").unwrap();
            let codes: Vec<&str> = g3.rates.iter().map(|r| r.code.as_str()).collect();
            assert_eq!(codes, ["WITHOUT_VAT"]);
            assert!(
                g3.rates_refusal
                    .as_deref()
                    .is_some_and(|m| m.contains("пп. 298.1.2 ПКУ"))
            );
            assert!(
                o.systems
                    .iter()
                    .all(|s| s.code == "SINGLE_3" || s.rates_refusal.is_none())
            );
        }
    }
}
