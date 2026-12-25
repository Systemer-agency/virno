//! The notice catalogue of the `cash` module (the frame is in `engine::notice`), registered by
//! [`super::register`]: the controls of money documents, the warnings of the advance report and of
//! a tax payment, the diagnostics of the closing step `cash.control` and the warnings of the
//! client-bank export.

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

/// Положення НБУ № 148: the cash settlement limit per day.
const NBU_148_LIMIT: NoticeNorm = NoticeNorm::law("Положення НБУ № 148", "розд. II п. 6");
/// Закон № 2473-VIII: settlements in Ukraine are made in hryvnias only.
const FX_2473: NoticeNorm = NoticeNorm::law(
    "Закон України від 21.06.2018 № 2473-VIII «Про валюту і валютні операції»",
    "ст. 5 ч. 2",
);
/// ПКУ пп. 170.9.1: the per diem without tax.
const PER_DIEM_170: NoticeNorm = NoticeNorm::law("ПКУ", "пп. 170.9.1");
/// ПКУ п. 201.11: the tax credit without a tax invoice.
const CREDIT_201: NoticeNorm = NoticeNorm::law("ПКУ", "п. 201.11");
/// A tax payment is credited by the account of the budget.
const TAX_PAYMENT: NoticeNorm = NoticeNorm::Program {
    reason: "Казначейство зараховує платіж за рахунком бюджету, а призначення має називати той \
             самий податок: інакше кошти підуть в рахунок іншого податку, а борг з цього лишиться",
};

/// What fixes a cash settlement over the limit.
const LIMIT_FIX: Fix = Fix::field(
    "cash.expense",
    "amount",
    "Зменште готівкові розрахунки з контрагентом за день до граничної суми, решту проведіть безготівково",
);
/// What fixes a settlement in a currency with a resident.
const FX_FIX: Fix = Fix::field(
    "cash.bank_receipt",
    "counterparty",
    "Перевірте підставу оплати: у валюті з резидентом можна розраховуватися лише в операціях п. 1–6 ч. 2 ст. 5 Закону № 2473-VIII",
);
/// What fixes an accountable sum open at the end of the month.
const ADVANCE_CLOSE: Fix = Fix::document(
    "cash.advance_report",
    "Оформіть авансовий звіт або прибутковий касовий ордер на повернення залишку",
);
/// What fixes an export of a payment.
const EXPORT_FIX: Fix = Fix::field(
    "cash.bank_payment",
    "counterpartyIban",
    "Заповніть суму й рахунок отримувача в платіжній інструкції та вивантажте її знову",
);

/// A statement is the basis of the bank entries: a file that does not add up within itself or
/// against the ledger may be incomplete or belong to another account.
const STATEMENT: NoticeNorm = NoticeNorm::Program {
    reason: "Виписка банку — підстава облікових записів за рахунком: файл, що не сходиться сам із \
             собою чи з обліком, може бути неповним, обрізаним або не тим",
};
/// What fixes a statement file that does not add up.
const STATEMENT_AGAIN: Fix = Fix::method(
    "cash.bankStatement.preview",
    "Вивантажте виписку з клієнт-банку повторно й завантажте її знову",
);

/// What fixes an advance without a report.
const REPORT_FIRST: Fix = Fix::document(
    "cash.advance_report",
    "Оформіть авансовий звіт або повернення залишку за попереднім авансом",
);

engine::notices! {
    /// The notices of the module `cash`.
    pub enum CashNotice {
        /// Cash is advanced to an accountable person who still owes the previous advance, and the
        /// policy `cash.accountableControl` is «Попередження». Cash only: an advance to a card from
        /// a bank account is not an issue of cash. Whether it has a separate limit is (unverified),
        /// and none is invented.
        AccountableNotReported = "cash.accountable_not_reported" => NoticeSpec {
            label: "Видача готівки під звіт без звіту за попередній аванс",
            kind: NoticeKind::Warning,
            condition: "Видатковий касовий ордер видає готівку під звіт особі, у якої до цієї \
                        видачі є неповернений залишок раніше виданих під звіт сум, а в обліковій \
                        політиці контроль видачі під звіт — «Попередження»",
            norm: NoticeNorm::verified("Положення НБУ № 148", "розд. II п. 19 абз. 6"),
            fix: REPORT_FIRST,
        },
        /// The same cash advance when the policy `cash.accountableControl` is «Заборонити
        /// проведення»: the cash order is rejected (1001).
        AccountableNotReportedBlocked = "cash.accountable_not_reported_blocked" => NoticeSpec {
            label: "Видачу готівки під звіт без звіту за попередній аванс заборонено",
            kind: NoticeKind::Error,
            condition: "Видатковий касовий ордер видає готівку під звіт особі, у якої до цієї \
                        видачі є неповернений залишок раніше виданих під звіт сум, а в обліковій \
                        політиці контроль видачі під звіт — «Заборонити проведення»",
            norm: NoticeNorm::verified("Положення НБУ № 148", "розд. II п. 19 абз. 6"),
            fix: REPORT_FIRST,
        },
        /// A cash settlement with one counterparty in a day over the limit: the money
        /// document in the mode «Попередження» of the policy, the advance report in any mode but
        /// «Не контролювати».
        CashLimitExceeded = "cash.cash_limit_exceeded" => NoticeSpec {
            label: "Перевищено граничну суму розрахунків готівкою за день",
            kind: NoticeKind::Warning,
            condition: "Готівкові розрахунки з одним контрагентом за день разом з цим документом \
                        більші за граничну суму, а контроль граничної суми в обліковій політиці — \
                        «Попередження» (для авансового звіту — будь-який, крім «Не контролювати»)",
            norm: NBU_148_LIMIT,
            fix: LIMIT_FIX,
        },
        /// The same settlement over the limit when the policy is «Заборонити проведення».
        CashLimitExceededBlocked = "cash.cash_limit_exceeded_blocked" => NoticeSpec {
            label: "Розрахунок готівкою понад граничну суму за день заборонено",
            kind: NoticeKind::Error,
            condition: "Готівкові розрахунки з одним контрагентом за день разом з цим грошовим \
                        документом більші за граничну суму, а контроль граничної суми в обліковій \
                        політиці — «Заборонити проведення»",
            norm: NBU_148_LIMIT,
            fix: LIMIT_FIX,
        },
        /// A settlement in a foreign currency with a resident, the policy
        /// `cash.residentFxControl` is «Попередження».
        ResidentFxSettlement = "cash.resident_fx_settlement" => NoticeSpec {
            label: "Розрахунок в іноземній валюті з резидентом",
            kind: NoticeKind::Warning,
            condition: "Грошовий документ на валютному рахунку чи у валютній касі розраховується з \
                        контрагентом, який не є нерезидентом, а контроль розрахунків у валюті з \
                        резидентами в обліковій політиці — «Попередження»",
            norm: FX_2473,
            fix: FX_FIX,
        },
        /// The same settlement when the policy is «Заборонити проведення».
        ResidentFxSettlementBlocked = "cash.resident_fx_settlement_blocked" => NoticeSpec {
            label: "Розрахунок в іноземній валюті з резидентом заборонено",
            kind: NoticeKind::Error,
            condition: "Грошовий документ на валютному рахунку чи у валютній касі розраховується з \
                        контрагентом, який не є нерезидентом, а контроль розрахунків у валюті з \
                        резидентами в обліковій політиці — «Заборонити проведення»",
            norm: FX_2473,
            fix: FX_FIX,
        },
        /// «Інша операція» on an account kept by counterparty and contract without the contract.
        ContractBlank = "cash.contract_blank" => NoticeSpec {
            label: "Не вказано договір для рахунку з обліком за договорами",
            kind: NoticeKind::Warning,
            condition: "Інше надходження чи інше списання коштів на рахунок з аналітикою за \
                        контрагентами й договорами має контрагента, а договору немає",
            norm: NoticeNorm::law(
                "Інструкція про застосування Плану рахунків, наказ Мінфіну від 30.11.1999 № 291",
                "рахунки 37, 68",
            ),
            fix: Fix::field(
                "cash.bank_payment",
                "corrSub2",
                "Оберіть договір контрагента",
            ),
        },
        /// A refund of an advance in a currency that was a first event: the liabilities decrease
        /// by its hryvnias, the tax authority's view differs (temporary).
        CurrencyRefundVat = "cash.currency_refund_vat_by_advance_rate" => NoticeSpec {
            label: "ПЗ з повернутого валютного авансу зменшено за курсом його одержання",
            kind: NoticeKind::Info,
            condition: "Повернення покупцеві авансу за договором в іноземній валюті, з якого \
                        нараховано податкові зобов'язання як з першої події",
            norm: NoticeNorm::Reading,
            fix: Fix::Informational,
        },
        /// A tax payment to the budget account of another tax.
        TaxAccountOfAnotherTax = "cash.tax_account_of_another_tax" => NoticeSpec {
            label: "Рахунок отримувача — рахунок бюджету іншого податку",
            kind: NoticeKind::Warning,
            condition: "Рахунок отримувача платежу податку відомий як рахунок бюджету для іншого \
                        податку",
            norm: TAX_PAYMENT,
            fix: Fix::field(
                "cash.bank_payment",
                "counterpartyIban",
                "Вкажіть рахунок бюджету цього податку тут або в картці податку",
            ),
        },
        /// The purpose of a tax payment entered by hand names another tax.
        TaxPurposeNamesAnotherTax = "cash.tax_purpose_names_another_tax" => NoticeSpec {
            label: "Призначення платежу називає інший податок",
            kind: NoticeKind::Warning,
            condition: "Призначення платежу податку, введене бухгалтером, називає інший податок \
                        (не того самого бюджету) і не називає податок документа",
            norm: TAX_PAYMENT,
            fix: Fix::field(
                "cash.bank_payment",
                "purpose",
                "Виправте текст призначення або очистіть поле — програма заповнить його для податку документа",
            ),
        },
        /// An advance report for a trip abroad without the trip dates: the norm in euros is
        /// converted at the rate of one date for every day.
        PerDiemAbroadOneDate = "cash.per_diem_abroad_one_rate_date" => NoticeSpec {
            label: "Норму добових за кордон пораховано за курсом однієї дати",
            kind: NoticeKind::Warning,
            condition: "Авансовий звіт про відрядження за кордон без дат відрядження має добові, \
                        і норму в євро перераховано за курсом НБУ однієї дати для всіх днів",
            norm: PER_DIEM_170,
            fix: Fix::field(
                "cash.advance_report",
                "tripFrom",
                "Вкажіть дати відрядження — норму буде пораховано за курсом кожного дня",
            ),
        },
        /// A trip with days and no per diem.
        PerDiemNotSet = "cash.per_diem_not_set" => NoticeSpec {
            label: "Добові не нараховано",
            kind: NoticeKind::Warning,
            condition: "Авансовий звіт про відрядження має дні відрядження, а норму добових на день \
                        не заповнено",
            norm: PER_DIEM_170,
            fix: Fix::field(
                "cash.advance_report",
                "perDiemRate",
                "Заповніть норму добових за наказом про відрядження",
            ),
        },
        /// A row of an advance report with VAT from a seller that is not a VAT payer on the date
        /// of its document: no tax credit, the whole amount in the expense.
        SellerNotVatPayer = "cash.seller_not_vat_payer" => NoticeSpec {
            label: "Продавець не є платником ПДВ — податкового кредиту немає",
            kind: NoticeKind::Warning,
            condition: "Рядок авансового звіту платника ПДВ має суму ПДВ, а контрагент-продавець \
                        за карткою не є платником ПДВ на дату документа",
            norm: NoticeNorm::law("ПКУ", "ст. 180, п. 198.6, 201.1"),
            fix: Fix::field(
                "counterparty",
                "vatPayer",
                "Якщо продавець зареєстрований платником ПДВ, позначте це в картці контрагента",
            ),
        },
        /// A row of an advance report with the tax credit without a tax invoice from a seller
        /// without a tax number on its card.
        SellerIpnMissing = "cash.seller_ipn_missing" => NoticeSpec {
            label: "Без податкового номера продавця податкового кредиту без накладної немає",
            kind: NoticeKind::Warning,
            condition: "Рядок авансового звіту платника ПДВ має ПДВ за документом без податкової \
                        накладної (касовий чек, квиток), а в картці контрагента-продавця не \
                        заповнено ІПН",
            norm: CREDIT_201,
            fix: Fix::field(
                "counterparty",
                "ipn",
                "Заповніть ІПН у картці контрагента",
            ),
        },
        /// Cash receipts of a day over the limit of the tax credit without a tax invoice.
        ReceiptsOverDailyLimit = "cash.receipts_over_daily_limit" => NoticeSpec {
            label: "Касові чеки за день понад межу податкового кредиту без накладної",
            kind: NoticeKind::Warning,
            condition: "Сума без ПДВ касових чеків авансових звітів платника ПДВ за один день \
                        більша за межу, до якої податковий кредит дає чек без податкової накладної",
            norm: NoticeNorm::law("ПКУ", "пп. «б» п. 201.11"),
            fix: Fix::field(
                "cash.advance_report",
                "expenses.vatDocument",
                "Отримайте від продавця податкову накладну на суму понад межу",
            ),
        },
        /// The closing step: a money document of the month is a draft.
        DocNotPosted = "cash.cash_doc_not_posted" => NoticeSpec {
            label: "Документ банку чи каси не проведено",
            kind: NoticeKind::Warning,
            condition: "Документ банку чи каси з датою в місяці закриття збережено, але не проведено \
                        і не позначено на вилучення (перші двадцять)",
            norm: NoticeNorm::Program {
                reason: "Рух коштів за непроведеним документом не відображено: залишки рахунків \
                         і розрахунки з контрагентами на кінець місяця неповні",
            },
            fix: Fix::method(
                "doc.post",
                "Перевірте контрагента, договір і вид операції та проведіть документ або позначте його на вилучення",
            ),
        },
        /// The closing step: the drafts over the twenty listed one by one, counted.
        DocsNotPostedMore = "cash.cash_docs_not_posted_more" => NoticeSpec {
            label: "Ще непроведені документи банку і каси",
            kind: NoticeKind::Warning,
            condition: "У місяці закриття понад двадцять непроведених документів банку і каси: \
                        решту після двадцяти названо одним підсумком",
            norm: NoticeNorm::Program {
                reason: "Діагностика закриття не розростається на сотні рядків, а непроведені \
                         документи понад двадцять не губляться",
            },
            fix: Fix::method(
                "doc.list",
                "Відкрийте журнал документів банку і каси з відбором «Чернетка»",
            ),
        },
        /// The closing step: an accountable sum not returned at the end of the month.
        AccountableOpen = "cash.accountable_open" => NoticeSpec {
            label: "Неповернена підзвітна сума на кінець місяця",
            kind: NoticeKind::Info,
            condition: "На кінець місяця залишок розрахунків з підзвітною особою дебетовий: видані \
                        під звіт кошти не закрито авансовим звітом чи поверненням",
            norm: NoticeNorm::law("Положення НБУ № 148", "розд. II п. 19"),
            fix: ADVANCE_CLOSE,
        },
        /// The closing step: the accountable person spent more than received.
        AccountableOverspent = "cash.accountable_overspent" => NoticeSpec {
            label: "Перевитрата підзвітної особи не відшкодована",
            kind: NoticeKind::Info,
            condition: "На кінець місяця залишок розрахунків з підзвітною особою кредитовий: \
                        витрати за авансовими звітами більші за видані кошти",
            norm: NoticeNorm::Program {
                reason: "Перевитрата — борг підприємства перед працівником, який треба відшкодувати",
            },
            fix: Fix::document(
                "cash.expense",
                "Відшкодуйте перевитрату видатковим касовим ордером або списанням з рахунку",
            ),
        },
        /// The closing step: the per diem of a report is above the norm; the excess counts as money
        /// spent in excess, which is the person's income.
        PerDiemExcess = "cash.per_diem_excess" => NoticeSpec {
            label: "Добові понад норму — дохід працівника",
            kind: NoticeKind::Info,
            condition: "Авансовий звіт місяця має добові понад неоподатковувану норму",
            norm: NoticeNorm::law("ПКУ", "пп. 164.2.11, пп. 170.9.1"),
            fix: Fix::method(
                "cash.accountableExcess.list",
                "Врахуйте суму в нарахуванні зарплати за місяць",
            ),
        },
        /// The export to the client-bank: a payment without the amount is not exported.
        ExportAmountBlank = "cash.export_amount_blank" => NoticeSpec {
            label: "Платіжну інструкцію без суми не вивантажено",
            kind: NoticeKind::Warning,
            condition: "Обрана для вивантаження в клієнт-банк платіжна інструкція не має суми",
            norm: NoticeNorm::Program {
                reason: "Банк не приймає платіжну інструкцію без суми",
            },
            fix: EXPORT_FIX,
        },
        /// The export to the client-bank: a payment without the account of the payee.
        ExportPayeeIbanBlank = "cash.export_payee_iban_blank" => NoticeSpec {
            label: "Не заповнено рахунок отримувача",
            kind: NoticeKind::Warning,
            condition: "Вивантажена в клієнт-банк платіжна інструкція не має рахунку отримувача \
                        (IBAN)",
            norm: NoticeNorm::law("Інструкція НБУ № 163", "реквізити платіжної інструкції"),
            fix: EXPORT_FIX,
        },
        /// The export to the client-bank: the payment was exported before.
        ExportAlreadyExported = "cash.export_already_exported" => NoticeSpec {
            label: "Платіжну інструкцію вже вивантажено",
            kind: NoticeKind::Info,
            condition: "Платіжну інструкцію вже вивантажували в клієнт-банк раніше",
            norm: NoticeNorm::Program {
                reason: "Повторне завантаження в банк тієї самої інструкції — подвійна оплата",
            },
            fix: Fix::Informational,
        },
        // ── the checks of a statement file ───────────────────────────────────────────────────
        /// The statement file does not end with `КонецФайла`.
        StatementFileUnfinished = "cash.statement_file_unfinished" => NoticeSpec {
            label: "Файл виписки не завершено",
            kind: NoticeKind::Warning,
            condition: "Файл виписки у форматі 1CClientBankExchange не завершено рядком «КонецФайла»",
            norm: STATEMENT,
            fix: STATEMENT_AGAIN,
        },
        /// Lines after `КонецФайла`: they are skipped.
        StatementDataAfterEnd = "cash.statement_data_after_end" => NoticeSpec {
            label: "Дані після кінця файлу виписки пропущено",
            kind: NoticeKind::Warning,
            condition: "У файлі виписки після рядка «КонецФайла» є непорожні рядки",
            norm: STATEMENT,
            fix: STATEMENT_AGAIN,
        },
        /// The balances in the account section do not add up: opening + receipts − payments ≠
        /// closing. The import still runs.
        StatementBalanceMismatch = "cash.statement_balance_mismatch" => NoticeSpec {
            label: "Залишки у виписці не сходяться",
            kind: NoticeKind::Warning,
            condition: "У секції рахунку файлу виписки початковий залишок разом з надходженнями \
                        мінус списання не дорівнює кінцевому залишку",
            norm: STATEMENT,
            fix: STATEMENT_AGAIN,
        },
        /// The balances in the account section add up.
        StatementBalanceOk = "cash.statement_balance_ok" => NoticeSpec {
            label: "Залишки у виписці сходяться",
            kind: NoticeKind::Info,
            condition: "У секції рахунку файлу виписки початковий залишок разом з надходженнями \
                        мінус списання дорівнює кінцевому залишку",
            norm: STATEMENT,
            fix: Fix::Informational,
        },
        /// The total receipts of the file's documents differ from «ВсегоПоступило».
        StatementTotalInMismatch = "cash.statement_total_in_mismatch" => NoticeSpec {
            label: "Надходження виписки не дорівнюють її підсумку",
            kind: NoticeKind::Warning,
            condition: "Сума надходжень у документах файлу виписки (без пропущених рядків) не \
                        дорівнює підсумку «ВсегоПоступило» секції рахунку",
            norm: STATEMENT,
            fix: STATEMENT_AGAIN,
        },
        /// The total payments of the file's documents differ from «ВсегоСписано».
        StatementTotalOutMismatch = "cash.statement_total_out_mismatch" => NoticeSpec {
            label: "Списання виписки не дорівнюють її підсумку",
            kind: NoticeKind::Warning,
            condition: "Сума списань у документах файлу виписки (без пропущених рядків) не \
                        дорівнює підсумку «ВсегоСписано» секції рахунку",
            norm: STATEMENT,
            fix: STATEMENT_AGAIN,
        },
        /// The statement's opening balance equals the account's balance in the ledger.
        StatementOpeningMatchesLedger = "cash.statement_opening_matches_ledger" => NoticeSpec {
            label: "Залишок на початок виписки збігається з обліком",
            kind: NoticeKind::Info,
            condition: "Початковий залишок секції рахунку файлу виписки дорівнює залишку \
                        банківського рахунку за обліком на початок першого дня виписки",
            norm: STATEMENT,
            fix: Fix::Informational,
        },
        /// The opening balance of the statement differs from the ledger: a previous statement
        /// may be missing.
        StatementOpeningDiffersFromLedger = "cash.statement_opening_differs_from_ledger" => NoticeSpec {
            label: "Залишок на початок виписки не збігається з обліком",
            kind: NoticeKind::Warning,
            condition: "Початковий залишок секції рахунку файлу виписки відрізняється від \
                        залишку банківського рахунку за обліком на початок першого дня виписки",
            norm: STATEMENT,
            fix: Fix::method(
                "cash.bankStatement.import",
                "Завантажте попередні виписки рахунку й перевірте документи банку до дати виписки",
            ),
        },
        /// The payment instruction of a bank payment has no payee: an «Інше списання» without a
        /// counterparty or an employee in its analytics, or a payment without its counterparty, its
        /// employee or the payee of the tax. The bank rejects such an instruction: Інструкція НБУ
        /// № 163, розд. II п. 37 пп. 7 (ред. від 21.10.2026).
        PaymentPayeeMissing = "cash.payment_payee_missing" => NoticeSpec {
            label: "Платіжна інструкція без отримувача",
            kind: NoticeKind::Error,
            condition: "Друкується платіжна інструкція до списання з банківського рахунку, а \
                        отримувача не визначено: в «Іншому списанні» в аналітиці рахунку немає \
                        контрагента чи працівника, в інших операціях не обрано контрагента чи \
                        працівника, а в картці податку немає реквізитів отримувача",
            norm: NoticeNorm::verified("Інструкція НБУ № 163", "розд. II п. 37 пп. 7"),
            fix: Fix::field(
                "cash.bank_payment",
                "corrSub1",
                "Укажіть отримувача: в «Іншому списанні» — контрагента чи працівника в аналітиці \
                 рахунку, в інших операціях — контрагента, працівника чи реквізити отримувача в \
                 картці податку",
            ),
        },
        /// A tax payment without a counterparty by an organization outside м. Київ whose card of
        /// the tax keeps an account of the Treasury in м. Київ (Обмеження 0.21.0 п. 8). The program
        /// does not take that account (`tax_payee::own_payee`), and posting warns. It is a warning,
        /// not a rejection: a check added at write time must not reject the documents written
        /// before it. The predicate is the same as in `engine.org_tax_payees_of_kyiv`.
        TaxPayeeOfKyivElsewhere = "cash.tax_payee_of_kyiv_elsewhere" => NoticeSpec {
            label: "Рахунок Казначейства в м. Києві у картці податку організації з іншої громади",
            kind: NoticeKind::Warning,
            condition: "Сплата податку без контрагента, код за КАТОТТГ організації — не м. Київ, \
                        а отримувач у картці податку — орган Казначейства чи ДПС у м. Києві або \
                        рахунок з переліку рахунків м. Києва",
            norm: NoticeNorm::law(
                "Бюджетний кодекс України",
                "ст. 64 (доходи бюджетів територіальних громад); рахунки — за податковою адресою платника",
            ),
            fix: Fix::catalog(
                "tax",
                "Укажіть у картці податку найменування, код і рахунок отримувача з переліку \
                 рахунків ГУ ДПС своєї області або оберіть у платежі контрагента з рахунком IBAN",
            ),
        },
        /// «Інше надходження» or «Інше списання» on the VAT account (СЕА ПДВ) with an account that is
        /// neither the VAT settlements nor money. A warning, not a refusal: the accountant enters
        /// the bank statement.
        VatAccountOtherMovement = "cash.vat_account_other_movement" => NoticeSpec {
            label: "Рух коштів на електронному рахунку в СЕА ПДВ, якого закон не передбачає",
            kind: NoticeKind::Warning,
            condition: "Операція «Інше надходження» або «Інше списання» на рахунку виду \
                        «Електронний рахунок у СЕА ПДВ», а кореспондуючий рахунок — не 641 і не \
                        рахунок грошових коштів (31, 333)",
            norm: NoticeNorm::verified("ПКУ", "п. 200¹.4, 200¹.5, 200¹.7"),
            fix: Fix::field(
                "cash.bank_payment",
                "corrAccount",
                "Звірте операцію з випискою: сплата ПДВ — «Сплата податків і зборів», повернення \
                 на поточний рахунок — «Переказ на власний рахунок»",
            ),
        },
    }
}
