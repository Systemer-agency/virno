//! The notices of the personnel documents (`hr.*`): the warnings of their form and of their
//! posting (`DocChecks::notice`).

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

const ORDER_1487: &str = "Порядок військового обліку, постанова КМУ від 30.12.2022 № 1487";
const ORDER_76: &str = "Порядок бронювання, постанова КМУ № 76";

engine::notices! {
    /// The notices of the personnel documents.
    pub enum HrDocNotice {
        /// The employee reserved has no military registration as liable.
        ReservationNotLiable = "hr.reservation_not_liable" => NoticeSpec {
            label: "Бронюють працівника, який не є військовозобов'язаним",
            kind: NoticeKind::Warning,
            condition: "У картці фізичної особи працівника на дату бронювання немає запису \
                        військового обліку з категорією військовозобов'язаного",
            norm: NoticeNorm::Program {
                reason: "Відстрочку бронюванням надають військовозобов'язаним: без облікових даних у картці програма не перевірить бронювання",
            },
            fix: Fix::catalog(
                "person",
                "Заповніть таблицю «Військовий облік» картки фізичної особи",
            ),
        },
        /// The basis «45 days from the labour contract» before it was set.
        ReservationNewHireTermMissing = "hr.reservation_new_hire_term_missing" => NoticeSpec {
            label: "Строку відстрочки новоприйнятому на дату ще немає",
            kind: NoticeKind::Warning,
            condition: "Підстава строку — 45 днів з дня трудового договору, а на дату бронювання \
                        цього строку в нормі «Бронювання: строк відстрочки з дня укладення трудового договору» ще немає",
            norm: NoticeNorm::law(ORDER_76, "абз. 10 п. 3 (постанова КМУ № 1608)"),
            fix: Fix::field(
                "hr.reservation",
                "termBasis",
                "Оберіть іншу підставу строку відстрочки або перевірте дату бронювання",
            ),
        },
        /// A new hire's deferment is longer than its number of days from the labour contract.
        ReservationNewHireTermOver = "hr.reservation_new_hire_term_over" => NoticeSpec {
            label: "Відстрочка новоприйнятого довша за строк з дня трудового договору",
            kind: NoticeKind::Warning,
            condition: "Підстава строку — 45 днів з дня трудового договору, а «Відстрочка до» \
                        пізніша за дату початку роботи плюс ці дні",
            norm: NoticeNorm::law(
                "Порядок бронювання, постанова КМУ № 76; Закон № 3543-XII",
                "абз. 10 п. 3 Порядку; абз. 2 п. 4 ч. 1 ст. 25 Закону",
            ),
            fix: Fix::field("hr.reservation", "validTo", "Виправте дату «Відстрочка до» за витягом Дії"),
        },
        /// A new hire's 45-day deferment is used a second time in the calendar year.
        ReservationNewHireOnceAYear = "hr.reservation_new_hire_once_a_year" => NoticeSpec {
            label: "Бронювання новоприйнятого вдруге за рік",
            kind: NoticeKind::Warning,
            condition: "Підстава строку — 45 днів з дня трудового договору, а в тому самому \
                        календарному році працівника вже бронювали з цією підставою іншим документом",
            norm: NoticeNorm::law("Закон № 3543-XII", "абз. 2 п. 4 ч. 1 ст. 25"),
            fix: Fix::field(
                "hr.reservation",
                "termBasis",
                "Оберіть іншу підставу строку відстрочки: на 45 днів бронюють не більше одного разу на рік",
            ),
        },
        /// The deferment of an employee of an enterprise critical for the Armed Forces is longer
        /// than its contract.
        ReservationTermContract = "hr.reservation_term_contract" => NoticeSpec {
            label: "Відстрочка довша за контракт на поставку для ЗСУ",
            kind: NoticeKind::Warning,
            condition: "Рішення про критичність — для потреб ЗСУ, строк відстрочки за нормою — \
                        до кінця контракту, а «Відстрочка до» пізніша за дату контракту в рішенні",
            norm: NoticeNorm::law(ORDER_76, "абз. 7 п. 3"),
            fix: Fix::field("hr.reservation", "validTo", "Виправте дату «Відстрочка до» за витягом Дії"),
        },
        /// The deferment is longer than the maximum of months from the date of the reservation.
        ReservationTermMax = "hr.reservation_term_max" => NoticeSpec {
            label: "Відстрочка довша за найбільший строк бронювання",
            kind: NoticeKind::Warning,
            condition: "«Відстрочка до» пізніша за дату бронювання плюс найбільшу кількість \
                        місяців норми «Бронювання: межа строку відстрочки підприємства, критично важливого для потреб ЗСУ» на цю дату",
            norm: NoticeNorm::law(ORDER_76, "абз. 8 п. 3"),
            fix: Fix::field("hr.reservation", "validTo", "Виправте дату «Відстрочка до» за витягом Дії"),
        },
        /// The deferment is longer than the decision on the criticality.
        ReservationTermOverDecision = "hr.reservation_term_over_decision" => NoticeSpec {
            label: "Відстрочка довша за строк дії рішення про критичність",
            kind: NoticeKind::Warning,
            condition: "«Відстрочка до» пізніша за дату «Діє до» рішення про критичність \
                        підприємства",
            norm: NoticeNorm::Program {
                reason: "Відстрочка тримається на рішенні про критичність: після закінчення його строку бронювання треба переглянути",
            },
            fix: Fix::field("hr.reservation", "validTo", "Перевірте дату «Відстрочка до» і строк дії рішення про критичність"),
        },
        /// A later staffing table cuts the term of this one.
        StaffScheduleSuperseded = "hr.staff_schedule_superseded" => NoticeSpec {
            label: "Штатний розпис діятиме до пізнішого",
            kind: NoticeKind::Warning,
            condition: "Є інший проведений штатний розпис з пізнішою датою введення",
            norm: NoticeNorm::Program {
                reason: "Штатний розпис діє цілим до дня перед наступним: розпис, внесений між двома, діятиме недовго",
            },
            fix: Fix::field(
                "hr.staff_schedule",
                "effectiveDate",
                "Перевірте дату введення: розпис діятиме до дня перед пізнішим",
            ),
        },
        /// The new staffing table has fewer units than the orders occupy.
        StaffScheduleUnitsOccupied = "hr.staff_schedule_units_occupied" => NoticeSpec {
            label: "Штатних одиниць менше, ніж зайнято",
            kind: NoticeKind::Warning,
            condition: "У рядку штатного розпису одиниць менше, ніж на дату введення зайнято \
                        посаду в підрозділі за наказами",
            norm: NoticeNorm::law("КЗпП", "ч. 1 ст. 49-2"),
            fix: Fix::document(
                "hr.transfer",
                "Оформіть переведення або звільнення з попередженням працівника за два місяці",
            ),
        },
        /// A suspension on the initiative of one party reaches the limit on days.
        SuspensionUnilateralLimit = "hr.suspension_unilateral_limit" => NoticeSpec {
            label: "Призупинення з ініціативи однієї сторони понад граничну кількість днів",
            kind: NoticeKind::Warning,
            condition: "Призупинення з ініціативи однієї сторони під час воєнного стану разом з \
                        попередніми наказами перевищує граничну кількість календарних днів, а \
                        позначки «Продовжено за згодою сторін» немає",
            norm: NoticeNorm::law("Закон № 2136-IX", "абз. 3 ч. 1, абз. 2 ч. 2 ст. 13"),
            fix: Fix::field(
                "hr.suspension",
                "agreementExtended",
                "Щоб призупинити довше, позначте «Продовжено за згодою сторін» і зазначте документ угоди",
            ),
        },
        /// No part of the scheduled annual vacation reaches the minimum.
        VacationScheduleMainPart = "hr.vacation_schedule_main_part" => NoticeSpec {
            label: "Жодна частина щорічної відпустки не досягає мінімуму",
            kind: NoticeKind::Warning,
            condition: "Щорічну відпустку працівника в графіку поділено на частини, і жодна з них \
                        не досягає мінімальної безперервної частини на 1 січня року графіка",
            norm: NoticeNorm::law("Закон «Про відпустки»", "ч. 1 ст. 12"),
            fix: Fix::field(
                "hr.vacation_schedule",
                "rows.days",
                "Заплануйте одну з частин щорічної відпустки не коротшою за мінімальну",
            ),
        },
        /// A bonus for a month whose payroll is already posted.
        IncentivePayrollPosted = "hr.incentive_payroll_posted" => NoticeSpec {
            label: "Премія за місяць, зарплату якого вже проведено",
            kind: NoticeKind::Warning,
            condition: "Рядок премії наказу про заохочення має період виплати, за який документ \
                        «Нарахування зарплати» вже проведено",
            norm: NoticeNorm::Program {
                reason: "Премія потрапляє в нарахування зарплати лише під час його заповнення: проведене нарахування її не містить",
            },
            fix: Fix::method(
                "payroll.payrollAccrual.fill",
                "Заповніть нарахування зарплати місяця премії ще раз і проведіть його повторно",
            ),
        },
        /// An allowance of a month whose payroll is already posted.
        AllowancePayrollPosted = "hr.allowance_payroll_posted" => NoticeSpec {
            label: "Доплата за місяць, зарплату якого вже проведено",
            kind: NoticeKind::Warning,
            condition: "Рядок наказу про доплату діє з місяця, за який документ «Нарахування \
                        зарплати» вже проведено",
            norm: NoticeNorm::Program {
                reason: "Доплату минулого місяця нараховує наступна відомість з місяцем дії в минулому",
            },
            fix: Fix::method(
                "payroll.payrollAccrual.fill",
                "Заповніть нарахування зарплати наступного місяця: воно додасть різницю за минулі місяці",
            ),
        },
        /// The notice to the ТЦК is sent after its term.
        TckNoticeLate = "hr.tck_notice_late" => NoticeSpec {
            label: "Повідомлення до ТЦК із запізненням",
            kind: NoticeKind::Warning,
            condition: "Дата надсилання повідомлення до ТЦК пізніша за строк повідомлення про \
                        наказ або зміну облікових даних рядка",
            norm: NoticeNorm::law(ORDER_1487, "п. 34"),
            fix: Fix::field(
                "hr.tck_notice",
                "sentOn",
                "Перевірте дату надсилання: повідомлення подано пізніше строку",
            ),
        },
        /// A disciplinary action order without the date of its announcement.
        DisciplinaryAnnouncementMissing = "hr.disciplinary_announcement_missing" => NoticeSpec {
            label: "Не внесено дату оголошення стягнення",
            kind: NoticeKind::Warning,
            condition: "У наказі про дисциплінарне стягнення немає дати, коли працівника \
                        ознайомлено з ним під розписку",
            norm: NoticeNorm::law("КЗпП", "ст. 149"),
            fix: Fix::field(
                "hr.disciplinary_action",
                "announcedOn",
                "Ознайомте працівника з наказом під розписку і внесіть дату",
            ),
        },
        /// The rest between two shifts is less than twice the shift before.
        ShiftRestBetween = "hr.shift_rest_between" => NoticeSpec {
            label: "Відпочинок між змінами коротший за норму",
            kind: NoticeKind::Warning,
            condition: "Перерва між кінцем зміни працівника і початком наступної менша за \
                        тривалість попередньої зміни, помножену на кратність норми «Перерва між \
                        змінами»",
            norm: NoticeNorm::law("КЗпП", "ч. 1 ст. 59"),
            fix: Fix::field(
                "hr.shift_roster",
                "cells.start",
                "Перенесіть початок наступної зміни",
            ),
        },
        /// The longest uninterrupted rest of a week is less than the norm.
        ShiftWeeklyRest = "hr.shift_weekly_rest" => NoticeSpec {
            label: "Щотижневий безперервний відпочинок коротший за норму",
            kind: NoticeKind::Warning,
            condition: "Найдовший безперервний відпочинок працівника за календарний тиждень графіка \
                        змінності менший за норму тижневого відпочинку на дату тижня",
            norm: NoticeNorm::law("КЗпП; Закон № 2136-IX", "ст. 70 КЗпП; ч. 5 ст. 6 Закону № 2136-IX"),
            fix: Fix::field(
                "hr.shift_roster",
                "cells.start",
                "Перенесіть зміни тижня так, щоб безперервний відпочинок досяг норми",
            ),
        },
        /// The new salary is below the minimum wage.
        SalaryBelowMinWage = "hr.salary_below_min_wage" => NoticeSpec {
            label: "Оклад менший за мінімальну заробітну плату",
            kind: NoticeKind::Warning,
            condition: "Новий оклад рядка, помножений на ставку, менший за мінімальну заробітну \
                        плату на дату зміни, помножену на ставку не більшу за повну",
            norm: NoticeNorm::law("Закон «Про оплату праці»", "ст. 3¹"),
            fix: Fix::field(
                "hr.salary_change",
                "rows.newSalary",
                "Перевірте оклад: різницю до мінімальної заробітної плати нарахує розрахунок зарплати",
            ),
        },
        /// A salary change row leaves both the salary and the rate unchanged.
        SalaryChangeUnchanged = "hr.salary_change_unchanged" => NoticeSpec {
            label: "Умови оплати праці не змінюються",
            kind: NoticeKind::Warning,
            condition: "Новий оклад рядка дорівнює чинному, а нову ставку не вказано",
            norm: NoticeNorm::Program {
                reason: "Наказ про зміну окладу без зміни нічого не змінює: рядок, імовірно, зайвий",
            },
            fix: Fix::field(
                "hr.salary_change",
                "rows.newSalary",
                "Вкажіть новий оклад або видаліть рядок",
            ),
        },
        /// The salary falls and the notice of the employee is not dated.
        SalaryWorseNoticeMissing = "hr.salary_worse_notice_missing" => NoticeSpec {
            label: "Не зазначено дату повідомлення про погіршення оплати",
            kind: NoticeKind::Warning,
            condition: "Оклад з урахуванням ставки зменшується, норма «Повідомлення про зміну \
                        істотних умов праці» на дату зміни вимагає повідомлення, а дати \
                        повідомлення в наказі немає",
            norm: NoticeNorm::law(
                "КЗпП; Закон № 2136-IX",
                "ст. 103, ч. 3 ст. 32 КЗпП; ч. 2 ст. 3 Закону № 2136-IX",
            ),
            fix: Fix::field(
                "hr.salary_change",
                "noticeDate",
                "Зазначте дату, коли працівника повідомлено про зміну умов оплати праці",
            ),
        },
        /// The employee was notified later than the norm allows.
        SalaryWorseNoticeLate = "hr.salary_worse_notice_late" => NoticeSpec {
            label: "Про погіршення оплати повідомлено пізно",
            kind: NoticeKind::Warning,
            condition: "Оклад з урахуванням ставки зменшується, а дата повідомлення працівника \
                        пізніша за строк норми «Повідомлення про зміну істотних умов праці»: \
                        день запровадження під час воєнного стану, два місяці до нього — поза ним",
            norm: NoticeNorm::law(
                "КЗпП; Закон № 2136-IX",
                "ст. 103, ч. 3 ст. 32 КЗпП; ч. 2 ст. 3 Закону № 2136-IX",
            ),
            fix: Fix::field(
                "hr.salary_change",
                "effectiveDate",
                "Перенесіть дату «Діє з» так, щоб повідомлення встигло в строк",
            ),
        },
        /// The salary falls from a date before the order.
        SalaryWorseBackdated = "hr.salary_worse_backdated" => NoticeSpec {
            label: "Зменшення окладу заднім числом",
            kind: NoticeKind::Warning,
            condition: "Оклад з урахуванням ставки зменшується з дати «Діє з», ранішої за дату \
                        наказу",
            norm: NoticeNorm::Program {
                reason: "Умови оплати вже відпрацьованого часу не погіршують заднім числом: дата «Діє з», імовірно, хибна",
            },
            fix: Fix::field("hr.salary_change", "effectiveDate", "Перевірте дату «Діє з»"),
        },
        /// A temporary transfer without the consent longer than the month of peacetime.
        TransferTempMonth = "hr.transfer_temp_month" => NoticeSpec {
            label: "Тимчасове переведення без згоди понад місяць",
            kind: NoticeKind::Warning,
            condition: "Тимчасове переведення без згоди працівника поза дією ч. 1 ст. 3 Закону \
                        № 2136-IX триває до дати, не ранішої за дату початку плюс найбільшу \
                        кількість місяців норми",
            norm: NoticeNorm::law("КЗпП", "ч. 2 ст. 33"),
            fix: Fix::field("hr.transfer", "endDate", "Скоротіть строк переведення або позначте згоду працівника"),
        },
        /// A transfer without the consent under martial law.
        TransferMartialNoConsent = "hr.transfer_martial_no_consent" => NoticeSpec {
            label: "Переведення без згоди під час воєнного стану",
            kind: NoticeKind::Warning,
            condition: "Переведення чи тимчасове переведення без згоди працівника під час дії \
                        ч. 1 ст. 3 Закону № 2136-IX",
            norm: NoticeNorm::law("Закон № 2136-IX", "ч. 1 ст. 3"),
            fix: Fix::field("hr.transfer", "consent", "Позначте згоду працівника, якщо переведення не для відвернення наслідків бойових дій"),
        },
        /// The notice of a change in essential working conditions is late or missing.
        TransferConditionsNotice = "hr.transfer_conditions_notice" => NoticeSpec {
            label: "Про зміну істотних умов праці не повідомлено вчасно",
            kind: NoticeKind::Warning,
            condition: "Зміна істотних умов праці, а дати повідомлення немає або вона пізніша за \
                        строк: два місяці до запровадження, під час воєнного стану з 19.07.2022 — \
                        день запровадження",
            norm: NoticeNorm::law("КЗпП; Закон № 2136-IX", "ч. 3 ст. 32 КЗпП; ч. 2 ст. 3 Закону № 2136-IX"),
            fix: Fix::field("hr.transfer", "noticeDate", "Зазначте дату повідомлення працівника або перенесіть дату зміни"),
        },
        /// A transfer to another work without the consent in peacetime.
        TransferNoConsent = "hr.transfer_no_consent" => NoticeSpec {
            label: "Переведення без згоди працівника",
            kind: NoticeKind::Warning,
            condition: "Переведення на іншу роботу без позначки згоди працівника поза дією ч. 1 \
                        ст. 3 Закону № 2136-IX",
            norm: NoticeNorm::law("КЗпП", "ч. 1 ст. 32"),
            fix: Fix::field("hr.transfer", "consent", "Позначте згоду працівника"),
        },
        /// The control of the staffing table of a hire or a transfer, by the policy «warn».
        StaffControl = "hr.staff_control" => NoticeSpec {
            label: "Посада не вміщується в штатний розпис",
            kind: NoticeKind::Warning,
            condition: "Облікова політика попереджає про контроль штатного розпису, а на дату \
                        прийняття чи переведення посади немає в розписі підрозділу, підрозділ не \
                        вказано або вільних ставок менше, ніж приймається",
            norm: NoticeNorm::Program {
                reason: "Контроль штатного розпису за обліковою політикою: накази не мають виходити за затверджені штатні одиниці",
            },
            fix: Fix::document(
                "hr.staff_schedule",
                "Змініть штатний розпис або виберіть іншу посаду чи підрозділ",
            ),
        },
        /// A probation on a hire of a category of ст. 26 КЗпП.
        ProbationNotAllowed = "hr.probation_not_allowed" => NoticeSpec {
            label: "Випробування не встановлюється",
            kind: NoticeKind::Warning,
            condition: "У наказі про прийняття встановлено випробування, а працівник за карткою \
                        чи видом договору — з категорій, яким його не встановлюють, і ч. 2 ст. 2 \
                        Закону № 2136-IX на дату прийняття не діє",
            norm: NoticeNorm::law("КЗпП", "ст. 26"),
            fix: Fix::field("hr.hire", "probationMonths", "Приберіть випробування"),
        },
        /// A probation above the general maximum, up to that with the trade union.
        ProbationUnion = "hr.probation_union" => NoticeSpec {
            label: "Випробування понад загальний строк",
            kind: NoticeKind::Warning,
            condition: "Строк випробування більший за загальний найбільший, але не більший за \
                        строк за погодженням з профспілкою",
            norm: NoticeNorm::law("КЗпП", "ч. 1 ст. 27"),
            fix: Fix::field("hr.hire", "probationMonths", "Перевірте строк випробування: понад загальний — лише за погодженням з профспілкою"),
        },
        /// A worker's probation is longer than the maximum for workers.
        ProbationWorkers = "hr.probation_workers" => NoticeSpec {
            label: "Випробування робітника понад строк",
            kind: NoticeKind::Warning,
            condition: "Посада — робітнича професія, а строк випробування більший за найбільший \
                        для робітників",
            norm: NoticeNorm::law("КЗпП", "ч. 2 ст. 27"),
            fix: Fix::field("hr.hire", "probationMonths", "Скоротіть строк випробування робітника"),
        },
        /// The e-ВОД is older than the norm before the start.
        VodTooOld = "hr.vod_too_old" => NoticeSpec {
            label: "Військово-обліковий документ сформовано завчасно",
            kind: NoticeKind::Warning,
            condition: "Дата перевірки е-ВОД раніша за день прийняття мінус найбільший вік \
                        документа за нормою або пізніша за день прийняття",
            norm: NoticeNorm::law(ORDER_1487, "п. 34"),
            fix: Fix::field("hr.hire", "vodCheckedDate", "Сформуйте е-ВОД не раніше строку перед днем прийняття і внесіть дату"),
        },
        /// The substitute of an absent employee is hired without a fixed-term contract.
        ReplacementFixedTerm = "hr.replacement_fixed_term" => NoticeSpec {
            label: "На час відсутності — не строковий договір",
            kind: NoticeKind::Warning,
            condition: "У наказі про прийняття зазначено працівника, якого заміщують, а вид \
                        договору — без дати закінчення",
            norm: NoticeNorm::law("КЗпП", "ст. 23"),
            fix: Fix::field("hr.hire", "contractKind", "Оберіть вид договору «Строковий»"),
        },
        /// The hired person has no notice of the processing of their personal data.
        PersonalDataNoticeMissing = "hr.personal_data_notice_missing" => NoticeSpec {
            label: "Немає повідомлення про обробку персональних даних",
            kind: NoticeKind::Warning,
            condition: "У картці фізичної особи працівника немає рядка повідомлення про обробку \
                        персональних даних з датою не пізніше дня прийняття",
            norm: NoticeNorm::law("Закон № 2297-VI", "ст. 12"),
            fix: Fix::catalog("person", "Додайте рядок у таблицю «Персональні дані» картки фізичної особи"),
        },
        /// The employee replaced has no long absence on the start date.
        ReplacedNotAbsent = "hr.replaced_not_absent" => NoticeSpec {
            label: "Заміщуваний працівник не відсутній",
            kind: NoticeKind::Warning,
            condition: "Працівник, якого заміщують, на день прийняття не має тривалої відсутності: \
                        декрету, відпустки для догляду за дитиною, призупинення, мобілізації",
            norm: NoticeNorm::law("КЗпП", "ст. 23"),
            fix: Fix::field("hr.hire", "replacesEmployee", "Перевірте, кого заміщує працівник"),
        },
        /// The fractional balance of the vacation days rounded by the policy on a dismissal.
        DismissalDaysRounded = "hr.dismissal_days_rounded" => NoticeSpec {
            label: "Залишок днів відпустки округлено за обліковою політикою",
            kind: NoticeKind::Warning,
            condition: "Залишок невикористаних днів відпустки працівника дробовий, а до компенсації \
                        при звільненні запропоновано ціле число днів за правилом округлення \
                        облікової політики",
            norm: NoticeNorm::Program {
                reason: "Компенсація рахується за цілими днями: бухгалтер бачить, як облікова політика округлила залишок",
            },
            fix: Fix::policy("hr.vacationDaysRounding", "Перевірте правило округлення днів відпустки в обліковій політиці"),
        },
        /// Sums accrued earlier are unpaid on the day of the dismissal.
        DismissalOwedUnpaid = "hr.dismissal_owed_unpaid" => NoticeSpec {
            label: "При звільненні не виплачено нараховане раніше",
            kind: NoticeKind::Warning,
            condition: "На день звільнення за працівником є невиплачені суми, нараховані раніше \
                        (рахунки 661, 663)",
            norm: NoticeNorm::law("КЗпП", "ст. 116"),
            fix: Fix::document("payroll.salary_payment", "Включіть ці суми у виплату разом з остаточним розрахунком у день звільнення"),
        },
        /// A conscript whose place of work is kept is dismissed.
        DismissalConscriptGuarantee = "hr.dismissal_conscript_guarantee" => NoticeSpec {
            label: "За призваним зберігається місце роботи",
            kind: NoticeKind::Warning,
            condition: "Працівника звільняють у зв'язку з призовом на військову службу під час \
                        особливого періоду",
            norm: NoticeNorm::law("КЗпП", "ч. 3 ст. 119"),
            fix: Fix::field("hr.dismissal", "basisCode", "Перевірте підставу: звільнення можливе, лише якщо гарантія ч. 3 ст. 119 КЗпП на працівника не поширюється"),
        },
        /// The ground of the dismissal carries severance pay.
        DismissalSeverancePay = "hr.dismissal_severance_pay" => NoticeSpec {
            label: "Вихідна допомога за підставою звільнення",
            kind: NoticeKind::Warning,
            condition: "Підстава звільнення передбачає вихідну допомогу",
            norm: NoticeNorm::law("КЗпП", "ст. 44"),
            fix: Fix::field("hr.dismissal", "severanceMonths", "Перевірте кількість місяців вихідної допомоги"),
        },
        /// A dismissal on a disciplinary basis without the order of the action.
        DismissalDisciplinaryActionMissing = "hr.dismissal_disciplinary_action_missing" => NoticeSpec {
            label: "Звільнення за дисциплінарною підставою без наказу про стягнення",
            kind: NoticeKind::Warning,
            condition: "Підстава звільнення — дисциплінарне стягнення (п. 3, 4, 7, 8 ч. 1 ст. 40 \
                        КЗпП), а посилання на «Дисциплінарне стягнення» немає",
            norm: NoticeNorm::law("КЗпП", "ст. 147–149"),
            fix: Fix::document("hr.disciplinary_action", "Оформіть «Дисциплінарне стягнення» (пояснення, строки ст. 148, 149 КЗпП) і введіть звільнення на його підставі"),
        },
        /// A dismissal of п. 3 ч. 1 ст. 40 КЗпП without a disciplinary action in force.
        DismissalNoEarlierAction = "hr.dismissal_no_earlier_action" => NoticeSpec {
            label: "Звільнення за п. 3 ст. 40 без чинного стягнення",
            kind: NoticeKind::Warning,
            condition: "Підстава звільнення — п. 3 ч. 1 ст. 40 КЗпП, а на дату звільнення до \
                        працівника не застосовано жодного чинного дисциплінарного стягнення, крім \
                        самого звільнення",
            norm: NoticeNorm::law("КЗпП", "п. 3 ч. 1 ст. 40"),
            fix: Fix::field("hr.dismissal", "basisCode", "Перевірте підставу звільнення: за п. 3 ч. 1 ст. 40 звільняють, лише якщо раніше застосовувалися заходи дисциплінарного стягнення"),
        },
        /// A protected employee dismissed on the liquidation: only with the employment.
        DismissalLiquidationEmployment = "hr.dismissal_liquidation_employment" => NoticeSpec {
            label: "Ліквідація: звільнення захищеного працівника з працевлаштуванням",
            kind: NoticeKind::Warning,
            condition: "Підстава — повна ліквідація (п. 1 ч. 1 ст. 40 КЗпП), а працівник має \
                        гарантію ч. 3 ст. 184 КЗпП (вагітна, мати дитини до трьох років тощо)",
            norm: NoticeNorm::law("КЗпП", "ч. 3 ст. 184"),
            fix: Fix::field("hr.dismissal", "dismissalDate", "Звільнення допускається лише з обов'язковим працевлаштуванням — оформіть його"),
        },
        /// The compensation of the annual additional vacation by the largest of several grounds.
        DismissalAdditionalGroundChosen = "hr.dismissal_additional_ground_chosen" => NoticeSpec {
            label: "Компенсація додаткової відпустки за найбільшою підставою",
            kind: NoticeKind::Warning,
            condition: "Працівник має невикористану щорічну додаткову відпустку за кількома \
                        альтернативними підставами: компенсацію пораховано за найбільшою",
            norm: NoticeNorm::Reading,
            fix: Fix::field("hr.dismissal", "unusedVacationDays", "Якщо працівник обрав іншу підставу, виправте дні компенсації"),
        },
        /// The leave of ст. 16-2 is not compensated on a dismissal.
        DismissalVeteranLeaveNotCompensated = "hr.dismissal_veteran_leave_not_compensated" => NoticeSpec {
            label: "Відпустка ст. 16-2 при звільненні не компенсується",
            kind: NoticeKind::Warning,
            condition: "На дату звільнення працівник має невикористані дні відпустки за ст. 16-2 \
                        Закону «Про відпустки» календарного року",
            norm: NoticeNorm::Reading,
            fix: Fix::document("hr.vacation", "Працівник може використати відпустку до звільнення"),
        },
        /// Fewer days compensated on a dismissal than the balance of the vacation.
        DismissalFewerCompensationDays = "hr.dismissal_fewer_compensation_days" => NoticeSpec {
            label: "Компенсація менше днів, ніж залишок відпустки",
            kind: NoticeKind::Warning,
            condition: "Днів компенсації в документі звільнення менше, ніж невикористаних днів \
                        відпустки за залишком",
            norm: NoticeNorm::law("КЗпП; Закон «Про відпустки»", "ст. 83 КЗпП; ст. 24 Закону «Про відпустки»"),
            fix: Fix::field("hr.dismissal", "unusedVacationDays", "Перевірте залишок або кількість днів компенсації"),
        },
        /// A vacation of a person under a civil-law or a gig contract.
        VacationOfContractor = "hr.vacation_of_contractor" => NoticeSpec {
            label: "Відпустка особі без трудового договору",
            kind: NoticeKind::Warning,
            condition: "Вид зайнятості в картці — договір ЦПХ або гіг-контракт. Новий документ не \
                        проводиться, раніше проведений можна провести ще раз",
            norm: NoticeNorm::law("Закон «Про відпустки»; КЗпП; Закон № 1667-IX", "ст. 2 Закону «Про відпустки»; ч. 4 ст. 3 КЗпП; ч. 4 ст. 21 Закону № 1667-IX"),
            fix: Fix::field("hr.vacation", "employee", "Оформіть «Акт виконаних робіт»: винагороду за договором ЦПХ або оплату щорічної перерви гіг-спеціаліста"),
        },
        /// A vacation of the employees with children without the ground of ст. 19.
        VacationChildrenRightMissing = "hr.vacation_children_right_missing" => NoticeSpec {
            label: "Немає підстави для відпустки працівникам, які мають дітей",
            kind: NoticeKind::Warning,
            condition: "Вид відпустки — працівникам, які мають дітей, а в картці фізичної особи немає \
                        підстави ст. 19 Закону «Про відпустки» і в картці працівника немає такого права",
            norm: NoticeNorm::law("Закон «Про відпустки»", "ст. 19"),
            fix: Fix::catalog("person", "Внесіть у картку фізичної особи дітей чи іншу підставу ст. 19 або право в картку працівника"),
        },
        /// An annual additional vacation without the right in the card.
        VacationAdditionalRightMissing = "hr.vacation_additional_right_missing" => NoticeSpec {
            label: "Немає права на щорічну додаткову відпустку",
            kind: NoticeKind::Warning,
            condition: "Вид відпустки — щорічна додаткова, а в картці працівника немає права на неї \
                        (ст. 7, 8 Закону «Про відпустки»)",
            norm: NoticeNorm::law("Закон «Про відпустки»", "ст. 7, 8"),
            fix: Fix::catalog("employee", "Додайте право в таблицю «Права на щорічні додаткові відпустки» картки працівника"),
        },
        /// The ground of an additional vacation is not among the rights on the card.
        VacationAdditionalGroundMissing = "hr.vacation_additional_ground_missing" => NoticeSpec {
            label: "Підстави додаткової відпустки немає серед прав картки",
            kind: NoticeKind::Warning,
            condition: "Підстави щорічної додаткової відпустки, обраної в документі, немає серед прав \
                        картки працівника, чинних на дату початку відпустки",
            norm: NoticeNorm::law("Закон «Про відпустки»", "ч. 1 ст. 10"),
            fix: Fix::field("hr.vacation", "additionalGround", "Додайте право в картку працівника або оберіть іншу підставу"),
        },
        /// An additional vacation on a different ground in the same working year.
        VacationAdditionalOneGround = "hr.vacation_additional_one_ground" => NoticeSpec {
            label: "Додаткова відпустка за іншою підставою в тому самому робочому році",
            kind: NoticeKind::Warning,
            condition: "За робочий рік уже надано щорічну додаткову відпустку за іншою \
                        альтернативною підставою",
            norm: NoticeNorm::Reading,
            fix: Fix::field("hr.vacation", "additionalGround", "Перевірте підставу: працівник обирає одну з альтернативних підстав"),
        },
        /// An unpaid vacation by agreement above the days of a calendar year.
        VacationUnpaidAgreementOverLimit = "hr.vacation_unpaid_agreement_over_limit" => NoticeSpec {
            label: "Відпустка без збереження заробітної плати за згодою сторін понад межу року",
            kind: NoticeKind::Warning,
            condition: "Днів відпустки без збереження заробітної плати за згодою сторін у календарному \
                        році з цим документом більше за межу закону",
            norm: NoticeNorm::law("Закон «Про відпустки»", "ч. 1 ст. 26"),
            fix: Fix::field("hr.vacation", "vacationKind", "Зменште дні або під час воєнного стану оберіть вид «Без збереження заробітної плати на прохання працівника під час воєнного стану»"),
        },
        /// An unpaid vacation of ч. 4 ст. 12 Закону № 2136-IX before the ground existed.
        VacationUnpaidIdpNotInForce = "hr.vacation_unpaid_idp_not_in_force" => NoticeSpec {
            label: "Підстава відпустки працівнику за кордоном чи ВПО ще не діє",
            kind: NoticeKind::Warning,
            condition: "Вид відпустки — без збереження заробітної плати працівнику, який виїхав за \
                        кордон або має статус ВПО, а на дату початку норми ще немає",
            norm: NoticeNorm::law("Закон № 2136-IX", "ч. 4 ст. 12"),
            fix: Fix::field("hr.vacation", "vacationKind", "Оберіть інший вид відпустки"),
        },
        /// An unpaid vacation of ч. 4 ст. 12 Закону № 2136-IX above its days.
        VacationUnpaidIdpOverLimit = "hr.vacation_unpaid_idp_over_limit" => NoticeSpec {
            label: "Відпустка працівнику за кордоном чи ВПО понад межу днів",
            kind: NoticeKind::Warning,
            condition: "Днів відпустки без збереження заробітної плати працівнику, який виїхав за \
                        кордон або має статус ВПО, разом з попередніми більше за межу закону",
            norm: NoticeNorm::law("Закон № 2136-IX", "ч. 4 ст. 12"),
            fix: Fix::field("hr.vacation", "endDate", "Перевірте дату закінчення відпустки"),
        },
        /// A vacation for the first working year before six months of work.
        VacationFirstYearBeforeSixMonths = "hr.vacation_first_year_before_six_months" => NoticeSpec {
            label: "Відпустка за перший робочий рік до спливу шести місяців",
            kind: NoticeKind::Warning,
            condition: "Щорічна відпустка за перший робочий рік починається до спливу шести місяців \
                        безперервної роботи",
            norm: NoticeNorm::law("Закон «Про відпустки»", "ч. 1, 5 ст. 10"),
            fix: Fix::field("hr.vacation", "startDate", "Перевірте, чи працівник належить до категорій ч. 5 ст. 10 або чи є згода сторін"),
        },
        /// A vacation beyond what is due proportionally to the time worked.
        VacationInAdvance = "hr.vacation_in_advance" => NoticeSpec {
            label: "Відпустку надано авансом",
            kind: NoticeKind::Warning,
            condition: "Днів щорічної відпустки з цим документом більше, ніж належить пропорційно \
                        відпрацьованому часу на дату початку",
            norm: NoticeNorm::law("КЗпП", "ст. 127"),
            fix: Fix::field("hr.vacation", "endDate", "Перевірте дні відпустки: у разі звільнення до кінця робочого року за дні, надані авансом, можливе утримання"),
        },
        /// Відпустку при народженні дитини вже надано іншій особі.
        VacationBirthAlreadyGranted = "hr.vacation_birth_already_granted" => NoticeSpec {
            label: "Відпустку при народженні дитини вже надано іншій особі",
            kind: NoticeKind::Warning,
            condition: "Проведено відпустку при народженні дитини іншому працівникові з тією самою датою народження дитини",
            norm: NoticeNorm::law("Закон «Про відпустки»", "ч. 2 ст. 19-1"),
            fix: Fix::field("hr.vacation", "childBirthDate", "Переконайтеся, що це інша дитина: відпустку надають лише одній з осіб"),
        },
        /// Заява на відпустку у зв'язку з усиновленням пізніше трьох місяців.
        VacationAdoptionRequestLate = "hr.vacation_adoption_request_late" => NoticeSpec {
            label: "Заява на відпустку у зв'язку з усиновленням пізніше трьох місяців",
            kind: NoticeKind::Warning,
            condition: "Наказ про відпустку у зв'язку з усиновленням датовано пізніше трьох місяців з дня набрання законної сили рішенням суду",
            norm: NoticeNorm::law("Закон «Про відпустки»", "ч. 2 ст. 18-1"),
            fix: Fix::field("hr.vacation", "adoptionDecisionDate", "Переконайтеся, що заяву подано в межах трьох місяців від рішення суду"),
        },
        /// Немає права на відпустку за ст. 16-2.
        VacationVeteranRightMissing = "hr.vacation_veteran_right_missing" => NoticeSpec {
            label: "Немає права на відпустку за ст. 16-2",
            kind: NoticeKind::Warning,
            condition: "Вид відпустки — за ст. 16-2 Закону «Про відпустки», а в картці працівника немає такого права на робочий рік початку",
            norm: NoticeNorm::law("Закон «Про відпустки»", "ст. 16-2"),
            fix: Fix::catalog("employee", "Додайте право в таблицю «Права на щорічні додаткові відпустки» з посвідченням у «Підставі»"),
        },
        /// Відпустку за ст. 16-2 надано частинами.
        VacationVeteranInParts = "hr.vacation_veteran_in_parts" => NoticeSpec {
            label: "Відпустку за ст. 16-2 надано частинами",
            kind: NoticeKind::Warning,
            condition: "Відпустка за ст. 16-2 коротша за повну тривалість або не перша така відпустка в календарному році",
            norm: NoticeNorm::Program {
                reason: "Мінсоцполітики й Верховний Суд вважають, що відпустка не ділиться на частини; прямої заборони в законі немає — бухгалтер вирішує сам",
            },
            fix: Fix::field("hr.vacation", "endDate", "Перевірте, чи працівник погодився на поділ відпустки"),
        },
        /// Відпустка за ст. 16-2 понад дні року.
        VacationVeteranOverLimit = "hr.vacation_veteran_over_limit" => NoticeSpec {
            label: "Відпустка за ст. 16-2 понад дні року",
            kind: NoticeKind::Warning,
            condition: "Днів відпустки за ст. 16-2 у календарному році з цим документом більше за тривалість, установлену законом",
            norm: NoticeNorm::law("Закон «Про відпустки»", "ст. 16-2"),
            fix: Fix::field("hr.vacation", "endDate", "Перевірте дати відпустки"),
        },
        /// Творча відпустка не за основним місцем роботи.
        VacationCreativeNotMainPlace = "hr.vacation_creative_not_main_place" => NoticeSpec {
            label: "Творча відпустка не за основним місцем роботи",
            kind: NoticeKind::Warning,
            condition: "Вид відпустки — творча без збереження заробітної плати, а працівник — сумісник",
            norm: NoticeNorm::law("Умови № 45", "п. 1"),
            fix: Fix::field("hr.vacation", "vacationKind", "Сумісникові оформіть відпустку без збереження заробітної плати за згодою сторін"),
        },
        /// Творча відпустка понад межу року.
        VacationCreativeOverLimit = "hr.vacation_creative_over_limit" => NoticeSpec {
            label: "Творча відпустка понад межу року",
            kind: NoticeKind::Warning,
            condition: "Днів творчої відпустки без збереження заробітної плати в календарному році з цим документом більше за межу",
            norm: NoticeNorm::law("Умови № 45", "п. 2"),
            fix: Fix::field("hr.vacation", "endDate", "Перевірте дати відпустки"),
        },
        /// Немає права на «чорнобильську» відпустку.
        VacationChornobylRightMissing = "hr.vacation_chornobyl_right_missing" => NoticeSpec {
            label: "Немає права на «чорнобильську» відпустку",
            kind: NoticeKind::Warning,
            condition: "Вид відпустки — додаткова постраждалим від Чорнобильської катастрофи, а в картці працівника немає такого права",
            norm: NoticeNorm::law("Закон № 796-XII", "п. 22 ч. 1 ст. 20, п. 1 ч. 1 ст. 21"),
            fix: Fix::catalog("employee", "Додайте право в таблицю «Права на щорічні додаткові відпустки» (категорія 1 чи 2 або один з батьків дитини з інвалідністю)"),
        },
        /// «Чорнобильську» відпустку надано не одразу повністю.
        VacationChornobylInParts = "hr.vacation_chornobyl_in_parts" => NoticeSpec {
            label: "«Чорнобильську» відпустку надано не одразу повністю",
            kind: NoticeKind::Warning,
            condition: "Додаткова відпустка постраждалим від Чорнобильської катастрофи коротша за повну тривалість або не перша така в календарному році",
            norm: NoticeNorm::law("Порядок № 936", "пп. 9 п. 4"),
            fix: Fix::field("hr.vacation", "endDate", "Відшкодування з бюджету програма не оформлює: відпустку частинами обліковуйте вручну або надайте одразу повністю"),
        },
        /// «Чорнобильська» відпустка понад дні року.
        VacationChornobylOverLimit = "hr.vacation_chornobyl_over_limit" => NoticeSpec {
            label: "«Чорнобильська» відпустка понад дні року",
            kind: NoticeKind::Warning,
            condition: "Днів додаткової відпустки постраждалим від Чорнобильської катастрофи в календарному році з цим документом більше за тривалість, установлену законом",
            norm: NoticeNorm::law("Закон № 796-XII", "п. 22 ч. 1 ст. 20"),
            fix: Fix::field("hr.vacation", "endDate", "Перевірте дати відпустки"),
        },
        /// Нарахування зарплати не відповідає табелю.
        TimesheetPayrollDiffers = "hr.timesheet_payroll_differs" => NoticeSpec {
            label: "Нарахування зарплати не відповідає табелю",
            kind: NoticeKind::Warning,
            condition: "За місяць табеля вже проведено «Нарахування зарплати», і кількість днів оплати за окладом у ньому не збігається з кількістю відпрацьованих днів за табелем",
            norm: NoticeNorm::Program {
                reason: "Оплату за окладом нараховано за попереднім табелем: після зміни табеля нарахування треба перерахувати",
            },
            fix: Fix::document("payroll.accrual", "Перерахуйте нарахування («Заповнити» і проведіть повторно)"),
        },
        /// Графік понад 40 годин на тиждень поза воєнним станом.
        TimesheetScheduleOver40 = "hr.timesheet_schedule_over_40" => NoticeSpec {
            label: "Графік понад 40 годин на тиждень поза воєнним станом",
            kind: NoticeKind::Warning,
            condition: "У днях табеля поза воєнним станом працівник працює за графіком понад нормальну тривалість робочого тижня",
            norm: NoticeNorm::law("КЗпП; Закон № 2136-IX", "ч. 1 ст. 50 КЗпП; ч. 1 ст. 6 Закону № 2136-IX"),
            fix: Fix::catalog("hr.work_schedule", "Змініть графік роботи на нормальну тривалість тижня"),
        },
        /// Код табеля не відповідає проведеному документу.
        TimesheetCodeDiffersDocument = "hr.timesheet_code_differs_document" => NoticeSpec {
            label: "Код табеля не відповідає проведеному документу",
            kind: NoticeKind::Warning,
            condition: "Код дня в табелі інший, ніж за проведеним документом неявки (відпустка, лікарняний) цього дня",
            norm: NoticeNorm::Program {
                reason: "Табель — облік фактично відпрацьованого часу: код дня й документ неявки мають збігатися",
            },
            fix: Fix::field("hr.time_sheet", "cells.code", "Виправте код дня за документом або перевірте документ"),
        },
        /// Графік змінності пізніше ніж за місяць до введення.
        ShiftRosterLateNotice = "hr.shift_roster_late_notice" => NoticeSpec {
            label: "Графік змінності пізніше ніж за місяць до введення",
            kind: NoticeKind::Warning,
            condition: "Графік змінності датовано пізніше, ніж за місяць до першого дня його періоду",
            norm: NoticeNorm::law("КЗпП", "ст. 58"),
            fix: Fix::document("hr.shift_roster", "Затвердьте графік змінності й доведіть його до відома працівників не пізніше ніж за місяць до введення"),
        },
        /// Призваному компенсовано менше днів, ніж залишок.
        ConscriptCompensationFewerDays = "hr.conscript_compensation_fewer_days" => NoticeSpec {
            label: "Призваному компенсовано менше днів, ніж залишок",
            kind: NoticeKind::Warning,
            condition: "Підстава компенсації — призов на військову службу, а днів компенсації менше, ніж невикористаних днів за залишком",
            norm: NoticeNorm::law("Закон «Про відпустки»", "ч. 2 ст. 24"),
            fix: Fix::field("hr.vacation_compensation", "days", "Компенсуйте всі невикористані дні"),
        },
        /// Розбіжність не позначено виправленою.
        MilitaryReconciliationNotFixed = "hr.military_reconciliation_not_fixed" => NoticeSpec {
            label: "Розбіжність не позначено виправленою",
            kind: NoticeKind::Warning,
            condition: "У звірянні внесено дату усунення недоліків, а розбіжність рядка не позначено виправленою",
            norm: NoticeNorm::Program {
                reason: "Дата усунення недоліків означає, що розбіжності виправлено: невиправлена лишиться в контролі військового обліку",
            },
            fix: Fix::field("hr.military_reconciliation", "discrepancies.fixed", "Позначте розбіжність виправленою або приберіть дату усунення недоліків"),
        },
        /// Середня відрядження попередня: зарплату не нараховано.
        BusinessTripAveragePreliminary = "hr.business_trip_average_preliminary" => NoticeSpec {
            label: "Середня відрядження попередня: зарплату не нараховано",
            kind: NoticeKind::Warning,
            condition: "Зарплату за місяць розрахункового періоду відрядження ще не нараховано: середньоденна — за нарахованими місяцями",
            norm: NoticeNorm::law("Порядок № 100", "п. 8"),
            fix: Fix::document("payroll.accrual", "Нарахуйте зарплату за місяць: остаточно оплату днів відрядження рахує нарахування зарплати"),
        },
        /// The hire notice to the ДПС was generated on the first day of work or later.
        HireNoticeLate = "hr.hire_notice_late" => NoticeSpec {
            label: "Повідомлення про прийняття із запізненням",
            kind: NoticeKind::Warning,
            condition: "Повідомлення J3001005 сформовано в день початку роботи працівника чи пізніше",
            norm: NoticeNorm::law("Постанова КМУ № 413; КЗпП", "постанова КМУ № 413; ч. 3 ст. 24 КЗпП"),
            fix: Fix::method("regforms.export", "Вивантажте й подайте повідомлення якнайшвидше"),
        },
        /// No hire notice is filed for the head of the enterprise.
        HireNoticeHeadNotSubmitted = "hr.hire_notice_head_not_submitted" => NoticeSpec {
            label: "Повідомлення про прийняття керівника не подається",
            kind: NoticeKind::Warning,
            condition: "Посада наказу про прийняття — керівник підприємства (клас 1210 Класифікатора \
                        професій або позначка керівника в картці посади)",
            norm: NoticeNorm::law("Постанова КМУ № 413", "абз. 2, 3"),
            fix: Fix::field("position", "organizationHead", "Перевірте посаду: відомості про керівника ДПС отримує з ЄДР, повідомлення не подають"),
        },
    }
}
