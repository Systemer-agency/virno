//! «Вимога про повернення переплати» as a structure:
//! the header [`RefundDemandHeader`] and its totals [`RefundDemandTotals`].

use engine::kinds::{Contract, Counterparty};
use engine::prelude::*;
use engine::settlements::Side;
use engine::typed::{DocFields, DocTotals, Ref};
use kernel::CurAmount;

use crate::documents::fields;

engine::document_kind!(
    /// «Вимога про повернення переплати».
    pub RefundDemand = "trade.refund_demand"
);
engine::typed_document!(RefundDemand => header = RefundDemandHeader, totals = RefundDemandTotals);

/// The header of «Вимога про повернення переплати»: the buyer, their contract in a foreign
/// currency, the part of the overpayment returned in money (in the contract currency), the party's
/// document and the refund details. One party's document is enough (the buyer's demand, our letter
/// or an agreement).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct RefundDemandHeader {
    #[field(label = "Покупець", party(settles))]
    pub counterparty: Ref<Counterparty>,
    #[field(
        label = "Договір",
        ctor = fields::deal_contract(Self::F.counterparty.name(), Side::Customer),
        hint = "Договір з покупцем в іноземній валюті, за яким є переплата"
    )]
    pub contract: Ref<Contract>,
    /// The part of the overpayment returned in money, in the contract currency.
    #[field(
        label = "Сума у валюті договору",
        hint = "Частина переплати, яку повертають грошима, а не зараховують у наступну поставку",
        currency_of = Self::F.contract
    )]
    pub cur_amount: CurAmount,
    /// The document by which the parties determined that the overpayment is returned in money.
    #[field(
        label = "Документ сторони",
        hint = "Вимога покупця, наш лист або угода сторін: номер і дата. Досить документа однієї сторони"
    )]
    pub party_document: Option<String>,
    #[field(
        label = "Реквізити для повернення",
        hint = "Рахунок покупця (IBAN або номер рахунку, SWIFT, банк), на який повертають переплату"
    )]
    pub refund_details: Option<String>,
}

/// The totals of a demand: its amount in the contract currency.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct RefundDemandTotals {
    #[field(no_meta, default)]
    pub total: Amount,
}
