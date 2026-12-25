//! The notices of the module `assets` (the frame is `engine::notice`), registered by
//! [`super::register`]: the diagnostics of the closing step `assets.depreciation` and the warnings
//! of the setup wizard and of the opening balances of non-current assets.
//!
//! The wizard restates the core's warnings about the balance of account 00, counting the assets of
//! its own draft: one question under two codes (`engine.opening_unbalanced` does not count the
//! assets), until the core counts the opening amounts of a module itself (this needs a change of
//! the core).

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

/// What fixes a warning of a card: the card itself.
const CARD_FIX: Fix = Fix::catalog(
    "fixed_asset",
    "Перевірте оцінки в картці необоротного активу; якщо це ваше рішення — залиште як є",
);
/// What fixes a tax useful life refused by the closing.
const TERM_FIX: Fix = Fix::catalog(
    "fixed_asset",
    "Відкрийте картку і запишіть її: податковий строк заповниться за пп. 138.3.3 ПКУ з першого ненарахованого місяця; потім повторіть закриття",
);
/// What fixes the activity of a contract of non-current assets.
const CONTRACT_FIX: Fix = Fix::catalog(
    "contract",
    "Укажіть у картці договору вид діяльності «Інвестиційна»",
);
/// What fixes the liabilities of п. 198.5 ПКУ of a row.
const INPUT_VAT_FIX: Fix = Fix::field(
    "assets.disposal",
    "assets.inputVat",
    "Перевірте «ПДВ при придбанні» в рядку: ставка придбання, частка з податковим кредитом або «Без ПЗ за п. 198.5 ПКУ»",
);

/// НП(С)БО 7: the accumulated depreciation of the opening balances is a historical fact.
const NPSBO7_HISTORY: NoticeNorm = NoticeNorm::Reading;
/// The balance of the opening: the debit and the credit of account 00 are equal.
const OPENING_00: NoticeNorm = NoticeNorm::Program {
    reason: "Вступні залишки вводяться через технічний рахунок 00: після введення всіх залишків, \
             зокрема необоротних активів, його сальдо має бути нульовим, інакше баланс не зійдеться",
};
/// What fixes the opening balances of the non-current assets.
const OPENING_FIX: Fix = Fix::document(
    "assets.opening",
    "Якщо знос у залишках введено помилково — виправте документ «Введення залишків необоротних активів» і повторіть закриття",
);

engine::notices! {
    /// The notices of the module `assets`.
    pub enum AssetsNotice {
        /// Depreciation closing: a card in use that fails the card check, because it was written
        /// before the check or bypassing the program (a guard against stored data).
        CardInvalid = "assets.card_invalid" => NoticeSpec {
            label: "Картка необоротного активу заповнена некоректно",
            kind: NoticeKind::Error,
            condition: "Збережена картка об'єкта в експлуатації не проходить перевірку картки, \
                        яку програма робить під час запису (картку записано раніше)",
            norm: NoticeNorm::Program {
                reason: "Амортизацію нараховують за даними картки: без методу, строку чи рахунків \
                         суму не розрахувати, тож місяць не закривається, доки картку не виправлено",
            },
            fix: Fix::catalog(
                "fixed_asset",
                "Відкрийте картку, виправте її і повторіть закриття місяця",
            ),
        },
        /// Depreciation closing: a card that was stored in a database before the rules of the
        /// lawful tax estimates and keeps a tax residual value different from the accounting one.
        TaxResidualNotLawful = "assets.tax_residual_not_lawful" => NoticeSpec {
            label: "Податкова ліквідаційна вартість не дорівнює бухгалтерській",
            kind: NoticeKind::Error,
            condition: "Податкова ліквідаційна вартість збереженої картки відрізняється від \
                        бухгалтерської, а податкова амортизація не дорівнює бухгалтерській",
            norm: NoticeNorm::law("ПКУ", "пп. 138.3.1"),
            fix: Fix::catalog(
                "fixed_asset",
                "Відкрийте картку і запишіть її: податкова ліквідаційна вартість заповниться за бухгалтерською, виправлення діє з першого ненарахованого місяця. Потім повторіть закриття",
            ),
        },
        /// Depreciation closing: a card on 113–117, written before the rule of п. 27, with a method
        /// that п. 27 НП(С)БО 7 does not allow; depreciation continues by that method.
        MethodNotAllowed = "assets.method_not_allowed" => NoticeSpec {
            label: "Метод амортизації не дозволений для інших необоротних матеріальних активів",
            kind: NoticeKind::Warning,
            condition: "Картка об'єкта на рахунках 113–117 має метод амортизації, інший ніж \
                        прямолінійний чи виробничий (картку записано до перевірки методу)",
            norm: NoticeNorm::law("НП(С)БО 7", "п. 27"),
            fix: Fix::catalog(
                "fixed_asset",
                "Змініть метод амортизації в картці на прямолінійний або виробничий з наступного місяця (зміна оцінки, НП(С)БО 7 п. 24) і повторіть закриття",
            ),
        },
        /// A natural resource (114) with an accumulated depreciation.
        NotDepreciableAccumulated = "assets.asset_not_depreciable_accumulated" => NoticeSpec {
            label: "Накопичено знос природних ресурсів",
            kind: NoticeKind::Warning,
            condition: "Об'єкт на субрахунку 114 «Природні ресурси» на кінець місяця має \
                        накопичений знос",
            norm: NoticeNorm::law("НП(С)БО 7 «Основні засоби»", "п. 22"),
            fix: Fix::document(
                "manual_operation",
                "Помилково нарахований знос виправте ручною операцією за правилами виправлення помилок (НП(С)БО 6)",
            ),
        },
        /// The first month after the opening balances whose accumulated tax depreciation differs
        /// from the plan.
        TaxOpeningGap = "assets.tax_opening_gap" => NoticeSpec {
            label: "Податковий знос вступних залишків відрізняється від планового",
            kind: NoticeKind::Warning,
            condition: "Перший місяць після вступних залишків: податковий знос у залишках \
                        відрізняється від планового за податковим планом картки на дату залишків",
            norm: NoticeNorm::law("ПКУ", "пп. 138.3.1, п. 50.1"),
            fix: OPENING_FIX,
        },
        /// The production method without the output of the month.
        ProductionNoOutput = "assets.production_no_output" => NoticeSpec {
            label: "Не введено виробіток для виробничого методу",
            kind: NoticeKind::Warning,
            condition: "Об'єкт амортизується виробничим методом, його залишкова вартість більша \
                        за ліквідаційну, а виробітку за місяць не введено",
            norm: NoticeNorm::law("НП(С)БО 7 «Основні засоби»", "п. 26"),
            fix: Fix::document(
                "assets.output",
                "Створіть документ «Виробіток необоротних активів» за місяць і повторіть закриття",
            ),
        },
        /// The summary of the depreciation of the month.
        DepreciationAccrued = "assets.depreciation_accrued" => NoticeSpec {
            label: "Нараховано амортизацію за місяць",
            kind: NoticeKind::Info,
            condition: "Закриття місяця нарахувало амортизацію хоча б одного об'єкта",
            norm: NoticeNorm::law("НП(С)БО 7 «Основні засоби»", "п. 26"),
            fix: Fix::Informational,
        },
        /// An asset held for sale without the valuation at the balance sheet date.
        HeldForSaleNotValued = "assets.held_for_sale_not_valued" => NoticeSpec {
            label: "Утримуваний для продажу актив не оцінено на дату балансу",
            kind: NoticeKind::Warning,
            condition: "Дата балансу (кінець року, а для підприємства з проміжною звітністю — і \
                        кінець кварталу), а для необоротного активу, утримуваного для продажу, \
                        немає «Оцінки утримуваних для продажу» на цю дату",
            norm: NoticeNorm::law("НП(С)БО 27 «Необоротні активи, утримувані для продажу, та припинена діяльність»", "розд. II п. 9"),
            fix: Fix::document(
                "assets.held_for_sale_valuation",
                "Створіть «Оцінку утримуваних для продажу» на дату балансу з очікуваною ціною продажу й витратами на продаж і повторіть закриття",
            ),
        },
        /// The first month after the opening balances whose accumulated depreciation differs
        /// from the plan.
        OpeningGap = "assets.opening_gap" => NoticeSpec {
            label: "Знос вступних залишків відрізняється від планового",
            kind: NoticeKind::Warning,
            condition: "Перший місяць після вступних залишків: накопичений знос у залишках (з \
                        виправленнями) відрізняється від планового за карткою на дату залишків",
            norm: NPSBO7_HISTORY,
            fix: OPENING_FIX,
        },
        /// Capital investments of 152–154 under an asset not commissioned.
        CapitalNotCommissioned = "assets.capital_not_commissioned" => NoticeSpec {
            label: "Капітальні інвестиції не введено в експлуатацію",
            kind: NoticeKind::Warning,
            condition: "На кінець місяця на рахунку 152, 153 чи 154 є дебетове сальдо за об'єктом, \
                        не введеним в експлуатацію",
            norm: NoticeNorm::law(
                "Інструкція про застосування Плану рахунків, наказ Мінфіну від 30.11.1999 № 291",
                "рахунок 15",
            ),
            fix: Fix::document(
                "assets.commissioning",
                "Проведіть документ «Введення в експлуатацію необоротних активів», якщо об'єкт уже використовується",
            ),
        },
        /// The wizard: the balances of the draft with its assets do not balance.
        OpeningUnbalanced = "assets.opening_unbalanced_with_assets" => NoticeSpec {
            label: "Залишки з необоротними активами не збалансовані",
            kind: NoticeKind::Warning,
            condition: "Майстер налаштування з залишками необоротних активів: дебет і кредит \
                        вступних залишків разом з активами відрізняються",
            norm: OPENING_00,
            fix: Fix::method(
                "org.create",
                "Перевірте капітал (40, 44) і залишки необоротних активів у чернетці майстра",
            ),
        },
        /// The wizard: the balance of account 00 with the assets.
        Opening00Balance = "assets.opening_00_balance_with_assets" => NoticeSpec {
            label: "Сальдо рахунку 00 з необоротними активами",
            kind: NoticeKind::Warning,
            condition: "Майстер налаштування з залишками необоротних активів: рахунок 00 після \
                        вступних залишків разом з активами має сальдо",
            norm: OPENING_00,
            fix: Fix::method(
                "org.create",
                "Перевірте капітал (40, 44) і залишки необоротних активів у чернетці майстра",
            ),
        },
        /// The wizard: the organization has fixed assets, but its opening balances do not include
        /// them.
        OpeningAssetsHint = "assets.opening_assets_hint" => NoticeSpec {
            label: "Різниця залишків — можливо, залишкова вартість ОЗ і НМА",
            kind: NoticeKind::Info,
            condition: "Майстер налаштування організації з ознакою «Основні засоби»: кредит \
                        вступних залишків більший за дебет, а залишків необоротних активів у \
                        чернетці немає",
            norm: OPENING_00,
            fix: Fix::document(
                "assets.opening",
                "Введіть залишки необоротних активів документом «Введення залишків необоротних активів» датою залишків",
            ),
        },
        /// The opening balances: an accumulated depreciation other than the plan.
        OpeningAccumulatedGap = "assets.opening_accumulated_gap" => NoticeSpec {
            label: "Знос у вступних залишках відрізняється від планового",
            kind: NoticeKind::Warning,
            condition: "Рядок введення залишків необоротних активів має накопичений знос, що \
                        відрізняється від планового за карткою на дату залишків",
            norm: NPSBO7_HISTORY,
            fix: Fix::field(
                "assets.opening",
                "assets.accumulated",
                "Перевірте знос: різницю закриття місяців не донараховує; помилку минулих років виправляють окремою операцією (НП(С)БО 6 п. 4)",
            ),
        },
        /// Opening balances: a tax depreciation that differs from the tax plan, or one left blank
        /// whose default differs from the accounting depreciation or from the plan.
        OpeningTaxAccumulatedGap = "assets.opening_tax_accumulated_gap" => NoticeSpec {
            label: "Податковий знос у вступних залишках відрізняється від планового",
            kind: NoticeKind::Warning,
            condition: "Рядок введення залишків необоротних активів: податковий знос відрізняється \
                        від планового за податковим планом картки, або його не заповнено і \
                        прийнятий типово знос відрізняється від бухгалтерського чи планового",
            norm: NoticeNorm::Reading,
            fix: Fix::field(
                "assets.opening",
                "assets.taxAccumulated",
                "Введіть фактичний податковий знос; помилку минулих податкових періодів виправляють уточнюючим розрахунком (п. 50.1 ПКУ)",
            ),
        },
        /// The card: a change of the estimates decided not on the end of a reporting year.
        EstimateDecisionMidYear = "assets.estimate_decision_mid_year" => NoticeSpec {
            label: "Рішення про зміну оцінок прийнято не на кінець року",
            kind: NoticeKind::Error,
            condition: "Картку записують з новим строком, ліквідаційною вартістю чи методом \
                        амортизації об'єкта, за яким уже нараховано амортизацію, а дата рішення — \
                        не 31 грудня",
            norm: NoticeNorm::law("НП(С)БО 7; НП(С)БО 8", "НП(С)БО 7 п. 25, 28; НП(С)БО 8 п. 31"),
            fix: CARD_FIX,
        },
        /// The card: the last change of the estimates, recorded before the rule above, was decided
        /// not on the end of a reporting year.
        EstimateDecisionRecordedMidYear = "assets.estimate_decision_recorded_mid_year" => NoticeSpec {
            label: "Раніше записане рішення про зміну оцінок прийнято не на кінець року",
            kind: NoticeKind::Warning,
            condition: "Остання зміна строку, ліквідаційної вартості чи методу вже записана в \
                        картці, а дата її рішення — не 31 грудня; зміна діє далі, суми \
                        амортизації не змінюються",
            norm: NoticeNorm::law("НП(С)БО 7; НП(С)БО 8", "НП(С)БО 7 п. 25, 28; НП(С)БО 8 п. 31"),
            fix: Fix::catalog(
                "fixed_asset",
                "Нічого не змінюйте, якщо рішення справді прийнято того дня: воно діє далі. Наступне рішення про строк, ліквідаційну вартість чи метод датуйте 31 грудня",
            ),
        },
        /// The card: a tax method other than the accounting one.
        TaxMethodDiffers = "assets.tax_method_differs" => NoticeSpec {
            label: "Податковий метод амортизації відрізняється від бухгалтерського",
            kind: NoticeKind::Warning,
            condition: "Картка зі щомісячною амортизацією в обох обліках має податковий метод, \
                        інший ніж бухгалтерський",
            norm: NoticeNorm::Reading,
            fix: CARD_FIX,
        },
        /// The card: the tax term of an intangible asset without a term in its title document
        /// other than the accounting one within the bounds.
        IntangibleTaxTermDiffers = "assets.intangible_tax_term_differs" => NoticeSpec {
            label: "Податковий строк НМА відрізняється від бухгалтерського",
            kind: NoticeKind::Warning,
            condition: "Нематеріальний актив груп 1, 2, 3, 6 без строку в правовстановлюючому \
                        документі має податковий строк у межах п. 138.3.4 ПКУ, інший ніж \
                        бухгалтерський строк у цих межах",
            norm: NoticeNorm::Reading,
            fix: CARD_FIX,
        },
        /// The card: its last change corrects the tax estimates that were not lawful.
        TaxEstimatesCorrected = "assets.tax_estimates_corrected" => NoticeSpec {
            label: "Податкові оцінки картки виправлено",
            kind: NoticeKind::Warning,
            condition: "Остання зміна картки, ще не нарахована, змінює лише податкові оцінки, а \
                        попередні податковий строк чи податкова ліквідаційна вартість не \
                        відповідали ПКУ на дату введення в експлуатацію",
            norm: NoticeNorm::Reading,
            fix: Fix::catalog(
                "fixed_asset",
                "Якщо закриті місяці ввійшли до поданої декларації з податку на прибуток, виправте різниці уточнюючим розрахунком (п. 50.1 ПКУ); якщо ні — відкрийте ці місяці, запишіть картку знову й закрийте їх повторно",
            ),
        },
        /// The card: a change of the cost address of the depreciation applies from the first
        /// month not depreciated yet (`expense_history`).
        ExpenseAddressFromNextMonth = "assets.expense_address_from_next_month" => NoticeSpec {
            label: "Нова адреса витрат діє з першого ненарахованого місяця",
            kind: NoticeKind::Warning,
            condition: "Останню зміну рахунку витрат на амортизацію (адреси витрат) картки ще не \
                        нараховано: місяці з нарахованою амортизацією лишаються за попередньою \
                        адресою, і перезакриття їх не змінює",
            norm: NoticeNorm::law("Закон № 996-XIV", "ч. 1 ст. 9"),
            fix: Fix::catalog(
                "fixed_asset",
                "Щоб виправити адресу закритого місяця, відкрийте цей місяць і запишіть картку знову: зміна діятиме з першого відкритого місяця",
            ),
        },
        /// The card: a useful life of a year or less let through.
        ShortUsefulLife = "assets.short_useful_life" => NoticeSpec {
            label: "Строк корисного використання не перевищує року",
            kind: NoticeKind::Warning,
            condition: "Основний засіб чи інший необоротний матеріальний актив (крім землі й \
                        природних ресурсів) має строк корисного використання від 1 до 12 міс. \
                        після перегляду строку або з картки, записаної до цієї перевірки",
            norm: NoticeNorm::law("НП(С)БО 7 «Основні засоби»", "п. 4, 25"),
            fix: CARD_FIX,
        },
        /// The card of a payer of the single tax: the tax term is the minimum of the group.
        SingleTaxMinimumTerm = "assets.single_tax_minimum_term" => NoticeSpec {
            label: "Податковий строк платника єдиного податку — мінімальний для групи",
            kind: NoticeKind::Info,
            condition: "Організація — платник єдиного податку, бухгалтерський строк картки \
                        менший за мінімальний строк податкової групи, а податковий строк \
                        дорівнює цьому мінімуму",
            norm: NoticeNorm::law("ПКУ", "пп. 138.3.3, п. 297.1"),
            fix: Fix::Informational,
        },
        /// The closing: the tax useful life of a card below the minimum of its group.
        TaxTermBelowMinimum = "assets.asset_tax_term_below_minimum" => NoticeSpec {
            label: "Податковий строк менший за мінімальний строк групи",
            kind: NoticeKind::Error,
            condition: "Закриття місяця: податковий строк картки менший за мінімально допустимий \
                        строк її податкової групи на дату введення в експлуатацію (зокрема після \
                        зміни мінімального строку заднім числом)",
            norm: NoticeNorm::law("ПКУ", "пп. 138.3.3"),
            fix: TERM_FIX,
        },
        /// The closing: the tax useful life of a card is not the lawful one.
        TaxTermNotLawful = "assets.asset_tax_term_not_lawful" => NoticeSpec {
            label: "Податковий строк не відповідає пп. 138.3.3 ПКУ",
            kind: NoticeKind::Error,
            condition: "Закриття місяця: податковий строк картки не дорівнює бухгалтерському, \
                        не меншому за мінімальний строк групи на дату введення в експлуатацію, \
                        а коли бухгалтерський менший — цьому мінімуму",
            norm: NoticeNorm::law("ПКУ", "пп. 138.3.3"),
            fix: TERM_FIX,
        },
        /// «Надходження необоротних активів»: a contract in a currency of the operating activity.
        ReceiptCurrencyContractOperating = "assets.receipt_currency_contract_operating" => NoticeSpec {
            label: "Валютний договір придбання — не інвестиційна діяльність",
            kind: NoticeKind::Warning,
            condition: "Надходження необоротних активів за договором в іноземній валюті, у \
                        картці якого вид діяльності не «Інвестиційна»",
            norm: NoticeNorm::Reading,
            fix: CONTRACT_FIX,
        },
        /// «Надходження необоротних активів»: an intangible asset from a nonresident.
        NonresidentIntangibleVat = "assets.nonresident_intangible_vat" => NoticeSpec {
            label: "НМА від нерезидента — ПДВ нараховує отримувач",
            kind: NoticeKind::Warning,
            condition: "Організація — платник ПДВ отримує від нерезидента нематеріальний актив",
            norm: NoticeNorm::law("ПКУ", "п. 180.2, 187.8, 208.2"),
            fix: Fix::document_with(
                engine::caps::Cap::TaxInvoice(engine::settlements::Side::Customer).code(),
                "Складіть «Податкову накладну» з видом «14 — Складена отримувачем (покупцем) послуг від нерезидента» окремим документом",
            ),
        },
        /// «Надходження необоротних активів»: a tangible asset from a nonresident.
        NonresidentImportVat = "assets.nonresident_import_vat" => NoticeSpec {
            label: "Матеріальний актив від нерезидента — ПДВ при ввезенні",
            kind: NoticeKind::Warning,
            condition: "Надходження від нерезидента має матеріальний необоротний актив",
            norm: NoticeNorm::law("ПКУ", "п. 187.8, 190.1"),
            fix: Fix::document_with(
                engine::caps::Cap::CustomsImport.code(),
                "Відобразіть ПДВ і мито окремим документом за митною декларацією",
            ),
        },
        /// «Надходження необоротних активів»: a supplier not a VAT payer with VAT in the rows.
        SupplierNotVatPayer = "assets.supplier_not_vat_payer" => NoticeSpec {
            label: "Постачальник не є платником ПДВ",
            kind: NoticeKind::Warning,
            condition: "Рядки надходження мають ставку ПДВ, а постачальник за карткою контрагента \
                        не є платником ПДВ на дату документа",
            norm: NoticeNorm::law("ПКУ", "п. 198.6"),
            fix: Fix::catalog(
                "counterparty",
                "Якщо постачальник зареєстрований платником ПДВ, позначте це в його картці",
            ),
        },
        /// «Надходження необоротних активів»: the organization is not a VAT payer.
        OrgNotVatPayer = "assets.org_not_vat_payer_vat_in_cost" => NoticeSpec {
            label: "ПДВ постачальника включено до первісної вартості",
            kind: NoticeKind::Info,
            condition: "Постачальник — платник ПДВ, рядки мають ставку ПДВ, а організація на дату \
                        документа не є платником ПДВ",
            norm: NoticeNorm::law("НП(С)БО 7 «Основні засоби»", "п. 8"),
            fix: Fix::Informational,
        },
        /// «Оцінка утримуваних для продажу»: no adjustment of a row.
        HeldForSaleNoAdjustment = "assets.held_for_sale_no_adjustment" => NoticeSpec {
            label: "Коригування утримуваного для продажу активу немає",
            kind: NoticeKind::Info,
            condition: "Рядок оцінки: чиста вартість реалізації не менша за балансову вартість, \
                        а попередніх уцінок, які можна відновити, немає",
            norm: NoticeNorm::law(
                "НП(С)БО 27 «Необоротні активи, утримувані для продажу, та припинена діяльність»",
                "розд. II п. 10, 11",
            ),
            fix: Fix::Informational,
        },
        /// «Введення залишків необоротних активів»: the tax production method of an asset put
        /// into use before it was allowed.
        OpeningTaxProductionBefore2020 = "assets.opening_tax_production_before_switch" => NoticeSpec {
            label: "Податковий виробничий метод об'єкта, введеного до 23.05.2020",
            kind: NoticeKind::Warning,
            condition: "Рядок залишків: картка з податковим виробничим методом, амортизація якої \
                        почалася до дати, з якої ПКУ дозволяє цей метод",
            norm: NoticeNorm::law("ПКУ", "п. 52 підрозд. 4 розд. XX"),
            fix: CARD_FIX,
        },
        /// «Акт неоподатковуваного використання»: п. 198.5 does not apply to the benefit.
        UntaxedBenefitExcluded = "assets.untaxed_benefit_excluded" => NoticeSpec {
            label: "До операцій пільги п. 198.5 ПКУ не застосовується",
            kind: NoticeKind::Info,
            condition: "Організація — платник ПДВ, а код пільги акта належить до пільг, до \
                        операцій яких п. 198.5 ПКУ не застосовується на дату документа",
            norm: NoticeNorm::law("ПКУ", "п. 198.5"),
            fix: Fix::Informational,
        },
        /// «Акт неоподатковуваного використання»: the benefit was excluded only for the defence
        /// contracts before 26.12.2025.
        UntaxedBenefitDefenceOnly = "assets.untaxed_benefit_defence_only" => NoticeSpec {
            label: "Виняток п. 198.5 ПКУ лише для державних оборонних контрактів",
            kind: NoticeKind::Warning,
            condition: "Акт до 26.12.2025 з кодом пільги, до операцій якої п. 198.5 ПКУ не \
                        застосовувався лише в постачаннях за державними контрактами з оборонних \
                        закупівель",
            norm: NoticeNorm::law("ПКУ", "п. 198.5 (ред. до 26.12.2025)"),
            fix: Fix::field(
                "assets.untaxed_use",
                "assets.inputVat",
                "Якщо об'єкт використовуватимуть лише в постачаннях за державними контрактами з оборонних закупівель, оберіть «Без ПЗ за п. 198.5 ПКУ»",
            ),
        },
        /// A row of an untaxed use or a sale: the asset was bought before the registration as a
        /// VAT payer.
        BoughtBeforeVatRegistration = "assets.bought_before_vat_registration" => NoticeSpec {
            label: "Об'єкт придбано до реєстрації платником ПДВ",
            kind: NoticeKind::Warning,
            condition: "Рядок звільненого продажу чи неоподатковуваного використання: об'єкт \
                        придбано до реєстрації організації платником ПДВ і не поліпшено після неї \
                        з податковим кредитом",
            norm: NoticeNorm::Reading,
            fix: INPUT_VAT_FIX,
        },
        /// A row of an untaxed use or a sale: the asset was bought before the registration and
        /// improved after it with the tax credit.
        ImprovedAfterVatRegistration = "assets.improved_after_vat_registration" => NoticeSpec {
            label: "Об'єкт поліпшено після реєстрації платником ПДВ",
            kind: NoticeKind::Warning,
            condition: "Рядок звільненого продажу чи неоподатковуваного використання: об'єкт \
                        придбано до реєстрації організації платником ПДВ і поліпшено після неї з \
                        податковим кредитом",
            norm: NoticeNorm::Reading,
            fix: INPUT_VAT_FIX,
        },
        /// A row of an untaxed use or a sale: the liabilities of п. 198.5 charged before.
        CompensatingChargedBefore = "assets.compensating_charged_before" => NoticeSpec {
            label: "ПЗ за п. 198.5 ПКУ за об'єктом уже нараховано",
            kind: NoticeKind::Warning,
            condition: "Рядок з об'єктом, за яким інший документ раніше нарахував податкові \
                        зобов'язання за п. 198.5 ПКУ (початок використання в неоподатковуваних \
                        операціях)",
            norm: NoticeNorm::law("ПКУ", "п. 198.5"),
            fix: INPUT_VAT_FIX,
        },
        /// A row of an untaxed use or a disposal has no receipt of the asset and no tax invoice of
        /// the acquisition for графа 2.
        AcquisitionInvoiceMissing = "assets.acquisition_invoice_missing" => NoticeSpec {
            label: "Не вказано податкову накладну придбання",
            kind: NoticeKind::Warning,
            condition: "Рядок нараховує податкові зобов'язання за п. 198.5 ПКУ, а об'єкт не має \
                        надходження в програмі і поле «ПН придбання» порожнє",
            norm: NoticeNorm::law(
                "Порядок заповнення податкової накладної, наказ Мінфіну від 31.12.2015 № 1307",
                "п. 16",
            ),
            fix: Fix::field(
                "assets.disposal",
                "assets.acquisitionInvoice",
                "Укажіть у полі «ПН придбання» дату складання й номер податкової накладної, за якою об'єкт придбано",
            ),
        },
        /// «Вибуття необоротних активів»: a sale under a contract not of the investing activity.
        SaleContractNotInvesting = "assets.sale_contract_not_investing" => NoticeSpec {
            label: "Договір продажу необоротних активів — не інвестиційна діяльність",
            kind: NoticeKind::Warning,
            condition: "Продаж необоротних активів за договором, у картці якого вид діяльності не \
                        «Інвестиційна»",
            norm: NoticeNorm::law(
                "НП(С)БО 1 «Загальні вимоги до фінансової звітності»",
                "розд. I п. 3",
            ),
            fix: CONTRACT_FIX,
        },
        /// «Вибуття необоротних активів»: a price below the book value (the minimum base).
        SaleBelowBookValue = "assets.sale_below_book_value" => NoticeSpec {
            label: "Ціна продажу нижча за балансову вартість",
            kind: NoticeKind::Warning,
            condition: "Рядок оподатковуваного продажу платника ПДВ: ціна без ПДВ нижча за \
                        балансову (залишкову) вартість об'єкта на початок місяця",
            norm: NoticeNorm::law("ПКУ", "п. 188.1"),
            fix: Fix::document_with(
                engine::caps::Cap::TaxInvoice(engine::settlements::Side::Customer).code(),
                "Складіть податкову накладну на різницю з типом причини 15",
            ),
        },
        /// «Вибуття необоротних активів»: a liquidation of a fixed asset by the decision of a VAT
        /// payer is a supply.
        LiquidationVat1899 = "assets.liquidation_vat_189_9" => NoticeSpec {
            label: "Ліквідація основного засобу — постачання для ПДВ",
            kind: NoticeKind::Warning,
            condition: "Ліквідація основного засобу платником ПДВ за власним рішенням (не \
                        нестача) з підставою, що дає податкові зобов'язання",
            norm: NoticeNorm::law("ПКУ", "п. 189.9"),
            fix: Fix::field(
                "assets.disposal",
                "vatExemption",
                "Якщо об'єкт розібрано чи знищено і документ подано до ДПС — оберіть підставу без податкових зобов'язань",
            ),
        },
        /// «Вибуття необоротних активів»: a shortage without a document of a theft.
        ShortageOutOfBusiness = "assets.shortage_out_of_business" => NoticeSpec {
            label: "Нестача необоротного активу — операція поза господарською діяльністю",
            kind: NoticeKind::Warning,
            condition: "Ліквідація платника ПДВ із залишковою вартістю на рахунку 947 без \
                        документа про викрадення",
            norm: NoticeNorm::Reading,
            fix: Fix::field(
                "assets.disposal",
                "vatExemption",
                "Якщо викрадення підтверджено документом (витяг з ЄРДР), оберіть підставу «Ліквідація без згоди платника, зокрема викрадення»",
            ),
        },
        /// «Вибуття необоротних активів»: a low-value asset written off.
        LowValueWriteoffOutOfBusiness = "assets.low_value_writeoff_out_of_business" => NoticeSpec {
            label: "Списання малоцінного необоротного активу — операція поза господарською діяльністю",
            kind: NoticeKind::Warning,
            condition: "Ліквідація платником ПДВ малоцінного необоротного активу податкової групи \
                        10 чи 11, вартість якого не входить до собівартості продукції",
            norm: NoticeNorm::Reading,
            fix: INPUT_VAT_FIX,
        },
        /// «Вибуття необоротних активів»: a low-value asset of the production written off.
        LowValueProductionNoLiability = "assets.low_value_production_no_liability" => NoticeSpec {
            label: "Малоцінний необоротний актив виробництва — ПЗ не нараховано",
            kind: NoticeKind::Warning,
            condition: "Ліквідація платником ПДВ малоцінного необоротного активу податкової групи \
                        10 чи 11 з рахунком витрат 23 чи 91, з підставою, що дає податкові \
                        зобов'язання",
            norm: NoticeNorm::Reading,
            fix: INPUT_VAT_FIX,
        },
    }
}
