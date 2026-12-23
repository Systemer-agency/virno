//! Notices of the payroll tax returns to the ДПС (`payroll.*`): the remarks of a form package
//! (`Filled::notice`) for J0500110 / J0500111 of a legal entity and F0500111 of an
//! entrepreneur-employer. They cover the main part, Д5 (what to fix in the source data), the
//! corrective states («Звітний новий», «Уточнюючий») and 4ДФ (income outside the payroll, the paid
//! and transferred columns). The report «Податки із зарплати» shows the same 4ДФ and Д5 notices
//! under the same codes.

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

/// The action for Д5 remarks: the person's row in the source data.
const D5_NORM: NoticeNorm = NoticeNorm::law("Порядок № 4", "розд. II, підрозд. 2, п. 5");
/// The corrective states of the return.
const CORRECTIVE_NORM: NoticeNorm = NoticeNorm::law("Порядок № 4", "розд. II, підрозд. 3");

engine::notices! {
    /// The notices of the payroll returns.
    pub enum PayrollFormNotice {
        /// The code КАТОТТГ of the organization is not of the level the ДПС expects.
        KatottgLevel = "payroll.katottg_level" => NoticeSpec {
            label: "Рівень коду КАТОТТГ організації не той, якого чекає ДПС",
            kind: NoticeKind::Warning,
            condition: "Код за КАТОТТГ у картці організації — не код населеного пункту (для Києва й \
                        Кривого Рогу — не код району міста)",
            norm: NoticeNorm::Program {
                reason: "Рівня коду форма (наказ № 4) не визначає — це позиція ДПС (ЗІР, категорія 103.25, № 44733), не норма: код іде в рядок 032 і в додатки 4ДФ",
            },
            fix: Fix::field("organization", "katottg", "Змініть код за КАТОТТГ у картці організації"),
        },
        /// Д1 rows carry only days because the month's payroll is not posted.
        TaxReturnPayrollMissing = "payroll.tax_return_payroll_missing" => NoticeSpec {
            label: "Розрахунок без нарахування зарплати за місяць",
            kind: NoticeKind::Warning,
            condition: "За місяць не проведено нарахування зарплати, а в Д1 є рядки лише з днями у \
                        трудових відносинах, без сум",
            norm: NoticeNorm::Program {
                reason: "Рядки без сум законні (мобілізований, відпустка без збереження), але так само виглядає й пропущене нарахування",
            },
            fix: Fix::document("payroll.accrual", "Якщо нарахування пропущено, проведіть його й сформуйте розрахунок знову"),
        },
        /// No accruals of the period: the return is empty.
        TaxReturnNoAccruals = "payroll.tax_return_no_accruals" => NoticeSpec {
            label: "За період немає проведених нарахувань",
            kind: NoticeKind::Warning,
            condition: "За звітний період немає проведених нарахувань: у Д1, 4ДФ і Д5 розрахунку \
                        немає рядків",
            norm: NoticeNorm::law("Порядок № 4", "розд. I п. 7"),
            fix: Fix::document("payroll.accrual", "Перевірте, чи проведено нарахування зарплати за період"),
        },
        /// Д5: the event's position is unknown, so графи 13–15 are empty.
        D5PositionMissing = "payroll.d5_position_missing" => NoticeSpec {
            label: "Д5: не вказано посаду",
            kind: NoticeKind::Warning,
            condition: "Подія Д5 (прийняття, переведення, звільнення) працівника без посади в \
                        картці чи документі",
            norm: D5_NORM,
            fix: Fix::catalog("employee", "Вкажіть посаду в картці працівника або в кадровому документі події"),
        },
        /// Д5: the position has no Classifier of Professions code, or one in another format, so
        /// графа 14 is empty.
        D5ProfessionCodeMissing = "payroll.d5_profession_code_missing" => NoticeSpec {
            label: "Д5: немає коду професії за класифікатором",
            kind: NoticeKind::Warning,
            condition: "У посади події Д5 і в її професії немає коду за Класифікатором професій \
                        ДК 003:2010 або код не має формату XXXX чи XXXX.X",
            norm: D5_NORM,
            fix: Fix::field("position", "classifierCode", "Заповніть код за Класифікатором професій у картці посади"),
        },
        /// Д5: a dismissal without the legal article, so графа 17 is empty.
        D5DismissalGroundMissing = "payroll.d5_dismissal_ground_missing" => NoticeSpec {
            label: "Д5: не вказано статтю звільнення",
            kind: NoticeKind::Warning,
            condition: "Звільнення місяця записано без наказу або в наказі не вибрано підстави \
                        й не заповнено причини",
            norm: D5_NORM,
            fix: Fix::field("hr.dismissal", "basisCode", "Оберіть підставу звільнення в наказі про звільнення"),
        },
        /// Д5: if a person's relationship in one category ends and one in the other starts the next
        /// day, it is shown as a transfer.
        D5TransferBetweenPlaces = "payroll.d5_transfer_between_places" => NoticeSpec {
            label: "Д5: закінчення й початок відносин показано як переведення",
            kind: NoticeKind::Info,
            condition: "Трудові відносини особи за категорією 1 (2) закінчено, а наступного дня \
                        почато за категорією 2 (1)",
            norm: NoticeNorm::Reading,
            fix: Fix::Informational,
        },
        /// Д5: a transfer to the main place of work while the person already has another one.
        D5MainPlaceTaken = "payroll.d5_main_place_taken" => NoticeSpec {
            label: "Д5: переведення на основне місце за наявності іншого основного",
            kind: NoticeKind::Warning,
            condition: "Особу переведено із сумісництва на основне місце роботи, а в неї є \
                        незакінчені трудові відносини за категорією 1 в іншому записі працівника",
            norm: D5_NORM,
            fix: Fix::document("hr.dismissal", "Звільніть особу з іншого основного місця роботи або оформіть прийняття за сумісництвом"),
        },
        /// Д5: the person has no РНОКПП (графа 08 is required).
        D5RnokppMissing = "payroll.d5_rnokpp_missing" => NoticeSpec {
            label: "Д5: не вказано РНОКПП",
            kind: NoticeKind::Warning,
            condition: "У Д5 є рядок особи, у якої в картці фізичної особи й працівника немає \
                        РНОКПП чи серії й номера паспорта",
            norm: D5_NORM,
            fix: Fix::catalog("person", "Заповніть РНОКПП (або серію й номер паспорта) у картці фізичної особи"),
        },
        /// Д5 of a corrective return is not filed when its rows match the filed ones.
        CorrectiveD5Unchanged = "payroll.corrective_d5_unchanged" => NoticeSpec {
            label: "Д5 коригувального розрахунку не подається",
            kind: NoticeKind::Info,
            condition: "Розрахунок «Звітний новий» чи «Уточнюючий», а рядки Д5 періоду збігаються \
                        з поданими раніше",
            norm: CORRECTIVE_NORM,
            fix: Fix::Informational,
        },
        /// A corrective return for a period with nothing filed in the journal includes all rows.
        CorrectiveNothingFiled = "payroll.corrective_nothing_filed" => NoticeSpec {
            label: "Коригувальний розрахунок без поданого",
            kind: NoticeKind::Warning,
            condition: "Розрахунок «Звітний новий» чи «Уточнюючий» за період, за який у журналі \
                        подань немає поданого розрахунку",
            norm: CORRECTIVE_NORM,
            fix: Fix::method("regforms.export", "Якщо розрахунок за період подано не з програми, складіть рядки на виключення й на введення за ним самі або вивантажте «Звітний»"),
        },
        /// A corrective return whose Д1 and 4ДФ match the filed ones does not file the annexes.
        CorrectiveAnnexesUnchanged = "payroll.corrective_annexes_unchanged" => NoticeSpec {
            label: "Додатки Д1 і 4ДФ коригувального розрахунку не подаються",
            kind: NoticeKind::Info,
            condition: "Розрахунок «Звітний новий» чи «Уточнюючий», а рядки Д1 і 4ДФ збігаються з \
                        поданими раніше",
            norm: CORRECTIVE_NORM,
            fix: Fix::Informational,
        },
        /// A corrective return holds only the rows that correct the filed ones.
        CorrectiveRowsOnly = "payroll.corrective_rows_only" => NoticeSpec {
            label: "Коригувальний розрахунок містить лише рядки уточнення",
            kind: NoticeKind::Info,
            condition: "Розрахунок «Звітний новий» чи «Уточнюючий», а рядки Д1 чи 4ДФ відрізняються \
                        від поданих раніше",
            norm: CORRECTIVE_NORM,
            fix: Fix::Informational,
        },
        /// «Уточнюючий»: both the details and the sums of a person in Д1 changed.
        CorrectiveRequisitesAndSums = "payroll.corrective_requisites_and_sums" => NoticeSpec {
            label: "У «Уточнюючому» змінено і реквізити, і суми",
            kind: NoticeKind::Warning,
            condition: "Розрахунок «Уточнюючий», а в рядку Д1 особи змінилися і реквізити, і суми \
                        порівняно з поданим",
            norm: CORRECTIVE_NORM,
            fix: Fix::method("regforms.export", "Подайте цей «Уточнюючий» з виправленими реквізитами, а суми уточніть наступним «Уточнюючим», коли цей приймуть"),
        },
        /// 4ДФ, ознака 157: a ФОП paid without taxes withheld and without the copy of his
        /// registration (п. 177.8 ПКУ).
        DfFopRegistrationUnconfirmed = "payroll.df_fop_registration_unconfirmed" => NoticeSpec {
            label: "4ДФ: ФОП без копії документа про державну реєстрацію",
            kind: NoticeKind::Warning,
            condition: "ФОП-постачальникові в місяці нараховано чи виплачено дохід без утримання \
                        ПДФО, а в картці контрагента немає номера й дати витягу з ЄДР, чинного на \
                        кінець місяця",
            norm: NoticeNorm::verified("ПКУ", "п. 177.8"),
            fix: Fix::field("counterparty", "fopRegistry", "Внесіть номер і дату витягу з ЄДР у картку контрагента або утримайте податки"),
        },
        /// 4ДФ: the row of an individual without a valid РНОКПП cannot be filed (графа 2).
        DfRnokppMissing = "payroll.df_rnokpp_missing" => NoticeSpec {
            label: "4ДФ: фізична особа без РНОКПП",
            kind: NoticeKind::Error,
            condition: "Фізичній особі — ФОП-постачальнику чи учаснику — у місяці нараховано чи \
                        виплачено дохід, а в її картці немає РНОКПП, що проходить перевірку \
                        контрольної цифри",
            norm: NoticeNorm::law("Порядок № 4", "розд. II, підрозд. 2, п. 4 (графа 2)"),
            fix: Fix::field("counterparty", "edrpou", "Заповніть РНОКПП у картці контрагента й сформуйте розрахунок знову"),
        },
        /// The salary of an opening balance of 661 paid without an accrual document of the
        /// program: its income before the taxes is not known.
        OpeningWagesPaid = "payroll.opening_wages_paid" => NoticeSpec {
            label: "Виплата зарплати за вступними залишками",
            kind: NoticeKind::Warning,
            condition: "У місяці виплачено зарплату за вступним залишком рахунку 661, без \
                        документа нарахування в програмі",
            norm: NoticeNorm::law("Порядок № 4", "розд. II, підрозд. 2, п. 4"),
            fix: Fix::report("payroll.tax_report", "Доповніть графи 3, 4, 5 4ДФ і середню за виплатами даними попередньої облікової програми"),
        },
        /// 4ДФ: a payment over the sum due by the accruals: the rest is tied to no accrual.
        DfPaymentUnlinked = "payroll.df_payment_unlinked" => NoticeSpec {
            label: "4ДФ: виплата понад нараховане",
            kind: NoticeKind::Warning,
            condition: "Виплата працівникові за місяць більша за суму до виплати за \
                        нарахуваннями місяця",
            norm: NoticeNorm::law("КЗпП", "ст. 127"),
            fix: Fix::document("payroll.salary_payment", "Перевірте суму виплати або проведіть нарахування"),
        },
        /// 4ДФ: a fee paid with taxes withheld, but the person has no act.
        DfFeeWithoutAct = "payroll.df_fee_without_act" => NoticeSpec {
            label: "4ДФ: винагороду виплачено без акта",
            kind: NoticeKind::Warning,
            condition: "Особі виплачено винагороду з утриманням ПДФО й військового збору, а \
                        акта, складеного з цією особою, немає і виплату не зараховано в її акт",
            norm: NoticeNorm::law("ПКУ", "пп. 168.1.2"),
            fix: Fix::document("payroll.gph_act", "Оформіть винагороду актом або введіть виплату виконавцю акта"),
        },
        /// 4ДФ, графи 4, 5: the tax transferred to the budget differs from the withheld.
        DfTaxTransferMismatch = "payroll.df_tax_transfer_mismatch" => NoticeSpec {
            label: "4ДФ: перераховане до бюджету не дорівнює утриманому",
            kind: NoticeKind::Warning,
            condition: "ПДФО чи військовий збір, перераховані до бюджету за місяць (рахунки 641, \
                        642), більші чи менші за утримані з виплаченого доходу й нараховані до \
                        сплати",
            norm: NoticeNorm::law("Порядок № 4", "розд. II, підрозд. 2, п. 4 (графи 4, 5)"),
            fix: Fix::document_with(
                engine::caps::Cap::MoneyPayment(engine::cash::HolderKind::Bank).code(),
                "Перерахуйте податок до бюджету, поверніть чи зарахуйте переплату, або введіть платіж, якщо його сплачено",
            ),
        },
        /// 4ДФ графа 4а of a month of Дія Сіті that does not comply: the program shows the
        /// surcharge, the ДПС the 5 % only.
        DfDiiaSurchargeColumn4a = "payroll.df_diia_surcharge_column_4a" => NoticeSpec {
            label: "4ДФ: донарахування ПДФО Дія Сіті в графі 4а",
            kind: NoticeKind::Info,
            condition: "Місяць невідповідності резидента Дія Сіті вимогам п. 2, 3 ч. 1 ст. 5 \
                        Закону № 1667-IX, у 4ДФ є донарахування ПДФО за рахунок резидента",
            norm: NoticeNorm::Reading,
            fix: Fix::Informational,
        },
    }
}
