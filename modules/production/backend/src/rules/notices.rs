//! The notice catalogue of the module `production` (the framework is `engine::notice`), registered
//! by [`super::register`]: the diagnostics of the closing steps `production.checks`,
//! `production.level_<N>`, `production.defects` and `production.final_check`.

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

/// НП(С)БО 16: the actual cost of the production and the overhead.
const NPSBO16: NoticeNorm = NoticeNorm::law("НП(С)БО 16 «Витрати»", "п. 11–16");
/// НП(С)БО 16 п. 16: the overhead by the normal capacity.
const NPSBO16_CAPACITY: NoticeNorm = NoticeNorm::law("НП(С)БО 16 «Витрати»", "п. 16");
/// The closing of the production reads the posted documents and the settings of the divisions.
const PROGRAM: NoticeNorm = NoticeNorm::Program {
    reason: "Собівартість продукції калькулює закриття місяця: воно бере лише проведені \
             документи й налаштування виробничих підрозділів",
};
/// What fixes a setting of a division.
const SETUP_FIX: Fix = Fix::document(
    "production.division_setup",
    "Змініть налаштування підрозділу документом «Налаштування виробничого підрозділу» і перезакрийте місяць",
);
/// The fix for the liabilities of a defect: the flag of the act.
const CONDITIONAL_FIX: Fix = Fix::field(
    "production.defect_act",
    "conditionalSupply",
    "Поставте позначку «Нараховувати ПЗ з ПДВ», якщо підстав для зняття немає",
);
/// What fixes a defect without its valuation.
const DEFECT_FIX: Fix = Fix::document(
    "production.planned_cost_setting",
    "Задайте планову собівартість продукту і перепроведіть акт про брак, або проведіть звіт виробництва чи інвентаризацію НЗВ за місяць",
);

engine::notices! {
    /// The notices of the module `production`.
    pub enum ProductionNotice {
        /// A production document of the month is a draft: the closing is refused.
        Drafts = "production.drafts" => NoticeSpec {
            label: "Виробничий документ місяця не проведено",
            kind: NoticeKind::Error,
            condition: "Виробничий документ з датою в місяці закриття збережено, але не проведено \
                        і не позначено на вилучення",
            norm: PROGRAM,
            fix: Fix::method("doc.post", "Проведіть документ або позначте його на вилучення"),
        },
        /// Costs of the month without a division.
        NoDivision = "production.no_division" => NoticeSpec {
            label: "Витрати без підрозділу",
            kind: NoticeKind::Warning,
            condition: "Витрати місяця на рахунках виробництва не мають підрозділу, а типового \
                        підрозділу в обліковій політиці немає: їх закрито як окремий підрозділ",
            norm: PROGRAM,
            fix: Fix::policy(
                "production.defaultDivision",
                "Вкажіть підрозділ у працівника, ОЗ або документі, або типовий підрозділ в обліковій політиці",
            ),
        },
        /// Costs of the month without a division, attributed to the default division of the policy.
        NoDivisionDefault = "production.no_division_default" => NoticeSpec {
            label: "Витрати без підрозділу віднесено на типовий підрозділ",
            kind: NoticeKind::Info,
            condition: "Витрати місяця на рахунках виробництва не мають підрозділу, а в обліковій \
                        політиці задано типовий підрозділ: їх віднесено на нього",
            norm: PROGRAM,
            fix: Fix::Informational,
        },
        /// The output of a product without a planned cost.
        PlannedMissing = "production.planned_missing" => NoticeSpec {
            label: "Випуск без планової собівартості",
            kind: NoticeKind::Info,
            condition: "Звіт виробництва місяця випускає продукт, для якого на дату випуску немає \
                        планової собівартості: до закриття випуск оцінено нулем",
            norm: NPSBO16,
            fix: Fix::document(
                "production.planned_cost_setting",
                "Задайте планову собівартість продукту, якщо випуск має оцінюватися до закриття місяця",
            ),
        },
        /// A defect act of a product without a planned cost.
        DefectAtActual = "production.defect_at_actual" => NoticeSpec {
            label: "Брак без планової собівартості оцінить закриття",
            kind: NoticeKind::Info,
            condition: "Акт про брак місяця має продукт без планової собівартості",
            norm: NPSBO16,
            fix: Fix::Informational,
        },
        /// A division consumes a semi of its own output.
        SelfConsumption = "production.self_consumption" => NoticeSpec {
            label: "Підрозділ споживає власний напівфабрикат",
            kind: NoticeKind::Info,
            condition: "Підрозділ у місяці споживає напівфабрикат власного випуску",
            norm: NPSBO16,
            fix: Fix::Informational,
        },
        /// A division receives a semi or a service from a division not closed before it.
        LevelOrder = "production.level_order" => NoticeSpec {
            label: "Порядок закриття підрозділів порушено",
            kind: NoticeKind::Error,
            condition: "Підрозділ отримує напівфабрикат чи послугу від підрозділу, рівень закриття \
                        якого не менший за його власний",
            norm: PROGRAM,
            fix: SETUP_FIX,
        },
        /// The WIP valuation method needs a count, but the month has none.
        WipCountMissing = "production.wip_count_missing" => NoticeSpec {
            label: "Немає інвентаризації незавершеного виробництва",
            kind: NoticeKind::Warning,
            condition: "Метод оцінки НЗВ підрозділу потребує інвентаризації, а інвентаризації НЗВ \
                        за місяць немає",
            norm: NPSBO16,
            fix: Fix::document(
                "production.wip_count",
                "Проведіть «Інвентаризацію незавершеного виробництва» на кінець місяця і перезакрийте місяць",
            ),
        },
        /// Costs of a product without its output.
        CostsWithoutOutput = "production.costs_without_output" => NoticeSpec {
            label: "Витрати на продукт без випуску",
            kind: NoticeKind::Info,
            condition: "На продукт підрозділу є витрати місяця, а випуску продукту в місяці немає",
            norm: NPSBO16,
            fix: Fix::Informational,
        },
        /// Overhead of a division that has no products and no direct costs.
        OverheadWithoutDivisionProducts = "production.overhead_without_division_products" => NoticeSpec {
            label: "Загальновиробничі витрати без продукції підрозділу",
            kind: NoticeKind::Warning,
            condition: "Підрозділ має загальновиробничі витрати місяця, а продукції і прямих витрат \
                        на продукти немає",
            norm: NPSBO16,
            fix: Fix::document(
                "production.output",
                "Якщо виробництво було, проведіть звіти виробництва та вимоги з продуктами і перезакрийте місяць",
            ),
        },
        /// The costs of a defect without a defect act are written off as above the norm.
        DefectWithoutAct = "production.defect_without_act" => NoticeSpec {
            label: "Витрати на брак без акта про брак",
            kind: NoticeKind::Warning,
            condition: "На рахунку 24 є витрати на брак продукту, а акта про брак у місяці немає",
            norm: NPSBO16,
            fix: Fix::document(
                "production.defect_act",
                "Складіть «Акт про брак» з ознакою «У межах норм», якщо втрати технологічні, і перезакрийте місяць",
            ),
        },
        /// Recoveries for a defect exceed its cost.
        DefectNegative = "production.defect_negative" => NoticeSpec {
            label: "Утримання, претензії й відходи більші за вартість браку",
            kind: NoticeKind::Error,
            condition: "Утримання з винних, претензії й відходи за браком продукту (на рахунку 24 \
                        чи за актом про брак) більші за вартість браку",
            norm: NPSBO16,
            fix: Fix::document(
                "production.defect_act",
                "Перевірте суми утримань з винних осіб, претензій і оцінку відходів в актах про брак",
            ),
        },
        /// A product with no output in the month: its costs stay in the WIP.
        WipNoOutput = "production.wip_no_output" => NoticeSpec {
            label: "Витрати залишено в незавершеному виробництві",
            kind: NoticeKind::Info,
            condition: "Продукт підрозділу в місяці не випускали, а витрати на нього є",
            norm: NPSBO16,
            fix: Fix::Informational,
        },
        /// The WIP valuation exceeds the costs of the product.
        WipExceedsCosts = "production.wip_exceeds_costs" => NoticeSpec {
            label: "Оцінка незавершеного виробництва більша за витрати",
            kind: NoticeKind::Warning,
            condition: "Оцінка НЗВ продукту за статтями більша за витрати місяця на продукт: НЗВ \
                        обмежено сумою витрат",
            norm: NPSBO16,
            fix: Fix::document(
                "production.wip_count",
                "Перевірте кількість і ступінь готовності в інвентаризації НЗВ та планову калькуляцію",
            ),
        },
        /// A negative actual cost of a product.
        NegativeActualCost = "production.negative_actual_cost" => NoticeSpec {
            label: "Фактична собівартість продукту від'ємна",
            kind: NoticeKind::Error,
            condition: "Зворотні відходи, супутня продукція і брак, списані з рахунку 23 за \
                        продуктом, більші за його витрати місяця",
            norm: NPSBO16,
            fix: Fix::document(
                "production.output",
                "Перевірте ціну відходів і вартість супутньої продукції у звітах виробництва, акти про брак, а також вимоги й нарахування",
            ),
        },
        /// A defect found at the warehouse within the norms in the cost of the output.
        DefectWarehouseInCost = "production.defect_warehouse_in_cost" => NoticeSpec {
            label: "Втрати від браку зі складу включено до собівартості випуску",
            kind: NoticeKind::Info,
            condition: "Брак продукту, виявлений на складі, у межах норм, а підрозділ у місяці \
                        випускав продукт",
            norm: NPSBO16,
            fix: Fix::Informational,
        },
        /// A defect is not valued: the product has no output in the month.
        DefectNoOutput = "production.defect_no_output" => NoticeSpec {
            label: "Брак не оцінено — немає випуску продукту",
            kind: NoticeKind::Warning,
            condition: "Брак продукту без планової собівартості, а у місяці немає випуску продукту, \
                        тож фактичну собівартість одиниці не визначити",
            norm: NPSBO16,
            fix: DEFECT_FIX,
        },
        /// A defect valued at the actual cost of a unit.
        DefectValuedAtActual = "production.defect_valued_at_actual" => NoticeSpec {
            label: "Брак оцінено за фактичною собівартістю одиниці",
            kind: NoticeKind::Info,
            condition: "Брак продукту без планової собівартості оцінено закриттям за фактичною \
                        собівартістю одиниці випуску місяця",
            norm: NPSBO16,
            fix: Fix::Informational,
        },
        /// Direct costs without a product stay in the WIP.
        DirectUnassignedWip = "production.direct_unassigned_wip" => NoticeSpec {
            label: "Прямі витрати без продукту залишено в незавершеному виробництві",
            kind: NoticeKind::Warning,
            condition: "Підрозділ має прямі витрати без продукту, а в місяці немає випуску і \
                        витрат на конкретні продукти — бази розподілу",
            norm: NPSBO16,
            fix: Fix::document(
                "production.material_issue",
                "Вкажіть продукт у вимогах і нарахуваннях або проведіть звіт виробництва",
            ),
        },
        /// Overhead with no allocation base goes to the cost of sales.
        OverheadBaseZero = "production.overhead_base_zero" => NoticeSpec {
            label: "Загальновиробничі витрати без бази розподілу",
            kind: NoticeKind::Warning,
            condition: "Підрозділ у місяці не випускав продукції і не мав прямих витрат на продукти \
                        — база розподілу загальновиробничих витрат дорівнює нулю",
            norm: NPSBO16_CAPACITY,
            fix: Fix::document(
                "production.output",
                "Якщо виробництво було, проведіть звіти виробництва та вимоги з продуктами і перезакрийте місяць",
            ),
        },
        /// The normal capacity of a division is not set.
        NormalCapacityMissing = "production.normal_capacity_missing" => NoticeSpec {
            label: "Нормальну потужність підрозділу не задано",
            kind: NoticeKind::Warning,
            condition: "Підрозділ має постійні загальновиробничі витрати, а нормальну потужність \
                        не задано: їх розподілено повністю",
            norm: NPSBO16_CAPACITY,
            fix: SETUP_FIX,
        },
        /// The actual capacity counted in pieces of different products.
        CapacityMixedProducts = "production.capacity_mixed_products" => NoticeSpec {
            label: "Потужність пораховано в штуках різних виробів",
            kind: NoticeKind::Info,
            condition: "Вимірник потужності підрозділу — кількість випуску, а в місяці випущено \
                        кілька різних виробів",
            norm: NPSBO16_CAPACITY,
            fix: SETUP_FIX,
        },
        /// The month's overhead has been allocated.
        OverheadAllocated = "production.overhead_allocated" => NoticeSpec {
            label: "Загальновиробничі витрати розподілено",
            kind: NoticeKind::Info,
            condition: "Закриття підрозділу розподілило загальновиробничі витрати місяця",
            norm: NPSBO16_CAPACITY,
            fix: Fix::Informational,
        },
        /// The closing checks found nothing to report.
        Ready = "production.production_ready" => NoticeSpec {
            label: "Виробничі документи місяця перевірено",
            kind: NoticeKind::Info,
            condition: "Перевірка виробничих документів місяця перед калькуляцією не знайшла \
                        зауважень",
            norm: PROGRAM,
            fix: Fix::Informational,
        },
        /// The final check of the production closed 91 and 24.
        Closed = "production.production_closed" => NoticeSpec {
            label: "Рахунки 91 і 24 закрито",
            kind: NoticeKind::Info,
            condition: "Підсумкова перевірка закриття виробництва: рахунки 91 і 24 закрито, \
                        правила цілісності виробництва місяця не порушено",
            norm: NPSBO16,
            fix: Fix::Informational,
        },
        /// The overhead allocation base is zero, so the output quantity is used instead.
        OverheadBaseFallback = "production.overhead_base_fallback" => NoticeSpec {
            label: "ЗВВ розподілено пропорційно кількості випуску",
            kind: NoticeKind::Info,
            condition: "База розподілу загальновиробничих витрат підрозділу (не кількість випуску) \
                        у місяці дорівнює нулю, а випуск є",
            norm: NoticeNorm::law("НП(С)БО 16 «Витрати»", "п. 15, 16"),
            fix: SETUP_FIX,
        },
        /// The normative rate without the normative fixed overhead or the normal capacity.
        OverheadNormMissing = "production.overhead_norm_missing" => NoticeSpec {
            label: "Немає нормативу для розподілу постійних ЗВВ",
            kind: NoticeKind::Warning,
            condition: "Облікова політика розподіляє постійні ЗВВ за нормативною ставкою, а в \
                        налаштуваннях підрозділу немає нормативних постійних ЗВВ або нормальної \
                        потужності: застосовано коефіцієнт потужності",
            norm: NPSBO16_CAPACITY,
            fix: Fix::field(
                "production.division_setup",
                "fixedOverheadNorm",
                "Задайте нормативні постійні ЗВВ і нормальну потужність підрозділу",
            ),
        },
        /// The WIP counted by the planned cost without a planned cost.
        WipPlanMissing = "production.wip_plan_missing" => NoticeSpec {
            label: "НЗВ не оцінено — немає планової собівартості",
            kind: NoticeKind::Warning,
            condition: "Підрозділ оцінює незавершене виробництво за плановою собівартістю, а для \
                        продукту з інвентаризації НЗВ немає планової собівартості на дату опису",
            norm: NPSBO16,
            fix: Fix::document(
                "production.planned_cost_setting",
                "Задайте планову собівартість продукту або змініть метод оцінки НЗВ підрозділу",
            ),
        },
        /// The losses of a defect from the warehouse stay in the WIP: the product has no output.
        DefectWarehouseWip = "production.defect_warehouse_wip" => NoticeSpec {
            label: "Втрати від браку залишено в незавершеному виробництві",
            kind: NoticeKind::Info,
            condition: "Брак, виявлений на складі: у місяці підрозділ не випускав продукту, тож \
                        втрати в межах норм лишаються в незавершеному виробництві до випуску",
            norm: NPSBO16,
            fix: Fix::Informational,
        },
        /// A final defect valued at the actual cost with no actual costs.
        DefectNoCosts = "production.defect_no_costs" => NoticeSpec {
            label: "Брак оцінено нулем — немає фактичних витрат",
            kind: NoticeKind::Warning,
            condition: "Остаточний брак без планової собівартості оцінюється за фактичною \
                        собівартістю місяця, а фактичних витрат на продукт у місяці немає",
            norm: NPSBO16,
            fix: DEFECT_FIX,
        },
        /// «Звіт виробництва»: the specification of a product names another division.
        BomOtherDivision = "production.bom_other_division" => NoticeSpec {
            label: "Специфікацію передбачено для іншого підрозділу",
            kind: NoticeKind::Warning,
            condition: "Рядок випуску має специфікацію, підрозділ виготовлення якої не той, що в \
                        звіті виробництва",
            norm: NoticeNorm::Program {
                reason: "Списання матеріалів за специфікацією й собівартість випуску рахуються за \
                         підрозділом звіту: специфікація іншого цеху може дати не ті матеріали",
            },
            fix: Fix::field(
                "production.output",
                "division",
                "Перевірте підрозділ звіту або оберіть специфікацію цього підрозділу",
            ),
        },
        /// «Налаштування виробничого підрозділу» without the normal capacity.
        SetupCapacityMissing = "production.setup_normal_capacity_missing" => NoticeSpec {
            label: "У налаштуваннях підрозділу не задано нормальну потужність",
            kind: NoticeKind::Warning,
            condition: "Налаштування виробничого підрозділу без нормальної потужності (порожня \
                        або нульова)",
            norm: NPSBO16_CAPACITY,
            fix: Fix::field(
                "production.division_setup",
                "normalCapacity",
                "Задайте нормальну потужність підрозділу",
            ),
        },
        /// «Налаштування виробничого підрозділу» without the normative fixed overhead.
        SetupOverheadNormMissing = "production.setup_fixed_overhead_norm_missing" => NoticeSpec {
            label: "Не задано нормативні постійні ЗВВ",
            kind: NoticeKind::Warning,
            condition: "Облікова політика розподіляє постійні ЗВВ за нормативною ставкою, а в \
                        налаштуваннях підрозділу нормативних постійних ЗВВ на місяць немає",
            norm: NPSBO16_CAPACITY,
            fix: Fix::field(
                "production.division_setup",
                "fixedOverheadNorm",
                "Задайте нормативні постійні ЗВВ на місяць",
            ),
        },
        /// «Акт про брак»: a final defect above the norms without the liabilities.
        DefectAboveNormNoVat = "production.defect_above_norm_no_vat" => NoticeSpec {
            label: "Брак понад норми без податкових зобов'язань",
            kind: NoticeKind::Warning,
            condition: "Остаточний брак цеху понад норми в платника ПДВ, а позначку «Нараховувати \
                        ПЗ з ПДВ» знято",
            norm: NoticeNorm::Reading,
            fix: CONDITIONAL_FIX,
        },
        /// «Акт про брак»: a product returned by the customer as a defect without the liabilities.
        DefectCustomerNoVat = "production.defect_customer_return_no_vat" => NoticeSpec {
            label: "Брак, повернутий покупцем, без податкових зобов'язань",
            kind: NoticeKind::Warning,
            condition: "Акт про брак продукції, повернутої покупцем, у платника ПДВ, а позначку \
                        «Нараховувати ПЗ з ПДВ» знято",
            norm: NoticeNorm::law("ПКУ", "пп. «г» п. 198.5"),
            fix: CONDITIONAL_FIX,
        },
        /// «Акт про брак»: the liabilities of a defect without the planned cost of the product.
        DefectVatNoPlanned = "production.defect_vat_no_planned_cost" => NoticeSpec {
            label: "ПЗ з браку не нараховано — немає планової собівартості",
            kind: NoticeKind::Warning,
            condition: "Акт про брак з позначкою «Нараховувати ПЗ з ПДВ», а продукт не має \
                        планової собівартості на дату акта",
            norm: NoticeNorm::law("ПКУ", "п. 189.1, 198.5"),
            fix: Fix::document(
                "production.planned_cost_setting",
                "Задайте планову собівартість продукту документом «Встановлення планової собівартості» і перепроведіть акт",
            ),
        },
        /// «Накладна-вимога»: a material lost above the norms, for a VAT payer.
        AboveNormMaterialVat = "production.above_norm_material_vat" => NoticeSpec {
            label: "Матеріал втрачено понад норму — перевірте ПЗ з ПДВ",
            kind: NoticeKind::Warning,
            condition: "Рядок накладної-вимоги платника ПДВ має позначку «понад норму» з причиною \
                        «Брак», «Псування» чи «Аварія»",
            norm: NoticeNorm::law("ПКУ", "п. 189.1, пп. «г» п. 198.5"),
            fix: Fix::field(
                "production.material_issue",
                "materials.aboveNormReason",
                "Якщо матеріал придбано з податковим кредитом і його втрата — не господарська діяльність, нарахуйте ПЗ зведеною податковою накладною типу 13",
            ),
        },
        /// «Інвентаризація НЗВ» dated before the end of the month.
        WipCountEarly = "production.wip_count_early_date" => NoticeSpec {
            label: "Інвентаризацію НЗВ складено не на кінець місяця",
            kind: NoticeKind::Warning,
            condition: "Дата інвентаризації незавершеного виробництва — раніше 25 числа місяця",
            norm: NoticeNorm::Program {
                reason: "Закриття бере останній опис підрозділу в місяці, а витрати після дати \
                         опису його не змінюють: опис середини місяця не відповідає НЗВ на кінець",
            },
            fix: Fix::document(
                "production.wip_count",
                "Складіть інвентаризацію НЗВ на кінець місяця",
            ),
        },
        /// «Інвентаризація НЗВ»: a shortage without the liabilities flag.
        WipShortageNoVat = "production.wip_shortage_no_vat" => NoticeSpec {
            label: "Нестача НЗВ без податкових зобов'язань",
            kind: NoticeKind::Warning,
            condition: "Інвентаризація НЗВ платника ПДВ має нестачу, а позначку «Нараховувати ПЗ \
                        з ПДВ на нестачу» знято",
            norm: NoticeNorm::Reading,
            fix: Fix::field(
                "production.wip_count",
                "conditionalSupply",
                "Поставте позначку «Нараховувати ПЗ з ПДВ на нестачу», якщо причину нестачі не підтверджено документами",
            ),
        },
        /// The policy: the default division is an auxiliary one.
        DefaultDivisionAuxiliary = "production.default_division_auxiliary" => NoticeSpec {
            label: "Типовий підрозділ — допоміжний",
            kind: NoticeKind::Warning,
            condition: "Типовий підрозділ облікової політики виробництва — допоміжний підрозділ",
            norm: NoticeNorm::Program {
                reason: "Проводки без підрозділу — витрати основного виробництва: віднесені на \
                         допоміжний підрозділ, вони стануть витратами допоміжного виробництва",
            },
            fix: Fix::policy(
                "production.defaultDivision",
                "Оберіть основний підрозділ типовим",
            ),
        },
    }
}
