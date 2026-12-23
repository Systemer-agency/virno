//! «Звільнення» as a structure: the header [`DismissalHeader`] is the single source of the form's
//! fields (the accrual and withholding tables are those of `crate::payroll::interim`) and of their
//! typed reading in posting, calculation, checks and print forms. The article of the dismissal is
//! [`DismissalBasis`].

use chrono::NaiveDate;
use engine::kinds::Employee;
use engine::links::Executes;
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::{DocFields, FieldEnum, Link, Ref};
use kernel::Exact;
use kernel::{Days, FractionalDays};

use super::Dismissal;
use crate::hr::documents::common::{PersonFields, STATUS_PARAM};
use crate::hr::documents::disciplinary_action::DisciplinaryAction;
use crate::hr::model::choice::works_on;

engine::typed_document!(Dismissal => header = DismissalHeader);

/// The basis of a dismissal (КЗпП; Закон № 2136-IX) for the order П-4 and Д5: one value for every
/// point of the law. The date from which a basis exists is the norm
/// [`super::norms::DISMISSAL_BASES`], and its severance is the norm
/// [`super::norms::SEVERANCE_MINIMUMS`]. The code knows only the properties that do not change with
/// a date (the wording of the law for П-4 and Д5 is in `crate::payroll::termination_text`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DismissalBasis {
    #[value(code = "ART36_P1", label = "п. 1 ст. 36 КЗпП — угода сторін")]
    Art36P1,
    #[value(
        code = "ART36_P2",
        label = "п. 2 ст. 36 КЗпП — закінчення строку трудового договору"
    )]
    Art36P2,
    #[value(
        code = "ART36_P3",
        label = "п. 3 ст. 36 КЗпП — призов на військову службу"
    )]
    Art36P3,
    #[value(
        code = "ART36_P5",
        label = "п. 5 ст. 36 КЗпП — переведення до іншого роботодавця"
    )]
    Art36P5,
    #[value(
        code = "ART36_P6",
        label = "п. 6 ст. 36 КЗпП — відмова від переведення у зв'язку зі зміною умов праці"
    )]
    Art36P6,
    #[value(
        code = "ART36_P7",
        label = "п. 7 ст. 36 КЗпП — вирок суду, що виключає продовження роботи"
    )]
    Art36P7,
    #[value(
        code = "ART36_P8",
        label = "п. 8 ст. 36 КЗпП — підстави, передбачені трудовим договором з нефіксованим робочим часом, контрактом"
    )]
    Art36P8,
    #[value(
        code = "ART36_P8_2",
        label = "п. 8-2 ст. 36 КЗпП — смерть працівника, визнання його безвісно відсутнім або оголошення померлим"
    )]
    Art36P8_2,
    #[value(
        code = "ART36_P8_3",
        label = "п. 8-3 ст. 36 КЗпП — відсутність працівника на роботі та інформації про причини понад чотири місяці поспіль"
    )]
    Art36P8_3,
    #[value(code = "ART38", label = "ч. 1 ст. 38 КЗпП — за бажанням працівника")]
    Art38,
    #[value(
        code = "ART38_VIOLATION",
        label = "ч. 3 ст. 38 КЗпП — у зв'язку з порушенням роботодавцем законодавства про працю"
    )]
    Art38Violation,
    #[value(
        code = "ART39_VIOLATION",
        label = "ст. 39 КЗпП — строковий договір, порушення роботодавцем умов"
    )]
    Art39Violation,
    #[value(
        code = "ART40_P1",
        label = "п. 1 ст. 40 КЗпП — скорочення чисельності або штату"
    )]
    Art40P1,
    #[value(
        code = "ART40_P1_LIQUIDATION",
        label = "п. 1 ст. 40 КЗпП — ліквідація підприємства, установи, організації"
    )]
    Art40P1Liquidation,
    #[value(
        code = "ART40_P2",
        label = "п. 2 ст. 40 КЗпП — невідповідність займаній посаді"
    )]
    Art40P2,
    #[value(
        code = "ART40_P3",
        label = "п. 3 ст. 40 КЗпП — систематичне невиконання обов'язків, якщо раніше застосовувалися стягнення"
    )]
    Art40P3,
    #[value(code = "ART40_P4", label = "п. 4 ст. 40 КЗпП — прогул")]
    Art40P4,
    #[value(
        code = "ART40_P5",
        label = "п. 5 ст. 40 КЗпП — нез'явлення на роботу понад чотири місяці підряд через тимчасову непрацездатність"
    )]
    Art40P5,
    #[value(
        code = "ART40_P6",
        label = "п. 6 ст. 40 КЗпП — поновлення працівника, який раніше виконував цю роботу"
    )]
    Art40P6,
    #[value(
        code = "ART40_P7",
        label = "п. 7 ст. 40 КЗпП — поява на роботі в нетверезому стані, у стані наркотичного або токсичного сп'яніння"
    )]
    Art40P7,
    #[value(
        code = "ART40_P8",
        label = "п. 8 ст. 40 КЗпП — викрадення майна роботодавця за місцем роботи"
    )]
    Art40P8,
    #[value(
        code = "ART40_P11",
        label = "п. 11 ст. 40 КЗпП — невідповідність займаній посаді, встановлена протягом строку випробування"
    )]
    Art40P11,
    #[value(
        code = "ART40_P12",
        label = "п. 12 ст. 40 КЗпП — мобінг (цькування) з боку працівника, встановлений судовим рішенням"
    )]
    Art40P12,
    #[value(
        code = "ART41_P1",
        label = "п. 1 ч. 1 ст. 41 КЗпП — одноразове грубе порушення трудових обов'язків керівником, заступником, головним бухгалтером"
    )]
    Art41P1,
    #[value(
        code = "ART41_P1_1",
        label = "п. 1-1 ч. 1 ст. 41 КЗпП — винні дії керівника, через які заробітна плата виплачувалася несвоєчасно або менше мінімальної"
    )]
    Art41P1_1,
    #[value(
        code = "ART41_P1_2",
        label = "п. 1-2 ч. 1 ст. 41 КЗпП — мобінг (цькування) з боку керівника або невжиття заходів щодо його припинення"
    )]
    Art41P1_2,
    #[value(
        code = "ART41_P2",
        label = "п. 2 ч. 1 ст. 41 КЗпП — винні дії працівника, який обслуговує грошові, товарні або культурні цінності"
    )]
    Art41P2,
    #[value(
        code = "ART41_P3",
        label = "п. 3 ч. 1 ст. 41 КЗпП — аморальний проступок працівника, який виконує виховні функції"
    )]
    Art41P3,
    #[value(
        code = "ART41_P4",
        label = "п. 4 ч. 1 ст. 41 КЗпП — пряме підпорядкування близькій особі всупереч Закону «Про запобігання корупції»"
    )]
    Art41P4,
    #[value(
        code = "ART41_P4_1",
        label = "п. 4-1 ч. 1 ст. 41 КЗпП — постійний конфлікт інтересів, який не можна врегулювати інакше"
    )]
    Art41P4_1,
    #[value(
        code = "ART41_P5",
        label = "п. 5 ч. 1 ст. 41 КЗпП — припинення повноважень посадових осіб"
    )]
    Art41P5,
    #[value(
        code = "ART41_P6",
        label = "п. 6 ч. 1 ст. 41 КЗпП — неможливість забезпечити роботою через знищення засобів виробництва внаслідок бойових дій"
    )]
    Art41P6,
    #[value(
        code = "ART45",
        label = "ст. 45 КЗпП — розірвання договору з керівником на вимогу профспілки"
    )]
    Art45,
    #[value(
        code = "LAW2136_ART4",
        label = "ч. 1 ст. 4 Закону № 2136-IX — з ініціативи працівника у зв'язку з бойовими діями"
    )]
    Law2136Art4,
    #[value(code = "OTHER", label = "Інша підстава")]
    Other,
}

impl DismissalBasis {
    /// Whether, on this basis, no deduction is made for the vacation days granted in advance: п. 2
    /// ч. 2 ст. 127 КЗпП («крім випадків звільнення з підстав, зазначених у пунктах 3, 5, 6 статті
    /// 36 та пунктах 1, 2 і 5 статті 40») and ч. 2 ст. 22 Закону «Про відпустки» (which adds the
    /// reinstatement of the predecessor, п. 6 ст. 40, and the death of the employee). Study and
    /// retirement have no separate article: see [`DismissalHeader::no_advance_storno`].
    pub fn keeps_advance_vacation(self) -> bool {
        matches!(
            self,
            DismissalBasis::Art36P3
                | DismissalBasis::Art36P5
                | DismissalBasis::Art36P6
                | DismissalBasis::Art36P8_2
                | DismissalBasis::Art40P1
                | DismissalBasis::Art40P1Liquidation
                | DismissalBasis::Art40P2
                | DismissalBasis::Art40P5
                | DismissalBasis::Art40P6
        )
    }

    /// Whether the dismissal is on the employer's initiative (ст. 40, 41 КЗпП), which ч. 3 ст. 40
    /// and ч. 3 ст. 184 restrict. Ст. 45 is a demand of the trade union, not the initiative of the
    /// employer.
    pub fn employer_initiative(self) -> bool {
        match self {
            DismissalBasis::Art40P1
            | DismissalBasis::Art40P1Liquidation
            | DismissalBasis::Art40P2
            | DismissalBasis::Art40P3
            | DismissalBasis::Art40P4
            | DismissalBasis::Art40P5
            | DismissalBasis::Art40P6
            | DismissalBasis::Art40P7
            | DismissalBasis::Art40P8
            | DismissalBasis::Art40P11
            | DismissalBasis::Art40P12
            | DismissalBasis::Art41P1
            | DismissalBasis::Art41P1_1
            | DismissalBasis::Art41P1_2
            | DismissalBasis::Art41P2
            | DismissalBasis::Art41P3
            | DismissalBasis::Art41P4
            | DismissalBasis::Art41P4_1
            | DismissalBasis::Art41P5
            | DismissalBasis::Art41P6 => true,
            DismissalBasis::Art36P1
            | DismissalBasis::Art36P2
            | DismissalBasis::Art36P3
            | DismissalBasis::Art36P5
            | DismissalBasis::Art36P6
            | DismissalBasis::Art36P7
            | DismissalBasis::Art36P8
            | DismissalBasis::Art36P8_2
            | DismissalBasis::Art36P8_3
            | DismissalBasis::Art38
            | DismissalBasis::Art38Violation
            | DismissalBasis::Art39Violation
            | DismissalBasis::Art45
            | DismissalBasis::Law2136Art4
            | DismissalBasis::Other => false,
        }
    }

    /// ч. 3 ст. 40 КЗпП: «Не допускається звільнення працівника з ініціативи роботодавця в період
    /// його тимчасової непрацездатності (крім звільнення за пунктом 5 цієї статті)». True for the
    /// basis that is the long disability itself.
    pub fn allowed_during_disability(self) -> bool {
        self == DismissalBasis::Art40P5
    }

    /// The article and the point without the wording: «п. 6 ч. 1 ст. 41 КЗпП» (the label up to
    /// its dash; «Інша підстава» whole).
    pub fn article(self) -> &'static str {
        let label = self.label();
        match label.split_once(" — ") {
            Some((article, _)) => article,
            None => label,
        }
    }
}

/// The header of «Звільнення».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DismissalHeader {
    /// The person dismissed: the main person of the order.
    #[field(
        label = "Працівник",
        party(role = EMPLOYEE),
        choice(works_on(Self::F.dismissal_date.name(), "на дату звільнення").soft())
    )]
    pub employee: Ref<Employee>,
    #[field(label = "Останній робочий день", derived(crate::documents::follow::DOCUMENT_DATE_RULE, &["date"]))]
    pub dismissal_date: NaiveDate,
    #[field(label = "Стаття звільнення")]
    pub basis_code: Option<DismissalBasis>,
    #[field(
        label = "Підстава звільнення (текст для наказу)",
        hint = "Для статті зі списку — документ-підстава, наприклад: заява працівника від 01.10.2026. Для «Інша підстава» — причина з посиланням на статтю (пункт) закону: так вона потрапить у П-4 і Д5",
        facet = "Підстава"
    )]
    pub reason: Option<String>,
    // Інструкція зі статистики кількості працівників № 286, п. 5.4, 5.7.2: звільнені за власним
    // бажанням з поважних причин не входять у плинність кадрів
    #[field(
        label = "За власним бажанням з поважної причини",
        visible_when(
            Condition::field_in(Self::F.basis_code,
            &[DismissalBasis::Art38.code(), DismissalBasis::Law2136Art4.code()])
        ),
        hint = "Переїзд, хвороба, навчання, догляд за дитиною, вихід на пенсію тощо (п. 5.4 Інструкції № 286): такий працівник не входить у плинність кадрів",
        facet = "Підстава"
    )]
    pub good_reason: bool,
    #[field(
        label = "Дисциплінарне стягнення",
        visible_when(
            Condition::field_in(Self::F.basis_code,
            &[
                DismissalBasis::Art40P3.code(),
                DismissalBasis::Art40P4.code(),
                DismissalBasis::Art40P7.code(),
                DismissalBasis::Art40P8.code(),
                DismissalBasis::Art41P1.code(),
                DismissalBasis::Art41P1_1.code(),
                DismissalBasis::Art41P2.code(),
                DismissalBasis::Art41P3.code(),
            ])
        ),
        hint = "Наказ про стягнення у вигляді звільнення (ст. 147, 149 КЗпП)",
        choice(
            ChoiceParam::field(PersonFields::F.employee.name(), Self::F.employee)
                .message("{value} застосовано до іншого працівника")
        ),
        choice(ChoiceParam::values(STATUS_PARAM, &[DocStatus::Posted.code()]).message("{value} не проведено")),
        facet = "Підстава"
    )]
    pub disciplinary_action: Option<Link<Executes, DisciplinaryAction>>,
    #[field(
        label = "Невикористані дні відпустки",
        hint = "Календарні дні, за які нараховується компенсація. Заповнюється залишком «Невикористані дні за залишком»; можна змінити",
        facet = "Компенсація відпустки"
    )]
    pub unused_vacation_days: Option<Days>,
    /// Calendar days with their fraction (the balance of the vacation rights).
    #[field(
        label = "Невикористані дні за залишком",
        read_only,
        hint = "Рахується із залишку всіх видів щорічних відпусток на дату звільнення (ст. 24 Закону «Про відпустки»)",
        facet = "Компенсація відпустки"
    )]
    pub unused_vacation_days_proposed: Option<FractionalDays>,
    /// Calendar days with their fraction granted ahead of the right.
    #[field(
        label = "Дні відпустки, надані авансом",
        read_only,
        hint = "Рахується із днів щорічної відпустки, наданих наперед. Зарплата місяця звільнення сторнує оплату відпустки за ці дні з перерахунком ЄСВ, ПДФО і військового збору (п. 2 ч. 2 ст. 127 КЗпП, ст. 22 Закону «Про відпустки»), крім підстав, за яких відрахування не провадиться",
        facet = "Компенсація відпустки"
    )]
    pub advance_vacation_days: Option<FractionalDays>,
    /// The accountant's flag for the grounds of ч. 2 ст. 22 Закону «Про відпустки» that the article
    /// of the dismissal does not show (study, retirement).
    #[field(
        label = "Без сторно оплати відпустки за дні, надані авансом",
        hint = "Позначте, якщо працівника звільнено у зв'язку з направленням на навчання або виходом на пенсію: тоді відрахування за дні відпустки, наданої авансом, не провадиться (п. 2 ч. 2 ст. 127 КЗпП, ч. 2 ст. 22 Закону «Про відпустки»). За статтями, за якими відрахування не провадиться (п. 3, 5, 6 ст. 36, п. 1, 2, 5, 6 ст. 40 КЗпП, смерть працівника), програма не сторнує й без позначки",
        facet = "Компенсація відпустки"
    )]
    pub no_advance_storno: bool,
    /// A multiplier of the average monthly earnings (ст. 44 КЗпП), not a share, so it is a free
    /// decimal. The document proposes the minimum for the basis
    /// ([`DismissalHeader::severance_months_min`]) as long as the accountant has not typed another
    /// number.
    #[field(
        label = "Вихідна допомога, середніх місячних заробітків",
        hint = "Заповнюється мінімумом за ст. 44 КЗпП для статті звільнення; більший розмір (колективний договір) — введіть кількість. Для п. 3 ст. 36 вихідна допомога рахується в мінімальних заробітних платах — поле не заповнюється",
        facet = "Вихідна допомога"
    )]
    pub severance_months: Option<Exact>,
    /// The minimum for the basis on the dismissal date, in average monthly earnings (the norm
    /// `hr.severance_minimums`, rows `AVG_MONTHS_MIN`); none if the law sets no minimum in them.
    #[field(
        label = "Мінімум вихідної допомоги, середніх місячних заробітків",
        read_only,
        hint = "Рахується за статтею звільнення на дату звільнення: норма «Вихідна допомога при звільненні» (ст. 44 КЗпП)",
        facet = "Вихідна допомога"
    )]
    pub severance_months_min: Option<i64>,
    /// The severance in minimum wages of the basis (п. 3 ст. 36 КЗпП: «у розмірі двох мінімальних
    /// заробітних плат»; the norm `hr.severance_minimums`, rows `MIN_WAGES`).
    #[field(
        label = "Вихідна допомога, мінімальних заробітних плат",
        read_only,
        hint = "За п. 3 ст. 36 КЗпП (призов на військову службу) вихідна допомога — у мінімальних заробітних платах, чинних на день звільнення: норма «Вихідна допомога при звільненні» (ст. 44 КЗпП)",
        facet = "Вихідна допомога"
    )]
    pub severance_min_wages: Option<i64>,
    #[field(
        label = "Мінімальна заробітна плата",
        read_only,
        hint = "Місячна мінімальна заробітна плата на день звільнення (закон про Державний бюджет України, ст. 8)",
        facet = "Вихідна допомога"
    )]
    pub min_wage: Option<Amount>,
    #[field(
        label = "Середньоденна заробітна плата",
        read_only,
        hint = "Рахується із заробітку за 12 місяців перед звільненням (Порядок № 100)",
        facet = "Компенсація відпустки"
    )]
    pub avg_daily: Option<Amount>,
    #[field(
        label = "Компенсація відпустки",
        read_only,
        hint = "Рахується: середньоденна заробітна плата × невикористані дні відпустки",
        facet = "Компенсація відпустки"
    )]
    pub compensation: Option<Amount>,
    #[field(
        label = "Середній місячний заробіток (2 місяці)",
        read_only,
        hint = "Рахується із заробітку за два останні календарні місяці роботи (Порядок № 100)",
        facet = "Вихідна допомога"
    )]
    pub avg_monthly: Option<Amount>,
    #[field(
        label = "Вихідна допомога",
        read_only,
        hint = "Рахується: середній місячний заробіток × кількість середніх місячних заробітків; за п. 3 ст. 36 КЗпП — мінімальна заробітна плата × кількість мінімальних заробітних плат",
        facet = "Вихідна допомога"
    )]
    pub severance: Option<Amount>,
    #[field(
        label = "ПДФО",
        read_only,
        hint = "Рахується з нарахованих документом сум за ставкою ПДФО",
        facet = "Сума"
    )]
    pub pdfo: Option<Amount>,
    #[field(
        label = "Військовий збір",
        read_only,
        hint = "Рахується з нарахованих документом сум за ставкою військового збору",
        facet = "Сума"
    )]
    pub military_levy: Option<Amount>,
    #[field(
        label = "До виплати",
        read_only,
        hint = "Рахується: нараховані документом суми мінус ПДФО і військовий збір",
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
    /// The decision about a paid overpayment once the base period is accrued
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

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::FieldSet;

    #[test]
    fn the_fields_keep_their_names_and_the_bases_their_codes() {
        assert_eq!(
            DismissalHeader::key_list(),
            [
                "employee",
                "dismissalDate",
                "basisCode",
                "reason",
                "goodReason",
                "disciplinaryAction",
                "unusedVacationDays",
                "unusedVacationDaysProposed",
                "advanceVacationDays",
                "noAdvanceStorno",
                "severanceMonths",
                "severanceMonthsMin",
                "severanceMinWages",
                "minWage",
                "avgDaily",
                "compensation",
                "avgMonthly",
                "severance",
                "pdfo",
                "militaryLevy",
                "toPay",
                "calculation",
                "overpaymentDecision",
                "averageStamp",
            ]
        );
        // ст. 41 КЗпП has a value for every point and no collective code.
        assert!(DismissalBasis::parse("ART41").is_none());
        assert_eq!(DismissalBasis::Art41P6.article(), "п. 6 ч. 1 ст. 41 КЗпП");
        assert_eq!(DismissalBasis::Other.article(), "Інша підстава");
    }
}
