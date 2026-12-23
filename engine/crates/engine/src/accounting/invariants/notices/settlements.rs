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
        /// A purchase of movable property from a nonresident individual: the tax agent withholds 18
        /// % and the military levy, which the program does not do yet.
        MovableSaleNonresidentPerson = "engine.movable_sale_nonresident_person" => NoticeSpec {
            label: "Продавець рухомого майна — фізична особа-нерезидент",
            kind: NoticeKind::Warning,
            condition: "Постачальник товару чи необоротного активу — нерезидент виду «Фізична \
                        особа», а програма утримання з його доходу не нараховує",
            norm: NoticeNorm::law("ПКУ", "п. 173.3, п. 173.6"),
            fix: Fix::document(
                "manual_operation",
                "Оформіть утримання ПДФО і військового збору ручною операцією Дт 631 Кт 641 / 642 і покажіть дохід у 4ДФ",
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
