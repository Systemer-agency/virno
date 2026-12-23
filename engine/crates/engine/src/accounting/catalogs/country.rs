//! `country` «Країни світу (ПК КС)»: the state list of country codes for statistical purposes as
//! **dated reference data**, like the classifier of kinds of activity (`kved`). Its 251 items come
//! with the `engine.countries` set of the reference data pack; they are not typed in.
//!
//! The list: «Перелік кодів країн світу для статистичних цілей» (ПК КС), наказ Держстату від
//! 08.01.2020 № 32 (зі змінами наказів від 02.03.2021 № 43 і від 23.12.2022 № 356 — лише
//! преамбула); it repealed the «Класифікація країн світу» (наказ від 30.12.2013 № 426). The codes
//! are those of ISO 3166-1 (alpha-2, alpha-3, numeric) and two national rows: 680 «Сарк» (no letter
//! codes, so its key is the numeric code) and 900 ZK «Вільна економічна зона "Крим"». Form 9-ЗЕЗ
//! takes the short name (гр. В) and the numeric code (гр. Г) of a nonresident's country
//! (Роз'яснення Держстату щодо показників форми № 9-ЗЕЗ від 09.06.2025, розд. ІІ п. 4), so the
//! counterparty card keeps the alpha-2 code (`counterparty.country`) and the reports read the rest
//! from here.

use chrono::NaiveDate;
use serde_json::json;

use crate::catalog::CatalogType;
use crate::error::{FieldError, Result};
use crate::fields::Row;
use crate::meta::{CatalogTypeMeta, FieldSemantic};
use crate::platform::reference::{CatalogRow, ReferenceSetDef, RowType, SetRow, SetTarget};
use crate::posting::PostingReads;
use crate::typed::{CardDraft, CatalogFields, CatalogInvariants, FieldSet};

/// Code of the country catalog.
pub const COUNTRY_CATALOG: &str = "country";
/// Ukraine's alpha-2 code: the country of every resident, and never a country in the form 9-ЗЕЗ
/// (Роз'яснення, розд. II п. 4: «не містять … "Україна" … "804"»).
pub const UKRAINE: &str = "UA";

/// The data of a row of the `engine.countries` set (schema 1). The key is the alpha-2 code (the
/// numeric code for a row without letter codes, 680 «Сарк»), and the name is the short name (гр. В
/// of 9-ЗЕЗ).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CountryRow {
    /// The numeric code, 3 digits with the leading zeros (`004`).
    pub numeric: String,
    pub alpha3: String,
    pub official_name: String,
    pub name_en: String,
    /// The edition code of the list (`PKKS_2020`).
    pub edition: String,
    pub edition_label: String,
}

/// The country set: the cards of the [`COUNTRY_CATALOG`] catalog.
pub const COUNTRIES_SET: ReferenceSetDef = ReferenceSetDef {
    code: "engine.countries",
    label: "Країни світу",
    schema: 1,
    target: SetTarget::Catalog {
        catalog: COUNTRY_CATALOG,
        map: country_cards,
    },
    rows: RowType::of::<CountryRow>(),
    check: None,
};

/// Whether the numeric code is of ISO 3166-1: the two national rows of ПК КС (680 «Сарк», 900 «ВЕЗ
/// "Крим"») are not (a rule of the list, not data of a row).
pub fn iso_standard(numeric: &str) -> bool {
    !matches!(numeric, "680" | "900")
}

/// The cards of the countries: the data of the row, whether its codes are of ISO, its dates.
fn country_cards(rows: &[SetRow]) -> std::result::Result<Vec<CatalogRow>, String> {
    rows.iter()
        .map(|r| {
            let mut data = r.data.clone();
            data.insert("isoStandard".into(), json!(iso_standard(r.text("numeric"))));
            super::kved::dates_of(r, &mut data);
            Ok(CatalogRow {
                code: r.key.clone(),
                name: r.name.clone(),
                data,
            })
        })
        .collect()
}

/// A country from the database's catalog: what print and XML name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CountryCard {
    pub code: String,
    /// The short name (гр. В of 9-ЗЕЗ).
    pub name: String,
    pub numeric: String,
    pub alpha3: String,
    pub name_en: String,
}

/// The country with the alpha-2 `code` in the database's catalog. `None` if there is no such card:
/// the code is unknown, or the `engine.countries` set of the reference data pack is not loaded.
pub fn country_card(reads: &dyn PostingReads, code: &str) -> Result<Option<CountryCard>> {
    let Some(item) = reads.catalog_by_code(COUNTRY_CATALOG, code)? else {
        return Ok(None);
    };
    let d = item.data_draft::<CountryData>().strict()?;
    Ok(Some(CountryCard {
        code: item.code,
        name: item.name,
        // saturate: a card of the set has its codes; a card without them names none
        numeric: d.numeric.unwrap_or_default(),
        // saturate: as above
        alpha3: d.alpha3.unwrap_or_default(),
        // saturate: as above
        name_en: d.name_en.unwrap_or_default(),
    }))
}

/// A counterparty's country from its card data: a nonresident's alpha-2 code (`country`), Ukraine
/// for a resident (every other kind). `None` for a nonresident without a country.
pub fn counterparty_country(data: &Row) -> Result<Option<String>> {
    let d = super::CounterpartyData::read_draft(data).strict()?;
    if d.kind != Some(super::CounterpartyKind::Nonresident) {
        return Ok(Some(UKRAINE.to_string()));
    }
    let Some(code) = d.country else {
        return Ok(None);
    };
    let code = code.code().trim();
    Ok((!code.is_empty()).then(|| code.to_uppercase()))
}

crate::catalog_kind!(
    /// «Країна» (ПК КС): the marker of the `country` catalog; a country code in a card is a
    /// `Code<CountryCatalog>`.
    pub CountryCatalog = COUNTRY_CATALOG
);

crate::typed_catalog!(CountryCatalog => CountryData);

/// The card of a country of the list (`country.data`, ПК КС).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct CountryData {
    #[field(label = "Цифровий код", semantic(FieldSemantic::Code), summary)]
    pub numeric: Option<String>,
    #[field(label = "Літерний код (3 літери)", semantic(FieldSemantic::Code))]
    pub alpha3: Option<String>,
    #[field(label = "Офіційна назва")]
    pub official_name: Option<String>,
    #[field(label = "Назва англійською")]
    pub name_en: Option<String>,
    #[field(label = "Коди ISO 3166-1")]
    pub iso_standard: bool,
    #[field(label = "Код редакції")]
    pub edition: Option<String>,
    #[field(label = "Редакція класифікатора")]
    pub edition_label: Option<String>,
    #[field(label = "Діє з")]
    pub valid_from: Option<NaiveDate>,
    #[field(label = "Діє до")]
    pub valid_to: Option<NaiveDate>,
}

pub(super) struct CountryType;

impl CatalogType for CountryType {
    fn meta(&self) -> CatalogTypeMeta {
        // The official list (the set `engine.countries` of the pack): items are not invented.
        CatalogTypeMeta::of(
            COUNTRY_CATALOG,
            "Країна світу (ПК КС)",
            "Країни світу (ПК КС)",
        )
        // The code is the alpha-2 code of ISO 3166-1, next to «Літерний код (3 літери)».
        .code_label("Літерний код (2 літери)")
        .search_by(&[
            "code",
            "name",
            <CountryData as FieldSet>::F.numeric.name(),
            <CountryData as FieldSet>::F.alpha3.name(),
            <CountryData as FieldSet>::F.official_name.name(),
            <CountryData as FieldSet>::F.name_en.name(),
        ])
        .presentation("{code} {name}")
        .not_creatable()
        .data_of::<CountryData>()
    }
}

/// The invariants of a country card: the code is the alpha-2 code of ISO 3166-1 or the numeric
/// code of ПК КС.
impl CatalogInvariants for CountryCatalog {
    type Reading = CardDraft<CountryCatalog>;

    fn check(
        card: &Self::Reading,
        _ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let item = &card.item;
        let c = item.code.as_bytes();
        let ok = (c.len() == 2 && c.iter().all(u8::is_ascii_uppercase))
            || (c.len() == 3 && c.iter().all(u8::is_ascii_digit));
        if !ok {
            errors.push(FieldError::new(
                "code",
                format!(
                    "Код країни «{}» — дві латинські літери за ISO 3166-1 (наприклад, US) або цифровий код ПК КС",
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

    #[test]
    fn the_national_rows_are_not_of_iso() {
        let row = |key: &str, numeric: &str| {
            SetRow::of(
                key,
                key,
                &CountryRow {
                    numeric: numeric.into(),
                    alpha3: String::new(),
                    official_name: String::new(),
                    name_en: String::new(),
                    edition: "PKKS_2020".into(),
                    edition_label: "ПК КС 2020".into(),
                },
            )
            .unwrap()
        };
        let cards = country_cards(&[row("680", "680"), row("US", "840")]).unwrap();
        assert_eq!(cards[0].data["isoStandard"], json!(false));
        assert_eq!(cards[1].data["isoStandard"], json!(true));
    }

    #[test]
    fn the_country_of_a_counterparty() {
        let row = |v: serde_json::Value| -> Row { serde_json::from_value(v).unwrap() };
        assert_eq!(
            counterparty_country(&row(json!({"kind": "LEGAL"})))
                .unwrap()
                .as_deref(),
            Some("UA")
        );
        assert_eq!(
            counterparty_country(&row(json!({"kind": "NONRESIDENT", "country": "us"})))
                .unwrap()
                .as_deref(),
            Some("US")
        );
        assert_eq!(
            counterparty_country(&row(json!({"kind": "NONRESIDENT"}))).unwrap(),
            None
        );
    }
}
