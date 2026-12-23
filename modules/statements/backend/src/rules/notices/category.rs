//! The notices about the category of the enterprise (`statements.category.get`,
//! `statements.category.set`; `crate::queries::category`): where an indicator of the previous year
//! comes from, how the average number of employees is computed and how the rule «двох років
//! поспіль» decided the category.

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

/// Закон № 996-XIV ст. 2 ч. 2: the category by the indicators of the annual statements.
const LAW_996: NoticeNorm = NoticeNorm::law("Закон № 996-XIV", "ст. 2 ч. 2");
/// Інструкція зі статистики кількості працівників, наказ Держкомстату № 286.
const INSTRUCTION_286: NoticeNorm = NoticeNorm::law(
    "Інструкція зі статистики кількості працівників, наказ Держкомстату від 28.09.2005 № 286",
    "п. 3.1, додаток п. 3",
);

engine::notices! {
    /// The notices about the category of the enterprise.
    pub enum CategoryNotice {
        /// The average number of employees of the previous year comes from the organization card,
        /// because the payroll gave none.
        EmployeesFromCard = "statements.category_employees_from_card" => NoticeSpec {
            label: "Середню кількість працівників взято з картки організації",
            kind: NoticeKind::Info,
            condition: "Кількості працівників не введено в запиті, кадрові дані за попередній рік \
                        її не дають (модуля зарплати немає або ніхто не працював), а в картці \
                        організації її заповнено",
            norm: LAW_996,
            fix: Fix::Informational,
        },
        /// An indicator of the previous year is unknown (no books for that year, no comparatives,
        /// nothing entered), so it counts as zero.
        IndicatorUnknown = "statements.category_indicator_unknown" => NoticeSpec {
            label: "Показник попереднього року невідомий",
            kind: NoticeKind::Warning,
            condition: "Балансової вартості активів, чистого доходу чи середньої кількості \
                        працівників за попередній рік немає ні в обліку, ні в порівняльних \
                        показниках, ні в запиті, ні в картці організації",
            norm: LAW_996,
            fix: Fix::method(
                "statements.comparatives.set",
                "Введіть порівняльні показники форм № 1 і № 2 або значення показника вручну",
            ),
        },
        /// A kind of the employees averages to an exact half that the even digit rounds down.
        EmployeesEvenDigit = "statements.category_employees_even_digit" => NoticeSpec {
            label: "Середню кількість округлено за правилом парної цифри",
            kind: NoticeKind::Info,
            condition: "Сума місячних середніх виду працівників за рік, поділена на 12, — рівно \
                        половина, яку правило парної цифри округлює вниз",
            norm: INSTRUCTION_286,
            fix: Fix::Informational,
        },
        /// Not only the staff worked: the average number is the sum of the kinds.
        EmployeesComposition = "statements.category_employees_composition" => NoticeSpec {
            label: "Склад середньої кількості працівників",
            kind: NoticeKind::Info,
            condition: "За кадровими даними року працювали не лише штатні працівники (зовнішні \
                        сумісники, працюючі за цивільно-правовими договорами чи гіг-спеціалісти)",
            norm: INSTRUCTION_286,
            fix: Fix::Informational,
        },
        /// The second year in a row outside the criteria of the recorded category: the category
        /// changes.
        TwoYearsChanged = "statements.category_two_years_changed" => NoticeSpec {
            label: "Категорію змінено за правилом двох років поспіль",
            kind: NoticeKind::Info,
            condition: "Показники і попереднього, і позаминулого року не відповідають критеріям \
                        категорії, записаної за попередній рік",
            norm: LAW_996,
            fix: Fix::Informational,
        },
        /// The first year outside the criteria of the recorded category: the category stays.
        TwoYearsKept = "statements.category_two_years_kept" => NoticeSpec {
            label: "Категорія лишається: перший рік невідповідності",
            kind: NoticeKind::Info,
            condition: "Показники попереднього року дають іншу категорію, ніж записана за \
                        попередній рік, а позаминулого — записану або невідомі",
            norm: LAW_996,
            fix: Fix::Informational,
        },
    }
}
