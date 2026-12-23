//! The catalogue of the `inventory` module's notices (the framework is `engine::notice`),
//! registered by [`super::register`]: the diagnostics of the closing steps
//! `inventory.costing_check` and `inventory.nrv_writedown`, and the warnings of stock documents.
//!
//! The core's step `period_checks` also reports a negative stock balance at the end of the month
//! (`engine.negative_stock`): one question under two codes until the core lends its code to the
//! module, which takes a change to the core.

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

/// НП(С)БО 9: what is written off is what was received.
const NPSBO9: NoticeNorm = NoticeNorm::law("НП(С)БО 9 «Запаси»", "п. 16");
/// НП(С)БО 9: stock at the balance date at the lower of the cost and the net realisable value.
const NPSBO9_NRV: NoticeNorm = NoticeNorm::law("НП(С)БО 9 «Запаси»", "п. 24–26");
/// ПКУ пп. «г» п. 198.5: a shortage beyond the norms is a use outside the business.
const PKU_198_5: NoticeNorm = NoticeNorm::law("ПКУ", "пп. «г» п. 198.5");
/// A stock document left as a draft.
const DRAFT: NoticeNorm = NoticeNorm::Program {
    reason: "Непроведений документ не змінив залишки й собівартість запасів, тож облік місяця \
             неповний",
};
/// Закон № 996-XIV: a record is made on a primary document.
const PRIMARY: NoticeNorm = NoticeNorm::law("Закон № 996-XIV", "ст. 9");

/// What fixes a draft.
const POST_FIX: Fix = Fix::method(
    "doc.post",
    "Проведіть документ або позначте його на вилучення",
);
/// What fixes a write-off without the conditional supply of VAT.
const MARK_FIX: Fix = Fix::field(
    "inventory.stock_writeoff",
    "conditionalSupply",
    "Позначте «Нараховувати ПЗ з ПДВ» або підтвердьте причину нестачі документами",
);

engine::notices! {
    /// The notices of the module `inventory`.
    pub enum InventoryNotice {
        /// A document that moves stock in the month is a draft.
        DocNotPosted = "inventory.inventory_doc_not_posted" => NoticeSpec {
            label: "Документ руху запасів не проведено",
            kind: NoticeKind::Warning,
            condition: "Документ руху запасів з датою в місяці закриття збережено, але не \
                        проведено і не позначено на вилучення",
            norm: DRAFT,
            fix: POST_FIX,
        },
        /// An inventory count in the month whose rows cannot be read.
        CountInvalid = "inventory.inventory_count_invalid" => NoticeSpec {
            label: "Інвентаризацію заповнено з помилками",
            kind: NoticeKind::Warning,
            condition: "Рядки інвентаризації місяця не проходять перевірку: результат \
                        інвентаризації не визначено",
            norm: PRIMARY,
            fix: Fix::field(
                "inventory.count",
                "goods.actualQty",
                "Відкрийте інвентаризацію і виправте рядки",
            ),
        },
        /// A count with a shortage not written off.
        ShortageOpen = "inventory.inventory_shortage_open" => NoticeSpec {
            label: "Нестачі за інвентаризацією не списано",
            kind: NoticeKind::Warning,
            condition: "Інвентаризація місяця має нестачу, не покриту пересортицею, а на її \
                        підставі немає проведеного «Списання товарів»",
            norm: NoticeNorm::law("Положення про інвентаризацію, наказ Мінфіну від 02.09.2014 № 879", "розд. IV"),
            fix: Fix::document(
                "inventory.stock_writeoff",
                "Введіть на підставі інвентаризації «Списання товарів» і проведіть його",
            ),
        },
        /// A count with a surplus not taken in.
        SurplusOpen = "inventory.inventory_surplus_open" => NoticeSpec {
            label: "Надлишки за інвентаризацією не оприбутковано",
            kind: NoticeKind::Warning,
            condition: "Інвентаризація місяця має надлишок, не покритий пересортицею, а на її \
                        підставі немає проведеного «Оприбуткування лишків»",
            norm: NoticeNorm::law("Положення про інвентаризацію, наказ Мінфіну від 02.09.2014 № 879", "розд. IV"),
            fix: Fix::document(
                "inventory.stock_surplus",
                "Введіть на підставі інвентаризації «Оприбуткування лишків» і проведіть його",
            ),
        },
        /// The costing check found nothing.
        CostingOk = "inventory.costing_ok" => NoticeSpec {
            label: "Собівартість актуальна",
            kind: NoticeKind::Info,
            condition: "Перевірка собівартості місяця нічого не змінила й не знайшла від'ємних \
                        залишків, чернеток і незавершених інвентаризацій",
            norm: NPSBO9,
            fix: Fix::Informational,
        },
        /// The policy says «На кінець року» for an enterprise that prepares an interim balance
        /// sheet.
        NrvYearWithoutRight = "inventory.nrv_year_period_without_right" => NoticeSpec {
            label: "Запаси на квартальну дату балансу не перевірено на знецінення",
            kind: NoticeKind::Warning,
            condition: "Кінець кварталу, в обліковій політиці перевірка запасів на знецінення — \
                        «На кінець року», а підприємство складає проміжний баланс (політику \
                        записано, коли воно було мікропідприємством)",
            norm: NoticeNorm::Reading,
            fix: Fix::policy(
                "inventory.nrvTestPeriod",
                "Оберіть «Перевірка запасів на знецінення» — «Щокварталу» і перезакрийте квартал",
            ),
        },
        /// A write-down to the net realisable value of the period is a draft.
        NrvWritedownNotPosted = "inventory.nrv_writedown_not_posted" => NoticeSpec {
            label: "Уцінку запасів не проведено",
            kind: NoticeKind::Warning,
            condition: "«Уцінку запасів до чистої вартості реалізації» з датою в періоді перевірки \
                        збережено, але не проведено",
            norm: NPSBO9_NRV,
            fix: POST_FIX,
        },
        /// The stock at the balance sheet date has been valued at net realisable value.
        NrvWritedownDone = "inventory.nrv_writedown_done" => NoticeSpec {
            label: "Запаси оцінено за чистою вартістю реалізації",
            kind: NoticeKind::Info,
            condition: "У періоді перевірки є проведена «Уцінка запасів до чистої вартості \
                        реалізації»",
            norm: NPSBO9_NRV,
            fix: Fix::Informational,
        },
        /// The balance date with stock and no write-down: a reminder.
        NrvTestReminder = "inventory.nrv_test_reminder" => NoticeSpec {
            label: "Нагадування про оцінку запасів на дату балансу",
            kind: NoticeKind::Info,
            condition: "Дата балансу, на складах є запаси, а проведеної «Уцінки запасів до чистої \
                        вартості реалізації» в періоді перевірки немає",
            norm: NPSBO9_NRV,
            fix: Fix::document(
                "inventory.writedown",
                "Створіть документ «Уцінка запасів до чистої вартості реалізації» датою балансу і закрийте місяць повторно",
            ),
        },
        /// A free receipt without the supporting document.
        FreeReceiptNoDocument = "inventory.free_receipt_no_document" => NoticeSpec {
            label: "Безоплатне отримання без підтвердного документа",
            kind: NoticeKind::Warning,
            condition: "Безоплатне отримання запасів має рядки товарів, а підтвердний документ не \
                        вказано",
            norm: PRIMARY,
            fix: Fix::field(
                "inventory.free_receipt",
                "supportingDocument",
                "Вкажіть підтвердний документ: договір дарування, накладну чи акт дарувальника",
            ),
        },
        /// A free receipt of a payer of the single tax of the groups 1–3: income the program does
        /// not add to the return.
        FreeReceiptSingleTaxIncome = "inventory.free_receipt_single_tax_income" => NoticeSpec {
            label: "Безоплатно отримані товари — дохід платника єдиного податку",
            kind: NoticeKind::Warning,
            condition: "Безоплатне отримання запасів з рядками товарів в організації — платника \
                        єдиного податку 1–3 груп",
            norm: NoticeNorm::law("ПКУ", "п. 292.3"),
            fix: Fix::method(
                "regforms.preview",
                "Врахуйте вартість безоплатно отриманих товарів у доході декларації платника єдиного податку",
            ),
        },
        /// A write-off of п. 32-1 підрозд. 2 розд. XX ПКУ without the supporting document.
        WriteoffNoDocument = "inventory.writeoff_no_supporting_document" => NoticeSpec {
            label: "Списання внаслідок бойових дій чи передачі Силам оборони без підтвердного документа",
            kind: NoticeKind::Warning,
            condition: "Списання товарів з підставою «Знищення внаслідок бойових дій» чи \
                        «Безоплатна передача Силам оборони», а підтвердний документ не вказано",
            norm: NoticeNorm::law("ПКУ", "п. 32-1 підрозд. 2 розд. XX"),
            fix: Fix::field(
                "inventory.stock_writeoff",
                "supportingDocument",
                "Вкажіть документ, що підтверджує знищення чи передачу",
            ),
        },
        /// A row written off to 949 by another reason than the transfer to the Defence Forces.
        WriteoffFreeTransfer949 = "inventory.writeoff_949_free_transfer" => NoticeSpec {
            label: "Списання на 949 — можлива безоплатна передача",
            kind: NoticeKind::Warning,
            condition: "Рядок списання товарів списує на рахунок 949 «Інші витрати операційної \
                        діяльності», а підстава — не передача Силам оборони",
            norm: NoticeNorm::law("ПКУ", "пп. 14.1.191, п. 188.1"),
            fix: Fix::document(
                "inventory.free_transfer",
                "Якщо запаси передано іншій особі безоплатно, оформіть документ «Безоплатна передача запасів»",
            ),
        },
        /// A shortage (or a natural loss with a part beyond the norms) written off without the
        /// conditional supply of VAT, of a payer of VAT.
        ShortageWithoutVat = "inventory.shortage_without_vat" => NoticeSpec {
            label: "Нестачу списано без ПЗ з ПДВ",
            kind: NoticeKind::Warning,
            condition: "Платник ПДВ списує нестачу (чи природний убуток з частиною понад норми), а \
                        позначку «Нараховувати ПЗ з ПДВ» знято",
            norm: PKU_198_5,
            fix: MARK_FIX,
        },
        /// Spoilage written off without the conditional supply of VAT, of a payer of VAT.
        SpoilageWithoutVat = "inventory.spoilage_without_vat" => NoticeSpec {
            label: "Псування списано без ПЗ з ПДВ",
            kind: NoticeKind::Warning,
            condition: "Платник ПДВ списує зіпсовані запаси за актом без позначки «Нараховувати \
                        ПЗ з ПДВ»",
            norm: NoticeNorm::Reading,
            fix: MARK_FIX,
        },
        /// A natural loss row with no norm on the date of the count.
        NaturalLossNoNorm = "inventory.natural_loss_no_norm" => NoticeSpec {
            label: "Норми природного убутку немає — нестача понад норму",
            kind: NoticeKind::Warning,
            condition: "Рядок списання природного убутку: на дату інвентаризації норми для товару \
                        на складі немає або програма її не розраховує (акт ще не діяв, термін \
                        зберігання понад межу формули)",
            norm: NoticeNorm::law(
                "Положення про інвентаризацію, наказ Мінфіну від 02.09.2014 № 879",
                "розд. IV п. 4",
            ),
            fix: Fix::catalog(
                "inventory.natural_loss_norm",
                "Заповніть норму природного убутку для товару й складу або спишіть втрату як нестачу",
            ),
        },
        /// Regrading offsets without the conditional supply of VAT.
        RegradingWithoutVat = "inventory.regrading_offset_without_vat" => NoticeSpec {
            label: "Сумову різницю пересортиці списано без ПЗ з ПДВ",
            kind: NoticeKind::Warning,
            condition: "Платник ПДВ проводить залік пересортиці з рядками, а позначку \
                        «Нараховувати ПЗ з ПДВ» знято",
            norm: PKU_198_5,
            fix: Fix::field(
                "inventory.regrading_offset",
                "conditionalSupply",
                "Позначте «Нараховувати ПЗ з ПДВ»",
            ),
        },
        /// A free transfer without the supporting document.
        FreeTransferNoDocument = "inventory.free_transfer_no_document" => NoticeSpec {
            label: "Безоплатна передача без підтвердного документа",
            kind: NoticeKind::Warning,
            condition: "Безоплатна передача запасів має рядки товарів, а підтвердний документ не \
                        вказано",
            norm: PRIMARY,
            fix: Fix::field(
                "inventory.free_transfer",
                "supportingDocument",
                "Вкажіть договір дарування чи акт приймання-передачі (для Сил оборони — і запит отримувача)",
            ),
        },
        /// Bonus goods to an ordinary recipient, of a payer of VAT.
        FreeTransferSalesPromotionVat = "inventory.free_transfer_sales_promotion_vat" => NoticeSpec {
            label: "Бонусний товар — ПЗ з ПДВ нараховано",
            kind: NoticeKind::Warning,
            condition: "Платник ПДВ безоплатно передає товари звичайному отримувачу з метою \
                        «Стимулювання збуту»",
            norm: NoticeNorm::Reading,
            fix: Fix::field(
                "inventory.free_transfer",
                "purpose",
                "Перевірте мету передачі: ПЗ з ПДВ на бонусний товар нараховано завжди",
            ),
        },
        /// A profit tax payer gave goods free of charge to a recipient on the single tax.
        FreeTransferRecipientSingleTax = "inventory.free_transfer_recipient_single_tax" => NoticeSpec {
            label: "Безоплатна передача неплатнику податку на прибуток",
            kind: NoticeKind::Warning,
            condition: "Платник податку на прибуток безоплатно передає запаси отримувачу — \
                        платнику єдиного податку",
            norm: NoticeNorm::law("ПКУ", "пп. 140.5.10"),
            fix: Fix::method(
                "regforms.preview",
                "Збільште фінансовий результат декларації з податку на прибуток на вартість переданих запасів",
            ),
        },
    }
}
