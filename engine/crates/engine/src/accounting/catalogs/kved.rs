//! `kved` «Класифікатор видів економічної діяльності (КВЕД)»: the state classifier ДК 009:2010 as
//! **dated reference data**, like the register of tax offices. Its items are the 615 classes
//! (`NN.NN`) of the classifier. They come from the `engine.kved` set of the reference data pack,
//! not from the code, and are not typed in.
//!
//! The classifier: ДК 009:2010 «Класифікація видів економічної діяльності», наказ
//! Держспоживстандарту від 11.10.2010 № 457 (зі змінами наказу від 29.11.2010 № 530), чинний з
//! 01.01.2012. NACE 2.1-UA takes effect on 01.01.2027 (наказ Держстату від 28.10.2025 № 191,
//! перводжерело ukrstat.gov.ua), but no act ends ДК 009:2010: under the plan of наказ Держстату від
//! 25.12.2025 № 244 both classifications apply during 2027 (secondary sources), so the edition has
//! no end date until such an act is known. The edition and its dates are data of every row of the
//! set (`edition`, `editionLabel`, `validFrom`, `validTo`), so the next edition is added as data
//! next to this one.
//!
//! The kinds of activity of an organization are its `activities` table (one of them is the main
//! one). There is no free-text «КВЕД» field or format checker.

use chrono::NaiveDate;
use serde_json::{Map, json};

use crate::catalog::{CatalogItem, CatalogType};
use crate::error::{FieldError, Result};
use crate::meta::{CatalogTypeMeta, FieldSemantic};
use crate::platform::reference::{CatalogRow, ReferenceSetDef, RowType, SetRow, SetTarget};
use crate::posting::PostingReads;
use crate::typed::{CardDraft, CatalogFields, CatalogInvariants, FieldSet};

/// Code of the catalog of the kinds of economic activity.
pub const KVED: &str = "kved";

/// The data of a row of the set `engine.kved` (schema 1): the key is the class `NN.NN`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KvedRow {
    pub section: String,
    pub section_name: String,
    pub group: String,
    pub group_name: String,
    /// The edition code of the classifier (`DK009_2010`).
    pub edition: String,
    /// Its label (`ДК 009:2010`).
    pub edition_label: String,
}

/// The set of КВЕД classes: the cards of the [`KVED`] catalog.
pub const KVED_SET: ReferenceSetDef = ReferenceSetDef {
    code: "engine.kved",
    label: "КВЕД",
    schema: 1,
    target: SetTarget::Catalog {
        catalog: KVED,
        map: kved_cards,
    },
    rows: RowType::of::<KvedRow>(),
    check: None,
};

/// The dates of a row of a classifier as the fields of its card (`validFrom`, `validTo`).
pub(crate) fn dates_of(row: &SetRow, m: &mut Map<String, serde_json::Value>) {
    if let Some(from) = row.valid_from {
        m.insert("validFrom".into(), json!(from));
    }
    if let Some(to) = row.valid_to {
        m.insert("validTo".into(), json!(to));
    }
}

/// The class cards: each row's data and dates.
fn kved_cards(rows: &[SetRow]) -> std::result::Result<Vec<CatalogRow>, String> {
    rows.iter()
        .map(|r| {
            let mut data = r.data.clone();
            dates_of(r, &mut data);
            Ok(CatalogRow {
                code: r.key.clone(),
                name: r.name.clone(),
                data,
            })
        })
        .collect()
}

/// The edition dates of a class in the catalog: `validFrom`, `validTo`.
pub fn kved_validity(item: &CatalogItem) -> Result<(Option<NaiveDate>, Option<NaiveDate>)> {
    let d = item.data_draft::<KvedData>().strict()?;
    Ok((d.valid_from, d.valid_to))
}

/// Whether a class of the catalog is in force on `on` (`validFrom` ≤ `on` ≤ `validTo`).
pub fn kved_in_force(item: &CatalogItem, on: NaiveDate) -> Result<bool> {
    let (from, to) = kved_validity(item)?;
    Ok(from.is_none_or(|f| f <= on) && to.is_none_or(|t| on <= t))
}

crate::typed_catalog!(crate::kinds::Kved => KvedData);

/// The card of a class of the classifier КВЕД (`kved.data`, ДК 009:2010).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct KvedData {
    #[field(label = "Секція", semantic(FieldSemantic::Code), summary)]
    pub section: Option<String>,
    #[field(label = "Назва секції")]
    pub section_name: Option<String>,
    #[field(label = "Група", semantic(FieldSemantic::Code))]
    pub group: Option<String>,
    #[field(label = "Назва групи")]
    pub group_name: Option<String>,
    #[field(label = "Код редакції")]
    pub edition: Option<String>,
    #[field(label = "Редакція класифікатора")]
    pub edition_label: Option<String>,
    #[field(label = "Діє з")]
    pub valid_from: Option<NaiveDate>,
    #[field(label = "Діє до")]
    pub valid_to: Option<NaiveDate>,
}

pub(super) struct KvedType;

impl CatalogType for KvedType {
    fn meta(&self) -> CatalogTypeMeta {
        // The official classifier (the set `engine.kved` of the pack): items are not invented.
        CatalogTypeMeta::of(
            KVED,
            "Вид економічної діяльності (КВЕД)",
            "Класифікатор видів економічної діяльності (КВЕД)",
        )
        // The code is the class of ДК 009:2010.
        .code_label("Код КВЕД")
        .search_by(&["code", "name", <KvedData as FieldSet>::F.group_name.name()])
        .presentation("{code} {name}")
        .not_creatable()
        .data_of::<KvedData>()
    }
}

/// The invariants of a class of КВЕД: the code has the form NN.NN (ДК 009:2010).
impl CatalogInvariants for crate::kinds::Kved {
    type Reading = CardDraft<crate::kinds::Kved>;

    fn check(
        card: &Self::Reading,
        _ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let item = &card.item;
        let b = item.code.as_bytes();
        let ok =
            // not-a-norm: technical: the «NN.NN» format of a КВЕД code, that is, where the digits
            // are in the text
            b.len() == 5 && b[2] == b'.' && [0, 1, 3, 4].iter().all(|&i| b[i].is_ascii_digit());
        if !ok {
            errors.push(FieldError::new(
                "code",
                format!(
                    "Код класу КВЕД «{}» має формат NN.NN, наприклад 62.01 (ДК 009:2010)",
                    item.code
                ),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(key: &str, to: Option<NaiveDate>) -> SetRow {
        SetRow {
            valid_from: Some(kernel::date!(2012, 1, 1)),
            valid_to: to,
            ..SetRow::of(
                key,
                "Комп'ютерне програмування",
                &KvedRow {
                    section: "J".into(),
                    section_name: "Інформація та телекомунікації".into(),
                    group: "62.0".into(),
                    group_name: "Комп'ютерне програмування, консультування".into(),
                    edition: "DK009_2010".into(),
                    edition_label: "ДК 009:2010".into(),
                },
            )
            .unwrap()
        }
    }

    #[test]
    fn a_row_of_the_set_is_a_card_of_the_class() {
        let def = KVED_SET;
        let entry_rows = [row("62.01", None)];
        let card = &kved_cards(&entry_rows).unwrap()[0];
        assert_eq!(
            (card.code.as_str(), card.data["section"].as_str()),
            ("62.01", Some("J"))
        );
        assert_eq!(card.data["validFrom"], json!("2012-01-01"));
        assert!(def.rows.check(&entry_rows[0].data).is_ok());
        let mut bad = entry_rows[0].data.clone();
        bad.insert("extra".into(), json!(1));
        assert!(def.rows.check(&bad).is_err(), "an unknown field is refused");
    }

    #[test]
    fn in_force_by_the_dates_of_the_edition() {
        let card = |to| CatalogItem {
            code: "62.01".into(),
            data: kved_cards(&[row("62.01", to)]).unwrap()[0].data.clone(),
            ..CatalogItem::new(KVED, "x")
        };
        let item = card(None);
        assert!(kved_in_force(&item, kernel::date!(2026, 12, 31)).unwrap());
        // Not ended on 31.12.2026: both classifications apply in 2027.
        assert!(kved_in_force(&item, kernel::date!(2027, 1, 1)).unwrap());
        assert!(kved_in_force(&item, kernel::date!(2027, 12, 31)).unwrap());
        assert!(!kved_in_force(&item, kernel::date!(2011, 12, 31)).unwrap());
        // An edition with an end date.
        let ended = card(Some(kernel::date!(2027, 12, 31)));
        assert!(!kved_in_force(&ended, kernel::date!(2028, 1, 1)).unwrap());
    }
}
