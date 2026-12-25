//! The notice catalogue of the module `fop` (the framework is `engine::notice`), registered by
//! `crate::rules::register`: the diagnostics of the closing steps, the warnings of documents,
//! receipts, the tax status and setup, and the remarks of the declaration packages.

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

/// The single tax of a FOP: the tax period, the rates and the exemptions (ПКУ гл. 1 розд. XIV).
const PKU_295: NoticeNorm = NoticeNorm::law("ПКУ", "п. 295.1–295.5");
/// The ESV of an entrepreneur for himself.
const ESV_LAW: NoticeNorm = NoticeNorm::law("Закон № 2464-VI", "ст. 4, 7, 9");
/// The income of a single tax payer (п. 292.1 ПКУ).
const PKU_292: NoticeNorm = NoticeNorm::law("ПКУ", "п. 292.1");
/// The income limits of the groups.
const PKU_LIMIT: NoticeNorm = NoticeNorm::law("ПКУ", "п. 291.4, 293.4, пп. 298.2.3");
/// The declaration of a single tax payer cumulative from the beginning of the year.
const PKU_296: NoticeNorm = NoticeNorm::law("ПКУ", "п. 296.2, 296.3");

/// The classification of a receipt for the book of income.
const CLASSIFY: Fix = Fix::method(
    "fop.receipt.classify",
    "Класифікуйте надходження для книги доходів (дохід від продажу, інший дохід, не дохід) або виправте рахунок проводки",
);
/// The document «Вступні дані єдиного податку».
const OPENING: Fix = Fix::document(
    "fop.opening",
    "Внесіть документ «Вступні дані єдиного податку»: дохід з 1 січня за кварталами, податок за попередній звітний період і ЄСВ за себе до початку обліку",
);
/// The document «Податковий статус».
const TAX_STATUS: Fix = Fix::document(
    "tax_status",
    "Оформіть документ «Податковий статус» з датою, з якої діє зміна",
);
/// Fill the declaration by the books again.
const DECLARATION: Fix = Fix::document(
    "fop.declaration",
    "Відкрийте декларацію, заповніть її за даними обліку й перевірте рядки",
);

engine::notices! {
    /// The notices of the module `fop`.
    pub enum FopNotice {
        /// The income limit leaves out the income a person received through digital platforms outside
        /// the business (п. 292.17 ПКУ from 01.01.2027).
        PlatformIncomeNotCounted = "fop.platform_income_not_counted" => NoticeSpec {
            label: "Дохід через цифрові платформи поза підприємницькою діяльністю в ліміті не враховано",
            kind: NoticeKind::Info,
            condition: "Ліміт доходу ФОП — платника єдиного податку на дату від 01.01.2027",
            norm: NoticeNorm::law("ПКУ", "п. 292.17, ст. 178¹"),
            fix: Fix::Informational,
        },
        /// Group 2 renders services to a payer of the general system (пп. 2 п. 291.4 ПКУ).
        G2ServiceToGeneral = "fop.g2_service_to_general" => NoticeSpec {
            label: "ФОП групи 2 надає послуги платнику на загальній системі",
            kind: NoticeKind::Warning,
            condition: "ФОП групи 2 у місяці реалізував послуги покупцю на загальній системі \
                        оподаткування або отримав від нього оплату не лише за товари",
            norm: NoticeNorm::law("ПКУ", "пп. 2 п. 291.4, пп. 1 пп. 298.2.3"),
            fix: Fix::document(
                "tax_status",
                "Перевірте систему оподаткування покупця і зміст платежу (оплата товарів групі 2 дозволена); у разі порушення оформіть документ «Податковий статус» (група 3) з дати переходу",
            ),
        },
        /// The depreciation of an object under a finance lease in the expenses of a ФОП on the
        /// general system: the right is not set by the Code directly.
        LeaseDepreciationUnconfirmed = "fop.lease_depreciation_unconfirmed" => NoticeSpec {
            label: "Амортизація об'єкта фінансового лізингу до переходу права власності",
            kind: NoticeKind::Warning,
            condition: "За обліковою політикою у витрати ФОП на загальній системі за місяць \
                        включено амортизацію об'єкта фінансового лізингу",
            norm: NoticeNorm::law("ПКУ", "пп. 177.4.6, ст. 52"),
            fix: Fix::policy(
                "fop.financeLeaseDepreciationStart",
                "Отримайте індивідуальну податкову консультацію (ст. 52 ПКУ) або оберіть у політиці «Після переходу права власності»",
            ),
        },
        /// An income of a commission agent's sale in a record made by hand and in the book already.
        CommissionIncomeTwice = "fop.commission_income_twice" => NoticeSpec {
            label: "Дохід від продажу через комісіонера може бути враховано двічі",
            kind: NoticeKind::Warning,
            condition: "Проведено «Запис доходу (вручну)» з тим самим комісіонером у кварталі, у \
                        якому програма сама внесла до книги доходів утриману винагороду чи \
                        зараховану взаємозаліком виручку, або на ту саму суму в тому самому році \
                        (контрагент — цей комісіонер або не вказаний)",
            norm: NoticeNorm::law("ПКУ", "п. 292.1, 292.6"),
            fix: Fix::document(
                "fop.income_entry",
                "Звірте ручний запис із розрахунками з комісіонером. Якщо це той самий дохід, скасуйте проведення ручного запису (закритий місяць спершу відкрийте) або внесіть «Коригування» з від'ємною сумою; якщо це інший дохід, нічого не змінюйте. Сама програма запису не вилучає",
            ),
        },
        /// An income of a commission agent's sale of a period closed or declared before the update
        /// that is in the book neither by the program nor by hand.
        CommissionIncomeBeforeUpdate = "fop.commission_income_before_update" => NoticeSpec {
            label: "Дохід від продажу через комісіонера не внесено: період закрито до оновлення",
            kind: NoticeKind::Warning,
            condition: "Базу вела попередня версія програми; у періоді, закритому чи \
                        задекларованому до оновлення, комісіонер утримав винагороду або виручку \
                        зараховано взаємозаліком, і «Запису доходу (вручну)» на цей дохід немає",
            norm: NoticeNorm::law("ПКУ", "п. 292.1, 292.6, 50.1"),
            fix: Fix::document(
                "fop.income_entry",
                "Перевірте, чи враховано цей дохід. Якщо ні, внесіть «Запис доходу (вручну)» датою доходу (закритий місяць спершу відкрийте), а за поданою декларацією складіть уточнюючу (п. 50.1 ПКУ)",
            ),
        },
        /// The military levy of the month is not accrued: an exemption.
        MilitaryLevyExempt = "fop.military_levy_exempt" => NoticeSpec {
            label: "Військовий збір не нараховано — звільнення",
            kind: NoticeKind::Info,
            condition: "Місяць ФОП звільнено від військового збору: військова служба, територія \
                        бойових дій чи окупації, звільнення від єдиного податку на час хвороби чи \
                        відпустки",
            norm: NoticeNorm::law("ПКУ", "п. 16¹ підрозд. 10 розд. XX"),
            fix: Fix::Informational,
        },
        /// A receipt whose nature cannot be determined: the month cannot be closed.
        ReceiptNeedsDecision = "fop.receipt_needs_decision" => NoticeSpec {
            label: "Надходження потребує класифікації",
            kind: NoticeKind::Error,
            condition: "Рахунок другого боку проводки надходження коштів не має ролі для книги \
                        доходів, і бухгалтер не класифікував надходження",
            norm: PKU_292,
            fix: CLASSIFY,
        },
        /// A receipt taken to the income as «інший дохід» by the kind of the operation.
        IncomeOther = "fop.income_other" => NoticeSpec {
            label: "Надходження включено до доходу як інший дохід",
            kind: NoticeKind::Warning,
            condition: "Вид операції не визначає, чи є надходження доходом, і його включено до \
                        доходу як «інший дохід» без класифікації бухгалтера",
            norm: PKU_292,
            fix: CLASSIFY,
        },
        /// the card sales are income on the date of the crediting, the checks are of
        /// another quarter.
        CardIncomeCreditDate = "fop.card_income_credit_date" => NoticeSpec {
            label: "Дата доходу від оплати карткою — в іншому кварталі, ніж чеки",
            kind: NoticeKind::Warning,
            condition: "За обліковою політикою дохід від продажу з оплатою карткою визнано датою \
                        зарахування коштів від еквайра, а фіскальні чеки цих продажів — іншого \
                        кварталу",
            norm: NoticeNorm::Reading,
            fix: Fix::policy(
                "fop.cardPaymentIncomeDate",
                "Перевірте вибір «Дата доходу від продажу з оплатою карткою» в обліковій політиці (типове — дата фіскального чека)",
            ),
        },
        /// A receipt for an invoice smaller than the invoice: a commission may be withheld.
        NetSettlement = "fop.net_settlement" => NoticeSpec {
            label: "Надходження менше за суму продажу",
            kind: NoticeKind::Warning,
            condition: "Надходження коштів за рахунком на оплату менше за суму рахунку, але не \
                        нульове",
            norm: PKU_292,
            fix: Fix::document_with(
                engine::caps::Cap::MoneyReceipt(engine::cash::HolderKind::Bank).code(),
                "Внесіть у виписку валову суму надходження, а комісію платіжного агента — окремим рядком",
            ),
        },
        /// A refund of an advance received in an earlier period calls for a clarifying declaration.
        RefundPriorPeriod = "fop.refund_prior_period" => NoticeSpec {
            label: "Повернення авансу, отриманого в попередньому періоді",
            kind: NoticeKind::Warning,
            condition: "Покупцю повернуто аванс, отриманий у попередньому звітному періоді: дохід \
                        того періоду зменшується уточнюючою декларацією",
            norm: NoticeNorm::law("ПКУ", "пп. 5 п. 292.11, п. 50.1"),
            fix: Fix::document(
                "fop.declaration",
                "Подайте уточнюючу декларацію за період, у якому отримано аванс",
            ),
        },
        /// The single tax of the month is not accrued: the tax holiday (п. 295.5 ПКУ).
        TaxHolidayMonth = "fop.tax_holiday_month" => NoticeSpec {
            label: "Єдиний податок не нараховано — звільнення на час хвороби чи відпустки",
            kind: NoticeKind::Info,
            condition: "Місяць ФОП групи 1–2 звільнено від сплати єдиного податку документом \
                        «Звільнення від сплати єдиного податку (відпустка, хвороба)»",
            norm: NoticeNorm::law("ПКУ", "п. 295.5"),
            fix: Fix::Informational,
        },
        /// The single tax of the month is not accrued: the mobilization or the month of the
        /// registration.
        SingleTaxExempt = "fop.single_tax_exempt" => NoticeSpec {
            label: "Єдиний податок не нараховано — звільнення",
            kind: NoticeKind::Info,
            condition: "Місяць ФОП групи 1–2 — військова служба під час мобілізації або місяць \
                        державної реєстрації",
            norm: NoticeNorm::law("ПКУ", "п. 294.4; п. 25 підрозд. 10 розд. XX"),
            fix: Fix::Informational,
        },
        /// The single tax of the quarter to pay and the deadlines.
        SingleTaxDue = "fop.single_tax_due" => NoticeSpec {
            label: "Єдиний податок до сплати за квартал",
            kind: NoticeKind::Info,
            condition: "Закрито останній місяць кварталу ФОП групи 3: податок до сплати за \
                        квартал і строки подання декларації та сплати",
            norm: PKU_295,
            fix: Fix::Informational,
        },
        /// The general system: the net income from the beginning of the year and the taxes.
        GeneralDue = "fop.general_due" => NoticeSpec {
            label: "ПДФО і військовий збір ФОП на загальній системі",
            kind: NoticeKind::Info,
            condition: "Закрито місяць ФОП на загальній системі: чистий оподатковуваний дохід з \
                        початку року, ПДФО і військовий збір, строк авансового платежу",
            norm: NoticeNorm::law("ПКУ", "п. 177.5"),
            fix: Fix::Informational,
        },
        /// The ESV for himself of the month is not accrued or partly: an exemption.
        EsvExempt = "fop.esv_exempt" => NoticeSpec {
            label: "ЄСВ за себе не нараховано — звільнення",
            kind: NoticeKind::Info,
            condition: "Місяць ФОП звільнено від ЄСВ за себе (місяць державної реєстрації, \
                        воєнний стан, мобілізація, пенсіонер, роботодавець сплачує ЄСВ) повністю чи \
                        частину днів",
            norm: ESV_LAW,
            fix: Fix::Informational,
        },
        /// General system: without net income there is no ESV for the entrepreneur.
        EsvNoIncome = "fop.esv_no_income" => NoticeSpec {
            label: "ЄСВ за себе не нараховано — чистого доходу немає",
            kind: NoticeKind::Info,
            condition: "ФОП на загальній системі без звільнення від ЄСВ не має чистого доходу \
                        місяця",
            norm: NoticeNorm::law("Закон № 2464-VI", "ст. 7"),
            fix: Fix::Informational,
        },
        /// The ESV for himself of the quarter: the deadline of the payment.
        EsvDue = "fop.esv_due" => NoticeSpec {
            label: "Строк сплати ЄСВ за себе за квартал",
            kind: NoticeKind::Info,
            condition: "Закрито останній місяць кварталу: строк сплати ЄСВ за себе за квартал",
            norm: NoticeNorm::law("Закон № 2464-VI", "ч. 8 ст. 9"),
            fix: Fix::Informational,
        },
        /// «Податковий статус»: the year's income is over the limit of the group being moved to.
        TransitionOverLimit = "fop.transition_over_limit" => NoticeSpec {
            label: "Дохід з початку року перевищує ліміт групи переходу",
            kind: NoticeKind::Warning,
            condition: "Податковий статус переводить ФОП до групи, ліміт доходу якої менший за \
                        дохід з 1 січня до дати переходу",
            norm: NoticeNorm::law("ПКУ", "пп. 298.1.5, п. 291.4"),
            fix: Fix::field(
                "tax_status",
                "group",
                "Оберіть групу, ліміт якої не менший за дохід з початку року, або перевірте дату переходу",
            ),
        },
        /// A receipt brings the income from 1 January over the limit of the group.
        IncomeLimitExceeded = "fop.income_limit_exceeded" => NoticeSpec {
            label: "Дохід з початку року перевищує ліміт групи",
            kind: NoticeKind::Warning,
            condition: "Проведене надходження доходу доводить дохід з 1 січня понад ліміт групи \
                        єдиного податку",
            norm: PKU_LIMIT,
            fix: TAX_STATUS,
        },
        /// A receipt brings the income from 1 January to the share of the limit set by the norm.
        IncomeLimitNear = "fop.income_limit_near" => NoticeSpec {
            label: "Дохід наближається до ліміту групи",
            kind: NoticeKind::Warning,
            condition: "Проведене надходження доходу доводить дохід з 1 січня до частки ліміту \
                        групи, з якої програма попереджає (налаштування «Попереджати про наближення до ліміту доходу, % ліміту»), але не понад ліміт",
            norm: NoticeNorm::law("ПКУ", "п. 291.4"),
            fix: TAX_STATUS,
        },
        /// Group 3: the income of a КВЕД not in the register of the single tax payers.
        KvedOutsideRegister = "fop.kved_outside_register" => NoticeSpec {
            label: "Вид діяльності не зазначено в реєстрі платників єдиного податку",
            kind: NoticeKind::Warning,
            condition: "ФОП групи 3 отримав дохід за видом діяльності, якого немає в податковому \
                        статусі (реєстрі платників єдиного податку)",
            norm: NoticeNorm::law("ПКУ", "пп. 2 п. 293.4, пп. 7 пп. 298.2.3"),
            fix: Fix::document(
                "tax_status",
                "Якщо вид діяльності внесено до реєстру, додайте його в документ «Податковий статус»",
            ),
        },
        /// Setting up a FOP without a taxation system creates no tax status.
        SetupTaxSystemMissing = "fop.setup_tax_system_missing" => NoticeSpec {
            label: "Систему оподаткування ФОП не вказано",
            kind: NoticeKind::Warning,
            condition: "Майстер створює організацію-ФОП без системи оподаткування, тож податковий \
                        статус не створено",
            norm: NoticeNorm::Program {
                reason: "Без податкового статусу програма не нараховує податки ФОП",
            },
            fix: TAX_STATUS,
        },
        /// The setup of group 1–2 without the rate: the maximum of п. 293.2 ПКУ.
        SetupFixedRateDefault = "fop.setup_fixed_rate_default" => NoticeSpec {
            label: "Ставку єдиного податку групи 1–2 взято граничну",
            kind: NoticeKind::Warning,
            condition: "Майстер створює податковий статус групи 1 чи 2 без ставки, тож застосовано \
                        граничну ставку на 1 січня року",
            norm: NoticeNorm::law("ПКУ", "п. 293.2"),
            fix: Fix::field(
                "tax_status",
                "fixedRate",
                "Якщо рішенням місцевої ради встановлено меншу ставку, змініть її в документі «Податковий статус»",
            ),
        },
        /// Setting up a single tax payer through the API without a КВЕД creates no tax status.
        SetupKvedMissing = "fop.setup_kved_missing" => NoticeSpec {
            label: "Податковий статус не створено: не вказано КВЕД",
            kind: NoticeKind::Warning,
            condition: "Організацію платника єдиного податку створено без кроку майстра для ФОП, і КВЕД не вказано",
            norm: NoticeNorm::Program {
                reason: "Без податкового статусу єдиний податок, військовий збір і ЄСВ за себе не нараховуються",
            },
            fix: TAX_STATUS,
        },
        /// Setting up a single tax payer whose books start after 1 January without the opening
        /// data.
        SetupOpeningMissing = "fop.setup_opening_missing" => NoticeSpec {
            label: "Вступні дані єдиного податку не внесено в майстрі",
            kind: NoticeKind::Warning,
            condition: "Облік платника єдиного податку починається не з 1 січня, а майстер не \
                        отримав вступних даних єдиного податку",
            norm: PKU_296,
            fix: OPENING,
        },
        /// The setup filled the ESV of the months before the start with the minimum base.
        SetupEsvMonthsDefault = "fop.setup_esv_months_default" => NoticeSpec {
            label: "ЄСВ за себе до початку обліку записано з мінімальною базою",
            kind: NoticeKind::Warning,
            condition: "Майстер записав у «Вступні дані єдиного податку» місяці ЄСВ за себе до \
                        початку обліку з мінімальною базою кожного місяця",
            norm: NoticeNorm::Reading,
            fix: Fix::field(
                "fop.opening",
                "esvChecked",
                "Якщо база була більшою або діяло звільнення, виправте місяці в документі й позначте «Бази ЄСВ до початку обліку звірено»",
            ),
        },
        /// «Звільнення від сплати єдиного податку»: the illness started after the 20th.
        IllnessAfter20th = "fop.illness_after_20th" => NoticeSpec {
            label: "Хвороба почалась після 20 числа",
            kind: NoticeKind::Warning,
            condition: "Хвороба почалась після 20 числа місяця і закінчилась в іншому місяці",
            norm: NoticeNorm::law("ПКУ", "п. 295.2, 295.5"),
            fix: Fix::field(
                "fop.tax_holiday",
                "illnessFrom",
                "Уточніть у ДПС, за які місяці нараховано авансові внески, і перевірте дати хвороби",
            ),
        },
        /// «Вступні дані єдиного податку» dated not on the first day of the books.
        OpeningNotOnStart = "fop.opening_not_on_start" => NoticeSpec {
            label: "Дата вступних даних — не перший день обліку",
            kind: NoticeKind::Warning,
            condition: "Дата документа «Вступні дані єдиного податку» відрізняється від першого дня \
                        обліку в програмі",
            norm: NoticeNorm::Program {
                reason: "Дохід до першого дня обліку не повинен бути також у документах програми, інакше його враховано двічі",
            },
            fix: Fix::document(
                "fop.opening",
                "Вкажіть датою документа «Вступні дані єдиного податку» перший день обліку в програмі",
            ),
        },
        /// The ESV of the months before the start uses the minimum base and has not been checked.
        OpeningEsvUnchecked = "fop.opening_esv_unchecked" => NoticeSpec {
            label: "ЄСВ за себе до початку обліку не звірено",
            kind: NoticeKind::Warning,
            condition: "У «Вступних даних єдиного податку» є місяць ЄСВ за себе до початку обліку, \
                        як його заповнює програма (без звільнення, з мінімальною базою), а позначку \
                        «Бази ЄСВ до початку обліку звірено» не поставлено",
            norm: NoticeNorm::Reading,
            fix: Fix::field(
                "fop.opening",
                "esvChecked",
                "Звірте бази й звільнення з поданою звітністю чи карткою платника і позначте «Бази ЄСВ до початку обліку звірено»",
            ),
        },
        /// The books of a single tax payer start after 1 January without the opening data.
        OpeningMissing = "fop.opening_missing" => NoticeSpec {
            label: "Вступні дані єдиного податку не внесено",
            kind: NoticeKind::Warning,
            condition: "Облік платника єдиного податку починається не з 1 січня року декларації, а \
                        документа «Вступні дані єдиного податку» за рік немає",
            norm: PKU_296,
            fix: OPENING,
        },
        /// The previous declaration was filed and its period changed since.
        DeclarationPreviousChanged = "fop.declaration_previous_changed" => NoticeSpec {
            label: "Дані попереднього періоду змінилися після подання декларації",
            kind: NoticeKind::Warning,
            condition: "Податок чи військовий збір попереднього звітного періоду за даними обліку \
                        відрізняються від поданої декларації за той період",
            norm: NoticeNorm::law("ПКУ", "п. 50.1, пп. 5 п. 292.11"),
            fix: Fix::document(
                "fop.declaration",
                "Подайте уточнюючу декларацію за попередній період, якщо зміна стосується його доходу",
            ),
        },
        /// The books changed after the declaration was saved.
        DeclarationChangedAfterSave = "fop.declaration_changed_after_save" => NoticeSpec {
            label: "Дані обліку змінилися після запису декларації",
            kind: NoticeKind::Warning,
            condition: "Рядки неподаної декларації, записані в документі, відрізняються від рядків \
                        за поточними даними обліку",
            norm: PKU_296,
            fix: DECLARATION,
        },
        /// The filed declaration and the books differ: the correction.
        DeclarationFiledCorrection = "fop.declaration_filed_correction" => NoticeSpec {
            label: "Подана декларація відрізняється від даних обліку",
            kind: NoticeKind::Warning,
            condition: "Декларацію подано, а дані обліку її періоду змінилися: потрібна уточнююча \
                        декларація",
            norm: NoticeNorm::law("ПКУ", "п. 50.1"),
            fix: Fix::document("fop.declaration", "Оформіть уточнюючу декларацію за цей період"),
        },
        /// The rows of the previous period computed by the books: no filed declaration.
        PreviousComputed = "fop.previous_computed" => NoticeSpec {
            label: "Рядки попереднього періоду розраховано за даними обліку",
            kind: NoticeKind::Warning,
            condition: "Поданої декларації за попередній звітний період у програмі немає, тож \
                        рядки нарахованого за попередній період розраховано за даними обліку",
            norm: PKU_296,
            fix: DECLARATION,
        },
        /// The previous period's rows are split into columns from the books.
        ColumnsSplitAssumed = "fop.columns_split_assumed" => NoticeSpec {
            label: "Нараховане за попередній період розкладено за графами за даними обліку",
            kind: NoticeKind::Warning,
            condition: "Подана декларація юридичної особи зберігає лише суму граф 3 і 4 рядків \
                        попереднього періоду, і програма розклала її за графами за поточними даними",
            norm: PKU_296,
            fix: DECLARATION,
        },
    }
}
