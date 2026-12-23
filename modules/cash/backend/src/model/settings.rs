//! Program settings of «Гроші»: habits of the program that no law stands behind, each with the
//! default the module works with.

use engine::norms::NormGroup;
use engine::settings::{Setting, SettingDef, about, bounds};
use kernel::Days;

/// How many days after a day of payments the advance reports are searched for the rows paid on that
/// day: an advance report is filed after the payments it contains, so the cash settlement limit of
/// a day (п. 6 розд. II Положення НБУ № 148) counts the rows of the reports dated up to this many
/// days later. The law names no depth of the search: it only sets the term of the report after a
/// trip (пп. 170.9.2 ПКУ before its change), and a trip abroad may last longer.
pub const ADVANCE_REPORT_WINDOW_DAYS: Setting<Days> = Setting::days(
    about(
        "cash.advance_report_window_days",
        "Вікно пошуку авансових звітів, днів",
        "Скільки днів після дня розрахунку шукати авансові звіти з рядками, оплаченими готівкою того дня: граничну суму розрахунків готівкою за день перевіряють разом з ними",
    ),
    60,
    bounds(1, 366),
)
.group(NormGroup::Money);

/// Declarations of the module's settings.
pub const DEFS: &[SettingDef] = &[ADVANCE_REPORT_WINDOW_DAYS.def()];

/// Declares the module's settings.
pub(crate) fn register(m: &mut engine::ModuleBuilder<'_>) {
    m.settings(DEFS);
}
