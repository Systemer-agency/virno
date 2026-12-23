//! Notices of the personnel cards and the personnel policy (`hr.*`): the warnings on employee,
//! position and person cards (`Checks::notice` of the extensions) and on section 10 of the
//! accounting policy (`PolicyIssues::notice`).

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

engine::notices! {
    /// The notices of the personnel cards and of the personnel policy.
    pub enum HrCardNotice {
        /// The days of the right to the leave of ст. 16-2 or the Chornobyl leave are not the days
        /// of the law.
        EmployeeRightDaysNotLaw = "hr.employee_right_days_not_law" => NoticeSpec {
            label: "Дні права на відпустку не відповідають закону",
            kind: NoticeKind::Warning,
            condition: "У праві картки на відпустку за ст. 16-2 Закону «Про відпустки» чи на \
                        «чорнобильську» відпустку кількість днів не та, що встановлена законом на дату права",
            norm: NoticeNorm::law("Закон «Про відпустки»; Закон № 796-XII", "ст. 16-2 Закону «Про відпустки»; п. 22 ч. 1 ст. 20 Закону № 796-XII"),
            fix: Fix::field("employee", "vacationRights.days", "Перевірте дні права: залиште поле порожнім, щоб програма взяла дні закону"),
        },
        /// An annual additional vacation has more days than the legal maximum.
        EmployeeAdditionalRightOverMax = "hr.employee_additional_right_over_max" => NoticeSpec {
            label: "Право на щорічну додаткову відпустку понад межу закону",
            kind: NoticeKind::Warning,
            condition: "У праві картки на щорічну додаткову відпустку (ст. 7, 8 Закону «Про \
                        відпустки») днів більше, ніж найбільша тривалість, установлена законом",
            norm: NoticeNorm::law("Закон «Про відпустки»", "ст. 7, 8"),
            fix: Fix::field("employee", "vacationRights.days", "Більшу тривалість за колективним чи трудовим договором заведіть окремим правом «За колективним або трудовим договором»"),
        },
        /// The annual vacations of the card together above the maximum of ч. 3 ст. 10.
        EmployeeAnnualTotalOverMax = "hr.employee_annual_total_over_max" => NoticeSpec {
            label: "Загальна тривалість щорічних відпусток понад межу",
            kind: NoticeKind::Warning,
            condition: "Щорічна основна відпустка з чинними щорічними додатковими правами картки \
                        довша за найбільшу загальну тривалість ч. 3 ст. 10 Закону «Про відпустки»",
            norm: NoticeNorm::law("Закон «Про відпустки»", "ч. 3 ст. 10"),
            fix: Fix::catalog("employee", "Перевірте права на щорічні додаткові відпустки: понад закон — лише за колективним чи трудовим договором, окремим правом"),
        },
        /// The expense account of the card is not the typical account of its division.
        EmployeeAccountNotDivision = "hr.employee_account_not_division" => NoticeSpec {
            label: "Рахунок витрат не відповідає підрозділу",
            kind: NoticeKind::Warning,
            condition: "Рахунок витрат картки працівника інший, ніж типовий рахунок витрат його \
                        підрозділу",
            norm: NoticeNorm::Program {
                reason: "Зарплату працівника віднесуть на рахунок картки, а не підрозділу: розбіжність буває помилкою",
            },
            fix: Fix::field("employee", "expense", "Перевірте, куди відносити зарплату працівника"),
        },
        /// An employee hired by the date of the card alone after the start of accounting.
        EmployeeHiredByCardOnly = "hr.employee_hired_by_card_only" => NoticeSpec {
            label: "Працівника прийнято лише карткою",
            kind: NoticeKind::Warning,
            condition: "«Дата прийняття» картки не раніше за початок обліку в програмі, а наказу \
                        «Прийняття на роботу» немає",
            norm: NoticeNorm::Program {
                reason: "Без наказу немає повідомлення ДПС про прийняття (J3001005), наказу в кадровій історії й номера документа в Д5",
            },
            fix: Fix::document("hr.hire", "Оформіть «Прийняття на роботу» з датою початку роботи"),
        },
        /// A position named not by a professional title without the profession.
        PositionProfessionMissing = "hr.position_profession_missing" => NoticeSpec {
            label: "Посада без професії за класифікатором",
            kind: NoticeKind::Warning,
            condition: "У картці посади не вибрано професії, а назва посади — не професійна назва \
                        роботи (латинськими літерами)",
            norm: NoticeNorm::law("Порядок № 4", "розд. II, підрозд. 2, п. 5"),
            fix: Fix::field("position", "profession", "Оберіть професію за класифікатором ДК 003:2010"),
        },
        /// The day of the ВОД is far later than the date of the military registration.
        PersonVodDateLate = "hr.person_vod_date_late" => NoticeSpec {
            label: "Дата ВОД набагато пізніша за «Діє з»",
            kind: NoticeKind::Warning,
            condition: "Дата військово-облікового документа в рядку військового обліку пізніша за \
                        «Діє з» більше, ніж на проміжок, визначений у налаштуваннях",
            norm: NoticeNorm::Program {
                reason: "Така різниця дат — найчастіше помилка введення: дату ВОД звіряють з документом",
            },
            fix: Fix::field("person", "military.vodDate", "Перевірте дату ВОД"),
        },
        /// The summarized-accounting overtime rate is taken from the norm of the last month.
        SummarizedRateLastMonth = "hr.summarized_rate_last_month" => NoticeSpec {
            label: "Ставка надурочних за нормою останнього місяця",
            kind: NoticeKind::Warning,
            condition: "В обліковій політиці годинна ставка надурочних за підсумованого обліку — за \
                        нормою останнього місяця облікового періоду",
            norm: NoticeNorm::Reading,
            fix: Fix::policy("hr.summarizedRateMonth", "Перевірте, чи це передбачено колективним договором"),
        },
    }
}
