//! The notices of the VAT return in the response fields: the remarks of the return
//! (`vat.declaration.get` `notes`, the package of J0200126, the closing's report «Декларація з ПДВ»
//! through the port), the remarks of the plan of a clarifying calculation (`vat.correctionPlan.get`
//! `notes`) and of the report «Розшифровка декларації з ПДВ». One bookkeeping question has one
//! code: a remark that repeats a notice of a document or of the closing takes its code
//! (`crate::rules::VatNotice`).

use engine::caps::Cap;
use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

engine::notices! {
    /// The notices of the VAT return and of the clarifying calculation.
    pub enum VatReturnNotice {
        // ── the return ───────────────────────────────────────────────────────────────────────
        /// A decreasing adjustment of the month registered past its deadline: the decrease goes to
        /// the return of the month it was registered in.
        DecreaseRegisteredLate = "vat.decrease_registered_late" => NoticeSpec {
            label: "РК на зменшення зареєстровано після граничного строку",
            kind: NoticeKind::Info,
            condition: "Розрахунок коригування на зменшення, складений у періоді, зареєстровано \
                        пізніше граничного строку реєстрації",
            norm: NoticeNorm::law("ПКУ", "пп. 192.1.1"),
            fix: Fix::Informational,
        },
        /// A decreasing adjustment of the month not registered: the decrease is left out of the
        /// return.
        DecreaseNotRegistered = "vat.decrease_not_registered" => NoticeSpec {
            label: "РК на зменшення не зареєстровано",
            kind: NoticeKind::Warning,
            condition: "Розрахунок коригування на зменшення, складений у періоді, ще не \
                        зареєстровано: зменшення зобов'язань до декларації не включено",
            norm: NoticeNorm::Reading,
            fix: Fix::document(
                "vat.correction",
                "Подайте декларацію після реєстрації РК або виправте її уточнюючим розрахунком",
            ),
        },
        /// Line 15: a return, a decrease of the price or a refund without the supplier's
        /// adjustment registered by the filing.
        Line15Decrease = "vat.line15_decrease" => NoticeSpec {
            label: "Рядок 15: кредит зменшено без РК постачальника",
            kind: NoticeKind::Info,
            condition: "Повернення товару постачальнику, зниження ним ціни чи повернення передоплати \
                        періоду не має розрахунку коригування постачальника, зареєстрованого до \
                        подання декларації: кредит зменшено рядком 15",
            norm: NoticeNorm::law("ПКУ", "пп. «б» пп. 192.1.1"),
            fix: Fix::Informational,
        },
        /// Line 15: a payable to the supplier written off, the credit corrected by the option of the
        /// policy.
        Line15PayableWriteOff = "vat.line15_payable_write_off" => NoticeSpec {
            label: "Рядок 15: списано кредиторську заборгованість",
            kind: NoticeKind::Warning,
            condition: "Кредиторську заборгованість, ПДВ з якої був у податковому кредиті, списано \
                        на дохід (717), а облікова політика зменшує кредит рядком 15",
            norm: NoticeNorm::law("ПКУ", "п. 192.1"),
            fix: Fix::policy(
                "vat.payableWriteOffLiability",
                "Складіть бухгалтерську довідку до рядка 15; позицію ДПС (зведена ПН, рядок 4.1) вибирає п. 7.12 облікової політики",
            ),
        },
        /// Line 14: the supplier's adjustment registered after the period, but by the filing.
        Line14RegisteredByFiling = "vat.line14_registered_by_filing" => NoticeSpec {
            label: "Рядок 14: РК постачальника зареєстровано до подання декларації",
            kind: NoticeKind::Info,
            condition: "Розрахунок коригування постачальника на зменшення складено в періоді \
                        декларації, а зареєстровано після його кінця, але до дня подання \
                        декларації (без поданої — до граничного строку подання)",
            norm: NoticeNorm::law("Порядок № 21", "розд. V п. 4 пп. 3"),
            fix: Fix::Informational,
        },
        /// Line 15: a change of the nomenclature after an advance without the supplier's adjustment
        /// (a provisional decision).
        Line15Nomenclature = "vat.line15_nomenclature" => NoticeSpec {
            label: "Рядок 15: зміна номенклатури після авансу",
            kind: NoticeKind::Info,
            condition: "Товар надійшов за іншою ставкою, ніж ПН на аванс, а розрахунку \
                        коригування постачальника не зареєстровано: кредит зменшено рядком 15 \
                        лише в колонці Б",
            norm: NoticeNorm::Reading,
            fix: Fix::Informational,
        },
        /// The return of December of a year with the purchases of ст. 199 ПКУ without the
        /// recalculation of the share.
        ShareRecalcMissing = "vat.share_recalc_missing" => NoticeSpec {
            label: "Річний перерахунок частки не проведено",
            kind: NoticeKind::Warning,
            condition: "У році є вхідні ПН з використанням «Частково в оподатковуваних \
                        операціях», а перерахунку частки за рік у грудні не проведено",
            norm: NoticeNorm::law("ПКУ", "п. 199.4, 199.5"),
            fix: Fix::document(
                "vat.share_recalculation",
                "Проведіть «Річний перерахунок частки ПДВ (п. 199.4)» датою 31 грудня і сформуйте ПН за грудень",
            ),
        },
        /// The tax invoices of the period not registered on the day of the filing: table 1.1 of Д1.
        InvoiceUnregisteredAtFiling = "vat.invoice_unregistered_at_filing" => NoticeSpec {
            label: "ПН не зареєстровано на дату подання декларації",
            kind: NoticeKind::Info,
            condition: "Проведену ПН періоду не зареєстровано в ЄРПН на дату подання декларації: \
                        зобов'язання включено, ПН наводиться в таблиці 1.1 Д1",
            norm: NoticeNorm::law("Порядок № 21", "розд. V п. 3 пп. 2"),
            fix: Fix::Informational,
        },
        /// The VAT paid at the customs by a manual entry, without a customs declaration.
        CustomsWithoutDeclaration = "vat.customs_without_declaration" => NoticeSpec {
            label: "ПДВ на митниці без митної декларації",
            kind: NoticeKind::Warning,
            condition: "ПДВ при ввезенні товарів відображено ручною операцією, без митної \
                        декларації: обсяг ввезених товарів у рядку 11.1 не заповнено",
            norm: NoticeNorm::law("Порядок № 21", "розд. V п. 4 пп. 1"),
            fix: Fix::document_with(
                Cap::CustomsImport.code(),
                "Оформіть митну декларацію на підставі надходження імпортних товарів замість ручної операції",
            ),
        },
        /// The negative value of the period carried to the next one.
        NegativeValueCarried = "vat.negative_value_carried" => NoticeSpec {
            label: "Від'ємне значення переноситься на наступний період",
            kind: NoticeKind::Info,
            condition: "Рядок 21 декларації не нульовий",
            norm: NoticeNorm::law("ПКУ", "п. 200.4"),
            fix: Fix::Informational,
        },
        /// The requested budget refund exceeds the negative value within the amount of п. 200¹.3
        /// ПКУ.
        RefundAboveAvailable = "vat.refund_above_available" => NoticeSpec {
            label: "Бюджетне відшкодування більше за доступне",
            kind: NoticeKind::Error,
            condition: "Сума до бюджетного відшкодування (р. 20.2) більша за від'ємне значення в \
                        межах суми за п. 200¹.3 ПКУ за вирахуванням р. 20.1",
            norm: NoticeNorm::law("ПКУ", "п. 200.4"),
            fix: Fix::method(
                "vat.declarationSettings.set",
                "Зменште суму до бюджетного відшкодування в параметрах декларації",
            ),
        },
        /// A budget refund requested without a negative value.
        RefundWithoutNegative = "vat.refund_without_negative" => NoticeSpec {
            label: "Бюджетне відшкодування без від'ємного значення",
            kind: NoticeKind::Warning,
            condition: "У параметрах декларації заявлено бюджетне відшкодування, а від'ємного \
                        значення (р. 19) немає",
            norm: NoticeNorm::law("ПКУ", "п. 200.4"),
            fix: Fix::method(
                "vat.declarationSettings.set",
                "Приберіть суму до бюджетного відшкодування з параметрів декларації",
            ),
        },
        /// The rows of the negative value of the previous period not all found in the filed Д2.
        NegativeValueRowsIncomplete = "vat.negative_value_rows_incomplete" => NoticeSpec {
            label: "Розшифровку від'ємного значення знайдено не повністю",
            kind: NoticeKind::Info,
            condition: "Рядки таблиці 1 поданого додатка 2 попереднього періоду не покривають \
                        від'ємного значення, що переноситься",
            norm: NoticeNorm::law("Порядок № 21", "розд. V п. 5"),
            fix: Fix::Informational,
        },
        /// The report shows the lines of several reporting periods.
        SeveralReturnPeriods = "vat.several_return_periods" => NoticeSpec {
            label: "Розшифровка за кілька звітних періодів",
            kind: NoticeKind::Info,
            condition: "Інтервал розшифровки декларації охоплює більше одного звітного періоду",
            norm: NoticeNorm::law("ПКУ", "п. 202.1, 202.3"),
            fix: Fix::Informational,
        },

        // ── the plan of a clarifying calculation ────────────────────────────────────────────
        /// A plan for a period whose return is not filed.
        CorrectionReturnNotFiled = "vat.correction_return_not_filed" => NoticeSpec {
            label: "Декларацію за період не подано",
            kind: NoticeKind::Info,
            condition: "За період уточнюючого розрахунку немає поданої декларації з ПДВ",
            norm: NoticeNorm::law("ПКУ", "п. 50.1"),
            fix: Fix::Informational,
        },
        /// The error of a filed return found before the deadline: a «звітна нова» return.
        CorrectionByNewReturn = "vat.correction_by_new_return" => NoticeSpec {
            label: "Помилку виправляє звітна нова декларація",
            kind: NoticeKind::Info,
            condition: "Облік за поданий період відрізняється від поданої декларації, а \
                        граничний строк подання ще не минув",
            norm: NoticeNorm::law("ПКУ", "п. 50.1"),
            fix: Fix::Informational,
        },
        /// The change of line 21 changes lines 18 or 20.2 of the next periods.
        CorrectionChain = "vat.correction_chain" => NoticeSpec {
            label: "Потрібні уточнюючі розрахунки за наступні періоди",
            kind: NoticeKind::Warning,
            condition: "Уточнюючий розрахунок змінює рядок 21, а він впливає на рядок 18 або 20.2 \
                        наступних поданих періодів",
            norm: NoticeNorm::law("Порядок № 21", "розд. VI п. 6"),
            fix: Fix::document(
                "vat.correction",
                "Складіть уточнюючі розрахунки за наступні періоди",
            ),
        },
        /// The difference of line 21 goes to line 16.2 of the current return.
        CorrectionRouted = "vat.correction_routed" => NoticeSpec {
            label: "Різниця рядка 21 — у рядок 16.2 поточної декларації",
            kind: NoticeKind::Info,
            condition: "Різницю рядка 21 уточнюючого розрахунку включено до рядка 16.2 декларації \
                        за період його подання",
            norm: NoticeNorm::law("Порядок № 21", "розд. VI п. 5"),
            fix: Fix::Informational,
        },
        /// The interest forecast is not computed.
        CorrectionInterestNotComputed = "vat.correction_interest_not_computed" => NoticeSpec {
            label: "Прогноз пені не розраховано",
            kind: NoticeKind::Info,
            condition: "Дата уточнюючого розрахунку раніша за 01.01.2017 або на день у періоді \
                        нарахування пені не задано облікову ставку НБУ",
            norm: NoticeNorm::law("ПКУ", "пп. 129.1.3, п. 129.4"),
            fix: Fix::Informational,
        },
    }
}
