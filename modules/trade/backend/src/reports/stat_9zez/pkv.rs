//! ПКВ «Перелік кодів валют для статистичних цілей» (наказ Держстату від 08.01.2020 № 33, зі
//! змінами наказу від 23.12.2022 № 356 — лише преамбула) as reference data: the set `trade.pkv` of
//! the pack (165 currencies). The Держстат forms name the currency of a contract by it: 9-ЗЕЗ гр. Д
//! «Назва валюти (згідно з ПКВ)» and гр. Е «Код валюти (цифровий за ПКВ)». The working catalog
//! `currency` keeps the numeric code of ISO 4217 (`numericCode`), which is the code of ПКВ. A form
//! takes the currency name from here by that code, not from the card (the rule of the form, гр. Д
//! «згідно з ПКВ»).

use engine::BoundedReads;
use engine::platform::reference::{RefSet, ReferenceSetDef, RowType, SetRow, SetTarget};
use engine::prelude::*;

/// The data of a row of the set `trade.pkv` (schema 1): the key is the numeric code (`840`).
#[derive(
    Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PkvRow {
    /// The letter code of ISO 4217 (`USD`).
    pub alpha: String,
    pub name_en: String,
}

/// The ПКВ set (a database table).
pub const PKV_SET: ReferenceSetDef = ReferenceSetDef {
    code: "trade.pkv",
    label: "Коди валют (ПКВ)",
    schema: 1,
    target: SetTarget::Table,
    rows: RowType::of::<PkvRow>(),
    check: Some(check_pkv),
};

/// The rows of the set in a database.
pub const PKV: RefSet<PkvRow> = RefSet::new("trade.pkv");

/// Checks that the key is a three-digit numeric code and the letter code is three Latin capitals.
fn check_pkv(rows: &[SetRow]) -> Vec<String> {
    rows.iter()
        .filter(|r| {
            let alpha = r.text("alpha");
            !(r.key.len() == 3
                && r.key.bytes().all(|b| b.is_ascii_digit())
                && alpha.len() == 3
                && alpha.bytes().all(|b| b.is_ascii_uppercase()))
        })
        .map(|r| {
            format!(
                "рядок «{}»: цифровий код — 3 цифри, літерний — 3 латинські великі літери",
                r.key
            )
        })
        .collect()
}

/// One currency of ПКВ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PkvCurrency {
    /// The numeric code, 3 digits (`840`).
    pub numeric: String,
    /// The letter code of ISO 4217 (`USD`).
    pub alpha: String,
    pub name: String,
    pub name_en: String,
}

/// The ПКВ currencies of the database (empty if the set is not loaded).
pub fn pkv_currencies<C: BoundedReads + ?Sized>(reads: &C) -> Result<Vec<PkvCurrency>> {
    Ok(PKV
        .rows(reads)?
        .into_iter()
        .map(|r| PkvCurrency {
            numeric: r.key,
            alpha: r.data.alpha,
            name: r.name,
            name_en: r.data.name_en,
        })
        .collect())
}

/// The currency of ПКВ with this numeric code (`840`) or letter code (`USD`) among `all`.
pub fn pkv_currency(all: &[PkvCurrency], code: &str) -> Option<PkvCurrency> {
    let code = code.trim();
    all.iter()
        .find(|c| c.numeric == code || c.alpha.eq_ignore_ascii_case(code))
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_currency_by_either_code() {
        let all = vec![PkvCurrency {
            numeric: "826".into(),
            alpha: "GBP".into(),
            name: "Фунт стерлінгів".into(),
            name_en: "Pound Sterling".into(),
        }];
        assert_eq!(pkv_currency(&all, "826").unwrap().alpha, "GBP");
        assert_eq!(pkv_currency(&all, "gbp").unwrap().numeric, "826");
        assert!(pkv_currency(&all, "840").is_none());
    }

    #[test]
    fn the_codes_of_a_row_are_checked() {
        let row = |key: &str, alpha: &str| {
            SetRow::of(
                key,
                "x",
                &PkvRow {
                    alpha: alpha.into(),
                    name_en: "x".into(),
                },
            )
            .unwrap()
        };
        assert!(check_pkv(&[row("840", "USD")]).is_empty());
        assert_eq!(check_pkv(&[row("84", "USD"), row("840", "usd")]).len(), 2);
    }
}
