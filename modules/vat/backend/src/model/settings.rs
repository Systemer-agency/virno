//! The program settings of «ПДВ»: program habits that no law stands behind, each with the default
//! the module has always used.

use engine::norms::NormGroup;
use engine::settings::{Setting, SettingDef, about, bounds};
use kernel::Days;

/// How many days before the date of an imported incoming tax invoice to search the supplier's
/// purchases for the document it was drawn up on (`vat.invoices.import`). The law sets no matching
/// window.
pub const IMPORT_MATCH_WINDOW_DAYS: Setting<Days> = Setting::days(
    about(
        "vat.import_match_window_days",
        "Вікно зіставлення імпортованих податкових накладних, днів",
        "За скільки днів до дати податкової накладної, завантаженої з файлу, шукати надходження від постачальника, до якого її складено",
    ),
    90,
    bounds(1, 1095),
)
.group(NormGroup::Vat);

/// Declarations of the module's settings.
pub const DEFS: &[SettingDef] = &[IMPORT_MATCH_WINDOW_DAYS.def()];

/// Declares the module's settings.
pub(crate) fn register(m: &mut engine::ModuleBuilder<'_>) {
    m.settings(DEFS);
}
