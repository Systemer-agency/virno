//! The catalog of notices of the module (the framework is `engine::notice`). The codes are
//! `retail.<name>`: the warnings of the retail documents and the diagnostics of the closing steps
//! `retail.checks`, `retail.markup` and `retail.transit_check`.

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

/// Why the program warns about a Z-report that changed the books after it was valued.
const REVALUED_LATER: &str = "Документ розраховано за залишками 282 і 285, які відтоді змінилися: \
     без перепроведення списання й націнка місяця лишаються за старими сумами";
/// Repost the documents of the month, then close it again.
const REPOST: Fix = Fix::method(
    "doc.repost",
    "Перепроведіть документи місяця, потім перезакрийте місяць",
);
/// The fix for the conditional supply mark of a write-off row.
const WRITEOFF_MARK: Fix = Fix::field(
    "retail.writeoff",
    "goods.conditionalSupply",
    "Позначте «ПЗ з ПДВ» у рядку або, якщо причину підтверджено документами, лишіть рядок без позначки",
);

engine::notices! {
    /// The notices of the module `retail`.
    pub enum RetailNotice {
        /// 285 «Торгова націнка» typed in a manual operation (or as the corresponding account of
        /// «Інша операція»). The correction is legal (Інструкція № 291, субрах. 285: «…або способом
        /// сторно»), but the retail register does not keep the markup, so it does not see it.
        Markup285Manual = "retail.markup_285_manual" => NoticeSpec {
            label: "Торгову націнку скориговано вручну",
            kind: NoticeKind::Warning,
            condition: "Рядок ручної операції чи «Іншої операції» на субрахунку 285 «Торгова \
                        націнка»",
            norm: NoticeNorm::law("Інструкція № 291", "субрах. 285"),
            fix: Fix::report(
                "retail.markup_calc",
                "Перевірте коригування за звітом про торгову націнку",
            ),
        },

        // ── the closing ──────────────────────────────────────────────────────────────────────
        /// `retail.transit_check`: money in transit (333) not reimbursed by the bank within the
        /// days of the policy (`retail.transitDays`), FIFO by the oldest debit.
        TransitOverdue = "retail.transit_overdue" => NoticeSpec {
            label: "Кошти в дорозі не відшкодовано вчасно",
            kind: NoticeKind::Warning,
            condition: "На кінець місяця на рахунку 333 лишається сума, внесена раніше, ніж за \
                        строк відшкодування еквайрингу облікової політики до кінця місяця, — \
                        після того як відшкодування банку погасили найстаріші суми",
            norm: NoticeNorm::Program {
                reason: "Сума, яку банк-еквайр чи інкасатор не зарахував у строк, — ознака, що \
                         кошти не надійшли або надходження на рахунок не введено",
            },
            fix: Fix::document_with(
                engine::caps::Cap::MoneyReceipt(engine::cash::HolderKind::Bank).code(),
                "Звірте виписку банку з Z-звітами й оформіть надходження на банківський рахунок або внесення готівки на рахунок",
            ),
        },
        /// `retail.markup`: a store whose markup is kept per item has a remainder of 285 without an
        /// item, which cannot be attributed to the goods sold; the closing stops.
        MarkupUnassigned = "retail.markup_unassigned" => NoticeSpec {
            label: "Торгову націнку не розподілено за товарами",
            kind: NoticeKind::Error,
            condition: "Облікова політика веде середню націнку магазину за кожним товаром, а на \
                        субрахунку 285 магазину є залишок без товару",
            norm: NoticeNorm::Program {
                reason: "Залишок 285 без товару не можна віднести на реалізовані товари: \
                         списання націнки місяця було б неповним",
            },
            fix: Fix::policy(
                "retail.markupScope",
                "Розподіліть залишок 285 магазину за товарами ручною операцією або поверніть розрахунок націнки «за магазином»",
            ),
        },
        /// `retail.markup`: the sale value of the scope (282 at the end of the month plus the
        /// realization) is not positive, so there is no average percentage; the closing stops.
        MarkupNoBase = "retail.markup_no_base" => NoticeSpec {
            label: "Немає продажної вартості для середньої націнки",
            kind: NoticeKind::Error,
            condition: "За місяць у магазині є реалізація, а сума залишку рахунку 282 на кінець місяця \
                        й реалізації за місяць не більша за нуль",
            norm: NoticeNorm::law("НП(С)БО 9", "п. 22"),
            fix: Fix::document(
                "retail.transfer_in",
                "Перевірте надходження в магазин і Z-звіти місяця: надходження має бути введено раніше за продаж",
            ),
        },
        /// `retail.markup`: the calculation of the average percentage of a store (or an item), with
        /// the rate, the markup of the goods sold and a link to the report.
        MarkupCalc = "retail.markup_calc" => NoticeSpec {
            label: "Розрахунок торгової націнки",
            kind: NoticeKind::Info,
            condition: "Закриття місяця списує торгову націнку реалізованих товарів магазину, що \
                        веде облік за продажними цінами, і має реалізацію за місяць",
            norm: NoticeNorm::law("НП(С)БО 9", "п. 22"),
            fix: Fix::Informational,
        },
        /// `retail.markup`: the markup of the goods sold exceeds 285, so the balance of 285 would
        /// turn debit; the closing stops.
        MarkupNegative = "retail.markup_negative" => NoticeSpec {
            label: "Торгова націнка реалізованих товарів більша за залишок 285",
            kind: NoticeKind::Error,
            condition: "Націнка реалізованих за місяць товарів, розрахована за середнім \
                        відсотком, більша за кредитове сальдо субрахунку 285 магазину",
            norm: NoticeNorm::law("НП(С)БО 9", "п. 22"),
            fix: Fix::report(
                "retail.markup_calc",
                "Перевірте за звітом про торгову націнку надходження в магазин, переоцінки й залишки 282 і 285",
            ),
        },
        /// `retail.checks`: a Z-report of the month left as a draft; the closing stops.
        ZDraft = "retail.z_draft" => NoticeSpec {
            label: "Z-звіт не проведено",
            kind: NoticeKind::Error,
            condition: "Z-звіт місяця збережено як чернетку, і його не позначено на вилучення",
            norm: NoticeNorm::Program {
                reason: "Виручка й списання товарів чернетки Z-звіту не потрапили в облік: \
                         місяць закрився б без них",
            },
            fix: Fix::method(
                "doc.post",
                "Відкрийте Z-звіт, виправте помилки і проведіть його",
            ),
        },
        /// `retail.checks`: two Z-reports in the month have the same fiscal numbers of the PRRO and
        /// of the Z-report; the closing stops.
        ZDuplicate = "retail.z_duplicate" => NoticeSpec {
            label: "Z-звіт введено двічі",
            kind: NoticeKind::Error,
            condition: "Два Z-звіти місяця, не позначені на вилучення, мають той самий фіскальний \
                        номер ПРРО і той самий фіскальний номер Z-звіту",
            norm: NoticeNorm::Program {
                reason: "Один фіскальний звітний чек відповідає одному документу: дубль подвоює \
                         виручку й списання товарів",
            },
            fix: Fix::method("doc.markDeleted", "Позначте зайвий Z-звіт на вилучення"),
        },
        /// `retail.checks`: a negative balance of 282 of an item of a store at sale prices with
        /// item accounting; the closing stops.
        NegativeStock = "retail.negative_stock" => NoticeSpec {
            label: "Від'ємний залишок товару в магазині",
            kind: NoticeKind::Error,
            condition: "Магазин веде облік за продажними цінами й за товарами, а залишок товару на \
                        субрахунку 282 на кінець місяця від'ємний за сумою чи кількістю",
            norm: NoticeNorm::Program {
                reason: "Продано або списано більше, ніж надійшло в магазин: собівартість і \
                         націнка реалізованого були б неправильні",
            },
            fix: Fix::document(
                "retail.transfer_in",
                "Перевірте передачі в магазин і Z-звіти: надходження має бути введено раніше за продаж",
            ),
        },
        /// `retail.checks`: the revenue of a line of a Z-report without VAT is below the cost
        /// estimated by the average markup of its moment (п. 188.1 ПКУ).
        BelowCost = "retail.below_cost" => NoticeSpec {
            label: "Продаж нижче ціни придбання",
            kind: NoticeKind::Warning,
            condition: "Виручка без ПДВ рядка продажу проведеного Z-звіту магазину за продажними \
                        цінами менша за оцінку собівартості за середньою націнкою на момент \
                        Z-звіту",
            norm: NoticeNorm::law("ПКУ", "п. 188.1"),
            fix: Fix::document_with(
                engine::caps::Cap::TaxInvoice(engine::settlements::Side::Customer).code(),
                "Перевірте знижки; за потреби складіть податкову накладну на різницю між ціною придбання і ціною продажу",
            ),
        },
        /// `retail.checks`: a posted document valued at an average markup that has changed since.
        RateChanged = "retail.rate_changed" => NoticeSpec {
            label: "Документ розраховано за застарілою середньою націнкою",
            kind: NoticeKind::Warning,
            condition: "Проведений документ магазину, що списує товари за середньою націнкою, дав \
                        би інші суми за залишками 282 і 285 на його момент зараз",
            norm: NoticeNorm::Program {
                reason: REVALUED_LATER,
            },
            fix: REPOST,
        },
        /// `retail.checks`: the sale value of a posted Z-report (at the accounting price of its
        /// moment) has since changed.
        SaleValueChanged = "retail.sale_value_changed" => NoticeSpec {
            label: "Z-звіт списав товари за застарілою обліковою ціною",
            kind: NoticeKind::Warning,
            condition: "Проведений Z-звіт дав би іншу продажну вартість списаних товарів за \
                        обліковими цінами на його момент зараз",
            norm: NoticeNorm::Program {
                reason: REVALUED_LATER,
            },
            fix: REPOST,
        },

        // ── the documents ────────────────────────────────────────────────────────────────────
        /// A payment through an agent marked «Фіскальний чек видано в день оплати»: the liabilities
        /// are dated by the receipt (п. 187.5 ПКУ), while the tax office names the date of
        /// crediting for payment systems (ЗІР 101.06 № 40960).
        AgentReceiptDate = "retail.agent_fiscal_receipt_date" => NoticeSpec {
            label: "Податкові зобов'язання — датою фіскального чека",
            kind: NoticeKind::Info,
            condition: "Оплату через платіжного агента позначено «Фіскальний чек видано в день \
                        оплати»",
            norm: NoticeNorm::law("ПКУ", "п. 187.5"),
            fix: Fix::Informational,
        },
        /// A transfer from an agent covers more payments of buyers than the agent holds on the
        /// account of the payment agents.
        AgentPaymentsExceedHeld = "retail.agent_payments_exceed_held" => NoticeSpec {
            label: "Оплат у переказі агента більше, ніж обліковано за агентом",
            kind: NoticeKind::Warning,
            condition: "Сума оплат покупців у переказі платіжного агента більша за залишок за \
                        агентом і договором на рахунку розрахунків з платіжними агентами до \
                        переказу",
            norm: NoticeNorm::Program {
                reason: "Переказ гасить оплати, які агентові не введено: рахунок розрахунків з \
                         агентом стане кредитовим",
            },
            fix: Fix::document(
                "retail.agent_payment",
                "Спершу введіть «Оплату через платіжного агента» за реєстром агента",
            ),
        },
        /// A price setting where the new price of a row is below the cost: the difference is
        /// written off to 946 (НП(С)БО 9 п. 25).
        NewPriceBelowCost = "retail.new_price_below_cost" => NoticeSpec {
            label: "Нова роздрібна ціна нижча за собівартість",
            kind: NoticeKind::Warning,
            condition: "Нова ціна рядка встановлення роздрібних цін нижча за собівартість товару \
                        в магазині: є сума списання на 946",
            norm: NoticeNorm::law("НП(С)БО 9", "п. 25"),
            fix: Fix::field(
                "retail.price_setting",
                "goods.newPrice",
                "Перевірте нову ціну: різниця з собівартістю списується на витрати",
            ),
        },
        /// A transfer into a store where the retail price of a row is below the cost estimate: the
        /// difference will be written off to 946 (НП(С)БО 9 п. 25).
        TransferPriceBelowCost = "retail.transfer_price_below_cost" => NoticeSpec {
            label: "Роздрібна ціна передачі нижча за собівартість",
            kind: NoticeKind::Warning,
            condition: "Продажна вартість рядка передачі товарів у магазин додатна й менша за \
                        оцінку собівартості рядка",
            norm: NoticeNorm::law("НП(С)БО 9", "п. 25"),
            fix: Fix::field(
                "retail.transfer_in",
                "goods.price",
                "Перевірте роздрібну ціну: різниця з собівартістю списується на витрати",
            ),
        },
        /// A regrading offset of a VAT payer with pairs whose mark «Нараховувати ПЗ з ПДВ» is
        /// cleared: the difference of a shortage with no one at fault is a use outside the business
        /// (пп. «г» п. 198.5 ПКУ).
        RegradingWithoutVatMark = "retail.regrading_without_vat_mark" => NoticeSpec {
            label: "Пересортиця без нарахування ПЗ з ПДВ",
            kind: NoticeKind::Warning,
            condition: "Платник ПДВ на дату документа, у взаємозаліку пересортиці є пари, а \
                        позначку «Нараховувати ПЗ з ПДВ» знято",
            norm: NoticeNorm::law("ПКУ", "пп. «г» п. 198.5"),
            fix: Fix::field(
                "retail.regrading_offset",
                "conditionalSupply",
                "Позначте «Нараховувати ПЗ з ПДВ» або залиште позначку знятою, якщо різницю підтверджено документами",
            ),
        },
        /// A shortage row (not natural loss, not spoilage) of a VAT payer without the conditional
        /// supply mark.
        ShortageWithoutVatMark = "retail.shortage_without_vat_mark" => NoticeSpec {
            label: "Нестачу списано без ПЗ з ПДВ",
            kind: NoticeKind::Warning,
            condition: "Платник ПДВ на дату списання, рядок нестачі (не природний убуток і не \
                        псування) без позначки «ПЗ з ПДВ»",
            norm: NoticeNorm::law("ПКУ", "пп. «г» п. 198.5"),
            fix: WRITEOFF_MARK,
        },
        /// A spoilage row of a VAT payer without the conditional supply mark: the tax office holds
        /// that the liabilities are due on spoiled goods too (ЗІР 101.04 № 31344).
        SpoilageWithoutVatMark = "retail.spoilage_without_vat_mark" => NoticeSpec {
            label: "Псування списано без ПЗ з ПДВ",
            kind: NoticeKind::Warning,
            condition: "Платник ПДВ на дату списання, рядок псування без позначки «ПЗ з ПДВ»",
            norm: NoticeNorm::law("ПКУ", "п. 198.5"),
            fix: WRITEOFF_MARK,
        },

        // ── the Z-report ─────────────────────────────────────────────────────────────────────
        /// A Z-report shift longer than 24 hours: a Z-report is made daily.
        ShiftOver24Hours = "retail.shift_over_24_hours" => NoticeSpec {
            label: "Зміна тривала понад 24 години",
            kind: NoticeKind::Warning,
            condition: "Між відкриттям і закриттям зміни Z-звіту понад 24 години",
            norm: NoticeNorm::law("Закон № 265/95-ВР", "ст. 3"),
            fix: Fix::field(
                "retail.sales_report",
                "shiftClosedAt",
                "Перевірте час відкриття й закриття зміни за Z-звітом ПРРО",
            ),
        },
        /// A shift across the end of a day within a month without the split by the dates of the
        /// receipts.
        ShiftCrossesDay = "retail.shift_crosses_day" => NoticeSpec {
            label: "Зміна перетинає межу дня",
            kind: NoticeKind::Warning,
            condition: "Зміна Z-звіту відкрита й закрита різними днями одного місяця, а розбивку \
                        за датами чеків не заповнено",
            norm: NoticeNorm::law("ПКУ", "пп. «б» п. 187.1, п. 201.4"),
            fix: Fix::field(
                "retail.sales_report",
                "checkDays.date",
                "Якщо пробито чеки двох днів, заповніть розбивку за датами чеків і дату чеків у рядках",
            ),
        },
        /// The number of the cash order of a Z-report is of the other kind than the sign of the net
        /// cash (Положення НБУ № 148, п. 25, 26 розд. III).
        CashOrderKindMismatch = "retail.cash_order_kind_mismatch" => NoticeSpec {
            label: "Номер касового ордера не того виду",
            kind: NoticeKind::Warning,
            condition: "Чиста готівка Z-звіту не нульова, а номер касового ордера має префікс \
                        іншого виду: ВКО- при надходженні готівки чи ПКО- при видачі",
            norm: NoticeNorm::law("Положення НБУ № 148", "розд. III п. 25, 26"),
            fix: Fix::field(
                "retail.sales_report",
                "cashOrderNumber",
                "Очистіть номер касового ордера й присвойте його знову",
            ),
        },
        /// The VAT of a rate of the fiscal report differs from the VAT computed from the amount by
        /// more than the tolerance of the policy (`retail.vatToleranceUah`).
        FiscalVatDiffers = "retail.fiscal_vat_differs" => NoticeSpec {
            label: "ПДВ фіскального звіту відрізняється від розрахункового",
            kind: NoticeKind::Warning,
            condition: "Платник ПДВ на дату Z-звіту, а ПДВ продажів чи повернень за ставкою у \
                        фіскальному звіті відрізняється від ПДВ, розрахованого від суми з ПДВ, \
                        більше ніж на допустиму різницю облікової політики",
            norm: NoticeNorm::law("ПКУ", "п. 201.4"),
            fix: Fix::field(
                "retail.sales_report",
                "taxes.salesVat",
                "Перевірте ПДВ за ставкою з Z-звітом ПРРО: ПРРО рахує ПДВ по кожному чеку",
            ),
        },
        /// A Z-report sells goods of the retail excise (beer, alcohol). The program neither accrues
        /// it nor takes it out of the VAT base, so the VAT of these rows is overstated.
        RetailExciseNotAccrued = "retail.excise_not_accrued" => NoticeSpec {
            label: "Роздрібний акциз не нараховано",
            kind: NoticeKind::Warning,
            condition: "У рядках продажів чи повернень Z-звіту є товар з кодом УКТ ЗЕД 2203–2208 \
                        (пиво, алкогольні напої)",
            norm: NoticeNorm::law("ПКУ", "п. 188.1, пп. 213.1.9, 214.1.4, 215.3.10"),
            fix: Fix::document(
                "manual_operation",
                "Нарахуйте акциз ручною операцією і зменште на нього дохід і базу ПДВ",
            ),
        },
        /// A row of goods or of returns of a Z-report without an item and without a name: it will
        /// not get into the tax invoice as goods (п. 14 Порядку № 1307).
        RowWithoutName = "retail.row_without_name" => NoticeSpec {
            label: "Рядок Z-звіту без номенклатури й найменування",
            kind: NoticeKind::Warning,
            condition: "Рядок продажів чи повернень Z-звіту без номенклатури й з порожнім \
                        найменуванням",
            norm: NoticeNorm::law("Порядок № 1307", "п. 14"),
            fix: Fix::field(
                "retail.sales_report",
                "goods.name",
                "Виберіть номенклатуру або заповніть найменування товару в рядку",
            ),
        },
        /// A row of a Z-report whose goods the list of the core `vat_unit_code_goods` names,
        /// without the codes of its units: the tax invoice of type 11 is not posted without them.
        UnitCodesMissing = "retail.unit_codes_missing" => NoticeSpec {
            label: "У Z-звіті не зазначено VIN-код чи IMEI",
            kind: NoticeKind::Warning,
            condition: "Рядок продажу чи повернення того самого дня з товаром, для якого перелік \
                        товарів з кодами одиниць вимагає VIN-код чи IMEI кожної одиниці, не має \
                        жодного коду, а організація — платник ПДВ",
            norm: NoticeNorm::law("ПКУ", "пп. «е» п. 201.1, п. 201.4"),
            fix: Fix::field(
                "retail.sales_report",
                "goods.unitCodes",
                "Впишіть у рядок VIN-коди або IMEI проданих одиниць з чеків зміни — їх візьме податкова накладна за щоденними підсумками",
            ),
        },
        /// A return of a VAT payer where the tax invoice for the day of the sale is past the 1095
        /// days of the adjustment (п. 192.1 абз. 2 ПКУ).
        ReturnPastAdjustmentTerm = "retail.return_past_adjustment_term" => NoticeSpec {
            label: "Повернення після строку реєстрації коригування",
            kind: NoticeKind::Warning,
            condition: "Платник ПДВ, дата Z-звіту пізніша за останній день реєстрації розрахунку \
                        коригування до податкової накладної дня продажу рядка повернення",
            norm: NoticeNorm::Reading,
            fix: Fix::field(
                "retail.sales_report",
                "returns.saleDate",
                "Перевірте дату продажу: податкові зобов'язання не зменшуються, ПДВ повернення списується на витрати",
            ),
        },
        /// A return of an earlier day in a store at sale prices with item accounting, with no sale
        /// of the item in the store that day: the goods come back at the current price.
        ReturnWithoutSale = "retail.return_without_sale" => NoticeSpec {
            label: "Продажу повернутого товару того дня не знайдено",
            kind: NoticeKind::Warning,
            condition: "Магазин за продажними цінами з обліком за товарами, рядок повернення з \
                        датою продажу раніше за Z-звіт, а продажу цього товару в магазині того \
                        дня немає",
            norm: NoticeNorm::Program {
                reason: "Без продажу того дня товар повертається за поточною обліковою ціною без \
                         переоцінки",
            },
            fix: Fix::field(
                "retail.sales_report",
                "returns.saleDate",
                "Перевірте дату продажу товару в рядку повернення",
            ),
        },
        /// The service deposit of a Z-report is not covered by the receipt cash orders of the
        /// cash desk of the store that day.
        ServiceInWithoutOrders = "retail.service_in_without_orders" => NoticeSpec {
            label: "Службове внесення не оформлено касовими ордерами",
            kind: NoticeKind::Warning,
            condition: "Службове внесення Z-звіту більше за суму прибуткових касових ордерів \
                        каси магазину за день Z-звіту (без самого Z-звіту)",
            norm: NoticeNorm::law("Положення НБУ № 148", "розд. III п. 25"),
            fix: Fix::document_with(
                engine::caps::Cap::MoneyReceipt(engine::cash::HolderKind::Cash).code(),
                "Оформіть прибутковий касовий ордер каси магазину на службове внесення",
            ),
        },
        /// The service payout of a Z-report is not covered by the payment cash orders of the cash
        /// desk of the store that day.
        ServiceOutWithoutOrders = "retail.service_out_without_orders" => NoticeSpec {
            label: "Службову видачу не оформлено касовими ордерами",
            kind: NoticeKind::Warning,
            condition: "Службова видача Z-звіту більша за суму видаткових касових ордерів каси \
                        магазину за день Z-звіту (без самого Z-звіту)",
            norm: NoticeNorm::law("Положення НБУ № 148", "розд. III п. 26"),
            fix: Fix::document_with(
                engine::caps::Cap::MoneyPayment(engine::cash::HolderKind::Cash).code(),
                "Оформіть видатковий касовий ордер каси магазину на службову видачу",
            ),
        },
        /// An imported Z-report of a store that keeps goods has rows of goods that the program did
        /// not find in the item catalog: the report stays a draft.
        ZReportGoodsUnrecognized = "retail.z_report_goods_unrecognized" => NoticeSpec {
            label: "Товари Z-звіту не розпізнано",
            kind: NoticeKind::Warning,
            condition: "Магазин веде облік за товарами, а в імпортованому Z-звіті є рядки, товару \
                        яких програма не знайшла в номенклатурі за кодом чи назвою: звіт лишається \
                        чернеткою",
            norm: NoticeNorm::Program {
                reason: "Без товару рядка продаж не спише собівартість і залишок товару магазину",
            },
            fix: Fix::field(
                "retail.sales_report",
                "goods.item",
                "Оберіть товар у рядках продажу Z-звіту й проведіть його",
            ),
        },
        /// The posting checks reject an imported Z-report: the report stays a draft with the
        /// reason.
        ZReportNotPosted = "retail.z_report_not_posted" => NoticeSpec {
            label: "Імпортований Z-звіт не проведено",
            kind: NoticeKind::Warning,
            condition: "Імпорт проводить Z-звіт, а проведення відмовляє (не проходить перевірку \
                        звіту): звіт лишається чернеткою з причиною відмови",
            norm: NoticeNorm::Program {
                reason: "Документ, який не пройшов перевірок, лишається чернеткою: облік за ним не \
                         ведеться, доки його не виправлено",
            },
            fix: Fix::method(
                "doc.post",
                "Виправте Z-звіт за причиною відмови й проведіть його",
            ),
        },
    }
}
