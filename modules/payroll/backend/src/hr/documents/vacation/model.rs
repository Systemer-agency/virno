//! «Відпустка» as types: the header [`VacationHeader`] (the kind as [`VacationKind`], the calendar
//! days as [`Days`]) and the parts by working year [`VacationPartRow`]. These types are the only
//! source of the fields of the form, their typed reading and their identifiers. The accruals and
//! withholdings of the vacation pay are tables of `crate::payroll::interim` (the payroll) and are
//! not declared here.

use chrono::NaiveDate;
use engine::kinds::Employee;
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::{DocFields, DocTables, FieldEnum, Ref};
use kernel::Days;

use super::Vacation;
use super::rights::VacationPartRow;
use crate::hr::model::catalogs::employee::VacationRightKind;
use crate::hr::model::choice::works_on;
use crate::hr::queries::employment::{AbsenceKind, vacation_absence_kind};

engine::typed_document!(Vacation => header = VacationHeader, tables = VacationTables);

/// The kind of a vacation (Закон «Про відпустки»): the values of
/// [`super::VACATION_KINDS`], in its order.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VacationKind {
    #[value(code = "ANNUAL", label = "Щорічна основна (ст. 6)")]
    Annual,
    #[value(code = "ADDITIONAL", label = "Щорічна додаткова (ст. 7, 8)")]
    Additional,
    #[value(
        code = "CHILDREN",
        label = "Додаткова працівникам, які мають дітей (ст. 19)"
    )]
    Children,
    #[value(code = "STUDY", label = "Навчальна (ст. 13–15)")]
    Study,
    #[value(
        code = "UNPAID",
        label = "Без збереження заробітної плати за згодою сторін (ст. 26)"
    )]
    Unpaid,
    #[value(
        code = "UNPAID_MANDATORY",
        label = "Без збереження заробітної плати обов'язкова (ст. 25)"
    )]
    UnpaidMandatory,
    #[value(
        code = "CHILDCARE",
        label = "Для догляду за дитиною до 3 років (ст. 18)"
    )]
    Childcare,
    #[value(
        code = "CHILDCARE6",
        label = "Для догляду за дитиною від 3 до 6 років за медичним висновком (п. 3 ч. 1 ст. 25; ч. 7 ст. 179 КЗпП)"
    )]
    Childcare6,
    #[value(
        code = "CHORNOBYL",
        label = "Додаткова за Законом про ЧАЕС (ст. 20, 21, 30 Закону № 796-XII)"
    )]
    Chornobyl,
    /// ст. 16-2 Закону «Про відпустки» (ст. 77-2 КЗпП) gives 14 calendar days a year with pay to
    /// combatants, injured participants of the Revolution of Dignity, persons with war disabilities
    /// and rehabilitated persons (учасникам бойових дій, постраждалим учасникам Революції Гідності,
    /// особам з інвалідністю внаслідок війни та реабілітованим). It is not an annual vacation
    /// (розділ III), so it has no working year, ч. 1, 3 ст. 10 do not apply, and it is not
    /// compensated under ч. 1 ст. 24 (a provisional decision).
    #[value(
        code = "VETERAN",
        label = "Додаткова окремим категоріям громадян: учасникам бойових дій та ін. (ст. 16-2)"
    )]
    Veteran,
    /// ст. 19-1 Закону «Про відпустки» (з 09.05.2021, Закон № 1401-IX), Порядок № 693: one paid
    /// leave of up to 14 calendar days, started no later than three months from the birth and used
    /// no later than the 104th day. It is not a right of a working year, not carried over, not
    /// compensated (п. 5 Порядку № 693) and not charged to the reserve; it is paid under Порядок
    /// № 100 like a vacation.
    #[value(code = "BIRTH", label = "При народженні дитини (ст. 19-1)")]
    Birth,
    /// ст. 18-1 Закону «Про відпустки» (Закон № 573-VI, з 01.01.2009): one paid leave of 56
    /// calendar days (70 for two and more children), holidays not counted, after the court decision
    /// on the adoption takes effect, if the application came within three months of it (ч. 2). It
    /// is a social leave (ст. 4 п. 4) that the employer pays under Порядок № 100 (ч. 2 ст. 21, ч. 1
    /// ст. 23): not a right of a working year, not carried over, not charged to the reserve.
    #[value(
        code = "ADOPTION",
        label = "У зв'язку з усиновленням дитини (ст. 18-1)"
    )]
    Adoption,
    /// For a dissertation, a textbook and the like (Умови № 45 п. 1, 4): paid.
    #[value(
        code = "CREATIVE",
        label = "Творча із збереженням заробітної плати (ст. 16; Умови № 45)"
    )]
    Creative,
    /// For creative activity (Умови № 45 п. 5 абз. 2, ред. постанови КМУ від 23.02.2022 № 149):
    /// without pay, up to 90 calendar days a calendar year (п. 2); П-5 code ТВ.
    #[value(
        code = "CREATIVE_UNPAID",
        label = "Творча для провадження творчої діяльності, без збереження заробітної плати (ст. 16; п. 5 Умов № 45)"
    )]
    CreativeUnpaid,
    #[value(
        code = "UNPAID_STUDY",
        label = "Без збереження заробітної плати у зв'язку з навчанням (пп. 12, 13, 17 ч. 1 ст. 25)"
    )]
    UnpaidStudy,
    #[value(
        code = "UNPAID_MARTIAL",
        label = "Без збереження заробітної плати на прохання працівника під час воєнного стану (ч. 3 ст. 12 Закону № 2136-IX)"
    )]
    UnpaidMartial,
    #[value(
        code = "UNPAID_MARTIAL_IDP",
        label = "Без збереження заробітної плати: виїхав за кордон або ВПО, до 90 днів (ч. 4 ст. 12 Закону № 2136-IX)"
    )]
    UnpaidMartialIdp,
    #[value(
        code = "UNPAID_OTHER",
        label = "Інша без збереження заробітної плати (на період припинення робіт)"
    )]
    UnpaidOther,
}

impl VacationKind {
    /// The absence the vacation makes (`crate::hr::queries::employment::vacation_absence_kind`).
    pub fn absence(self) -> AbsenceKind {
        vacation_absence_kind(self.code())
    }

    /// Paid by the average of Порядок № 100.
    pub fn is_paid(self) -> bool {
        self.absence() == AbsenceKind::PaidVacation
    }

    /// The wording of the order (типова форма № П-3, наказ Держкомстату № 489: «Надати … (вид
    /// відпустки)»): the kind as named by the norm that grants it, with the reference. The `match`
    /// is exhaustive, so a new kind never silently prints as the annual main vacation. For the
    /// Chornobyl leave, the print form adds its duration and the ground of the employee's right.
    pub fn order_text(self) -> &'static str {
        match self {
            // ст. 4 п. 1, ст. 6 ч. 1
            VacationKind::Annual => "щорічну основну відпустку",
            // For ст. 7, 8, the order prints the ground chosen by the employee (ч. 1 ст. 10) from
            // `additionalGround` (`AdditionalGround::order_text`); a document without it (an older
            // one) gets the word «додаткова», as the form asks.
            VacationKind::Additional => "щорічну додаткову відпустку",
            VacationKind::Children => {
                "додаткову оплачувану відпустку працівнику, який має дітей (ст. 19 Закону України «Про відпустки»)"
            }
            VacationKind::Study => {
                "додаткову оплачувану відпустку у зв'язку з навчанням (ст. 13–15 Закону України «Про відпустки»)"
            }
            // ч. 1, 3 ст. 26
            VacationKind::Unpaid => {
                "відпустку без збереження заробітної плати за згодою сторін (ст. 26 Закону України «Про відпустки»)"
            }
            // The item of ст. 25 goes in «Підстава».
            VacationKind::UnpaidMandatory => {
                "відпустку без збереження заробітної плати, що надається в обов'язковому порядку (ст. 25 Закону України «Про відпустки»)"
            }
            VacationKind::UnpaidStudy => {
                "відпустку без збереження заробітної плати в обов'язковому порядку у зв'язку з навчанням (пп. 12, 13, 17 ч. 1 ст. 25 Закону України «Про відпустки»)"
            }
            // ч. 1 ст. 18, ч. 3 ст. 20; КЗпП ст. 179
            VacationKind::Childcare => {
                "відпустку для догляду за дитиною до досягнення нею трирічного віку (ст. 18 Закону України «Про відпустки», ст. 179 КЗпП України)"
            }
            // п. 3 ч. 1 ст. 25; КЗпП ч. 7 ст. 179 (ч. 3 ст. 18 is about the relatives)
            VacationKind::Childcare6 => {
                "відпустку без збереження заробітної плати для догляду за дитиною до досягнення нею шестирічного віку за медичним висновком (п. 3 ч. 1 ст. 25 Закону України «Про відпустки», ч. 7 ст. 179 КЗпП України)"
            }
            // Закон № 796-XII п. 22 ч. 1 ст. 20, п. 1 ч. 1 ст. 21, п. 3 ч. 3 ст. 30: the duration
            // and the ground are added by the print (`hr.vacation_order`)
            VacationKind::Chornobyl => "додаткову відпустку із збереженням заробітної плати",
            // For ст. 16-2 (КЗпП ст. 77-2), the certificate goes in «Підстава».
            VacationKind::Veteran => {
                "додаткову відпустку із збереженням заробітної плати окремим категоріям громадян (ст. 16-2 Закону України «Про відпустки», ст. 77-2 КЗпП України)"
            }
            // ст. 19-1; Порядок № 693
            VacationKind::Birth => {
                "відпустку при народженні дитини (ст. 19-1 Закону України «Про відпустки»)"
            }
            // For ст. 18-1, the court decision and its date go in «Підстава».
            VacationKind::Adoption => {
                "відпустку у зв'язку з усиновленням дитини (ст. 18-1 Закону України «Про відпустки»)"
            }
            // ст. 4 п. 3, ст. 16; Умови № 45 п. 1, 4
            VacationKind::Creative => {
                "творчу відпустку (ст. 16 Закону України «Про відпустки», Умови, тривалість, порядок надання та оплати творчих відпусток, затверджені постановою Кабінету Міністрів України від 19.01.1998 № 45)"
            }
            // Умови № 45 п. 5 абз. 2
            VacationKind::CreativeUnpaid => {
                "творчу відпустку для провадження творчої діяльності без збереження заробітної плати (ст. 16 Закону України «Про відпустки», п. 5 Умов, тривалості, порядку надання та оплати творчих відпусток, затверджених постановою Кабінету Міністрів України від 19.01.1998 № 45)"
            }
            // Закон № 2136-IX ч. 3 ст. 12
            VacationKind::UnpaidMartial => {
                "відпустку без збереження заробітної плати на прохання працівника без обмеження строку, встановленого частиною першою статті 26 Закону України «Про відпустки» (ч. 3 ст. 12 Закону України «Про організацію трудових відносин в умовах воєнного стану»)"
            }
            // Закон № 2136-IX ч. 4 ст. 12
            VacationKind::UnpaidMartialIdp => {
                "відпустку без збереження заробітної плати в обов'язковому порядку працівнику, який виїхав за межі території України або набув статусу внутрішньо переміщеної особи (ч. 4 ст. 12 Закону України «Про організацію трудових відносин в умовах воєнного стану»)"
            }
            // Under the last paragraph of ст. 4, the norm goes in «Підстава».
            VacationKind::UnpaidOther => "відпустку без збереження заробітної плати",
        }
    }

    /// Whether the order names the working year the vacation is granted for («за період роботи з …
    /// по …» of П-3): only the annual vacations do (ст. 6 ч. 1, ст. 7, 8, 10; ст. 19 is for the
    /// calendar year). Study, creative, Chornobyl, ст. 16-2 and unpaid leaves are not granted for a
    /// working year.
    pub fn for_work_year(self) -> bool {
        match self {
            VacationKind::Annual | VacationKind::Additional | VacationKind::Children => true,
            VacationKind::Study
            | VacationKind::Unpaid
            | VacationKind::UnpaidMandatory
            | VacationKind::Childcare
            | VacationKind::Childcare6
            | VacationKind::Chornobyl
            | VacationKind::Veteran
            | VacationKind::Birth
            | VacationKind::Adoption
            | VacationKind::Creative
            | VacationKind::CreativeUnpaid
            | VacationKind::UnpaidStudy
            | VacationKind::UnpaidMartial
            | VacationKind::UnpaidMartialIdp
            | VacationKind::UnpaidOther => false,
        }
    }

    /// Leave without pay by the agreement of the parties (ч. 1 ст. 26 Закону «Про відпустки»).
    pub fn is_unpaid_by_agreement(self) -> bool {
        matches!(self, VacationKind::Unpaid)
    }

    /// Whether this is a creative leave (ст. 16; Умови № 45), which is granted only at the main
    /// place of work (п. 1 абз. 1 Умов № 45).
    pub fn is_creative(self) -> bool {
        matches!(self, VacationKind::Creative | VacationKind::CreativeUnpaid)
    }
}

/// The ground of a document's annual additional vacation (ч. 1 ст. 10 Закону «Про відпустки»: «за
/// однією підставою, обраною працівником»): the rights on the card that are annual additional
/// vacations. It has the same codes as [`VacationRightKind`] and takes their labels and order texts
/// ([`AdditionalGround::right`]).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AdditionalGround {
    #[value(
        code = "ADDITIONAL_HAZARD",
        label = "За роботу із шкідливими і важкими умовами праці (ст. 7)"
    )]
    Hazard,
    #[value(
        code = "ADDITIONAL_SPECIAL",
        label = "За особливий характер праці — за Списком (п. 1 ч. 1 ст. 8)"
    )]
    Special,
    #[value(
        code = "ADDITIONAL_IRREGULAR",
        label = "За ненормований робочий день (п. 2 ч. 1 ст. 8)"
    )]
    Irregular,
    #[value(
        code = "OTHER",
        label = "Інша щорічна додаткова, передбачена законодавством"
    )]
    Other,
    #[value(code = "COLLECTIVE", label = "За колективним або трудовим договором")]
    Collective,
}

impl AdditionalGround {
    /// The card right that corresponds to this ground.
    pub fn right(self) -> VacationRightKind {
        match self {
            AdditionalGround::Hazard => VacationRightKind::AdditionalHazard,
            AdditionalGround::Special => VacationRightKind::AdditionalSpecial,
            AdditionalGround::Irregular => VacationRightKind::AdditionalIrregular,
            AdditionalGround::Other => VacationRightKind::Other,
            AdditionalGround::Collective => VacationRightKind::Collective,
        }
    }

    /// The ground that corresponds to a card right (`None` if it is not an annual additional
    /// vacation).
    pub fn of_right(kind: VacationRightKind) -> Option<Self> {
        AdditionalGround::ALL
            .iter()
            .copied()
            .find(|g| g.right() == kind)
    }
}

/// Who has the leave at the birth of a child (ч. 1 ст. 19-1 Закону «Про відпустки», п. 3 Порядку
/// № 693): the ground of the right named by the order.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BirthLeaveGround {
    #[value(
        code = "HUSBAND",
        label = "Чоловік, дружина якого народила дитину (п. 1 ч. 1 ст. 19-1)"
    )]
    Husband,
    #[value(
        code = "UNMARRIED_FATHER",
        label = "Батько дитини, який не перебуває у шлюбі з матір'ю, за умови спільного проживання (п. 2 ч. 1 ст. 19-1)"
    )]
    UnmarriedFather,
    #[value(
        code = "RELATIVE",
        label = "Баба, дід або інший повнолітній родич, який доглядає дитину одинокої матері (батька) (п. 3 ч. 1 ст. 19-1)"
    )]
    Relative,
}

/// The header of «Відпустка».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct VacationHeader {
    #[field(
        label = "Працівник",
        party(role = EMPLOYEE),
        choice(works_on(Self::F.start_date.name(), "на дату початку відпустки"))
    )]
    pub employee: Ref<Employee>,
    #[field(
        label = "Вид відпустки",
        default_value(json!(VacationKind::Annual.code()))
    )]
    pub vacation_kind: VacationKind,
    /// The ground chosen by the employee (ч. 1 ст. 10). By default it is the longest right on the
    /// card in force on the start date (`rights::default_additional_ground`).
    #[field(
        label = "Підстава додаткової відпустки",
        required_when(Condition::field_in(
            Self::F.vacation_kind,
            &[VacationKind::Additional.code()]
        )),
        visible_when(Condition::field_in(Self::F.vacation_kind, &[VacationKind::Additional.code()])),
        hint = "Щорічна додаткова відпустка за ст. 7 і ст. 8 надається за однією підставою, обраною працівником (ч. 1 ст. 10 Закону «Про відпустки»); типово — найбільше право з картки працівника"
    )]
    pub additional_ground: Option<AdditionalGround>,
    /// ст. 19-1: the terms of the leave count from the birth. ст. 18-1: the age of the adopted
    /// child (before 21.06.2019 the child had to be older than three years,
    /// `hr.adoption_leave_child_min_age`).
    #[field(
        label = "Дата народження дитини",
        required_when(Condition::field_in(Self::F.vacation_kind, &[VacationKind::Birth.code()])),
        visible_when(
            Condition::field_in(Self::F.vacation_kind,
            &[VacationKind::Birth.code(), VacationKind::Adoption.code()])
        ),
        hint = "При народженні дитини: відпустку надають не пізніше трьох місяців з дня народження і використовують не пізніше 104-го дня (ст. 19-1 Закону «Про відпустки», п. 4 Порядку № 693). При усиновленні: до 21.06.2019 відпустку надавали лише за усиновлення дитини, старшої трьох років (ст. 18-1)"
    )]
    pub child_birth_date: Option<NaiveDate>,
    /// ст. 18-1: the leave follows the day the court decision on the adoption takes effect, and the
    /// application is due within three months of it.
    #[field(
        label = "Дата набрання законної сили рішенням суду про усиновлення",
        required_when(Condition::field_in(Self::F.vacation_kind, &[VacationKind::Adoption.code()])),
        visible_when(Condition::field_in(Self::F.vacation_kind, &[VacationKind::Adoption.code()])),
        hint = "Відпустку надають після набрання законної сили рішенням суду, якщо заява надійшла не пізніше трьох місяців з цього дня (ст. 18-1 Закону «Про відпустки»)"
    )]
    pub adoption_decision_date: Option<NaiveDate>,
    /// ст. 18-1: 70 days for two or more children adopted at once, 56 for one.
    #[field(
        label = "Кількість усиновлених дітей",
        default_value(json!(1)),
        visible_when(Condition::field_in(Self::F.vacation_kind, &[VacationKind::Adoption.code()])),
        hint = "Двоє і більше дітей — 70 календарних днів, одна дитина — 56 (ст. 18-1 Закону «Про відпустки»)"
    )]
    pub children_count: Option<i64>,
    #[field(
        label = "Підстава права на відпустку при народженні дитини",
        visible_when(Condition::field_in(Self::F.vacation_kind, &[VacationKind::Birth.code()])),
        hint = "Відпустку надають лише одній з осіб (ч. 2 ст. 19-1); програма не перевіряє, чи не отримала її інша особа"
    )]
    pub birth_leave_ground: Option<BirthLeaveGround>,
    #[field(label = "Дата початку", facet = "Строки", derived(crate::documents::follow::DOCUMENT_DATE_RULE, &["date"]))]
    pub start_date: NaiveDate,
    #[field(label = "Дата закінчення", facet = "Строки", key)]
    pub end_date: NaiveDate,
    #[field(
        label = "Календарних днів",
        read_only,
        computed,
        hint = "Рахується з дат початку й закінчення без святкових днів (у воєнний стан святкові дні не виключаються)",
        facet = "Строки"
    )]
    pub days: Option<Days>,
    #[field(
        label = "Середньоденна заробітна плата",
        read_only,
        hint = "Рахується із заробітку за 12 місяців перед відпусткою (Порядок № 100)",
        facet = "Сума"
    )]
    pub avg_daily: Option<Amount>,
    #[field(
        label = "Оплата відпустки",
        read_only,
        hint = "Рахується: середньоденна заробітна плата × календарні дні відпустки",
        facet = "Сума"
    )]
    pub amount: Option<Amount>,
    #[field(
        label = "ПДФО",
        read_only,
        hint = "Рахується з відпускних за ставкою ПДФО",
        facet = "Сума"
    )]
    pub pdfo: Option<Amount>,
    #[field(
        label = "Військовий збір",
        read_only,
        hint = "Рахується з відпускних за ставкою військового збору",
        facet = "Сума"
    )]
    pub military_levy: Option<Amount>,
    #[field(
        label = "До виплати",
        read_only,
        hint = "Рахується: оплата відпустки мінус ПДФО і військовий збір; виплачується до початку відпустки, якщо інше не передбачено трудовим або колективним договором (ч. 1 ст. 21 Закону «Про відпустки»)",
        facet = "Сума"
    )]
    pub to_pay: Option<Amount>,
    #[field(
        label = "Розрахунок",
        ctor = text,
        read_only,
        computed,
        hint = "Заповнюється під час розрахунку документа: формули, середній заробіток і розрахунковий період",
        facet = "Сума"
    )]
    pub calculation: Option<String>,
    #[field(
        label = "За робочий рік з",
        read_only,
        computed,
        hint = "Визначається із залишку відпусток працівника: перший робочий рік, за який надається відпустка",
        facet = "Строки"
    )]
    pub work_year_from: Option<NaiveDate>,
    #[field(
        label = "За робочий рік по",
        read_only,
        computed,
        hint = "Визначається із залишку відпусток працівника: останній робочий рік, за який надається відпустка",
        facet = "Строки"
    )]
    pub work_year_to: Option<NaiveDate>,
    #[field(
        label = "Документ-підстава",
        hint = "Заява, довідка-виклик",
        facet = "Підстава"
    )]
    pub basis_doc: Option<String>,
    /// What to do about an overpayment already paid, once the base period is accrued
    /// ([`crate::hr::documents::average_check::OverpaymentDecision`]).
    #[field(
        label = "Переплата після перерахунку середнього",
        hint = "Заповнюється, коли після нарахування зарплати за останній місяць розрахункового періоду належна сума виявилася меншою за виплачену: виплачену переплату без згоди працівника не утримують (п. 1 ч. 2 ст. 127 КЗпП). «Залишено працівникові» — нарахування й податки лишаються; «Утримується за згодою працівника» — сторно в нарахуванні зарплати місяця згоди"
    )]
    pub overpayment_decision: Option<crate::hr::documents::average_check::OverpaymentDecision>,
    /// Stamp of the fill calculation: fingerprints of the base it read, and its warnings
    /// ([`crate::domain::average_stamp`]). Not a field of the form.
    #[field(no_meta)]
    pub average_stamp: Option<String>,
}

/// The table parts of «Відпустка» declared by the personnel records (the accrual ones belong to the
/// payroll, `interim::with_tables`).
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct VacationTables {
    #[table(label = "За робочими роками")]
    pub parts: Vec<VacationPartRow>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::FieldSet;

    #[test]
    fn the_fields_keep_their_names() {
        assert_eq!(
            VacationHeader::key_list(),
            [
                "employee",
                "vacationKind",
                "additionalGround",
                "childBirthDate",
                "adoptionDecisionDate",
                "childrenCount",
                "birthLeaveGround",
                "startDate",
                "endDate",
                "days",
                "avgDaily",
                "amount",
                "pdfo",
                "militaryLevy",
                "toPay",
                "calculation",
                "workYearFrom",
                "workYearTo",
                "basisDoc",
                "overpaymentDecision",
                "averageStamp",
            ]
        );
        assert_eq!(VacationTables::F.parts.name(), "parts");
        assert_eq!(
            VacationPartRow::key_list(),
            ["kind", "workYearFrom", "workYearTo", "days"]
        );
    }

    #[test]
    fn the_kinds_keep_the_list() {
        assert_eq!(VacationKind::OPTIONS, super::super::VACATION_KINDS);
        assert!(VacationKind::Annual.is_paid());
        assert!(!VacationKind::Unpaid.is_paid());
        assert!(VacationKind::Creative.is_paid());
        assert!(!VacationKind::CreativeUnpaid.is_paid());
        assert!(VacationKind::Veteran.is_paid());
        assert!(!VacationKind::Veteran.for_work_year());
    }

    #[test]
    fn a_ground_is_a_right_of_the_card_with_its_label_and_order() {
        for &g in AdditionalGround::ALL {
            let right = g.right();
            assert_eq!(g.code(), right.code());
            assert_eq!(g.label(), right.label());
            assert!(right.order_text(None).is_some(), "{}", g.code());
            assert_eq!(AdditionalGround::of_right(right), Some(g));
        }
        assert_eq!(AdditionalGround::of_right(VacationRightKind::Veteran), None);
    }

    #[test]
    fn only_the_annual_main_vacation_is_ordered_as_one() {
        for &kind in VacationKind::ALL {
            let code = kind.code();
            assert_eq!(
                kind.order_text() == "щорічну основну відпустку",
                kind == VacationKind::Annual,
                "{code}"
            );
        }
    }
}
