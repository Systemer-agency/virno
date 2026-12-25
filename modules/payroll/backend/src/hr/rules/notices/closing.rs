//! The notices of the personnel checks of the closing step `payroll.check`
//! (`hr::queries::diagnostics`, `hr::queries::military`).

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

const ORDER_1487: &str = "Порядок військового обліку, постанова КМУ від 30.12.2022 № 1487";

engine::notices! {
    /// Notices of the closing's personnel checks.
    pub enum HrClosingNotice {
        /// A position occupied above the staffing table at the end of the month.
        StaffOver = "hr.staff_over" => NoticeSpec {
            label: "Зайнято більше штатних одиниць",
            kind: NoticeKind::Warning,
            condition: "На кінець місяця посаду в підрозділі за наказами зайнято більше, ніж \
                        штатних одиниць у чинному штатному розписі",
            norm: NoticeNorm::Program {
                reason: "Штатний розпис і накази розходяться: зайнято більше одиниць, ніж затверджено",
            },
            fix: Fix::document(
                "hr.staff_schedule",
                "Змініть штатний розпис або оформіть переведення чи звільнення",
            ),
        },
        /// A shift or summarized schedule without a timesheet of the month.
        TimesheetMissing = "hr.timesheet_missing" => NoticeSpec {
            label: "Немає табеля за змінним чи підсумованим графіком",
            kind: NoticeKind::Warning,
            condition: "Працівник за трудовим договором працює в місяці за змінним, циклічним або \
                        підсумованим графіком, а проведеного табеля за місяць немає",
            norm: NoticeNorm::Program {
                reason: "Без табеля зарплату за змінним графіком пораховано за графіком, а не за відпрацьованим часом",
            },
            fix: Fix::document(
                "hr.time_sheet",
                "Заповніть і проведіть табель: без нього зарплата рахується за графіком",
            ),
        },
        /// A fixed-term contract expired while the employee keeps working.
        ContractExpiredWorking = "hr.contract_expired_working" => NoticeSpec {
            label: "Строковий договір закінчився, а працівник працює",
            kind: NoticeKind::Warning,
            condition: "Строк трудового договору закінчився до кінця місяця, а наступного дня \
                        працівник і далі працює, і звільнення на дату закінчення немає",
            norm: NoticeNorm::law("КЗпП", "ч. 1 ст. 39-1"),
            fix: Fix::document(
                "hr.dismissal",
                "Змініть вид договору на безстроковий або оформіть звільнення",
            ),
        },
        /// The probation ends within the horizon of the reminder.
        ProbationEnding = "hr.probation_ending" => NoticeSpec {
            label: "Випробування закінчується",
            kind: NoticeKind::Info,
            condition: "Кінець випробування працівника — від сьогодні до сьогодні плюс горизонт \
                        нагадування з налаштувань («Нагадувати про кінець випробування, днів наперед»)",
            norm: NoticeNorm::law("КЗпП", "ст. 26, 27"),
            fix: Fix::Informational,
        },
        /// The card gives the full sick pay, the tenure entered does not.
        SickPercentAboveTenure = "hr.sick_percent_above_tenure" => NoticeSpec {
            label: "Допомога 100 % не відповідає страховому стажу",
            kind: NoticeKind::Warning,
            condition: "У картці працівника 100 % допомоги по тимчасовій непрацездатності, а \
                        внесений страховий стаж на кінець місяця дає менше; пільгової категорії \
                        чи статусу резидента Дія Сіті за даними бази немає",
            norm: NoticeNorm::law("Закон № 1105-XIV", "ч. 1 ст. 17"),
            fix: Fix::field(
                "employee",
                "sickPayPercent",
                "Вкажіть відсоток за стажем, доповніть стаж у картці фізичної особи або виберіть підставу «Пільгова категорія»",
            ),
        },
        /// The card gives the full sick pay, and nothing in the base confirms it.
        SickPercentUnconfirmed = "hr.sick_percent_unconfirmed" => NoticeSpec {
            label: "Перевірте допомогу 100 % у картках",
            kind: NoticeKind::Info,
            condition: "У картці працівника 100 % допомоги по тимчасовій непрацездатності, а \
                        страхового стажу не внесено і підстави 100 % не вказано",
            norm: NoticeNorm::law("Закон № 1105-XIV", "ч. 1 ст. 17"),
            fix: Fix::field(
                "employee",
                "sickPayGround",
                "Звірте стаж із реєстром застрахованих осіб і вкажіть «Підстава 100 %» або інший відсоток",
            ),
        },
        /// A notice to the ТЦК has not been filed; after its term this is an error.
        TckNoticeOverdue = "hr.tck_notice_overdue" => NoticeSpec {
            label: "Не подано повідомлення до ТЦК",
            kind: NoticeKind::Warning,
            condition: "Для прийняття, звільнення чи зміни облікових даних військовозобов'язаного \
                        до кінця місяця немає проведеного повідомлення до ТЦК; після строку — \
                        помилка",
            norm: NoticeNorm::law(ORDER_1487, "п. 34"),
            fix: Fix::document(
                "hr.tck_notice",
                "Оформіть документ «Повідомлення до ТЦК» (п. 34 Порядку № 1487)",
            ),
        },
        /// A man of military registration age was hired without military registration data.
        MilitaryDataMissing = "hr.military_data_missing" => NoticeSpec {
            label: "Не заповнено дані військового обліку",
            kind: NoticeKind::Warning,
            condition: "Працівника, який за віком і статтю підлягає військовому обліку, прийнято, \
                        а в картці фізичної особи на дату прийняття немає даних військового обліку \
                        чи позначки «Не перебуває на військовому обліку»",
            norm: NoticeNorm::law(ORDER_1487, "абз. 2, 5 п. 34"),
            fix: Fix::catalog(
                "person",
                "Заповніть таблицю «Військовий облік» у картці фізичної особи, потім — документ «Повідомлення до ТЦК»",
            ),
        },
        /// The notice of a scheduled vacation was not given in time.
        VacationNoticeOverdue = "hr.vacation_notice_overdue" => NoticeSpec {
            label: "Не повідомлено про час відпустки",
            kind: NoticeKind::Info,
            condition: "За графіком відпусток строк повідомлення працівника про відпустку минув у \
                        місяці, відпустка ще не почалася, а дати повідомлення немає",
            norm: NoticeNorm::law("Закон «Про відпустки»", "ч. 11 ст. 10"),
            fix: Fix::Informational,
        },
        /// A disciplinary action of the month not announced under signature.
        DisciplinaryUnannounced = "hr.disciplinary_unannounced" => NoticeSpec {
            label: "Стягнення не оголошено працівникові",
            kind: NoticeKind::Info,
            condition: "Наказ про дисциплінарне стягнення датовано місяцем закриття, а дати \
                        оголошення працівникові під розписку немає",
            norm: NoticeNorm::law("КЗпП", "ст. 149"),
            fix: Fix::field(
                "hr.disciplinary_action",
                "announcedOn",
                "Внесіть у наказ дату, коли стягнення оголошено працівникові під розписку",
            ),
        },
        /// The annual reconciliation with the ТЦК is not done.
        TckReconciliationMissing = "hr.tck_reconciliation_missing" => NoticeSpec {
            label: "Не проведено звіряння військового обліку з ТЦК",
            kind: NoticeKind::Warning,
            condition: "Організація веде військовий облік, а проведеного звіряння з ТЦК за рік \
                        немає; після строку — помилка",
            norm: NoticeNorm::law(ORDER_1487, "абз. 13 п. 34, п. 45, 46"),
            fix: Fix::document(
                "hr.military_reconciliation",
                "Оформіть документ «Звіряння військового обліку» виду «Звіряння з ТЦК та СП»",
            ),
        },
        /// The salary of a reserved employee is below the threshold of the reservation.
        ReservationSalaryLow = "hr.reservation_salary_low" => NoticeSpec {
            label: "Зарплата заброньованого працівника нижча за поріг",
            kind: NoticeKind::Warning,
            condition: "Працівник заброньований у місяці, підприємство не звільнене від вимоги \
                        щодо зарплати, а його зарплата за місяць менша за поріг бронювання",
            norm: NoticeNorm::law("Порядок бронювання, постанова КМУ № 76", "абз. 3 п. 8"),
            fix: Fix::document(
                "hr.salary_change",
                "Перевірте оклад заброньованого працівника: зарплата нижча за поріг — підстава для анулювання бронювання",
            ),
        },
    }
}
