//! The base card `position` (Посади): the name of a position, which the employee card references
//! and which the signatures on the primary documents of every module print (ст. 9 Закону
//! № 996-XIV), and the position's code in the Класифікатор професій ДК 003:2010.
//!
//! mod-payroll extends the card with what the personnel records need: the profession in the
//! classifier that the code comes from (and its checks), the head of the enterprise for the notice
//! J3001005, the salary from the staff schedule, the duties and the qualification; it also seeds
//! the standard positions.

use crate::catalog::{CatalogItem, CatalogType};
use crate::error::Result;
use crate::meta::{CatalogTypeMeta, FieldSemantic};
use crate::posting::PostingReads;
use crate::typed::{CatalogFields, FieldSet, TypedRow};

/// Code of the position catalog.
pub const POSITION: &str = "position";

/// The field with the code in the Класифікатор професій ДК 003:2010.
pub const CLASSIFIER_CODE: &str = <PositionData as FieldSet>::F.classifier_code.name();

crate::catalog_kind!(
    /// «Посада».
    pub Position = POSITION
);
crate::typed_catalog!(Position => PositionData);

/// The card of a position (`position.data`): the code of the Класифікатор професій ДК
/// 003:2010; the module of the personnel records adds the rest.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct PositionData {
    #[field(
        label = "Код за Класифікатором професій",
        semantic(FieldSemantic::Code),
        summary
    )]
    pub classifier_code: Option<String>,
}

/// The base card `position`.
pub struct PositionCatalog;

impl CatalogType for PositionCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        CatalogTypeMeta::of(POSITION, "Посада", "Посади")
            // An organization with employees (a ФОП of the 1st group has none, пп. 1
            // п. 291.4 ПКУ)
            .applies(crate::platform::meta::sections::Visibility::all([
                crate::platform::meta::sections::Visibility::flag(
                    crate::platform::meta::sections::ProfileFlag::HasEmployees,
                ),
                crate::platform::meta::sections::Visibility::flag(
                    crate::platform::meta::sections::ProfileFlag::SingleTax1,
                )
                .not(),
            ]))
            // The seeded positions have codes of the program (`director`, `chief_accountant`); the
            // accountant reads the name and the code of the classifier of professions.
            .internal_codes()
            .search_by(&["code", "name", CLASSIFIER_CODE])
            // The seeded positions have codes of the program (`chief_accountant`, `driver`: the
            // demo and the cases refer to them); the accountant reads the classifier code, so the
            // column «Код» is left out.
            .internal_codes()
            .data_of::<PositionData>()
    }

    /// The classifier code without the surrounding spaces.
    fn fill(&self, _r: &dyn PostingReads, item: &mut CatalogItem) -> Result<()> {
        let f = <PositionData as FieldSet>::F;
        let code = item
            .data_draft::<PositionData>()
            // saturate(input): `fill` reads a form, a card or a draft before it is saved; the
            // generic check on save reports a malformed field
            .value
            .classifier_code
            // saturate: a position without the field prints it blank
            .unwrap_or_default()
            .trim()
            .to_string();
        item.data.write(f.classifier_code, code);
        Ok(())
    }
}
