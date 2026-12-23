//! The norms of currency supervision of settlements for an export or an import of goods (Закон
//! № 2473-VIII «Про валюту і валютні операції» ст. 13; Постанова Правління НБУ № 18 від 24.02.2022
//! п. 14-2, 14-3, 14-6), as typed keys. Their built-in versions are in the data file
//! `norms/trade.yaml`: a new НБУ term is a line there, not code.
//!
//! * [`FX_TERM_DAYS`]: the limit term in calendar days by the date of the operation (the customs
//!   declaration of an export, the payment of an import advance): 365 from 07.02.2019, 180 for the
//!   operations from 05.04.2022 (the intermediate 90 and 120 days of the redactions of 04.04.2022
//!   and 08.06.2022 never decided a single operation; see the note of the version);
//! * [`FX_MIN_AMOUNT`]: operations below it are not under the term (п. 14-3 пп. 1, ст. 20 Закону
//!   № 361-IX);
//! * [`FX_PENALTY_RATE`]: the penalty per day overdue (ст. 13 ч. 5);
//! * [`FX_OFFSET_KEEPS_SUPERVISION`]: an offset of mutual claims does not end the supervision of
//!   the term (п. 14-6, from 06.09.2022);
//! * [`FX_TERM_COUNT`]: the day the term is counted from ((а) by default);
//! * [`FX_SPECIAL_TERMS`]: the special terms of some goods by their УКТ ЗЕД codes (Постанова НБУ
//!   № 67 п. 1-2 – 1-5): a list whose version is chosen by the date of the operation, like the term
//!   itself; a good in no row has the term [`FX_TERM_DAYS`].

use engine::norms::keys::def;
use engine::norms::{
    NUMBER as KD, Norm, NormChoice, NormColumn, NormDef, NormGroup, NormKind, NormList, NormRow,
    NormSwitch, NormUnit, NormVariant, NormVariants, NotInForce, in_group,
};
use kernel::{Amount, Days, Percent};

use crate::domain::fx_term::TermCount;

/// Граничний строк розрахунків за операціями з експорту, імпорту товарів, календарних днів
/// (Постанова НБУ № 18 п. 14-2; до 05.04.2022 — Положення НБУ № 5 п. 21). «Діє з» — дата
/// операції; без версії — строку немає.
pub const FX_TERM_DAYS: Norm<Days, NotInForce> = Norm::days(def(
    "trade.fx_settlement_term_days",
    "Граничний строк розрахунків за експортом та імпортом товарів, календарних днів (за датою операції)",
    NormKind::Integer,
    None,
))
.or_not_in_force();

/// Розмір операції, на яку граничні строки не поширюються, якщо вона менша (п. 14-3 пп. 1
/// Постанови НБУ № 18, ст. 20 Закону № 361-IX).
pub const FX_MIN_AMOUNT: Norm<Amount, NotInForce> = Norm::amount(def(
    "trade.fx_settlement_min_amount",
    "Сума операції з експорту, імпорту товарів, від якої діють граничні строки розрахунків, грн",
    NormKind::Amount,
    Some(2),
))
.or_not_in_force();

/// Пеня за кожний день прострочення граничного строку, % суми неодержаних коштів (ст. 13 ч. 5
/// Закону № 2473-VIII).
pub const FX_PENALTY_RATE: Norm<Percent, NotInForce> = Norm::percent(def(
    "trade.fx_settlement_penalty_rate",
    "Пеня за порушення граничного строку розрахунків, % за кожний день прострочення",
    KD,
    Some(2),
))
.or_not_in_force();

/// Зарахування зустрічних однорідних вимог не завершує валютного нагляду за граничними строками
/// (п. 14-6 Постанови НБУ № 18, з 06.09.2022): with no version, the offset ends it.
pub const FX_OFFSET_KEEPS_SUPERVISION: NormSwitch = NormSwitch::new(def(
    "trade.fx_offset_keeps_supervision",
    "Взаємозалік не завершує валютного нагляду за граничними строками розрахунків",
    NormKind::Integer,
    None,
));

impl NormVariants for TermCount {
    const VARIANTS: &'static [NormVariant] = &[
        NormVariant {
            code: "FROM_OPERATION_DAY",
            label: "день операції — перший день строку",
        },
        NormVariant {
            code: "FROM_NEXT_DAY",
            label: "з наступного дня після операції (ЦК ст. 253)",
        },
        NormVariant {
            code: "FROM_NEXT_DAY_WORKDAY",
            label: "з наступного дня, останній день — робочий (ЦК ст. 253, 254)",
        },
    ];

    fn of_code(code: &str) -> Option<Self> {
        match code {
            "FROM_OPERATION_DAY" => Some(TermCount::FromOperationDay),
            "FROM_NEXT_DAY" => Some(TermCount::FromNextDay),
            "FROM_NEXT_DAY_WORKDAY" => Some(TermCount::FromNextDayWorkday),
            _ => None,
        }
    }
}

/// Відлік граничного строку розрахунків від дня операції (день МД — перший день строку). «Не діє»
/// до 07.02.2019, як сусідні норми нагляду: до Закону № 2473-VIII діяв Закон № 185/94-ВР з
/// іншими строками й відліком, програма їх не моделює — [`FX_TERMS_BEFORE_2019`].
pub const FX_TERM_COUNT: NormChoice<TermCount, NotInForce> = NormChoice::new(def(
    "trade.fx_settlement_term_count",
    "Відлік граничного строку розрахунків ЗЕД",
    NormKind::Code,
    None,
))
.or_not_in_force();

/// What the currency supervision report says about the operations before 07.02.2019 (a limitation
/// of the program).
pub const FX_TERMS_BEFORE_2019: &str = "Граничні строки розрахунків за операціями до 07.02.2019 (Закон «Про порядок здійснення розрахунків в іноземній валюті») програма не контролює.";

/// The direction of an operation under a special term.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FxDirection {
    /// An export of goods (the term runs from the customs declaration).
    Export,
    /// An import of goods (the term runs from the advance payment).
    Import,
}

/// A row of [`FX_SPECIAL_TERMS`]: the direction, the УКТ ЗЕД code as the act writes it (a group of
/// 4 or more digits, spaces allowed: «1206 00») and the term in calendar days.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SpecialTermRow {
    pub direction: FxDirection,
    pub code: String,
    pub days: u32,
}

impl SpecialTermRow {
    /// The digits of the row's code («1206 00» → «120600»).
    pub fn digits(&self) -> String {
        self.code.chars().filter(char::is_ascii_digit).collect()
    }
}

impl NormRow for SpecialTermRow {
    const COLUMNS: &'static [NormColumn] = &[
        NormColumn {
            name: "direction",
            label: "Операція (EXPORT — експорт, IMPORT — імпорт)",
            unit: NormUnit::Code,
        },
        NormColumn {
            name: "code",
            label: "Код товару згідно з УКТ ЗЕД",
            unit: NormUnit::Code,
        },
        NormColumn {
            name: "days",
            label: "Граничний строк, календарних днів",
            unit: NormUnit::Days,
        },
    ];
}

/// Особливі граничні строки розрахунків для окремих товарів за кодами УКТ ЗЕД (Постанова Правління
/// НБУ № 67 від 14.05.2019 п. 1-2 – 1-5, установлені за поданням КМУ, ст. 13 ч. 1 абз. 2 Закону
/// № 2473-VIII). «Діє з» — дата операції; без версії — особливих строків немає.
pub const FX_SPECIAL_TERMS: NormList<SpecialTermRow, NotInForce> = NormList::new(def(
    "trade.fx_settlement_special_terms",
    "Особливі граничні строки розрахунків ЗЕД для окремих товарів за кодами УКТ ЗЕД (за датою операції)",
    NormKind::List,
    None,
))
.or_not_in_force();

/// № 9-ЗЕЗ (квартальна) — не пізніше цього числа місяця, наступного за звітним кварталом (бланк
/// форми, накази Держстату від 23.04.2024 № 132 і від 13.08.2026 № 203); read on the last day of
/// the quarter. «Не діє» до 01.01.2025: earlier quarters had other forms that the program does not
/// build ([`STAT_9ZEZ_BEFORE_2025`]).
pub const STAT_9ZEZ_DUE_DAY: Norm<u32, NotInForce> = Norm::whole(def(
    "trade.stat_9zez_due_day",
    "№ 9-ЗЕЗ — не пізніше цього числа місяця, наступного за звітним кварталом (бланк форми, наказ Держстату)",
    NormKind::Integer,
    None,
))
.or_not_in_force();

/// The refusal of № 9-ЗЕЗ for a quarter before I квартал 2025 (a limitation of the program).
pub const STAT_9ZEZ_BEFORE_2025: &str = "Програма формує № 9-ЗЕЗ за бланком наказу Держстату від 23.04.2024 № 132 — починаючи зі звіту за I квартал 2025 року. За ранішими бланками звіт не формується.";

/// The norms of the currency supervision, in the group «Розрахунки з контрагентами».
pub const NORM_DEFS: &[NormDef] = &in_group(
    NormGroup::Trade,
    [
        FX_TERM_DAYS.def(),
        FX_MIN_AMOUNT.def(),
        FX_PENALTY_RATE.def(),
        FX_OFFSET_KEEPS_SUPERVISION.def(),
        FX_TERM_COUNT.def(),
        FX_SPECIAL_TERMS.def(),
        STAT_9ZEZ_DUE_DAY.def(),
    ],
);
