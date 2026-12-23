//! Information register `payroll.diia_city_compliance` «Дія Сіті: відповідність вимогам»: a month's
//! requirements of ст. 5 Закону № 1667-IX, computed by the closing step `payroll.diia_city_check`
//! or entered by hand (the records of Мінцифри).

use engine::info_meta::InfoRegisterDef;
use engine::prelude::*;

/// Information register of the monthly compliance with the requirements.
pub const COMPLIANCE: &str = "payroll.diia_city_compliance";

/// Metadata of the register `payroll.diia_city_compliance`: a record per month (the first
/// day), written by the step `payroll.diia_city_check` or entered by hand (`manual`). The thresholds are
/// dated norms (`payroll.diia_min_avg_pay_eur`, `payroll.diia_min_specialists`), so the labels name the
/// norms, not the numbers.
pub fn def() -> InfoRegisterDef {
    InfoRegisterDef::new(
        COMPLIANCE,
        "Дія Сіті: відповідність вимогам за місяць",
        engine::Overlap::Exclusive,
        engine::typed::DataClass::ClosingInput,
    )
    .org_scoped()
    .value(FieldMeta::amount(
        "payTotal",
        "Пільгові виплати спеціалістам за місяць (до утримання податків), грн",
    ))
    .value(FieldMeta::int(
        "paidSpecialists",
        "Спеціалістів, яким здійснено виплати",
    ))
    .value(FieldMeta::decimal(
        "specialists",
        "Середньооблікова кількість спеціалістів",
    ))
    .value(FieldMeta::int(
        "specialistsWhole",
        "Середньооблікова кількість спеціалістів у цілих одиницях (Інструкція № 286)",
    ))
    .value(FieldMeta::decimal(
        "eurRate",
        "Курс євро НБУ на перше число місяця",
    ))
    .value(FieldMeta::decimal(
        "avgPayEur",
        "Середньомісячна винагорода за виплатами, €",
    ))
    .value(FieldMeta::amount(
        "accruedTotal",
        "Пільгові нарахування спеціалістам за місяць, грн",
    ))
    .value(FieldMeta::int(
        "accruedSpecialists",
        "Спеціалістів, яким нараховано",
    ))
    .value(FieldMeta::decimal(
        "avgAccruedEur",
        "Середньомісячна винагорода за нарахуваннями, €",
    ))
    .value(FieldMeta::boolean(
        "avgPaidOk",
        "Вимогу щодо винагороди виконано за виплатами місяця",
    ))
    .value(FieldMeta::boolean(
        "avgAccruedOk",
        "Вимогу щодо винагороди виконано за нарахуваннями місяця",
    ))
    .value(FieldMeta::boolean(
        "avgPayOk",
        "Середньомісячна винагорода не менша за встановлену (п. 2 ч. 1 ст. 5 Закону № 1667-IX)",
    ))
    .value(FieldMeta::boolean(
        "headcountOk",
        "Кількість спеціалістів не менша за встановлену (п. 3 ч. 1 ст. 5 Закону № 1667-IX)",
    ))
    .value(FieldMeta::boolean(
        "transition",
        "Перехідний період (пп. 170.14¹.6 ПКУ)",
    ))
    .value(FieldMeta::boolean(
        "compliant",
        "Вимоги п. 2, 3 ч. 1 ст. 5 Закону № 1667-IX виконано (ПДФО 5 %, пп. 170.14¹.5 ПКУ)",
    ))
    // The minimum contribution of ч. 14¹ ст. 8 Закону № 2464-VI also requires п. 10 ч. 2 ст. 5: no
    // tax debt of over 10 minimum wages for more than 30 days (the mark of the register
    // `payroll.diia_city_tax_debt`).
    .value(FieldMeta::boolean(
        "taxDebtOk",
        "Немає податкового боргу понад 10 мінімальних заробітних плат довше 30 днів (п. 10 ч. 2 ст. 5 Закону № 1667-IX)",
    ))
    .value(FieldMeta::boolean(
        "esvMinimum",
        "Мінімальний страховий внесок (ч. 14¹ ст. 8 Закону № 2464-VI)",
    ))
    .value(FieldMeta::amount(
        "surcharge",
        "Донарахування ПДФО за рахунок резидента",
    ))
    .value(FieldMeta::amount(
        "esvSurcharge",
        "Донарахування ЄСВ за місяць невідповідності",
    ))
    .value(FieldMeta::amount(
        "transitionSurcharge",
        "Донарахування ПДФО після перехідного періоду (за останні три місяці)",
    ))
    .value(FieldMeta::amount(
        "transitionEsvSurcharge",
        "Донарахування ЄСВ після перехідного періоду (за останні три місяці)",
    ))
    .value(FieldMeta::boolean("manual", "Встановлено вручну"))
    .value(FieldMeta::text("comment", "Коментар (дані Мінцифри)"))
}
