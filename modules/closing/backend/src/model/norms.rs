//! The module's norms of the legislation as typed keys: the rate of the profit tax, the income
//! limit of ПКУ пп. 134.1.1 і п. 137.5, the rates and the reporting period of the tax on withdrawn
//! capital and the share of the purchases from single tax payers of a Дія Сіті resident. Their
//! built-in versions are in the data file `norms/closing.yaml`.

use engine::norms::keys::{Norm, NormChoice, NormSwitch, NormVariants, NotInForce, def};
use engine::norms::{NUMBER as KD, NormDef, NormGroup, NormKind, NormVariant};
use kernel::{Amount, Percent, Share};

use crate::domain::capital_tax::CapitalTaxPeriod;
use crate::domain::profit_tax::DoubtfulDebtDifferences;
use crate::domain::withdrawal::NonresidentLists;

/// Ставка податку на прибуток (п. 136.1 ПКУ).
pub const PROFIT_TAX_RATE: Norm<Percent> = Norm::rate(
    def(
        "closing.profit_tax_rate",
        "Ставка податку на прибуток",
        KD,
        None,
    )
    .group(NormGroup::ProfitTax),
);

/// The annual income up to which the financial result is not adjusted by the differences and the
/// profit tax is reported for the year (пп. 134.1.1, п. 137.5 ПКУ).
pub const INCOME_LIMIT: Norm<Amount, NotInForce> = Norm::amount(
    def(
        "closing.profit_tax_small_payer_income_limit",
        "Річний дохід, до якого фінансовий результат не коригують на різниці, а податок на прибуток звітують за рік (пп. 134.1.1, п. 137.5 ПКУ), грн",
        NormKind::Amount,
        Some(2),
    )
    .group(NormGroup::ProfitTax),
)
.or_not_in_force();

/// The message of the closing step «Податок на прибуток» for a period that ends before 01.01.2015,
/// when [`INCOME_LIMIT`], the marker of Закон № 71-VIII, is not in force (a limitation of the
/// program). The object was then the income less the expenses of ст. 135–143 ПКУ of the old
/// redaction, not the financial result adjusted by the differences.
pub const PROFIT_TAX_BEFORE_2015: &str = "Податок на прибуток за періоди до 01.01.2015 програма не розраховує: до Закону № 71-VIII об'єкт оподаткування визначали за правилами податкового обліку (доходи за ст. 135–137 мінус витрати за ст. 138–143 ПКУ в редакції до 01.01.2015, а за I квартал 2011 року — за Законом № 334/94-ВР «Про оподаткування прибутку підприємств», бо розд. III ПКУ діє з 01.04.2011), а не від фінансового результату. Нарахуйте податок із поданої декларації ручною операцією: Дт 98 Кт 641.";

/// Дія Сіті: ставка податку на виведений капітал (п. 136.8 ПКУ, 9 %).
pub const DIIA_CAPITAL_TAX_RATE: Norm<Percent, NotInForce> = Norm::rate(
    def(
        "closing.diia_capital_tax_rate",
        "Дія Сіті: ставка податку на виведений капітал",
        KD,
        None,
    )
    .group(NormGroup::DiiaCity),
)
.or_not_in_force();

/// Дія Сіті: підвищена ставка податку на виведений капітал (окремі об'єкти; п. 136.1 ПКУ, 18 %).
pub const DIIA_CAPITAL_TAX_RATE_HIGH: Norm<Percent, NotInForce> = Norm::rate(
    def(
        "closing.diia_capital_tax_rate_high",
        "Дія Сіті: підвищена ставка податку на виведений капітал (окремі об'єкти)",
        KD,
        None,
    )
    .group(NormGroup::DiiaCity),
)
.or_not_in_force();

impl NormVariants for CapitalTaxPeriod {
    const VARIANTS: &'static [NormVariant] = &[
        NormVariant {
            code: "YEAR",
            label: "рік",
        },
        NormVariant {
            code: "QUARTER",
            label: "квартал",
        },
    ];

    fn of_code(code: &str) -> Option<Self> {
        match code {
            "YEAR" => Some(CapitalTaxPeriod::Year),
            "QUARTER" => Some(CapitalTaxPeriod::Quarter),
            _ => None,
        }
    }
}

/// The reporting period of the tax on the withdrawn capital of a resident on the special
/// conditions (п. 137.10, п. 141.9¹ ПКУ).
pub const CAPITAL_TAX_PERIOD: NormChoice<CapitalTaxPeriod, NotInForce> = NormChoice::new(
    def(
        "closing.diia_capital_tax_period",
        "Звітний період податку на виведений капітал резидента Дія Сіті",
        NormKind::Code,
        None,
    )
    .group(NormGroup::DiiaCity),
)
.or_not_in_force();

/// Дія Сіті: the share of the previous year's expenses above which the purchases from single tax
/// payers by a resident on the general conditions increase the result (пп. 140.5.17 ПКУ: 20 %;
/// п. 62 підрозд. 4 розд. XX: from 1 January 2024, in 2024 — 50 %).
pub const SINGLE_TAX_PURCHASES_SHARE: Norm<Share, NotInForce> = Norm::share(
    def(
        "closing.diia_single_tax_purchases_share",
        "Дія Сіті: частка витрат попереднього року, понад яку придбання в платників єдиного податку збільшують фінансовий результат (пп. 140.5.17 ПКУ)",
        KD,
        None,
    )
    .group(NormGroup::DiiaCity),
)
.or_not_in_force();

/// Дія Сіті: the share of the previous year's expenses above which the payments to single tax
/// payers by a resident on the special conditions are an object of the tax on withdrawn capital
/// (пп. 141.9¹.2.12, 135.2.1.15 ПКУ: 20 %; п. 59 підрозд. 4 розд. XX: from 1 January 2024, in 2024
/// — 50 %). It is a separate norm because the law sets it apart from пп. 140.5.17 (п. 62). «Не діє»
/// before 01.01.2024, as there was no such object of the tax before then (п. 59 підрозд. 4 розд. XX
/// ПКУ: the rule applies to the periods from 1 January 2024; a norm of the kind «не задано» would
/// have to cover the history from the earliest date that the accounting accepts).
pub const SINGLE_TAX_PAYMENTS_SHARE: Norm<Share, NotInForce> = Norm::share(
    def(
        "closing.diia_single_tax_payments_share",
        "Дія Сіті: частка витрат попереднього року, понад яку виплати платникам єдиного податку є об'єктом податку на виведений капітал (пп. 141.9¹.2.12, 135.2.1.15 ПКУ)",
        KD,
        None,
    )
    .group(NormGroup::DiiaCity),
)
.or_not_in_force();

/// The share of the uncovered negative object of previous years that a large taxpayer deducts
/// (п. 140.4.4 абз. 3–4 ПКУ: «не більше ніж на 50 відсотків»). It first applies to the periods of
/// 2022 (п. 4-2 підрозд. 4 розд. XX); before them it is «не діє», and the loss is deducted in full.
pub const LARGE_PAYER_LOSS_SHARE: Norm<Share, NotInForce> = Norm::share(
    def(
        "closing.large_payer_loss_share",
        "Великий платник: частка від'ємного значення об'єкта оподаткування минулих років, на яку зменшують результат (п. 140.4.4 ПКУ)",
        KD,
        None,
    )
    .group(NormGroup::ProfitTax),
)
.or_not_in_force();

/// A large taxpayer deducts the negative object of previous years in full when it is not above this
/// share of the positive object computed without it (п. 140.4.4 абз. 5 ПКУ: «не більше 10
/// відсотків»). It starts on the same date as [`LARGE_PAYER_LOSS_SHARE`].
pub const LARGE_PAYER_FULL_LOSS_LIMIT: Norm<Share, NotInForce> = Norm::share(
    def(
        "closing.large_payer_full_loss_limit",
        "Великий платник: від'ємне значення минулих років зменшує результат повністю, якщо воно не більше цієї частки об'єкта без його урахування (п. 140.4.4 ПКУ)",
        KD,
        None,
    )
    .group(NormGroup::ProfitTax),
)
.or_not_in_force();

/// Дія Сіті: the operations of пп. 141.9¹.2.16 ПКУ (неправомірна вигода службовій особі) are
/// equated to the withdrawal of capital. Закон № 4112-IX (in force from 25.03.2025) introduced
/// this; it applies from the first period after the list of НАБУ and the order of п. 86.14 (п. 74-1
/// підрозд. 10 розд. XX). Without this switch the kind would be open for any date from 01.01.2022.
pub const IMPROPER_ADVANTAGE_OFFICIAL: NormSwitch = NormSwitch::new(
    def(
        "closing.capital_improper_advantage_official",
        "Дія Сіті: операції з метою надання неправомірної вигоди службовій особі (пп. 141.9¹.2.16 ПКУ) прирівнюються до виведення капіталу",
        NormKind::Integer,
        None,
    )
    .group(NormGroup::DiiaCity),
);

/// Дія Сіті: the operations of пп. 141.9¹.2.17 ПКУ (неправомірна вигода під час кримінального
/// правопорушення) are equated to the withdrawal of capital. Закон № 4112-IX introduced this, and
/// it applies from the same first period as пп. 141.9¹.2.16 (п. 74-1 підрозд. 10 розд. XX names
/// both).
pub const IMPROPER_ADVANTAGE_CRIME: NormSwitch = NormSwitch::new(
    def(
        "closing.capital_improper_advantage_crime",
        "Дія Сіті: операції з метою неправомірної вигоди під час кримінального правопорушення (пп. 141.9¹.2.17 ПКУ) прирівнюються до виведення капіталу",
        NormKind::Integer,
        None,
    )
    .group(NormGroup::DiiaCity),
);

impl NormVariants for DoubtfulDebtDifferences {
    const VARIANTS: &'static [NormVariant] = &[
        NormVariant {
            code: "V2015",
            label: "списання понад резерв боргу, що не відповідає пп. 14.1.11, збільшує результат; списаний борг не зменшує",
        },
        NormVariant {
            code: "V2017",
            label: "будь-яке списання понад резерв збільшує результат; списаний борг з ознаками пп. 14.1.11 (і за рахунок резерву) зменшує",
        },
    ];

    fn of_code(code: &str) -> Option<Self> {
        match code {
            "V2015" => Some(DoubtfulDebtDifferences::V2015),
            "V2017" => Some(DoubtfulDebtDifferences::V2017),
            _ => None,
        }
    }
}

/// The edition of пп. 139.2.1, 139.2.2 ПКУ on the date of a write-off: `V2015` from 01.01.2015,
/// `V2017` from 01.01.2017 (Закон № 1797-VIII). Before the first version a write-off gives no
/// difference.
pub const DOUBTFUL_DEBT_DIFFERENCES: NormChoice<DoubtfulDebtDifferences, NotInForce> = NormChoice::new(
    def(
        "closing.doubtful_debt_differences",
        "Різниці податку на прибуток від списання безнадійної дебіторської заборгованості (пп. 139.2.1, 139.2.2 ПКУ): V2015 — збільшує лише списання понад резерв боргу без ознак пп. 14.1.11, V2017 — збільшує будь-яке списання понад резерв, зменшує списаний борг з ознаками пп. 14.1.11",
        NormKind::Code,
        None,
    )
    .group(NormGroup::ProfitTax),
)
.or_not_in_force();

impl NormVariants for NonresidentLists {
    const VARIANTS: &'static [NormVariant] = &[
        NormVariant {
            code: "V2022",
            label: "переліки пп. «в» пп. 39.2.1.1, пп. 39.2.1.2 і нерезиденти пп. «г» пп. 39.2.1.1",
        },
        NormVariant {
            code: "V2025",
            label: "перелік пп. 39.2.1.2 і перелік організаційно-правових форм пп. 39.2.1.2-1",
        },
    ];

    fn of_code(code: &str) -> Option<Self> {
        match code {
            "V2022" => Some(NonresidentLists::V2022),
            "V2025" => Some(NonresidentLists::V2025),
            _ => None,
        }
    }
}

/// Дія Сіті: which nonresidents the operations of пп. 135.2.1.5, 135.2.1.9.2 ПКУ name (the edition
/// of пп. 135.2.1, Закон № 3813-IX з 01.01.2025).
pub const CAPITAL_NONRESIDENT_LISTS: NormChoice<NonresidentLists, NotInForce> = NormChoice::new(
    def(
        "closing.capital_nonresident_lists",
        "Дія Сіті: переліки нерезидентів пп. 135.2.1.5, 135.2.1.9.2 ПКУ — V2022: пп. «в» пп. 39.2.1.1, пп. 39.2.1.2 і «г» пп. 39.2.1.1; V2025: пп. 39.2.1.2 і пп. 39.2.1.2-1",
        NormKind::Code,
        None,
    )
    .group(NormGroup::DiiaCity),
)
.or_not_in_force();

/// The norms of the module (`m.norms`: `norms.list`, the checks of `norms.versions.set`; a norm no
/// module declares is not written, D11).
pub const NORM_DEFS: &[NormDef] = &[
    INCOME_LIMIT.def(),
    CAPITAL_TAX_PERIOD.def(),
    SINGLE_TAX_PURCHASES_SHARE.def(),
    SINGLE_TAX_PAYMENTS_SHARE.def(),
    PROFIT_TAX_RATE.def(),
    DIIA_CAPITAL_TAX_RATE.def(),
    DIIA_CAPITAL_TAX_RATE_HIGH.def(),
    LARGE_PAYER_LOSS_SHARE.def(),
    LARGE_PAYER_FULL_LOSS_LIMIT.def(),
    IMPROPER_ADVANTAGE_OFFICIAL.def(),
    IMPROPER_ADVANTAGE_CRIME.def(),
    DOUBTFUL_DEBT_DIFFERENCES.def(),
    CAPITAL_NONRESIDENT_LISTS.def(),
];
