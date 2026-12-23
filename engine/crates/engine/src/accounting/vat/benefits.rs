//! The VAT benefits for whose operations the law switches off п. 198.5 and / or ст. 199 ПКУ. The
//! core's norm-list `vat_benefit_exclusions` names them by the code of the ДПС handbooks of tax
//! benefits (графа 9 of the tax invoice, графа 3 of table 2 of Д4: [`super::is_vat_benefit_code`]),
//! with the norm and what is switched off, on a date.
//!
//! **Basis** (ПКУ ред. від 01.11.2026; the built-in versions name the act and the date of each):
//!
//! * пп. «б» п. 198.5: the liabilities for goods used «в операціях, звільнених від оподаткування …
//!   (крім випадків проведення операцій, передбачених підпунктом 197.1.28 … та операцій,
//!   передбачених пунктом 197.11 …)»;
//! * п. 199.6: «Правила цієї статті не застосовуються в разі: … проведення операцій, передбачених
//!   підпунктом 197.1.28 пункту 197.1, пунктами 197.11 та 197.24 статті 197»;
//! * підрозд. 2 розд. XX: п. 26 (програми Глобального фонду), останній абзац п. 32 («У разі
//!   здійснення операцій, звільнених … відповідно до підпунктів 4 і 5 цього пункту, положення
//!   пункту 198.5 статті 198 та статті 199 цього Кодексу не застосовуються щодо таких операцій» —
//!   товари оборонного призначення), абз. 2 п. 46 (п. 198.5 і п. 199.1), п. 99 use the same words;
//!   the benefits that ended (п. 38-1, 45, 70, 71) have no code in the handbooks of 2024 and 2026.
//!
//! The caller determines which code an operation bears: a contract without VAT names it
//! ([`contract_benefit_code`]), and for an item exempt by its card, the card does. The exclusion is
//! data with a date of effect: a new law means a new version of the list, not a change of the code.
//!
//! **A contract condition**: from 03.05.2023 to 25.12.2025 the last paragraph of п. 32 (Закон
//! № 3019-IX) excluded п. 198.5 and ст. 199 for пп. 4 і 5 only «в частині постачання товарів за
//! державними контрактами (договорами) з оборонних закупівель». The benefit code does not show
//! this, so such a row of the list bears `defenceContractOnly`, and the exclusion applies only to
//! an operation under a contract marked «Державний контракт з оборонних закупівель»
//! (`contract.defenceStateContract`, [`contract_is_defence_state`]). Every reader states whether
//! its operation is under such a contract ([`exclusion`] takes it), so none can forget the
//! condition.

use kernel::{Date, Id};

use crate::accounting::catalogs::{ContractData, ItemData};
use crate::accounting::chart::acc::Contract;
use crate::accounting::norms::keys::{NormRow, VAT_BENEFIT_EXCLUSIONS};
use crate::error::Result;
use crate::platform::ledger::norms::{NormColumn, NormUnit};
use crate::typed::{Kind, TypedRow};

/// A row of the norm-list `vat_benefit_exclusions`: the code of the benefit, its norm and what the
/// law switches off for its operations.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BenefitExclusionRow {
    /// The code in the handbook of the tax benefits (`1406…`).
    pub code: String,
    /// The norm of the exemption and of the exclusion («пп. 4 п. 32 підрозд. 2 розд. XX ПКУ»).
    pub norm: String,
    /// п. 198.5 ПКУ is not applied: goods used in the operation charge no liabilities.
    pub no_compensation: bool,
    /// ст. 199 ПКУ is not applied: the operation is not in the share of the taxable supplies.
    pub no_share: bool,
    /// The exclusion applies only to a supply under a state contract of the defence procurement
    /// (пп. 4 і 5 п. 32 from 03.05.2023 to 25.12.2025, Закон № 3019-IX).
    pub defence_contract_only: bool,
}

impl NormRow for BenefitExclusionRow {
    const COLUMNS: &'static [NormColumn] = &[
        NormColumn {
            name: "code",
            label: "Код пільги (Довідник податкових пільг ДПС)",
            unit: NormUnit::Code,
        },
        NormColumn {
            name: "norm",
            label: "Норма звільнення",
            unit: NormUnit::Code,
        },
        NormColumn {
            name: "noCompensation",
            label: "Не застосовується п. 198.5 ПКУ",
            unit: NormUnit::Flag,
        },
        NormColumn {
            name: "noShare",
            label: "Не застосовується ст. 199 ПКУ",
            unit: NormUnit::Flag,
        },
        NormColumn {
            name: "defenceContractOnly",
            label: "Лише за державним контрактом з оборонних закупівель",
            unit: NormUnit::Flag,
        },
    ];
}

/// What the law switches off for the operations of a benefit on a date ([`exclusion`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exclusion {
    pub code: String,
    pub norm: String,
    pub no_compensation: bool,
    pub no_share: bool,
}

/// The rows of the list in force on `date` (none before its first version).
pub fn exclusions_on<C: crate::posting::BoundedReads + ?Sized>(
    ctx: &C,
    date: Date,
) -> Result<Vec<BenefitExclusionRow>> {
    Ok(match VAT_BENEFIT_EXCLUSIONS.version(ctx, date)? {
        Some((rows, _)) => rows,
        None => Vec::new(),
    })
}

/// What the list in force on `date` switches off for an operation with the benefit `code`. `None`
/// means nothing: the operation is under п. 198.5 and ст. 199 like any exempt one.
/// `defence_contract` says that the operation is a supply under a state contract of the defence
/// procurement ([`contract_is_defence_state`]); a row with `defenceContractOnly` applies only then.
pub fn exclusion<C: crate::posting::BoundedReads + ?Sized>(
    ctx: &C,
    date: Date,
    code: &str,
    defence_contract: bool,
) -> Result<Option<Exclusion>> {
    let code = code.trim();
    if code.is_empty() {
        return Ok(None);
    }
    Ok(exclusions_on(ctx, date)?
        .into_iter()
        .find(|r| r.code == code)
        .filter(|r| defence_contract || !r.defence_contract_only)
        .map(|r| Exclusion {
            code: r.code,
            norm: r.norm,
            no_compensation: r.no_compensation,
            no_share: r.no_share,
        }))
}

/// The VAT benefit code of the contract `contract` (`contract.vatBenefitCode`; `None` if there is
/// no contract, it is not a contract or it has no code).
pub fn contract_benefit_code(
    ctx: &dyn crate::posting::BoundedReads,
    contract: Option<&Id>,
) -> Result<Option<String>> {
    let Some(id) = contract else {
        return Ok(None);
    };
    Ok(ctx
        .catalog_item_opt(id)?
        .filter(|c| c.catalog_type == Contract::CODE)
        .map(|c| c.data.read(ContractData::F.vat_benefit_code))
        .transpose()?
        .flatten()
        .map(|code| code.trim().to_string())
        .filter(|code| !code.is_empty()))
}

/// Whether the contract `contract` is marked «Державний контракт з оборонних закупівель»
/// (`contract.defenceStateContract`; no for a missing contract, a non-contract or a blank value).
pub fn contract_is_defence_state(
    ctx: &dyn crate::posting::BoundedReads,
    contract: Option<&Id>,
) -> Result<bool> {
    let Some(id) = contract else {
        return Ok(false);
    };
    Ok(match ctx.catalog_item_opt(id)? {
        Some(c) if c.catalog_type == Contract::CODE => c
            .data
            .read(ContractData::F.defence_state_contract)?
            .is_some_and(|flag| flag),
        Some(_) | None => false,
    })
}

/// The VAT benefit code from the card of `item` (`item.vatBenefitCode`, filled only for an item
/// exempt by its card).
pub fn item_benefit_code(
    ctx: &dyn crate::posting::BoundedReads,
    item: &Id,
) -> Result<Option<String>> {
    Ok(match ctx.catalog_item_opt(item)? {
        Some(card) => card
            .data
            .read(ItemData::F.vat_benefit_code)?
            .map(|c| c.trim().to_string())
            .filter(|c| !c.is_empty()),
        None => None,
    })
}

/// The exclusion from п. 198.5 ПКУ for an exempt use on `date` under the contract `contract` of the
/// item `item` (`None` for a document without an item card: the sale of a non-current asset). It
/// takes the code of the contract, else of the item card, that has `no_compensation` in the list on
/// that date and whose state contract condition the contract meets. `None` means that the use
/// charges the liabilities like any exempt one.
pub fn compensation_excluded(
    ctx: &dyn crate::posting::BoundedReads,
    date: Date,
    contract: Option<crate::typed::Ref<crate::kinds::Contract>>,
    item: Option<crate::typed::Ref<crate::kinds::Item>>,
) -> Result<Option<Exclusion>> {
    let contract = contract.map(|r| r.id());
    let contract = contract.as_ref();
    let item = item.map(|r| r.id());
    let item = item.as_ref();
    let code = match (contract_benefit_code(ctx, contract)?, item) {
        (Some(c), _) => Some(c),
        (None, Some(item)) => item_benefit_code(ctx, item)?,
        (None, None) => None,
    };
    let Some(code) = code else {
        return Ok(None);
    };
    let defence = contract_is_defence_state(ctx, contract)?;
    Ok(exclusion(ctx, date, &code, defence)?.filter(|e| e.no_compensation))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_reads_from_the_json_of_a_version() {
        let rows: Vec<BenefitExclusionRow> = serde_json::from_str(
            r#"[{"code": "14060514", "norm": "пп. 4 п. 32 підрозд. 2 розд. XX ПКУ", "noCompensation": true, "noShare": true, "defenceContractOnly": true}]"#,
        )
        .unwrap();
        assert_eq!(rows[0].code, "14060514");
        assert!(rows[0].no_compensation && rows[0].no_share && rows[0].defence_contract_only);
    }
}
