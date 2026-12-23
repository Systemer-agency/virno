//! The legal norms for suspending an employment contract (ст. 13 Закону № 2136-IX). The module only
//! declares the norms; their versions, with dates and legal bases, are in the data file
//! `norms/hr.yaml`. A change in the law, or in how it is read for the days before the limit, is a
//! new version, not code.

use engine::norms::keys::def;
use engine::norms::{
    Norm, NormChoice, NormKind, NormSwitch, NormVariant, NormVariants, NotInForce,
};
use kernel::Days;

/// Whether an employment contract can be suspended (ст. 13 Закону № 2136-IX, from 24.03.2022). A
/// switch: with no version, «не діє». The law is in force during martial law («Прикінцеві
/// положення», п. 3), so it ends when the norm `martial_law` ends; no end date is set here.
pub const SUSPENSION_ALLOWED: NormSwitch = NormSwitch::new(def(
    "hr.suspension_allowed",
    "Призупинення дії трудового договору (ст. 13 Закону № 2136-IX)",
    NormKind::Integer,
    None,
));

/// What the law requires a suspension order to contain (ч. 2 ст. 13 Закону № 2136-IX), depending on
/// the order date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderContent {
    /// The first version of the law (24.03–18.07.2022): the parties «за можливості мають повідомити
    /// один одного у будь-який доступний спосіб». No order was required, so there are no mandatory
    /// details.
    NoticeOnly,
    /// From 19.07.2022 (Закон № 2352-IX): an order stating the reasons, how the parties exchange
    /// information, the term, the employees and the conditions of resumption.
    OrderRequisites,
}

impl NormVariants for OrderContent {
    const VARIANTS: &'static [NormVariant] = &[
        NormVariant {
            code: "NOTICE_ONLY",
            label: "повідомлення у будь-який доступний спосіб, наказ не обов'язковий",
        },
        NormVariant {
            code: "ORDER_REQUISITES",
            label: "наказ із причинами, способом обміну інформацією, строком і умовами відновлення",
        },
    ];

    fn of_code(code: &str) -> Option<Self> {
        match code {
            "NOTICE_ONLY" => Some(OrderContent::NoticeOnly),
            "ORDER_REQUISITES" => Some(OrderContent::OrderRequisites),
            _ => None,
        }
    }
}

/// What a suspension order contains on the order date. It is read only where [`SUSPENSION_ALLOWED`]
/// is in force, and its first version starts on the first day of that norm. Before 24.03.2022 it
/// reads «не діє»: suspension did not exist (Закон № 2136-IX).
pub const ORDER_CONTENT: NormChoice<OrderContent, NotInForce> = NormChoice::new(def(
    "hr.suspension_order_content",
    "Наказ про призупинення дії трудового договору: обов'язковий зміст (ч. 2 ст. 13 Закону № 2136-IX)",
    NormKind::Code,
    None,
))
.or_not_in_force();

/// The maximum total number of calendar days of suspension on the initiative of one party during
/// martial law (абз. 3 ч. 1 ст. 13 Закону № 2136-IX, from 14.03.2026); no version means no limit.
/// An order with a longer term loses force the day after the limit ends (абз. 2 ч. 2 ст. 13,
/// effective from the same date).
pub const ONE_SIDE_MAX_DAYS: Norm<Days, NotInForce> = Norm::days(def(
    "hr.suspension_one_side_max_days",
    "Призупинення з ініціативи однієї сторони — сукупно не більше під час воєнного стану, календарних днів (абз. 3 ч. 1 ст. 13 Закону № 2136-IX)",
    NormKind::Integer,
    None,
))
.or_not_in_force();

/// From which day the limit of [`ONE_SIDE_MAX_DAYS`] counts the days of a suspension that started
/// before the limit came into force (the law does not say: a dated norm, not code).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CountBeforeLimit {
    /// Every day of the suspension counts from its start (the letter of Мінекономіки of
    /// 13.04.2026). An order that has already used up the limit loses force on the first day of the
    /// limit.
    AllDays,
    /// The days from the first day of the limit only.
    FromLimitDate,
}

impl NormVariants for CountBeforeLimit {
    const VARIANTS: &'static [NormVariant] = &[
        NormVariant {
            code: "ALL_DAYS",
            label: "усі дні призупинення з його початку",
        },
        NormVariant {
            code: "FROM_LIMIT_DATE",
            label: "дні з дати введення межі в дію",
        },
    ];

    fn of_code(code: &str) -> Option<Self> {
        match code {
            "ALL_DAYS" => Some(CountBeforeLimit::AllDays),
            "FROM_LIMIT_DATE" => Some(CountBeforeLimit::FromLimitDate),
            _ => None,
        }
    }
}

/// The [`CountBeforeLimit`] rule as of the first day of the limit (its versions start with the
/// limit). Before 14.03.2026 it reads «не діє»: there is no limit, so there is nothing to count
/// (Закон № 4412-IX).
pub const COUNT_BEFORE_LIMIT: NormChoice<CountBeforeLimit, NotInForce> = NormChoice::new(def(
    "hr.suspension_count_before_limit",
    "Межа днів призупинення для наказів, виданих до її введення в дію: від якого дня рахувати",
    NormKind::Code,
    None,
))
.or_not_in_force();

/// The employee must be notified of an early resumption of the contract no later than this many
/// calendar days before it (абз. 5 ч. 1 ст. 13 Закону № 2136-IX, from 14.06.2025); with no version,
/// «не діє». The order prints it among the conditions of resumption.
pub const RESUME_NOTICE_DAYS: Norm<Days, NotInForce> = Norm::days(def(
    "hr.suspension_resume_notice_days",
    "Повідомлення працівника про дострокове відновлення дії трудового договору — не пізніше ніж за, календарних днів (абз. 5 ч. 1 ст. 13 Закону № 2136-IX)",
    NormKind::Integer,
    None,
))
.or_not_in_force();

/// The descriptions of the norms (`m.norms`), in the group of the payroll.
pub const DEFS: &[engine::norms::NormDef] = &engine::norms::in_group(
    engine::norms::NormGroup::Payroll,
    [
        SUSPENSION_ALLOWED.def(),
        ORDER_CONTENT.def(),
        ONE_SIDE_MAX_DAYS.def(),
        COUNT_BEFORE_LIMIT.def(),
        RESUME_NOTICE_DAYS.def(),
    ],
);
