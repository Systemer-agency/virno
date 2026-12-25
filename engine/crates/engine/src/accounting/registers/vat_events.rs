//! `vat_events` holds the VAT events that the VAT accounting of the modules is built from
//! (shipments, payments, returns and the special events; each event value names its norm), per
//! counterparty, contract, direction and event.

use kernel::Amount;

use crate::kinds::{Contract, Counterparty};
use crate::platform::ledger::registers::RegisterDef;
use crate::typed::{FieldEnum, Ref, RegisterRecord};

/// The direction of a VAT event (the dimension `direction` of `vat_events`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VatDirection {
    /// Tax liabilities of a supply.
    #[value(code = "OUT", label = "Податкові зобов'язання (постачання)")]
    Out,
    /// A tax credit of a purchase.
    #[value(code = "IN", label = "Податковий кредит (придбання)")]
    In,
}

/// The event of `vat_events` (the dimension `event`): each value names its norm.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VatEventKind {
    #[value(code = "SHIPMENT", label = "Відвантаження")]
    Shipment,
    #[value(code = "PAYMENT", label = "Оплата")]
    Payment,
    #[value(code = "RETURN", label = "Повернення")]
    Return,
    #[value(
        code = "MIN_BASE",
        label = "Мінімальна база оподаткування (п. 188.1 ПКУ)"
    )]
    MinBase,
    #[value(code = "CONDITIONAL", label = "Нарахування ПЗ за п. 198.5 ПКУ")]
    Conditional,
    // The operation that is not an object of the tax.
    #[value(
        code = crate::core_catalogs::VAT_EVENT_NOT_OBJECT,
        label = "Не є об'єктом оподаткування (ст. 196, п. 186.2–186.3 ПКУ)"
    )]
    NotObject,
    #[value(
        code = "NOT_OBJECT_USE",
        label = "Використання в неоподатковуваних операціях (пп. «а» п. 198.5 ПКУ)"
    )]
    NotObjectUse,
    #[value(
        code = "PARTIAL_USE",
        label = "Часткове використання в оподатковуваних операціях (ст. 199 ПКУ)"
    )]
    PartialUse,
    /// Goods, services or a non-current asset whose VAT was included in the tax credit and that are
    /// used in supplies exempt from VAT (пп. «б» п. 198.5 ПКУ). The compensating liabilities are
    /// charged on the base of п. 189.1 ПКУ, with a consolidated tax invoice of type 09, code 1
    /// (Порядок № 1307, п. 8, 11). The sources are a sale of a non-current asset or of goods at the
    /// rate «Звільнено» (`mod-assets`, `mod-trade`) and a free transfer to a charitable
    /// organization (`mod-inventory`). Not a first event.
    #[value(
        code = "EXEMPT_USE",
        label = "Використання у звільнених від оподаткування операціях (пп. «б» п. 198.5 ПКУ)"
    )]
    ExemptUse,
    /// An increase of the compensation of a supply already made (п. 192.1 ПКУ: a calculation of
    /// adjustment of the tax liabilities follows): the adjustment of a sale (`mod-trade`), or a
    /// sale by an agent above the price of the transfer (`mod-consignment`). The cover of a
    /// contract and the VAT of a payment count it as a shipment.
    #[value(
        code = "PRICE_INCREASE",
        label = "Збільшення ціни постачання (п. 192.1 ПКУ)"
    )]
    PriceIncrease,
    /// A liquidation of a fixed asset by the decision of the payer (п. 189.9 ПКУ): a supply at the
    /// ordinary price, not below the carrying amount, and without a buyer; it takes a tax invoice
    /// of type 05 with the conditional ІПН 400000000000 (Порядок № 1307, п. 8, 12). Written by
    /// «Вибуття необоротних активів» (`mod-assets`); not a first event.
    #[value(
        code = "ASSET_LIQUIDATION",
        label = "Ліквідація основних засобів за рішенням платника (п. 189.9 ПКУ)"
    )]
    AssetLiquidation,
    /// A tax credit without a tax invoice, on a transport ticket, a hotel bill, a bill for
    /// communications or for metered services, or a cash receipt within 200 грн a day without VAT
    /// (п. 201.11 ПКУ). It is recognized on the date of the document that writes it (an advance
    /// report of an accountable person, `mod-cash`); `attrs` name the source document
    /// (`vatDocument`, `docNumber`, `docDate`, `base`, and `fiscalNumber` for a receipt). Not a
    /// first event: no tax invoice is expected; the VAT return takes it to line 10 and the register
    /// of п. 201.11-1 ПКУ lists it (`mod-vat`, `vat.register_credit_documents`).
    #[value(
        code = "CREDIT_DOCUMENT",
        label = "Податковий кредит без податкової накладної (п. 201.11 ПКУ)"
    )]
    DocumentCredit,
    /// The money a buyer paid to a payment agent of the seller (a payment aggregator, a delivery
    /// service collecting cash on delivery): the buyer's obligation is settled (ЦКУ ст. 1000 —
    /// the agent acts for the seller), but the money is not yet credited to the seller's account,
    /// so it is no first event (п. 187.1 «а» ПКУ — «дата зарахування коштів … на рахунок платника
    /// податку»). The cover holds it apart from the payments
    /// ([`crate::accounting::vat::cover::Cover::hold`]): a shipment settled with it is the first
    /// event of its whole amount. Written by «Оплата через платіжного агента» and «Звіт служби
    /// доставки» (`mod-retail`).
    #[value(
        code = "AGENT_HELD",
        label = "Оплата покупця платіжному агенту (кошти ще не зараховано на рахунок продавця)"
    )]
    AgentHeld,
    /// Buyers' money that a payment agent credited to the seller's account (п. 187.1 «а» ПКУ). What
    /// the agent held and no shipment settled becomes a payment, a first event on the date of the
    /// crediting, for the contract value the buyer paid; the fee the agent withheld does not lower
    /// the base (п. 188.1) ([`crate::accounting::vat::cover::Cover::credit`]). Written by
    /// «Надходження від платіжного агента» (`mod-retail`).
    #[value(
        code = "AGENT_CREDIT",
        label = "Зарахування коштів покупця від платіжного агента"
    )]
    AgentCredit,
    /// A write-off of the payable to a supplier to the income of 717 (the limitation period has
    /// passed — ЦКУ ст. 257): the amount with VAT, no VAT of its own. What becomes of the tax
    /// credit of the unpaid purchase is decided by the option `vat.payableWriteOffLiability`
    /// (`mod-vat`). Written by «Ручна операція» (Дт 631 Кт 717). Not a first event.
    #[value(
        code = "PAYABLE_WRITE_OFF",
        label = "Списання кредиторської заборгованості на дохід (717)"
    )]
    PayableWriteOff,
}

/// A record of the register `vat_events`: the amount with VAT, the VAT and the rate (in basis
/// points) of a VAT event per counterparty, contract, direction and event. The definition of
/// the register is generated from it.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(code = "vat_events", label = "Події ПДВ", turnover)]
pub struct VatEventRecord {
    #[dim(label = "Контрагент")]
    pub counterparty: Option<Ref<Counterparty>>,
    #[dim(label = "Договір")]
    pub contract: Option<Ref<Contract>>,
    #[dim(label = "Напрям")]
    pub direction: VatDirection,
    #[dim(label = "Подія")]
    pub event: VatEventKind,
    /// The invoice for payment that the event belongs to. The first event is counted by the invoice
    /// that a payment or a supply refers to, or by the contract if the field is empty
    /// ([`crate::accounting::vat::cover`]).
    #[dim(label = "Рахунок на оплату")]
    pub invoice: Option<crate::typed::AnyDocRef>,
    #[resource(label = "Сума з ПДВ")]
    pub amount_with_vat: Amount,
    #[resource(label = "ПДВ")]
    pub vat_amount: Amount,
    #[resource(label = "Ставка ПДВ", basis_points)]
    pub rate_bp: i64,
}

/// The definition of the `vat_events` register (generated from [`VatEventRecord`]).
pub(super) fn def() -> RegisterDef {
    VatEventRecord::register_def()
}
