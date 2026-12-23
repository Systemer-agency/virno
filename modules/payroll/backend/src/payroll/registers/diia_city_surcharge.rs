//! Information register `payroll.diia_city_surcharge`: the PDFO and ESV surcharges
//! of a month that does not comply with the requirements, posted by the closing step
//! `payroll.diia_city_check`.

use engine::info_meta::InfoRegisterDef;
use engine::prelude::*;

/// Information register of the surcharges of a month that does not comply, by person. The step
/// `payroll.diia_city_check` writes it whenever it accrues them, even when the month's compliance
/// is a manual record (data of Мінцифри «вимоги не виконано»), which the step does not overwrite.
pub const SURCHARGES: &str = "payroll.diia_city_surcharge";

/// Metadata of the register [`SURCHARGES`].
pub fn def() -> InfoRegisterDef {
    InfoRegisterDef::new(
        SURCHARGES,
        "Дія Сіті: донарахування за місяць невідповідності",
        engine::Overlap::Exclusive,
        engine::typed::DataClass::ClosingInput,
    )
    .org_scoped()
    .value(FieldMeta::amount(
        "surcharge",
        "Донарахування ПДФО за рахунок резидента",
    ))
    .value(FieldMeta::amount(
        "esvSurcharge",
        "Донарахування ЄСВ за місяць невідповідності",
    ))
}
