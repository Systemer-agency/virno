//! The catalogue of the `statements` module's notices (the framework is `engine::notice`),
//! registered by `crate::register`: diagnostics of the forms and of the financial statement
//! package, checks of the statements at year closing, the warning on the organization card and the
//! remarks on DPS form packages; the statistical survey № 1-підприємництво is in [`survey`].

pub mod category;
pub mod survey;

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

/// The program's reason for the arithmetic checks of a form: a form whose figures do not add up is
/// not filed.
const FORM_ARITHMETIC: NoticeNorm = NoticeNorm::law(
    "НП(С)БО 1; наказ Мінфіну від 11.04.2013 № 476",
    "додаток 1 (форми); контрольні співвідношення показників",
);
/// Previous-year comparatives and error corrections.
const NPSBO6: NoticeNorm = NoticeNorm::law("НП(С)БО 6", "п. 4");
/// The cash flows by the activities.
const NPSBO1_CASH_FLOW: NoticeNorm = NoticeNorm::law("НП(С)БО 1", "розд. I; додаток 1, форма № 3");
/// The data «до початку обліку» of the year.
const MIG_Q5: NoticeNorm = NoticeNorm::Reading;
/// The first year of the books: the column «на початок» is the opening balances.
const FS_Q33: NoticeNorm = NoticeNorm::Reading;
/// The «other» line absorbs the rounding difference of a total.
const FS_Q6: NoticeNorm = NoticeNorm::Reading;

/// Enter the comparatives of a form.
const COMPARATIVES_SET: Fix = Fix::method(
    "statements.comparatives.set",
    "Перевірте й за потреби внесіть порівняльні показники форми",
);
/// A contract's type of activity.
const CONTRACT_ACTIVITY: Fix = Fix::field(
    "contract",
    "activity",
    "Вкажіть у картці договору вид діяльності: інвестиційна — для необоротних активів, фінансова — для позик і внесків до капіталу",
);
/// The cash flow item of a payment.
const CASH_FLOW_ITEM: Fix = Fix::field_with(
    engine::caps::Cap::MoneyPayment(engine::cash::HolderKind::Bank).code(),
    "cashFlowItem",
    "Вкажіть статтю руху грошових коштів у документі банку чи каси",
);

engine::notices! {
    /// The notices of the module `statements`.
    pub enum StatementsNotice {
        /// Social charges in section III of form № 2 (line 2510, by the elements of the expense
        /// accounts) are the contributions charged to expenses (Кт 65) plus the ESV part of the
        /// vacation provision (Кт 471): the rule of the package `statements.elements_match_nature`.
        ElementsMatchNature = "statements.elements_match_nature" => NoticeSpec {
            label: "Відрахування на соціальні заходи не дорівнюють ЄСВ на витрати",
            kind: NoticeKind::Warning,
            condition: "Відрахування на соціальні заходи за елементами витрат (рядок 2510 форми \
                        № 2) не дорівнюють ЄСВ, віднесеному на витрати (Кт 65), разом з \
                        ЄСВ-частиною нарахованого забезпечення відпусток (Кт 471)",
            norm: NoticeNorm::law(
                "НП(С)БО 16 «Витрати»; НП(С)БО 1, додаток 1, форма № 2",
                "НП(С)БО 16 п. 24; форма № 2 розділ III, рядок 2510",
            ),
            fix: Fix::report(
                "account_card",
                "Перевірте проводки Кт 65 і Кт 471 за рік: ЄСВ на витрати — Дт 82 (23, 91–94) Кт 651, ЄСВ-частина забезпечення відпусток — Дт 82 Кт 471",
            ),
        },
        /// B1 of the closing: the balance sheet balances.
        BalanceOk = "statements.balance_ok" => NoticeSpec {
            label: "Баланс сходиться",
            kind: NoticeKind::Info,
            condition: "Підсумок активу балансу (рядок 1300) на кінець періоду дорівнює підсумку \
                        пасиву (рядок 1900)",
            norm: FORM_ARITHMETIC,
            fix: Fix::Informational,
        },
        /// B1, B9: the imbalance equals the balance of the auxiliary account 00, so the opening
        /// entries are unbalanced.
        BalanceOpeningUnbalanced = "statements.balance_opening_unbalanced" => NoticeSpec {
            label: "Баланс не сходиться через сальдо рахунку 00",
            kind: NoticeKind::Warning,
            condition: "Актив балансу не дорівнює пасиву, і різниця дорівнює сальдо допоміжного \
                        рахунку 00 (введені залишки не збалансовані)",
            norm: FORM_ARITHMETIC,
            fix: Fix::document(
                "opening_balance",
                "Виправте документи «Введення залишків», щоб сальдо рахунку 00 стало нульовим",
            ),
        },
        /// X2: line 2350 equals the change of 44 with the distributions of the profit.
        Line2350Ok = "statements.line2350_ok" => NoticeSpec {
            label: "Рядок 2350 дорівнює зміні рахунку 44",
            kind: NoticeKind::Info,
            condition: "Фінансовий результат закрито на рахунок 44 на початок і кінець періоду, і \
                        рядок 2350 дорівнює зміні рахунку 44 разом з розподілом прибутку",
            norm: NoticeNorm::law("НП(С)БО 1", "додаток 1, форма № 2 (р. 2350), форма № 1 (р. 1420)"),
            fix: Fix::Informational,
        },
        /// X2 fails: operations on 44 other than the closing and the distributions.
        Line2350Mismatch = "statements.line2350_mismatch" => NoticeSpec {
            label: "Рядок 2350 не дорівнює зміні рахунку 44",
            kind: NoticeKind::Warning,
            condition: "Фінансовий результат закрито на рахунок 44 на початок і кінець періоду, а \
                        рядок 2350 не дорівнює ні зміні рахунку 44, ні цій зміні разом з \
                        розподілом прибутку",
            norm: NoticeNorm::law("НП(С)БО 1", "додаток 1, форма № 2 (р. 2350), форма № 1 (р. 1420)"),
            fix: Fix::report("account_card", "Перевірте картку рахунку 44 за період"),
        },
        /// X2 does not apply: the result is not closed to 44.
        Line2350NotApplicable = "statements.line2350_not_applicable" => NoticeSpec {
            label: "Контроль рядка 2350 не застосовується",
            kind: NoticeKind::Info,
            condition: "Фінансовий результат на початок або кінець періоду ще не закрито на \
                        рахунок 44 (рахунки класів 7, 9 мають сальдо)",
            norm: NoticeNorm::law("НП(С)БО 1", "додаток 1, форма № 2 (р. 2350), форма № 1 (р. 1420)"),
            fix: Fix::Informational,
        },
        /// a credit balance of an active account of classes 1–6 mapped to a single
        /// asset line.
        NegativeAssetBalance = "statements.negative_asset_balance" => NoticeSpec {
            label: "Від'ємний залишок активу",
            kind: NoticeKind::Error,
            condition: "Активний рахунок класів 1–6, залишок якого показують в одному рядку \
                        активу, має кредитове сальдо на дату балансу",
            norm: NoticeNorm::Program {
                reason: "Актив не буває від'ємним: кредитове сальдо активного рахунку — помилка обліку, і таку звітність не затверджують",
            },
            fix: Fix::report(
                "account_card",
                "Перевірте картку рахунку за аналітикою; звітність можна сформувати, але не затвердити",
            ),
        },
        /// a balance of 39 without a schedule: the part beyond twelve months is unknown and
        /// the whole balance stays in the current assets (line 1170, 1190 of form № 1-мс).
        DeferredWithoutTerm = "statements.deferred_without_term" => NoticeSpec {
            label: "Витрати майбутніх періодів без строку списання",
            kind: NoticeKind::Info,
            condition: "На рахунку 39 є залишок без об'єкта розподілу в часі або за об'єктом, у \
                        картці якого немає строку списання: балансу невідомо, яку частину спишуть \
                        пізніше ніж через 12 місяців після дати балансу",
            norm: NoticeNorm::law("НП(С)БО 1", "розд. I п. 3 (оборотні й необоротні активи)"),
            fix: Fix::field(
                "deferral",
                "writeOffMonths",
                "Вкажіть у картці об'єкта розподілу в часі місяць початку й строк списання, а в проводках рахунку 39 — цей об'єкт",
            ),
        },
        /// the turnovers or the cash flows «до початку обліку» are in the form.
        PreStartIncluded = "statements.pre_start_included" => NoticeSpec {
            label: "Включено дані до початку обліку",
            kind: NoticeKind::Info,
            condition: "Форма за рік, облік якого в програмі почато після 1 січня, включає обороти \
                        чи рух коштів з документа «Обороти до початку обліку»",
            norm: MIG_Q5,
            fix: Fix::Informational,
        },
        /// A line of the form filled by hand.
        ManualLine = "statements.manual_line" => NoticeSpec {
            label: "Рядок введено вручну",
            kind: NoticeKind::Info,
            condition: "Рядок форми, який облік не заповнює, бухгалтер увів вручну з причиною",
            norm: NoticeNorm::Program {
                reason: "Бухгалтер бачить, які рядки форми — не з обліку, а введені ним",
            },
            fix: Fix::Informational,
        },
        /// НП(С)БО 24 п. 15: the events after the balance date until the approval change the
        /// earnings per share.
        EpsEventsUntilApproval = "statements.eps_events_until_approval" => NoticeSpec {
            label: "Прибуток на акцію змінять події до затвердження звітності",
            kind: NoticeKind::Warning,
            condition: "Звітність за період ще не затверджено, а сьогодні вже після кінця періоду: \
                        прибуток на акцію враховує дроблення й консолідацію акцій лише до сьогодні",
            norm: NoticeNorm::law("НП(С)БО 24", "п. 15"),
            fix: Fix::method(
                "statements.approve",
                "Затвердіть звітність: після затвердження показник не змінюється",
            ),
        },
        /// the «Середня кількість працівників» of the card differs from the personnel
        /// records of the year.
        EmployeesCardDiffers = "statements.employees_card_differs" => NoticeSpec {
            label: "Кількість працівників картки відрізняється від кадрових даних",
            kind: NoticeKind::Warning,
            condition: "Середня кількість працівників у картці організації відрізняється від \
                        середньої кількості за кадровими даними року (річний баланс)",
            norm: NoticeNorm::Reading,
            fix: Fix::field(
                "organization",
                "employees",
                "Виправте поле «Середня кількість працівників» у картці організації (розділ «Звітність») або перевірте кадрові дані",
            ),
        },
        /// The year is not closed, so line 1420 includes the open accounts of classes 7–9.
        YearNotClosed = "statements.year_not_closed" => NoticeSpec {
            label: "Рік не закрито",
            kind: NoticeKind::Warning,
            condition: "Рахунки класів 7–9 на 31 грудня мають сальдо: рядок 1420 річного балансу \
                        включає незакритий результат",
            norm: NoticeNorm::law("Інструкція № 291", "рах. 79, 44"),
            fix: Fix::method(
                "closing.year.close",
                "Закрийте рік: рахунки класів 7 і 9 закриваються на 79, рахунок 79 — на 44",
            ),
        },
        /// the comparatives entered by another edition of the form.
        ComparativesSplitRequired = "statements.comparatives_split_required" => NoticeSpec {
            label: "Порівняльні показники треба розкласти за новим виданням форми",
            kind: NoticeKind::Error,
            condition: "Порівняльні показники форми введено за виданням, іншим, ніж видання, за \
                        яким складається звітність",
            norm: NoticeNorm::Program {
                reason: "Рядки нового видання форми не збігаються з рядками старого, тож показники треба розкласти",
            },
            fix: Fix::method(
                "statements.comparatives.set",
                "Введіть порівняльні показники за новим виданням форми",
            ),
        },
        /// the entered comparatives differ from the books, they take priority.
        ComparativesDifferFromLedger = "statements.comparatives_differ_from_ledger" => NoticeSpec {
            label: "Введені порівняльні показники відрізняються від обліку",
            kind: NoticeKind::Warning,
            condition: "Введений порівняльний показник рядка відрізняється від показника, який \
                        дає облік у програмі",
            norm: NoticeNorm::Program {
                reason: "Введені показники мають пріоритет над обліком, і бухгалтер бачить, де вони розходяться",
            },
            fix: COMPARATIVES_SET,
        },
        /// The totals of the comparative column recomputed by a new edition differ from the
        /// approved statements.
        ComparativesChanged = "statements.comparatives_changed" => NoticeSpec {
            label: "Підсумки порівняльної колонки відрізняються від затвердженої звітності",
            kind: NoticeKind::Warning,
            condition: "Звітність складається за новим виданням форми, і підсумки 1300, 1900 чи \
                        2350 порівняльної колонки, перераховані з обліку, відрізняються від \
                        затвердженої звітності попереднього року більш як на одиницю",
            norm: NPSBO6,
            fix: Fix::report(
                "statements.equity_statement",
                "Перевірте виправлення помилок минулих років: їх відображають у рядку 4010 форми № 4",
            ),
        },
        /// The figures of the previous year changed after the approval.
        ComparativeChangedAfterFiling = "statements.comparative_changed_after_filing" => NoticeSpec {
            label: "Показники попереднього року змінено після затвердження",
            kind: NoticeKind::Warning,
            condition: "Показник рядка попереднього року за обліком відрізняється від показника \
                        затвердженої звітності попереднього року",
            norm: NPSBO6,
            fix: Fix::report(
                "statements.equity_statement",
                "Якщо зміни — виправлення помилок, відобразіть їх у рядку 4010 форми № 4",
            ),
        },
        /// A rounding difference that no component of the line can absorb.
        RoundingResidual = "statements.rounding_residual" => NoticeSpec {
            label: "Різницю округлення не розподілено",
            kind: NoticeKind::Warning,
            condition: "Різницю округлення підсумкового рядка не вдалося розподілити між його \
                        складовими",
            norm: FS_Q6,
            fix: Fix::method(
                "statements.roundingAdjustment.set",
                "Скоригуйте округлення одного з рядків на ±1 вручну із зазначенням причини",
            ),
        },
        /// a manual correction of the rounding.
        RoundingAdjusted = "statements.rounding_adjusted" => NoticeSpec {
            label: "Округлення рядка скориговано вручну",
            kind: NoticeKind::Info,
            condition: "Бухгалтер скоригував округлення рядка на ±1 вручну із зазначенням причини",
            norm: NoticeNorm::Program {
                reason: "Бухгалтер бачить, де подане значення рядка відрізняється від арифметичного округлення з його волі",
            },
            fix: Fix::Informational,
        },
        /// A line absorbs the rounding difference of a total.
        RoundingDifference = "statements.rounding_difference" => NoticeSpec {
            label: "Рядок узяв різницю округлення підсумку",
            kind: NoticeKind::Info,
            condition: "Рядок подано на одиницю більше чи менше за його арифметичне округлення, \
                        щоб зійшовся підсумок",
            norm: FS_Q6,
            fix: Fix::Informational,
        },
        /// a control relation of the edition fails on a column of the books.
        ControlFailed = "statements.control_failed" => NoticeSpec {
            label: "Контрольне співвідношення форми не виконується",
            kind: NoticeKind::Error,
            condition: "Контрольне співвідношення рядків видання форми з видом «Помилка» не \
                        виконується в точних або поданих значеннях графи, яку дає облік (чи \
                        вступні залишки)",
            norm: FORM_ARITHMETIC,
            fix: Fix::method(
                "statements.check",
                "Перевірте рядки співвідношення за розшифровкою до рахунків і виправте облік",
            ),
        },
        /// a control relation fails on a column that is not of the books (entered,
        /// imported, a snapshot), or a control that only warns.
        ControlFailedEntered = "statements.control_failed_entered" => NoticeSpec {
            label: "Контрольне співвідношення введених показників не виконується",
            kind: NoticeKind::Warning,
            condition: "Контрольне співвідношення рядків видання форми не виконується в графі, \
                        показники якої введено, імпортовано чи взято з затвердженої звітності, \
                        або співвідношення, яке лише попереджає",
            norm: FORM_ARITHMETIC,
            fix: COMPARATIVES_SET,
        },
        /// An asset line came out negative.
        NegativeLine = "statements.negative_line" => NoticeSpec {
            label: "Від'ємний рядок активу",
            kind: NoticeKind::Warning,
            condition: "Рядок активу балансу, що не допускає від'ємного значення, у графі обліку \
                        вийшов від'ємним",
            norm: NoticeNorm::Program {
                reason: "Від'ємний рядок активу означає, що залишки рахунків рядка (наприклад, резерв сумнівних боргів і дебіторська заборгованість) записано не так",
            },
            fix: Fix::report(
                "account_card",
                "Перевірте сальдо рахунків рядка за аналітикою; для рядка 1125 — чи не більший резерв сумнівних боргів (38) за дебіторську заборгованість покупців",
            ),
        },
        /// A credit balance of a cash account.
        CashCreditBalance = "statements.cash_credit_balance" => NoticeSpec {
            label: "Кредитове сальдо грошового рахунку",
            kind: NoticeKind::Warning,
            condition: "Рахунок грошових коштів має кредитове сальдо на дату балансу",
            norm: NoticeNorm::Program {
                reason: "Грошові кошти не бувають від'ємними: кредитове сальдо — помилка обліку, через яку рядки 1166 і 1167 разом більші за рядок 1165",
            },
            fix: Fix::report(
                "account_card",
                "Знайдіть операцію, що дала кредитове сальдо (гроші списано раніше, ніж оприбутковано), і виправте облік",
            ),
        },
        /// the column «на початок звітного року» is the opening balances.
        YearStartFromOpening = "statements.year_start_from_opening" => NoticeSpec {
            label: "Графа на початок року — вступні залишки",
            kind: NoticeKind::Warning,
            condition: "Облік у програмі почато після 1 січня року, і графа «На початок звітного \
                        року» балансу показує вступні залишки, бо порівняльних показників на \
                        1 січня не внесено",
            norm: FS_Q33,
            fix: Fix::method(
                "statements.comparatives.import",
                "Внесіть порівняльні показники балансу на 1 січня або імпортуйте їх з XML поданої звітності",
            ),
        },
        /// Ст. 12-1 Закону № 996-XIV: a large enterprise draws up the IFRS statements.
        IfrsRequired = "statements.ifrs_required" => NoticeSpec {
            label: "Звітність складається за МСФЗ",
            kind: NoticeKind::Warning,
            condition: "Категорія підприємства за рік — велике",
            norm: NoticeNorm::law("Закон № 996-XIV", "ст. 12-1"),
            fix: Fix::method(
                "statements.category.set",
                "Складіть фінансову звітність за МСФЗ; якщо категорію визначено помилково — виправте її",
            ),
        },
        /// A movement of the equity without an item and with a correspondence that is not typical.
        EquityMovementUnclassified = "statements.equity_movement_unclassified" => NoticeSpec {
            label: "Зміну капіталу показано в рядку «Інші зміни в капіталі»",
            kind: NoticeKind::Warning,
            condition: "Проводка зміни власного капіталу не має статті руху капіталу, а її \
                        кореспонденція не типова — її показано в рядку 4290 «Інші зміни в \
                        капіталі»",
            norm: NoticeNorm::law("НП(С)БО 1", "додаток 1, форма № 4"),
            fix: Fix::document(
                "manual_operation",
                "Вкажіть у проводці статтю руху капіталу (аналітика «Стаття руху капіталу»)",
            ),
        },
        /// X6: line 4300 equals the balance at the end of the year, column by column.
        EquityEndMismatch = "statements.equity_end_mismatch" => NoticeSpec {
            label: "Капітал на кінець року не дорівнює балансу",
            kind: NoticeKind::Error,
            condition: "Рядок 4300 форми № 4 у графі не дорівнює відповідним рядкам власного \
                        капіталу балансу на кінець року",
            norm: NoticeNorm::law("НП(С)БО 1", "додаток 1, форма № 4 (р. 4300), форма № 1 (р. 1495)"),
            fix: Fix::report("account_card", "Перевірте картки рахунків 40–46 за рік"),
        },
        /// Wear of form № 5 without a card of a non-current asset.
        NotesWearWithoutCard = "statements.notes_wear_without_card" => NoticeSpec {
            label: "Знос без картки необоротного активу",
            kind: NoticeKind::Warning,
            condition: "Проводка зносу необоротних активів не має картки активу в аналітиці, тож \
                        її показано в типовому рядку форми № 5",
            norm: NoticeNorm::law("НП(С)БО 1", "додаток 1, форма № 5, розділ I"),
            fix: Fix::report(
                "account_card",
                "Вкажіть картку основного засобу (аналітика) у проводках зносу та у введенні залишків",
            ),
        },
        /// The settlements of a contract concern only non-current assets: investing activity.
        CashFlowContractInvesting = "statements.cash_flow_contract_investing" => NoticeSpec {
            label: "Рух коштів за договором показано в інвестиційній діяльності",
            kind: NoticeKind::Info,
            condition: "Розрахунки за договором стосуються лише необоротних активів, і рух коштів \
                        за ним показано в інвестиційній діяльності",
            norm: NPSBO1_CASH_FLOW,
            fix: CONTRACT_ACTIVITY,
        },
        /// A contract's settlements cover both non-current assets and other supplies.
        CashFlowContractMixed = "statements.cash_flow_contract_mixed" => NoticeSpec {
            label: "Договір і необоротних активів, і інших поставок",
            kind: NoticeKind::Warning,
            condition: "Розрахунки за договором стосуються і необоротних активів, і інших \
                        поставок, а вид діяльності договору не вказано, тож рух коштів за ним \
                        віднесено до операційної діяльності",
            norm: NPSBO1_CASH_FLOW,
            fix: Fix::field(
                "contract",
                "activity",
                "Оформіть необоротні активи окремим договором з видом діяльності «інвестиційна» або вкажіть статтю руху коштів інвестиційної діяльності в документі оплати",
            ),
        },
        /// the cash at the beginning of the year less the cash flows before the start
        /// came out negative.
        PreStartCashNegative = "statements.pre_start_cash_negative" => NoticeSpec {
            label: "Залишок коштів на початок року від'ємний",
            kind: NoticeKind::Error,
            condition: "Вступні залишки коштів мінус рух коштів до початку обліку дають від'ємний \
                        залишок коштів на 1 січня (рядок 3405 форми № 3)",
            norm: FS_Q33,
            fix: Fix::document(
                "pre_start_turnovers",
                "Перевірте вкладку «Рух коштів» документа «Обороти до початку обліку» і вступні залишки коштів",
            ),
        },
        /// A cash flow without an item: the line inferred by the correspondence.
        CashFlowItemInferred = "statements.cash_flow_item_inferred" => NoticeSpec {
            label: "Рядок руху коштів визначено за кореспонденцією",
            kind: NoticeKind::Info,
            condition: "Рух коштів не має статті руху грошових коштів, і його рядок форми № 3 \
                        визначено за кореспондуючим рахунком",
            norm: NPSBO1_CASH_FLOW,
            fix: CASH_FLOW_ITEM,
        },
        /// A cash flow without an item and without a typical correspondence.
        CashFlowItemMissing = "statements.cash_flow_item_missing" => NoticeSpec {
            label: "Рух коштів без статті показано в інших надходженнях чи витрачаннях",
            kind: NoticeKind::Warning,
            condition: "Рух коштів не має статті руху грошових коштів і типової кореспонденції, \
                        тож його показано в рядку 3095 «Інші надходження» чи 3190 «Інші \
                        витрачання»",
            norm: NPSBO1_CASH_FLOW,
            fix: CASH_FLOW_ITEM,
        },
        /// An internal transfer item whose corresponding account is not a cash account.
        CashFlowInternalMismatch = "statements.cash_flow_internal_mismatch" => NoticeSpec {
            label: "Стаття переказу між рахунками з іншою кореспонденцією",
            kind: NoticeKind::Warning,
            condition: "Рух коштів має статтю переказу між власними рахунками, а кореспондуючий \
                        рахунок — не рахунок грошових коштів",
            norm: NPSBO1_CASH_FLOW,
            fix: CASH_FLOW_ITEM,
        },
        /// X1: line 3415 equals line 1165 of the balance.
        CashFlowBalanceMismatch = "statements.cash_flow_balance_mismatch" => NoticeSpec {
            label: "Залишок коштів на кінець року не дорівнює балансу",
            kind: NoticeKind::Error,
            condition: "Рядок 3415 форми № 3 (чи 3-н) не дорівнює рядку 1165 балансу на кінець \
                        року",
            norm: NoticeNorm::law(
                "наказ Мінфіну від 11.04.2013 № 476",
                "ф. № 3, 3-н р. 3415 = ф. № 1 р. 1165",
            ),
            fix: Fix::report(
                "account_card",
                "Перевірте проводки рахунків грошових коштів (30, 31, 333–335, 351) за рік, вид діяльності в договорах і статті руху коштів у документах банку й каси",
            ),
        },
        /// Line 3195 of the indirect method differs from the direct one.
        IndirectMismatch = "statements.indirect_mismatch" => NoticeSpec {
            label: "Операційний рух коштів за непрямим методом не дорівнює прямому",
            kind: NoticeKind::Warning,
            condition: "Рядок 3195 форми № 3-н не дорівнює рядку 3195 за прямим методом",
            norm: NoticeNorm::law("НП(С)БО 1", "додаток 1, форма № 3, форма № 3-н"),
            fix: CONTRACT_ACTIVITY,
        },
        /// The warning of the organization card: the chosen set of statements is simpler than the
        /// category allows (ст. 11 Закону № 996-XIV, X12).
        FrameworkBelowCategory = "statements.framework_below_category" => NoticeSpec {
            label: "Склад звітності простіший, ніж дозволяє категорія",
            kind: NoticeKind::Warning,
            condition: "Склад фінансової звітності в картці юридичної особи простіший, ніж \
                        дозволяє категорія підприємства, визначена за поточний чи попередній рік, \
                        а категорію вручну не вказано",
            norm: NoticeNorm::law("Закон № 996-XIV", "ст. 11"),
            fix: Fix::field(
                "organization",
                "reportingFramework",
                "Оберіть склад звітності, який дозволяє категорія підприємства",
            ),
        },
        /// The statement package of a year whose books started after 1 January.
        MidYearPackage = "statements.mid_year_package" => NoticeSpec {
            label: "Звітність року показує обороти лише з початку обліку",
            kind: NoticeKind::Warning,
            condition: "Облік у програмі почато після 1 січня року звітного періоду, і форми \
                        пакета з оборотами (фінансові результати, рух коштів, власний капітал) не \
                        мають даних до початку обліку",
            norm: NoticeNorm::law("Закон № 996-XIV", "ч. 1 ст. 13"),
            fix: Fix::document(
                "pre_start_turnovers",
                "Внесіть обороти й рух коштів до початку обліку документом «Обороти до початку обліку»",
            ),
        },
        /// Interim statements filed separately go to the statistics authority (Порядок № 419).
        InterimSeparateFiling = "statements.interim_separate_filing" => NoticeSpec {
            label: "Квартальну звітність окремо подають органу статистики",
            kind: NoticeKind::Info,
            condition: "Пакет квартальної фінансової звітності подається окремо від декларації з \
                        податку на прибуток",
            norm: NoticeNorm::law("Порядок № 419; ПКУ", "Порядок № 419 п. 5 абз. 5; ПКУ п. 46.2"),
            fix: Fix::Informational,
        },
        /// The earnings and the dividends per share are not in the XML: whole numbers only.
        EpsNotInXml = "statements.eps_not_in_xml" => NoticeSpec {
            label: "Прибуток і дивіденди на акцію не передано в XML",
            kind: NoticeKind::Warning,
            condition: "Прибуток чи дивіденди на акцію (рядки 2610–2650) не нульові, а схема \
                        J0900207 допускає в них лише цілі числа",
            norm: NoticeNorm::Program {
                reason: "Схема ДПС не приймає гривень з копійками в цих рядках, і бухгалтер бачить, що їх у файлі немає",
            },
            fix: Fix::report(
                "statements.income_statement",
                "Перевірте рядки 2610–2650 у звіті про фінансові результати й подайте їх у паперовій формі, якщо вони потрібні",
            ),
        },
        /// A form in the package fails a control: the package is still filled, and it reports the
        /// error too.
        PackageStatementError = "statements.package_statement_error" => NoticeSpec {
            label: "Форма звітності пакета має помилку",
            kind: NoticeKind::Warning,
            condition: "Форма фінансової звітності, з якої заповнено пакет, має помилку \
                        (контрольне співвідношення, від'ємний залишок активу, капітал чи кошти на \
                        кінець року не дорівнюють балансу)",
            norm: FORM_ARITHMETIC,
            fix: Fix::method(
                "statements.check",
                "Відкрийте перевірку звітності, виправте помилки форми й заповніть пакет знову",
            ),
        },
    }
}

#[cfg(test)]
mod tests {
    use engine::notice::NoticeCatalog;

    use super::StatementsNotice;

    /// The package rule `statements.elements_match_nature` names its diagnostic by the code of
    /// the catalogue.
    #[test]
    fn the_package_rule_names_the_code_of_the_catalogue() {
        assert_eq!(
            crate::queries::compute::ELEMENTS_MATCH_NATURE,
            StatementsNotice::ElementsMatchNature.code()
        );
    }
}
