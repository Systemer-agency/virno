//! Default values for a new organization in the wizard, each declared once: the draft's profile as
//! facts ([`DraftProfile`], the same facts a condition of an organization reads on a date), and the
//! values of the policy options and profile flags for that profile ([`defaults_of`]). Each option
//! declares its own default (`PolicyOption::default_for`), and a flag's default depends on the kind
//! of person (`ORG_PROFILE_FLAGS`). The wizard (`setup.profileDefault.get`) and the core policy
//! step of `org.create` read them; no other place states a default.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use serde_json::{Map, Value};

use crate::accounting::catalogs::{ORG_PROFILE_FLAGS, OrgKind, OrgTaxSystem, profile_flag_default};
use crate::accounting::tax_profile::OrgTax;
use crate::app::App;
use crate::platform::meta::sections::{ProfileFacts, ProfileFlag, private};

/// The profile of a wizard draft, an organization that does not exist yet: the kind, the tax
/// profile (`None` if it is not chosen or not yet legal), whether it is a Дія Сіті resident, the
/// flags the draft sets (a flag it does not set takes the default of the kind) and the start of
/// accounting. Sealed like the profile on a date: only the engine creates one.
#[derive(Debug, Clone)]
pub struct DraftProfile {
    pub kind: OrgKind,
    pub tax: Option<OrgTax>,
    pub diia_resident: bool,
    /// The draft's flags, keyed by code (`hasProduction`).
    pub flags: BTreeMap<String, bool>,
    /// The reporting framework of the draft is the full one (`FULL`).
    pub full_statements: bool,
    /// Whether it is a micro-enterprise: the draft's category or its statements are those of a
    /// micro-enterprise (`MICRO`). `None` if the draft names neither (a draft from the API, not
    /// from the wizard, which always sends the statements), so no default is derived from it.
    pub micro: Option<bool>,
    pub date: NaiveDate,
}

impl DraftProfile {
    /// Builds the profile of an `org.create` draft: the kind, the organization's tax system (with
    /// the rate from the module part that asks for it) and the draft's VAT status, whether it is a
    /// Дія Сіті resident, the flags of `profile` (falling back to `organization`), and the start of
    /// accounting.
    pub fn of_setup(
        app: &App,
        draft: &crate::platform::setup::SetupDraft,
    ) -> crate::error::Result<Self> {
        let kind = if draft.is_fop() {
            OrgKind::Fop
        } else {
            OrgKind::Legal
        };
        let org = draft.part("organization").and_then(Value::as_object);
        let text = |k: &str| {
            org.and_then(|o| o.get(k))
                .and_then(Value::as_str)
                // saturate: a draft without the organization part: no system and no flags of it
                .unwrap_or_default()
                .to_string()
        };
        let system = match text("taxSystem").as_str() {
            "" => Some(OrgTaxSystem::General),
            c => OrgTaxSystem::parse(c),
        };
        let rate = app
            .setup_steps()
            .iter()
            .find_map(|s| s.rate3(&draft.raw))
            .and_then(|r| r.rate3());
        // saturate: an illegal profile is refused by the parse of the draft before the steps: no fact of the system
        let tax = system.and_then(|s| OrgTax::of_parts(kind, s, rate, draft.vat_payer, None).ok());
        // Reads the profile flags from the parts of the draft (the other fields of the card are not
        // flags). A damaged flag is an error that names it, not a flag left at its default.
        let mut flags = BTreeMap::new();
        for part in ["organization", "profile"] {
            if let Some(p) = draft.part(part).and_then(Value::as_object) {
                for (name, label, ..) in ORG_PROFILE_FLAGS {
                    if let Some(b) = crate::fields::value::boolean(name, label, p.get(*name))? {
                        flags.insert((*name).to_string(), b);
                    }
                }
            }
        }
        Ok(DraftProfile {
            kind,
            tax,
            // A damaged status is reported by the check of the draft (`diia_city_errors`).
            diia_resident: matches!(super::draft::diia_city_of(&draft.raw), Some(Ok(_))),
            flags,
            full_statements: text("reportingFramework") == "FULL",
            micro: micro_of(
                Some(&text("enterpriseCategory")),
                Some(&text("reportingFramework")),
            ),
            date: draft.start,
        })
    }

    /// A flag of the profile: the draft's, else the typical one of the kind.
    fn flag_value(&self, code: &str) -> bool {
        self.flags
            .get(code)
            .copied()
            .or_else(|| profile_flag_default(self.kind, code))
            // saturate: a flag without a typical value of the kind is off, as a card without it reads
            .unwrap_or(false)
    }

    fn system(&self) -> Option<OrgTaxSystem> {
        self.tax.map(OrgTax::system)
    }
}

impl private::Sealed for DraftProfile {}

impl ProfileFacts for DraftProfile {
    fn holds(&self, flag: ProfileFlag) -> bool {
        match flag {
            ProfileFlag::Fop => self.kind == OrgKind::Fop,
            ProfileFlag::GeneralSystem => self.system() == Some(OrgTaxSystem::General),
            ProfileFlag::SingleTax1 => self.system() == Some(OrgTaxSystem::Single1),
            ProfileFlag::SingleTax2 => self.system() == Some(OrgTaxSystem::Single2),
            ProfileFlag::SingleTax3 => self.system() == Some(OrgTaxSystem::Single3),
            ProfileFlag::VatPayer => self.tax.is_some_and(OrgTax::vat_payer),
            ProfileFlag::DiiaCityResident => self.diia_resident,
            ProfileFlag::FullStatements => self.kind == OrgKind::Legal && self.full_statements,
            ProfileFlag::HasInventory
            | ProfileFlag::HasProduction
            | ProfileFlag::HasRetail
            | ProfileFlag::HasEmployees
            | ProfileFlag::HasForeignCurrency
            | ProfileFlag::HasFixedAssets
            | ProfileFlag::HasTransport
            | ProfileFlag::HasConsignment
            | ProfileFlag::NegativeStockAllowed => self.flag_value(flag.code()),
        }
    }

    fn on(&self) -> NaiveDate {
        self.date
    }

    fn micro(&self) -> Option<bool> {
        // A legal entity only: an entrepreneur compiles no statements.
        self.micro.filter(|_| self.kind == OrgKind::Legal)
    }
}

/// Whether a draft belongs to a micro-enterprise, judged by its category and statements (`None` or
/// `""` means not given): `MICRO` in either means yes, another value in one of them means no, and
/// if neither is given it is unknown.
pub fn micro_of(category: Option<&str>, framework: Option<&str>) -> Option<bool> {
    match (
        category.filter(|s| !s.is_empty()),
        framework.filter(|s| !s.is_empty()),
    ) {
        (None, None) => None,
        (c, f) => Some(c == Some(MICRO) || f == Some(MICRO)),
    }
}

/// The code of the micro category and of the micro statements in the draft
/// (`enterpriseCategory`, `reportingFramework`).
pub const MICRO: &str = "MICRO";

/// The typical values of a new organization of the profile `p`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SetupDefaults {
    /// The policy options the wizard asks about (`setup`), in the shape of the policy record
    /// (`{"inventoryMethod": …, "costs": {"scheme": …}}`). An option without a default is absent.
    pub policy: Map<String, Value>,
    /// The profile flags for the kind of person.
    pub profile: BTreeMap<String, bool>,
}

/// The defaults of a new organization with the profile `p` ([`SetupDefaults`]): each option
/// declares its own ([`crate::platform::policy::PolicyOption::default_for`]), and the flags depend
/// on the kind. An entrepreneur keeps no accounting policy (Закон № 996-XIV ст. 2), so there are no
/// options.
pub fn defaults_of(app: &App, p: &DraftProfile) -> SetupDefaults {
    let mut policy = Map::new();
    if p.kind != OrgKind::Fop {
        for o in app.policy_options().filter(|o| o.setup) {
            if let Some(v) = o.default_for(p) {
                put_absent(&mut policy, &o.key(), v);
            }
        }
    }
    let profile = ORG_PROFILE_FLAGS
        .iter()
        .map(|(name, _, legal, fop)| {
            (
                (*name).to_string(),
                match p.kind {
                    OrgKind::Legal => *legal,
                    OrgKind::Fop => *fop,
                },
            )
        })
        .chain(
            NEW_ORGANIZATION_FLAGS
                .iter()
                .map(|(name, on)| ((*name).to_string(), *on)),
        )
        .collect();
    SetupDefaults { policy, profile }
}

/// Flags that a new organization writes explicitly, although a card without them keeps the modules
/// on (an old card without the key keeps «Транспорт і ПММ» and the consignment). A new organization
/// of any kind starts without them until the accountant turns them on.
const NEW_ORGANIZATION_FLAGS: [(&str, bool); 2] = [
    (
        <crate::accounting::catalogs::OrganizationData as crate::typed::FieldSet>::F
            .has_transport
            .name(),
        false,
    ),
    (
        <crate::accounting::catalogs::OrganizationData as crate::typed::FieldSet>::F
            .has_consignment
            .name(),
        false,
    ),
];

/// Puts `value` at the dotted `key` of a policy object (`costs.scheme`) unless a value is there.
pub(crate) fn put_absent(policy: &mut Map<String, Value>, key: &str, value: Value) {
    let mut parts = key.split('.').peekable();
    let mut at = policy;
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            if at.get(part).is_none_or(Value::is_null) {
                at.insert(part.to_string(), value);
            }
            return;
        }
        let Value::Object(map) = at
            .entry(part.to_string())
            .or_insert_with(|| Value::Object(Map::new()))
        else {
            return;
        };
        at = map;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(kind: OrgKind, flags: &[(&str, bool)]) -> DraftProfile {
        DraftProfile {
            kind,
            tax: None,
            diia_resident: false,
            flags: flags.iter().map(|(k, v)| ((*k).to_string(), *v)).collect(),
            full_statements: false,
            micro: None,
            date: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap_or_default(),
        }
    }

    #[test]
    fn a_flag_of_the_draft_else_the_typical_one_of_the_kind() {
        let fop = draft(OrgKind::Fop, &[]);
        assert!(
            !fop.holds(ProfileFlag::HasEmployees),
            "a ФОП — no staff (A5)"
        );
        assert!(fop.holds(ProfileFlag::Fop));
        let legal = draft(OrgKind::Legal, &[("hasProduction", true)]);
        assert!(legal.holds(ProfileFlag::HasEmployees));
        assert!(legal.holds(ProfileFlag::HasProduction));
        assert!(!legal.holds(ProfileFlag::GeneralSystem), "no system chosen");
    }
}
