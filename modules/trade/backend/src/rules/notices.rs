//! The notice catalog of the `trade` module (the frame is `engine::notice`): the warnings of the
//! trade documents, of the closing step `trade.settlements_check` and of the package of form
//! № 9-ЗЕЗ.

use engine::notice::{Confirmation, Fix, NoticeKind, NoticeNorm, NoticeSpec};

/// Why the program warns about the rate of a currency.
const NO_RATE: &str = "Без курсу НБУ на дату документа немає гривневих сум: документ не \
                       проведеться, доки курс не задано";
/// Set the NBU rate of the date.
const SET_RATE: Fix = Fix::method(
    "rates.set",
    "Задайте курс НБУ на дату документа в розділі «Банк і каса» → «Курси валют»",
);

engine::notices! {
    /// The notices of the module `trade`.
    pub enum TradeNotice {
        /// A VIN or IMEI in a sale row has neither the format of a VIN (17 characters, ISO 3779)
        /// nor that of an IMEI (15 digits with a Luhn check digit). The law requires the code but
        /// does not set its format (пп. «е» п. 201.1 ПКУ), so the code is accepted once the
        /// accountant confirms it. The confirmation is a flag on the row, kept with the sale.
        UnitCodesNonStandard = "trade.unit_codes_non_standard" => NoticeSpec {
            label: "Нестандартний VIN-код чи IMEI не підтверджено",
            kind: NoticeKind::Confirm {
                confirmation: Confirmation::Field {
                    object: "trade.sales_invoice",
                    field: "goods.unitCodesConfirmed",
                },
            },
            condition: "Код одиниці в рядку реалізації не має формату VIN-коду (17 знаків) чи \
                        IMEI (15 цифр з контрольною цифрою), а позначку «Нестандартні коди \
                        підтверджено» в рядку не поставлено",
            norm: NoticeNorm::Reading,
            fix: Fix::field(
                "trade.sales_invoice",
                "goods.unitCodes",
                "Виправте VIN-код чи IMEI в рядку або, якщо код одиниці справді такий, позначте «Нестандартні коди підтверджено»",
            ),
        },
        /// The unit codes in a sale row that the accountant confirmed as non-standard.
        UnitCodesConfirmedNonStandard = "trade.unit_codes_confirmed_non_standard" => NoticeSpec {
            label: "Нестандартні коди одиниць підтверджено",
            kind: NoticeKind::Info,
            condition: "Коди одиниць рядка реалізації не мають формату VIN-коду чи IMEI, а бухгалтер \
                        позначив «Нестандартні коди підтверджено»",
            norm: NoticeNorm::Reading,
            fix: Fix::Informational,
        },

        // ── the closing ──────────────────────────────────────────────────────────────────────
        /// `trade.settlements_check`: a trade document of the month left as a draft.
        UnpostedDocument = "trade.unposted_document" => NoticeSpec {
            label: "Торговий документ не проведено",
            kind: NoticeKind::Warning,
            condition: "Реалізація, повернення від покупця, коригування реалізації, надходження, \
                        повернення постачальнику чи взаємозалік місяця збережено як чернетку і \
                        не позначено на вилучення",
            norm: NoticeNorm::Program {
                reason: "Суми чернетки не потрапили в облік і розрахунки: місяць закриється без \
                         них",
            },
            fix: Fix::method(
                "doc.post",
                "Відкрийте документ і проведіть його або позначте на вилучення",
            ),
        },
        /// `trade.settlements_check`: on one side of a counterparty an advance under one contract
        /// and a debt under another.
        AdvanceAndDebt = "trade.advance_and_debt" => NoticeSpec {
            label: "Аванс за одним договором і борг за іншим",
            kind: NoticeKind::Info,
            condition: "На кінець місяця з одного боку розрахунків з контрагентом є аванс за \
                        одним договором і борг за іншим",
            norm: NoticeNorm::Program {
                reason: "Розрахунки ведуться за договорами: аванс одного договору не \
                         зараховується в борг іншого, тож сальдо контрагента може бути \
                         розгорнутим",
            },
            fix: Fix::report(
                "trade.reconciliation_act",
                "Перевірте договори в документах оплати й відвантаження або перенесіть аванс ручною операцією",
            ),
        },
        /// `trade.settlements_check`: the limit term for the settlements of an export or of an
        /// import advance has run out by the end of the month (Закон № 2473-VIII ст. 13 ч. 5,
        /// Постанова НБУ № 18 п. 14-2).
        FxSettlementTerm = "trade.fx_settlement_term" => NoticeSpec {
            label: "Сплив граничний строк розрахунків за ЗЕД",
            kind: NoticeKind::Warning,
            condition: "На кінець місяця за експортом не надійшли кошти або за авансом за імпорт \
                        не поставлено товар, а граничний строк розрахунків уже сплив",
            norm: NoticeNorm::law("Постанова НБУ № 18", "п. 14-2"),
            fix: Fix::report(
                "trade.fx_settlement_terms",
                "Перевірте надходження коштів (поставку товару) або висновок про продовження строку; звіт «Контроль граничних строків розрахунків ЗЕД» показує всі операції",
            ),
        },
        /// `trade.settlements_check`: an advance of a buyer in a foreign currency has not moved
        /// since before the month.
        FxOverpaymentIdle = "trade.fx_overpayment_idle" => NoticeSpec {
            label: "Валютна переплата покупця без руху",
            kind: NoticeKind::Warning,
            condition: "На кінець місяця покупець має переплату за договором в іноземній валюті, \
                        а останній рух у валюті за цим договором був до початку місяця",
            norm: NoticeNorm::Reading,
            fix: Fix::document(
                "trade.refund_demand",
                "Якщо покупець вимагає повернути переплату або сторони так домовилися, оформіть «Вимогу про повернення переплати» датою цього документа; якщо переплату зарахують у наступну поставку, нічого робити не треба",
            ),
        },

        // ── № 9-ЗЕЗ ──────────────────────────────────────────────────────────────────────────
        /// № 9-ЗЕЗ for a quarter with no export or import of services: it is filed with the mark
        /// «відсутність даних» (ZERO_ZVIT).
        Stat9zezZeroReport = "trade.stat_9zez_zero_report" => NoticeSpec {
            label: "№ 9-ЗЕЗ без даних",
            kind: NoticeKind::Info,
            condition: "За квартал немає операцій з експорту чи імпорту послуг, тож файл № 9-ЗЕЗ \
                        має позначку «відсутність даних»",
            norm: NoticeNorm::law("Наказ Держстату № 132", "бланк № 9-ЗЕЗ"),
            fix: Fix::Informational,
        },
        /// № 9-ЗЕЗ: a row of the quarter with a sum of zero or less is not filed.
        Stat9zezRowNotPositive = "trade.stat_9zez_row_not_positive" => NoticeSpec {
            label: "Рядок № 9-ЗЕЗ з сумою не більше нуля не подається",
            kind: NoticeKind::Warning,
            condition: "Сума операцій кварталу за ключем рядка № 9-ЗЕЗ (код КЗЕП, країна, \
                        валюта) не більша за нуль",
            norm: NoticeNorm::Reading,
            fix: Fix::report(
                "trade.stat_9zez",
                "Перевірте коригування кварталу за звітом «№ 9-ЗЕЗ»: від'ємних рядків бланк не має",
            ),
        },
        /// № 9-ЗЕЗ with travel: chekchek does not count the people for the travel tables.
        Stat9zezTravelPersons = "trade.stat_9zez_travel_persons" => NoticeSpec {
            label: "Кількість осіб подорожей № 9-ЗЕЗ не пораховано",
            kind: NoticeKind::Warning,
            condition: "У кварталі є експорт чи імпорт послуг, пов'язаних з подорожами",
            norm: NoticeNorm::law("Наказ Держстату № 132", "бланк № 9-ЗЕЗ, розд. 3, 4"),
            fix: Fix::report(
                "trade.stat_9zez",
                "Заповніть кількість осіб у таблицях подорожей у програмі подання звіту",
            ),
        },

        /// The report «№ 9-ЗЕЗ» has rows: explains how to copy them by hand into the respondent's
        /// cabinet.
        Stat9zezManualTransfer = "trade.stat_9zez_manual_transfer" => NoticeSpec {
            label: "Як перенести рядки № 9-ЗЕЗ у «Кабінет респондента»",
            kind: NoticeKind::Info,
            condition: "Звіт «№ 9-ЗЕЗ» за квартал має рядки експорту чи імпорту послуг",
            norm: NoticeNorm::law("Наказ Держстату № 132", "бланк № 9-ЗЕЗ"),
            fix: Fix::Informational,
        },
        /// № 9-ЗЕЗ: a service of the quarter has no code by КЗЕП: its row has no columns А, Б.
        Stat9zezKzepMissing = "trade.stat_9zez_kzep_missing" => NoticeSpec {
            label: "Послуга № 9-ЗЕЗ без коду КЗЕП",
            kind: NoticeKind::Warning,
            condition: "У кварталі є експорт чи імпорт послуги, у картці номенклатури якої не \
                        заповнено код послуги за КЗЕП",
            norm: NoticeNorm::law("Наказ Держстату № 132", "бланк № 9-ЗЕЗ, гр. А, Б"),
            fix: Fix::field(
                "item",
                "kzep",
                "Заповніть «Код послуги за КЗЕП» у картці номенклатури",
            ),
        },
        /// Control of settlement terms: the books reach back before 07.02.2019, when the terms of
        /// Закон № 185/94-ВР applied; chekchek does not control those terms.
        FxTermsBefore2019 = "trade.fx_terms_before_2019" => NoticeSpec {
            label: "Строки розрахунків до 07.02.2019 не контролюються",
            kind: NoticeKind::Info,
            condition: "Початок обліку організації (або дата звіту, якщо вона раніша) — до \
                        07.02.2019, коли діяли строки Закону № 185/94-ВР",
            norm: NoticeNorm::law(
                "Закон від 23.09.1994 № 185/94-ВР «Про порядок здійснення розрахунків в іноземній валюті»",
                "ст. 1",
            ),
            fix: Fix::Informational,
        },

        // ── the VAT of the purchases ─────────────────────────────────────────────────────────
        /// A VAT payer's purchase from a nonresident: the document has no VAT, and the tax credit
        /// comes from the customs declaration; services are taxed by the recipient.
        NonresidentSupplierNoVat = "trade.nonresident_supplier_no_vat" => NoticeSpec {
            label: "Нерезидент: ПДВ у документі не виділяється",
            kind: NoticeKind::Warning,
            condition: "Організація — платник ПДВ на дату документа, а постачальник — нерезидент",
            norm: NoticeNorm::law("ПКУ", "пп. «в» п. 185.1, п. 187.8, 201.12, 208.2, ст. 206"),
            fix: Fix::document(
                "trade.customs_declaration",
                "Для товарів створіть «Митна декларація (імпорт)» на підставі документа; на послуги нерезидента з місцем постачання в Україні — податкова накладна типу 14",
            ),
        },
        /// A purchase of a VAT payer from a resident non-payer under a contract with VAT: no tax
        /// credit without a registered tax invoice of a VAT payer (п. 198.6 ПКУ).
        NonPayerSupplierVatContract = "trade.non_payer_supplier_vat_contract" => NoticeSpec {
            label: "Постачальник не є платником ПДВ, а договір — з ПДВ",
            kind: NoticeKind::Warning,
            condition: "Організація — платник ПДВ на дату документа, постачальник-резидент за \
                        карткою не є платником ПДВ, а договір передбачає ціни з ПДВ",
            norm: NoticeNorm::law("ПКУ", "п. 198.6"),
            fix: Fix::catalog(
                "counterparty",
                "Якщо постачальник зареєстрований платником ПДВ, позначте це в його картці",
            ),
        },
        /// The same purchase under the recipient VAT option: the calculation of the liabilities and
        /// its deadlines (п. 208.4 ПКУ).
        RecipientVatCalculationDue = "trade.recipient_vat_calculation_due" => NoticeSpec {
            label: "Розрахунок ПДВ отримувача послуг нерезидента",
            kind: NoticeKind::Info,
            condition: "Організація — платник єдиного податку груп 1–3 без ПДВ — купує послуги \
                        нерезидента з місцем постачання в Україні, а облікова політика нараховує \
                        ПДВ отримувача",
            norm: NoticeNorm::law("ПКУ", "п. 208.2, 208.4"),
            fix: Fix::Informational,
        },
        /// The price mode of a document differs from the one its contract has now.
        ContractVatModeChanged = "trade.contract_vat_mode_changed" => NoticeSpec {
            label: "Режим цін документа і договору різний",
            kind: NoticeKind::Warning,
            condition: "Документ записано з режимом цін, який тоді мав договір, а в договорі \
                        тепер інший режим цін",
            norm: NoticeNorm::Program {
                reason: "Документ буде проведено за власним режимом цін, а не за поточними \
                         умовами договору: екран не має показувати одне, а проводити інше",
            },
            fix: Fix::catalog(
                "contract",
                "Якщо умови договору змінилися й для цього документа, змініть поле «Ціни» документа",
            ),
        },
        /// A document in the foreign currency of its contract with no NBU rate on its date: posting
        /// will be rejected with the same text.
        CurrencyRateMissing = "trade.currency_rate_missing" => NoticeSpec {
            label: "Немає курсу НБУ на дату документа",
            kind: NoticeKind::Warning,
            condition: "Документ в іноземній валюті договору, а курсу НБУ цієї валюти на дату \
                        документа немає",
            norm: NoticeNorm::Program { reason: NO_RATE },
            fix: SET_RATE,
        },
        /// A posted import receipt with goods while no posted customs declaration is based on it.
        CustomsDeclarationMissing = "trade.customs_declaration_missing" => NoticeSpec {
            label: "Митну декларацію на імпорт не створено",
            kind: NoticeKind::Warning,
            condition: "Проведене надходження імпорту з товарами, а проведеної митної декларації \
                        на його підставі немає",
            norm: NoticeNorm::law("ПКУ", "пп. «в» п. 185.1, п. 187.8, 198.2, 201.12, ст. 206"),
            fix: Fix::document(
                "trade.customs_declaration",
                "Створіть «Митна декларація (імпорт)» на підставі цього надходження",
            ),
        },
        /// A VAT payer's purchase (or return) of a nonresident's services with the place of supply
        /// in Ukraine: the «На підставі» menu of the VAT module answers whether to draw up a tax
        /// invoice of type 14 on it.
        ReverseChargeInvoice = "trade.reverse_charge_invoice" => NoticeSpec {
            label: "Податкова накладна типу 14 на послуги нерезидента",
            kind: NoticeKind::Warning,
            condition: "Організація — платник ПДВ, документ має послуги нерезидента з місцем \
                        постачання в Україні",
            norm: NoticeNorm::law("ПКУ", "п. 208.2"),
            fix: Fix::document_with(
                engine::caps::Cap::TaxInvoice(engine::settlements::Side::Customer).code(),
                "Складіть податкову накладну типу 14 на підставі документа, якщо її ще не складено на першу подію",
            ),
        },

        // ── the returns ──────────────────────────────────────────────────────────────────────
        /// A sales return at a price that matches none of the item's prices in the sale (п. 192.1
        /// ПКУ: a return reverses the supply at its price).
        CustomerReturnPriceDiffers = "trade.customer_return_price_differs" => NoticeSpec {
            label: "Ціна повернення від покупця відрізняється від ціни реалізації",
            kind: NoticeKind::Warning,
            condition: "Ціна рядка повернення від покупця не дорівнює жодній ціні цього товару в \
                        проведеній реалізації-підставі (з урахуванням її коригувань)",
            norm: NoticeNorm::law("ПКУ", "п. 192.1"),
            fix: Fix::field(
                "trade.customer_return",
                "goods.price",
                "Поверніть товар за ціною реалізації; зміну ціни за домовленістю сторін оформіть «Коригуванням реалізації»",
            ),
        },
        /// A return to the supplier at a price that matches none of the item's prices in the
        /// receipt.
        SupplierReturnPriceDiffers = "trade.supplier_return_price_differs" => NoticeSpec {
            label: "Ціна повернення постачальнику відрізняється від ціни надходження",
            kind: NoticeKind::Warning,
            condition: "Ціна рядка повернення постачальнику не дорівнює жодній ціні цього товару \
                        в проведеному надходженні-підставі",
            norm: NoticeNorm::law("ПКУ", "п. 192.1"),
            fix: Fix::field(
                "trade.supplier_return",
                "goods.price",
                "Поверніть товар за ціною надходження: розрахунок коригування має збігатися з податковою накладною",
            ),
        },
        /// A posted return to the supplier whose goods did not all come from the batch of its
        /// receipt: the rest was valued by the inventory method, and the difference went to 719 /
        /// 949.
        ReturnFromOtherBatch = "trade.return_from_other_batch" => NoticeSpec {
            label: "Повернення не з партії надходження",
            kind: NoticeKind::Info,
            condition: "Проведене повернення постачальнику списало частину товару не з партії \
                        свого надходження: партію вже продано або списано",
            norm: NoticeNorm::Program {
                reason: "Різницю між ціною повернення і собівартістю за методом оцінки запасів \
                         віднесено на 719 чи 949",
            },
            fix: Fix::Informational,
        },

        // ── the customs declaration ──────────────────────────────────────────────────────────
        /// A customs declaration from an import receipt without an NBU rate of its currency on its
        /// date (ст. 3¹ Митного кодексу, п. 39¹.1 ПКУ).
        CustomsRateMissing = "trade.customs_rate_missing" => NoticeSpec {
            label: "Немає курсу НБУ на дату митної декларації",
            kind: NoticeKind::Warning,
            condition: "Митна декларація за надходженням у валюті, а курсу НБУ цієї валюти на \
                        дату декларації немає",
            norm: NoticeNorm::law("ПКУ", "п. 39¹.1"),
            fix: SET_RATE,
        },
        /// A customs declaration valued at the last known rate older than the last working day
        /// before its date.
        CustomsRateStale = "trade.customs_rate_stale" => NoticeSpec {
            label: "Курс НБУ на дату митної декларації не завантажено",
            kind: NoticeKind::Warning,
            condition: "Останній відомий курс НБУ валюти митної декларації встановлено раніше за \
                        останній робочий день перед датою декларації",
            norm: NoticeNorm::Reading,
            fix: SET_RATE,
        },
        /// A customs declaration dated differently from its receipt, at a different NBU rate: the
        /// customs value is at the rate of the day of the declaration.
        CustomsRateDiffers = "trade.customs_rate_differs" => NoticeSpec {
            label: "Курс митної декларації відрізняється від курсу надходження",
            kind: NoticeKind::Warning,
            condition: "Дата митної декларації відрізняється від дати надходження, а курс НБУ \
                        валюти на ці дати різний",
            norm: NoticeNorm::law("ПКУ", "п. 39¹.1, 190.1"),
            fix: Fix::field(
                "trade.customs_declaration",
                "rate",
                "Перевірте дату декларації — зазвичай це дата митного оформлення, якою оприбутковано товар",
            ),
        },

        // ── «Коригування реалізації» ─────────────────────────────────────────────────────────
        /// A sales adjustment without the basis of the change (ст. 9 Закону № 996-XIV, п. 192.1
        /// ПКУ).
        AdjustmentBasisMissing = "trade.adjustment_basis_missing" => NoticeSpec {
            label: "Не вказано підставу зміни ціни",
            kind: NoticeKind::Warning,
            condition: "У коригуванні реалізації не заповнено підставу зміни ціни",
            norm: NoticeNorm::law("Закон № 996-XIV", "ст. 9"),
            fix: Fix::field(
                "trade.sales_adjustment",
                "basis",
                "Вкажіть підставу — додаткову угоду чи протокол погодження ціни",
            ),
        },
        /// A price decrease on a sale to a buyer who was not a VAT payer on the sale date: the
        /// liabilities are not decreased (п. 192.2 ПКУ).
        AdjustmentNonPayerNoDecrease = "trade.adjustment_non_payer_no_decrease" => NoticeSpec {
            label: "Зменшення ціни неплатнику не зменшує ПЗ",
            kind: NoticeKind::Warning,
            condition: "Організація — платник ПДВ, коригування зменшує ціну, а покупець не був \
                        платником ПДВ на дату реалізації",
            norm: NoticeNorm::law("ПКУ", "п. 192.2"),
            fix: Fix::document(
                "trade.customer_return",
                "Якщо товар повертають, оформіть «Повернення товарів від покупця»",
            ),
        },
        /// A price of goods lowered below their purchase price: the tax base of the supply may not
        /// be lower than the purchase price (п. 188.1 ПКУ).
        AdjustmentBelowPurchasePrice = "trade.adjustment_below_purchase_price" => NoticeSpec {
            label: "Ціна після коригування нижча за ціну придбання",
            kind: NoticeKind::Warning,
            condition: "Організація — платник ПДВ, вартість рядка товарів без ПДВ після \
                        коригування нижча за його собівартість у реалізації",
            norm: NoticeNorm::law("ПКУ", "п. 188.1"),
            fix: Fix::field(
                "trade.sales_adjustment",
                "goods.price",
                "Перевірте ціну: на різницю з ціною придбання програма нараховує податкові зобов'язання",
            ),
        },
        /// A manual decrease of the liabilities under the contract: the generator does not see it
        /// and issues its own adjustment for this document.
        AdjustmentManualTaxAdjustment = "trade.adjustment_manual_tax_adjustment" => NoticeSpec {
            label: "За договором є ручний розрахунок коригування",
            kind: NoticeKind::Warning,
            condition: "Організація — платник ПДВ, а за договором коригування реалізації після \
                        дати реалізації є проведений розрахунок коригування на зменшення без \
                        документа-підстави",
            norm: NoticeNorm::Program {
                reason: "Генератор податкових документів складе розрахунок коригування і за цим \
                         коригуванням реалізації: зменшення може задвоїтися",
            },
            fix: Fix::method(
                "doc.markDeleted",
                "Якщо ручний розрахунок коригування зменшує ту саму суму, позначте на вилучення новий",
            ),
        },

        // ── the sale ─────────────────────────────────────────────────────────────────────────
        /// An export of goods of a VAT payer without the number of the customs declaration
        /// (пп. 195.1.1 ПКУ).
        ExportCustomsNumberMissing = "trade.export_customs_number_missing" => NoticeSpec {
            label: "Не вказано номер митної декларації експорту",
            kind: NoticeKind::Warning,
            condition: "Організація — платник ПДВ, реалізація на експорт з товарами, вивезеними з \
                        України, а номер митної декларації не заповнено",
            norm: NoticeNorm::law("ПКУ", "пп. 195.1.1"),
            fix: Fix::field(
                "trade.sales_invoice",
                "customsDeclarationNumber",
                "Вкажіть номер митної декларації — він потрапить у податкову накладну типу 07",
            ),
        },
        /// A service in a sale marked «Безоплатно»: no revenue, and liabilities on the minimum
        /// base.
        FreeService = "trade.free_service" => NoticeSpec {
            label: "Безоплатна послуга",
            kind: NoticeKind::Info,
            condition: "Організація — платник ПДВ, рядок послуги реалізації позначено «Безоплатно»",
            norm: NoticeNorm::law("ПКУ", "п. 188.1"),
            fix: Fix::Informational,
        },

        // ── the other documents ──────────────────────────────────────────────────────────────
        /// A purchase adjustment of goods sold in an earlier year: the change goes to other income
        /// or expenses and may be an event after the balance date (НП(С)БО 6).
        PurchaseAdjustmentEarlierYear = "trade.purchase_adjustment_earlier_year" => NoticeSpec {
            label: "Зміна ціни товару, проданого в попередніх роках",
            kind: NoticeKind::Warning,
            condition: "Частину товару з надходження, ціну якого змінює коригування, продано в \
                        попередніх роках",
            norm: NoticeNorm::law("НП(С)БО 6", "п. 9"),
            fix: Fix::field(
                "trade.purchase_adjustment",
                "goods.amount",
                "Перевірте, чи не є зміна ціни подією після дати балансу",
            ),
        },
        /// A purchase adjustment of goods gone by an issue that is not a sale or an expense.
        PurchaseAdjustmentOtherIssue = "trade.purchase_adjustment_other_issue" => NoticeSpec {
            label: "Зміна ціни товару, що вибув не реалізацією",
            kind: NoticeKind::Warning,
            condition: "Частина товару з надходження, ціну якого змінює коригування, вибула не \
                        реалізацією й не на витрати: повернення постачальнику, передача на \
                        комісію чи в переробку",
            norm: NoticeNorm::Program {
                reason: "Зміну ціни такої частини віднесено на інші операційні доходи чи \
                         витрати, а не на рахунок того вибуття",
            },
            fix: Fix::document(
                "manual_operation",
                "За потреби перенесіть суму на рахунок того вибуття ручною операцією",
            ),
        },
        /// A share of a batch's additional costs for goods that left in an earlier year, or by an
        /// issue whose account cannot take it, goes to 949 (НП(С)БО 9 п. 9).
        AdditionalCostsUnfollowed = "trade.additional_costs_unfollowed" => NoticeSpec {
            label: "Частку додаткових витрат віднесено на інші витрати",
            kind: NoticeKind::Warning,
            condition: "Частина партії, на яку розподілено додаткові витрати, вибула в минулому \
                        році або так, що частку витрат не можна віднести на рахунок того вибуття",
            norm: NoticeNorm::law("НП(С)БО 9", "п. 9"),
            fix: Fix::document(
                "manual_operation",
                "За потреби перенесіть частку витрат з рахунку 949 ручною операцією",
            ),
        },
        /// A transport note row with no gross weight whose item has no unit mass.
        TransportUnitWeightMissing = "trade.transport_unit_weight_missing" => NoticeSpec {
            label: "Не зазначено масу одиниці товару",
            kind: NoticeKind::Warning,
            condition: "У рядку товарно-транспортної накладної маса брутто порожня, а в картці \
                        номенклатури немає маси одиниці",
            norm: NoticeNorm::Program {
                reason: "Масу брутто рядка рахує програма з маси одиниці товару; без неї масу \
                         треба ввести вручну",
            },
            fix: Fix::field(
                "trade.transport_note",
                "goods.grossWeightKg",
                "Введіть масу брутто в рядку або масу одиниці в картці номенклатури",
            ),
        },
        /// An assignment of the right to an advance where the debtor is a VAT payer: the tax
        /// invoice on the advance stays with the first buyer.
        AdvanceDebtorInvoiceStays = "trade.advance_debtor_invoice_stays" => NoticeSpec {
            label: "ПН на аванс лишається на первісного покупця",
            kind: NoticeKind::Info,
            condition: "Організація — платник ПДВ, документ відступлення переводить на нового \
                        покупця аванс, що його отримала організація",
            norm: NoticeNorm::Reading,
            fix: Fix::Informational,
        },
        /// The organization is the debtor of an assignment without the notice of the debtor (ЦКУ
        /// ст. 516 ч. 2).
        AssignmentNoticeMissing = "trade.assignment_notice_missing" => NoticeSpec {
            label: "Немає повідомлення про заміну кредитора",
            kind: NoticeKind::Warning,
            condition: "Організація — боржник у відступленні права вимоги, а номер і дату \
                        письмового повідомлення про заміну кредитора не заповнено",
            norm: NoticeNorm::law("ЦКУ", "ст. 516 ч. 2"),
            fix: Fix::field(
                "trade.claim_assignment",
                "notice",
                "Зазначте номер і дату повідомлення про заміну кредитора",
            ),
        },
        /// The assignor of the right to an advance whose VAT is not yet in the tax credit: it is
        /// not compensated.
        AdvanceAssignorCreditWaiting = "trade.advance_assignor_credit_waiting" => NoticeSpec {
            label: "ПДВ відступленого авансу без податкового кредиту",
            kind: NoticeKind::Warning,
            condition: "Організація відступає право на аванс, ПДВ якого ще не в податковому \
                        кредиті: зареєстрованої податкової накладної постачальника немає або \
                        вона покриває не все",
            norm: NoticeNorm::Reading,
            fix: Fix::document_with(
                engine::caps::Cap::TaxInvoice(engine::settlements::Side::Supplier).code(),
                "Зареєструйте вхідну податкову накладну постачальника на аванс",
            ),
        },
        /// An offset with a nonresident that settles a debt for an export of goods: the currency
        /// supervision is not ended by the offset (п. 14-6 Постанови НБУ № 18).
        OffsetKeepsFxSupervision = "trade.offset_keeps_fx_supervision" => NoticeSpec {
            label: "Взаємозалік не завершує валютного нагляду",
            kind: NoticeKind::Warning,
            condition: "Взаємозалік з нерезидентом погашає борг за експортом товарів під валютним \
                        наглядом, з 06.09.2022",
            norm: NoticeNorm::law("Постанова НБУ № 18", "п. 14-6"),
            fix: Fix::report(
                "trade.fx_settlement_terms",
                "Стежте за граничним строком розрахунків за звітом «Контроль граничних строків розрахунків ЗЕД»",
            ),
        },
    }
}
