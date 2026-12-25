//! The core card `employee` (`engine::people`) extended with the employment, the pay, the work
//! schedule and the vacation rights of the payroll and the personnel records, and its typed view
//! [`Employee`].

/// The code of the core card.
pub use engine::people::EMPLOYEE;

use chrono::NaiveDate;
use engine::analytics::{Analytics, CostAddress};
use engine::extension::{Checks, ExtRow, Of, TargetField};
use engine::kinds::{Employee as EmployeeKind, ExpenseItem, Organization};
use engine::meta::Condition;
use engine::meta::FieldKind;
use engine::people::EmployeeData;
use engine::people::person::Person;
use engine::prelude::*;
use engine::typed::{
    CatalogFields, DocFields, DocTables, FieldEnum, FieldSet, FieldValue, Kind, Ref, TypedRow,
};
use kernel::Days;
use kernel::Percent;

use crate::hr::model::catalogs::work_schedule::WorkSchedule;
use crate::hr::model::work_rate::WorkRate;
use crate::model::settings::WORK_RATE_MAX;
use crate::payroll::{SICK_PERCENTS, SickPercent};

mod checks;
use checks::explicit_account;
pub(crate) use checks::{employee_errors, employee_warnings};

/// Accounts an employee's labour costs may be charged to (24 — брак у виробництві).
pub const EXPENSE_ACCOUNTS: &[&str] = &[
    engine::acc::PRODUCTION.code(),
    engine::acc::PRODUCTION_DEFECTS.code(),
    engine::acc::OVERHEADS.code(),
    engine::acc::ADMINISTRATIVE_EXPENSES.code(),
    engine::acc::SELLING_EXPENSES.code(),
];

/// Kinds of employment of an employee record: the values of [`EmploymentType`].
pub const EMPLOYMENT_TYPES: &[(&str, &str)] = &[
    ("MAIN", "Основне місце роботи"),
    ("INTERNAL_COMBO", "Внутрішнє сумісництво"),
    ("EXTERNAL_COMBO", "Зовнішнє сумісництво"),
    ("GPH", "Цивільно-правовий договір (ЦПД)"),
    // A gig specialist of a Дія Сіті resident (Закон № 1667-IX, a гіг-контракт; the articles are
    // unverified). The contract is `payroll.gph_contract` of the kind `GIG`.
    ("GIG", "Гіг-спеціаліст (гіг-контракт, Дія Сіті)"),
];

/// Codes of the employment kinds that may be reserved ([`EmploymentType::reservable`]): the
/// condition of the «Працівник» field in «Бронювання працівника».
pub const RESERVABLE_EMPLOYMENT: &[&str] = &["MAIN", "INTERNAL_COMBO", "EXTERNAL_COMBO", "GIG"];

/// Kind of employment of an employee record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EmploymentType {
    Main,
    InternalCombo,
    ExternalCombo,
    Gph,
    /// A gig specialist of a Дія Сіті resident (works under a gig contract, not on the staff).
    Gig,
}

impl EmploymentType {
    /// The kind for a stored code; `None` if blank or unknown. Saving writes the main place of work
    /// by default (`default_value` of [`EmployeeJob::employment_type`]), and the typed field
    /// rejects any other code, so a card in a new database always holds a listed code.
    pub fn parse(code: &str) -> Option<Self> {
        match code {
            "MAIN" => Some(EmploymentType::Main),
            "INTERNAL_COMBO" => Some(EmploymentType::InternalCombo),
            "EXTERNAL_COMBO" => Some(EmploymentType::ExternalCombo),
            "GPH" => Some(EmploymentType::Gph),
            "GIG" => Some(EmploymentType::Gig),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            EmploymentType::Main => "MAIN",
            EmploymentType::InternalCombo => "INTERNAL_COMBO",
            EmploymentType::ExternalCombo => "EXTERNAL_COMBO",
            EmploymentType::Gph => "GPH",
            EmploymentType::Gig => "GIG",
        }
    }

    /// Whether the kind may be reserved for the mobilization period. Labour relations qualify (a
    /// labour contract, including a combined job), because the reservation covers
    /// військовозобов'язаних «працівників» (Порядок бронювання, постанова КМУ № 76, unverified).
    /// For now a gig specialist of a Дія Сіті resident qualifies too; a civil-law contract never
    /// does. The values are in [`RESERVABLE_EMPLOYMENT`].
    pub fn reservable(self) -> bool {
        match self {
            EmploymentType::Main
            | EmploymentType::InternalCombo
            | EmploymentType::ExternalCombo
            | EmploymentType::Gig => true,
            EmploymentType::Gph => false,
        }
    }

    /// The label of [`EMPLOYMENT_TYPES`].
    pub fn label(self) -> &'static str {
        EMPLOYMENT_TYPES
            .iter()
            .find(|(c, _)| *c == self.code())
            // saturate: text for the user: a missing value shows as empty text
            .map_or("", |(_, l)| l)
    }

    /// Works under a contract (ЦПХ or a gig contract), not on the staff: no hire order,
    /// timesheet, vacations or payroll accruals; the fee is accrued by the act `payroll.gph_act`.
    pub fn is_contractor(self) -> bool {
        matches!(self, EmploymentType::Gph | EmploymentType::Gig)
    }

    /// Whether this is the main place of work (Д1, графа 21 «Ознака основного місця роботи»). Only
    /// a labour contract can be one (п. 12 ч. 1 ст. 1 Закону № 2464-VI: «основне місце роботи —
    /// місце роботи, де працівник працює на підставі укладеного трудового договору, та визначене
    /// ним як основне»). A civil-law contract and a gig contract («гіг-контракт — цивільно-правовий
    /// договір», п. 1 ч. 1 ст. 1 Закону № 1667-IX) are not, and a combined job is not the main one.
    pub fn is_main_place(self) -> bool {
        self == EmploymentType::Main
    }

    /// A combined job (сумісництво), internal or external.
    pub fn is_combo(self) -> bool {
        matches!(
            self,
            EmploymentType::InternalCombo | EmploymentType::ExternalCombo
        )
    }
}

/// Pay systems of an employee: the values of [`PayType`].
pub const PAY_TYPES: &[(&str, &str)] = PayType::OPTIONS;

/// Kinds of the employment contract (КЗпП ст. 21, 21-1, 23; Д1 гр. 26): the values of
/// [`ContractKind`].
pub const CONTRACT_KINDS: &[(&str, &str)] = ContractKind::OPTIONS;

/// Seasonal or temporary work (Указ ПВР СРСР від 24.09.1974 № 310-IX, п. 1 — сезонні роботи;
/// № 311-IX, п. 1 — тимчасові: «прийняті на роботу на строк до двох місяців, а для заміщення
/// тимчасово відсутніх працівників … — до чотирьох місяців»): a seasonal contract, or a fixed-term
/// contract that lasts no more than two months from the hire date to its end (four for a
/// replacement). A fixed-term contract without these dates is not temporary (unverified).
pub fn seasonal_or_temporary(
    kind: Option<ContractKind>,
    (hire, end): (Option<NaiveDate>, Option<NaiveDate>),
    replacement: bool,
) -> bool {
    match (kind, hire, end) {
        (Some(ContractKind::Seasonal), _, _) => true,
        (Some(ContractKind::Fixed), Some(hire), Some(end)) => {
            let months = if replacement { 4 } else { 2 };
            hire.checked_add_months(chrono::Months::new(months))
                .is_some_and(|limit| end < limit)
        }
        _ => false,
    }
}

/// Contract kinds with an end date.
pub fn contract_has_end(kind: &str) -> bool {
    ContractKind::parse(kind).is_some_and(ContractKind::has_end)
}

/// The kind of the employment contract (КЗпП ст. 21, 21-1, 23; Д1 гр. 26).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContractKind {
    #[value(code = "INDEFINITE", label = "Безстроковий")]
    Indefinite,
    #[value(code = "FIXED", label = "Строковий (ст. 23 КЗпП)")]
    Fixed,
    #[value(code = "SEASONAL", label = "Сезонний")]
    Seasonal,
    #[value(
        code = "NONFIXED_HOURS",
        label = "З нефіксованим робочим часом (ст. 21-1 КЗпП)"
    )]
    NonfixedHours,
    #[value(code = "CONTRACT", label = "Контракт")]
    Contract,
}

impl ContractKind {
    /// A contract with an end date: a fixed-term one (ст. 23 КЗпП), a seasonal work, a contract.
    pub fn has_end(self) -> bool {
        match self {
            ContractKind::Fixed | ContractKind::Seasonal | ContractKind::Contract => true,
            ContractKind::Indefinite | ContractKind::NonfixedHours => false,
        }
    }
}

/// Makes [`EmploymentType`] a card field. The enum keeps its own [`EmploymentType::parse`], so the
/// trait is implemented by hand, the way the derive does it.
impl FieldEnum for EmploymentType {
    const ALL: &'static [Self] = &[
        EmploymentType::Main,
        EmploymentType::InternalCombo,
        EmploymentType::ExternalCombo,
        EmploymentType::Gph,
        EmploymentType::Gig,
    ];
    fn code(self) -> &'static str {
        EmploymentType::code(self)
    }
    fn label(self) -> &'static str {
        EmploymentType::label(self)
    }
}

impl FieldValue for EmploymentType {
    const KINDS: &'static [FieldKind] = &[FieldKind::Enum];
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::enumeration(name, label, EMPLOYMENT_TYPES)
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        engine::typed::__private::read_enum::<Self>(key, key, v)
    }
    fn read_labeled(key: &str, label: &str, v: Option<&Value>) -> Result<Option<Self>> {
        engine::typed::__private::read_enum::<Self>(key, label, v)
    }
    fn write_value(&self) -> Value {
        Value::String(self.code().to_string())
    }
}

/// The pay system of an employee.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PayType {
    #[value(code = "SALARY", label = "Посадовий оклад")]
    Salary,
    #[value(code = "HOURLY", label = "Погодинна тарифна ставка")]
    Hourly,
}

/// Why the card has 100 % of the sick pay: the confirmation of the accountant for the check of the
/// closing (`hr.sick_percent_unconfirmed`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SickPayGround {
    /// п. 4 ч. 1 ст. 17 Закону № 1105-XIV, by the register of the insured persons.
    #[value(code = "TENURE", label = "Страховий стаж понад 8 років")]
    Tenure,
    /// п. 5 ч. 1 ст. 17: regardless of the tenure.
    #[value(code = "PRIVILEGE", label = "Пільгова категорія, незалежно від стажу")]
    Privilege,
}

/// Kinds of rights to annual additional vacations (Закон «Про відпустки» ст. 7, 8, 16-2, 19; Закон
/// № 796-XII ст. 20, 21, 30).
///
/// The rights of ст. 7 and п. 1, 2 ч. 1 ст. 8 are **alternative**: the additional vacation is
/// granted «за однією підставою, обраною працівником» (ч. 1 ст. 10), that is, one ground per
/// working year. Several grounds apply only to the positions marked «*» in the Lists (постанова КМУ
/// від 17.11.1997 № 1290, п. 1 абз. 4; the card flag `additionalSeveralGrounds`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VacationRightKind {
    #[value(
        code = "ADDITIONAL_HAZARD",
        label = "За роботу із шкідливими і важкими умовами праці (ст. 7)"
    )]
    AdditionalHazard,
    /// Work of a special nature according to the List (п. 1 ч. 1 ст. 8; додаток 2 до постанови
    /// № 1290), for example work on computers (розд. XXII, поз. 58: up to 4 days).
    #[value(
        code = "ADDITIONAL_SPECIAL",
        label = "За особливий характер праці — за Списком (п. 1 ч. 1 ст. 8)"
    )]
    AdditionalSpecial,
    #[value(
        code = "ADDITIONAL_IRREGULAR",
        label = "За ненормований робочий день (п. 2 ч. 1 ст. 8)"
    )]
    AdditionalIrregular,
    #[value(code = "CHILDREN", label = "Працівникам, які мають дітей (ст. 19)")]
    Children,
    /// Additional Chornobyl leave for a category 1 person (Закон № 796-XII п. 22 ч. 1 ст. 20): «14
    /// робочих днів на рік», which is 16 calendar days (Порядок № 936 п. 4 пп. 9).
    #[value(
        code = "CHORNOBYL_1",
        label = "Постраждалим від Чорнобильської катастрофи, категорія 1 (п. 22 ч. 1 ст. 20 Закону № 796-XII)"
    )]
    Chornobyl1,
    /// Category 2: the leave of п. 22 ч. 1 ст. 20 by п. 1 ч. 1 ст. 21 Закону № 796-XII.
    #[value(
        code = "CHORNOBYL_2",
        label = "Постраждалим від Чорнобильської катастрофи, категорія 2 (п. 1 ч. 1 ст. 21 Закону № 796-XII)"
    )]
    Chornobyl2,
    /// One of the parents of a child with a disability caused by the Chornobyl disaster (п. 3
    /// ч. 3 ст. 30 Закону № 796-XII).
    #[value(
        code = "CHORNOBYL_PARENT",
        label = "Одному з батьків дитини з інвалідністю, пов'язаною з Чорнобильською катастрофою (п. 3 ч. 3 ст. 30 Закону № 796-XII)"
    )]
    ChornobylParent,
    /// ст. 16-2 Закону «Про відпустки» (ст. 77-2 КЗпП): 14 paid calendar days a year. It is not an
    /// annual vacation (розділ III of the Law); its vacation kind is `VETERAN`.
    #[value(
        code = "VETERAN",
        label = "Окремим категоріям громадян: учасникам бойових дій, особам з інвалідністю внаслідок війни та ін. (ст. 16-2)"
    )]
    Veteran,
    #[value(code = "COLLECTIVE", label = "За колективним або трудовим договором")]
    Collective,
    #[value(
        code = "OTHER",
        label = "Інша щорічна додаткова, передбачена законодавством"
    )]
    Other,
}

/// Order wording for the grounds of the additional Chornobyl leave when the card names none in
/// force on the first day of the leave: all three (Закон № 796-XII п. 22 ч. 1 ст. 20 for category
/// 1, п. 1 ч. 1 ст. 21 for category 2, п. 3 ч. 3 ст. 30 for a parent).
pub const CHORNOBYL_GROUNDS_ALL: &str = "п. 22 ч. 1 ст. 20, п. 1 ч. 1 ст. 21, п. 3 ч. 3 ст. 30";

impl VacationRightKind {
    /// The order wording of the ground for the additional Chornobyl leave (`None` if the right is
    /// not a Chornobyl one).
    pub fn chornobyl_ground(self) -> Option<&'static str> {
        match self {
            VacationRightKind::Chornobyl1 => Some("п. 22 ч. 1 ст. 20"),
            VacationRightKind::Chornobyl2 => Some("п. 1 ч. 1 ст. 21"),
            VacationRightKind::ChornobylParent => Some("п. 3 ч. 3 ст. 30"),
            VacationRightKind::AdditionalHazard
            | VacationRightKind::AdditionalSpecial
            | VacationRightKind::AdditionalIrregular
            | VacationRightKind::Children
            | VacationRightKind::Veteran
            | VacationRightKind::Collective
            | VacationRightKind::Other => None,
        }
    }

    /// Whether this is one of the alternative grounds of ч. 1 ст. 10 Закону «Про відпустки» (ст. 7,
    /// п. 1 і п. 2 ч. 1 ст. 8), of which the employee chooses one. Leave under the collective
    /// agreement and the other additional vacations set by law are granted on top of it.
    pub fn is_alternative_ground(self) -> bool {
        match self {
            VacationRightKind::AdditionalHazard
            | VacationRightKind::AdditionalSpecial
            | VacationRightKind::AdditionalIrregular => true,
            VacationRightKind::Children
            | VacationRightKind::Chornobyl1
            | VacationRightKind::Chornobyl2
            | VacationRightKind::ChornobylParent
            | VacationRightKind::Veteran
            | VacationRightKind::Collective
            | VacationRightKind::Other => false,
        }
    }

    /// The norm with the legal maximum of the right per working year, and its article (ст. 7 ч. 1:
    /// `hr.hazard_leave_max_days`; п. 1 ч. 1 ст. 8: `hr.special_leave_max_days`; п. 2 ч. 1 ст. 8:
    /// `hr.irregular_leave_max_days`). `None` if no legal maximum applies here (the act or the
    /// agreement sets it, or another check enforces it).
    pub fn law_max_days(self) -> Option<(engine::norms::Norm<kernel::Days>, &'static str)> {
        use crate::hr::model::norms::keys;
        match self {
            VacationRightKind::AdditionalHazard => Some((keys::HAZARD_LEAVE_MAX_DAYS, "ст. 7")),
            VacationRightKind::AdditionalSpecial => {
                Some((keys::SPECIAL_LEAVE_MAX_DAYS, "п. 1 ч. 1 ст. 8"))
            }
            VacationRightKind::AdditionalIrregular => {
                Some((keys::IRREGULAR_LEAVE_MAX_DAYS, "п. 2 ч. 1 ст. 8"))
            }
            VacationRightKind::Children
            | VacationRightKind::Chornobyl1
            | VacationRightKind::Chornobyl2
            | VacationRightKind::ChornobylParent
            | VacationRightKind::Veteran
            | VacationRightKind::Collective
            | VacationRightKind::Other => None,
        }
    }

    /// The order wording after «Надати» for an additional vacation on this ground (типова форма
    /// № П-3; the order shows the employee's choice under ч. 1 ст. 10). `basis` is the «Підстава»
    /// of the card's right; the wording names it for leave under the collective agreement and the
    /// other leaves set by law. `None` if this is not a ground of an annual additional vacation
    /// (its own vacation kind prints it).
    pub fn order_text(self, basis: Option<&str>) -> Option<String> {
        let with = |text: &str| match basis.map(str::trim).filter(|b| !b.is_empty()) {
            Some(b) => format!("{text} ({b})"),
            None => text.to_string(),
        };
        match self {
            VacationRightKind::AdditionalHazard => Some(
                "щорічну додаткову відпустку за роботу із шкідливими і важкими умовами праці (ст. 7 Закону України «Про відпустки»)".into(),
            ),
            VacationRightKind::AdditionalSpecial => Some(
                "щорічну додаткову відпустку за особливий характер праці (п. 1 ч. 1 ст. 8 Закону України «Про відпустки»)".into(),
            ),
            VacationRightKind::AdditionalIrregular => Some(
                "щорічну додаткову відпустку за особливий характер праці працівникові з ненормованим робочим днем (п. 2 ч. 1 ст. 8 Закону України «Про відпустки»)".into(),
            ),
            // ч. 1 ст. 4, п. 1 абз. 5: «інші додаткові відпустки, передбачені законодавством»
            VacationRightKind::Other => {
                Some(with("щорічну додаткову відпустку, передбачену законодавством"))
            }
            // ч. 2 ст. 4, ч. 3 ст. 23
            VacationRightKind::Collective => {
                Some(with("додаткову відпустку, встановлену колективним договором"))
            }
            VacationRightKind::Children
            | VacationRightKind::Chornobyl1
            | VacationRightKind::Chornobyl2
            | VacationRightKind::ChornobylParent
            | VacationRightKind::Veteran => None,
        }
    }
}

/// The values of [`VacationRightKind`].
pub const VACATION_RIGHT_KINDS: &[(&str, &str)] = VacationRightKind::OPTIONS;

/// Typed view of an `employee` catalog item.
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the yes/no attributes of the card of an employee (psp, disabled, esv_min_exempt, part_time): independent fields of the stored card, each a checkbox of the form, read by name — not a state; the system of pay and the kind of the contract are their enumerations (`pay_type`, `contract_kind`)"
)]
pub struct Employee {
    pub id: Id,
    pub org: Option<Id>,
    pub name: String,
    pub code: String,
    pub rnokpp: String,
    /// Current (card) account for salary transfers, normalized: no spaces, upper case.
    pub iban: String,
    pub position: Option<Id>,
    pub salary: Amount,
    pub work_rate: WorkRate,
    /// The account of the card's cost address (92 if blank).
    pub expense_account: String,
    /// The expense item of the address; `None` means the posting uses «Заробітна плата».
    pub expense_item: Option<Id>,
    /// The other values of the address — the types of R of the organization.
    pub expense_dims: Analytics,
    pub psp: bool,
    /// Kind of social tax benefit (`engine::core_catalogs::PSP_KINDS`), used when the person card
    /// has no dated benefits; empty means `basic`.
    pub psp_kind: String,
    /// Number of children under 18 for the benefits per child (пп. 169.1.2, 169.1.3).
    pub psp_children: i64,
    pub disabled: bool,
    /// The percent of the sick pay by the insurance tenure; `None` — not entered: no percent of ч. 1
    /// ст. 17 Закону № 1105-XIV has a ground, 100 % the least of all.
    pub sick_percent: Option<Percent>,
    pub hire_date: Option<Date>,
    pub dismissal_date: Option<Date>,
    /// The natural person (the tenant-level card `person`). Every employee has one: saving links or
    /// creates it (`engine::people::EmployeeCatalog::linked_card`).
    pub person: Ref<Person>,
    /// Division (core catalog `division`).
    pub division: Option<Id>,
    pub employment: EmploymentType,
    /// The main record of an internal combined job.
    pub main_record: Option<Id>,
    /// The minimum ESV base does not apply (ч. 5 ст. 8 Закону № 2464-VI, exemptions).
    pub esv_min_exempt: bool,
    /// Part-time work (Д1, графа 22).
    pub part_time: bool,
    /// Base month of the indexation (Порядок № 1078, п. 4); `None`: no automatic indexation.
    pub indexation_base_month: Option<Period>,
    /// Work schedule of the card; `None`: the organization's `5x40`.
    pub work_schedule: Option<Id>,
    /// Pay system: for hourly pay, the salary in the terms is the hourly rate
    /// ([`Employee::is_hourly`]).
    pub pay_type: PayType,
    /// Annual main vacation above the law by the collective agreement.
    pub annual_days: Option<i64>,
    /// The kind of the employment contract (КЗпП ст. 21, 21-1, 23); `None`: not entered.
    pub contract_kind: Option<ContractKind>,
    /// The end of a fixed-term contract.
    pub contract_end: Option<Date>,
    /// The employee a fixed-term contract replaces while he is absent (Указ № 311-IX, п. 1).
    pub replaces_employee: Option<Ref<EmployeeKind>>,
    /// For an external combined job: the certificate from the main place of work about the income
    /// subject to indexation there (п. 7 Порядку № 1078). `None` means there is no certificate, and
    /// no indexation is accrued for the combined job.
    pub main_job_indexed_income: Option<Amount>,
}

impl Employee {
    pub fn from_item(item: &CatalogItem) -> Result<Self> {
        let d = &item.data;
        let (core, job, terms) = (EmployeeData::F, EmployeeJob::F, EmployeeTerms::F);
        // saturate: a blank value means it was not entered (none / 0 / empty), as the form shows it
        let rate = d.read(terms.work_rate)?.unwrap_or(WorkRate::FULL);
        let percent = engine::fields::value::opt_decimal(
            terms.sick_pay_percent.name(),
            d.read(terms.sick_pay_percent)?.map(Value::String).as_ref(),
        )?;
        // saturate: an optional value that was not entered means none (0 / empty), as the form
        // shows it
        let text = |v: Option<String>| v.unwrap_or_default();
        let expense = d.read(terms.expense)?;
        Ok(Employee {
            id: item.id,
            org: item.org.or(d.read(DataOrg::F.org)?.map(|r| r.id())),
            name: item.name.clone(),
            code: item.code.clone(),
            rnokpp: text(d.read(core.rnokpp)?),
            iban: text(d.read(terms.iban)?),
            position: d.read(core.position)?.map(|r| r.id()),
            // saturate: a blank value means it was not entered (none / 0 / empty), as the form shows it
            salary: d.read(terms.salary)?.unwrap_or_default(),
            work_rate: WorkRate::new(rate.value()),
            expense_account: expense.as_ref().map_or_else(
                // A blank wage address means 92, which is what the card proposes (terms_fill).
                || engine::acc::ADMINISTRATIVE_EXPENSES.code().into(),
                |a| a.account.code().to_string(),
            ),
            expense_item: expense
                .as_ref()
                .and_then(|a| a.analytics.get(ExpenseItem::CODE)),
            expense_dims: expense
                .as_ref()
                .map_or_else(Analytics::new, |a| wage_dims_of(&a.analytics)),
            psp: d.read(terms.psp)?.is_some_and(|b| b),
            psp_kind: text(d.read(terms.psp_kind)?),
            // saturate: a blank value means it was not entered (none / 0 / empty), as the form shows it
            psp_children: d.read(terms.psp_children)?.unwrap_or(0),
            disabled: d.read(terms.disabled)?.is_some_and(|b| b),
            sick_percent: percent.map(Percent::new),
            hire_date: d.read(core.hire_date)?,
            dismissal_date: d.read(core.dismissal_date)?,
            person: d.read(core.person)?.ok_or_else(|| {
                Error::internal(format!(
                    "Картка працівника «{}» без фізичної особи: запис працівника створює її",
                    item.name
                ))
            })?,
            division: d.read(core.division)?.map(|r| r.id()),
            employment: {
                let code = text(d.read(EmploymentText::F.employment_type)?);
                EmploymentType::parse(&code).ok_or_else(|| {
                    Error::internal(format!(
                        "Картка працівника «{}»: невідомий вид зайнятості «{code}»",
                        item.name
                    ))
                })?
            },
            main_record: d.read(job.main_record)?.map(|r| r.id()),
            esv_min_exempt: d.read(terms.esv_min_exempt)?.is_some_and(|b| b),
            part_time: d.read(terms.part_time)?.is_some_and(|b| b),
            indexation_base_month: d.read(terms.indexation_base_month)?,
            work_schedule: d.read(terms.work_schedule)?.map(|r| r.id()),
            pay_type: d
                .read(terms.pay_type)?
                // saturate: a pay system not entered means the default of the field «Система
                // оплати», a salary.
                .unwrap_or(PayType::Salary),
            annual_days: d.read(terms.annual_days)?.map(Days::get).filter(|n| *n > 0),
            contract_kind: d.read(terms.contract_kind)?,
            contract_end: d.read(terms.contract_end)?,
            replaces_employee: d.read(terms.replaces_employee)?,
            main_job_indexed_income: if d.read(terms.main_job_certificate)?.is_some_and(|b| b) {
                // saturate: a blank value means it was not entered (none / 0 / empty), as the form shows it
                Some(d.read(terms.main_job_indexed_income)?.unwrap_or_default())
            } else {
                None
            },
        })
    }

    /// Paid by the hour: the salary of the terms is the hourly tariff.
    pub fn is_hourly(&self) -> bool {
        self.pay_type == PayType::Hourly
    }

    /// Whether the card shows an employment contract with non-fixed working hours (ст. 21-1 КЗпП).
    /// The ESV rate then applies to the base whatever its size, without the minimum (абз. 4 ч. 5
    /// ст. 8 Закону № 2464-VI, Закон № 2421-IX).
    pub fn nonfixed_hours(&self) -> bool {
        self.contract_kind == Some(ContractKind::NonfixedHours)
    }

    /// Seasonal or temporary work according to the card (until 31.12.2022 such work limited the
    /// temporary disability benefit to 75 calendar days a year, абз. 4 ч. 2 ст. 22 Закону
    /// № 1105-XIV): a seasonal contract (Указ ПВР СРСР від 24.09.1974 № 310-IX), or a fixed-term
    /// one for up to two months, or up to four to replace a temporarily absent employee (Указ
    /// № 311-IX, п. 1).
    pub fn seasonal_or_temporary(&self) -> bool {
        seasonal_or_temporary(
            self.contract_kind,
            (self.hire_date, self.contract_end),
            self.replaces_employee.is_some(),
        )
    }

    /// Loads an employee and checks it belongs to the organization.
    pub fn load(ctx: &dyn engine::BoundedReads, id: &Id) -> Result<Self> {
        Self::from_item(&ctx.catalog_item_of(EMPLOYEE, id)?)
    }

    /// All non-deleted employees of an organization, by name.
    pub fn list(ctx: &dyn engine::BoundedReads, org: &Id) -> Result<Vec<Self>> {
        ctx.catalog_items_page(EMPLOYEE, Some(org))?
            .iter()
            .map(Self::from_item)
            .collect()
    }

    /// The reference to the record, for the functions that take the employee by kind.
    pub fn reference(&self) -> Ref<EmployeeKind> {
        Ref::new(self.id)
    }

    /// The natural person's key, the person card: ESV base limits, PSP, 4ДФ and Д1 are counted per
    /// person within the organization.
    pub fn person_key(&self) -> String {
        format!("p:{}", self.person.id())
    }

    /// The card of the natural person of the record ([`Self::person`]).
    pub fn person_card(&self, ctx: &dyn engine::BoundedReads) -> Result<CatalogItem> {
        ctx.catalog_item_of(engine::people::PERSON, &self.person.id())
    }

    /// The record is the main place of work (the ESV minimum and the PSP apply only there).
    pub fn is_main(&self) -> bool {
        self.employment == EmploymentType::Main
    }
}

pub(crate) fn digits(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}

/// The personnel documents and the civil-law contracts on the card (the «Кадрова історія» of the
/// core card `employee`).
pub(crate) const EMPLOYEE_RELATED: &[(bool, &str)] = &[
    (true, crate::hr::documents::hire::Hire::CODE),
    (true, crate::hr::documents::hr_transfer::HrTransfer::CODE),
    (true, crate::hr::documents::vacation::Vacation::CODE),
    (true, crate::hr::queries::employment::doc_types::SICK_LEAVE),
    (true, crate::hr::documents::dismissal::Dismissal::CODE),
    (false, crate::payroll::GPH_CONTRACT),
];

/// The card's organization in its data: the `org` field of a catalog kept per organization
/// (`App::build` requires it, and saving copies it into the item's own `org`, `catalog.rs`). The
/// save hooks read it here, before the item's `org` is set: the automatic tab number is counted
/// within the organization (`hr.tabNumberAuto`). This is not a legacy field: every card keeps its
/// organization here.
#[derive(DocFields, Debug, Clone, PartialEq)]
struct DataOrg {
    #[field(label = "Організація")]
    org: Option<Ref<Organization>>,
}

/// The employment kind read as its stored text ([`EmploymentType::parse`] gives `None` for a blank
/// or unknown one).
#[derive(DocFields, Debug, Clone, PartialEq)]
struct EmploymentText {
    #[field(label = "Вид зайнятості")]
    employment_type: Option<String>,
}

/// The message for a main record that is not a record of a main place of work.
const NOT_MAIN_RECORD: &str =
    "«{value}» — не запис основного місця роботи: оберіть запис виду «Основне місце роботи»";
/// The message for a main record that belongs to another person.
const OTHER_PERSON: &str =
    "«{value}» — запис іншої фізичної особи: оберіть основне місце роботи тієї самої особи";

/// The employment kind of an employee record. On the card it goes after «РНОКПП», next to the
/// person (the card's main group, no facet).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct EmployeeJob {
    #[field(label = "Вид зайнятості", key, default_value(json!(EmploymentType::Main.code())))]
    pub employment_type: Option<EmploymentType>,
    #[field(
        label = "Основне місце роботи",
        hint = "Для внутрішнього сумісництва — запис основного місця роботи тієї самої особи",
        choice(
            ChoiceParam::values(Self::F.employment_type.name(), &[EmploymentType::Main.code()])
                .when(Condition::field_in(Self::F.employment_type, &[EmploymentType::InternalCombo.code()]))
                .message(NOT_MAIN_RECORD)
        ),
        choice(
            ChoiceParam::field(EmployeeData::F.person.name(), EmployeeData::F.person)
                .when(Condition::field_in(Self::F.employment_type, &[EmploymentType::InternalCombo.code()]))
                .message(OTHER_PERSON)
        )
    )]
    pub main_record: Option<Ref<EmployeeKind>>,
}

/// «Основне місце роботи» of [`EmployeeJob`], as a card field that the payroll rules of
/// [`EmployeeTerms`] guard (`GUARDS`). It belongs to another extension of the module on the same
/// card.
pub(crate) const MAIN_RECORD: TargetField<Of<EmployeeKind>> =
    TargetField::extension::<EmployeeJob, _>(EmployeeJob::F.main_record);

// Groups of the card. «Строки» is the core's group of the hire and dismissal dates.
const F_DATES: &str = "Строки";
const F_TERMS: &str = "Умови";
const F_PAY: &str = "Оплата праці";
const F_SETTLEMENTS: &str = "Розрахунки";
const F_TAXES: &str = "Податки";
const F_ACCOUNTING: &str = "Облік";

/// The message for an expense account that is not in the list.
pub(crate) const EXPENSE_ACCOUNT_MESSAGE: &str = "Рахунок витрат «{value}» не підходить: оберіть 23, 24, 91, 92 або 93 (рахунок без субрахунків)";

/// Employment terms, pay, salary account, taxes and cost account of an employee record: the end of
/// the card, in the order the accountant fills them in. The groups continue the core's «Строки»
/// (hire and dismissal dates).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the yes/no terms of employment of a card: independent fields of the stored card, read by name — not a state"
)]
pub struct EmployeeTerms {
    // «Умови»: the employment contract and the working time
    #[field(
        label = "Вид трудового договору",
        default_value(json!(ContractKind::Indefinite.code())),
        facet = F_TERMS
    )]
    pub contract_kind: Option<ContractKind>,
    #[field(
        label = "Строк трудового договору до",
        hint = "Для строкового, сезонного договору і контракту",
        facet = F_DATES
    )]
    pub contract_end: Option<NaiveDate>,
    #[field(
        label = "Випробування до",
        read_only,
        computed,
        hint = "Береться з наказу про прийняття: дата початку роботи плюс строк випробування",
        facet = F_DATES
    )]
    pub probation_end: Option<NaiveDate>,
    #[field(
        label = "Заміщує працівника",
        hint = "Строковий договір на час відсутності основного працівника (ст. 23 КЗпП)",
        facet = F_TERMS
    )]
    pub replaces_employee: Option<Ref<EmployeeKind>>,
    #[field(
        label = "Графік роботи",
        hint = "Порожньо — «П'ятиденка 40 год» організації; кадрові документи можуть змінити графік з дати",
        facet = F_TERMS
    )]
    pub work_schedule: Option<Ref<WorkSchedule>>,
    #[field(
        label = "Неповний робочий час (Д1, гр. 22)",
        default_value(json!(false)),
        facet = F_TERMS
    )]
    pub part_time: bool,
    /// Calendar days of the annual main vacation above the law.
    #[field(
        label = "Щорічна основна відпустка за колективним договором, днів",
        hint = "Понад 24 дні за колективним договором; порожньо — за законом (ст. 6 Закону «Про відпустки»)",
        facet = F_TERMS
    )]
    pub annual_days: Option<Days>,
    #[field(label = "Підстава тривалості відпустки", facet = F_TERMS)]
    pub annual_days_basis: Option<String>,
    /// Annual additional vacations under ст. 7 and п. 1 ч. 1 ст. 8 add up only for positions marked
    /// «*» in the Lists (ч. 1 ст. 10 Закону «Про відпустки»; постанова КМУ від 17.11.1997 № 1290,
    /// п. 1 абз. 4); otherwise only one ground applies, chosen by the employee.
    #[field(
        label = "Додаткові відпустки з кількох підстав",
        default_value(json!(false)),
        hint = "Посаду позначено «*» (або «***») у Списках постанови КМУ № 1290: додаються відпустки за ст. 7 і п. 1 ч. 1 ст. 8. Ненормований день до суми не додається — виноски Списків його не називають. Без позначки — одна підстава, обрана працівником (ч. 1 ст. 10 Закону «Про відпустки»)",
        facet = F_TERMS
    )]
    pub additional_several_grounds: bool,
    /// ч. 3 ст. 10 Закону «Про відпустки»: annual main and additional vacations together are at
    /// most 69 calendar days for an employee in underground mining work (the norm
    /// `hr.annual_leave_total_max_days_underground`), otherwise 59. The limit depends on the kind
    /// of work, not on having several grounds for additional vacations.
    #[field(
        label = "Зайнятий на підземних гірничих роботах",
        default_value(json!(false)),
        hint = "Загальна тривалість щорічних основної та додаткових відпусток — не більше 69 календарних днів замість 59 (ч. 3 ст. 10 Закону «Про відпустки»)",
        facet = F_TERMS
    )]
    pub underground_mining: bool,
    // «Оплата праці»
    #[field(
        label = "Оклад",
        hint = "Місячний посадовий оклад за повну ставку; діє, доки немає кадрових документів",
        facet = F_PAY
    )]
    pub salary: Option<Amount>,
    #[field(
        label = "Ставка",
        default_value(json!("1")),
        hint = "Частка ставки: 1 — повна, 0,5 — половина",
        facet = F_PAY
    )]
    pub work_rate: Option<WorkRate>,
    #[field(
        label = "Система оплати",
        default_value(json!(PayType::Salary.code())),
        hint = "Погодинна: у полі «Оклад» — годинна тарифна ставка",
        facet = F_PAY
    )]
    pub pay_type: Option<PayType>,
    /// The percentage of sick pay by tenure (codes from `SICK_PERCENTS`). Blank until the accountant
    /// knows the tenure: 100 % is only for a tenure of more than eight years (ч. 1 ст. 17 Закону
    /// № 1105-XIV).
    #[field(
        label = "Допомога по тимчасовій непрацездатності за стажем",
        ctor = enumeration(SICK_PERCENTS),
        hint = "За страховим стажем (ч. 1 ст. 17 Закону № 1105-XIV). Порожньо — відсоток вказують у лікарняному",
        facet = F_PAY
    )]
    pub sick_pay_percent: Option<String>,
    #[field(
        label = "Підстава 100 %",
        visible_when(Condition::field_in(Self::F.sick_pay_percent, &[SickPercent::Full.code()])),
        hint = "Чому 100 %: стаж понад 8 років або пільгова категорія (п. 4, 5 ч. 1 ст. 17 Закону № 1105-XIV). Порожньо — закриття місяця нагадає перевірити, якщо стаж не внесено",
        facet = F_PAY
    )]
    pub sick_pay_ground: Option<SickPayGround>,
    #[field(
        label = "Базовий місяць індексації",
        hint = "Порожньо — індексація автоматично не нараховується (Порядок № 1078)",
        facet = F_PAY
    )]
    pub indexation_base_month: Option<Period>,
    /// п. 7 Порядку № 1078 (version of 09.11.2021): «На підставі цієї довідки провадиться
    /// індексація доходів від роботи за сумісництвом у межах суми, що не перевищує прожиткового
    /// мінімуму … з урахуванням отриманої заробітної плати за основним місцем роботи». An external
    /// combined job is indexed only on the certificate from the main place.
    #[field(
        label = "Довідка з основного місця",
        default_value(json!(false)),
        hint = "Довідка з основного місця роботи для індексації: без неї індексація за зовнішнім сумісництвом не нараховується (п. 7 Порядку № 1078)",
        visible_when(Condition::field_in(EmployeeJob::F.employment_type, &[EmploymentType::ExternalCombo.code()])),
        facet = F_PAY
    )]
    pub main_job_certificate: bool,
    #[field(
        label = "Дохід з довідки",
        hint = "Дохід, що підлягає індексації, за основним місцем роботи — місячна сума з довідки; сумісництво індексується в межах прожиткового мінімуму за вирахуванням цієї суми",
        visible_when(Condition::field_in(Self::F.main_job_certificate, &["true"])),
        facet = F_PAY
    )]
    pub main_job_indexed_income: Option<Amount>,
    // «Розрахунки»
    #[field(
        label = "Поточний рахунок (IBAN)",
        hint = "Рахунок працівника (зокрема картковий) для перерахування заробітної плати: UA і 27 символів",
        facet = F_SETTLEMENTS
    )]
    pub iban: Option<String>,
    // «Податки»: ПДФО (ПСП) і ЄСВ
    #[field(
        label = "Заява про застосування податкової соціальної пільги",
        default_value(json!(false)),
        facet = F_TAXES
    )]
    pub psp: bool,
    /// The kind of the social tax benefit (the codes of `engine::core_catalogs::PSP_KINDS`).
    #[field(
        label = "Вид податкової соціальної пільги",
        ctor = enumeration(engine::core_catalogs::PSP_KINDS),
        hint = "Порожньо — базова 100 %; пільги з датами в картці фізичної особи мають перевагу",
        facet = F_TAXES
    )]
    pub psp_kind: Option<String>,
    #[field(
        label = "Кількість дітей до 18 років для ПСП",
        hint = "Для пільги на дітей (пп. 169.1.2) і пільг 150 % на дітей (пп. «а», «б» пп. 169.1.3)",
        facet = F_TAXES
    )]
    pub psp_children: Option<i64>,
    #[field(
        label = "Особа з інвалідністю (ЄСВ 8,41 %)",
        default_value(json!(false)),
        facet = F_TAXES
    )]
    pub disabled: bool,
    #[field(
        label = "Мінімальний страховий внесок не застосовується",
        default_value(json!(false)),
        hint = "Винятки ч. 5 ст. 8 Закону № 2464-VI; підставу вкажіть у полі нижче",
        facet = F_TAXES
    )]
    pub esv_min_exempt: bool,
    #[field(label = "Підстава незастосування мінімального ЄСВ", facet = F_TAXES)]
    pub esv_min_exempt_reason: Option<String>,
    // «Облік»
    /// The «Адреса витрат» of wages: the account (a leaf of [`EXPENSE_ACCOUNTS`], derived from the
    /// division until the accountant changes it, [`derive_wage_address`]), the expense item and the
    /// organization's types of R. Wages take the division of the card and its orders (the core's
    /// «Підрозділ»), so it is not part of the address. There is no cost object: wages reach cost
    /// objects only through the allocation.
    #[field(
        label = "Рахунок витрат",
        facet = F_ACCOUNTING,
        meta = card_wage_address,
        derived_part("payroll.employeeWageAddress", "account", &["division"])
    )]
    pub expense: Option<CostAddress>,
}

/// The values of a cost address of the wages beyond the item of expenses: the types of R.
pub fn wage_dims_of(analytics: &Analytics) -> Analytics {
    let mut out = Analytics::new();
    for (code, value) in analytics.iter() {
        if code.as_str() != ExpenseItem::CODE {
            out.set(code.clone(), *value);
        }
    }
    out
}

/// The wage cost address of a card and of a transfer ([`EmployeeTerms::expense`]): the wage account
/// (23, 24, 91, 92, 93; П(С)БО 16 п. 18, 19; Інструкція № 291) and the expense item, with no cost
/// object (`FieldMeta::no_cost_object`). The division is not part of it ([`wage_hidden_parts`]),
/// since wages take the «Підрозділ» of the card and its orders; neither is the product.
pub(crate) fn wage_address(
    f: engine::meta::FieldMeta,
    account_hint: &str,
) -> engine::meta::FieldMeta {
    let f = f
        .address_account(|a| {
            a.hint(account_hint)
                .choice(
                    ChoiceParam::values("$account", EXPENSE_ACCOUNTS)
                        .message(EXPENSE_ACCOUNT_MESSAGE),
                )
                .choice(ChoiceParam::value("$leaf", json!(true)).message(EXPENSE_ACCOUNT_MESSAGE))
        })
        .address_part::<ExpenseItem>("Стаття витрат", |p| {
            p.hint("Порожньо — «Заробітна плата»")
        })
        .no_cost_object();
    wage_hidden_parts(f)
}

/// Declares hidden the parts of a wage cost address that the address does not take: the form shows
/// no field for them, and the server rejects values for them (`engine::analytics` `judge`).
/// * «Підрозділ»: the posting puts the personnel record's division over the address values
///   (`SubValues::analytics`), even where the organization keeps «Підрозділ» as a type of R on the
///   account (92) or the account has it as a subconto (23, 91). A second «Підрозділ» would be a
///   value the posting never takes.
/// * «Продукція» (the product of 23, 24): wages reach a product or a cost object only through the
///   step that allocates them by time worked. If this part were not hidden, the form would show it
///   as a subconto of 23, and the posting would carry it to Дт 23.
pub(crate) fn wage_hidden_parts(f: engine::meta::FieldMeta) -> engine::meta::FieldMeta {
    f.address_part::<engine::kinds::Division>("Підрозділ", |p| {
        p.hint("З кадрових даних").hidden()
    })
    .address_part::<engine::kinds::Item>("Продукція", |p| {
        p.hint("Лише розподілом за відпрацьованим часом").hidden()
    })
}

/// [`wage_address`] of the card.
fn card_wage_address(f: engine::meta::FieldMeta) -> engine::meta::FieldMeta {
    wage_address(
        f,
        "23, 24, 91, 92 або 93; порожньо — «Типовий рахунок витрат» підрозділу, без нього — 92",
    )
}

/// A row of «Права на щорічні додаткові відпустки» (`employee.vacationRights`).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct VacationRightRow {
    /// Leave under the collective agreement is not an annual one (ч. 2 ст. 4), so ч. 1 ст. 24 does
    /// not compensate it. The program still carries and compensates it as an annual additional
    /// leave, and the hint says so.
    #[field(
        label = "Вид",
        hint = "«За колективним або трудовим договором»: відпустку за договором програма переносить і компенсує при звільненні як щорічну додаткову. Закон цього не вимагає (ч. 1 ст. 24 Закону «Про відпустки») — якщо договір компенсації не передбачає, виправте дні компенсації в наказі про звільнення"
    )]
    pub kind: VacationRightKind,
    /// Calendar days a year.
    #[field(label = "Днів на рік")]
    pub days: Days,
    #[field(label = "З")]
    pub from: Option<NaiveDate>,
    #[field(label = "По")]
    pub to: Option<NaiveDate>,
    #[field(label = "Підстава")]
    pub basis: Option<String>,
}

/// A card's table of rights to additional vacations.
pub const VACATION_RIGHTS: &str = "vacationRights";

/// A card's rows of «Права на щорічні додаткові відпустки», each as a draft (a blank or malformed
/// value is `None`).
pub fn vacation_right_rows(item: &CatalogItem) -> Result<Vec<VacationRightRowDraft>> {
    item.data
        .get(VACATION_RIGHTS)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
        .map(|r| VacationRightRow::read_draft(r).strict())
        .collect()
}

/// Table parts at the end of the card ([`EmployeeTerms`]): the rights to annual additional
/// vacations ([`VACATION_RIGHTS`]).
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct EmployeeTables {
    #[table(
        label = "Права на щорічні додаткові відпустки",
        rename = "vacationRights"
    )]
    pub vacation_rights: Vec<VacationRightRow>,
}

/// The code of the rule that derives a card's «Рахунок витрат» ([`derive_wage_address`]).
pub const WAGE_ADDRESS_RULE: &str = "payroll.employeeWageAddress";

/// Derives a card's «Рахунок витрат»: the division's «Типовий рахунок витрат», as a transfer
/// proposes it. Only an account set explicitly in the division counts: the division's kind alone
/// does not change the wage account. A division without one, or no division, gives 92
/// «Адміністративні витрати». The wages of main production workers are direct costs of production
/// (НП(С)БО 16 п. 11), and those of management are administrative expenses (п. 18). Only the
/// account is derived (`derived_part`): the expense item and the types of R are typed in and do not
/// make it manual. A change of the division derives the account again, but an account the
/// accountant chose stays.
pub(crate) fn derive_wage_address(
    ctx: &engine::ReadCtx<'_>,
    s: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let division = match s.id(EmployeeData::F.division.name()) {
        Some(id) => ctx
            .catalog_item_opt(&id)?
            .filter(|d| d.catalog_type == <engine::kinds::Division as engine::typed::Kind>::CODE),
        None => None,
    };
    let account = match &division {
        Some(d) => explicit_account(d)?,
        None => None,
    }
    // A division without its account (or none): the administrative expenses, as the card proposed
    // before the division.
    .unwrap_or_else(|| engine::acc::ADMINISTRATIVE_EXPENSES.code().to_string());
    // The part «account» of the address (`derived_part`): the item and the types of R are typed.
    Ok(Some(Value::String(account)))
}

/// Normalizes the payroll fields of an employee card. It runs after the core's РНОКПП and tab
/// number steps and after the employment kind gets its field default. It writes the salary IBAN
/// without spaces in upper case, fills the days of a right that the law sets, and gives an empty
/// code the organization's next tab number when the policy option `hr.tabNumberAuto` is on (the
/// default).
pub(crate) fn terms_fill(
    ctx: &dyn PostingReads,
    item: &CatalogItem,
    ext: &mut ExtRow<'_, EmployeeTerms>,
) -> Result<()> {
    let terms = EmployeeTerms::F;
    if let Some(iban) = ext.read(terms.iban)? {
        let iban: String = iban
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_uppercase();
        ext.write(terms.iban, iban);
    }
    default_chornobyl_days(ctx, ext)?;
    let _ = item;
    Ok(())
}

/// The code generator of employee cards (`ModuleBuilder::code_generator`): a new card saved without
/// a tab number gets the organization's next one ([`next_tab_number`]) when the policy option
/// `hr.tabNumberAuto` is on (default, hr-full §4.2); when it is off, the core numbering applies.
pub(crate) fn tab_number(ctx: &dyn PostingReads, item: &CatalogItem) -> Result<Option<String>> {
    let Some(org) = item.data.read(DataOrg::F.org)?.map(|r| r.id()) else {
        return Ok(None);
    };
    let auto = crate::hr::model::policy::HrPolicy::for_org(ctx, &org, ctx.app().today())
        .map(|p| p.tab_number_auto)
        // saturate: an unreadable policy numbers the tab number automatically, the default option
        .unwrap_or(true);
    if !auto {
        return Ok(None);
    }
    Ok(Some(next_tab_number(ctx, &org)?))
}

/// The duration that the law sets on `on` for a right of the card (`None` if the card sets it). The
/// Chornobyl leave is 14 working days, counted in calendar days by the parameter
/// `hr.chornobyl_leave_days` (16; Закон № 796-XII п. 22 ч. 1 ст. 20; Закон «Про відпустки» ч. 1
/// ст. 5; Порядок № 936 п. 4 пп. 9). The leave of ст. 16-2 takes the parameter
/// `hr.veteran_leave_days` (14).
fn law_days(
    ctx: &dyn engine::BoundedReads,
    kind: VacationRightKind,
    on: NaiveDate,
) -> Result<Option<i64>> {
    use crate::hr::model::norms::keys;
    if kind.chornobyl_ground().is_some() {
        return Ok(Some(keys::CHORNOBYL_LEAVE_DAYS.on(ctx, on)?.get()));
    }
    match kind {
        // Before ст. 16-2 (06.06.2015) the law sets no duration.
        VacationRightKind::Veteran => Ok(keys::VETERAN_LEAVE_DAYS.on(ctx, on)?.map(|d| d.get())),
        VacationRightKind::AdditionalHazard
        | VacationRightKind::AdditionalSpecial
        | VacationRightKind::AdditionalIrregular
        | VacationRightKind::Children
        | VacationRightKind::Chornobyl1
        | VacationRightKind::Chornobyl2
        | VacationRightKind::ChornobylParent
        | VacationRightKind::Collective
        | VacationRightKind::Other => Ok(None),
    }
}

/// A right whose duration the law sets (the Chornobyl leave, ст. 16-2; [`law_days`]) and that has
/// no days a year gets the legal duration in force when the right starts (or today).
fn default_chornobyl_days(
    ctx: &dyn PostingReads,
    ext: &mut ExtRow<'_, EmployeeTerms>,
) -> Result<()> {
    let table = EmployeeTables::F.vacation_rights;
    // A row that is not a set of fields is an error of the save, not a row to skip; a malformed
    // value in a row is the error of its field in that row (`data.vacationRights[i].kind`).
    let mut rows = ext.row_drafts(table)?;
    let f = VacationRightRow::F;
    let mut set = false;
    for (row, draft) in rows.iter_mut() {
        let (Some(kind), None) = (draft.kind, draft.days) else {
            continue;
        };
        let on = match draft.from {
            Some(from) => from,
            None => ctx.app().today(),
        };
        if let Some(days) = law_days(ctx, kind, on)? {
            row.insert(f.days.name().into(), json!(days));
            set = true;
        }
    }
    // The rows are written back only when a duration is set: a card without such a right keeps its
    // body as it is.
    if set {
        ext.set_rows(table, rows.into_iter().map(|(row, _)| row).collect());
    }
    Ok(())
}

/// The warnings about the rights of a card. They are warnings, not errors: ст. 9-1 КЗпП allows
/// benefits above the law, and the duration of the law is the law's, not the card's:
/// * a Chornobyl right whose days a year differ from 16 calendar days, or a right of ст. 16-2 whose
///   days differ from 14 ([`law_days`]);
/// * a right of ст. 7, п. 1 or п. 2 ч. 1 ст. 8 above the limit of the law: 35, 35, 7
///   ([`VacationRightKind::law_max_days`]; the limit is on the right of a working year and so on
///   the card, because a document closes the balances of several years);
/// * the annual main vacation and the additional ones of the law above the norm
///   `hr.annual_leave_total_max_days` (59 calendar days, or 69 by
///   `hr.annual_leave_total_max_days_underground` for a card marked as underground mining works,
///   ч. 3 ст. 10 Закону «Про відпустки»). The card flag «з кількох підстав» (the positions of the
///   Lists, mostly of the mining works; unverified) changes only how the additional days add up.
///   The collective agreement is not counted: ст. 9-1 КЗпП.
fn vacation_rights_warnings(
    ctx: &dyn engine::BoundedReads,
    item: &CatalogItem,
) -> Result<Vec<engine::notice::Notice>> {
    let mut out = Vec::new();
    let today = ctx.app().today();
    let days_path = |i: usize| {
        format!(
            "data.{VACATION_RIGHTS}[{i}].{}",
            VacationRightRow::F.days.name()
        )
    };
    let rows = vacation_right_rows(item)?;
    for (i, r) in rows.iter().enumerate() {
        let (Some(kind), Some(days)) = (r.kind, r.days) else {
            continue;
        };
        let on = match r.from {
            Some(from) => from,
            None => today,
        };
        if let Some(norm) = law_days(ctx, kind, on)?
            && days.get() != norm
        {
            let message = if kind == VacationRightKind::Veteran {
                format!(
                    "Додаткова відпустка учасникам бойових дій та іншим категоріям — {norm} календарних днів на рік (ст. 16-2 Закону «Про відпустки»): у праві {}",
                    days.get()
                )
            } else {
                format!(
                    "Додаткова відпустка постраждалим від Чорнобильської катастрофи — 14 робочих днів на рік, тобто {norm} календарних днів (Закон № 796-XII; ч. 1 ст. 5 Закону «Про відпустки»; Порядок № 936 п. 4 пп. 9): у праві {}",
                    days.get()
                )
            };
            out.push(engine::notice::Notice::on(
                crate::hr::rules::notices::HrCardNotice::EmployeeRightDaysNotLaw,
                FieldError::new(days_path(i), message),
            ));
        }
        if let Some((key, article)) = kind.law_max_days() {
            let max = key.on(ctx, on)?.get();
            if days.get() > max {
                out.push(engine::notice::Notice::on(crate::hr::rules::notices::HrCardNotice::EmployeeAdditionalRightOverMax, FieldError::new(
                    days_path(i),
                    format!(
                        "Щорічна додаткова відпустка — до {max} календарних днів ({article} Закону «Про відпустки»): у праві {}. Більшу тривалість за колективним чи трудовим договором (ст. 9-1 КЗпП) заведіть окремим правом «За колективним або трудовим договором»",
                        days.get()
                    ),
                )));
            }
        }
    }
    // Rights in force today, for ч. 3 ст. 10 (a right without dates is always in force).
    let in_force = |r: &&VacationRightRowDraft| {
        r.from.is_none_or(|f| f <= today) && r.to.is_none_or(|t| t >= today)
    };
    let several = several_grounds(item)?;
    let rights: Vec<(VacationRightKind, i64)> = rows
        .iter()
        .filter(in_force)
        .filter_map(|r| Some((r.kind?, r.days?.get())))
        .collect();
    // The alternative grounds under the rule of ч. 1 ст. 10 (the rights in force count for the
    // whole year).
    let alternative: Vec<AlternativeRight> = rights
        .iter()
        .filter(|(k, _)| k.is_alternative_ground())
        .map(|&(kind, days)| AlternativeRight {
            kind,
            days,
            weight: days,
        })
        .collect();
    // The annual vacations of ч. 3 ст. 10: the main one, the alternative grounds and the other
    // additional ones set by law. They leave out leave under the collective agreement (ч. 2 ст. 4:
    // another kind), ст. 19 (ч. 7 ст. 20: granted above the annual ones), ст. 16-2 and the
    // Chornobyl leave.
    let additional = additional_year_days(&alternative, several)
        + rights
            .iter()
            .filter(|(k, _)| *k == VacationRightKind::Other)
            .map(|(_, d)| d)
            .sum::<i64>();
    if additional > 0 {
        let base = crate::hr::model::norms::keys::ANNUAL_LEAVE_DAYS
            .on(ctx, today)?
            .get();
        let annual = match item.data.read(EmployeeTerms::F.annual_days)? {
            Some(d) => d.get().max(base),
            None => base,
        };
        use crate::hr::model::norms::keys::{
            ANNUAL_LEAVE_TOTAL_MAX_DAYS, ANNUAL_LEAVE_TOTAL_MAX_DAYS_UNDERGROUND,
        };
        let general = ANNUAL_LEAVE_TOTAL_MAX_DAYS.on(ctx, today)?.get();
        let underground = ANNUAL_LEAVE_TOTAL_MAX_DAYS_UNDERGROUND
            .on(ctx, today)?
            .get();
        // Under ч. 3 ст. 10 the 69 days apply to underground mining work: the card flag decides
        // this, not the several grounds of the additional vacations (ч. 1 ст. 10).
        let mining = matches!(
            item.data.read(EmployeeTerms::F.underground_mining)?,
            Some(true)
        );
        let total = annual + additional;
        let message = if mining && total > underground {
            Some(format!(
                "Загальна тривалість щорічних основної та додаткових відпусток працівника, зайнятого на підземних гірничих роботах, — не більше {underground} календарних днів (ч. 3 ст. 10 Закону «Про відпустки»): {annual} + {additional} = {total}"
            ))
        } else if !mining && total > general {
            Some(format!(
                "Загальна тривалість щорічних основної та додаткових відпусток — не більше {general} календарних днів (ч. 3 ст. 10 Закону «Про відпустки»): {annual} + {additional} = {total}; для зайнятих на підземних гірничих роботах — {underground} (позначка «Зайнятий на підземних гірничих роботах»)"
            ))
        } else {
            None
        };
        if let Some(m) = message {
            out.push(engine::notice::Notice::on(crate::hr::rules::notices::HrCardNotice::EmployeeAnnualTotalOverMax, FieldError::new(
                format!("data.{VACATION_RIGHTS}"),
                format!(
                    "{m}. Понад закон — лише за колективним чи трудовим договором (ст. 9-1 КЗпП), окремим правом"
                ),
            )));
        }
    }
    Ok(out)
}

/// A right on an alternative ground of ч. 1 ст. 10 (ст. 7, п. 1 і п. 2 ч. 1 ст. 8) for a working
/// year: its days a year and what it gives for that year, `weight`, which is
/// `days × the days of the year in the period of the right`. Divided by the days of the year,
/// `weight` is the number of days the right gives. The divisor is the same for every right of the
/// year, so rights compare by the product.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AlternativeRight {
    pub kind: VacationRightKind,
    pub days: i64,
    pub weight: i64,
}

/// Days a year of the annual additional vacation for the alternative grounds of ч. 1 ст. 10 Закону
/// «Про відпустки» (ст. 7, п. 1 і п. 2 ч. 1 ст. 8). Until the employee chooses, one ground counts:
/// the one that gives the most days for the working year (unverified). That is not the largest
/// nominal value, since a right of 7 days in force for half a year gives less than a right of 4
/// days for the whole year. With several grounds (the card flag «*», постанова КМУ № 1290 п. 1
/// абз. 4 and the footnotes of the Lists) ст. 7 and п. 1 ч. 1 ст. 8 add up, and the irregular
/// working day is an alternative to their sum, not an addend (the footnotes name only the other
/// List). Returns the days a year of the chosen ground or grounds.
pub fn additional_year_days(rights: &[AlternativeRight], several: bool) -> i64 {
    let none = (0, 0);
    let best = |kind: VacationRightKind| {
        rights
            .iter()
            .filter(|r| r.kind == kind)
            .map(|r| (r.weight, r.days))
            .fold(none, std::cmp::max)
    };
    let hazard = best(VacationRightKind::AdditionalHazard);
    let special = best(VacationRightKind::AdditionalSpecial);
    let irregular = best(VacationRightKind::AdditionalIrregular);
    let options = if several {
        vec![(hazard.0 + special.0, hazard.1 + special.1), irregular]
    } else {
        vec![hazard, special, irregular]
    };
    options.into_iter().fold(none, std::cmp::max).1
}

/// The card flag «Додаткові відпустки з кількох підстав» (a malformed value is an error).
pub fn several_grounds(item: &CatalogItem) -> Result<bool> {
    Ok(matches!(
        item.data
            .read(EmployeeTerms::F.additional_several_grounds)?,
        Some(true)
    ))
}

/// Next tab number of an organization: the largest 1–6-digit code + 1, 4 digits.
pub fn next_tab_number(ctx: &dyn PostingReads, org: &Id) -> Result<String> {
    let max = ctx
        .catalog_items(EMPLOYEE, Some(org))?
        .iter()
        .filter(|e| (1..=6).contains(&e.code.len()) && digits(&e.code))
        // saturate: the program wrote this value itself (an id, a date, a code in its own JSON); an
        // unreadable one is treated as missing
        .filter_map(|e| e.code.parse::<u32>().ok())
        .max()
        // saturate: a missing key or an empty list adds nothing, so the total is zero
        .unwrap_or(0);
    Ok(format!("{:04}", max + 1))
}

#[cfg(test)]
mod pay_and_contract_tests {
    use super::*;

    /// The day of a test card.
    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("a date")
    }

    /// A card of the main place of work with the fields `fill` writes.
    fn card(fill: impl FnOnce(&mut Row)) -> Employee {
        let mut item = CatalogItem::new(EMPLOYEE, "Тестенко Тест Тестович");
        fill(&mut item.data);
        // The person that the employee record creates.
        item.data
            .write(EmployeeData::F.person, Ref::new(Id::from_u128(9)));
        item.data
            .write(EmployeeJob::F.employment_type, EmploymentType::Main);
        Employee::from_item(&item).expect("a card that reads")
    }

    /// A card with the system of pay `pay`.
    fn paid(pay: PayType) -> Employee {
        card(|d| d.write(EmployeeTerms::F.pay_type, pay))
    }

    /// A card with the kind of the contract `kind`.
    fn contract(kind: ContractKind) -> Employee {
        card(|d| d.write(EmployeeTerms::F.contract_kind, kind))
    }

    /// A fixed-term contract from 01.03.2026 through `end`, replacing an absent employee or not.
    fn fixed_term(end: NaiveDate, replaces: bool) -> Employee {
        card(|d| {
            d.write(EmployeeData::F.hire_date, day(2026, 3, 1));
            d.write(EmployeeTerms::F.contract_kind, ContractKind::Fixed);
            d.write(EmployeeTerms::F.contract_end, end);
            if replaces {
                d.write(
                    EmployeeTerms::F.replaces_employee,
                    Ref::new(Id::from_u128(5)),
                );
            }
        })
    }

    /// The pay system and the contract kind of the card (enumerations, not three flags) give the
    /// conditions that the calculation reads: hourly pay, non-fixed hours (ст. 21-1 КЗпП: ЄСВ
    /// without the minimum) and seasonal or temporary work (абз. 4 ч. 2 ст. 22 Закону № 1105-XIV до
    /// 31.12.2022: 75 days a year). Temporary means a fixed-term contract «на строк до двох
    /// місяців, а для заміщення тимчасово відсутніх працівників … — до чотирьох місяців» (Указ ПВР
    /// СРСР від 24.09.1974 № 311-IX, п. 1): from 01.03 through 30.04 is two months and temporary;
    /// through 01.05 is more and is not.
    #[test]
    fn the_pay_and_the_contract_of_the_card() {
        let blank = card(|_| {});
        assert_eq!(blank.pay_type, PayType::Salary, "not entered — a salary");
        assert!(!blank.is_hourly() && !blank.nonfixed_hours() && !blank.seasonal_or_temporary());
        assert!(paid(PayType::Hourly).is_hourly());
        assert!(!paid(PayType::Salary).is_hourly());
        assert!(contract(ContractKind::NonfixedHours).nonfixed_hours());
        assert!(!contract(ContractKind::Indefinite).nonfixed_hours());
        assert!(contract(ContractKind::Seasonal).seasonal_or_temporary());
        assert!(!contract(ContractKind::Indefinite).seasonal_or_temporary());
        assert!(fixed_term(day(2026, 4, 30), false).seasonal_or_temporary());
        assert!(!fixed_term(day(2026, 5, 1), false).seasonal_or_temporary());
        assert!(fixed_term(day(2026, 6, 30), true).seasonal_or_temporary());
        assert!(!fixed_term(day(2026, 7, 1), true).seasonal_or_temporary());
    }
}

#[cfg(test)]
mod reservable_tests {
    use super::*;

    /// The condition of «Бронювання працівника» lists exactly the reservable kinds.
    #[test]
    fn the_reservable_codes_are_the_reservable_kinds() {
        let all = [
            EmploymentType::Main,
            EmploymentType::InternalCombo,
            EmploymentType::ExternalCombo,
            EmploymentType::Gph,
            EmploymentType::Gig,
        ];
        assert_eq!(all.len(), EMPLOYMENT_TYPES.len());
        let codes: Vec<&str> = all
            .iter()
            .filter(|t| t.reservable())
            .map(|t| t.code())
            .collect();
        assert_eq!(codes, RESERVABLE_EMPLOYMENT);
    }
}
