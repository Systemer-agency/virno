//! Information register `payroll.diia_city_tax_debt` «Дія Сіті: податковий борг за місяць»: the
//! accountant's mark that in a month the resident had a tax debt of over 10 minimum wages for more
//! than 30 days (п. 10 ч. 2 ст. 5 Закону № 1667-IX). The program does not keep the resident's
//! budget settlements with the ДПС (the integrated card of the payer), so the fact is entered, not
//! computed (`payroll.diiaCityTaxDebt.set`).
//!
//! The mark has one consequence. The minimum contribution of ч. 14¹ ст. 8 Закону № 2464-VI goes
//! only to a resident «який у календарному місяці відповідав вимогам, визначеним пунктами 2, 3
//! частини першої, пунктом 10 частини другої статті 5», so a month with the debt owes the ordinary
//! ESV of ч. 5 (ч. 13) ст. 8. The 5 % PDFO rate (пп. 170.14¹.5 ПКУ) depends only on п. 2, 3 ч. 1,
//! so the mark does not affect it. It is kept apart from the record of
//! `payroll.diia_city_compliance`, whose manual flags (data of Мінцифри) change both taxes.

use engine::info_meta::InfoRegisterDef;
use engine::prelude::*;

/// Information register of the monthly mark of the tax debt.
pub const TAX_DEBT: &str = "payroll.diia_city_tax_debt";

/// Metadata of the register `payroll.diia_city_tax_debt`: a record per month (the first day), entered
/// by hand with its ground.
pub fn def() -> InfoRegisterDef {
    InfoRegisterDef::new(
        TAX_DEBT,
        "Дія Сіті: податковий борг за місяць",
        engine::Overlap::Exclusive,
        engine::typed::DataClass::ClosingInput,
    )
    .org_scoped()
    .value(FieldMeta::boolean(
        "taxDebt",
        "Податковий борг понад 10 мінімальних заробітних плат довше 30 днів (п. 10 ч. 2 ст. 5 Закону № 1667-IX)",
    ))
    // The grounds of the mark (the payer's integrated card, a ДПС certificate); every manual record
    // uses the same label for this field.
    .value(FieldMeta::text("comment", "Коментар"))
}
