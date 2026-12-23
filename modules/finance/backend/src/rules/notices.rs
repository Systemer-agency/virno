//! The notice catalog of the `finance` module (framework: `engine::notice`), registered by
//! [`super::register`]: remarks of the closing steps (an overdue loan, a currency lease that cannot
//! be recognised) and warnings of the documents (the initial direct costs of a lessee before
//! 07.02.2023, the profit in a dividend decision of a resident of Дія Сіті).

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

/// НП(С)БО 21 п. 5: a foreign currency operation is recognised in hryvnias at the NBU rate on its
/// date.
const NPSBO21: NoticeNorm = NoticeNorm::law(
    "НП(С)БО 21 «Вплив змін валютних курсів», наказ Мінфіну від 10.08.2000 № 193",
    "п. 5, 6",
);

engine::notices! {
    /// The notices of the module `finance`.
    pub enum FinanceNotice {
        /// The step `finance.overdue`: the principal of payments past their due date is unpaid.
        LoanOverdue = "finance.loan_overdue" => NoticeSpec {
            label: "Прострочено погашення за договором",
            kind: NoticeKind::Warning,
            condition: "На кінець місяця за договором позики чи кредиту не сплачено тіло платежів \
                        графіка, строк яких минув",
            norm: NoticeNorm::law(
                "Інструкція про застосування Плану рахунків, наказ Мінфіну від 30.11.1999 № 291",
                "рахунок 60, субрахунки 605, 606",
            ),
            fix: Fix::document(
                "finance.schedule",
                "Сплатіть заборгованість або оформіть новий графік платежів (реструктуризацію)",
            ),
        },
        /// A foreign currency lease whose settlement account is not a currency account: the step
        /// `finance.lease_straight_line` stops.
        LeaseAccountNotCurrency = "finance.lease_account_not_currency" => NoticeSpec {
            label: "Рахунок розрахунків валютної оренди не валютний",
            kind: NoticeKind::Error,
            condition: "Договір операційної оренди в іноземній валюті, а рахунок розрахунків \
                        договору в плані рахунків бази не має ознаки валютного обліку",
            norm: NPSBO21,
            fix: Fix::field(
                "contract",
                "account",
                "Оберіть у договорі валютний рахунок розрахунків: орендарю — 685 або 632, орендодавцю — 377 або 362",
            ),
        },
        /// A lease in a foreign currency, and no rate of the currency at all: the step
        /// `finance.lease_straight_line` stops.
        FxRateMissing = "finance.fx_rate_missing" => NoticeSpec {
            label: "Немає курсу валюти оренди",
            kind: NoticeKind::Error,
            condition: "Договір операційної оренди в іноземній валюті, а для валюти договору не \
                        встановлено жодного курсу НБУ на останній день місяця чи раніше",
            norm: NPSBO21,
            fix: Fix::method(
                "rates.set",
                "Задайте курс валюти на останній день місяця в розділі «Курси валют» і повторіть закриття",
            ),
        },
        /// A lessee's initial direct costs included in the cost of the asset of a finance lease
        /// recognised before 07.02.2023 (the wording of НП(С)БО 14 by order № 468).
        LeaseDirectCostsBefore2023 = "finance.lease_direct_costs_before_2023" => NoticeSpec {
            label: "Первісні прямі витрати орендаря до 07.02.2023",
            kind: NoticeKind::Info,
            condition: "Фінансову оренду визнано датою до 07.02.2023, а на об'єкті оренди є \
                        первісні прямі витрати орендаря, включені у вартість активу (рахунок 152)",
            norm: NoticeNorm::law(
                "НП(С)БО 14 «Оренда» (до ред. наказу Мінфіну № 468); НП(С)БО 7 «Основні засоби»",
                "розд. II п. 1 абз. 2; п. 8",
            ),
            fix: Fix::Informational,
        },
        /// A resident of Дія Сіті on the special conditions decides on dividends from the profit of
        /// a year not on those conditions, without that year's object of taxation (п. 60 підрозд. 4
        /// розд. XX ПКУ).
        DividendsProfitObjectMissing = "finance.dividends_profit_object_missing" => NoticeSpec {
            label: "Не заповнено об'єкт оподаткування року прибутку",
            kind: NoticeKind::Warning,
            condition: "Резидент Дія Сіті на особливих умовах на дату рішення нараховує дивіденди з \
                        прибутку року, не всього на особливих умовах, а об'єкт оподаткування \
                        податком на прибуток того року не заповнено",
            norm: NoticeNorm::Reading,
            fix: Fix::field(
                "finance.dividends_accrual",
                "profitObject",
                "Заповніть об'єкт оподаткування (рядок 04 декларації з податку на прибуток за рік прибутку)",
            ),
        },
        /// Profit of the year the regime changed: only the dividends from the profit of the part on
        /// the general conditions reduce the base (a provisional decision).
        DividendsTransitionYear = "finance.dividends_transition_year" => NoticeSpec {
            label: "Дивіденди з прибутку року переходу",
            kind: NoticeKind::Warning,
            condition: "Резидент Дія Сіті на особливих умовах на дату рішення нараховує дивіденди з \
                        прибутку року, протягом якого режим оподаткування змінювався",
            norm: NoticeNorm::Reading,
            fix: Fix::field(
                "finance.dividends_accrual",
                "profitBeforeTransition",
                "Вкажіть за протоколом дивіденди з прибутку частини року на загальних умовах (не більше чистого прибутку цієї частини)",
            ),
        },
        /// The statement of the interest has rows: how a row and its segments are computed and
        /// rounded.
        InterestStatementRounding = "finance.interest_statement_rounding" => NoticeSpec {
            label: "Як пораховано відсотки довідки-розрахунку",
            kind: NoticeKind::Info,
            condition: "Довідка-розрахунок відсотків має рядки процентних періодів",
            norm: NoticeNorm::law("НП(С)БО 31 «Фінансові витрати»", "п. 4"),
            fix: Fix::Informational,
        },
        /// The lease disclosure includes a contract in a foreign currency: its figures are in
        /// hryvnias at the NBU rate of the disclosure date.
        LeaseDisclosureCurrencyRate = "finance.lease_disclosure_currency_rate" => NoticeSpec {
            label: "Договори оренди в іноземній валюті — у гривні за курсом НБУ",
            kind: NoticeKind::Info,
            condition: "Серед договорів розкриття оренди на дату є договір в іноземній валюті",
            norm: NoticeNorm::law(
                "НП(С)БО 21 «Вплив змін валютних курсів», наказ Мінфіну від 10.08.2000 № 193",
                "п. 7 пп. «а»",
            ),
            fix: Fix::Informational,
        },
    }
}
