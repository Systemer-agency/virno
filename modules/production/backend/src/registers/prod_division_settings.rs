//! Periodic information register `production.division_settings` «Виробництво: налаштування
//! підрозділів» (`InfoRegisterDef` for the report builder). The dimension is the division; the
//! value is the settings written by «Налаштування виробничого підрозділу» (`model::divisions` reads
//! it).

use engine::info_meta::InfoRegisterDef;
use engine::kinds::Division;
use engine::typed::{FieldName, FieldSet, Kind};

use crate::documents::prod_division_setup::DivisionSetupHeader;

/// The periodic register of the settings (dimension: division id).
pub const DIVISION_SETTINGS: &str = "production.division_settings";

/// Keys of the `production.division_settings` value: the header fields of «Налаштування виробничого
/// підрозділу» that it is written from.
fn settings() -> [FieldName; 9] {
    let f = DivisionSetupHeader::F;
    [
        f.closing_level.erased(),
        f.warehouse.erased(),
        f.wip_method.erased(),
        f.direct_base.erased(),
        f.overhead_base.erased(),
        f.capacity_measure.erased(),
        f.normal_capacity.erased(),
        f.fixed_overhead_norm.erased(),
        f.output_kind.erased(),
    ]
}

/// The description of the register: the value keys are the header fields of the document.
pub fn def() -> InfoRegisterDef {
    let header = DivisionSetupHeader::field_metas();
    let mut def = InfoRegisterDef::new(
        DIVISION_SETTINGS,
        "Виробництво: налаштування підрозділів",
        engine::Overlap::Exclusive,
        engine::typed::DataClass::ClosingInput,
    )
    .org_scoped()
    .dim(
        DivisionSetupHeader::F.division.name(),
        DivisionSetupHeader::F.division.label(),
        Some(Division::CODE),
    );
    for name in settings() {
        if let Some(f) = header.iter().find(|f| f.name == name.name()) {
            def = def.value(f.clone());
        }
    }
    def
}
