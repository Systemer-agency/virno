//! The program settings of «Фінансові інструменти»: habits of the program that no law stands
//! behind, each with the default the module has always used.

use engine::norms::NormGroup;
use engine::settings::{Setting, SettingDef, about, bounds};
use kernel::Percent;

/// The maximum annual interest rate a financial contract card accepts: a plausibility bound against
/// typos, not backed by any law. A bound fixed in code would reject a lawful rate until a new
/// release; as a setting, the accountant can raise it.
pub const RATE_MAX_PERCENT: Setting<Percent> = Setting::percent(
    about(
        "finance.rate_max_percent",
        "Найбільша процентна ставка договору, % річних",
        "Найбільша процентна ставка, яку приймає картка фінансового договору (кредит, позика, депозит, оренда): більша ставка вважається помилкою введення",
    ),
    1000,
    bounds(1, 100_000),
)
.group(NormGroup::Finance);

/// Declarations of the module's settings.
pub const DEFS: &[SettingDef] = &[RATE_MAX_PERCENT.def()];

/// Declares the module's settings.
pub(crate) fn register(m: &mut engine::ModuleBuilder<'_>) {
    m.settings(DEFS);
}
