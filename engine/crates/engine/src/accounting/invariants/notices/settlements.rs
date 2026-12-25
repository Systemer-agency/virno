//! The notice catalog of the counterparty settlement helpers that modules show on their documents
//! (the framework is [`crate::notice`]): the «Основний договір» filled into a blank contract field
//! ([`crate::accounting::settlements::main_contract`]) and the seller of movable property
//! ([`crate::accounting::movable_sale`]). The codes are `engine.<name>`.

use crate::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

crate::notices! {
    /// The notices of the settlements with the counterparties.
    pub enum EngineSettlementNotice {
        /// A document is saved with a blank contract field covered by the rule «Основний договір»:
        /// the main contract of the counterparty is filled in, and created if there is none.
        MainContractFilled = "engine.main_contract_filled" => NoticeSpec {
            label: "Підставлено основний договір контрагента",
            kind: NoticeKind::Info,
            condition: "Документ записано без договору, і програма підставила основний договір \
                        контрагента (створила його, якщо його ще не було)",
            norm: NoticeNorm::Program {
                reason: "Бухгалтер бачить, за яким договором документ ляже в розрахунки, і що \
                         договір створено програмою",
            },
            fix: Fix::Informational,
        },
        /// The rule «Основний договір» leaves the field blank and says why: the contract decides
        /// whether the document settles a debt or is an advance (and its VAT), or the cause is the
        /// currency of a nonresident or the right to create a contract. Posting rejects it with the
        /// same words (a required field).
        MainContractNotFilled = "engine.main_contract_not_filled" => NoticeSpec {
            label: "Основний договір не підставлено",
            kind: NoticeKind::Warning,
            condition: "Документ записано без договору, а основного договору програма не \
                        підставила: у контрагента є відкриті договори (з авансом), він \
                        нерезидент без основного договору або створювати договори не дозволено",
            norm: NoticeNorm::Program {
                reason: "Від договору залежить, чи документ гасить борг, чи стає авансом (а з \
                         авансом — і ПДВ), і валюта розрахунків: договір обирає бухгалтер",
            },
            fix: Fix::catalog(
                "contract",
                "Оберіть договір у полі документа; якщо потрібного договору немає — створіть його картку",
            ),
        },
        /// The main contract of a supplier is put while another contract of his has an advance
        /// paid: the document may close that advance.
        MainContractAdvanceOpen = "engine.main_contract_advance_open" => NoticeSpec {
            label: "У постачальника є аванс за іншим договором",
            kind: NoticeKind::Warning,
            condition: "Документ постачання записано без договору, підставлено основний договір, \
                        а за іншим договором постачальника є сплачений аванс",
            norm: NoticeNorm::Program {
                reason: "Документ, що закриває аванс, за основним договором лишив би аванс \
                         поруч із боргом",
            },
            fix: Fix::catalog(
                "contract",
                "Якщо документ закриває аванс, оберіть у ньому договір авансу",
            ),
        },
        /// The main contract in hryvnia of a nonresident is put: the currency of the settlements
        /// is the contract's.
        MainContractNonresidentHryvnia = "engine.main_contract_nonresident_hryvnia" => NoticeSpec {
            label: "Нерезидентові підставлено гривневий договір",
            kind: NoticeKind::Warning,
            condition: "Документ нерезидента записано без договору, і підставлено його основний \
                        договір у гривні",
            norm: NoticeNorm::law("Закон № 996-XIV", "ст. 9 ч. 3"),
            fix: Fix::catalog(
                "contract",
                "Якщо розрахунки у валюті, оберіть у документі договір у валюті",
            ),
        },
        /// A purchase of movable property from a natural person without «Майно фізичної особи»:
        /// the buyer is the tax agent (п. 173.3 ПКУ).
        MovableSalePersonPropertyMissing = "engine.movable_sale_person_property_missing" => NoticeSpec {
            label: "Не вказано майно фізичної особи",
            kind: NoticeKind::Warning,
            condition: "Постачальник товару чи необоротного активу — фізична особа, а поле \
                        «Майно фізичної особи» не заповнено",
            norm: NoticeNorm::law("ПКУ", "п. 173.3"),
            // The field belongs to a module's document (the receipt of goods or of an asset): the
            // notice points at it (`Notice::at`), and the action is posting the document.
            fix: Fix::method(
                "doc.post",
                "Вкажіть у полі «Майно фізичної особи», що купується, і проведіть документ: програма розрахує податки й покаже дохід у 4ДФ",
            ),
        },
        /// A purchase of movable property from a nonresident individual: the tax agent withheld the
        /// ПДФО and the military levy by the cautious reading of п. 173.6 ПКУ, which the notice
        /// explains (the option `tax.nonresidentMovableSale` chooses the other one).
        MovableSaleNonresidentPerson = "engine.movable_sale_nonresident_person" => NoticeSpec {
            label: "Продавець рухомого майна — фізична особа-нерезидент",
            kind: NoticeKind::Info,
            condition: "Рухоме майно продає нерезидент виду «Фізична особа», і програма утримала \
                        ПДФО й військовий збір з усього доходу, без пільги першого продажу",
            norm: NoticeNorm::law("ПКУ", "п. 173.3, п. 173.6"),
            fix: Fix::policy(
                "tax.nonresidentMovableSale",
                "Інше прочитання п. 173.6 ПКУ вибирається в обліковій політиці, розділ «Рішення платника податків»",
            ),
        },
        /// The relief of п. 173.2 ПКУ is applied to a nonresident seller by the choice of the
        /// policy: what the enterprise pays if an audit reads п. 173.6 otherwise.
        MovableSaleNonresidentRelief = "engine.movable_sale_nonresident_relief" => NoticeSpec {
            label: "Податки з доходу продавця-нерезидента не утримано",
            kind: NoticeKind::Warning,
            condition: "Облікова політика поширює пільгу першого за рік продажу на нерезидентів, і \
                        з доходу продавця-нерезидента податків не утримано",
            norm: NoticeNorm::law("ПКУ", "п. 173.2, п. 173.6, п. 125¹.1"),
            fix: Fix::policy(
                "tax.nonresidentMovableSale",
                "Щоб не ризикувати, оберіть в обліковій політиці 18 % з кожного продажу і проведіть документ знову",
            ),
        },
        /// The mark «Міжнародний договір»: the ПДФО is not withheld, the military levy is.
        MovableSaleTreatyExemption = "engine.movable_sale_treaty_exemption" => NoticeSpec {
            label: "ПДФО не утримано за міжнародним договором",
            kind: NoticeKind::Warning,
            condition: "У документі позначено «Міжнародний договір (ст. 103 ПКУ)» для \
                        продавця-нерезидента",
            norm: NoticeNorm::law("ПКУ", "п. 3.2, п. 103.2, п. 103.4"),
            fix: Fix::method(
                "doc.post",
                "Перевірте договір з країною продавця й довідку про резидентство; якщо договір такого звільнення не дає — зніміть позначку і проведіть документ знову",
            ),
        },
        /// The mark «Продавець сам сплатив податки»: the tax agent withholds them all the same.
        MovableSaleSellerPaidHimself = "engine.movable_sale_seller_paid_himself" => NoticeSpec {
            label: "Продавець сам сплатив податки з продажу майна",
            kind: NoticeKind::Warning,
            condition: "У документі позначено, що продавець сам сплатив податки, а програма \
                        утримує їх як у податкового агента",
            norm: NoticeNorm::law("ПКУ", "п. 173.3, пп. 168.1.1, ст. 43"),
            fix: Fix::method(
                "doc.post",
                "Попередьте продавця до розрахунку: свою сплату він повертає сам як помилкову",
            ),
        },
        /// A ФОП sells a vehicle: if it is his personal property and not goods of his business, the
        /// income is from a sale of movable property by a natural person (the program cannot tell
        /// which).
        MovableSaleFopVehicle = "engine.movable_sale_fop_vehicle" => NoticeSpec {
            label: "ФОП продає транспортний засіб",
            kind: NoticeKind::Warning,
            condition: "Постачальник — фізична особа — підприємець, а серед придбаного є \
                        транспортний засіб",
            norm: NoticeNorm::law("ПКУ", "п. 173.1–173.3"),
            fix: Fix::catalog(
                "counterparty",
                "Якщо підприємець продає особисте майно, оформіть продавця карткою виду «Фізична особа»",
            ),
        },
    }
}
