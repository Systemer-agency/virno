//! The notices of the runs of the module `vat` in their response fields: «Сформувати ПН»
//! (`vat.taxInvoice.generate`, `warnings`), the actions of ЄРПН (`vat.erpn.submit`,
//! `vat.erpn.record`, `warnings`) and the import of the incoming tax invoices
//! (`vat.incomingInvoice.check` / `.import`, `warnings` of a row or a document, `problems`). A
//! document that a run saves keeps the notices of its form (`crate::rules::VatNotice`); these are
//! what the run itself reports.

use engine::caps::Cap;
use engine::cash::HolderKind;
use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

engine::notices! {
    /// The notices of the runs of the module `vat` (generation, ЄРПН, import).
    pub enum VatRunNotice {
        // ── «Сформувати ПН» ──────────────────────────────────────────────────────────────────
        /// The run drew up a tax invoice without the goods (a payment without an invoice for
        /// payment, the daily totals of a Z-report without the goods).
        GeneratedWithoutGoods = "vat.generated_without_goods" => NoticeSpec {
            label: "ПН складено без номенклатури",
            kind: NoticeKind::Warning,
            condition: "«Сформувати ПН» склала податкову накладну рядком «Попередня оплата…» чи \
                        «Постачання…» або за щоденними підсумками без товарів: у документа першої \
                        події, рахунку на оплату й реалізацій договору товарів немає",
            norm: NoticeNorm::law("ПКУ", "пп. «і» п. 201.1"),
            fix: Fix::field(
                "vat.tax_invoice",
                "goods.item",
                "Заповніть товари й коди УКТ ЗЕД у рядках ПН перед реєстрацією",
            ),
        },
        /// The goods of a tax invoice on an advance taken from the nearest sale of the contract.
        GeneratedGoodsGuessed = "vat.generated_goods_guessed" => NoticeSpec {
            label: "Номенклатуру ПН на передоплату підставлено умовно",
            kind: NoticeKind::Warning,
            condition: "ПН на передоплату складено без рахунку на оплату: рядки взято з \
                        найближчої реалізації за договором",
            norm: NoticeNorm::law("ПКУ", "пп. «є» п. 201.1"),
            fix: Fix::field(
                "vat.tax_invoice",
                "goods.item",
                "Перевірте товари за договором чи замовленням покупця і виправте рядки ПН до реєстрації",
            ),
        },
        /// A contract with continuous supply shipped only once in the month.
        ContinuousSingleShipment = "vat.continuous_single_shipment" => NoticeSpec {
            label: "Ритмічне постачання — одне відвантаження за місяць",
            kind: NoticeKind::Info,
            condition: "Договір позначено як безперервне постачання, а за місяць за ним одне \
                        відвантаження: зведену ПН не складено, складено звичайну",
            norm: NoticeNorm::law("Порядок № 1307", "п. 19"),
            fix: Fix::Informational,
        },
        /// A consolidated tax invoice of a special event without the tax invoice for the
        /// acquisition of its object.
        SpecialAcquisitionUnknown = "vat.special_acquisition_unknown" => NoticeSpec {
            label: "У зведеній ПН немає реквізитів ПН придбання",
            kind: NoticeKind::Warning,
            condition: "Зведена ПН за п. 198.5 чи 199.1 ПКУ: у програмі немає вхідної ПН, \
                        зареєстрованої на підставі надходження об'єкта, тож у графі 2 — опис \
                        об'єкта",
            norm: NoticeNorm::law("Порядок № 1307", "п. 16"),
            fix: Fix::field(
                "vat.tax_invoice",
                "goods.description",
                "Вкажіть «ПН придбання» в рядку документа або впишіть дату й номер податкової накладної придбання в графу 2 вручну",
            ),
        },
        /// The consolidated tax invoices of ст. 199 divided between the types 08 and 09 without the
        /// volumes by kind of the period of the share.
        PartialUseKindsUnknown = "vat.partial_use_kinds_unknown" => NoticeSpec {
            label: "Поділ ПЗ за ст. 199 ПКУ між ПН типу 08 і 09 — без обсягів року частки",
            kind: NoticeKind::Warning,
            condition: "Частку за попередній рік введено в обліковій політиці, у базі немає обсягів \
                        неоподатковуваних операцій того року за видами (звільнені, не об'єкт)",
            norm: NoticeNorm::law("Порядок № 1307", "п. 11"),
            fix: Fix::field(
                "vat.tax_invoice",
                "goods.amount",
                "Перевірте суми зведених ПН типу 09 і 08: їх ділять пропорційно обсягам кожного виду неоподатковуваних операцій за період частки",
            ),
        },
        /// A tax invoice to a nonresident outside an export made with the type 02 as for goods.
        NonresidentTypeGuessed = "vat.nonresident_type_guessed" => NoticeSpec {
            label: "Тип причини ПН нерезидентові вибрано як для товару",
            kind: NoticeKind::Warning,
            condition: "ПН нерезидентові поза експортом складено без номенклатури: програма не \
                        знає, товар оплачено чи послугу, і ставить тип причини 02",
            norm: NoticeNorm::law("Порядок № 1307", "п. 8, 12"),
            fix: Fix::field(
                "vat.tax_invoice",
                "reasonType",
                "Якщо передоплата — за послуги з місцем постачання в Україні, змініть тип причини на 21 до реєстрації",
            ),
        },
        /// A draft from an earlier run that the first event no longer covers, marked for deletion.
        StaleDraftMarked = "vat.stale_draft_marked" => NoticeSpec {
            label: "Чернетку ПН позначено на вилучення",
            kind: NoticeKind::Info,
            condition: "Документ, на який складено чернетку ПН попереднього запуску, на її дату вже \
                        не є першою подією за договором",
            norm: NoticeNorm::law("ПКУ", "п. 187.1, 201.1"),
            fix: Fix::Informational,
        },
        /// A draft from an earlier run exceeds the first event of its document on its date.
        StaleDraftAboveFirstEvent = "vat.stale_draft_above_first_event" => NoticeSpec {
            label: "Чернетка ПН перевищує першу подію свого документа",
            kind: NoticeKind::Warning,
            condition: "Сума чернетки ПН попереднього запуску більша за першу подію, яку її \
                        документ дає на дату чернетки",
            norm: NoticeNorm::law("ПКУ", "п. 187.1, 201.1"),
            fix: Fix::field(
                "vat.tax_invoice",
                "goods.total",
                "Перевірте суму чернетки перед проведенням",
            ),
        },
        /// A payment dated before a shipment whose tax invoice exists: the program draws up a tax
        /// invoice for the payment and an adjustment of type 20.
        PaymentDisplacedInvoice = "vat.payment_displaced_invoice" => NoticeSpec {
            label: "Першою подією стала оплата, а ПН складено датою відвантаження",
            kind: NoticeKind::Warning,
            condition: "Оплата датована раніше за відвантаження, на яке ПН уже складено: \
                        програма складає ПН датою оплати і розрахунок коригування з типом \
                        причини 20 до зайвої ПН",
            norm: NoticeNorm::Reading,
            fix: Fix::method(
                "vat.erpn.submit",
                "Зареєструйте ПН датою оплати якнайшвидше; розрахунок коригування з типом причини 20 реєструє покупець",
            ),
        },
        /// The payment covers only a part of the displaced tax invoice: no adjustment of type 20.
        DisplacedInvoicePart = "vat.displaced_invoice_part" => NoticeSpec {
            label: "Оплата покрила лише частину ПН датою відвантаження",
            kind: NoticeKind::Warning,
            condition: "Оплата, що стала першою подією, покриває лише частину ПН, складеної \
                        датою відвантаження: розрахунок коригування з типом причини 20 до \
                        частини накладної програма не складає",
            norm: NoticeNorm::law("Порядок № 1307", "п. 25"),
            fix: Fix::document(
                "vat.tax_adjustment",
                "Складіть розрахунок коригування з типом причини 20 до частини ПН вручну",
            ),
        },
        /// The new rows of an adjustment with the code 104 under a contract in a foreign currency
        /// take the hryvnias of the advance (a provisional decision).
        RateChangeCurrencyAdvance = "vat.rate_change_currency_advance" => NoticeSpec {
            label: "РК з кодом 104 за договором у валюті — за курсом авансу",
            kind: NoticeKind::Warning,
            condition: "Відвантаження за договором в іноземній валюті зараховує аванс за іншою \
                        ставкою: нові рядки розрахунку коригування з кодом 104 пораховано з \
                        гривневої суми авансу",
            norm: NoticeNorm::Reading,
            fix: Fix::field(
                "vat.tax_adjustment",
                "goods.amountAfter",
                "Перевірте суми розрахунку коригування перед реєстрацією",
            ),
        },
        /// A shipment takes an advance from the opening balances whose VAT rate is not given.
        OpeningAdvanceRateUnknown = "vat.opening_advance_rate_unknown" => NoticeSpec {
            label: "Невідома ставка ПДВ авансу з вхідних залишків",
            kind: NoticeKind::Warning,
            condition: "Відвантаження зараховує аванс із «Введення залишків», у рядку якого не \
                        вказано ставку ПДВ авансу",
            norm: NoticeNorm::law("ПКУ", "п. 192.1"),
            fix: Fix::field(
                "opening_balance",
                "settlements.advanceVatRate",
                "Вкажіть «Ставку ПДВ авансу» (і реквізити ПН на аванс) в рядку «Введення залишків» і сформуйте ПН ще раз",
            ),
        },
        /// A shipment takes an advance at another rate whose tax invoice is not drawn up.
        RateChangeAdvanceInvoiceMissing = "vat.rate_change_advance_invoice_missing" => NoticeSpec {
            label: "Немає ПН на аванс для коригування з кодом 104",
            kind: NoticeKind::Warning,
            condition: "Відвантаження зараховує аванс за іншою ставкою, ніж ставка товару, а \
                        податкової накладної на цей аванс немає",
            norm: NoticeNorm::law("ПКУ", "п. 187.1"),
            fix: Fix::method(
                "vat.taxInvoice.generate",
                "Спершу складіть ПН на аванс, потім сформуйте ПН ще раз",
            ),
        },
        /// The code 104 adjustment of a tax invoice of the previous program is drawn up without
        /// that invoice's details.
        RateChangePreviousInvoiceUnknown = "vat.rate_change_previous_invoice_unknown" => NoticeSpec {
            label: "РК до ПН на аванс попередньої програми — без її реквізитів",
            kind: NoticeKind::Warning,
            condition: "Відвантаження зараховує аванс із «Введення залишків» за іншою ставкою, а \
                        номера й дати ПН на аванс попередньої програми в залишках немає",
            norm: NoticeNorm::law("Порядок № 1307", "п. 21, 23"),
            fix: Fix::field(
                "vat.tax_adjustment",
                "previousInvoiceNumber",
                "Впишіть у РК номер і дату податкової накладної на аванс попередньої програми та графи її рядка зі знаком «−» до надсилання РК в ЄРПН",
            ),
        },
        /// The program could not draw up the adjustment for a change of the rate of an advance.
        RateChangeAdjustmentNotDrawn = "vat.rate_change_adjustment_not_drawn" => NoticeSpec {
            label: "Розрахунок коригування зміни ставки авансу не складено",
            kind: NoticeKind::Warning,
            condition: "Відвантаження зараховує аванс за іншою ставкою, а ПН на аванс не має \
                        рядків за ставкою авансу або відвантаження не дає рядків товарів своєї \
                        ставки",
            norm: NoticeNorm::law("Порядок № 1307", "п. 21, 23"),
            fix: Fix::document(
                "vat.tax_adjustment",
                "Складіть розрахунок коригування до ПН на аванс вручну",
            ),
        },
        /// A tax invoice of the daily totals without the codes of its units, kept as a draft.
        DailyTotalsWithoutUnitCodes = "vat.daily_totals_without_unit_codes" => NoticeSpec {
            label: "ПН за щоденними підсумками без VIN-коду чи IMEI — чернетка",
            kind: NoticeKind::Warning,
            condition: "У ПН за щоденними підсумками (тип причини 11) є товар, для якого податкова \
                        накладна містить VIN-код чи IMEI кожної одиниці, а кодів менше, ніж одиниць",
            norm: NoticeNorm::law("ПКУ", "пп. «е» п. 201.1, п. 201.4"),
            fix: Fix::document(
                "vat.tax_invoice",
                "Впишіть VIN-коди чи IMEI проданих одиниць у рядок Z-звіту або податкової накладної і проведіть її",
            ),
        },
        /// An adjustment to a tax invoice that is still a draft, kept as a draft with it.
        AdjustmentOfDraftInvoice = "vat.adjustment_of_draft_invoice" => NoticeSpec {
            label: "Розрахунок коригування до непроведеної ПН — чернетка",
            kind: NoticeKind::Warning,
            condition: "«Сформувати ПН» з проведенням склала розрахунок коригування до податкової \
                        накладної, яка лишилася чернеткою (наприклад, без IMEI проданих одиниць)",
            norm: NoticeNorm::law("ПКУ", "п. 192.1"),
            fix: Fix::document(
                "vat.tax_adjustment",
                "Доповніть і проведіть податкову накладну, потім проведіть розрахунок коригування",
            ),
        },
        /// The adjustment that names the units of an advance the program could not draw up.
        UnitCodesAdjustmentNotDrawn = "vat.unit_codes_adjustment_not_drawn" => NoticeSpec {
            label: "VIN-код чи IMEI не дописано до ПН на аванс",
            kind: NoticeKind::Warning,
            condition: "Відвантаження товару, для якого податкова накладна містить VIN-код чи IMEI \
                        кожної одиниці, зараховує аванс, а податкової накладної на аванс чи її \
                        рядка з цим товаром немає або у відвантаженні не зазначено код кожної \
                        одиниці",
            norm: NoticeNorm::law("ПКУ", "пп. «е» п. 201.1, п. 192.1"),
            fix: Fix::document(
                "vat.tax_adjustment",
                "Зазначте коди одиниць у відвантаженні, складіть ПН на аванс або розрахунок коригування до неї вручну",
            ),
        },
        /// The tax invoice on an advance named the goods at a rate other than the shipment's: the
        /// program draws up the code 104, while the ДПС advises the code 103 and a new tax invoice.
        AdvanceInvoiceNamesOtherRate = "vat.advance_invoice_names_other_rate" => NoticeSpec {
            label: "ПН на аванс називає товар за іншою ставкою",
            kind: NoticeKind::Info,
            condition: "ПН на аванс уже називає товар відвантаження за іншою ставкою, ніж ставка \
                        відвантаження: програма склала розрахунок коригування з кодом 104",
            norm: NoticeNorm::Program {
                reason: "Позиція ДПС (ЗІР 101.16 № 42981) відрізняється від вибору програми: якщо \
                         ставку в ПН на аванс зазначено помилково, бухгалтер обирає код 103 і нову ПН",
            },
            fix: Fix::Informational,
        },

        // ── ЄРПН ─────────────────────────────────────────────────────────────────────────────
        /// A document of the transitional period of 2022: the penalty is not computed.
        RegistrationPenaltyTransitional = "vat.registration_penalty_transitional" => NoticeSpec {
            label: "Штраф за документом перехідного періоду 2022 року не розраховано",
            kind: NoticeKind::Info,
            condition: "ПН чи РК складено з 01.02.2022 по 31.05.2022",
            norm: NoticeNorm::law("ПКУ", "пп. 69.1 підрозд. 10 розд. XX"),
            fix: Fix::Informational,
        },
        /// A document registered after its deadline.
        RegistrationLate = "vat.registration_late" => NoticeSpec {
            label: "Порушено строк реєстрації в ЄРПН",
            kind: NoticeKind::Info,
            condition: "ПН чи РК зареєстровано в ЄРПН пізніше граничного строку реєстрації",
            norm: NoticeNorm::law("ПКУ", "п. 120-1.1, 201.10"),
            fix: Fix::Informational,
        },
        /// An adjustment recorded as registered while its tax invoice is not registered.
        AdjustmentInvoiceUnregistered = "vat.adjustment_invoice_unregistered" => NoticeSpec {
            label: "РК до незареєстрованої ПН",
            kind: NoticeKind::Warning,
            condition: "Розрахунок коригування внесено як зареєстрований, а податкову накладну, \
                        до якої його складено, на ту дату в ЄРПН не зареєстровано",
            norm: NoticeNorm::law("ПКУ", "п. 192.1"),
            fix: Fix::method(
                "vat.erpn.record",
                "Внесіть реєстрацію податкової накладної, потім перевірте реєстрацію розрахунку коригування",
            ),
        },
        /// ΣНакл of the books negative after a registration ЄРПН made.
        SeaLimitNegative = "vat.sea_limit_negative" => NoticeSpec {
            label: "Ліміт реєстрації в програмі від'ємний",
            kind: NoticeKind::Warning,
            condition: "Після внесеної реєстрації ПН чи РК на збільшення ΣНакл за даними програми \
                        від'ємна, хоча ЄРПН документ зареєстрував",
            norm: NoticeNorm::law("ПКУ", "п. 200¹.3"),
            fix: Fix::document_with(
                Cap::MoneyPayment(HolderKind::Bank).code(),
                "Внесіть поповнення електронного рахунку ПДВ і залишок ΣНакл, щоб ліміт реєстрації в програмі збігався з Електронним кабінетом",
            ),
        },

        // ── the import of the incoming tax invoices ─────────────────────────────────────────
        /// The file passes the XSD but not the format of наказ № 729.
        ImportFileFormat = "vat.import_file_format" => NoticeSpec {
            label: "Файл не відповідає формату наказу № 729",
            kind: NoticeKind::Info,
            condition: "Файл ПН чи РК відповідає схемі XSD, але має відхилення від формату \
                        (кодування, директива XML, пробіли між елементами)",
            norm: NoticeNorm::law("Наказ № 729", "формат електронного документа"),
            fix: Fix::Informational,
        },
        /// Several counterparties of the seller's ІПН: the import took one.
        ImportSellerAmbiguous = "vat.import_seller_ambiguous" => NoticeSpec {
            label: "Кілька контрагентів з ІПН продавця",
            kind: NoticeKind::Warning,
            condition: "У довіднику кілька контрагентів з ІПН продавця файлу: імпорт обрав \
                        одного",
            norm: NoticeNorm::Program {
                reason: "Податковий кредит належить до постачальника, а програма обрала картку сама",
            },
            fix: Fix::field(
                "vat.incoming_tax_invoice",
                "counterparty",
                "Перевірте контрагента документа",
            ),
        },
        /// A registered document of the seller has the date and the sum of the file and another
        /// number.
        ImportSimilarDocument = "vat.import_similar_document" => NoticeSpec {
            label: "Схожа вхідна ПН чи РК уже є",
            kind: NoticeKind::Warning,
            condition: "Уже зареєстрований документ того самого постачальника має дату й суму \
                        файлу, але інший номер",
            norm: NoticeNorm::Program {
                reason: "Накладну, внесену вручну з помилкою в номері, імпорт не впізнає за \
                         номером, і податковий кредит було б враховано двічі",
            },
            fix: Fix::field(
                "vat.incoming_tax_invoice",
                "supplierNumber",
                "Якщо це той самий документ, виправте номер у ньому й не імпортуйте файл",
            ),
        },
        /// An adjustment of a tax invoice that the same import creates.
        ImportAdjustmentOfBatch = "vat.import_adjustment_of_batch" => NoticeSpec {
            label: "РК до ПН з цього самого імпорту",
            kind: NoticeKind::Info,
            condition: "Розрахунок коригування файлу складено до ПН, яку створить цей самий \
                        імпорт з іншого файлу",
            norm: NoticeNorm::Program {
                reason: "Бухгалтер бачить, чому РК без наявної ПН буде створено",
            },
            fix: Fix::Informational,
        },
        /// The import creates the counterparty of the seller.
        ImportSellerCreated = "vat.import_seller_created" => NoticeSpec {
            label: "Буде створено контрагента з даних файлу",
            kind: NoticeKind::Info,
            condition: "У довіднику немає контрагента з ІПН продавця файлу: імпорт створить його з \
                        даних файлу",
            norm: NoticeNorm::Program {
                reason: "Бухгалтер бачить, які картки контрагентів імпорт додасть до довідника",
            },
            fix: Fix::Informational,
        },
        /// The created document could not be posted and is left a draft.
        ImportNotPosted = "vat.import_not_posted" => NoticeSpec {
            label: "Імпортований документ не проведено",
            kind: NoticeKind::Warning,
            condition: "Імпорт із проведенням створив документ, але провести його не вдалося: \
                        документ лишився чернеткою",
            norm: NoticeNorm::Program {
                reason: "Чернетка не дає податкового кредиту",
            },
            fix: Fix::method("doc.post", "Виправте документ і проведіть його"),
        },
        /// The sums of the created document differ from those in the file.
        ImportSumsDiffer = "vat.import_sums_differ" => NoticeSpec {
            label: "Суми документа відрізняються від файлу",
            kind: NoticeKind::Warning,
            condition: "Загальна сума чи ПДВ створеного документа не дорівнюють сумам розділу А \
                        файлу",
            norm: NoticeNorm::Program {
                reason: "Податковий кредит — за сумою зареєстрованої ПН постачальника",
            },
            fix: Fix::field(
                "vat.incoming_tax_invoice",
                "goods.total",
                "Перевірте рядки документа",
            ),
        },
        /// The import could not create the document of a file.
        ImportFileFailed = "vat.import_file_failed" => NoticeSpec {
            label: "Документ з файлу не створено",
            kind: NoticeKind::Error,
            condition: "Імпорт не зміг записати документ файлу: документ не створено",
            norm: NoticeNorm::Program {
                reason: "Файл, з якого документ не створено, не дає податкового кредиту",
            },
            fix: Fix::method(
                "vat.incomingInvoice.import",
                "Усуньте причину і імпортуйте файл ще раз",
            ),
        },
    }
}
