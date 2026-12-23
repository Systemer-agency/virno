//! The information registers of analytics R: dated data in `pri_core_info_records` that belongs to
//! an organization and is never shared across the database (`engine.analytics_register_org`: a
//! record without an organization would enter the fingerprint of every organization in the
//! database).
//!
//! The dimension «Об'єкт витрат» names an object of the catalog `analytic_object` (of a type that
//! may be a cost object).
//!
//! | register | class | dimensions | value |
//! |---|---|---|---|
//! | `analytics_rules` | `analytic` | `d1`: the analytic type code; the period: the date the rule applies from | the organization's rule for the type |
//! | `analytics_derived` | `analytic` | `d1`: an item of any source catalog, `d2`: the type code | the derived value from that date («проєкт Альфа → Напрям = Мобільні з 01.09.2026») |
//! | `cost_object_estimates` | `closing_input` | `d1`: the cost object | «Очікувані загальні витрати»: an accounting estimate, revised prospectively (НП(С)БО 15 п. 11 абз. 4; НП(С)БО 6 п. 6–8) |
//! | `cost_object_prices` | `closing_input` | `d1`: the cost object | «Ціна об'єкта витрат» without VAT (a string), or none: the closing's only source of the price |
//! | `cost_object_revenue_methods` | `closing_input` | `d1`: the cost object | the revenue recognition method: `BY_ACTS`, `STAGE_OF_COMPLETION`, `RECOVERABLE_COSTS` (НП(С)БО 15 п. 10–11) |

use crate::platform::ledger::registers::{ANY_CATALOG, DimFormat};

/// The catalog of analytic objects (`crate::accounting::analytics::object`): the dimension «Об'єкт
/// витрат» of the cost object registers.
const ANALYTIC_OBJECT: &str = "analytic_object";
use crate::platform::meta::info_meta::{InfoRegisterDef, Overlap};
use crate::platform::meta::{FieldKind, FieldMeta};
use crate::typed::DataClass;

/// An organization's rules for the analytic types.
pub const ANALYTICS_RULES: &str = "analytics_rules";

/// The derived dimensions with their dates.
pub const ANALYTICS_DERIVED: &str = "analytics_derived";

/// The value key of an [`ANALYTICS_DERIVED`] record: the type's value (an id). A record without it
/// ends the derivation from its date.
pub const DERIVED_VALUE: &str = "derivedValue";

/// The expected total costs of a cost object.
pub const COST_OBJECT_ESTIMATES: &str = "cost_object_estimates";

/// The price of a cost object.
pub const COST_OBJECT_PRICES: &str = "cost_object_prices";

/// The value key of a [`COST_OBJECT_PRICES`] record: the price without VAT (a record without it
/// ends the price from its date).
pub const COST_OBJECT_PRICE: &str = "costObjectPrice";

/// A cost object's revenue recognition method.
pub const COST_OBJECT_REVENUE_METHODS: &str = "cost_object_revenue_methods";

/// The registers whose records belong to an organization (`engine.analytics_register_org`).
pub const ORG_REQUIRED: &[&str] = &[
    ANALYTICS_RULES,
    ANALYTICS_DERIVED,
    COST_OBJECT_ESTIMATES,
    COST_OBJECT_PRICES,
    COST_OBJECT_REVENUE_METHODS,
];

/// The register declarations (the core's, `info_meta::core_info_registers`).
pub fn registers() -> Vec<InfoRegisterDef> {
    vec![
        InfoRegisterDef::new(
            ANALYTICS_RULES,
            "Правила аналітики",
            Overlap::Exclusive,
            DataClass::Analytic,
        )
        .org_scoped()
        .dim_code("analyticType", "Вид аналітики", DimFormat::Text),
        InfoRegisterDef::new(
            ANALYTICS_DERIVED,
            "Похідна аналітика з дати",
            Overlap::Exclusive,
            DataClass::Analytic,
        )
        .org_scoped()
        .dim("sourceItem", "Елемент-джерело", Some(ANY_CATALOG))
        .dim_code("analyticType", "Вид аналітики", DimFormat::Text)
        .value(FieldMeta::new(
            DERIVED_VALUE,
            "Значення аналітики",
            FieldKind::Ref,
        )),
        InfoRegisterDef::new(
            COST_OBJECT_ESTIMATES,
            "Очікувані загальні витрати",
            Overlap::Exclusive,
            DataClass::ClosingInput,
        )
        .org_scoped()
        .dim("costObject", "Об'єкт витрат", Some(ANALYTIC_OBJECT))
        .value(FieldMeta::new(
            "expectedCosts",
            "Очікувані загальні витрати",
            FieldKind::Amount,
        )),
        InfoRegisterDef::new(
            COST_OBJECT_PRICES,
            "Ціна об'єкта витрат",
            Overlap::Exclusive,
            DataClass::ClosingInput,
        )
        .org_scoped()
        .dim("costObject", "Об'єкт витрат", Some(ANALYTIC_OBJECT))
        .value(FieldMeta::new(
            COST_OBJECT_PRICE,
            "Ціна без ПДВ",
            FieldKind::Amount,
        )),
        InfoRegisterDef::new(
            COST_OBJECT_REVENUE_METHODS,
            "Спосіб визнання доходу",
            Overlap::Exclusive,
            DataClass::ClosingInput,
        )
        .org_scoped()
        .dim("costObject", "Об'єкт витрат", Some(ANALYTIC_OBJECT))
        .value(FieldMeta::new(
            "revenueMethod",
            "Спосіб визнання доходу",
            FieldKind::String,
        )),
    ]
}
