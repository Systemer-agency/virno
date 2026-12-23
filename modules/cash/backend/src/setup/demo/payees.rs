//! The tax payee details of the demo enterprises (a setup part of every template): the real
//! accounts from the lists of ГУ ДПС у м. Києві for the demo address's district. They are the set
//! `cash.kyiv_payees` of the reference data pack, with its sources and the dates they were read
//! (the demo data have real accounts too, and like the other data they are kept out of the code).
//! Without the set the demo enterprise has no payee for these taxes, like a real database before
//! the accountant enters one.
//!
//! An account of the Treasury is a setting in the card of a tax, not a norm: the product seeds only
//! the accounts of м. Київ for the city as a whole (the military levy, the VAT, the ЄСВ of an
//! employer; `engine::accounting::cash::treasury`), so a real database asks the accountant for the
//! payee of the PDFO, the profit tax, the single tax and the ЄСВ за себе. The demo enterprise
//! enters them as its accountant would (`catalog.save` of the card) before its first payment. The
//! district is the one of the КАТОТТГ in the organization card, which its address also names.

use engine::core_catalogs::TaxData;
use engine::demo::{Demo, DemoPart};
use engine::kinds::Tax;
use engine::prelude::*;
use engine::typed::{Kind, TypedRow};
use serde::Serialize;

/// The params of `catalog.get`.
#[derive(Serialize)]
struct CatalogGet {
    #[serde(rename = "type")]
    catalog_type: &'static str,
    id: Id,
}

/// The params of `catalog.save` of a stored card.
#[derive(Serialize)]
struct CatalogSave<'a> {
    #[serde(rename = "type")]
    catalog_type: &'static str,
    item: SavedItem<'a>,
}

/// The card of [`CatalogSave`].
#[derive(Serialize)]
struct SavedItem<'a> {
    id: Id,
    name: &'a Value,
    data: Value,
}

/// The data of a row of the set `cash.kyiv_payees` (schema 1): the key is `<district>/<tax>` and
/// the name is the payee.
#[derive(
    Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KyivPayeeRow {
    /// The district of Kyiv («Голосіївський»; «м. Київ» — the account of the city).
    pub district: String,
    /// The code of the card of the tax (`pdfo`).
    pub tax: String,
    /// The ЄДРПОУ of the payee.
    pub payee_code: String,
    pub iban: String,
}

/// The set of the districts' payees (a table in the database), used by the demo templates only.
pub const KYIV_PAYEES_SET: engine::platform::reference::ReferenceSetDef =
    engine::platform::reference::ReferenceSetDef {
        code: "cash.kyiv_payees",
        label: "Отримувачі податків районів м. Києва (демо)",
        schema: 1,
        target: engine::platform::reference::SetTarget::Table,
        rows: engine::platform::reference::RowType::of::<KyivPayeeRow>(),
        check: Some(check_payees),
    };

/// The rows of the set in a database.
const KYIV_PAYEES: engine::platform::reference::RefSet<KyivPayeeRow> =
    engine::platform::reference::RefSet::new("cash.kyiv_payees");

/// The key is `<district>/<tax>` of the row, the IBAN a valid one, the ЄДРПОУ a right code.
fn check_payees(rows: &[engine::platform::reference::SetRow]) -> Vec<String> {
    rows.iter()
        .filter(|r| {
            r.key != format!("{}/{}", r.text("district"), r.text("tax"))
                || !engine::core_catalogs::iban_is_valid(r.text("iban"))
                || kernel::requisites::check_edrpou(r.text("payeeCode")).is_err()
        })
        .map(|r| {
            format!(
                "рядок «{}»: ключ — «<район>/<податок>», правильні IBAN і ЄДРПОУ",
                r.key
            )
        })
        .collect()
}

/// The district of the whole city in the data file (the account of ГУ ДПС у м. Києві for the
/// ЄСВ за себе has no district).
const CITY: &str = "м. Київ";

/// The order of the setup part: after the organization, before the first payment.
const ORDER: u32 = 13;

/// For each template: its code, the Kyiv district of its address, and the taxes it pays without a
/// counterparty whose payee the product does not seed.
const TEMPLATES: &[(&str, &str, &[&str])] = &[
    ("demo_trade", "Голосіївський", LEGAL),
    ("demo_trade_retail", "Голосіївський", LEGAL),
    ("demo_production", "Печерський", LEGAL),
    ("demo_it_diia", "Печерський", LEGAL),
    (
        "demo_fop3",
        "Голосіївський",
        &["pdfo", "single_tax_fop", "esv_self"],
    ),
];

/// The taxes of a legal entity on the general system that the product leaves without a payee (for
/// the ЄСВ of an employer the product provides the city account of ГУ ДПС у м. Києві).
const LEGAL: &[&str] = &["pdfo", "profit_tax"];

/// A payee of a tax.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Payee {
    name: String,
    code: String,
    iban: String,
}

/// The account of `tax` for `district` in the database's set: the district's own, otherwise the
/// city's; `None` if there is none (or the set is not loaded).
fn payee_of(reads: &dyn engine::BoundedReads, district: &str, tax: &str) -> Result<Option<Payee>> {
    for d in [district, CITY] {
        if let Some(r) = KYIV_PAYEES
            .of_key(reads, &format!("{d}/{tax}"))?
            .into_iter()
            .next()
        {
            return Ok(Some(Payee {
                name: r.name,
                code: r.data.payee_code,
                iban: r.data.iban,
            }));
        }
    }
    Ok(None)
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.reference_sets(&[KYIV_PAYEES_SET]);
    for (template, _, _) in TEMPLATES {
        m.demo(DemoPart::setup(
            template,
            ORDER,
            "Реквізити отримувачів податків",
            fill,
        ));
    }
}

/// Writes the payee of each tax of the template into its card.
fn fill(demo: &mut Demo<'_, '_>) -> Result<()> {
    let Some((_, district, taxes)) = TEMPLATES.iter().find(|(t, _, _)| *t == demo.template) else {
        return Ok(());
    };
    for tax in *taxes {
        // Without the set of the pack the card keeps no payee: the accountant enters it.
        let Some(p) = payee_of(&*demo.ctx, district, tax)? else {
            continue;
        };
        let id = demo.by_code(Tax::CODE, tax)?;
        let get = CatalogGet {
            catalog_type: Tax::CODE,
            id,
        };
        let mut card = demo.call("catalog.get", serde_json::to_value(get)?)?;
        let mut data = match card["data"].take() {
            Value::Object(row) => row,
            Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::String(_)
            | Value::Array(_) => Row::new(),
        };
        let f = TaxData::F;
        data.write(f.payee_name, p.name);
        data.write(f.payee_code, p.code);
        data.write(f.payee_iban, p.iban);
        let save = CatalogSave {
            catalog_type: Tax::CODE,
            item: SavedItem {
                id,
                name: &card["name"],
                data: Value::Object(data),
            },
        };
        demo.call("catalog.save", serde_json::to_value(save)?)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_checked() {
        let row = |key: &str, iban: &str| {
            engine::platform::reference::SetRow::of(
                key,
                "ГУК у м.Києві/Печерс.р-н/11010100",
                &KyivPayeeRow {
                    district: "Печерський".into(),
                    tax: "pdfo".into(),
                    payee_code: "37993783".into(),
                    iban: iban.into(),
                },
            )
            .unwrap()
        };
        assert!(
            check_payees(&[row("Печерський/pdfo", "UA378999980333179340000026007")]).is_empty()
        );
        assert_eq!(
            check_payees(&[row("Печерський/esv", "UA378999980333179340000026007")]).len(),
            1
        );
        assert_eq!(
            check_payees(&[row("Печерський/pdfo", "UA378999980333179340000026008")]).len(),
            1
        );
    }
}
