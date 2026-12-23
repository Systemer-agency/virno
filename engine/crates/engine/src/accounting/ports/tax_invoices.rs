//! The port of the tax invoices that an organization issued, with their status in the Unified
//! Register of Tax Invoices (ЄРПН, п. 201.10 ПКУ). It serves a module that shows the tax invoices
//! of its own documents (the tax invoice of type 11 for a day's Z-reports in the Z-report journal
//! of the retail module). This module also declares the port of the supplier's tax invoices
//! registered on a purchase ([`PurchaseTaxInvoices`]): the purchase module uses it to warn on a
//! return that an adjustment to an old tax invoice can no longer be registered (п. 192.1 абз. 2
//! ПКУ), and the money module to give the same warning on a refund of a prepayment.
//!
//! The tax invoices and the register belong to the VAT module, which provides the port
//! (`app.provide::<dyn IssuedTaxInvoices>(…)`); a consumer asks
//! `ctx.port::<dyn IssuedTaxInvoices>()` without depending on that crate or naming its documents
//! and methods. Without a provider the lookup returns `None`: there are no tax invoices.

use std::collections::BTreeMap;

use kernel::{Amount, Date, Id, Qty, VatCreditCoef};

use crate::document::Document;
use crate::error::Result;
use crate::kinds::{Contract, Counterparty};
use crate::notice::Notice;
use crate::posting::PostingReads;
use crate::typed::Ref;

/// A tax invoice issued by the organization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssuedTaxInvoice {
    pub id: Id,
    pub date: Date,
    pub number: String,
    /// The recipient (the counterparty of the header).
    pub counterparty: Option<Id>,
    /// The state in ЄРПН (`REGISTERED`, `NOT_SUBMITTED` …), when the invoice is among the issued
    /// documents of its month.
    pub erpn_status: Option<String>,
}

/// The tax invoices of an organization.
#[engine_macros::scoped]
pub trait IssuedTaxInvoices: Send + Sync {
    /// The tax invoices of `org` dated `from..=to`, not marked for deletion, in the order of the
    /// document list.
    fn tax_invoices(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        from: Date,
        to: Date,
    ) -> Result<Vec<IssuedTaxInvoice>>;

    /// The last day on which an adjustment to a tax invoice dated `invoice_date` can still be
    /// registered: «не може бути зареєстрований … пізніше 1095 календарних днів з дати складання
    /// податкової накладної» (п. 192.1 абз. 2 ПКУ), taken from the dated norm of the VAT module on
    /// the date of the invoice. The retail module asks for it on a return of goods from an earlier
    /// day.
    fn adjustment_last_day(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        invoice_date: Date,
    ) -> Result<Date>;
}

/// The supplier's tax invoices registered on a purchase, as the VAT module judges them for a
/// return of its goods.
#[engine_macros::scoped]
pub trait PurchaseTaxInvoices: Send + Sync {
    /// Warnings for a return, dated `on`, of goods from the purchase `purchase`, about the
    /// adjustments to its posted tax invoices (linked by their purchase field or «на підставі» it):
    /// an adjustment that can no longer be registered, «не може бути зареєстрований … пізніше 1095
    /// календарних днів з дати складання податкової накладної» (п. 192.1 абз. 2 ПКУ), or one whose
    /// term of registration ends earlier than usual. The notices come from the catalogue of the VAT
    /// module, with its action; empty if there is nothing to warn about.
    fn return_warnings(
        &self,
        ctx: &dyn PostingReads,
        purchase: &Id,
        on: Date,
    ) -> Result<Vec<Notice>>;

    /// Warnings for a refund dated `on` of a prepayment that the supplier `supplier` returns to
    /// `org` under the contract `contract`. They concern the adjustments to the supplier's tax
    /// invoices for the prepayment whose credit the refund reduces (line 15): one that can no
    /// longer be registered (п. 192.1 абз. 2 ПКУ; line 15 follows the norm, Порядок № 21 розд. V
    /// п. 4 пп. 4; the tax authority advises otherwise) or one whose term ends earlier than usual.
    /// The notices come from the catalogue of the VAT module; empty if there is nothing to warn
    /// about.
    fn refund_warnings(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        supplier: &Ref<Counterparty>,
        contract: Option<&Ref<Contract>>,
        on: Date,
    ) -> Result<Vec<Notice>>;

    /// The part of the return to the supplier `ret` that is the buyer's own supply rather than a
    /// correction of the tax credit. The return is under the contract `contract` with the supplier
    /// `counterparty` (its `gross` with VAT and `vat` in hryvnias). This part is the goods of tax
    /// invoices whose adjustment can no longer be registered (п. 192.1 абз. 2 ПКУ), when the option
    /// of the VAT module treats such a return as a supply (пп. 14.1.191 ПКУ; the position of the
    /// ДПС). The result is `(gross, VAT)`; `None` if the whole return corrects the credit.
    fn buyer_supply(
        &self,
        ctx: &dyn PostingReads,
        ret: &Document,
        party: (Id, Id),
        gross: Amount,
        vat: Amount,
    ) -> Result<Option<(Amount, Amount)>>;

    /// The goods that `org` bought up to and including `through` whose input VAT the liabilities of
    /// п. 198.5 ПКУ compensated at the purchase: the rows with an item in the posted tax invoices
    /// of the supplier marked «Лише у звільнених від оподаткування операціях» or «Лише в операціях,
    /// що не є об'єктом оподаткування», giving per item `(date of the invoice, quantity)` in date
    /// order. Using them in an untaxed supply does not charge the liabilities again
    /// ([`crate::accounting::vat::compensated`]). Covers the goods `items` only: the invoices are
    /// found by the key of their rows, without reading every invoice of the organization.
    fn compensated_goods(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        through: Date,
        items: &[Id],
    ) -> Result<BTreeMap<Id, Vec<(Date, Qty)>>>;

    /// Whether the purchase `purchase` has no posted tax invoice of the supplier (by its purchase
    /// field or «на підставі» it). Its VAT is then not in the tax credit yet (п. 198.6 ПКУ), which
    /// calls for the warning ([`crate::accounting::vat::compensated::pending_credit_warning`]).
    fn without_credit(&self, ctx: &dyn PostingReads, purchase: &Id) -> Result<bool>;

    /// The purchase whose tax credit the document `doc` decides ([`Self::purchase_credit`]). A
    /// registration of the supplier's tax invoice names the purchase in its purchase field, or else
    /// is entered «на підставі» it; the credit of the purchase is read by the same link. `None` if
    /// `doc` is not such a registration (another document is judged by its «на підставі»,
    /// [`crate::accounting::vat::compensated::cover_dependents`]).
    fn credit_purchase(&self, ctx: &dyn PostingReads, doc: &Document) -> Result<Option<Id>>;

    /// The tax credit of the purchase `purchase` as given by its posted tax invoice of the supplier
    /// (linked by its purchase field or «на підставі» it): none yet, registered in ЄРПН on a date,
    /// or marked for a use in which its liabilities of п. 198.5 / 199.1 ПКУ are charged at the
    /// purchase ([`PurchaseCredit`]). The units of a purchase that the stock wrote off under FIFO
    /// are classed by it ([`crate::accounting::vat::compensated`]), and the liabilities of an
    /// untaxed use of goods that have no credit yet wait for it.
    fn purchase_credit(&self, ctx: &dyn PostingReads, purchase: &Id) -> Result<PurchaseCredit>;

    /// The date on which the supplier drew up the incoming tax invoice `invoice`, that is, the
    /// first event of the supply it is drawn up on (п. 201.10 ПКУ); `None` if `invoice` is not an
    /// incoming tax invoice of the module. An assignment of the right to the goods of an advance
    /// compensates only the credit of the invoices on that advance drawn up no later than the
    /// assignment.
    fn supplier_date(&self, ctx: &dyn PostingReads, invoice: &Id) -> Result<Option<Date>>;

    /// When to charge the liabilities of п. 198.5 ПКУ on goods used in an untaxed supply before the
    /// right to their tax credit arose: the option of the VAT module on `on`
    /// ([`CompensatingTiming`]).
    fn compensating_timing(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        org: &Id,
        on: Date,
    ) -> Result<CompensatingTiming>;

    /// Whether a single tax payer that is not a VAT payer charges the recipient's VAT on the
    /// services of a nonresident (п. 208.2 ПКУ): the option of the VAT module on `on`
    /// (`vat.singleTaxNonresidentServices` = `RECIPIENT_VAT`), read by its owner (one structure of
    /// the section).
    fn recipient_vat_on_nonresident_services(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        org: &Id,
        on: Date,
    ) -> Result<bool>;

    /// The notice on a purchase of a nonresident's services by a single tax payer that is not a VAT
    /// payer, when the option of the VAT module on `on` charges no recipient's VAT. It is a notice
    /// from the catalogue of the VAT module whose action is that option; `None` if the option
    /// charges the VAT ([`Self::recipient_vat_on_nonresident_services`]).
    fn nonresident_services_without_vat(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        org: &Id,
        on: Date,
    ) -> Result<Option<Notice>>;
}

/// The tax credit of a purchase ([`PurchaseTaxInvoices::purchase_credit`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PurchaseCredit {
    /// No posted tax invoice of the supplier: no right to the credit yet (п. 198.6 ПКУ).
    None,
    /// The tax invoice that gives the right to the credit from `registered`: its registration in
    /// ЄРПН, or the date of its document when that is earlier (registered in time next month, the
    /// credit is of the month it is drawn up in, п. 198.6 ПКУ).
    Registered { registered: Date },
    /// Marked «Лише у звільнених від оподаткування операціях» or «Лише в операціях, що не є
    /// об'єктом оподаткування»: its liabilities were charged on the date of the purchase.
    Compensated,
    /// Marked «Частково в оподатковуваних операціях» (ст. 199 ПКУ): `invoice` and the share of
    /// the taxable supplies its liabilities of п. 199.1 left.
    Mixed {
        invoice: Id,
        taxable_share: VatCreditCoef,
    },
}

/// When the liabilities of п. 198.5 ПКУ of goods used in an untaxed supply before the tax
/// invoice of their purchase was registered are charged (policy option
/// `vat.compensatingLiabilityTiming`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CompensatingTiming {
    /// The default (`CREDIT_RIGHT`; ЗІР 101.06 № 41102, 101.14 № 35191, 101.13 № 40501, 101.16
    /// № 43239): in the period when the right to the credit arose, that is, when the tax invoice
    /// was registered; if it is never registered, the liabilities are not charged.
    #[default]
    CreditRight,
    /// `USE_DATE`: on the date of the use, regardless of the credit (the letter of п. 198.5
    /// абз. 9).
    UseDate,
}
