//! Views of other modules' documents by their capabilities. A module reads another module's
//! document through these core structures, never through that module's own structure: the bank and
//! cash documents of `mod-cash` with [`Cap::MoneyReceipt`] / [`Cap::MoneyPayment`]
//! ([`MoneyDocView`]), the deal that a payment «на підставі» settles ([`PaidDealView`]), and the
//! deal party and contract of a supply, a return or a VAT first event ([`DealView`]). A view is
//! read through the marker of a capability that names it
//! (`engine::caps::refs::SupplySupplierDeal`), and `App::build` checks that every document type
//! with a marker's capability has the fields of its view, of the same kind and reference
//! (`platform::declare::cap_view`). So a module that declares the capability on a document without
//! them, or renames a field, gets a build error, not a blank read.

use kernel::Amount;

use super::{HolderKind, HolderRef};
use crate::accounting::caps::Cap;
use crate::document::Document;
use crate::error::Result;
use crate::kinds::{BankAccount, CashDesk, Contract, Counterparty};
use crate::platform::app::App;
use crate::typed::{DocFields, FieldSet, Ref};

/// The fields that every money receipt and payment has: the amount in its holder's currency and the
/// deal it settles (blank for an operation without a counterparty, such as a bank fee or a transfer
/// between own accounts).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct MoneyDocView {
    #[field(label = "Сума", default)]
    pub amount: Amount,
    /// The deal party (`party(settles)`): every type with the capability declares this field as its
    /// deal party (`platform::declare::cap_view`, D05).
    #[field(label = "Контрагент", party(settles))]
    pub counterparty: Option<Ref<Counterparty>>,
    #[field(label = "Договір")]
    pub contract: Option<Ref<Contract>>,
}

/// The deal that another module's document gives the payment entered «на підставі» it (a customer
/// invoice for payment or sale, a supplier purchase: `Cap::InvoiceForPayment`, `Cap::Supply`; the
/// markers `InvoiceForPaymentPaid`, `SupplyCustomerPaid`, `SupplySupplierPaid`): the deal party and
/// the contract (under the same keys in every type, which `App::build` requires of every type with
/// the capability) and the bank account named in its payment details, which a type may lack (the
/// markers declare it optional; it then reads blank).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct PaidDealView {
    /// The deal party (`party(settles)`, D05 as [`MoneyDocView`]).
    #[field(label = "Контрагент", party(settles))]
    pub counterparty: Option<Ref<Counterparty>>,
    #[field(label = "Договір")]
    pub contract: Option<Ref<Contract>>,
    #[field(label = HolderKind::Bank.label())]
    pub bank_account: Option<Ref<BankAccount>>,
}

/// The deal of another module's document by its capability (`engine::typed::ByCap`, the `…Deal`
/// markers of `engine::caps::refs`): the deal party and contract of a supply (`Cap::Supply`), a
/// return (`Cap::SupplyReturn`), a VAT first event (`Cap::VatFirstEvent`) or a document with input
/// VAT (`Cap::VatInput`). The keys are the same in every type, and `App::build` requires them of
/// every type with one of these capabilities. Blank in a document without a contract (a payment
/// without a counterparty).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DealView {
    /// The deal party (`party(settles)`, D05 as [`MoneyDocView`]).
    #[field(label = "Контрагент", party(settles))]
    pub counterparty: Option<Ref<Counterparty>>,
    #[field(label = "Договір")]
    pub contract: Option<Ref<Contract>>,
}

/// The holder of a bank document ([`HolderKind::Bank`]).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct BankHolderView {
    #[field(label = HolderKind::Bank.label())]
    pub bank_account: Option<Ref<BankAccount>>,
}

/// The holder of a cash document ([`HolderKind::Cash`]).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct CashHolderView {
    #[field(label = HolderKind::Cash.label())]
    pub cash_desk: Option<Ref<CashDesk>>,
}

/// A money document read through its view: its kind of holder, the holder and the fields of
/// [`MoneyDocView`].
#[derive(Debug, Clone, PartialEq)]
pub struct MoneyDoc {
    /// A receipt (`true`) or a payment.
    pub receipt: bool,
    pub kind: HolderKind,
    pub holder: Option<HolderRef>,
    pub view: MoneyDocView,
}

/// The money capability of a document type (`None` if it is not a money document).
fn money_cap(app: &App, doc_type: &str) -> Option<(bool, HolderKind)> {
    [HolderKind::Bank, HolderKind::Cash]
        .into_iter()
        .flat_map(|k| [(true, k), (false, k)])
        .find(|&(receipt, kind)| {
            let cap = if receipt {
                Cap::MoneyReceipt(kind)
            } else {
                Cap::MoneyPayment(kind)
            };
            app.document_has(doc_type, cap)
        })
}

/// The money document `doc` through its view (`None` if the type is not a money receipt or
/// payment). The fields are read as posting reads them, so a malformed value is an error.
pub fn money_doc(app: &App, doc: &Document) -> Result<Option<MoneyDoc>> {
    let Some((receipt, kind)) = money_cap(app, &doc.doc_type) else {
        return Ok(None);
    };
    let holder = match kind {
        HolderKind::Bank => BankHolderView::read(&doc.header)?
            .bank_account
            .map(HolderRef::from),
        HolderKind::Cash => CashHolderView::read(&doc.header)?
            .cash_desk
            .map(HolderRef::from),
    };
    Ok(Some(MoneyDoc {
        receipt,
        kind,
        holder,
        view: MoneyDocView::read(&doc.header)?,
    }))
}
