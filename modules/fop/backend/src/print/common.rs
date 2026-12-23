//! Helpers shared by the print forms of the module.

use engine::core_catalogs::OrganizationData;
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::{Kind, TypedRow};

/// The payer: the name for the signature and details lines.
pub(crate) fn payer(
    ctx: &PrintCtx<'_>,
    org: &Id,
    date: Date,
) -> Result<(engine::kernel::SignatoryName, Vec<Value>)> {
    let party = ctx.organization(org, date)?;
    let item = ctx.catalog_item_of(Organization::CODE, org)?;
    let f = OrganizationData::F;
    // With no tax office, or a deleted one, the line on the form is left blank.
    let office = match item.data.read(f.tax_office)? {
        Some(r) => ctx.catalog_item_opt(&r.id())?.map(|t| t.name),
        None => None,
    }
    // saturate: a blank text field of a draft prints blank, to be filled in by hand
    .unwrap_or_default();
    let info = vec![
        json!([
            if party.is_entrepreneur() {
                "Платник податку (ПІБ)"
            } else {
                "Платник податку"
            },
            if party.is_entrepreneur() {
                engine::core_catalogs::entrepreneur_person(&party.full_name)
            } else {
                party.full_name.clone()
            }
        ]),
        json!([party.code_label, party.code]),
        json!(["Податкова адреса", party.address]),
        json!(["Контролюючий орган", office]),
    ];
    // The signatory «Власне ім'я ПРІЗВИЩЕ» is the signature name on the card («ПІБ підприємця» or
    // the director), as the XML takes it (`HBOS`). For a ФОП without one, it is the person from the
    // full name without the organizational form («Фізична особа — підприємець …»), never the
    // organizational form itself.
    let signer = if !party.director_name.is_empty() {
        party.director_name.clone()
    } else if party.is_entrepreneur() {
        let full = match item.data.read_or_default(f.full_name)? {
            n if !n.trim().is_empty() => n,
            _ => item.name.clone(),
        };
        engine::kernel::SignatoryName::of(&engine::core_catalogs::entrepreneur_person(&full))
    } else {
        engine::kernel::SignatoryName::BLANK
    };
    Ok((signer, info))
}
