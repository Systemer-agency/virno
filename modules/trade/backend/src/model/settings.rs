//! The settings of «Торгівля» in the program: habits of the program with no law behind them, each
//! with the module's default.

use engine::norms::NormGroup;
use engine::settings::{Setting, SettingDef, about, bounds};
use kernel::Days;

/// The overdue-day intervals of the report «Стан розрахунків з контрагентами»: the upper bounds of
/// the aging columns in ascending order; the last column is «понад» the last bound. The law names
/// no intervals: П(С)БО 10 п. 9 groups the receivables «за строками непогашення», and the
/// enterprise chooses the groups.
pub const AGING_INTERVALS_DAYS: Setting<Vec<Days>> = Setting::days_list(
    about(
        "trade.aging_intervals_days",
        "Інтервали прострочення у звіті про стан розрахунків, днів",
        "Верхні межі колонок прострочення у звіті «Стан розрахунків з контрагентами», за зростанням: 30, 60, 90 — колонки 1–30, 31–60, 61–90 і понад 90 днів. Перший інтервал — також поріг показників «Прострочена заборгованість покупців» і «Прострочена заборгованість постачальникам», останній — межа: рахунок, строк оплати якого минув давніше, показник і звіт «Рахунки покупцям без оплати» не показують",
    ),
    &[30, 60, 90],
    bounds(1, 3650),
)
.group(NormGroup::Trade);

/// The days to pay a customer invoice that has no «Оплатити до» and whose contract has no «Строк
/// оплати, днів», for the signal and the report «Рахунки покупцям без оплати» (the contract's term
/// comes first, ЦК ст. 693 ч. 1). No norm: an invoice is not a primary document and makes no
/// obligation by itself. The default 7 is the analogy of ЦК ст. 693 ч. 1, ст. 530 ч. 2: a
/// prepayment without a term in the contract is made within seven days from the demand, and an
/// invoice for a prepayment may be the demand (the joint chamber of КГС ВС, 20.03.2026, справа
/// № 914/2625/23).
pub const INVOICE_PAYMENT_DAYS: Setting<Days> = Setting::days(
    about(
        "trade.invoice_payment_days",
        "Строк оплати рахунку покупцю без дати «Оплатити до», днів",
        "Скільки днів від дати рахунку покупцю без дати «Оплатити до» чекати оплати, перш ніж показати його серед рахунків без оплати, коли в договорі немає «Строку оплати, днів» (строк договору — перший, ЦК ст. 693 ч. 1). Норми закону немає; типово 7 — за аналогією з семиденним строком від вимоги (ЦК ст. 530 ч. 2)",
    ),
    7,
    bounds(0, 365),
)
.group(NormGroup::Trade);

/// Declarations of the module's settings.
pub const DEFS: &[SettingDef] = &[AGING_INTERVALS_DAYS.def(), INVOICE_PAYMENT_DAYS.def()];

/// Declares the module's settings.
pub(crate) fn register(m: &mut engine::ModuleBuilder<'_>) {
    m.settings(DEFS);
}
