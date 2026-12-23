//! The module's legal norms as typed keys: the thresholds of the enterprise categories (Закон
//! № 996-XIV, ч. 2 ст. 2) and the family of average annual official NBU euro rates
//! `statements.eur_avg_rate_<рік>` used to convert them. Their built-in versions are in the data
//! file `norms/statements.yaml`.
//!
//! The thresholds in euros and the rate are read as the exact numbers of their versions (the
//! answers of `statements.category.get` write them with their scale, `"350000"`, `"47.0635"`): the
//! keys are numbers ([`Norm::number`]) whose descriptions keep the units of the norms.

use engine::norms::keys::{Norm, NormFamilyKey, NotInForce, def};
use engine::norms::{
    NUMBER as KD, NormDef, NormGroup, NormKind::Integer as KI, NormSwitch, NormUnit,
};
use kernel::Exact;

/// A category threshold in euros (`INTEGER`; the unit is the euro). The thresholds are «не діє»
/// before 01.01.2018: Закон № 996-XIV had no categories before the Закон від 05.10.2017
/// № 2164-VIII. Small enterprises were then defined by the Господарський кодекс (ч. 7 ст. 63, з
/// 19.04.2012 ч. 3 ст. 55: the number of employees and the annual income, two criteria, both
/// required), which the program does not apply ([`CATEGORY_BEFORE_2018`]).
const fn eur(code: &'static str, label: &'static str) -> Norm<Exact, NotInForce> {
    Norm::number(def(code, label, KI, None).with_unit(NormUnit::Eur)).or_not_in_force()
}

/// A threshold of the average number of employees of a category; «не діє» before 01.01.2018.
const fn employees(code: &'static str, label: &'static str) -> Norm<u32, NotInForce> {
    Norm::count(def(code, label, KI, None)).or_not_in_force()
}

/// What `statements.category.get` says about a year before 2018, when the thresholds are not in
/// force (a limitation of the program).
pub const CATEGORY_BEFORE_2018: &str = "Категорію підприємства програма визначає з 2018 року (ч. 2 ст. 2 Закону № 996-XIV у редакції Закону № 2164-VIII). До 2018 року закон таких категорій не мав: малі підприємства визначали за Господарським кодексом — за кількістю працівників і річним доходом; цих критеріїв програма не застосовує";

/// Мікропідприємство: балансова вартість активів, євро.
pub const CATEGORY_MICRO_ASSETS_EUR: Norm<Exact, NotInForce> = eur(
    "statements.category_micro_assets_eur",
    "Мікропідприємство: балансова вартість активів, євро",
);
/// Мікропідприємство: чистий дохід, євро.
pub const CATEGORY_MICRO_REVENUE_EUR: Norm<Exact, NotInForce> = eur(
    "statements.category_micro_revenue_eur",
    "Мікропідприємство: чистий дохід, євро",
);
/// Мікропідприємство: середня кількість працівників.
pub const CATEGORY_MICRO_EMPLOYEES: Norm<u32, NotInForce> = employees(
    "statements.category_micro_employees",
    "Мікропідприємство: середня кількість працівників",
);
/// Мале підприємство: балансова вартість активів, євро.
pub const CATEGORY_SMALL_ASSETS_EUR: Norm<Exact, NotInForce> = eur(
    "statements.category_small_assets_eur",
    "Мале підприємство: балансова вартість активів, євро",
);
/// Мале підприємство: чистий дохід, євро.
pub const CATEGORY_SMALL_REVENUE_EUR: Norm<Exact, NotInForce> = eur(
    "statements.category_small_revenue_eur",
    "Мале підприємство: чистий дохід, євро",
);
/// Мале підприємство: середня кількість працівників.
pub const CATEGORY_SMALL_EMPLOYEES: Norm<u32, NotInForce> = employees(
    "statements.category_small_employees",
    "Мале підприємство: середня кількість працівників",
);
/// Середнє підприємство: балансова вартість активів, євро.
pub const CATEGORY_MEDIUM_ASSETS_EUR: Norm<Exact, NotInForce> = eur(
    "statements.category_medium_assets_eur",
    "Середнє підприємство: балансова вартість активів, євро",
);
/// Середнє підприємство: чистий дохід, євро.
pub const CATEGORY_MEDIUM_REVENUE_EUR: Norm<Exact, NotInForce> = eur(
    "statements.category_medium_revenue_eur",
    "Середнє підприємство: чистий дохід, євро",
);
/// Середнє підприємство: середня кількість працівників.
pub const CATEGORY_MEDIUM_EMPLOYEES: Norm<u32, NotInForce> = employees(
    "statements.category_medium_employees",
    "Середнє підприємство: середня кількість працівників",
);

// The statements' filing rules («з якого періоду не подають, до якого числа подають» are norms set
// by the form's owner, not part of its XML structure). Read on the last day of the reporting
// period.
/// Interim financial statements filed separately from the return (to the statistics authority) are
/// due no later than this day of the month that follows the reporting quarter (Порядок № 419, п. 5
/// абз. 5).
pub const INTERIM_DEADLINE_DAY: Norm<u32> = Norm::whole(def(
    "statements.interim_deadline_day",
    "Проміжна фінансова звітність — не пізніше цього числа місяця, що настає за звітним кварталом (Порядок № 419, п. 5 абз. 5)",
    KI,
    None,
));
/// Annual financial statements of micro and small enterprises and of non-business companies are due
/// no later than this day of the year that follows the reporting year, `ММ-ДД` (Порядок № 419, п. 5
/// абз. 1).
pub const ANNUAL_DEADLINE: Norm<String> = Norm::code_value(def(
    "statements.annual_deadline",
    "Річна фінансова звітність мікро-, малих підприємств — не пізніше цього дня року, що настає за звітним, ММ-ДД (Порядок № 419, п. 5 абз. 1)",
    engine::norms::NormKind::Code,
    None,
));
/// Мікропідприємство й непідприємницьке товариство проміжної фінансової звітності не подають
/// (Порядок № 419, п. 2: скорочена річна звітність).
pub const MICRO_INTERIM_NOT_FILED: NormSwitch = NormSwitch::new(def(
    "statements.micro_interim_not_filed",
    "Мікропідприємство проміжної фінансової звітності не подає (Порядок № 419, п. 2)",
    KI,
    None,
));
/// № 1-підприємництво (річна) is due no later than this day of the year that follows the reporting
/// year, `ММ-ДД` (from the official form, наказ Держстату). «Не діє» before the report for 2025:
/// the deadline is part of each year's form, and the program has the forms from the report for 2025
/// on (наказ Держстату від 20.06.2025 № 96); an earlier year is rejected by
/// `SurveyForm::edition_for`.
pub const ENTERPRISE_SURVEY_DEADLINE: Norm<String, NotInForce> = Norm::code_value(def(
    "statements.enterprise_survey_deadline",
    "№ 1-підприємництво (річна) — не пізніше цього дня року, що настає за звітним, ММ-ДД (бланк форми, наказ Держстату)",
    engine::norms::NormKind::Code,
    None,
))
.or_not_in_force();

/// The prefix of the family [`EUR_AVG_RATE`].
pub const EUR_AVG_RATE_PREFIX: &str = "statements.eur_avg_rate_";

/// The average official euro rate of a year, грн (`statements.eur_avg_rate_<рік>`): one code per
/// year, and the member is the year (`2025`).
pub const EUR_AVG_RATE: NormFamilyKey<Exact> = NormFamilyKey::of(
    EUR_AVG_RATE_PREFIX,
    Norm::number(
        def(
            "statements.eur_avg_rate_<рік>",
            "Середньорічний офіційний курс євро за рік, грн",
            KD,
            Some(4),
        )
        .with_unit(NormUnit::UahPerEur)
        .group(NormGroup::Statements),
    ),
);

/// Whether `code` is a code of the family [`EUR_AVG_RATE`]: four digits of a year after the
/// prefix.
pub fn is_eur_avg_rate_code(code: &str) -> bool {
    code.strip_prefix(EUR_AVG_RATE_PREFIX)
        .is_some_and(|year| year.len() == 4 && year.chars().all(|c| c.is_ascii_digit()))
}

/// The module's norms in the group «Фінансова звітність» (`m.norms`: `norms.list`, the checks of
/// `norms.versions.set`); the rates of the years are the family [`EUR_AVG_RATE`].
pub const NORM_DEFS: &[NormDef] = &engine::norms::in_group(
    NormGroup::Statements,
    [
        CATEGORY_MICRO_ASSETS_EUR.def(),
        CATEGORY_MICRO_REVENUE_EUR.def(),
        CATEGORY_MICRO_EMPLOYEES.def(),
        CATEGORY_SMALL_ASSETS_EUR.def(),
        CATEGORY_SMALL_REVENUE_EUR.def(),
        CATEGORY_SMALL_EMPLOYEES.def(),
        CATEGORY_MEDIUM_ASSETS_EUR.def(),
        CATEGORY_MEDIUM_REVENUE_EUR.def(),
        CATEGORY_MEDIUM_EMPLOYEES.def(),
        INTERIM_DEADLINE_DAY.def(),
        ANNUAL_DEADLINE.def(),
        MICRO_INTERIM_NOT_FILED.def(),
        ENTERPRISE_SURVEY_DEADLINE.def(),
    ],
);

/// Declares the norms of the module, the family of the rates and their built-in versions.
pub(crate) fn register(m: &mut engine::ModuleBuilder<'_>) {
    m.norms(NORM_DEFS);
    m.contribute::<engine::app::NormFamilies>(EUR_AVG_RATE.family(is_eur_avg_rate_code));
    // The built-in versions, compiled in.
    m.norm_data(engine::norm_data!("norms/statements.yaml"));
}
