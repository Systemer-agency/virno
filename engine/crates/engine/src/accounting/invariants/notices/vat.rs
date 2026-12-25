//! The notice catalog of the core's VAT helpers that modules show on their documents (the framework
//! is [`crate::notice`]): the compensating liabilities of п. 198.5 ПКУ for goods used untaxed
//! ([`crate::accounting::vat::compensated`], [`crate::accounting::vat::locked_pending`]), goods
//! sold where they lie abroad ([`crate::accounting::vat::conditional`]) and the codes of the units
//! of goods ([`crate::accounting::vat::unit_codes`]). The codes are `engine.<name>`.

use crate::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

crate::notices! {
    /// The notices of the VAT helpers of the core.
    pub enum EngineVatNotice {
        /// A purchase (a tax invoice of the supplier, a receipt without VAT) is entered after
        /// documents posted before it used its goods untaxed, so their liabilities of п. 198.5 ПКУ
        /// were counted without it ([`crate::accounting::vat::compensated::stale_documents`]; a use
        /// in the locked period is not listed, because it cannot be reposted).
        UntaxedUsesToRepost = "engine.untaxed_uses_to_repost" => NoticeSpec {
            label: "Документи неоподатковуваних операцій треба перепровести",
            kind: NoticeKind::Warning,
            condition: "Товар придбання вже використано в неоподатковуваних операціях \
                        документами відкритого періоду, проведеними до того, як придбання \
                        внесено чи змінено",
            norm: NoticeNorm::law("ПКУ", "п. 198.5"),
            fix: Fix::method(
                "doc.repost",
                "Перепроведіть документи, названі в попередженні: ПЗ за п. 198.5 ПКУ буде пораховано з урахуванням придбання",
            ),
        },
        /// An untaxed use of goods bought with VAT that is not in the tax credit in the period of
        /// the use (there is no tax invoice of the supplier, or it was registered later). The
        /// option `vat.compensatingLiabilityTiming` sets when the liabilities of п. 198.5 ПКУ are
        /// charged (the period of the registration; by the letter of абз. 9, the date of the use).
        UntaxedUseCreditPending = "engine.untaxed_use_credit_pending" => NoticeSpec {
            label: "Товар неоподатковуваної операції ще без податкового кредиту",
            kind: NoticeKind::Warning,
            condition: "Товар, оподатковуваний за карткою, використано в неоподатковуваній \
                        операції, а частину його куплено з ПДВ без зареєстрованої в цьому місяці \
                        вхідної податкової накладної",
            norm: NoticeNorm::Reading,
            fix: Fix::method(
                "doc.repost",
                "Внесіть податкову накладну постачальника й перепроведіть документ; коли нараховувати ПЗ до її реєстрації, задає облікова політика",
            ),
        },
        /// An untaxed use of goods bought with VAT before the organization became a VAT payer: no
        /// liabilities of п. 198.5 ПКУ are charged, and the accountant is told that the letter of
        /// абз. 1 says otherwise.
        UntaxedUseBoughtBeforeRegistration = "engine.untaxed_use_bought_before_registration" => NoticeSpec {
            label: "Товар куплено до реєстрації платником ПДВ — ПЗ за п. 198.5 ПКУ немає",
            kind: NoticeKind::Info,
            condition: "Товар, оподатковуваний за карткою, використано в неоподатковуваній \
                        операції, а частину його куплено з ПДВ, коли організація ще не була \
                        платником ПДВ",
            norm: NoticeNorm::Reading,
            fix: Fix::Informational,
        },
        /// A row at the rate «Не є об'єктом оподаткування» for goods (a non-current asset) sold
        /// where they lie outside the customs territory: it is not in the VAT return, and the
        /// compensating liabilities stay.
        GoodsAbroadNotObject = "engine.goods_abroad_not_object" => NoticeSpec {
            label: "Продаж товару за межами митної території — не об'єкт оподаткування",
            kind: NoticeKind::Info,
            condition: "Рядок товару чи необоротного активу платника ПДВ зі ставкою «Не є \
                        об'єктом оподаткування»",
            norm: NoticeNorm::Reading,
            fix: Fix::Informational,
        },
        /// A registration charges the liabilities of п. 198.5 ПКУ for the uses of the locked period
        /// ([`crate::accounting::vat::locked_pending`]): they belong to the month of the
        /// registration; if that month is closed, file an уточнюючий розрахунок or reopen the
        /// month.
        UntaxedUsesChargedByRegistration = "engine.untaxed_uses_charged_by_registration" => NoticeSpec {
            label: "ПЗ за п. 198.5 ПКУ за використаннями закритого періоду нараховує податкова накладна",
            kind: NoticeKind::Warning,
            condition: "Товар податкової накладної постачальника використано в \
                        неоподатковуваних операціях документами закритого періоду, і ПЗ за ними \
                        чекали реєстрації цієї накладної",
            norm: NoticeNorm::law("ПКУ", "п. 198.5, п. 50.1"),
            fix: Fix::method(
                "period.lock.set",
                "Відкрийте закритий місяць і перепроведіть документи або покажіть ПЗ уточнюючим розрахунком за місяць реєстрації податкової накладної",
            ),
        },
        /// A row's code of УКТ ЗЕД is shorter than a code in the list of goods whose units the tax
        /// invoice identifies (VIN, IMEI) and is the start of it, so the code does not tell which
        /// goods they are ([`crate::accounting::vat::unit_codes::Requirement::Ambiguous`]).
        UnitCodeGoodsAmbiguous = "engine.unit_code_goods_ambiguous" => NoticeSpec {
            label: "Код УКТ ЗЕД не показує, чи потрібен код одиниці товару",
            kind: NoticeKind::Warning,
            condition: "Код УКТ ЗЕД товару коротший за код переліку товарів, для яких податкова \
                        накладна містить VIN-код чи IMEI кожної одиниці, і є його початком",
            norm: NoticeNorm::law("ПКУ", "пп. «е» п. 201.1"),
            fix: Fix::catalog(
                "item",
                "Зазначте в картці товару повний код УКТ ЗЕД",
            ),
        },
        /// A phone of a row has fewer IMEI than its item card says
        /// ([`crate::accounting::vat::unit_codes::imei_findings`]).
        ImeiFewerThanExpected = "engine.imei_fewer_than_expected" => NoticeSpec {
            label: "Для телефона зазначено не всі IMEI",
            kind: NoticeKind::Warning,
            condition: "Для одиниці товару, податкова накладна на який містить IMEI, зазначено менше \
                        IMEI, ніж «IMEI на одиницю» в картці товару",
            norm: NoticeNorm::Reading,
            fix: Fix::catalog(
                "item",
                "Додайте інші IMEI телефона через «/» або виправте «IMEI на одиницю» в картці товару",
            ),
        },
        /// A phone of a row has more IMEI than its item card says.
        ImeiMoreThanExpected = "engine.imei_more_than_expected" => NoticeSpec {
            label: "Для телефона зазначено більше IMEI, ніж у картці товару",
            kind: NoticeKind::Warning,
            condition: "Для одиниці товару, податкова накладна на який містить IMEI, зазначено більше \
                        IMEI, ніж «IMEI на одиницю» в картці товару",
            norm: NoticeNorm::Reading,
            fix: Fix::catalog(
                "item",
                "Перевірте IMEI в рядку або виправте «IMEI на одиницю» в картці товару",
            ),
        },
        /// A document charges the recipient's 7 % on services of a nonresident whose kind the
        /// core's list marks as a disputed reading
        /// ([`crate::accounting::vat::recipient_rate_disputed`]).
        RecipientRateDisputed = "engine.vat_recipient_rate_disputed" => NoticeSpec {
            label: "Ставка 7 % на послуги нерезидента — спірне читання",
            kind: NoticeKind::Warning,
            condition: "Документ нараховує ПДВ отримувача послуг нерезидента за ставкою 7 % на \
                        послугу виду, який перелік програми на дату документа позначає спірним \
                        (показ адаптованих фільмів з 01.04.2024)",
            norm: NoticeNorm::Reading,
            fix: Fix::catalog(
                "item",
                "Щоб нарахувати основну ставку, приберіть у картці послуги вид «Адаптовані фільми» (поле «Послуга за ставкою 7 % (п. 208.2 ПКУ)»)",
            ),
        },
    }
}
