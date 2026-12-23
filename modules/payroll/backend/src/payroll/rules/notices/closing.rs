//! Notices of the closing steps of the «Зарплата» area: the check of the month's payroll
//! (`payroll.check`), the Дія Сіті conditions (`payroll.diia_city_check`) and the vacation reserve
//! (`payroll.vacation_reserve`). Step diagnostic codes keep their names in the module's namespace
//! (`diia_limit_exceeded` → `payroll.diia_limit_exceeded`). The diagnostic of the reserve inventory
//! is `payroll.vacation_reserve_inventory_result`; the code `payroll.vacation_reserve_inventory` is
//! the rule of the books that recomputes the inventory (`payroll::rules::recompute`).

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

/// The Дія Сіті law: the conditions for residents.
const DIIA_CONDITIONS: NoticeNorm = NoticeNorm::law("Закон № 1667-IX", "ч. 1 ст. 5");
/// The surcharges for a non-compliant month.
const DIIA_SURCHARGE: NoticeNorm = NoticeNorm::law(
    "ПКУ; Закон № 2464-VI",
    "пп. 170.14¹.5 ПКУ; ч. 14¹, ч. 5 ст. 8 Закону № 2464-VI",
);
/// The end of the transition period.
const DIIA_TRANSITION: NoticeNorm = NoticeNorm::Reading;
/// The average pay of 1 200 € by the accruals of the month.
const DIIA_BY_ACCRUALS: NoticeNorm = NoticeNorm::Reading;
/// The provision for the vacations (НП(С)БО 11 п. 13; НП(С)БО 26 п. 7).
const RESERVE_NORM: NoticeNorm = NoticeNorm::law(
    "НП(С)БО 11 «Зобов'язання»; НП(С)БО 26 «Виплати працівникам»",
    "НП(С)БО 11 п. 4, 13, 16, 17; НП(С)БО 26 п. 7",
);
/// The action of a month the requirements of which Мінцифри confirmed otherwise.
const SET_BY_HAND: Fix = Fix::method(
    "payroll.diiaCityCompliance.set",
    "Якщо Мінцифри підтвердило відповідність, встановіть її вручну на сторінці «Дія Сіті: відповідність вимогам» і повторіть закриття",
);
/// The action for a surcharge: pay it.
const PAY_SURCHARGE: Fix = Fix::document_with(
    engine::caps::Cap::MoneyPayment(engine::cash::HolderKind::Bank).code(),
    "Сплатіть донараховані ПДФО і ЄСВ до подання податкового розрахунку; у Д1 і 4ДФ вони — у рядках спеціалістів за місяць",
);

engine::notices! {
    /// Notices of the closing steps of the «Зарплата» area.
    pub enum PayrollClosingNotice {
        /// A personnel or payroll document of the month is a draft.
        PayrollDraft = "payroll.payroll_draft" => NoticeSpec {
            label: "Документ зарплати чи кадрів не проведено",
            kind: NoticeKind::Warning,
            condition: "У місяці закриття є непроведений документ «Нарахування зарплати», \
                        «Виплата зарплати», аванс, табель, прийняття, переведення, звільнення, \
                        відпустка, компенсація відпустки чи лікарняний",
            norm: NoticeNorm::Program {
                reason: "Кадрові та зарплатні документи впливають на розрахунок лише після проведення",
            },
            fix: Fix::method("doc.post", "Відкрийте документ і проведіть його або позначте на вилучення"),
        },
        /// The pay of the month under the current personnel data differs from the accrued.
        PayrollOutdated = "payroll.payroll_outdated" => NoticeSpec {
            label: "Нарахована оплата не відповідає кадровим даним",
            kind: NoticeKind::Warning,
            condition: "Оплата працівника за місяць за чинними наказами, відпустками й лікарняними \
                        (оклад і доплати) відрізняється від нарахованої всіма проведеними \
                        документами зарплати",
            norm: NoticeNorm::Program {
                reason: "Після розрахунку зарплати змінилися накази, відпустки або лікарняні: без перерахунку працівникові нараховано не те, що належить",
            },
            fix: Fix::document(
                "payroll.accrual",
                "Повторіть розрахунок зарплати місяця або виконайте розрахунок наступного місяця — різниця нарахується перерахунком",
            ),
        },
        /// The CPI a coefficient of the indexation needs is not entered.
        IndexationCpiMissing = "payroll.indexation_cpi_missing" => NoticeSpec {
            label: "Немає індексу споживчих цін для індексації",
            kind: NoticeKind::Warning,
            condition: "Для коефіцієнта індексації зарплати місяця потрібен індекс споживчих цін \
                        місяця, якого немає в нормі «Індекс споживчих цін за місяць»",
            norm: NoticeNorm::law("Порядок № 1078", "п. 1-1, 4"),
            fix: Fix::method(
                "norms.versions.set",
                "Оновіть програму: ІСЦ Держстату за місяць додає оновлення (або імпорт ряду через API, norms.series.import), — і перерахуйте зарплату",
            ),
        },
        /// The month's payroll totals.
        PayrollSummary = "payroll.payroll_summary" => NoticeSpec {
            label: "Підсумок зарплати місяця",
            kind: NoticeKind::Info,
            condition: "За місяць проведено документ «Нарахування зарплати»",
            norm: NoticeNorm::Program {
                reason: "Нараховане, ПДФО, військовий збір і ЄСВ місяця для звірки перед закриттям",
            },
            fix: Fix::Informational,
        },
        /// The debit balance of the settlements with the Pension Fund (378).
        PfuReceivable = "payroll.pfu_receivable" => NoticeSpec {
            label: "ПФУ ще не профінансував допомогу",
            kind: NoticeKind::Info,
            condition: "На кінець місяця рахунок 378 за контрагентом «Пенсійний фонд України» має \
                        дебетове сальдо",
            norm: NoticeNorm::law("Закон № 1105-XIV", "ст. 26"),
            fix: Fix::document_with(
                engine::caps::Cap::MoneyReceipt(engine::cash::HolderKind::Bank).code(),
                "Подайте заяву-розрахунок до ПФУ і відобразіть надходження коштів на окремий рахунок (Дт 311 Кт 378, контрагент «Пенсійний фонд України»)",
            ),
        },
        /// A resident of Дія Сіті that is also a resident of Дефенс Сіті.
        DiiaDefenceCity = "payroll.diia_defence_city" => NoticeSpec {
            label: "Резидент Дія Сіті має статус резидента Дефенс Сіті",
            kind: NoticeKind::Info,
            condition: "У місяці резидент Дія Сіті одночасно має статус резидента Дефенс Сіті",
            norm: NoticeNorm::law(
                "Закон № 4577-IX; ПКУ; Закон № 2464-VI",
                "пп. 170.14¹.2 ПКУ; ч. 14¹ ст. 8 Закону № 2464-VI",
            ),
            fix: Fix::Informational,
        },
        /// The month the status of a resident is acquired.
        DiiaStatusMonth = "payroll.diia_status_month" => NoticeSpec {
            label: "Місяць набуття статусу резидента Дія Сіті",
            kind: NoticeKind::Info,
            condition: "Статус резидента Дія Сіті набуто в місяці закриття: пільгові ставки — з \
                        наступного місяця",
            norm: NoticeNorm::law("ПКУ", "пп. 170.14¹.2"),
            fix: Fix::Informational,
        },
        /// The month has no preferential accrual, only payments for earlier months.
        DiiaNoAccruals = "payroll.diia_no_accruals" => NoticeSpec {
            label: "Пільгових нарахувань місяця немає",
            kind: NoticeKind::Info,
            condition: "За місяць резидент Дія Сіті лише виплатив спеціалістам нараховане за \
                        попередні місяці, пільгових нарахувань місяця немає",
            norm: DIIA_BY_ACCRUALS,
            fix: Fix::Informational,
        },
        /// No euro rate on the first day of a month of the transition period.
        DiiaRateMissing = "payroll.diia_rate_missing" => NoticeSpec {
            label: "Немає курсу євро для вимог Дія Сіті (перехідний період)",
            kind: NoticeKind::Warning,
            condition: "У місяці перехідного періоду немає курсу EUR НБУ на перше число, а \
                        відповідність вручну не встановлено",
            norm: DIIA_CONDITIONS,
            fix: Fix::method(
                "rates.set",
                "Введіть курс EUR на перше число місяця у довіднику «Курси валют» або встановіть відповідність вручну за даними Мінцифри і повторіть закриття",
            ),
        },
        /// The same outside the transition period: the month is not closed.
        DiiaRateMissingBlocked = "payroll.diia_rate_missing_blocked" => NoticeSpec {
            label: "Немає курсу євро для вимог Дія Сіті",
            kind: NoticeKind::Error,
            condition: "Поза перехідним періодом немає курсу EUR НБУ на перше число місяця, а \
                        відповідність вручну не встановлено",
            norm: DIIA_SURCHARGE,
            fix: Fix::method(
                "rates.set",
                "Введіть курс EUR на перше число місяця у довіднику «Курси валют» або встановіть відповідність вручну за даними Мінцифри і повторіть закриття",
            ),
        },
        /// The month is marked with the tax debt of п. 10 ч. 2 ст. 5 Закону № 1667-IX.
        DiiaTaxDebt = "payroll.diia_tax_debt" => NoticeSpec {
            label: "Податковий борг резидента Дія Сіті",
            kind: NoticeKind::Warning,
            condition: "Місяць позначено податковим боргом понад 10 мінімальних заробітних плат \
                        довше 30 днів",
            norm: NoticeNorm::law(
                "Закон № 1667-IX; Закон № 2464-VI",
                "п. 10 ч. 2 ст. 5 Закону № 1667-IX; ч. 14¹ ст. 8 Закону № 2464-VI",
            ),
            fix: Fix::method(
                "payroll.diiaCityTaxDebt.set",
                "Якщо боргу в місяці не було, зніміть позначку на сторінці «Дія Сіті: відповідність вимогам» і повторіть закриття",
            ),
        },
        /// The month's compliance is set manually.
        DiiaManualCompliance = "payroll.diia_manual_compliance" => NoticeSpec {
            label: "Відповідність вимогам Дія Сіті встановлено вручну",
            kind: NoticeKind::Info,
            condition: "Для місяця закриття бухгалтер встановив відповідність вимогам Дія Сіті \
                        вручну за даними Мінцифри",
            norm: NoticeNorm::Program {
                reason: "Рішення бухгалтера замінює розрахунок програми: його підставу видно в закритті",
            },
            fix: Fix::Informational,
        },
        /// The average pay of 1 200 € is met by the accruals, not by the payments of the month.
        DiiaAvgPayByAccruals = "payroll.diia_avg_pay_by_accruals" => NoticeSpec {
            label: "Середньомісячну винагороду виконано за нарахуваннями",
            kind: NoticeKind::Info,
            condition: "Середня за нарахуваннями місяця досягає порогу в євро, а середня за \
                        виплатами місяця — ні, і відповідність вручну не встановлено",
            norm: DIIA_BY_ACCRUALS,
            fix: Fix::Informational,
        },
        /// The average pay of the specialists is below the threshold in euro.
        DiiaAvgPayBelow = "payroll.diia_avg_pay_below" => NoticeSpec {
            label: "Середньомісячна винагорода менша за поріг Дія Сіті",
            kind: NoticeKind::Warning,
            condition: "Середньомісячна винагорода спеціалістів за нарахуваннями місяця менша за \
                        поріг у євро, а відповідність вручну не встановлено",
            norm: NoticeNorm::law("Закон № 1667-IX", "п. 2 ч. 1 ст. 5"),
            fix: SET_BY_HAND,
        },
        /// The average number of the specialists is below 9.
        DiiaHeadcountBelow = "payroll.diia_headcount_below" => NoticeSpec {
            label: "Кількість спеціалістів менша за вимогу Дія Сіті",
            kind: NoticeKind::Warning,
            condition: "Середньооблікова кількість спеціалістів місяця в цілих одиницях менша за \
                        мінімальну, а відповідність вручну не встановлено",
            norm: NoticeNorm::law("Закон № 1667-IX", "п. 3 ч. 1 ст. 5"),
            fix: SET_BY_HAND,
        },
        /// The PDFO surcharge of a month that does not comply.
        DiiaPdfoSurcharge = "payroll.diia_pdfo_surcharge" => NoticeSpec {
            label: "Донараховано ПДФО за місяць невідповідності вимогам Дія Сіті",
            kind: NoticeKind::Warning,
            condition: "Місяць не відповідає вимогам Дія Сіті, і крок закриття донарахував ПДФО з \
                        пільгових доходів спеціалістів за рахунок резидента",
            norm: DIIA_SURCHARGE,
            fix: PAY_SURCHARGE,
        },
        /// The ESV surcharge of a month that does not comply or has the tax debt.
        DiiaEsvSurcharge = "payroll.diia_esv_surcharge" => NoticeSpec {
            label: "Донараховано ЄСВ з фактичної бази спеціалістів",
            kind: NoticeKind::Warning,
            condition: "Місяць не відповідає вимогам Дія Сіті або позначений податковим боргом, і \
                        ЄСВ з фактичної бази більший за мінімальний страховий внесок",
            norm: DIIA_SURCHARGE,
            fix: PAY_SURCHARGE,
        },
        /// The minimum contribution charged by the payroll is above the ordinary ESV.
        DiiaEsvStorno = "payroll.diia_esv_storno" => NoticeSpec {
            label: "ЄСВ спеціалістів зменшено до фактичної бази",
            kind: NoticeKind::Warning,
            condition: "Місяць не відповідає вимогам Дія Сіті або позначений податковим боргом, а \
                        нарахований мінімальний страховий внесок більший за ЄСВ з фактичної бази",
            norm: NoticeNorm::law("Закон № 2464-VI", "ч. 14¹, абз. 3 ч. 5 ст. 8"),
            fix: Fix::report(
                "payroll.tax_report",
                "У Д1 база й ЄСВ спеціалістів за місяць — фактичні; переплачений ЄСВ зараховується в рахунок наступних платежів",
            ),
        },
        /// The month meets the requirements.
        DiiaCompliant = "payroll.diia_compliant" => NoticeSpec {
            label: "Вимоги Дія Сіті за місяць виконано",
            kind: NoticeKind::Info,
            condition: "Середньомісячна винагорода й кількість спеціалістів місяця відповідають \
                        вимогам Дія Сіті або відповідність встановлено вручну",
            norm: DIIA_CONDITIONS,
            fix: Fix::Informational,
        },
        /// The preferential income of a specialist exceeds the annual limit.
        DiiaLimitExceeded = "payroll.diia_limit_exceeded" => NoticeSpec {
            label: "Перевищено річний ліміт пільгового доходу спеціаліста Дія Сіті",
            kind: NoticeKind::Warning,
            condition: "Пільговий дохід спеціаліста з початку року перевищує річний ліміт у євро",
            norm: NoticeNorm::law("ПКУ", "пп. 170.14¹.3"),
            fix: Fix::report(
                "payroll.diia_city_limit",
                "Відкрийте звіт «Дія Сіті: річний ліміт доходу спеціалістів для ПДФО 5 %»: дохід понад ліміт оподатковується за загальними ставками",
            ),
        },
        /// December of the transition period with months below 9 specialists.
        DiiaTransitionEnd = "payroll.diia_transition_end" => NoticeSpec {
            label: "Перехідний період закінчується з невиконаною вимогою щодо спеціалістів",
            kind: NoticeKind::Warning,
            condition: "Закривається грудень, останній місяць перехідного періоду, і серед \
                        жовтня–грудня є місяці, де виконано вимогу 1 200 €, але не вимогу щодо \
                        кількості спеціалістів",
            norm: DIIA_TRANSITION,
            fix: Fix::document(
                "hr.hire",
                "Якщо в січні буде не менше 9 спеціалістів, донарахування не буде",
            ),
        },
        /// January after the transition period meets the headcount.
        DiiaTransitionMet = "payroll.diia_transition_met" => NoticeSpec {
            label: "Після перехідного періоду вимогу щодо спеціалістів виконано",
            kind: NoticeKind::Info,
            condition: "Закривається січень після перехідного періоду, у ньому вимогу щодо \
                        кількості спеціалістів виконано, а в останніх трьох місяцях періоду — ні",
            norm: DIIA_TRANSITION,
            fix: Fix::Informational,
        },
        /// January after the transition period surcharges the last three months.
        DiiaTransitionSurcharge = "payroll.diia_transition_surcharge" => NoticeSpec {
            label: "Донарахування за останні місяці перехідного періоду",
            kind: NoticeKind::Warning,
            condition: "Закривається січень після перехідного періоду, вимогу щодо кількості \
                        спеціалістів і далі не виконано, і за місяці невідповідності жовтня–грудня \
                        донараховано ПДФО чи ЄСВ",
            norm: DIIA_TRANSITION,
            fix: PAY_SURCHARGE,
        },
        /// The reserve is off for an employer that must keep it.
        VacationReserveOff = "payroll.vacation_reserve_off" => NoticeSpec {
            label: "Забезпечення виплат відпусток не створюється",
            kind: NoticeKind::Warning,
            condition: "Облікова політика не створює забезпечення виплат відпусток, організація — \
                        роботодавець, не мікропідприємство в році закриття, і в місяці є фонд \
                        оплати праці",
            norm: NoticeNorm::Reading,
            fix: Fix::policy(
                "payroll.vacationReserve",
                "Увімкніть «Забезпечення виплат відпусток (471)» в обліковій політиці або вкажіть у картці організації категорію «Мікропідприємство»",
            ),
        },
        /// An existing reserve balance is used until it is spent.
        VacationReserveBalanceUsed = "payroll.vacation_reserve_balance_used" => NoticeSpec {
            label: "Використовується залишок забезпечення відпусток",
            kind: NoticeKind::Info,
            condition: "Забезпечення виплат відпусток не створюється, а на рахунку 471 є залишок, \
                        створений раніше",
            norm: NoticeNorm::Reading,
            fix: Fix::Informational,
        },
        /// The month's reserve is accrued.
        VacationReserveAccrued = "payroll.vacation_reserve_accrued" => NoticeSpec {
            label: "Нараховано забезпечення виплат відпусток",
            kind: NoticeKind::Info,
            condition: "Облікова політика створює забезпечення, і відсоток від фонду оплати праці \
                        місяця дає суму, більшу за нуль",
            norm: RESERVE_NORM,
            fix: Fix::Informational,
        },
        /// The reserve inventory as of 31 December.
        VacationReserveInventoryResult = "payroll.vacation_reserve_inventory_result" => NoticeSpec {
            label: "Інвентаризація забезпечення виплат відпусток",
            kind: NoticeKind::Info,
            condition: "Закривається грудень, а облікова політика створює забезпечення виплат \
                        відпусток",
            norm: NoticeNorm::law(
                "Положення про інвентаризацію, наказ Мінфіну № 879; НП(С)БО 11",
                "розд. III п. 8.2, 8.6 Положення № 879; п. 17 НП(С)БО 11",
            ),
            fix: Fix::Informational,
        },
        /// The reserve introduced in the course of the accounting: the need of the past.
        VacationReserveInitial = "payroll.vacation_reserve_initial" => NoticeSpec {
            label: "Початкове забезпечення виплат відпусток",
            kind: NoticeKind::Info,
            condition: "Забезпечення виплат відпусток уперше створюється з місяця закриття, а \
                        працівники мають невикористані дні відпусток",
            norm: NoticeNorm::Reading,
            fix: Fix::Informational,
        },
        /// The vacation pay of the month above the balance of 471.
        VacationReserveExcess = "payroll.vacation_reserve_excess" => NoticeSpec {
            label: "Оплата відпусток перевищила залишок забезпечення",
            kind: NoticeKind::Info,
            condition: "Відпускні й компенсації відпусток місяця з ЄСВ більші за кредитовий \
                        залишок рахунку 471: різниця — на витрати місяця",
            norm: NoticeNorm::Reading,
            fix: Fix::Informational,
        },
    }
}
