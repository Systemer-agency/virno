//! Notices of the accounting core's closing (the framework is [`crate::notice`]): diagnostics of
//! the core steps (`period_checks`, `fx_revaluation`, `class8_writeoff`, `close_income_expense`,
//! `close_79`), of the orchestrator (a failed step, a rule of the books that the closing's rows
//! would break, the closing of the year), and of a step that runs only because its area has data.
//! The notices the platform itself gives (a step skipped with a reason, a stored document behind
//! its data) are in [`crate::platform::notices`].
//!
//! A diagnostic whose severity depends on an accounting policy option has two codes, each with its
//! own condition (`engine.negative_stock`: a warning, if the policy allows negative stock;
//! `engine.negative_stock_blocked`: an error otherwise).

use crate::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

/// П(С)БО 21: monetary items in a foreign currency are stated at the NBU rate on the balance sheet
/// date.
const PSBO21: NoticeNorm = NoticeNorm::law(
    "НП(С)БО 21 «Вплив змін валютних курсів», наказ Мінфіну від 10.08.2000 № 193",
    "п. 7, 8",
);
/// Інструкція № 291: classes 7 and 9 → 79 → 44.
const RESULT_291: NoticeNorm = NoticeNorm::law(
    "Інструкція про застосування Плану рахунків, наказ Мінфіну від 30.11.1999 № 291",
    "рахунки 79, 44",
);
/// НП(С)БО 9: what is written off is what was received.
const NPSBO9: NoticeNorm = NoticeNorm::law("НП(С)БО 9 «Запаси»", "п. 16");
/// Money cannot go below zero (a bank account with an overdraft may go down to its limit).
const MONEY_291: NoticeNorm = NoticeNorm::law(
    "Інструкція про застосування Плану рахунків, наказ Мінфіну від 30.11.1999 № 291; Положення про ведення касових операцій, постанова НБУ від 29.12.2017 № 148",
    "рахунки 30, 31",
);

/// The action of a negative balance of stock: the card of 281 shows the movements.
const STOCK_FIX: Fix = Fix::report(
    "account_card",
    "Перевірте надходження та списання товару; проведіть надходження датою, не пізнішою за списання",
);
/// The fix action for a negative money balance.
const CASH_FIX: Fix = Fix::report(
    "account_card",
    "Перевірте дати й суми надходжень і списань коштів, виправте документи та перезакрийте місяць",
);

crate::notices! {
    /// The closing notices of the accounting core.
    pub enum EngineClosingNotice {
        /// No currency rate on or before the revaluation day: the step stops.
        FxRateMissing = "engine.fx_rate_missing" => NoticeSpec {
            label: "Немає курсу валюти для переоцінки",
            kind: NoticeKind::Error,
            condition: "На рахунку є залишок в іноземній валюті, а курсу НБУ цієї валюти на \
                        останній день місяця чи раніше немає",
            norm: PSBO21,
            fix: Fix::method(
                "rates.set",
                "Задайте курс валюти на останній день місяця в розділі «Курси валют» і повторіть закриття",
            ),
        },
        /// The rate is older than the month: the revaluation took the last known one.
        FxRateStale = "engine.fx_rate_stale" => NoticeSpec {
            label: "Курс валюти на дату балансу застарів",
            kind: NoticeKind::Warning,
            condition: "Курсу НБУ валюти залишку на дату балансу немає, а останній відомий курс \
                        встановлено раніше за останній робочий день перед цією датою",
            norm: PSBO21,
            fix: Fix::method(
                "rates.set",
                "Перевірте курс валюти на останній день місяця і за потреби додайте його, потім перезакрийте місяць",
            ),
        },
        /// The revaluation of foreign currency balances: their number and the differences.
        FxRevalued = "engine.fx_revalued" => NoticeSpec {
            label: "Валютні залишки переоцінено",
            kind: NoticeKind::Info,
            condition: "Крок переоцінки записав хоча б одну курсову різницю",
            norm: PSBO21,
            fix: Fix::Informational,
        },
        /// A module step runs only because its area has data, although the card switches the area
        /// off: it runs and says so.
        ClosingAreaDataDespiteProfile = "engine.closing_area_data_despite_profile" => NoticeSpec {
            label: "Є дані ділянки, вимкненої в картці організації",
            kind: NoticeKind::Warning,
            condition: "Ділянку обліку вимкнено в картці організації (або вона не застосовується \
                        за податковим статусом), а в місяці є її дані — крок закриття виконано за \
                        даними",
            norm: NoticeNorm::Program {
                reason: "Застосовність кроку не прибирає даних, які вже є в обліку: крок \
                         виконується, а бухгалтер бачить, що ділянку вимкнено",
            },
            fix: Fix::catalog(
                "organization",
                "Увімкніть ділянку в картці організації або перевірте, чи дані ділянки введено правильно",
            ),
        },
        /// A month of the year failed, so the year closing stops there.
        YearMonthFailed = "engine.year_month_failed" => NoticeSpec {
            label: "Рік не закрито: місяць не закрився",
            kind: NoticeKind::Error,
            condition: "Під час закриття року один з місяців не закрився через помилку кроку",
            norm: NoticeNorm::Program {
                reason: "Рік закривається помісячно по черзі: місяць з помилкою зупиняє закриття \
                         наступних",
            },
            fix: Fix::method(
                "closing.year.close",
                "Перегляньте діагностику кроків цього місяця, виправте причини й повторіть закриття року",
            ),
        },
        /// The accounting of the year starts after January.
        YearStartedLater = "engine.year_started_later" => NoticeSpec {
            label: "Рік закривається не з січня",
            kind: NoticeKind::Info,
            condition: "Перший закритий місяць року — пізніше за січень: облік розпочато \
                        посеред року або попередні місяці не закривались",
            norm: NoticeNorm::Program {
                reason: "Бухгалтер бачить, з якого місяця закрито рік і чому місяців до нього \
                         немає",
            },
            fix: Fix::Informational,
        },
        /// Classes 7, 9 and 79 have no balance at the end of the year.
        YearResultClosed = "engine.year_result_closed" => NoticeSpec {
            label: "Фінансовий результат року закрито",
            kind: NoticeKind::Info,
            condition: "Після закриття всіх місяців року рахунки класів 7, 9 і рахунок 79 на \
                        кінець року не мають сальдо",
            norm: RESULT_291,
            fix: Fix::Informational,
        },
        /// Classes 7, 9 or 79 keep a balance at the end of the year.
        YearResultNotClosed = "engine.year_result_not_closed" => NoticeSpec {
            label: "Фінансовий результат року не закрито",
            kind: NoticeKind::Error,
            condition: "Після закриття всіх місяців року рахунок класу 7, 9 чи рахунок 79 на \
                        кінець року має сальдо",
            norm: RESULT_291,
            fix: Fix::method("closing.month.close", "Перезакрийте грудень"),
        },
        /// The month has expenses both on class 8 and straight on 23, 91–94.
        Class8Mixed = "engine.class8_mixed" => NoticeSpec {
            label: "Витрати місяця за двома схемами",
            kind: NoticeKind::Warning,
            condition: "У місяці є дебетові обороти рахунків класу 8 і водночас первинні витрати, \
                        проведені прямо на 23, 91–94 (не списанням класу 8)",
            norm: NoticeNorm::Reading,
            fix: Fix::policy(
                "costs.scheme",
                "Проводьте первинні витрати місяця за однією схемою облікової політики; документи, проведені до її зміни, перепроведіть",
            ),
        },
        /// A class 8 balance written off according to the expense mapping.
        Class8Mapped = "engine.class8_mapped" => NoticeSpec {
            label: "Витрати класу 8 списано за відповідністю",
            kind: NoticeKind::Info,
            condition: "Залишок рахунку класу 8 без рахунку витрат проводки списано на 23, 91–94 \
                        за довідником «Відповідність витрат класу 8», рахунком підрозділу чи \
                        статті",
            norm: NoticeNorm::Reading,
            fix: Fix::Informational,
        },
        /// A class 8 balance that the step cannot write off.
        Class8NotMapped = "engine.class8_not_mapped" => NoticeSpec {
            label: "Не визначено рахунок списання витрат класу 8",
            kind: NoticeKind::Warning,
            condition: "Залишок рахунку класу 8 не має рахунку витрат проводки, а стаття витрат \
                        і підрозділ не мають відповідності",
            norm: NoticeNorm::Reading,
            fix: Fix::method(
                "costs.mapping.set",
                "Вкажіть статтю витрат у проводці або рядок «Відповідності витрат класу 8» з дати (стаття, підрозділ → 23, 91–94) і закрийте місяць ще раз",
            ),
        },
        /// The policy keeps class 9 only, yet class 8 has expenses.
        Class8NotKept = "engine.class8_not_kept" => NoticeSpec {
            label: "Витрати на класі 8 за політикою «Лише клас 9»",
            kind: NoticeKind::Warning,
            condition: "Облікова політика — «Лише клас 9», а залишок рахунків класу 8 списано за \
                        відповідністю",
            norm: NoticeNorm::Reading,
            fix: Fix::policy(
                "costs.scheme",
                "Відображайте витрати на рахунках 23, 91–94 або оберіть в обліковій політиці «Класи 8 і 9»",
            ),
        },
        /// The step wrote class 8 off.
        Class8WrittenOff = "engine.class8_written_off" => NoticeSpec {
            label: "Витрати за елементами списано",
            kind: NoticeKind::Info,
            condition: "Крок списав залишки рахунків класу 8 на 23, 91–94",
            norm: NoticeNorm::Reading,
            fix: Fix::Informational,
        },
        /// The policy closes 79 to 44 at the end of the year.
        Close79Yearly = "engine.close79_yearly" => NoticeSpec {
            label: "Рахунок 79 закривається наприкінці року",
            kind: NoticeKind::Info,
            condition: "Місяць не грудень, а облікова політика не закриває рахунок 79 щомісяця",
            norm: RESULT_291,
            fix: Fix::Informational,
        },
        /// 79 closed to 441 or 442.
        ResultClosed = "engine.result_closed" => NoticeSpec {
            label: "Фінансовий результат віднесено на 44",
            kind: NoticeKind::Info,
            condition: "Рахунок 79 мав сальдо і його закрито на 441 чи 442",
            norm: RESULT_291,
            fix: Fix::Informational,
        },
        /// Classes 7 and 9 closed to 79.
        IncomeExpenseClosed = "engine.income_expense_closed" => NoticeSpec {
            label: "Доходи й витрати закрито на 79",
            kind: NoticeKind::Info,
            condition: "Рахунки класів 7 і 9 мали сальдо і їх закрито на 79",
            norm: RESULT_291,
            fix: Fix::Informational,
        },
        /// The month is closed before its last day.
        PeriodNotEnded = "engine.period_not_ended" => NoticeSpec {
            label: "Місяць ще не завершився",
            kind: NoticeKind::Warning,
            condition: "Останній день місяця, що закривається, пізніше за сьогодні",
            norm: NoticeNorm::Program {
                reason: "Закриття фіксує стан обліку на кінець місяця; документи, введені \
                         пізніше, потребуватимуть перезакриття",
            },
            fix: Fix::method(
                "closing.month.close",
                "Закривайте місяць після введення всіх його документів",
            ),
        },
        /// A draft of the month; only the first twenty are listed.
        DocumentNotPosted = "engine.document_not_posted" => NoticeSpec {
            label: "Документ місяця не проведено",
            kind: NoticeKind::Warning,
            condition: "У місяці є чернетка документа, що проводиться (не позначена на \
                        вилучення); зауважень по одному — не більше двадцяти",
            norm: NoticeNorm::Program {
                reason: "Чернетка не формує проводок і не впливає на результати закриття",
            },
            fix: Fix::method(
                "doc.post",
                "Проведіть документ або позначте його на вилучення, потім перезакрийте місяць",
            ),
        },
        /// More than twenty drafts: the rest in one line.
        DocumentsNotPosted = "engine.documents_not_posted" => NoticeSpec {
            label: "Ще непроведені документи місяця",
            kind: NoticeKind::Warning,
            condition: "Чернеток документів у місяці понад двадцять: решта — одним зауваженням з \
                        кількістю",
            norm: NoticeNorm::Program {
                reason: "Чернетка не формує проводок і не впливає на результати закриття",
            },
            fix: Fix::method(
                "doc.list",
                "Відкрийте журнал документів з відбором «Чернетки» за цей місяць",
            ),
        },
        /// A negative balance of stock at the end of the month, the policy allows it.
        NegativeStock = "engine.negative_stock" => NoticeSpec {
            label: "Від'ємний залишок запасів",
            kind: NoticeKind::Warning,
            condition: "На кінець місяця залишок товару на складі від'ємний, а облікова політика \
                        дозволяє від'ємні залишки запасів на цьому складі (лише роздрібному)",
            norm: NPSBO9,
            fix: STOCK_FIX,
        },
        /// A negative balance of stock at the end of the month, the policy does not allow it.
        NegativeStockBlocked = "engine.negative_stock_blocked" => NoticeSpec {
            label: "Від'ємний залишок запасів не дозволено",
            kind: NoticeKind::Error,
            condition: "На кінець місяця залишок товару на складі від'ємний, а облікова політика \
                        від'ємних залишків запасів на цьому складі не дозволяє (дозволяє лише на \
                        роздрібному)",
            norm: NPSBO9,
            fix: STOCK_FIX,
        },
        /// Money below its floor at the end of the month.
        NegativeCash = "engine.negative_cash" => NoticeSpec {
            label: "Від'ємний залишок коштів",
            kind: NoticeKind::Error,
            condition: "На кінець місяця залишок коштів у касі чи на рахунку менший за нуль, а \
                        банківського рахунку з овердрафтом — менший за мінус ліміт овердрафту",
            norm: MONEY_291,
            fix: CASH_FIX,
        },
        /// Stock was negative inside the month and recovered, the policy allows it.
        NegativeStockWithinMonth = "engine.negative_stock_within_month" => NoticeSpec {
            label: "Від'ємний залишок запасів усередині місяця",
            kind: NoticeKind::Warning,
            condition: "Усередині місяця залишок товару на складі був від'ємним і відновився до \
                        його кінця, а облікова політика дозволяє від'ємні залишки запасів на цьому складі \
                        (лише роздрібному)",
            norm: NPSBO9,
            fix: Fix::report(
                "account_card",
                "Відкрийте документ, після якого залишок став від'ємним, і проведіть надходження датою, не пізнішою за списання",
            ),
        },
        /// Stock was negative inside the month and recovered, the policy does not allow it.
        NegativeStockWithinMonthBlocked = "engine.negative_stock_within_month_blocked" => NoticeSpec {
            label: "Від'ємний залишок запасів усередині місяця не дозволено",
            kind: NoticeKind::Error,
            condition: "Усередині місяця залишок товару на складі був від'ємним і відновився до \
                        його кінця, а облікова політика від'ємних залишків запасів на цьому складі не \
                        дозволяє (дозволяє лише на роздрібному)",
            norm: NPSBO9,
            fix: Fix::report(
                "account_card",
                "Відкрийте документ, після якого залишок став від'ємним, і проведіть надходження датою, не пізнішою за списання",
            ),
        },
        /// Money was below its floor inside the month and recovered.
        NegativeCashWithinMonth = "engine.negative_cash_within_month" => NoticeSpec {
            label: "Від'ємний залишок коштів усередині місяця",
            kind: NoticeKind::Error,
            condition: "Усередині місяця залишок коштів у касі чи на рахунку був меншим за нуль \
                        (банківського рахунку з овердрафтом — за мінус ліміт) і відновився до \
                        кінця місяця",
            norm: MONEY_291,
            fix: Fix::report(
                "account_card",
                "Відкрийте документ, після якого залишок став від'ємним, і виправте дати чи суми надходжень і списань коштів",
            ),
        },
    }
}
