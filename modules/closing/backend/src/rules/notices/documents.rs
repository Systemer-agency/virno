//! Notices for the `closing` module's documents: the capital withdrawal operation and its return,
//! the write-off of a bad debt, and the dividend payment with the profit tax advance.

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

engine::notices! {
    /// Notices for the `closing` module's documents.
    pub enum ClosingDocNotice {
        /// The base is reduced under п. 60, so the return is filed with a supplement under п. 46.4.
        PreTransitionReduction = "closing.pre_transition_reduction" => NoticeSpec {
            label: "Зменшення бази за п. 60 — декларація з доповненням",
            kind: NoticeKind::Info,
            condition: "В операції з виведення капіталу заповнено зменшення бази за п. 60 підрозд. 4 розд. XX ПКУ, більше нуля",
            norm: NoticeNorm::Reading,
            fix: Fix::Informational,
        },
        /// The policy charges the tax on the withdrawn capital to the equity, the operation is not a distribution of the profit.
        CapitalTaxEquityNotDividends = "closing.capital_tax_equity_not_dividends" => NoticeSpec {
            label: "Податок операції не можна віднести на власний капітал",
            kind: NoticeKind::Warning,
            condition: "Облікова політика відносить податок на виведений капітал на власний капітал (Дт 443), а вид операції — не виплата дивідендів",
            norm: NoticeNorm::law("НП(С)БО 17 «Податок на прибуток»", "п. 4"),
            fix: Fix::policy("closing.capitalTaxCharge", "Перевірте в обліковій політиці, на що відносять податок на виведений капітал: за рахунок власного капіталу — лише податок з дивідендів"),
        },
        /// The object of the kind is the operations with the non-residents of the lists; the program does not check the counterparty.
        CapitalNonresidentLists = "closing.capital_nonresident_lists" => NoticeSpec {
            label: "Операція з нерезидентом переліків пп. 135.2.1",
            kind: NoticeKind::Warning,
            condition: "Вид операції з виведення капіталу стосується нерезидентів переліків пп. 135.2.1 ПКУ, а переліки на дату операції задано нормою",
            norm: NoticeNorm::law("Податковий кодекс України", "пп. 135.2.1"),
            fix: Fix::catalog("counterparty", "Перевірте, чи контрагент належить до нерезидентів переліків на дату операції"),
        },
        /// The sign «ґ» of пп. 14.1.11 for a debtor that is a legal entity.
        BadDebtSignGLegalEntity = "closing.bad_debt_sign_g_legal_entity" => NoticeSpec {
            label: "Ознака «ґ» пп. 14.1.11 для юридичної особи",
            kind: NoticeKind::Warning,
            condition: "У рядку списання безнадійної заборгованості ознака — пп. «ґ» пп. 14.1.11 ПКУ, а боржник — юридична особа",
            norm: NoticeNorm::law("Податковий кодекс України", "пп. «ґ» пп. 14.1.11"),
            fix: Fix::field("closing.bad_debt_writeoff", "debts.badDebtSign", "Оберіть іншу ознаку безнадійної заборгованості, яка підходить для юридичної особи"),
        },
        /// The funds are returned in the year of the operation: the tax is not reduced.
        ReturnSameYear = "closing.return_same_year" => NoticeSpec {
            label: "Кошти повернуто в році операції — податок не зменшено",
            kind: NoticeKind::Info,
            condition: "Повернення за операцією з виведення капіталу датоване тим самим роком, що й операція",
            norm: NoticeNorm::Reading,
            fix: Fix::Informational,
        },
        /// A return in a later year, before the deadline for paying the operation year's tax.
        ReturnBeforeTaxPaid = "closing.return_before_tax_paid" => NoticeSpec {
            label: "Повернення до строку сплати податку року операції",
            kind: NoticeKind::Warning,
            condition: "Повернення за операцією з виведення капіталу датоване наступним роком, не пізніше граничного строку сплати податку за рік операції",
            norm: NoticeNorm::law("Податковий кодекс України", "пп. 137.10.5, пп. 49.18.6, п. 57.1"),
            fix: Fix::method("profitTax.declaration.get", "Сплатіть податок на виведений капітал за рік операції до граничного строку: інакше ДПС може не визнати зменшення"),
        },
        /// A dividend payment to a legal entity with no object of taxation for the profit's year.
        DividendProfitObjectMissing = "closing.dividend_profit_object_missing" => NoticeSpec {
            label: "Не вказано об'єкт оподаткування року прибутку",
            kind: NoticeKind::Warning,
            condition: "Платник на загальних умовах виплачує дивіденди юридичній особі, а об'єкт оподаткування року прибутку не вказано",
            norm: NoticeNorm::law("Податковий кодекс України", "пп. 57.1-1.2"),
            fix: Fix::field_with(engine::caps::Cap::MoneyPayment(engine::cash::HolderKind::Bank).code(), "profitTaxObject", "Вкажіть об'єкт оподаткування року, прибуток якого розподіляють (рядок 04 декларації)"),
        },
        /// The dividends have no posted decision and the books do not hold them.
        DividendAdvanceNotComputed = "closing.dividend_advance_not_computed" => NoticeSpec {
            label: "Авансовий внесок з податку на прибуток не пораховано",
            kind: NoticeKind::Warning,
            condition: "Платник на загальних умовах виплачує дивіденди юридичній особі, а внеску з них не нараховано: першу виплату проведено без об'єкта оподаткування року або проведеного рішення немає, а даних бракує (не вказано об'єкт, серед учасників з боргом є фізичні особи)",
            norm: NoticeNorm::law("Податковий кодекс України", "пп. 57.1-1.2"),
            fix: Fix::document_with(engine::caps::Cap::MoneyPayment(engine::cash::HolderKind::Bank).code(), "Вкажіть об'єкт оподаткування року прибутку або порахуйте внесок за протоколом зборів й сплатіть його видом «Авансовий внесок при виплаті дивідендів»"),
        },
        /// The advance payment of the profit tax is due at the payment of dividends.
        DividendAdvanceDue = "closing.dividend_advance_due" => NoticeSpec {
            label: "Належить авансовий внесок з податку на прибуток",
            kind: NoticeKind::Warning,
            condition: "Виплата дивідендів юридичним особам перевищує об'єкт оподаткування року прибутку (або податок за рік не сплачено): авансовий внесок більший за нуль",
            norm: NoticeNorm::law("Податковий кодекс України", "пп. 57.1-1.2"),
            fix: Fix::document_with(engine::caps::Cap::MoneyPayment(engine::cash::HolderKind::Bank).code(), "Сплатіть авансовий внесок з податку на прибуток до або одночасно з виплатою дивідендів"),
        },
    }
}
