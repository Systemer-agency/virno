//! The notice catalog of the module `vat` (built on `engine::notice`): notices of the documents,
//! the closing, the policy and the files ([`VatNotice`]); of the runs («Сформувати ПН», ЄРПН, the
//! import; [`runs`]); and of the return and the clarifying calculation ([`returns`]).

pub mod returns;
pub mod runs;

pub use returns::VatReturnNotice;
pub use runs::VatRunNotice;

use engine::notice::{Confirmation, Fix, NoticeKind, NoticeNorm, NoticeSpec};

/// Register the document in ЄРПН.
const SUBMIT: Fix = Fix::method(
    "vat.erpn.submit",
    "Виправте документ і подайте його на реєстрацію в ЄРПН повторно до граничного строку",
);

engine::notices! {
    /// The notices of the module `vat`.
    pub enum VatNotice {
        /// The VAT return does not match the books (the rule `vat.declaration_matches_ledger` at
        /// the filing gate, outcome `WARN`). The return is right by the tax documents and the books
        /// may be what needs fixing, so the package is exported only when the accountant confirms
        /// it. The server holds the confirmation: `regforms.export` without `confirmed: true` is
        /// rejected with 1006.
        DeclarationLedgerMismatch = "vat.declaration_ledger_mismatch" => NoticeSpec {
            label: "Декларація з ПДВ не збігається з обліком",
            kind: NoticeKind::Confirm {
                confirmation: Confirmation::Param {
                    method: "regforms.export",
                    param: "confirmed",
                },
            },
            condition: "Податкові зобов'язання чи податковий кредит декларації з ПДВ за період \
                        (до округлення) не дорівнюють оборотам рахунку 641 (ПДВ) за той самий \
                        період; перевіряється, коли декларацію вивантажують для подання",
            norm: NoticeNorm::verified("ПКУ", "п. 200.1"),
            fix: Fix::report(
                "vat.declaration_lines",
                "Звірте рядки декларації з проводками в розшифровці декларації: виправте облік або, якщо декларація правильна, вивантажте її з підтвердженням",
            ),
        },

        // ── the closing step `vat.control` ───────────────────────────────────────────────────
        /// A tax invoice or an adjustment of the month left as a draft (not held by ЄРПН).
        InvoiceNotPosted = "vat.invoice_not_posted" => NoticeSpec {
            label: "Податковий документ не проведено",
            kind: NoticeKind::Warning,
            condition: "Податкову накладну чи розрахунок коригування місяця збережено як \
                        чернетку, і ЄРПН його не тримає",
            norm: NoticeNorm::Program {
                reason: "Чернетка не потрапляє в податкові зобов'язання, реєстр і декларацію",
            },
            fix: Fix::method(
                "doc.post",
                "Перевірте і проведіть документ або позначте його на вилучення",
            ),
        },
        /// ЄРПН suspended the registration of a document of the month.
        RegistrationSuspended = "vat.registration_suspended" => NoticeSpec {
            label: "Реєстрацію податкового документа зупинено",
            kind: NoticeKind::Warning,
            condition: "Реєстрацію проведеної податкової накладної чи розрахунку коригування \
                        місяця в ЄРПН зупинено",
            norm: NoticeNorm::law("ПКУ", "п. 201.16"),
            fix: Fix::method(
                "vat.erpn.explain",
                "Подайте пояснення та копії документів (ПДВ → «Пояснення»)",
            ),
        },
        /// ЄРПН rejected the registration of a document of the month.
        RegistrationRefused = "vat.registration_refused" => NoticeSpec {
            label: "Податковий документ не прийнято до реєстрації",
            kind: NoticeKind::Warning,
            condition: "ЄРПН не прийняв проведену податкову накладну чи розрахунок коригування \
                        місяця до реєстрації",
            norm: NoticeNorm::law("ПКУ", "п. 201.10"),
            fix: SUBMIT,
        },
        /// A document of the month is awaiting registration, still within the deadline.
        RegistrationPending = "vat.registration_pending" => NoticeSpec {
            label: "Податковий документ очікує реєстрації",
            kind: NoticeKind::Info,
            condition: "Проведену податкову накладну чи розрахунок коригування місяця ще не \
                        зареєстровано в ЄРПН, а граничний строк реєстрації не минув",
            norm: NoticeNorm::law("ПКУ", "п. 201.10"),
            fix: Fix::method(
                "vat.erpn.submit",
                "Зареєструйте документ до граничного строку",
            ),
        },
        /// The first event of the purchases of a supplier and contract exceeds the registered
        /// incoming tax invoices.
        CreditAtRisk = "vat.credit_at_risk" => NoticeSpec {
            label: "Податковий кредит під ризиком",
            kind: NoticeKind::Info,
            condition: "За постачальником і договором перша подія закупівель місяця більша за \
                        зареєстровані вхідні податкові накладні",
            norm: NoticeNorm::law("ПКУ", "п. 198.6"),
            fix: Fix::document(
                "vat.incoming_tax_invoice",
                "Отримайте ПН від постачальника і проведіть її документом «Вхідна податкова накладна»; зареєстровану в строк у наступному місяці — датою місяця складення",
            ),
        },
        /// The registered incoming tax invoices and adjustments of a supplier exceed the first
        /// event of the purchases, or the credit of a tax invoice on an advance exceeds the VAT of
        /// the goods received at another rate: an adjustment from the supplier is expected.
        CreditAdjustmentExpected = "vat.credit_adjustment_expected" => NoticeSpec {
            label: "Очікується розрахунок коригування постачальника",
            kind: NoticeKind::Warning,
            condition: "За постачальником і договором зареєстровані вхідні ПН і РК більші за \
                        першу подію закупівель, або податковий кредит за ПН на аванс більший за \
                        ПДВ товару, що надійшов за іншою ставкою",
            norm: NoticeNorm::law("ПКУ", "п. 192.1, 198.6"),
            fix: Fix::document(
                "vat.incoming_tax_adjustment",
                "Отримайте від постачальника розрахунок коригування, зареєструйте його в ЄРПН і проведіть «Вхідний розрахунок коригування»",
            ),
        },
        /// A refund of a prepayment whose tax invoice is older than 1095 days: the credit is
        /// compensated by the liabilities of п. 198.5 ПКУ, and the tax invoice «на себе» is not
        /// drawn up yet.
        RefundSelfInvoiceMissing = "vat.refund_self_invoice_missing" => NoticeSpec {
            label: "Не складено ПН «на себе» за поверненням передоплати чи списанням боргу",
            kind: NoticeKind::Warning,
            condition: "Передоплату повернуто, ПН на аванс складено понад 1 095 днів тому, або \
                        списано кредиторську заборгованість, ПДВ з якої був у кредиті; \
                        зобов'язання за механізмом п. 198.5 ПКУ нараховано, а зведеної ПН «на \
                        себе» за місяць немає",
            norm: NoticeNorm::Reading,
            fix: Fix::method(
                "vat.taxInvoice.generate",
                "«Сформувати ПН» за місяць: зведена ПН «на себе» з типом причини 13 останнім днем місяця, зареєструйте її в ЄРПН",
            ),
        },
        /// A payable whose VAT was in the credit written off under the option without
        /// liabilities.
        PayableWriteOffWithoutLiability = "vat.payable_write_off_without_liability" => NoticeSpec {
            label: "Списано борг постачальникові без податкових зобов'язань",
            kind: NoticeKind::Warning,
            condition: "Кредиторську заборгованість, ПДВ з якої був у податковому кредиті, списано \
                        на дохід (717), а облікова політика не нараховує зобов'язань і не зменшує \
                        кредиту",
            norm: NoticeNorm::Reading,
            fix: Fix::policy(
                "vat.payableWriteOffLiability",
                "Перевірте вибір в обліковій політиці, п. 7.12: ДПС вимагає податкових зобов'язань і зведеної ПН за механізмом п. 198.5 ПКУ (ЗІР 101.24 № 43482)",
            ),
        },
        /// No control of the step has a finding.
        ControlOk = "vat.control_ok" => NoticeSpec {
            label: "Контрольні співвідношення ПДВ виконуються",
            kind: NoticeKind::Info,
            condition: "Крок «Контроль ПДВ» не має жодної знахідки за місяць",
            norm: NoticeNorm::Program {
                reason: "Підтверджує, що облік ПДВ місяця перевірено",
            },
            fix: Fix::Informational,
        },
        /// The books of a filed month differ from the filed return.
        FiledDiffers = "vat.filed_differs" => NoticeSpec {
            label: "Облік відрізняється від поданої декларації",
            kind: NoticeKind::Warning,
            condition: "Показники декларації з ПДВ за поданий місяць за обліком зараз \
                        відрізняються від поданої декларації",
            norm: NoticeNorm::law("ПКУ", "п. 50.1"),
            fix: Fix::document(
                "vat.correction",
                "Складіть уточнюючий розрахунок з ПДВ (п. 50.1 ПКУ) — його чернетку програма складає сама, коли «Сформувати ПН» проводить документи в поданому місяці, — або, до граничного строку подання, звітну нову декларацію. Якщо різницю дала зміна облікової політики, а не помилка, поверніть для поданих місяців попереднє значення пункту",
            ),
        },
        /// An incoming adjustment of a decrease of the month registered past the deadline of the
        /// recipient (п. 192.1 абз. 5 ПКУ).
        IncomingAdjustmentLate = "vat.incoming_adjustment_late" => NoticeSpec {
            label: "Вхідний РК на зменшення зареєстровано із запізненням",
            kind: NoticeKind::Warning,
            condition: "Проведений вхідний розрахунок коригування місяця зареєстровано пізніше \
                        граничного строку від дати отримання",
            norm: NoticeNorm::law("ПКУ", "п. 192.1 абз. 5"),
            fix: Fix::document(
                "vat.incoming_tax_adjustment",
                "Реєструйте РК на зменшення в межах строку з дати отримання",
            ),
        },
        // ── the tax invoice and the adjustment ───────────────────────────────────────────────
        /// A row of a document its issuer registers in ЄРПН without the code of УКТ ЗЕД / ДКПП.
        ProductCodeMissing = "vat.product_code_missing" => NoticeSpec {
            label: "Не зазначено код УКТ ЗЕД / ДКПП",
            kind: NoticeKind::Warning,
            condition: "Рядок податкової накладної чи розрахунку коригування, які реєструє в ЄРПН \
                        їх складач, не має коду УКТ ЗЕД / ДКПП ні в рядку, ні в картці \
                        номенклатури (крім зведеної ПН за п. 11 Порядку № 1307)",
            norm: NoticeNorm::law("ПКУ", "пп. «і» п. 201.1"),
            fix: Fix::field(
                "vat.tax_invoice",
                "goods.uktzed",
                "Заповніть код у рядку або в картці номенклатури",
            ),
        },
        /// A row of goods of a document its issuer registers in ЄРПН without the unit.
        UnitMissing = "vat.unit_missing" => NoticeSpec {
            label: "Не зазначено одиницю виміру",
            kind: NoticeKind::Warning,
            condition: "Рядок товару чи послуги (або рядок без номенклатури з кількістю) податкової \
                        накладної чи розрахунку коригування не має одиниці виміру ні в рядку, ні \
                        в картці номенклатури",
            norm: NoticeNorm::law("Порядок № 1307", "п. 16 пп. 3"),
            fix: Fix::field(
                "vat.tax_invoice",
                "goods.unit",
                "Заповніть одиницю виміру в рядку або в картці номенклатури",
            ),
        },
        /// A row of goods the list of the core names without the codes of its units.
        UnitCodesMissing = "vat.unit_codes_missing" => NoticeSpec {
            label: "Не зазначено VIN-код чи IMEI",
            kind: NoticeKind::Warning,
            condition: "Рядок товару, для якого перелік товарів з кодами одиниць вимагає VIN-код \
                        чи IMEI кожної одиниці, не має жодного коду",
            norm: NoticeNorm::law("ПКУ", "пп. «е» п. 201.1"),
            fix: Fix::field(
                "vat.tax_invoice",
                "goods.unitCodes",
                "Зазначте коди одиниць у рядку або в рядку реалізації, з якої складено документ",
            ),
        },
        /// The codes of the units of a row are not VIN codes or IMEI, and the accountant
        /// confirmed them.
        UnitCodesConfirmedNonStandard = "vat.unit_codes_confirmed_non_standard" => NoticeSpec {
            label: "Нестандартні коди одиниць підтверджено",
            kind: NoticeKind::Info,
            condition: "Коди одиниць рядка не мають формату VIN-коду чи IMEI, і бухгалтер \
                        позначив «Нестандартні коди підтверджено»",
            norm: NoticeNorm::Reading,
            fix: Fix::Informational,
        },
        /// The adjustment that names the units of an advance in its tax invoice (code 104, no
        /// change of the sums): the mechanism the ДПС has not confirmed.
        UnitCodesAdjustmentUnconfirmed = "vat.unit_codes_adjustment_unconfirmed" => NoticeSpec {
            label: "Порядок дописування VIN-коду чи IMEI до ПН на аванс не підтверджено ДПС",
            kind: NoticeKind::Info,
            condition: "Розрахунок коригування з кодом причини 104 дописує VIN-код чи IMEI до \
                        податкової накладної на аванс без зміни сум",
            norm: NoticeNorm::law("ПКУ", "пп. «е» п. 201.1, п. 192.1"),
            fix: Fix::Informational,
        },
        /// A nonresident counterparty without «Країна» in its card.
        NonresidentCountryMissing = "vat.nonresident_country_missing" => NoticeSpec {
            label: "У картці нерезидента не вказано країну",
            kind: NoticeKind::Warning,
            condition: "Контрагент податкової накладної чи розрахунку коригування — нерезидент, \
                        а поле «Країна» його картки порожнє",
            norm: NoticeNorm::law("Порядок № 1307", "п. 12"),
            fix: Fix::catalog(
                "counterparty",
                "Заповніть «Країна» в картці контрагента",
            ),
        },
        /// A row with an amount of a tax invoice (not consolidated) without the quantity or the
        /// price.
        QuantityPriceMissing = "vat.quantity_price_missing" => NoticeSpec {
            label: "Не зазначено кількість чи ціну постачання",
            kind: NoticeKind::Warning,
            condition: "Рядок з сумою податкової накладної (крім зведеної за п. 11 Порядку \
                        № 1307) не має кількості чи ціни постачання без ПДВ",
            norm: NoticeNorm::law("ПКУ", "пп. «е», «є» п. 201.1"),
            fix: Fix::field(
                "vat.tax_invoice",
                "goods.qty",
                "Зазначте кількість і ціну без ПДВ; для ПН на аванс — частку майбутньої поставки за договором або рахунком",
            ),
        },
        /// An exempt row of a tax invoice with no benefit code in the row, the contract or the item
        /// card.
        BenefitCodeMissing = "vat.benefit_code_missing" => NoticeSpec {
            label: "Не зазначено код пільги",
            kind: NoticeKind::Warning,
            condition: "Рядок податкової накладної зі ставкою «Звільнено» не має коду пільги ні \
                        в рядку, ні в договорі, ні в картці номенклатури",
            norm: NoticeNorm::law("Порядок № 1307", "п. 16 пп. 7"),
            fix: Fix::field(
                "vat.tax_invoice",
                "goods.benefitCode",
                "Вкажіть код пільги з Довідника податкових пільг ДПС у рядку, договорі чи картці номенклатури; пільга, якої в довідниках ще немає, — умовний код 99999999",
            ),
        },
        /// The benefit code of an exempt row is not in the handbooks of the ДПС on the date, or its
        /// benefit does not apply then.
        BenefitCodeNotInHandbook = "vat.benefit_code_not_in_handbook" => NoticeSpec {
            label: "Коду пільги немає в Довідниках податкових пільг на дату",
            kind: NoticeKind::Warning,
            condition: "Код пільги звільненого рядка податкової накладної (рядка, договору чи \
                        картки номенклатури) відсутній у Довідниках податкових пільг ДПС, чинних \
                        на дату ПН, або пільга за ними на цю дату не діє",
            norm: NoticeNorm::law("Порядок № 1307", "п. 16 пп. 7"),
            fix: Fix::field(
                "vat.tax_invoice",
                "goods.benefitCode",
                "Перевірте код; якщо пільги в довідниках ще немає — умовний код 99999999",
            ),
        },
        /// A tax invoice of a document of the first event with the tax invoices of the contract
        /// above the first event on its date.
        TaxInvoiceAboveFirstEvent = "vat.tax_invoice_above_first_event" => NoticeSpec {
            label: "Податкова накладна перевищує першу подію",
            kind: NoticeKind::Warning,
            condition: "Проведена ПН, складена програмою з документа першої події, разом з ПН \
                        договору до своєї дати більша за першу подію договору на цю дату",
            norm: NoticeNorm::law("ПКУ", "п. 187.1, 201.1"),
            fix: Fix::method(
                "vat.taxInvoice.generate",
                "Перевірте, чи не погасило аванс відвантаження, введене заднім числом, і сформуйте ПН за місяць знову",
            ),
        },
        /// A document of the tax credit without «Використання придбання» of an organization with
        /// untaxed supplies.
        CreditUsageNotChosen = "vat.credit_usage_not_chosen" => NoticeSpec {
            label: "Не вказано використання придбання",
            kind: NoticeKind::Warning,
            condition: "Організація має операції, що не є об'єктом оподаткування або звільнені \
                        (частка оподатковуваних менша за 100 %), а у вхідній ПН чи ПН типу 14 \
                        поле «Використання придбання» порожнє",
            norm: NoticeNorm::law("ПКУ", "п. 198.5, 199.1"),
            fix: Fix::field(
                "vat.incoming_tax_invoice",
                "creditUsage",
                "Оберіть, як використовується придбання: частково чи лише в операціях, що не є об'єктом оподаткування",
            ),
        },
        /// The liabilities of ст. 199 ПКУ of an advance for a non-current asset on Дт 949: the
        /// card of the asset is not in the row.
        AssetOfAdvanceNotNamed = "vat.asset_of_advance_not_named" => NoticeSpec {
            label: "ПЗ за ст. 199 з авансу за необоротний актив — на витратах",
            kind: NoticeKind::Warning,
            condition: "Вхідна ПН «Частково в оподатковуваних операціях» без надходження                         необоротних активів: рядок позначено «Придбання необоротних активів», а                         картки активу немає; або ПН без документа надходження, рядки якої не \
                        позначено",
            norm: NoticeNorm::law("НП(С)БО 7 «Основні засоби»", "п. 8"),
            fix: Fix::field(
                "vat.incoming_tax_invoice",
                "goods.asset",
                "Вкажіть картку необоротного активу або перенесіть суму ручною операцією Дт 152 Кт 949",
            ),
        },
        /// A decrease of the price or the volume of a supply to a non-payer (type 02) without a
        /// return.
        NonPayerDecrease = "vat.non_payer_decrease" => NoticeSpec {
            label: "Зменшення ПЗ за постачанням неплатнику без повернення товару",
            kind: NoticeKind::Warning,
            condition: "Розрахунок коригування на зменшення з причиною «Зміна ціни» чи «Зміна \
                        кількості» до ПН типу 02 (покупець не був платником ПДВ)",
            norm: NoticeNorm::Reading,
            fix: Fix::field(
                "vat.tax_adjustment",
                "reason",
                "Зменшуйте податкові зобов'язання лише за поверненням товару з повною грошовою компенсацією",
            ),
        },
        /// A decreasing adjustment without the document of the change above the decreases of the
        /// first event of the contract without an adjustment yet.
        DecreaseNotInBooks = "vat.decrease_not_in_books" => NoticeSpec {
            label: "Облік не підтверджує зменшення податкових зобов'язань",
            kind: NoticeKind::Warning,
            condition: "Проведений розрахунок коригування на зменшення (не виправлення помилки) \
                        без документа зміни більший за зменшення першої події за договором, до \
                        яких ще немає розрахунку коригування",
            norm: NoticeNorm::law("ПКУ", "п. 192.1"),
            fix: Fix::document_with(
                engine::caps::Cap::SupplyPriceChange(engine::settlements::Side::Customer).code(),
                "Проведіть «Коригування реалізації» чи «Повернення від покупця» і створіть РК на підставі ПН",
            ),
        },
        /// The reason «Повернення товарів» of an adjustment of services only.
        ServicesReturnReason = "vat.services_return_reason" => NoticeSpec {
            label: "Причина «Повернення товарів» для послуг",
            kind: NoticeKind::Warning,
            condition: "Причина розрахунку коригування — «Повернення товарів», а всі його рядки — \
                        послуги",
            norm: NoticeNorm::law("Порядок № 1307", "п. 23"),
            fix: Fix::field(
                "vat.tax_adjustment",
                "reason",
                "Оберіть «Зміна ціни» (код 101) чи «Зміна кількості» (код 102)",
            ),
        },
        /// A decrease for «Зміна номенклатури»: the date of the VAT regime change is disputed (a
        /// provisional decision).
        RegimeChangeDateDisputed = "vat.regime_change_date_disputed" => NoticeSpec {
            label: "Дата зміни режиму ПДВ спірна",
            kind: NoticeKind::Warning,
            condition: "Розрахунок коригування на зменшення з причиною «Зміна номенклатури» \
                        (аванс зараховано постачанням іншого режиму ПДВ)",
            norm: NoticeNorm::Reading,
            fix: Fix::method(
                "doc.save",
                "Перевірте дату перед реєстрацією: якщо предмет поставки змінено раніше, податкові зобов'язання виникають у місяці цієї події",
            ),
        },
        /// A row of a decrease that cannot be shown by п. 23 against the current row of the
        /// tax invoice.
        AdjustmentRowAsDifference = "vat.adjustment_row_as_difference" => NoticeSpec {
            label: "Рядок зменшення показано однією різницею",
            kind: NoticeKind::Warning,
            condition: "Рядок проведеного РК на зменшення з сумою не можна показати рядком ПН зі \
                        знаком «−» і новим рядком: у ПН з попередніми РК немає такого рядка, \
                        зменшення більше за його обсяг або кількість змінюється за іншою ціною",
            norm: NoticeNorm::law("Порядок № 1307", "п. 23"),
            fix: Fix::field(
                "vat.tax_adjustment",
                "goods.invoiceLine",
                "Перевірте «№ рядка ПН, що коригується», кількість і ціну",
            ),
        },
        /// A supplier's tax invoice in the books is not registered in ЄРПН: the supplier's term has
        /// passed, or the registration is suspended or refused.
        CreditRegistrationOverdue = "vat.credit_registration_overdue" => NoticeSpec {
            label: "Вхідну ПН не зареєстровано в ЄРПН",
            kind: NoticeKind::Warning,
            condition: "Проведена вхідна ПН чекає реєстрації в ЄРПН, а граничний строк її \
                        реєстрації минув, реєстрацію зупинено чи в ній відмовлено",
            norm: NoticeNorm::law("ПКУ", "п. 198.6, 201.10"),
            fix: Fix::document(
                "vat.incoming_tax_invoice",
                "Нагадайте постачальникові про реєстрацію; коли накладну зареєстровано, вкажіть у документі «Дату реєстрації в ЄРПН»",
            ),
        },
        /// The right to the credit by a supplier's tax invoice that was never registered is lost,
        /// and its VAT is still on 644. It asks for a decision and does not stop the closing: the
        /// law does not tie the closing of a month to it.
        CreditRightLost = "vat.credit_right_lost" => NoticeSpec {
            label: "Право на податковий кредит втрачено",
            kind: NoticeKind::Warning,
            condition: "Проведену вхідну ПН не зареєстровано в ЄРПН протягом 365 днів з дати \
                        складання (з урахуванням днів зупинення реєстрації)",
            norm: NoticeNorm::law("ПКУ", "п. 198.6"),
            fix: Fix::document(
                "vat.incoming_tax_invoice",
                "Якщо накладну все ж зареєстровано в строк, вкажіть дату реєстрації. Якщо ні — спишіть ПДВ з рахунку 644 на витрати бухгалтерською довідкою і скасуйте проведення документа",
            ),
        },
        // ── the incoming tax invoice and adjustment ──────────────────────────────────────────
        /// A supplier's tax invoice is posted before its registration in ЄРПН.
        CreditAwaitsRegistration = "vat.credit_awaits_registration" => NoticeSpec {
            label: "Податковий кредит чекає реєстрації накладної",
            kind: NoticeKind::Info,
            condition: "Проведена вхідна ПН має стан, інший за «Зареєстровано»",
            norm: NoticeNorm::law("ПКУ", "п. 198.6"),
            fix: Fix::document(
                "vat.incoming_tax_invoice",
                "Після реєстрації накладної в ЄРПН вкажіть у документі «Дату реєстрації в ЄРПН»",
            ),
        },
        /// The credit of an incoming tax invoice exceeds the first event on its date.
        CreditAfterFirstEvent = "vat.credit_after_first_event" => NoticeSpec {
            label: "Податковий кредит — після першої події",
            kind: NoticeKind::Info,
            condition: "Перша подія (оплата чи надходження) за постачальником і договором на дату \
                        проведеної вхідної ПН менша за її суму з ПДВ",
            norm: NoticeNorm::Reading,
            fix: Fix::Informational,
        },
        /// The credit is dated after the month its tax invoice, registered in time, is drawn up in.
        CreditMonthLater = "vat.credit_month_later" => NoticeSpec {
            label: "Податковий кредит можна взяти раніше",
            kind: NoticeKind::Info,
            condition: "Дата проведеної вхідної ПН — у пізнішому місяці, ніж складення ПН, хоча \
                        ПН зареєстровано в строк, а місяць складення не закрито і декларацію за \
                        нього не подано",
            norm: NoticeNorm::law("ПКУ", "п. 198.2, 198.6"),
            fix: Fix::document(
                "vat.incoming_tax_invoice",
                "Щоб узяти кредит у місяці складення ПН, поставте дату документа цього місяця",
            ),
        },
        /// The registrations of one purchase together exceed its first event.
        PurchaseRegisteredTwice = "vat.purchase_registered_twice" => NoticeSpec {
            label: "Надходження вже зареєстровано іншою вхідною ПН",
            kind: NoticeKind::Warning,
            condition: "Надходження проведеної вхідної ПН уже має інші вхідні ПН, і разом з цією \
                        вони більші за першу подію надходження",
            norm: NoticeNorm::law("ПКУ", "п. 198.2, 198.6"),
            fix: Fix::method(
                "doc.unpost",
                "Якщо це та сама ПН постачальника, не проводьте документ",
            ),
        },
        /// Another document of the supplier and the day with the same digits of the number.
        SupplierNumberAlike = "vat.supplier_number_alike" => NoticeSpec {
            label: "Схожа вхідна ПН чи РК уже є",
            kind: NoticeKind::Warning,
            condition: "Той самий постачальник, та сама дата складання і ті самі цифри номера, а \
                        записано його по-різному («ВН-00807» і «807»)",
            norm: NoticeNorm::law("Порядок № 1307", "п. 6"),
            fix: Fix::method(
                "doc.unpost",
                "Якщо це той самий документ постачальника, залиште один із двох",
            ),
        },
        /// The number of the supplier's document has letters, a zero in front or another code.
        SupplierNumberNotOfRegister = "vat.supplier_number_not_of_register" => NoticeSpec {
            label: "Номер постачальника — не номер ПН у ЄРПН",
            kind: NoticeKind::Warning,
            condition: "Номер вхідної ПН чи РК містить літери, нуль спереду чи після дробу щось \
                        інше, ніж код операції",
            norm: NoticeNorm::law("Порядок № 1307", "п. 6"),
            fix: Fix::field(
                "vat.incoming_tax_invoice",
                "supplierNumber",
                "Впишіть номер з ЄРПН чи з квитанції, а не внутрішній номер документа постачальника",
            ),
        },
        /// The ст. 199 share is computed from a previous year that the database covers only in
        /// part.
        ShareYearIncomplete = "vat.share_year_incomplete" => NoticeSpec {
            label: "Частку за попередній рік пораховано з неповних даних",
            kind: NoticeKind::Warning,
            condition: "Облік у програмі почато пізніше 1 січня попереднього року, а частку \
                        оподатковуваних операцій за той рік в обліковій політиці не введено",
            norm: NoticeNorm::law("ПКУ", "п. 199.2"),
            fix: Fix::policy(
                "vat.previousYearShare",
                "Введіть частку оподатковуваних операцій за попередній рік в обліковій політиці (розділ «ПДВ»)",
            ),
        },
        /// The entered share of the previous year differs from the supplies in the database, and
        /// the database wins.
        ShareEnteredIgnored = "vat.share_entered_ignored" => NoticeSpec {
            label: "Введену частку не використано: є дані бази",
            kind: NoticeKind::Warning,
            condition: "База охоплює весь попередній рік і має його постачання, а введена в \
                        обліковій політиці частка за той рік від них відрізняється",
            norm: NoticeNorm::Reading,
            fix: Fix::policy(
                "vat.previousYearShare",
                "Перевірте введену частку: за повний рік у базі частку рахують за її постачаннями",
            ),
        },
        /// The volumes of the share include exempt supplies of benefits without ст. 199 ПКУ.
        ShareExcludedBenefits = "vat.share_excluded_benefits" => NoticeSpec {
            label: "У частці — пільги, до яких ст. 199 не застосовується",
            kind: NoticeKind::Warning,
            condition: "Неоподатковувані обсяги частки містять звільнені постачання за пільгами \
                        переліку, до яких ст. 199 ПКУ не застосовується",
            norm: NoticeNorm::Reading,
            fix: Fix::field(
                "vat.incoming_tax_invoice",
                "creditUsage",
                "Не позначайте «Частково в оподатковуваних операціях» придбання, яке використовується лише в оподатковуваних операціях і в таких постачаннях",
            ),
        },
        /// The right to the goods of the advance behind an incoming tax invoice was assigned before
        /// the invoice was registered.
        AdvanceAssignedBeforeRegistration = "vat.advance_assigned_before_registration" => NoticeSpec {
            label: "Право на товар за авансом відступлено до реєстрації ПН",
            kind: NoticeKind::Warning,
            condition: "До реєстрації вхідної ПН на аванс право одержати товар за цим авансом \
                        відступлено документом «Відступлення права вимоги»",
            norm: NoticeNorm::Reading,
            fix: Fix::method(
                "doc.repost",
                "Перепроведіть документ відступлення; якщо його місяць закрито, ПЗ нараховує ця ПН, а «Сформувати ПН» складе зведену ПН типу 08",
            ),
        },
        /// A decreasing incoming adjustment whose decrease was shown in line 15 of an earlier
        /// return.
        IncomingDecreaseInLine15 = "vat.incoming_decrease_in_line15" => NoticeSpec {
            label: "Зменшення кредиту вже показано рядком 15 декларації",
            kind: NoticeKind::Info,
            condition: "Проведений вхідний розрахунок коригування на зменшення зареєстровано після \
                        того, як податковий кредит за цим поверненням чи зниженням ціни зменшено \
                        рядком 15 декларації за період зменшення",
            norm: NoticeNorm::Reading,
            fix: Fix::Informational,
        },

        /// A decreasing incoming adjustment registered after the period of the decrease, but by
        /// the filing of its return: line 14 of that return.
        IncomingDecreaseInLine14 = "vat.incoming_decrease_in_line14" => NoticeSpec {
            label: "Зменшення кредиту — рядком 14 декларації за місяць зменшення",
            kind: NoticeKind::Info,
            condition: "Проведений вхідний розрахунок коригування на зменшення складено в періоді \
                        повернення чи зниження ціни і зареєстровано після його кінця, але до \
                        подання декларації за нього",
            norm: NoticeNorm::law("Порядок № 21", "розд. V п. 4 пп. 3"),
            fix: Fix::Informational,
        },

        // ── the complaint, the recalculation of the share, the clarifying calculation ───────
        /// The date of a complaint in the last month of the right counted from the deadline of
        /// the registration, past it when counted from the month of the document.
        ComplaintLastMonthDisputed = "vat.complaint_last_month_disputed" => NoticeSpec {
            label: "Останній місяць права на скаргу",
            kind: NoticeKind::Warning,
            condition: "Дата скарги пізніша за 365 днів від граничного строку декларації за \
                        місяць документа, але не пізніша за 365 днів від граничного строку \
                        декларації за місяць, у якому сплив строк реєстрації",
            norm: NoticeNorm::law("ПКУ", "п. 201.10"),
            fix: Fix::field(
                "vat.complaint",
                "rows.docDate",
                "Подайте скаргу якнайраніше: ДПС може рахувати строк від декларації за місяць документа",
            ),
        },
        /// A recalculation of a year that the database covers only in part, without the volumes
        /// before that part.
        SharePriorVolumesMissing = "vat.share_prior_volumes_missing" => NoticeSpec {
            label: "Немає обсягів року до початку обліку",
            kind: NoticeKind::Warning,
            condition: "Облік у програмі почато пізніше 1 січня року перерахунку, а обсягів \
                        постачання до початку обліку в перерахунку не введено",
            norm: NoticeNorm::law("ПКУ", "п. 199.4"),
            fix: Fix::field(
                "vat.share_recalculation",
                "priorTotalVolume",
                "Введіть обсяги до початку обліку з декларацій попередньої програми (графи 4 і 5 т. 1 Д5)",
            ),
        },
        /// The year of the recalculation has documents of the tax credit without their use.
        ShareUnmarkedPurchases = "vat.share_unmarked_purchases" => NoticeSpec {
            label: "Документи податкового кредиту без використання придбання",
            kind: NoticeKind::Warning,
            condition: "Частка оподатковуваних операцій року менша за 100 %, а серед документів \
                        податкового кредиту року є такі, що не мають «Використання придбання»",
            norm: NoticeNorm::law("ПКУ", "п. 199.4"),
            fix: Fix::field(
                "vat.incoming_tax_invoice",
                "creditUsage",
                "Укажіть «Частково в оподатковуваних операціях» у документах придбань загального призначення",
            ),
        },
        /// A posted recalculation whose adjustments to the consolidated invoices are not drawn up.
        ShareAdjustmentsPending = "vat.share_adjustments_pending" => NoticeSpec {
            label: "Розрахунки коригування перерахунку не складено",
            kind: NoticeKind::Warning,
            condition: "Проведений перерахунок частки має рядки зі зміною ПДВ до зведених ПН, до \
                        яких розрахунку коригування ще не складено",
            norm: NoticeNorm::law("ПКУ", "п. 199.5"),
            fix: Fix::method(
                "vat.taxInvoice.generate",
                "«Сформувати ПН» за місяць перерахунку складе розрахунки коригування його датою",
            ),
        },
        /// The payment short of the underpayment and the penalty before a clarifying calculation.
        CorrectionPaymentShortfall = "vat.correction_payment_shortfall" => NoticeSpec {
            label: "Недоплату і штраф не сплачено",
            kind: NoticeKind::Warning,
            condition: "Сплачений ПДВ за період уточнюючого розрахунку менший за подані \
                        зобов'язання разом з недоплатою і штрафом розрахунку",
            norm: NoticeNorm::law("ПКУ", "п. 50.1"),
            fix: Fix::document_with(
                engine::caps::Cap::MoneyPayment(engine::cash::HolderKind::Bank).code(),
                "Сплатіть суму недоплати і штраф до подання уточнюючого розрахунку",
            ),
        },

        // ── the accounting policy and the wizard ─────────────────────────────────────────────
        /// A new entered share of the previous year with posted documents computed by another
        /// one.
        ShareChangePostedDocuments = "vat.share_change_posted_documents" => NoticeSpec {
            label: "Є документи, розраховані за іншою часткою",
            kind: NoticeKind::Warning,
            condition: "Нова частка оподатковуваних операцій попереднього року в обліковій \
                        політиці відрізняється від тієї, за якою пораховано ПЗ проведених від дати \
                        дії документів податкового кредиту",
            norm: NoticeNorm::Reading,
            fix: Fix::document(
                "vat.share_recalculation",
                "Перепроведіть ці документи або врахуйте різницю «Річним перерахунком частки ПДВ»",
            ),
        },
        /// A policy option that changes the figures of a return is dated into a filed month.
        PolicyChangeInFiledMonths = "vat.policy_change_in_filed_months" => NoticeSpec {
            label: "Зміна політики перерахує подані декларації",
            kind: NoticeKind::Warning,
            condition: "Опцію ПДВ, від якої залежать показники декларації, змінено з дати, за \
                        місяці від якої декларації з ПДВ уже подано",
            norm: NoticeNorm::law("ПКУ", "п. 50.1"),
            fix: Fix::document(
                "vat.correction",
                "Вкажіть дату дії після поданих місяців або складіть уточнюючий розрахунок за кожен такий місяць",
            ),
        },
        /// The wizard has ΣНакл for a non-payer.
        SetupSeaNotPayer = "vat.setup_sea_not_payer" => NoticeSpec {
            label: "ΣНакл не збережено: організація не платник ПДВ",
            kind: NoticeKind::Warning,
            condition: "У майстрі «Нова організація» введено ΣНакл, а організацію не позначено \
                        платником ПДВ",
            norm: NoticeNorm::Program {
                reason: "Ліміт реєстрації в ЄРПН є лише в платника ПДВ: введене значення не \
                         збережено, щоб бухгалтер не вважав його врахованим",
            },
            fix: Fix::method(
                "org.create",
                "Позначте організацію платником ПДВ або не вводьте ΣНакл",
            ),
        },
        /// The wizard has a previous-year share for a non-payer.
        SetupShareNotPayer = "vat.setup_share_not_payer" => NoticeSpec {
            label: "Частку не збережено: організація не платник ПДВ",
            kind: NoticeKind::Warning,
            condition: "У майстрі «Нова організація» введено частку оподатковуваних операцій \
                        попереднього року, а організацію не позначено платником ПДВ",
            norm: NoticeNorm::Program {
                reason: "Частка ст. 199 ПКУ потрібна лише платнику ПДВ: введене значення не \
                         збережено, щоб бухгалтер не вважав його врахованим",
            },
            fix: Fix::method(
                "org.create",
                "Позначте організацію платником ПДВ або не вводьте частку",
            ),
        },

        // ── the files for the ДПС ────────────────────────────────────────────────────────────
        /// A quarterly return made on the monthly form (a provisional decision).
        QuarterReturnOnMonthlyForm = "vat.quarter_return_on_monthly_form" => NoticeSpec {
            label: "Декларацію за квартал сформовано на місячній формі",
            kind: NoticeKind::Warning,
            condition: "Звітний період декларації з ПДВ — квартал",
            norm: NoticeNorm::Reading,
            fix: Fix::method(
                "regforms.export",
                "Після подання перевірте квитанцію ДПС",
            ),
        },
        /// A clarifying calculation routed into the return without the number of its receipt.
        CorrectionRegistrationNumberMissing = "vat.correction_registration_number_missing" => NoticeSpec {
            label: "Немає реєстраційного номера уточнюючого розрахунку",
            kind: NoticeKind::Warning,
            condition: "Уточнюючий розрахунок, дані якого декларація показує в таблиці «Дані \
                        уточнюючих розрахунків», не має реєстраційного номера з квитанції ДПС",
            norm: NoticeNorm::law("Порядок № 21", "розд. V п. 4 пп. 5"),
            fix: Fix::field(
                "vat.correction",
                "dpsRegNumber",
                "Внесіть реєстраційний номер з квитанції ДПС",
            ),
        },
        /// A code of a benefit of Д4 not in the handbook on the date of the filing.
        D4BenefitCodeConditional = "vat.d4_benefit_code_conditional" => NoticeSpec {
            label: "Код пільги Д4 замінено умовним 99999999",
            kind: NoticeKind::Warning,
            condition: "Коду пільги звільнених постачань періоду немає в Довідниках податкових \
                        пільг ДПС на дату подання декларації",
            norm: NoticeNorm::law("Порядок № 21", "розд. V-1 п. 2"),
            fix: Fix::method(
                "norms.versions.set",
                "Якщо ДПС уже затвердила новіший довідник з цим кодом, додайте його версією норми «Коди пільг з ПДВ за Довідниками податкових пільг ДПС»",
            ),
        },
        /// An exempt row in the file of a tax invoice has no benefit code.
        FileBenefitCodeMissing = "vat.file_benefit_code_missing" => NoticeSpec {
            label: "У файлі ПН не вказано код пільги",
            kind: NoticeKind::Warning,
            condition: "Рядок файла ПН чи РК зі ставкою «Звільнено» (код 903) не має коду пільги \
                        ні в рядку, ні в договорі, ні в картці номенклатури",
            norm: NoticeNorm::law("Порядок № 1307", "п. 16 пп. 7"),
            fix: Fix::field(
                "vat.tax_invoice",
                "goods.benefitCode",
                "Вкажіть код пільги за Довідником податкових пільг у рядку, договорі чи картці номенклатури",
            ),
        },
        /// The services of a nonresident with the place of supply in Ukraine bought by a payer of
        /// the single tax of groups 1–3 that is not a VAT payer: no VAT charged.
        SingleTaxNonresidentServicesNoVat = "vat.single_tax_nonresident_services_no_vat" => NoticeSpec {
            label: "ПДВ на послуги нерезидента не нараховано",
            kind: NoticeKind::Warning,
            condition: "Організація — платник єдиного податку груп 1–3 без ПДВ — купує послуги \
                        нерезидента з місцем постачання в Україні, а облікова політика не \
                        нараховує ПДВ отримувача",
            norm: NoticeNorm::Reading,
            fix: Fix::policy(
                "vat.singleTaxNonresidentServices",
                "Щоб нараховувати ПДВ за позицією ДПС, увімкніть в обліковій політиці «ПДВ на послуги нерезидента в платника єдиного податку»",
            ),
        },
        /// The adjustments to the supplier's tax invoices of a purchase that a return gives goods
        /// back from, or of a prepayment that the supplier refunds (the port `PurchaseTaxInvoices`,
        /// for the trade and the cash modules): an invoice older than 1095 days, or one whose
        /// adjustment must be registered sooner than the usual term (п. 192.1 абз. 2 ПКУ).
        SupplierInvoiceAdjustmentTerm = "vat.supplier_invoice_adjustment_term" => NoticeSpec {
            label: "Строк реєстрації коригування до ПН постачальника",
            kind: NoticeKind::Warning,
            condition: "Повернення постачальнику проведено, а розрахунок коригування до \
                        податкової накладної постачальника його надходження вже не реєструється \
                        (минуло 1 095 днів) або має бути зареєстрований раніше звичайного строку",
            norm: NoticeNorm::law("ПКУ", "п. 192.1 абз. 2"),
            fix: Fix::report(
                "vat.register_credit_documents",
                "Перевірте строки реєстрації розрахунків коригування до податкових накладних постачальника",
            ),
        },
    }
}

/// A notice of a document (a [`VatNotice`] or one of the core's VAT helpers,
/// [`engine::notice::EngineVatNotice`]) repeated with another message, so that a run can name the
/// document it is about ([`crate::invoices::documents::generator`], the VAT control of the month):
/// the same code, the same action.
pub(crate) fn retold(
    n: &engine::notice::Notice,
    message: String,
) -> engine::error::Result<engine::notice::Notice> {
    use engine::notice::{EngineVatNotice, NoticeCatalog};
    if let Some(code) = EngineVatNotice::ALL
        .iter()
        .copied()
        .find(|c| c.code() == n.code())
    {
        return Ok(engine::notice::Notice::new(code, message));
    }
    let code = VatNotice::ALL
        .iter()
        .copied()
        .find(|c| c.code() == n.code())
        .ok_or_else(|| {
            engine::error::Error::internal(format!(
                "попередження {} не з каталогу модуля ПДВ",
                n.code()
            ))
        })?;
    Ok(engine::notice::Notice::new(code, message))
}
