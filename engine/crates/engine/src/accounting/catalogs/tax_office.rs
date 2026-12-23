//! `tax_office` (наказ № 729): the register of territorial bodies of ДПС (`SPR_STI`). Its cards
//! come with the `engine.tax_offices` set of the reference data pack; the pack builder, not the
//! program, reads the `SPR_STI.XML` file (windows-1251).

use chrono::NaiveDate;
use serde::Serialize;

use super::checks::data_error;
use crate::catalog::{CatalogItem, CatalogType};
use crate::error::{FieldError, Result};
use crate::meta::CatalogTypeMeta;
use crate::platform::reference::{CatalogRow, ReferenceSetDef, RowType, SetRow, SetTarget};
use crate::posting::PostingReads;
use crate::typed::{CardDraft, CatalogFields, CatalogInvariants, FieldSet};

/// The data of an `engine.tax_offices` set row (schema 1). The key is the 4-digit `C_STI`, and the
/// name is `NAME_STI`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaxOfficeRow {
    pub c_reg: u32,
    pub c_raj: u32,
    #[serde(default)]
    pub t_sti: Option<u32>,
    pub region_name: String,
    pub district_name: String,
}

/// The tax office set: the cards of the [`TAX_OFFICE`] catalog.
pub const TAX_OFFICES_SET: ReferenceSetDef = ReferenceSetDef {
    code: "engine.tax_offices",
    label: "Податкові інспекції (ДПІ)",
    schema: 1,
    target: SetTarget::Catalog {
        catalog: TAX_OFFICE,
        map: tax_office_cards,
    },
    rows: RowType::of::<TaxOfficeRow>(),
    check: Some(check_tax_offices),
};

/// The codes of a row: `(C_REG, C_RAJ)`.
fn codes_of(r: &SetRow) -> Option<(u64, u64)> {
    Some((r.data.get("cReg")?.as_u64()?, r.data.get("cRaj")?.as_u64()?))
}

/// The rule of наказ № 729: `C_STI = C_REG · 100 + C_RAJ`; the key is the 4-digit `C_STI`.
fn check_tax_offices(rows: &[SetRow]) -> Vec<String> {
    rows.iter()
        .filter_map(|r| {
            let ok =
                codes_of(r).is_some_and(|(reg, raj)| r.key == format!("{:04}", reg * 100 + raj));
            (!ok).then(|| {
                format!(
                    "код {}: не дорівнює C_REG·100 + C_RAJ з нулями зліва",
                    r.key
                )
            })
        })
        .collect()
}

/// The tax office cards: each row's data and dates.
fn tax_office_cards(rows: &[SetRow]) -> std::result::Result<Vec<CatalogRow>, String> {
    rows.iter()
        .map(|r| {
            let mut data = r.data.clone();
            super::kved::dates_of(r, &mut data);
            Ok(CatalogRow {
                code: r.key.clone(),
                name: r.name.clone(),
                data,
            })
        })
        .collect()
}

/// One territorial body of ДПС.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaxOffice {
    /// `C_STI` = `C_REG` · 100 + `C_RAJ`.
    pub c_sti: u32,
    pub c_reg: u32,
    pub c_raj: u32,
    pub t_sti: u32,
    pub name: String,
    pub region_name: String,
    pub district_name: String,
}

impl TaxOffice {
    /// Catalog code: `C_STI` zero-padded to 4 digits (as in the file name, наказ № 729).
    pub fn code(&self) -> String {
        format!("{:04}", self.c_sti)
    }
}

impl TaxOffice {
    /// The office of a catalog card: `None` if the card has no register codes; a damaged card gives
    /// an error on its field.
    pub fn of_card(item: &CatalogItem) -> Result<Option<TaxOffice>> {
        let d = item.data_draft::<TaxOfficeData>().strict()?;
        // saturate: a code out of range is no code of the register (the card then has none)
        let num = |v: i64| u32::try_from(v).ok();
        let office = || -> Option<TaxOffice> {
            let (c_reg, c_raj) = (num(d.c_reg?)?, num(d.c_raj?)?);
            Some(TaxOffice {
                c_sti: item.code.trim().parse().ok()?,
                c_reg,
                c_raj,
                // saturate: an office of the register without its type: the code 0 of the register
                t_sti: d.t_sti.and_then(num).unwrap_or(0),
                name: item.name.clone(),
                // saturate: an office without a region name has a blank one
                region_name: d.region_name.clone().unwrap_or_default(),
                // saturate: an office without a district name has a blank one
                district_name: d.district_name.clone().unwrap_or_default(),
            })
        };
        Ok(office())
    }
}

/// The code of the tax office catalog (SPR_STI).
pub const TAX_OFFICE: &str = "tax_office";

crate::catalog_kind!(
    /// «Податкова інспекція» (SPR_STI).
    pub TaxOfficeCatalog = TAX_OFFICE
);

crate::typed_catalog!(TaxOfficeCatalog => TaxOfficeData);

/// The card of a tax office (`tax_office.data`, SPR_STI).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct TaxOfficeData {
    #[field(label = "Код області (C_REG)", plain)]
    pub c_reg: i64,
    #[field(label = "Код району (C_RAJ)", plain)]
    pub c_raj: i64,
    #[field(label = "Тип органу (T_STI)", plain)]
    pub t_sti: Option<i64>,
    #[field(label = "Область", summary)]
    pub region_name: Option<String>,
    #[field(label = "Район")]
    pub district_name: Option<String>,
    #[field(label = "Діє з")]
    pub valid_from: Option<NaiveDate>,
    #[field(label = "Діє до")]
    pub valid_to: Option<NaiveDate>,
}

pub(super) struct TaxOfficeType;

impl CatalogType for TaxOfficeType {
    fn meta(&self) -> CatalogTypeMeta {
        // The official classifier SPR_STI of the ДПС (the set `engine.tax_offices` of the pack):
        // items are not invented from a picker.
        CatalogTypeMeta::of(TAX_OFFICE, "Податкова інспекція", "Податкові інспекції")
            // The code of SPR_STI, next to «Код області (C_REG)» and «Код району (C_RAJ)».
            .code_label("Код ДПІ (C_STI)")
            .search_by(&[
                "code",
                "name",
                <TaxOfficeData as FieldSet>::F.region_name.name(),
                <TaxOfficeData as FieldSet>::F.district_name.name(),
            ])
            .presentation("{code} {name}")
            .not_creatable()
            .data_of::<TaxOfficeData>()
    }
}

/// Tax office card invariants, checked on its data (the platform runs them with the generic card
/// checks, leaving out the values those checks reject): the region and district codes, and the
/// office code built from them.
impl CatalogInvariants for TaxOfficeCatalog {
    type Reading = CardDraft<TaxOfficeCatalog>;

    fn check(
        card: &Self::Reading,
        _ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        // A malformed code refuses as the strict reading did (`read(…)?`).
        card.strict_problems()?;
        let item = &card.item;
        let f = <TaxOfficeData as FieldSet>::F;
        // saturate: an office without the code of the region: 0 of the register (none)
        let reg = card.data.c_reg.unwrap_or(0);
        // saturate: an office without the code of the district: 0 of the register (none)
        let raj = card.data.c_raj.unwrap_or(0);
        if !(0..=99).contains(&reg) {
            errors.push(data_error(f.c_reg, "Код області — від 0 до 99"));
        }
        if !(0..=99).contains(&raj) {
            errors.push(data_error(f.c_raj, "Код району — від 0 до 99"));
        }
        if errors.is_empty() && item.code != format!("{:04}", reg * 100 + raj) {
            errors.push(FieldError::new(
                "code",
                format!(
                    "Код інспекції — C_REG·100 + C_RAJ з нулями зліва: {:04}",
                    reg * 100 + raj
                ),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(key: &str, reg: u32, raj: u32) -> SetRow {
        SetRow::of(
            key,
            "ГОЛОВНЕ УПРАВЛІННЯ ДПС У М. КИЄВІ",
            &TaxOfficeRow {
                c_reg: reg,
                c_raj: raj,
                t_sti: Some(1),
                region_name: "М.КИЇВ".into(),
                district_name: "М.КИЇВ".into(),
            },
        )
        .unwrap()
    }

    #[test]
    fn the_code_is_built_of_the_region_and_the_district() {
        assert!(check_tax_offices(&[row("2650", 26, 50), row("0101", 1, 1)]).is_empty());
        assert_eq!(check_tax_offices(&[row("2651", 26, 50)]).len(), 1);
        let card = &tax_office_cards(&[row("2650", 26, 50)]).unwrap()[0];
        let item = CatalogItem {
            code: card.code.clone(),
            data: card.data.clone(),
            ..CatalogItem::new(TAX_OFFICE, &card.name)
        };
        let office = TaxOffice::of_card(&item).unwrap().unwrap();
        assert_eq!(
            (office.c_sti, office.c_reg, office.c_raj, office.t_sti),
            (2650, 26, 50, 1)
        );
        assert_eq!(office.code(), "2650");
    }
}
