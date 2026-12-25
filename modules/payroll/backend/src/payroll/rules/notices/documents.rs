//! The notices of the payroll documents (`payroll.*`): the warnings of their form and of their
//! posting (`DocChecks::notice`).

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

engine::notices! {
    /// The notices of the payroll documents.
    pub enum PayrollDocNotice {
        /// The withholdings stored behind the rows of a separate accrual document.
        InterimTaxesStale = "payroll.interim_taxes_stale" => NoticeSpec {
            label: "ПДФО і військовий збір документа застаріли",
            kind: NoticeKind::Warning,
            condition: "Збережені ПДФО і військовий збір окремого документа нарахування не \
                        відповідають його рядкам за чинними ставками (змінився статус резидента \
                        Дія Сіті чи ставка після запису)",
            norm: NoticeNorm::Program {
                reason: "У проведенні такого документа програма відмовить тим самим текстом: утримання треба перерахувати",
            },
            fix: Fix::method("doc.recalculate", "Перерахуйте документ і запишіть його"),
        },
        /// The payroll month and the document date disagree.
        AccrualMonthOtherDate = "payroll.accrual_month_other_date" => NoticeSpec {
            label: "Місяць нарахування не збігається з датою документа",
            kind: NoticeKind::Warning,
            condition: "Дата документа «Нарахування зарплати» не в місяці нарахування",
            norm: NoticeNorm::Program {
                reason: "«Заповнити» нараховує зарплату за місяць нарахування, а не за датою: записати документ можна лише з датою в цьому місяці",
            },
            fix: Fix::field("payroll.accrual", "period", "Перевірте «Місяць нарахування» або дату документа"),
        },
        /// The indexation of an external combined job without the certificate of the main place.
        IndexationComboNoCertificate = "payroll.indexation_combo_no_certificate" => NoticeSpec {
            label: "Індексацію за сумісництвом не нараховано: немає довідки",
            kind: NoticeKind::Warning,
            condition: "Працівник — зовнішній сумісник, а в картці немає довідки з основного місця \
                        роботи про дохід, що підлягає індексації",
            norm: NoticeNorm::law("Порядок № 1078", "п. 7"),
            fix: Fix::catalog("employee", "Внесіть у картку працівника довідку з основного місця роботи"),
        },
        /// No base month: the budget law's month is used, although accounting in the program began
        /// later.
        IndexationAssumedBudgetBase = "payroll.indexation_assumed_budget_base" => NoticeSpec {
            label: "Базовий місяць індексації взято із закону про бюджет",
            kind: NoticeKind::Warning,
            condition: "Базового місяця індексації працівника не задано, взято місяць, установлений \
                        законом про бюджет, а облік у програмі почався пізніше за нього",
            norm: NoticeNorm::law("Порядок № 1078", "п. 5"),
            fix: Fix::field("employee", "indexationBaseMonth", "Задайте базовий місяць індексації в картці працівника"),
        },
        /// A new hire has no base month: the budget law's month is used.
        IndexationAssumedHireBase = "payroll.indexation_assumed_hire_base" => NoticeSpec {
            label: "Базовий місяць індексації новоприйнятого не задано",
            kind: NoticeKind::Warning,
            condition: "Базового місяця індексації новоприйнятого працівника не задано, взято \
                        місяць, установлений законом про бюджет",
            norm: NoticeNorm::law("Порядок № 1078", "п. 10-2"),
            fix: Fix::field("employee", "indexationBaseMonth", "Задайте базовий місяць — місяць останнього підвищення окладу за посадою — у картці працівника"),
        },
        /// A new hire's base month is the month of hiring, because the position is treated as new.
        IndexationNewPositionBase = "payroll.indexation_new_position_base" => NoticeSpec {
            label: "Базовий місяць індексації — місяць прийняття на нову посаду",
            kind: NoticeKind::Warning,
            condition: "Штатного розпису в програмі немає, а посаду новоприйнятого в базі раніше \
                        ніхто не обіймав: базовий місяць — місяць прийняття",
            norm: NoticeNorm::law("Порядок № 1078", "п. 10-2"),
            fix: Fix::catalog("position", "Зазначте в картці посади місяць установлення (підвищення) окладу або задайте базовий місяць у картці працівника"),
        },
        /// A storno of the vacation pay for days granted in advance leaves a debt.
        AdvanceVacationDebt = "payroll.advance_vacation_debt" => NoticeSpec {
            label: "Борг за оплату відпустки за дні, надані авансом",
            kind: NoticeKind::Warning,
            condition: "При звільненні сторно відпускних за дні, надані авансом, більше, ніж можна \
                        утримати з заробітної плати до виплати",
            norm: NoticeNorm::law("КЗпП", "ч. 1 ст. 128"),
            fix: Fix::document_with(engine::caps::Cap::MoneyReceipt(engine::cash::HolderKind::Cash).code(), "Решту боргу працівник повертає добровільно або її стягують у встановленому порядку"),
        },
        /// A storno of the vacation pay for days granted in advance makes the month negative.
        AdvanceVacationNegativeMonth = "payroll.advance_vacation_negative_month" => NoticeSpec {
            label: "Від'ємний дохід місяця звільнення",
            kind: NoticeKind::Warning,
            condition: "Сторно відпускних за дні, надані авансом, більше за нараховане в місяці \
                        звільнення: дохід місяця від'ємний",
            norm: NoticeNorm::Program {
                reason: "Податковий розрахунок (4ДФ) від'ємного доходу не передбачає: суми місяця треба перевірити",
            },
            fix: Fix::report("payroll.tax_report", "Перевірте доходи й утримання місяця звільнення в податковому розрахунку"),
        },
        /// State budget compensation for the Chornobyl vacation is recognized.
        ChornobylBudgetCompensation = "payroll.chornobyl_budget_compensation" => NoticeSpec {
            label: "Компенсація «чорнобильської» відпустки з бюджету",
            kind: NoticeKind::Warning,
            condition: "У місяці нараховано відпускні «чорнобильської» відпустки: компенсацію з \
                        державного бюджету визнано дебіторською заборгованістю ПФУ",
            norm: NoticeNorm::law("Закон № 796-XII", "ст. 63"),
            fix: Fix::document_with(engine::caps::Cap::MoneyReceipt(engine::cash::HolderKind::Bank).code(), "Відобразіть надходження компенсації від ПФУ (Дт 311 Кт 377)"),
        },
        /// The «стаж менше 6 місяців» flag disagrees with the tenure of the last 12 months.
        SickShortTenureMark = "payroll.sick_short_tenure_mark" => NoticeSpec {
            label: "Позначка «Страховий стаж менше 6 місяців» не відповідає стажу",
            kind: NoticeKind::Warning,
            condition: "Страховий стаж за останні 12 місяців у листку менше 6 місяців, а позначки \
                        немає, або не менше 6 місяців, а позначку поставлено",
            norm: NoticeNorm::law("Закон № 1105-XIV", "ч. 4 ст. 12"),
            fix: Fix::field("payroll.sick_leave", "shortTenure", "Поставте або зніміть позначку «Страховий стаж менше 6 місяців» за стажем з реєстру застрахованих осіб"),
        },
        /// The employer's first days of a sick leave fall after the dismissal.
        SickEmployerDaysAfterDismissal = "payroll.sick_employer_days_after_dismissal" => NoticeSpec {
            label: "Дні коштом роботодавця після звільнення",
            kind: NoticeKind::Warning,
            condition: "Частина перших днів непрацездатності, які оплачує роботодавець, припадає на \
                        дні після звільнення працівника",
            norm: NoticeNorm::law("Закон № 1105-XIV", "ч. 1 ст. 12"),
            fix: Fix::field("payroll.sick_leave", "employerDays", "Перевірте дні коштом роботодавця: програма оплачує їх роботодавцем, бо право на допомогу виникло в період роботи"),
        },
        /// A care flag is set for a cause it does not apply to.
        SickCareMarkOtherCause = "payroll.sick_care_mark_other_cause" => NoticeSpec {
            label: "Позначка листка не діє для цієї причини",
            kind: NoticeKind::Warning,
            condition: "Позначку «Дитина, постраждала внаслідок Чорнобильської катастрофи» чи «Дитина \
                        на стаціонарному лікуванні» поставлено не для догляду за хворою дитиною, \
                        а «Винятковий випадок догляду» — не для догляду за хворим членом сім'ї",
            norm: NoticeNorm::law("Закон № 1105-XIV", "ч. 3, 4 ст. 15"),
            fix: Fix::field("payroll.sick_leave", "cause", "Перевірте причину непрацездатності або зніміть позначку"),
        },
        /// The 75 days of a year of a seasonal or temporary work cut the benefit (until 2023).
        SickSeasonalYearLimit = "payroll.sick_seasonal_year_limit" => NoticeSpec {
            label: "Межа днів допомоги на сезонних і тимчасових роботах",
            kind: NoticeKind::Warning,
            condition: "Працівник на сезонних чи тимчасових роботах, і з іншими листками року дні \
                        непрацездатності перевищують межу днів допомоги за календарний рік \
                        (до 31.12.2022)",
            norm: NoticeNorm::law("Закон № 1105-XIV", "абз. 4 ч. 2 ст. 22 (ред. до 31.12.2022)"),
            fix: Fix::field("payroll.sick_leave", "endDate", "Перевірте дні листка понад межу: їх не оплачують"),
        },
        /// Care days beyond the legal limit are not paid.
        SickCareDaysLimit = "payroll.sick_care_days_limit" => NoticeSpec {
            label: "Дні догляду понад межу закону без оплати",
            kind: NoticeKind::Warning,
            condition: "Дні догляду за хворою дитиною чи членом сім'ї за весь період догляду з \
                        продовженнями більші за межу днів допомоги, установлену законом",
            norm: NoticeNorm::law("Закон № 1105-XIV", "ч. 3, 4 ст. 15"),
            fix: Fix::field("payroll.sick_leave", "childInpatient", "Якщо дитина на стаціонарному лікуванні разом з особою, що доглядає, — поставте позначку; інакше дні понад межу не оплачують"),
        },
        /// The month cap of the benefit cut the sum at the expense of the Pension Fund because of
        /// the employer's days.
        SickMonthCapEmployerDays = "payroll.sick_month_cap_employer_days" => NoticeSpec {
            label: "Допомогу ПФУ зменшено місячною межею разом з днями роботодавця",
            kind: NoticeKind::Warning,
            condition: "Сума допомоги за календарний місяць з оплатою перших днів роботодавцем \
                        більша за максимальну базу ЄСВ, і допомогу коштом ПФУ зменшено",
            norm: NoticeNorm::Reading,
            fix: Fix::field("payroll.sick_leave", "pfuAmount", "Перевірте суму коштом ПФУ: межу місяця рахують разом з днями роботодавця"),
        },
        /// A percent of the sick pay below the full one that rests on the tenure alone.
        SickPercentByTenure = "payroll.sick_percent_by_tenure" => NoticeSpec {
            label: "Відсоток оплати листка непрацездатності — за страховим стажем",
            kind: NoticeKind::Info,
            condition: "У картці працівника відсотка немає, у лікарняному — менше 100 %, а категорії, \
                        якій закон дає 100 % незалежно від стажу, за даними бази не видно",
            norm: NoticeNorm::law("Закон № 1105-XIV", "п. 5 ч. 1 ст. 17"),
            fix: Fix::field("payroll.sick_leave", "percent", "Звірте стаж із реєстром застрахованих осіб; пільговій категорії вкажіть 100 %"),
        },
        /// A self-isolation paid at the percent of the norm though the quarantine has ended.
        SickIsolationWithoutQuarantine = "payroll.sick_isolation_without_quarantine" => NoticeSpec {
            label: "Самоізоляцію оплачено без карантину КМУ",
            kind: NoticeKind::Warning,
            condition: "Причина листка — самоізоляція, обсервація; карантину, встановленого Кабінетом \
                        Міністрів України, на перший день непрацездатності немає, а чинна редакція \
                        закону не ставить умови карантину: відсоток незалежно від стажу",
            norm: NoticeNorm::law("Закон № 1105-XIV", "ч. 2 ст. 17"),
            fix: Fix::field("payroll.sick_leave", "cause", "Перевірте причину непрацездатності в ЕЛН"),
        },
        /// A self-isolation without the quarantine of the Cabinet the law in force requires.
        SickIsolationTenurePercent = "payroll.sick_isolation_tenure_percent" => NoticeSpec {
            label: "Самоізоляція без карантину КМУ — відсоток за стажем",
            kind: NoticeKind::Warning,
            condition: "Причина листка — самоізоляція, обсервація; чинна редакція закону платить \
                        незалежно від стажу лише на період карантину Кабінету Міністрів України, а \
                        на перший день непрацездатності карантину немає",
            norm: NoticeNorm::law("Закон № 1105-XIV", "ч. 2 ст. 17"),
            fix: Fix::field("payroll.sick_leave", "cause", "Перевірте причину непрацездатності в ЕЛН"),
        },
        /// The damage recovery order is issued more than two weeks after the damage was found.
        DeductionDamageOrderLate = "payroll.deduction_damage_order_late" => NoticeSpec {
            label: "Строк розпорядження про покриття шкоди минув",
            kind: NoticeKind::Warning,
            condition: "Розпорядження про покриття шкоди (дата документа-підстави чи документа) \
                        пізніше двох тижнів з дня виявлення шкоди",
            norm: NoticeNorm::law("КЗпП", "ч. 2, 3 ст. 136"),
            fix: Fix::field("payroll.deduction_order", "basisDate", "Після строку шкоду стягують лише через суд або за згодою працівника, який покриває її добровільно"),
        },
        /// A damage recovery order without the date the employee was notified.
        DeductionDamageNoticeDateMissing = "payroll.deduction_damage_notice_date_missing" => NoticeSpec {
            label: "Немає дати повідомлення працівника про розпорядження",
            kind: NoticeKind::Warning,
            condition: "Утримання шкоди за розпорядженням роботодавця без дати повідомлення працівника",
            norm: NoticeNorm::law("КЗпП", "ч. 2 ст. 136"),
            fix: Fix::field("payroll.deduction_order", "notifiedOn", "Вкажіть дату повідомлення працівника: розпорядження виконують не раніше семи днів від неї"),
        },
        /// An alimony share above the maximum of a court order.
        DeductionAlimonyCourtOrderShare = "payroll.deduction_alimony_court_order_share" => NoticeSpec {
            label: "Частка аліментів більша за межу судового наказу",
            kind: NoticeKind::Warning,
            condition: "Аліменти частиною заробітку, і частка більша за найбільшу частку, яку \
                        встановлює судовий наказ на дату документа",
            norm: NoticeNorm::law("СК", "ч. 5 ст. 183"),
            fix: Fix::field("payroll.deduction_order", "share", "Перевірте виконавчий документ: більшу частку встановлює лише рішення суду"),
        },
        /// An alimony share or percentage above the limit on alimony deductions.
        DeductionAlimonyOverLimit = "payroll.deduction_alimony_over_limit" => NoticeSpec {
            label: "Частка аліментів перевищує межу утримань",
            kind: NoticeKind::Warning,
            condition: "Частка чи відсоток аліментів більші за межу утримань за аліментами на дату \
                        документа: програма утримує в межах",
            norm: NoticeNorm::law("Закон № 1404-VIII", "ч. 1, 3 ст. 70"),
            fix: Fix::field("payroll.deduction_order", "share", "Перевірте частку: програма утримуватиме в межах утримань за аліментами"),
        },
        /// A decimal share a few thousandths off a simple fraction.
        DeductionShareApproximation = "payroll.deduction_share_approximation" => NoticeSpec {
            label: "Частка — десяткове наближення звичайного дробу",
            kind: NoticeKind::Warning,
            condition: "Частку введено десятковим дробом, близьким до звичайного дробу без скінченного \
                        десяткового запису (0,3333 замість 1/3)",
            norm: NoticeNorm::law("СК", "ст. 183"),
            fix: Fix::field("payroll.deduction_order", "share", "Якщо в рішенні суду звичайний дріб — введіть його"),
        },
        /// A deduction for overpaid wages without the day of the overpayment.
        DeductionOverpaidDateMissing = "payroll.deduction_overpaid_date_missing" => NoticeSpec {
            label: "Немає дати виплати зайвої суми",
            kind: NoticeKind::Warning,
            condition: "Утримання зайво виплаченої заробітної плати без дати виплати зайвої суми",
            norm: NoticeNorm::law("КЗпП", "ч. 2 ст. 127"),
            fix: Fix::field("payroll.deduction_order", "debtDate", "Вкажіть дату виплати зайвої суми"),
        },
        /// The order of a deduction is later than a month from the day the debt arose.
        DeductionOrderLate = "payroll.deduction_order_late" => NoticeSpec {
            label: "Наказ про відрахування пізніше місячного строку",
            kind: NoticeKind::Warning,
            condition: "Наказ про відрахування (дата документа-підстави чи документа) пізніше одного \
                        місяця від дня виплати зайвої суми чи закінчення строку повернення боргу",
            norm: NoticeNorm::law("КЗпП", "п. 1 ч. 2 ст. 127"),
            fix: Fix::field("payroll.deduction_order", "basisDate", "Після строку борг утримують лише за згодою працівника або через суд"),
        },
        /// A payment for a month whose payroll tax return is already exported.
        PaymentAfterTaxReturnExport = "payroll.payment_after_tax_return_export" => NoticeSpec {
            label: "Виплата після вивантаження розрахунку 4ДФ",
            kind: NoticeKind::Warning,
            condition: "Виплату введено чи змінено після того, як податковий розрахунок за її місяць \
                        вивантажено",
            norm: NoticeNorm::law("ПКУ", "п. 50.1"),
            fix: Fix::report("payroll.tax_report", "Після проведення сформуйте «звітний новий» або «уточнюючий» розрахунок"),
        },
        /// After a payment, a dismissed employee is still owed money.
        PaymentDismissedUnpaid = "payroll.payment_dismissed_unpaid" => NoticeSpec {
            label: "Звільненому лишається невиплачена заробітна плата",
            kind: NoticeKind::Warning,
            condition: "Працівника звільнено в місяці виплати чи до її дати, а після виплати на \
                        рахунках 661, 663 за ним лишається борг організації",
            norm: NoticeNorm::law("КЗпП", "ст. 116"),
            fix: Fix::document("payroll.salary_payment", "Додайте належні суми до виплати або оформіть виплату за ті місяці"),
        },
        /// An advance of a civil-law fee before the act: the single contribution by the act.
        PaymentGphAdvanceEsv = "payroll.payment_gph_advance_esv" => NoticeSpec {
            label: "ЄСВ з авансу за цивільно-правовим договором — лише актом",
            kind: NoticeKind::Warning,
            condition: "Виплата виконавцю за цивільно-правовим договором до акта (аванс): ЄСВ \
                        нараховує акт, а ДПС вважає, що ЄСВ сплачують з кожною виплатою",
            norm: NoticeNorm::Reading,
            fix: Fix::document("payroll.gph_act", "Оформіть акт: ЄСВ з винагороди нараховує акт у своїй даті"),
        },
        /// A payment beyond the credit balance of the settlement account of the employee.
        PaymentOverBalance = "payroll.payment_over_balance" => NoticeSpec {
            label: "Виплата більша, ніж до виплати на рахунку",
            kind: NoticeKind::Warning,
            condition: "Виплата працівникові на рахунку розрахунків більша за кредитове сальдо \
                        рахунку за ним перед виплатою, і місяць виплати цього не пояснює",
            norm: NoticeNorm::Program {
                reason: "Переплата законна (аванс), але зазвичай це помилка: виплату могли вже провести раніше",
            },
            fix: Fix::field("payroll.salary_payment", "payments.amount", "Перевірте, чи не виплачено це раніше"),
        },
        /// A payment within what is due for its month, but more than the balance.
        PaymentBalanceShort = "payroll.payment_balance_short" => NoticeSpec {
            label: "Виплата за місяць більша за сальдо розрахунків",
            kind: NoticeKind::Warning,
            condition: "Виплата за місяць у межах нарахованого до виплати за місяць, але більша за \
                        кредитове сальдо розрахунків з працівником: є виплати без місяця або борг \
                        працівника за інші місяці",
            norm: NoticeNorm::law("КЗпП", "ч. 1, п. 1 ч. 2 ст. 127, ч. 1 ст. 128"),
            fix: Fix::document("payroll.deduction_order", "Якщо виплату без місяця зроблено за цей місяць — зменште суму рядка; борг за інші місяці утримують лише за наказом роботодавця («Утримання з працівника», вид «зайво виплачена зарплата»)"),
        },
        /// A payment «за місяць» beyond what is accrued to pay for the month.
        PaymentOverMonthAccrued = "payroll.payment_over_month_accrued" => NoticeSpec {
            label: "Виплата понад нараховане за місяць",
            kind: NoticeKind::Warning,
            condition: "Виплата «За місяць» з іншими проведеними виплатами того самого місяця більша \
                        за нараховане до виплати за місяць",
            norm: NoticeNorm::Program {
                reason: "Повторна виплата місяця — найчастіше помилка; переплату утримують чи повертають за ст. 127 КЗпП",
            },
            fix: Fix::field("payroll.salary_payment", "payments.amount", "Перевірте, чи не виплачено цей місяць раніше"),
        },
        /// The advances a posted act takes changed after the act was written.
        GphActAdvanceChanged = "payroll.gph_act_advance_changed" => NoticeSpec {
            label: "Аванси виконавцю змінилися після запису акта",
            kind: NoticeKind::Warning,
            condition: "Зарахування авансів виконавцю за обліком відрізняється від сум авансу, ПДФО \
                        і військового збору, записаних у проведеному акті",
            norm: NoticeNorm::Program {
                reason: "Проводки зарахування вже перераховано, а поля акта — ні: друк і форма акта показують старі суми",
            },
            fix: Fix::method("doc.save", "Запишіть акт, щоб оновити суми зарахування авансу"),
        },
        /// The idle time of a timesheet posted after the payroll of its month: no decision yet.
        LateIdleOverpayment = "payroll.late_idle_overpayment" => NoticeSpec {
            label: "Простій внесено після розрахунку зарплати: немає рішення про переплату",
            kind: NoticeKind::Warning,
            condition: "Табель минулого місяця з днями простою (код П) проведено після розрахунку \
                        зарплати за цей місяць, оклад за ці дні більший за оплату простою, а графа                         «Переплата за дні простою» порожня",
            norm: NoticeNorm::law("КЗпП", "ч. 1 ст. 113, ст. 127"),
            fix: Fix::field("hr.time_sheet", "rows.idleOverpayment", "Запишіть у табелі рішення: утримується за згодою працівника чи залишено працівникові; далі розрахуйте зарплату поточного місяця"),
        },
        /// The first month a database of an earlier release pays the salary of a longer week by
        /// ч. 7 ст. 6 Закону № 2136-IX: the accountant may have raised it in the card already.
        LongerWeekAfterUpdate = "payroll.longer_week_after_update" => NoticeSpec {
            label: "Оклади за тиждень понад 40 годин тепер збільшує програма",
            kind: NoticeKind::Warning,
            condition: "Перша зарплата після оновлення з версії 0.23.0: працівники графіка об'єкта \
                        критичної інфраструктури з тижнем понад 40 годин, оклад яких програма \
                        вперше збільшила сама",
            norm: NoticeNorm::law("Закон № 2136-IX", "ч. 7 ст. 6"),
            fix: Fix::catalog("hr.work_schedule", "Якщо оклад у картці вже збільшено, позначте в графіку «Оклади вже збільшено за нормою понад 40 год» і розрахуйте зарплату ще раз"),
        },
        /// A dismissal posted after the payroll of its month: the vacation pay of the days granted in
        /// advance is not reversed.
        LateDismissalStorno = "payroll.late_dismissal_storno" => NoticeSpec {
            label: "Зарплату місяця звільнення нараховано без сторно оплати відпустки",
            kind: NoticeKind::Warning,
            condition: "Звільнення з днями відпустки, наданими авансом, проведено після розрахунку \
                        зарплати місяця звільнення, і жодна проведена зарплата їх не сторнувала",
            norm: NoticeNorm::law("КЗпП", "п. 2 ч. 2 ст. 127"),
            fix: Fix::method("payroll.calculate", "Розрахуйте зарплату місяця звільнення ще раз; виплату скасовувати не потрібно"),
        },
        /// The per diem above the norm of an advance report posted after the payroll of its month.
        LatePerDiemIncome = "payroll.late_per_diem_income" => NoticeSpec {
            label: "Добові понад норму минулого місяця нараховано в цьому",
            kind: NoticeKind::Info,
            condition: "Авансовий звіт минулого місяця проведено після розрахунку зарплати за його \
                        місяць, тож дохід нараховує ця зарплата",
            norm: NoticeNorm::law("ПКУ", "пп. 164.1.2, 170.9.1, 169.4.3; п. 125-1.1"),
            fix: Fix::method("payroll.calculate", "Якщо дохід фактично нараховано в місяці авансового звіту, розрахуйте зарплату того місяця ще раз"),
        },
        /// The days of the annual break of a gig specialist above the contract and the law.
        GigBreakDaysOver = "payroll.gig_break_days_over" => NoticeSpec {
            label: "Щорічна перерва гіг-спеціаліста довша за передбачену",
            kind: NoticeKind::Warning,
            condition: "Робочих днів перерви в проведених актах виконавця за календарний рік більше, \
                        ніж у картці гіг-контракту, а коли в ній порожньо — ніж за законом",
            norm: NoticeNorm::law("Закон № 1667-IX", "ч. 4 ст. 21"),
            fix: Fix::field("payroll.gph_act", "breaks.days", "Перевірте дні перерви або вкажіть довшу перерву в картці гіг-контракту"),
        },
        /// The annual break of a gig specialist before the months of continuous work.
        GigBreakTooEarly = "payroll.gig_break_too_early" => NoticeSpec {
            label: "Щорічна перерва гіг-спеціаліста раніше строку",
            kind: NoticeKind::Warning,
            condition: "Перерва починається раніше, ніж минуло місяців безперервної роботи за \
                        гіг-контрактом (за карткою договору, а коли в ній порожньо — за законом)",
            norm: NoticeNorm::law("Закон № 1667-IX", "ч. 5 ст. 21"),
            fix: Fix::field("payroll.gph_act", "breaks.dateFrom", "Перевірте дати перерви або вкажіть коротший строк у картці гіг-контракту"),
        },
        /// Overtime over two consecutive days exceeds the norm.
        OvertimeTwoDaysMax = "payroll.overtime_two_days_max" => NoticeSpec {
            label: "Надурочні понад межу за два дні підряд",
            kind: NoticeKind::Warning,
            condition: "Надурочні працівника протягом двох днів підряд більші за межу, а межі \
                        ч. 1 ст. 65 КЗпП на дату діють (не воєнний стан)",
            norm: NoticeNorm::law("КЗпП", "ч. 1 ст. 65"),
            fix: Fix::field("payroll.extra_work", "rows.hours", "Перевірте години надурочної роботи"),
        },
        /// Annual overtime exceeds the norm.
        OvertimeYearMax = "payroll.overtime_year_max" => NoticeSpec {
            label: "Надурочні понад річну межу",
            kind: NoticeKind::Warning,
            condition: "Надурочні працівника за календарний рік до дати рядка більші за річну межу, а \
                        межі ч. 1 ст. 65 КЗпП на дату діють (не воєнний стан)",
            norm: NoticeNorm::law("КЗпП", "ч. 1 ст. 65"),
            fix: Fix::field("payroll.extra_work", "rows.hours", "Перевірте години надурочної роботи: робота понад межу все одно оплачується"),
        },
        /// Compensation for late wages needs a CPI that is not entered yet.
        DelayCompensationCpiMissing = "payroll.delay_compensation_cpi_missing" => NoticeSpec {
            label: "Немає ІСЦ для компенсації за затримку зарплати",
            kind: NoticeKind::Warning,
            condition: "Зарплату попереднього місяця виплачено в місяці відомості із затримкою, а \
                        індексу споживчих цін за місяць періоду невиплати в нормах немає",
            norm: NoticeNorm::law("Закон № 2050-III; Порядок № 159", "ст. 2–4 Закону № 2050-III; п. 4 Порядку № 159"),
            fix: Fix::method("norms.series.import", "Оновіть програму: ІСЦ Держстату за місяць додає оновлення (або імпорт ряду через API, norms.series.import), — і перерахуйте зарплату"),
        },
        /// A day off of an order «Робота понад норму» the posted timesheet does not confirm.
        ExtraWorkWeekendNotInTimesheet = "payroll.extra_work_weekend_not_in_timesheet" => NoticeSpec {
            label: "Робота у вихідний за наказом без годин у табелі",
            kind: NoticeKind::Warning,
            condition: "За наказом «Робота понад норму» — робота у вихідний день, а в проведеному табелі \
                        місяця цього дня немає відпрацьованих годин: день не оплачено",
            norm: NoticeNorm::Reading,
            fix: Fix::document("hr.time_sheet", "Перевірте первинні документи: якщо працівник працював — внесіть години в табель; якщо ні — скасуйте наказ"),
        },
        /// The date of the income before the start of accounting is not the first day of it.
        DiiaLimitOpeningNotStartDate = "payroll.diia_limit_opening_not_start_date" => NoticeSpec {
            label: "Дата вступних даних ліміту — не перший день обліку",
            kind: NoticeKind::Warning,
            condition: "Дата документа доходу до початку обліку не дорівнює першому дню обліку в програмі",
            norm: NoticeNorm::Program {
                reason: "Дохід до першого дня обліку не повинен бути також у документах програми: інакше ліміт Дія Сіті порахує його двічі",
            },
            fix: Fix::document("payroll.diia_limit_opening", "Введіть вступні дані з датою першого дня обліку в програмі"),
        },
        /// The income before the start of accounting is entered in a closed month.
        DiiaLimitOpeningClosedMonth = "payroll.diia_limit_opening_closed_month" => NoticeSpec {
            label: "Вступні дані ліміту в закритому місяці",
            kind: NoticeKind::Warning,
            condition: "Місяць дати документа доходу до початку обліку вже закрито",
            norm: NoticeNorm::Program {
                reason: "Документ рухів не робить, але дата заборони змін не дасть його записати в закритому місяці",
            },
            fix: Fix::method("period.lock.set", "Тимчасово зніміть дату заборони змін, запишіть і проведіть документ, потім поверніть дату"),
        },
    }
}
