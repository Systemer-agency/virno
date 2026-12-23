//! Payments to a budget that a module settles itself: the tax payment of `mod-cash`
//! (`cash.bank_payment`, «Сплата податків і зборів») and the module that keeps the settlements for
//! some taxes.
//!
//! Local taxes and fees are paid to the budget of the territorial community where the object is
//! (п. 266.9.1, п. 287.3, пп. 267.8.2 ПКУ), so their payment names the community. The local taxes
//! module adds what it needs to the payment as an **extension** of the documents with
//! [`TaxPaymentBank`]: its field «Громада», the check of that field and the movement of its
//! register of settlements with the budget. The payment asks only one service of that module, the
//! optional point [`BudgetPayee`]: the payee of the payment (the Treasury account of the
//! community). `mod-cash` knows nothing about communities: without the module the payment has no
//! such field and no such payee.

use kernel::Amount;

use crate::accounting::caps::Cap;
use crate::accounting::cash::HolderKind;
use crate::catalog::CatalogItem;
use crate::document::Document;
use crate::error::Result;
use crate::kinds::Tax;
use crate::typed::{DocFields, FieldEnum, Ref};

/// The header field of the tax payment with the territorial community of a local tax (a field of
/// the `mod-localtax` extension).
pub const COMMUNITY_FIELD: &str = "community";

/// Payee details of a tax payment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaxPayee {
    pub name: String,
    pub code: String,
    pub iban: String,
}

/// A bank payment's operation as [`TaxPaymentView`] reads it: only «Сплата податків і зборів»; any
/// other operation of the payment reads as blank.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TaxPaymentOp {
    #[value(code = crate::accounting::cash::OP_TAX_PAYMENT, label = "Сплата податків і зборів")]
    TaxPayment,
}

/// What a module that settles a tax reads from a bank payment ([`TaxPaymentBank`]): whether it is a
/// payment of a tax ([`TaxPaymentOp`]), its amount in the account currency and the tax paid.
/// `App::build` checks that every document type with `Cap::MoneyPayment(Bank)` has these fields of
/// the same kind.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct TaxPaymentView {
    #[field(label = "Вид операції")]
    pub operation: Option<TaxPaymentOp>,
    #[field(label = "Сума", default)]
    pub amount: Amount,
    #[field(label = "Податок")]
    pub tax: Option<Ref<Tax>>,
}

crate::cap_kind!(
    /// A bank payment seen through [`TaxPaymentView`]: the target of the extension of a module that
    /// settles the taxes it pays (`mod-localtax`: the community of a local tax).
    pub TaxPaymentBank = Cap::MoneyPayment(HolderKind::Bank), view = TaxPaymentView
);

/// The payee of a payment of a tax the module settles itself (`tax` is the item of the payment's
/// `tax` catalog). An optional extension point: without it the payee is taken from the details of
/// the `tax` catalog.
#[engine_macros::scoped]
pub trait BudgetPayee: Send + Sync {
    /// The payee of the payment of `tax` when no counterparty is chosen. `None` if the module does
    /// not know it; the details of the `tax` catalog are used then.
    fn payee(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        doc: &Document,
        tax: &CatalogItem,
    ) -> Result<Option<TaxPayee>>;

    /// Whether the module's own data settle the payee even without full details (a payment to the
    /// budget of a community); if so, the check «вкажіть отримувача» is not applied.
    fn payee_known(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        doc: &Document,
        tax: &CatalogItem,
    ) -> Result<bool>;
}
