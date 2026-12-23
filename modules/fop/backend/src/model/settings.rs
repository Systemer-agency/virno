//! The «ФОП» program settings: the thresholds for warnings about a single tax group's income limit.
//! The law (п. 291.4 ПКУ) gives only the limit; the warning thresholds are a habit of chekchek, and
//! the defaults are the ones the module has always used.

use engine::norms::NormGroup;
use engine::settings::{Setting, SettingDef, about, bounds};
use kernel::Percent;

/// The share of the group's limit from which the `fop.income_limit` control rule (the closing step
/// `fop.limit_check`, the full check) and the report «Ліміт доходу платника єдиного податку» warn
/// that income is approaching the limit.
pub const INCOME_LIMIT_WARNING_PERCENT: Setting<Percent> = Setting::percent(
    about(
        "fop.income_limit_warning_percent",
        "Попереджати про наближення до ліміту доходу, % ліміту",
        "З якої частки ліміту доходу групи єдиного податку перевірка обліку і звіт «Ліміт доходу платника єдиного податку» попереджають, що дохід наближається до ліміту",
    ),
    80,
    bounds(1, 100),
)
.group(NormGroup::Fop);

/// The share of the group's limit from which a posted receipt of income warns.
pub const INCOME_LIMIT_DOCUMENT_WARNING_PERCENT: Setting<Percent> = Setting::percent(
    about(
        "fop.income_limit_document_warning_percent",
        "Попереджати в документі доходу, % ліміту",
        "З якої частки ліміту доходу групи єдиного податку проведений документ надходження доходу показує попередження про залишок до ліміту",
    ),
    90,
    bounds(1, 100),
)
.group(NormGroup::Fop);

/// Declarations of the module's settings.
pub const DEFS: &[SettingDef] = &[
    INCOME_LIMIT_WARNING_PERCENT.def(),
    INCOME_LIMIT_DOCUMENT_WARNING_PERCENT.def(),
];

/// Declares the module's settings.
pub(crate) fn register(m: &mut engine::ModuleBuilder<'_>) {
    m.settings(DEFS);
}
