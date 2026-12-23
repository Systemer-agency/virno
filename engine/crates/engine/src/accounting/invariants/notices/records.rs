//! The notice catalog of the documents, cards and setup wizard of the accounting core (the
//! framework is [`crate::notice`]). The codes are `engine.<name>`.

use crate::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

crate::notices! {
    /// The notices of the documents, the cards and the setup wizard of the accounting core.
    pub enum EngineRecordNotice {
        /// «Обороти до початку обліку»: the income less the expenses is the result of the months
        /// before the start, which is held in the opening balance of 79; a difference means that
        /// the turnovers or the opening balance are incomplete.
        PreStartResultMismatch = "engine.pre_start_result_mismatch" => NoticeSpec {
            label: "Результат оборотів до початку обліку не збігається із сальдо рахунку 79",
            kind: NoticeKind::Warning,
            condition: "Вступне сальдо рахунку 79 не нульове й не дорівнює доходам мінус витрати \
                        документа «Обороти до початку обліку»",
            norm: NoticeNorm::Program {
                reason: "Результат місяців до початку обліку вже у вступному сальдо 79: без збігу \
                         закриття року дасть хибний нерозподілений прибуток (441)",
            },
            fix: Fix::field(
                "pre_start_turnovers",
                "turnovers.account",
                "Перевірте обороти доходів і витрат документа та вступне сальдо рахунку 79",
            ),
        },
        /// An entry side typed by the accountant (a manual operation, an opening row, «Інша
        /// операція») lacks the analytics that the law names for its account
        /// (`engine.entry_required_subconto`): posting is rejected with the field error, and the
        /// draft shows it.
        RequiredSubcontoMissing = "engine.required_subconto_missing" => NoticeSpec {
            label: "Не заповнено обов'язкову аналітику рахунку",
            kind: NoticeKind::Error,
            condition: "Рядок ручної операції, введення залишків чи «Іншої операції» на рахунку \
                        36, 37, 63, 66 чи 68 без контрагента чи працівника, за якими ведеться \
                        аналітичний облік рахунку, або на рахунку 471 без частини забезпечення \
                        (стаття «Заробітна плата» чи «Єдиний соціальний внесок»)",
            norm: NoticeNorm::law("Інструкція № 291", "рах. 36, 37, 63, 66, 68"),
            fix: Fix::field(
                "manual_operation",
                "entries.drSub1",
                "Вкажіть у рядку контрагента чи працівника, якого стосується сума",
            ),
        },
        /// A currency money account or the settlements of a contract in a currency moved without
        /// the currency amount, outside an exchange difference: the row changes the hryvnia
        /// estimate only.
        CurrencyAmountMissing = "engine.currency_amount_missing" => NoticeSpec {
            label: "Не вказано суму у валюті",
            kind: NoticeKind::Warning,
            condition: "Рядок ручної операції чи введення залишків на валютному рахунку грошей або \
                        за договором у валюті без суми у валюті, кореспондуючий рахунок — не \
                        курсова різниця (714, 945, 744, 974); у вступних залишках за договором у \
                        валюті сума у валюті обов'язкова",
            norm: NoticeNorm::law("Закон № 996-XIV", "ст. 9 ч. 3"),
            fix: Fix::field(
                "manual_operation",
                "entries.curAmount",
                "Вкажіть суму у валюті або кореспондуючий рахунок курсової різниці",
            ),
        },
        /// A manual operation between money and the settlements of a supply contract where the
        /// payment is a first event of VAT: it writes no VAT event.
        ManualPaymentWithoutVatEvent = "engine.manual_payment_without_vat_event" => NoticeSpec {
            label: "Оплата ручною операцією не записує першої події ПДВ",
            kind: NoticeKind::Warning,
            condition: "Рядок ручної операції між рахунком грошей (30, 31) і розрахунками за \
                        договором, оплата за яким — перша подія ПДВ",
            norm: NoticeNorm::Reading,
            fix: Fix::field(
                "manual_operation",
                "entries.amount",
                "Оформіть оплату документом розділу «Банк і каса» (надходження чи списання) або складіть \
                 податкову накладну самі",
            ),
        },
        /// If part of a batch has left in such a way that its costs cannot follow it (a return to
        /// the supplier, a transfer to a commission agent or a processor, a disposal of the
        /// previous year), that part's share of the batch costs goes to 949 (НП(С)БО 9 п. 9).
        BatchPartToOtherExpenses = "engine.batch_part_to_other_expenses" => NoticeSpec {
            label: "Частку витрат партії віднесено на інші витрати (949)",
            kind: NoticeKind::Warning,
            condition: "Ручна операція відносить витрати на партію, частина якої вибула в \
                        минулому році або поверненням постачальнику, передачею на комісію чи в \
                        переробку",
            norm: NoticeNorm::law("НП(С)БО 9 «Запаси»", "п. 9"),
            fix: Fix::field(
                "manual_operation",
                "entries.batch",
                "За потреби перенесіть частку з рахунку 949 ручною операцією",
            ),
        },
        /// The first five digits of a РНОКПП are the date of birth.
        PersonBirthDateMismatch = "engine.person_birth_date_mismatch" => NoticeSpec {
            label: "Дата народження не збігається з РНОКПП",
            kind: NoticeKind::Warning,
            condition: "У картці фізичної особи дата народження інша, ніж закодована в перших \
                        п'яти цифрах РНОКПП",
            norm: NoticeNorm::law(
                "Положення про реєстрацію фізичних осіб у ДРФО, наказ Мінфіну від 29.09.2017 № 822",
                "розд. XIII п. 2",
            ),
            fix: Fix::field(
                "person",
                "birthDate",
                "Звірте дату народження за паспортом і РНОКПП",
            ),
        },
        /// The 9th digit of a РНОКПП gives the sex: even is female, odd is male.
        PersonSexMismatch = "engine.person_sex_mismatch" => NoticeSpec {
            label: "Стать не збігається з РНОКПП",
            kind: NoticeKind::Warning,
            condition: "У картці фізичної особи стать не відповідає 9-й цифрі РНОКПП (парна — \
                        жіноча, непарна — чоловіча)",
            norm: NoticeNorm::law(
                "Положення про реєстрацію фізичних осіб у ДРФО, наказ Мінфіну від 29.09.2017 № 822",
                "розд. XIII п. 2",
            ),
            fix: Fix::field("person", "sex", "Звірте стать і РНОКПП"),
        },
        /// Plan it-diia: a supplier who is not a VAT payer charges no VAT.
        ContractNonPayerSupplierVat = "engine.contract_non_payer_supplier_vat" => NoticeSpec {
            label: "Договір з постачальником-неплатником ПДВ з ПДВ у цінах",
            kind: NoticeKind::Warning,
            condition: "Договір постачання з контрагентом-резидентом, який не платник ПДВ, має \
                        режим «Ціни включають ПДВ» чи «ПДВ зверху ціни»",
            norm: NoticeNorm::law("ПКУ", "п. 180.1, п. 201.1"),
            fix: Fix::field(
                "contract",
                "vatMode",
                "Оберіть у договорі «Без ПДВ»",
            ),
        },
        /// The form 9-ЗЕЗ and the customs declaration need the country of a nonresident.
        NonresidentCountryMissing = "engine.nonresident_country_missing" => NoticeSpec {
            label: "Не вказано країну реєстрації нерезидента",
            kind: NoticeKind::Warning,
            condition: "Картка контрагента-нерезидента без країни реєстрації",
            norm: NoticeNorm::law(
                "Роз'яснення щодо показників форми № 9-ЗЕЗ від 09.06.2025",
                "розд. II п. 3, п. 4",
            ),
            fix: Fix::field(
                "counterparty",
                "country",
                "Вкажіть країну реєстрації нерезидента",
            ),
        },
        /// 804 is never a country of the form 9-ЗЕЗ.
        NonresidentCountryUkraine = "engine.nonresident_country_ukraine" => NoticeSpec {
            label: "Нерезидента зареєстровано в Україні",
            kind: NoticeKind::Warning,
            condition: "Картка контрагента-нерезидента з країною реєстрації «Україна» (804)",
            norm: NoticeNorm::law(
                "Роз'яснення щодо показників форми № 9-ЗЕЗ від 09.06.2025",
                "розд. II п. 4",
            ),
            fix: Fix::field(
                "counterparty",
                "country",
                "Перевірте країну реєстрації або вид контрагента",
            ),
        },
        /// A class of КВЕД of the organization not in force on the first day of the accounting.
        OrgKvedNotInForce = "engine.org_kved_not_in_force" => NoticeSpec {
            label: "Клас КВЕД не діє на дату початку обліку",
            kind: NoticeKind::Warning,
            condition: "У видах діяльності організації клас КВЕД, редакція класифікатора якого не \
                        діє на дату початку обліку",
            norm: NoticeNorm::law(
                "ДК 009:2010 «Класифікація видів економічної діяльності»",
                "редакція на дату початку обліку",
            ),
            fix: Fix::field(
                "organization",
                "activities.kved",
                "Вкажіть код за чинною редакцією класифікатора",
            ),
        },
        /// The letter or numeric code of a currency card does not follow ISO 4217: `catalog.save`
        /// rejects such codes, and this notice shows them on a card of an old database saved before
        /// the check.
        CurrencyCodeNotIso = "engine.currency_code_not_iso4217" => NoticeSpec {
            label: "Код валюти не за ISO 4217",
            kind: NoticeKind::Error,
            condition: "Літерний код картки валюти не входить до переліку ISO 4217 або цифровий \
                        код не належить цій валюті чи не входить до переліку",
            norm: NoticeNorm::law(
                "ISO 4217 «Codes for the representation of currencies»; Класифікатор іноземних \
                 валют та банківських металів, постанова Правління НБУ від 04.02.1998 № 34",
                "перелік 1",
            ),
            fix: Fix::catalog(
                "currency",
                "Вкажіть у картці валюти літерний і цифровий коди за ISO 4217",
            ),
        },
        /// The check digit of an ЄДРПОУ or a РНОКПП: the code is saved as entered.
        RequisiteCheckDigit = "engine.requisite_check_digit" => NoticeSpec {
            label: "Контрольний розряд коду не збігається",
            kind: NoticeKind::Warning,
            condition: "Код ЄДРПОУ (8 цифр) чи РНОКПП (10 цифр) з контрольним розрядом, що не \
                        відповідає іншим цифрам",
            norm: NoticeNorm::Program {
                reason: "Код з помилкою в цифрах не знайде ні ДПС, ні контрагент у звітності й \
                         електронних документах",
            },
            fix: Fix::field(
                "counterparty",
                "edrpou",
                "Перевірте код за документами контрагента",
            ),
        },
        /// The number of digits of an ЄДРПОУ, a РНОКПП or an ІПН where the type of the field does
        /// not refuse it.
        RequisiteFormat = "engine.requisite_format" => NoticeSpec {
            label: "Код має неправильну кількість цифр",
            kind: NoticeKind::Warning,
            condition: "Код ЄДРПОУ не з 8 цифр, РНОКПП не з 10 цифр, ІПН не з 12 цифр (юридична \
                        особа) чи 10 цифр (ФОП)",
            norm: NoticeNorm::Program {
                reason: "Код іншої довжини не прийме ДПС у звітності й податкових накладних",
            },
            fix: Fix::field(
                "organization",
                "ipn",
                "Перевірте код за реєстраційними документами",
            ),
        },
        /// The setup wizard: the debit balances are not equal to the credit ones.
        OpeningUnbalanced = "engine.opening_unbalanced" => NoticeSpec {
            label: "Вступні залишки не збалансовані",
            kind: NoticeKind::Warning,
            condition: "Сума дебетових вступних залишків майстра не дорівнює сумі кредитових",
            norm: NoticeNorm::Program {
                reason: "Різниця лягає на допоміжний рахунок 00: баланс на початок обліку не \
                         зійдеться, доки її не розподілено",
            },
            fix: Fix::field(
                "opening_balance",
                "accounts.account",
                "Перевірте капітал (40, 44) і решту залишків у документі «Введення залишків»",
            ),
        },
        /// The setup wizard: the difference of the balances is left on 00.
        Opening00Balance = "engine.opening_00_balance" => NoticeSpec {
            label: "Сальдо допоміжного рахунку 00",
            kind: NoticeKind::Warning,
            condition: "Після введення залишків майстра на рахунку 00 лишилося сальдо — різниця \
                        дебетових і кредитових залишків",
            norm: NoticeNorm::Program {
                reason: "Рахунок 00 допоміжний: на початок обліку його сальдо має бути нульовим",
            },
            fix: Fix::field(
                "opening_balance",
                "accounts.account",
                "Розподіліть різницю на рахунки капіталу чи залишків у документі «Введення \
                 залишків»",
            ),
        },
        /// The setup wizard: a register and its accounts differ after the opening balances (a
        /// balance was typed as an account instead of on the tab of the register).
        OpeningRegisterMismatch = "engine.opening_register_mismatch" => NoticeSpec {
            label: "Залишки регістру й рахунків не узгоджені",
            kind: NoticeKind::Warning,
            condition: "Після введення залишків майстра залишок регістру (гроші, запаси, \
                        розрахунки з покупцями чи постачальниками) не дорівнює сальдо його рахунків",
            norm: NoticeNorm::Program {
                reason: "Залишок, введений рахунком, а не на вкладці регістру, не бачать звіти \
                         й документи, що читають регістр",
            },
            fix: Fix::field(
                "opening_balance",
                "settlements.amount",
                "Введіть такі залишки на відповідній вкладці документа «Введення залишків», а не \
                 рахунком",
            ),
        },
        /// The setup wizard: the manually typed VAT of an advance received differs from advance ×
        /// 20/120.
        SetupAdvanceReceivedVatDiffers = "engine.setup_advance_received_vat_differs" => NoticeSpec {
            label: "ПДВ з авансу покупця не дорівнює ставці ПН авансу",
            kind: NoticeKind::Warning,
            condition: "У вступних залишках з покупцями платника ПДВ введений ПДВ з отриманого \
                        авансу не дорівнює аванс × дріб ставки ПН авансу рядка (20/120, 7/107, \
                        14/114; без ПДВ — 0)",
            norm: NoticeNorm::law("ПКУ", "п. 187.1, п. 193.1"),
            fix: Fix::field(
                "opening_balance",
                "settlements.vatAmount",
                "Перевірте ПДВ з авансу в залишках розрахунків з покупцями",
            ),
        },
        /// The setup wizard: the manually typed tax credit of an advance paid with a registered tax
        /// invoice differs from advance × the rate.
        SetupAdvancePaidVatDiffers = "engine.setup_advance_paid_vat_differs" => NoticeSpec {
            label: "Податковий кредит з авансу постачальнику не дорівнює ставці",
            kind: NoticeKind::Warning,
            condition: "У вступних залишках з постачальниками позначено «Вхідну ПН \
                        зареєстровано», а введений податковий кредит з авансу не дорівнює аванс \
                        × ставка (20/120, 7/107)",
            norm: NoticeNorm::law("ПКУ", "п. 198.6, п. 193.1"),
            fix: Fix::field(
                "opening_balance",
                "settlements.vatAmount",
                "Перевірте податковий кредит з авансу в залишках розрахунків з постачальниками",
            ),
        },
        /// The setup wizard: an incoming tax invoice of a supplier who is not a VAT payer.
        SetupInvoiceOfNonPayer = "engine.setup_invoice_of_non_payer" => NoticeSpec {
            label: "Зареєстрована вхідна ПН постачальника-неплатника ПДВ",
            kind: NoticeKind::Warning,
            condition: "У вступних залишках з постачальниками позначено «Вхідну ПН \
                        зареєстровано», а в картці контрагента на дату залишків він не платник ПДВ",
            norm: NoticeNorm::law("ПКУ", "п. 201.1"),
            fix: Fix::field(
                "counterparty",
                "vatPayer",
                "Перевірте статус платника ПДВ у картці контрагента",
            ),
        },
        /// «Введення залишків»: the account in a goods row differs from the account of the item's
        /// card (set by the item kind or the item's account), while the movements of the item go
        /// from the card account.
        OpeningStockAccountDiffers = "engine.opening_stock_account_differs" => NoticeSpec {
            label: "Рахунок рядка товарів не збігається з рахунком картки",
            kind: NoticeKind::Warning,
            condition: "Рахунок рядка «Товари» документа «Введення залишків» інший, ніж за \
                        карткою номенклатури (вид або рахунок обліку)",
            norm: NoticeNorm::Program {
                reason: "Подальші документи списують запас з рахунку картки: залишок на іншому \
                         рахунку лишиться, а на рахунку картки стане від'ємним",
            },
            fix: Fix::field(
                "opening_balance",
                "stock.account",
                "Виправте рахунок рядка або вид чи рахунок обліку в картці номенклатури",
            ),
        },
        /// A manual operation moved an advance to another contract of the same buyer and the same
        /// mode: the tax authority reads this as a return of the advance and a new payment.
        AdvanceMovedSameBuyer = "engine.advance_moved_same_buyer" => NoticeSpec {
            label: "Аванс перенесено на інший договір того самого покупця",
            kind: NoticeKind::Warning,
            condition: "Рядок ручної операції переносить аванс покупця з договору на інший договір \
                        того самого покупця з тим самим режимом ПДВ",
            norm: NoticeNorm::Reading,
            fix: Fix::field(
                "manual_operation",
                "entries.amount",
                "Сформуйте ПН: розрахунок коригування до ПН на аванс реєструє покупець, до його \
                 реєстрації ПДВ авансу нараховано двічі",
            ),
        },
        /// A contract with a nonresident buyer whose «Експорт» mode was set by a program update and
        /// has not been confirmed by the accountant.
        ContractExportUnconfirmed = "engine.contract_export_unconfirmed" => NoticeSpec {
            label: "Режим «Експорт» договору встановила програма",
            kind: NoticeKind::Warning,
            condition: "Договір продажу з нерезидентом має режим «Експорт», який встановила \
                        програма під час перенесення даних чи введення залишків, а позначки \
                        «Режим «Експорт» перевірено» немає",
            norm: NoticeNorm::law("ПКУ", "пп. «а» п. 187.1, п. 187.11"),
            fix: Fix::field(
                "contract",
                "vatMode",
                "Залиште «Експорт» і поставте позначку «Режим «Експорт» перевірено» або оберіть \
                 звичайний режим",
            ),
        },
        /// The setup wizard: the rule of the profile closed the difference of the opening balances
        /// on its account (a ФОП: 401) instead of 00.
        OpeningDifferenceClosed = "engine.opening_difference_closed" => NoticeSpec {
            label: "Різницю вступних залишків записано на рахунок правила профілю",
            kind: NoticeKind::Info,
            condition: "Вступні залишки майстра не збалансовані, а профіль організації закриває \
                        різницю своїм рахунком (для ФОП — власні кошти, 401)",
            norm: NoticeNorm::Reading,
            fix: Fix::field(
                "opening_balance",
                "accounts.account",
                "Якщо різниця — не власні кошти, виправте залишки в документі «Введення залишків»",
            ),
        },
        /// The setup wizard: accounting starts during the year without the income and expense
        /// turnovers from 1 January, so the annual reports cover only the months kept in the
        /// program.
        PreStartTurnoversMissing = "engine.pre_start_turnovers_missing" => NoticeSpec {
            label: "Без оборотів з 1 січня річні звіти охоплять лише місяці обліку",
            kind: NoticeKind::Warning,
            condition: "Облік юридичної особи починається не з 1 січня, а оборотів доходів і \
                        витрат з 1 січня на вкладці «Обороти з 1 січня» не внесено",
            norm: NoticeNorm::law("Закон № 996-XIV", "ч. 1 ст. 13"),
            fix: Fix::document(
                "pre_start_turnovers",
                "Внесіть обороти доходів і витрат з 1 січня документом «Обороти до початку обліку»",
            ),
        },
        /// A Дія Сіті resident on the single tax: the single tax registration is cancelled on the
        /// last day of the quarter in which the status is obtained, and the profit tax applies from
        /// the next day.
        DiiaCitySingleTaxEnds = "engine.diia_city_single_tax_ends" => NoticeSpec {
            label: "Резидент Дія Сіті переходить зі спрощеної системи на податок на прибуток",
            kind: NoticeKind::Warning,
            condition: "Організацію — платника єдиного податку записано резидентом Дія Сіті, а \
                        статусу загальної системи з першого числа після кварталу набуття \
                        статусу ще немає",
            norm: NoticeNorm::law("ПКУ", "пп. 6 п. 299.10, пп. 10 пп. 298.2.3"),
            fix: Fix::document(
                "tax_status",
                "Оформіть «Податковий статус» з підставою «Зміна системи оподаткування»",
            ),
        },
        /// «Податковий статус»: a payer of group 1 or 2 is moved to the general system from the
        /// first day of a month rather than of a quarter, which is legal only after a decision on
        /// sanctions.
        ForcedGeneralFromMonth = "engine.forced_general_from_month" => NoticeSpec {
            label: "Перехід на загальну систему не з першого числа кварталу",
            kind: NoticeKind::Warning,
            condition: "Платник першої чи другої групи переходить на загальну систему з першого \
                        числа місяця, який не починає квартал (обов'язковий перехід)",
            norm: NoticeNorm::law("ПКУ", "пп. 8 п. 299.10, пп. 298.2.3"),
            fix: Fix::document(
                "tax_status",
                "Перевірте, що перехід — за рішенням про санкції; інакше вкажіть перше число \
                 кварталу",
            ),
        },
        /// «Податковий статус»: the VAT registration of a 3 % payer is cancelled: 3 % without VAT
        /// until the end of the quarter, and the application for 5 % by its deadline.
        VatCancelledRate3Window = "engine.vat_cancelled_rate3_window" => NoticeSpec {
            label: "Ставка 3 % після анулювання реєстрації платника ПДВ — до кінця кварталу",
            kind: NoticeKind::Warning,
            condition: "Статус групи 3 зі ставкою 3 % змінено на «не платник ПДВ» після \
                        анулювання реєстрації",
            norm: NoticeNorm::Reading,
            fix: Fix::document(
                "tax_status",
                "Подайте заяву про ставку 5 % чи про відмову від спрощеної системи в строк і \
                 оформіть новий «Податковий статус»",
            ),
        },
        /// «Податковий статус»: 3 % without the VAT continued past the first day of 5 %.
        Rate3AfterWindow = "engine.rate3_after_window" => NoticeSpec {
            label: "Ставка 3 % без реєстрації платника ПДВ — після межі",
            kind: NoticeKind::Warning,
            condition: "Статус «3 % без ПДВ» діє з дня, з якого платник зобов'язаний перейти на \
                        ставку 5 % або відмовитися від спрощеної системи",
            norm: NoticeNorm::Reading,
            fix: Fix::field(
                "tax_status",
                "rate",
                "Проводьте статус, лише якщо так записано в реєстрі платників єдиного податку",
            ),
        },
        /// An accounting policy record keeps a value of an already written edition that a later
        /// check of the option rejects (an account with sub-accounts written before the condition
        /// of choice existed): the value is accepted with a warning, so that the record can be
        /// saved again.
        PolicyKeptValueInvalid = "engine.policy_kept_value_invalid" => NoticeSpec {
            label: "Значення опції облікової політики з попередньої редакції не проходить перевірку",
            kind: NoticeKind::Warning,
            condition: "Запис облікової політики лишає значення опції з уже записаної редакції, \
                        яке перевірка опції, додана пізніше, відхилила б",
            norm: NoticeNorm::Program {
                reason: "Редакцію, записану до нової перевірки, програма не ламає: її можна записати \
                         знову, але значення треба виправити, інакше на нього підуть проводки, \
                         яких перевірка не допускає",
            },
            fix: Fix::method(
                "policy.set",
                "Виберіть в опції облікової політики значення, яке проходить перевірку, і запишіть політику",
            ),
        },
        /// The closing of the single tax of a month and the declaration of a period: a status of 3 %
        /// without the VAT in force past its window.
        Rate3Overdue = "engine.rate3_overdue" => NoticeSpec {
            label: "Ставка 3 % без реєстрації платника ПДВ діє після межі",
            kind: NoticeKind::Warning,
            condition: "У періоді закриття чи декларації діє статус «3 % без ПДВ» після дня, з якого \
                        платник зобов'язаний перейти на ставку 5 % або відмовитися від спрощеної \
                        системи",
            norm: NoticeNorm::law("ПКУ", "пп. 5 п. 293.8"),
            fix: Fix::document(
                "tax_status",
                "Якщо в реєстрі платників єдиного податку ставку 3 % не збережено, оформіть «Податковий статус» з дня, з якого діє ставка 5 % чи загальна система",
            ),
        },
        /// «Податковий статус»: 5 % or the general system before the day the tax authority names
        /// after a cancellation less than 15 days before the quarter.
        VatCancelledLateInQuarter = "engine.vat_cancelled_late_in_quarter" => NoticeSpec {
            label: "Анулювання ПДВ менш ніж за 15 днів до кварталу",
            kind: NoticeKind::Warning,
            condition: "Реєстрацію платника ПДВ анульовано менш ніж за 15 календарних днів до \
                        кварталу, а ставку 5 % чи загальну систему обрано з першого його числа",
            norm: NoticeNorm::Reading,
            fix: Fix::document(
                "tax_status",
                "Перевірте, що заяву подано в строк; інакше до кінця кварталу діє ставка 3 %",
            ),
        },
        /// A document brings goods to a warehouse where the item is below zero (allowed on a retail
        /// warehouse): the goods issued beyond the stock take the price of the incoming goods on
        /// the document date; for goods issued in an earlier year, the difference and the window of
        /// п. 16 НП(С)БО 6 apply (temporary).
        NegativeStockCovered = "engine.negative_stock_covered" => NoticeSpec {
            label: "Надходження покриває від'ємний залишок",
            kind: NoticeKind::Info,
            condition: "Документ надходження приносить на склад товар, залишок якого там перед \
                        документом від'ємний",
            norm: NoticeNorm::Reading,
            fix: Fix::Informational,
        },
        /// An IBAN passed to `org.requisites.validate` is invalid (its structure, length,
        /// characters, country or check digits, `kernel::requisites::check_iban`): the card rejects
        /// it with the same words, and the check before the card warns.
        IbanInvalid = "engine.iban_invalid" => NoticeSpec {
            label: "Номер IBAN неправильний",
            kind: NoticeKind::Warning,
            condition: "Номер IBAN не відповідає структурі, довжині чи контрольним цифрам IBAN \
                        (для українського банку — UA і 27 цифр)",
            norm: NoticeNorm::law("ISO 13616-1", "структура IBAN і контрольні цифри (mod 97)"),
            fix: Fix::catalog(
                "bank_account",
                "Перевірте IBAN за реквізитами банку",
            ),
        },
        /// The setup wizard: a new sub-account has a code that Інструкція № 291 assigns to another
        /// sub-account (379 «Розрахунки за операціями з деривативами»).
        SetupSubaccountCodeOf291 = "engine.setup_subaccount_code_of_291" => NoticeSpec {
            label: "Код субрахунку зайнято в Інструкції № 291",
            kind: NoticeKind::Warning,
            condition: "Новий субрахунок майстра має код, який Інструкція № 291 дає субрахунку з \
                        іншою назвою",
            norm: NoticeNorm::verified("Інструкція № 291", "розд. I"),
            fix: Fix::method(
                "org.create",
                "Виберіть для нового субрахунку код, якого Інструкція № 291 не називає",
            ),
        },
        /// The setup wizard: a new sub-account under an account that a tax card keeps (642, 651:
        /// `TaxRoot::opens_sub_accounts`). The card must name the sub-account, because an account
        /// with sub-accounts takes no entries.
        SetupTaxCardAccountParent = "engine.setup_tax_card_account_parent" => NoticeSpec {
            label: "Картка податку веде рахунок, що отримує субрахунки",
            kind: NoticeKind::Warning,
            condition: "Майстер створює субрахунок рахунку, який веде картка довідника «Податки \
                        та збори»",
            norm: NoticeNorm::Program {
                reason: "На рахунок, що має субрахунки, проводки не робляться: картка податку має \
                         вести новий субрахунок",
            },
            fix: Fix::catalog(
                "tax",
                "Після створення субрахунку вкажіть його в картці податку",
            ),
        },
    }
}
