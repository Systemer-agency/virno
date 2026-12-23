//! Catalog `hr.critical_decision` «Рішення про критичність»: decisions that recognize the employer
//! as critical, for the reservation of its employees (Критерії постанови КМУ від 27.01.2023 № 76).

use chrono::NaiveDate;
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::{CatalogFields, FieldEnum};

pub const CRITICAL_DECISION: &str = "hr.critical_decision";
engine::catalog_kind!(
    /// «Рішення про критичність».
    pub CriticalDecision = CRITICAL_DECISION
);
engine::typed_catalog!(CriticalDecision => CriticalDecisionData);

/// The kind of the decision (Порядок бронювання № 76, п. 1): an enterprise critical for the needs
/// of the Armed Forces, or an institution critical for the economy and for the life of the
/// population. Their deferments have different limits (the norms
/// `hr.reservation_term_armed_forces`, `hr.reservation_max_months`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DecisionKind {
    #[value(
        code = "ECONOMY",
        label = "Критично важлива для функціонування економіки та життєдіяльності населення (абз. 5 п. 1 Порядку бронювання)"
    )]
    Economy,
    #[value(
        code = "ARMED_FORCES",
        label = "Критично важливе для потреб ЗСУ, інших військових формувань (абз. 4 п. 1 Порядку бронювання)"
    )]
    ArmedForces,
}

/// The kind of enterprise exempt from the salary threshold for reserved employees (абз. 3 п. 8
/// Порядку бронювання № 76; the norm `hr.reservation_salary_exemptions` sets the dates).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SalaryExemption {
    #[value(
        code = "STATE_OWNED",
        label = "Державне чи комунальне підприємство (установа, організація), господарське товариство з часткою держави або комунальної власності понад 50 %, товариство, понад 50 % якого належить такому товариству зі 100 % часткою держави"
    )]
    StateOwned,
    #[value(code = "RELIGIOUS", label = "Релігійна організація (юридична особа)")]
    Religious,
    #[value(code = "HUMANITARIAN", label = "Верифікована гуманітарна організація")]
    Humanitarian,
    #[value(
        code = "GAS_DISTRIBUTION",
        label = "Оператор газорозподільної системи (до 03.07.2026 — лише працівники аварійних бригад за наказом оператора)"
    )]
    GasDistribution,
    #[value(
        code = "ENERGY_DAMAGED",
        label = "Виробник електричної чи теплової енергії, оператор системи розподілу, вуглевидобувне чи вуглепереробне підприємство з потужностями, зруйнованими або пошкодженими збройною агресією"
    )]
    EnergyDamaged,
    #[value(
        code = "OIL_REFINING",
        label = "Нафтопереробне підприємство з часткою держави понад 25 %"
    )]
    OilRefining,
    #[value(
        code = "PEC_SECURITY",
        label = "Охорона об'єктів паливно-енергетичного комплексу (засновник — товариство зі 100 % часткою держави)"
    )]
    PecSecurity,
    #[value(
        code = "LIFE_SUPPORT_CI",
        label = "Обслуговує об'єкти секторального переліку критичної інфраструктури сектору системи життєзабезпечення"
    )]
    LifeSupportCi,
    #[value(
        code = "ENERGY_SUPPLY_STATE",
        label = "Життєво важливі функції чи послуги з енергозабезпечення (засновник — юридична особа з часткою держави не менше 90 %)"
    )]
    EnergySupplyState,
}

impl SalaryExemption {
    /// The kind of the row of the norm `hr.reservation_salary_exemptions`.
    pub fn norm_code(self) -> crate::hr::model::norms::keys::ReservationExemption {
        use crate::hr::model::norms::keys::ReservationExemption as E;
        match self {
            SalaryExemption::StateOwned => E::StateOwned,
            SalaryExemption::Religious => E::Religious,
            SalaryExemption::Humanitarian => E::Humanitarian,
            SalaryExemption::GasDistribution => E::GasDistribution,
            SalaryExemption::EnergyDamaged => E::EnergyDamaged,
            SalaryExemption::OilRefining => E::OilRefining,
            SalaryExemption::PecSecurity => E::PecSecurity,
            SalaryExemption::LifeSupportCi => E::LifeSupportCi,
            SalaryExemption::EnergySupplyState => E::EnergySupplyState,
        }
    }
}

/// The card of a decision on the criticality (`critical_decision.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct CriticalDecisionData {
    #[field(label = "Орган, що прийняв рішення")]
    pub authority: String,
    #[field(label = "Номер рішення", summary)]
    pub number: Option<String>,
    #[field(label = "Дата рішення", summary)]
    pub date: NaiveDate,
    #[field(label = "Діє до")]
    pub valid_to: Option<NaiveDate>,
    #[field(label = "Критерій (постанова КМУ № 76)", ctor = text)]
    pub criterion: Option<String>,
    /// Older cards leave it blank, which means an institution critical for the economy.
    #[field(
        label = "Вид",
        hint = "Від виду залежить найбільший строк відстрочки: для потреб ЗСУ — строк контракту на поставку, для установи — 12 місяців (п. 3 Порядку бронювання)"
    )]
    pub kind: Option<DecisionKind>,
    #[field(
        label = "Контракт на поставку для потреб ЗСУ до",
        visible_when(Condition::field_in(Self::F.kind, &[DecisionKind::ArmedForces.code()])),
        hint = "Строк відстрочки не може перевищувати строку дії контракту (договору) на поставку для потреб Збройних Сил (абз. 7 п. 3 Порядку бронювання)"
    )]
    pub contract_to: Option<NaiveDate>,
    /// абз. 4 п. 8 Порядку № 76, пп. 6 п. 2 Критеріїв (постанова № 692): the lower multiple of the
    /// minimum wage (`hr.reservation_salary_mult_combat`, `hr.reservation_avg_salary_mult_combat`).
    #[field(
        label = "Територія бойових дій або тимчасово окупована",
        default_value(json!(false)),
        hint = "Підприємство розташоване на території можливих або активних бойових дій чи тимчасово окупованій (Перелік Мінреінтеграції): пороги зарплати — 2,5 мінімальної заробітної плати замість 3 (постанова КМУ № 692)"
    )]
    pub combat_territory: bool,
    /// абз. 3 п. 8 Порядку № 76: the kind of enterprise that the salary threshold for reserved
    /// employees does not apply to; the norm `hr.reservation_salary_exemptions` says which kinds
    /// are exempt on a date. A Дія Сіті resident is recognized by the organization's tax regime,
    /// not by this field.
    #[field(
        label = "Виняток з порогу зарплати заброньованих",
        hint = "Вид підприємства з переліку абз. 3 п. 8 Порядку бронювання: для нього поріг зарплати заброньованих не застосовується (з дати, з якої вид є в переліку). Для державних, енергетичних, газорозподільних, нафтопереробних підприємств, охорони ПЕК і тих, що обслуговують об'єкти критичної інфраструктури, критерій середньої зарплати — середня в регіоні за IV квартал 2021 р. (пп. 6 п. 2 Критеріїв). Резидента Дія Сіті програма бачить з податкового статусу організації"
    )]
    pub salary_exemption: Option<SalaryExemption>,
    #[field(label = "Примітка", ctor = text)]
    pub note: Option<String>,
}

/// Registers the catalog.
pub fn register(m: &mut ModuleBuilder<'_>) {
    let f = CriticalDecisionData::F;
    m.catalog(
        CatalogTypeMeta::of(
            CRITICAL_DECISION,
            "Рішення про критичність",
            "Рішення про критичність",
        )
        .search_by(&["code", "name", f.number.name()])
        .org_scoped()
        .data_of::<CriticalDecisionData>(),
    )
    .place("hr", 61);
}
