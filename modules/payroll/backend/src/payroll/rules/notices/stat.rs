//! Notices of the Держстат forms in the «Зарплата» area (`payroll.stat_*`), № 1-ПВ (місячна,
//! квартальна) and № 3-борг: the form checks, the explanations the form asks for, and data the
//! program lacks. The same notices appear above the form's report and as remarks in its package
//! (`Filled::notice`).

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

/// The labour statistics forms (наказ Держстату від 15.04.2024 № 117) and the salary arrears form
/// (№ 3-борг), with their clarifications (Роз'яснення Держстату).
const STAT_FORMS: NoticeNorm = NoticeNorm::law(
    "Наказ Держстату від 15.04.2024 № 117 (форми № 1-ПВ, № 3-борг) і Роз'яснення до них",
    "контролі й пояснення бланка",
);

engine::notices! {
    /// Notices of the Держстат forms in the «Зарплата» area.
    pub enum PayrollStatNotice {
        /// A form check fails (1070 ≤ 1020, 1040 and 1070 together, the PDFO of 1030 not above the
        /// rate of the fund, the balance of the list 3070).
        StatFormControl = "payroll.stat_form_control" => NoticeSpec {
            label: "Контроль бланка форми Держстату не виконано",
            kind: NoticeKind::Warning,
            condition: "Показники форми не проходять контроль бланка: фонд штатних більший за \
                        весь фонд, середньооблікова кількість без фонду штатних чи навпаки, ПДФО \
                        понад ставку від фонду, облікова кількість на кінець кварталу не дорівнює \
                        кількості на початок з прийнятими й звільненими",
            norm: STAT_FORMS,
            fix: Fix::document(
                "payroll.accrual",
                "Перевірте нарахування зарплати місяця й складові видів нарахувань у фонді оплати праці",
            ),
        },
        /// The form asks to explain a deviation: 25 % in the average number or 10 % in the average
        /// wage against the previous month, or 25 % in the arrears against the previous report.
        StatDeviationExplanation = "payroll.stat_deviation_explanation" => NoticeSpec {
            label: "Бланк просить пояснити відхилення",
            kind: NoticeKind::Warning,
            condition: "Середньооблікова кількість змінилася на 25 % і більше або середня \
                        заробітна плата штатного працівника на 10 % і більше порівняно з \
                        попереднім місяцем; сума заборгованості — більш ніж на 25 % порівняно з \
                        попереднім звітом",
            norm: STAT_FORMS,
            fix: Fix::method(
                "regforms.export",
                "Вкажіть основну причину відхилення в полі «Пояснення…» форми перед вивантаженням",
            ),
        },
        /// A person in the quarterly form with no sex on the card is not counted among the women.
        StatSexUnknown = "payroll.stat_sex_unknown" => NoticeSpec {
            label: "Стать не вказано в картці фізичної особи",
            kind: NoticeKind::Warning,
            condition: "У квартальній формі № 1-ПВ є працівник чи виконавець за договором, у \
                        картці фізичної особи якого не вказано стать",
            norm: STAT_FORMS,
            fix: Fix::catalog("person", "Заповніть «Стать» у картці фізичної особи"),
        },
        /// Part of the form's period, or the previous report it is compared with, precedes the
        /// start of accounting, so the data are not in the database.
        StatBeforeAccounting = "payroll.stat_before_accounting" => NoticeSpec {
            label: "Частина даних форми — до початку обліку в програмі",
            kind: NoticeKind::Info,
            condition: "Квартал форми почався раніше за початок обліку в програмі, або \
                        попередній звіт, з яким порівнює бланк, — до початку обліку",
            norm: NoticeNorm::Program {
                reason: "Нарахувань до початку обліку в базі немає: показники форми неповні, їх доповнюють даними попередньої програми",
            },
            fix: Fix::Informational,
        },
        /// A form for a period with no data is filed with the mark «відсутність даних».
        StatNoData = "payroll.stat_no_data" => NoticeSpec {
            label: "Форма без даних",
            kind: NoticeKind::Info,
            condition: "За період форми немає показників: файл подається з позначкою \
                        «відсутність даних»",
            norm: STAT_FORMS,
            fix: Fix::Informational,
        },
        /// Parts of the respondent's address not recognized in the organization card.
        StatAddressIncomplete = "payroll.stat_address_incomplete" => NoticeSpec {
            label: "Адресу респондента розпізнано не повністю",
            kind: NoticeKind::Warning,
            condition: "В адресі картки організації не заповнено чи не розпізнано населений \
                        пункт, вулицю чи номер будинку",
            norm: NoticeNorm::Program {
                reason: "Шаблон Держстату заповнює частини адреси респондента з картки підприємства: нерозпізнаних частин у файлі немає",
            },
            fix: Fix::field(
                "organization",
                "address",
                "Запишіть адресу в картці організації як «індекс, м. Місто, вул. Назва, номер, оф. N»",
            ),
        },
        /// № 3-борг: the salary of the reporting month not paid yet is not an arrear.
        StatBorgNotYetDue = "payroll.stat_borg_not_yet_due" => NoticeSpec {
            label: "Зарплата звітного місяця ще не заборгованість",
            kind: NoticeKind::Info,
            condition: "Нараховане за звітний місяць не виплачено, а строк остаточного \
                        розрахунку за ним ще не минув",
            norm: NoticeNorm::law("КЗпП", "ч. 1, 2 ст. 115"),
            fix: Fix::Informational,
        },
        /// № 3-борг: the opening balance of 661 is taken as accrued for the last month before
        /// the start of accounting.
        StatBorgOpeningMonth = "payroll.stat_borg_opening_month" => NoticeSpec {
            label: "Вступний залишок зарплати віднесено до місяця перед початком обліку",
            kind: NoticeKind::Info,
            condition: "У звіті є вступний залишок зарплати на рахунку 661",
            norm: NoticeNorm::law("Роз'яснення Держстату до форми № 3-борг", "розд. II п. 2, 3"),
            fix: Fix::Informational,
        },
        /// № 3-борг: a balance of 663 without an accrual document is left out.
        StatBorgOutsideUnknown = "payroll.stat_borg_outside_unknown" => NoticeSpec {
            label: "Залишок рахунку 663 без документа нарахування не включено",
            kind: NoticeKind::Info,
            condition: "На рахунку 663 є залишок без документа нарахування (вступний залишок, \
                        ручна операція)",
            norm: NoticeNorm::Program {
                reason: "Вид виплати залишку невідомий: програма не відносить його до заборгованості з оплати праці",
            },
            fix: Fix::Informational,
        },
    }
}
