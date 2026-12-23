//! The profile of an organization that section visibility and the report builder read: the data of
//! the `organization` item plus the derived fields of the accounting core, added by a profile hook
//! of the platform ([`crate::AppBuilder::org_profile_hook`]).
//!
//! The tax status in the profile (`taxSystem`, `vatPayer`) is the status in force today according
//! to the dated history ([`super::history`]). It is a computed field: a status document dated in
//! the future switches the profile on its date by itself, without reposting the document. The card
//! returned by the API shows the same status ([`super::card`]). If the history has no record for
//! today, the card applies.
//!
//! Organizations created before the profile existed have no flags: they get [`PROFILE_DEFAULTS`]
//! (everything the old trade/payroll/assets modules offered, without production and retail), and an
//! absent `kind` is `FOP` when the code is a 10-digit РНОКПП (ФОП does not keep accounting under
//! Закон 996-XIV, ст. 2).

use serde_json::{Map, Value, json};

use crate::accounting::catalogs::{OrgTaxSystem, OrganizationData};
use crate::typed::{FieldSet, TypedRow};

/// The fields of an organization card.
const ORG: <OrganizationData as FieldSet>::Ids = <OrganizationData as FieldSet>::F;

/// Values of the profile fields an organization does not have (organizations created before the
/// profile of the demo database).
pub const PROFILE_DEFAULTS: &[(&str, bool)] = &[
    (ORG.has_inventory.name(), true),
    (ORG.has_employees.name(), true),
    (ORG.has_fixed_assets.name(), true),
    (ORG.has_foreign_currency.name(), true),
    (ORG.has_production.name(), false),
    (ORG.has_retail.name(), false),
    // A card without «Є транспорт» and «Є комісія або давальницька сировина» (made before these
    // flags existed) keeps what the modules offered it: the transport and the consignment. A card
    // the wizard writes without them keeps them too; only an explicit «ні» in the card hides those
    // areas. The card shows an absent key as this value, the default of the field
    // (`OrganizationCatalog::meta`).
    (ORG.has_transport.name(), true),
    (ORG.has_consignment.name(), true),
    (ORG.vat_payer.name(), false),
];

/// The [`PROFILE_DEFAULTS`] values that a ФОП card without the flag reads differently. «ОЗ і НМА»
/// was not a ФОП's when such a card was stored, so it keeps what the program offered it: no fixed
/// assets, the default of its kind (`ORG_PROFILE_FLAGS`). Only switching «Є основні засоби і НМА»
/// on opens them. «Є наймані працівники» keeps the common default.
pub const FOP_PROFILE_DEFAULTS: &[(&str, bool)] = &[(ORG.has_fixed_assets.name(), false)];

/// Completes the profile of a card the way the card itself reads it (a view computed on read, not a
/// fill of the card). The kind is the stored one, else what the derived field «Вид суб'єкта»
/// derives from the code (a 10-digit РНОКПП is a ФОП,
/// [`crate::accounting::catalogs::infer_org_kind`]). The tax system is the stored one, else the
/// default of the field (the general system). The flags take their defaults. A card stored before
/// the fields existed reads this way; a damaged stored value is an error naming the field.
pub fn complete_profile(data: &mut Map<String, Value>) -> crate::error::Result<()> {
    let f = <OrganizationData as FieldSet>::F;
    // A damaged stored value is an error naming the field, not replaced.
    match data.read(f.kind)? {
        Some(_) => {}
        // A card without the kind (stored before the field was derived) follows the rule of the
        // field (a 10-digit РНОКПП is a ФОП, `kernel::Rnokpp`). A damaged code in the card is an
        // error naming it; the card is not treated as a legal entity.
        None => {
            // saturate: a card without a code gets the kind inferred from a blank one (a legal
            // entity)
            let code = data.read(f.edrpou)?.unwrap_or_default();
            data.insert(
                f.kind.name().into(),
                json!(crate::accounting::catalogs::infer_org_kind(&code)),
            );
        }
    }
    // A card without a tax system gets the code of `ORG_TAX_SYSTEMS` that is the default of the
    // field (the visibility rules compare `taxSystem` with `GENERAL`).
    match data.read(f.tax_system)? {
        Some(_) => {}
        None => {
            data.insert(
                f.tax_system.name().into(),
                json!(OrgTaxSystem::General.code()),
            );
        }
    }
    // A card stored before a flag existed keeps what the program offered it (the old modules). The
    // defaults by the kind of person are written on save, because the flags are derived from the
    // kind (`ORG_FLAG_BY_KIND`), so a new card states them explicitly.
    let fop = data.read(f.kind)? == Some(crate::accounting::catalogs::OrgKind::Fop);
    for (name, value) in PROFILE_DEFAULTS {
        // A blank flag takes the default. A damaged one is an error naming it; the default is not
        // written over it.
        let label = crate::accounting::catalogs::ORG_PROFILE_FLAGS
            .iter()
            .find(|(n, ..)| n == name)
            // saturate: a flag that is not among the card's flags has no label, so it is named by
            // its key
            .map_or(*name, |(_, label, ..)| *label);
        if crate::fields::value::boolean(name, label, data.get(*name))?.is_none() {
            let of_fop = FOP_PROFILE_DEFAULTS.iter().find(|(n, _)| n == name);
            let value = match of_fop {
                Some((_, v)) if fop => *v,
                _ => *value,
            };
            data.insert((*name).into(), json!(value));
        }
    }
    Ok(())
}

/// Puts today's tax status from the dated history into the profile (does nothing if the history has
/// no record for today).
pub fn status_on_today(
    ctx: &crate::ctx::ReadCtx<'_>,
    org: &kernel::Id,
    data: &mut Map<String, Value>,
) -> crate::error::Result<()> {
    // now: the card's profile takes the status that the history gives for today
    super::history::with_status_on(ctx, org, ctx.today(), data)?;
    Ok(())
}

/// Registers the profile hook of the organization data (before the Дія Сіті flag).
pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    app.org_profile_hook(|ctx, org, data| {
        complete_profile(data)?;
        status_on_today(ctx, &org.id, data)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::meta::sections::OrgProfile;

    fn profile(v: Value) -> OrgProfile {
        let mut data = v.as_object().expect("object").clone();
        complete_profile(&mut data).unwrap();
        OrgProfile::from_data(&data)
    }

    #[test]
    fn derived_fields_of_the_profile() {
        let p = profile(json!({"kind": "LEGAL", "vatPayer": true, "hasProduction": true}));
        assert!(p.flag("vatPayer"));
        assert!(p.flag("hasInventory"), "default true");
        assert!(!p.flag("hasRetail"), "default false");
        // A card made before the flag keeps the transport the modules offered it.
        assert!(p.flag("hasTransport"), "default true for an old card");
        assert!(!p.is_fop());
        let fop = profile(json!({"edrpou": "3111111116"}));
        assert!(fop.is_fop(), "10-digit code without kind is a ФОП");
        assert_eq!(fop.value("taxSystem"), json!("GENERAL"));
        // A ФОП card without the flag has no fixed assets; a legal entity's old card has
        assert!(!fop.flag("hasFixedAssets"), "a ФОП without the key");
        assert!(p.flag("hasFixedAssets"), "an old card of a legal entity");
        let mut says = Map::new();
        says.write(ORG.kind, crate::accounting::catalogs::OrgKind::Fop);
        says.write(ORG.has_fixed_assets, true);
        complete_profile(&mut says).unwrap();
        assert!(
            OrgProfile::from_data(&says).flag("hasFixedAssets"),
            "a ФОП that says so"
        );
    }
}
