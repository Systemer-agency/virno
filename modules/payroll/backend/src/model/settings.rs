//! Program settings of «Зарплата» and «Кадри»: conventions of the program that no law backs (the
//! horizons of the HR reminders, the tolerance of a report, the plausibility bounds of an input),
//! each with its default.

use engine::norms::NormGroup;
use engine::settings::{Setting, SettingDef, about, bounds};
use kernel::{Days, Months, Percent};

/// How many days in advance the HR diagnostics (the closing step `payroll.check`) remind about the
/// end of a probation.
pub const DIAGNOSTICS_HORIZON_DAYS: Setting<Days> = Setting::days(
    about(
        "hr.diagnostics_horizon_days",
        "Нагадувати про кінець випробування, днів наперед",
        "За скільки днів до кінця випробування кадрова перевірка (крок закриття «Перевірка зарплати») показує нагадування",
    ),
    7,
    bounds(0, 90),
)
.group(NormGroup::Payroll);

/// How many days in advance a deferral or a reservation counts as ending soon, in the reports
/// «Контроль військового обліку» and «Контроль критеріїв бронювання». Порядок № 1487 and Порядок
/// № 76 set no reminder period.
pub const EXPIRING_SOON_DAYS: Setting<Days> = Setting::days(
    about(
        "hr.expiring_soon_days",
        "Відстрочка спливає скоро, днів",
        "За скільки днів до кінця відстрочки чи бронювання звіти «Контроль військового обліку» і «Контроль критеріїв бронювання» показують, що строк спливає",
    ),
    30,
    bounds(1, 366),
)
.group(NormGroup::Payroll);

/// The tolerance of the «Виконання графіка відпусток» report: a paid vacation fulfils a row of the
/// schedule if it starts no later than this many days after the row ends and ends no earlier than
/// this many days before the row starts (the row counts as moved when its start differs).
pub const VACATION_SCHEDULE_MATCH_DAYS: Setting<Days> = Setting::days(
    about(
        "hr.vacation_schedule_match_days",
        "Допуск зіставлення графіка відпусток з фактом, днів",
        "На скільки днів фактична оплачувана відпустка може відходити від періоду рядка графіка відпусток, щоб звіт «Виконання графіка відпусток» вважав рядок виконаним (перенесеним)",
    ),
    31,
    bounds(0, 366),
)
.group(NormGroup::Payroll);

/// A person card warns when the date of the military registration document is more than this many
/// months later than «Діє з» of its row (a plausibility check with no law behind it).
pub const VOD_DATE_GAP_WARNING_MONTHS: Setting<Months> = Setting::months(
    about(
        "hr.vod_date_gap_warning_months",
        "Попереджати про пізню дату ВОД, місяців",
        "На скільки місяців дата військово-облікового документа може бути пізнішою за «Діє з» рядка військового обліку в картці фізичної особи, перш ніж картка порадить перевірити дату",
    ),
    12,
    bounds(1, 120),
)
.group(NormGroup::Payroll);

/// The highest work rate of an order and of an employee card, as a percentage of the full rate (150
/// is the rate 1,5). The law names no bound (the part-time job limit of Положення № 43 was repealed
/// on 22.11.2022); the program rejects a higher rate as an input error.
pub const WORK_RATE_MAX: Setting<Percent> = Setting::percent(
    about(
        "hr.work_rate_max",
        "Найбільша ставка працівника, % повної ставки",
        "Найбільша ставка в кадровому наказі й картці працівника, у відсотках повної ставки: 150 — ставка 1,5; більша ставка — помилка введення",
    ),
    150,
    bounds(100, 300),
)
.group(NormGroup::Payroll);

/// The greatest percent of the trade union dues in the accounting policy (a plausibility bound of
/// an input: the statute of the union sets the dues).
pub const UNION_DUES_MAX_PERCENT: Setting<Percent> = Setting::percent(
    about(
        "payroll.union_dues_max_percent",
        "Найбільший відсоток профспілкових внесків, %",
        "Найбільший відсоток профспілкових внесків, який приймає облікова політика (розділ «Зарплата»); розмір внесків установлює статут профспілки",
    ),
    10,
    bounds(1, 100),
)
.group(NormGroup::Payroll);

/// Declarations of the module's settings.
pub const DEFS: &[SettingDef] = &[
    DIAGNOSTICS_HORIZON_DAYS.def(),
    EXPIRING_SOON_DAYS.def(),
    VACATION_SCHEDULE_MATCH_DAYS.def(),
    VOD_DATE_GAP_WARNING_MONTHS.def(),
    WORK_RATE_MAX.def(),
    UNION_DUES_MAX_PERCENT.def(),
];

/// Declares the module's settings.
pub(crate) fn register(m: &mut engine::ModuleBuilder<'_>) {
    m.settings(DEFS);
}
