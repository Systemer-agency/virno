//! A new money document and the documents it is created from «на підставі»: an invoice or a sale of
//! a customer, a purchase from a supplier (`Cap::InvoiceForPayment`, `Cap::Supply`: the payment), a
//! bank receipt (its refund), an advance report (the return of the remainder or the reimbursement
//! of the overspending). For this module's own documents as a basis there are typed factories
//! (`engine::typed::FromBasis`): a bank receipt (`DocDraft<BankReceipt>`) and an advance report
//! (`DocDraft<AdvanceReportKind>`), read by their structures.

use engine::cash::HolderKind;
use engine::prelude::*;

use engine::app::TypedDocDecl;
use engine::caps::refs::{DividendsAccrual, SupplyCustomerPaid, SupplySupplierPaid};
use engine::cash::PaidDealView;
use engine::kinds::InvoiceForPaymentPaid;
use engine::typed::{
    ByCap, CapSource, DocDraft, FieldSet, FromBasis, Link, NoFields, Ref, Remainder, Taken,
    TypedDocument, TypedRow,
};
use kernel::{CurAmount, Currency};

use super::MoneyDocSpec;
use super::shared::{BankAmount, CashAmount, MoneyShared, amount_of};
use crate::documents::advance_report::{AdvanceReportKind, AdvanceReportTotals};
use crate::documents::bank_payment::model::BankPayment;
use crate::documents::bank_receipt::model::BankReceipt;
use crate::documents::cash_expense::model::CashExpense;
use crate::documents::cash_receipt::model::CashReceipt;
use crate::documents::common::default_holder;
use crate::documents::{BANK_PAYMENT, BANK_RECEIPT, CASH_EXPENSE, CASH_RECEIPT};
use crate::model::ops::{Direction, Op};

/// The key of the total of a document of any type (`Document::totals`; by a convention of the core,
/// the document amount in its currency). A payment «на підставі» such a document takes this amount.
const SOURCE_TOTAL: &str = "total";

/// A new document gets the default money holder of the organization and what a document «на
/// підставі» gives (the operation, the counterparty and the contract, the amount, the purpose or
/// the basis).
pub(super) fn new_draft(
    ctx: &dyn engine::BoundedReads,
    s: &MoneyDocSpec,
    doc: &mut Document,
    _based_on: Option<&Document>,
) -> Result<()> {
    if s.holder_of(doc)?.is_none()
        && let Some(id) = default_holder(ctx, s.holder, &doc.org)?
    {
        set_holder(s, doc, id);
    }
    // The typed factories «на підставі» below handle the bases (`FromBasis`, registered in
    // `documents::register`); the platform runs them after this. The choice links of `doc.new` fill
    // in the contract if only one fits (`autoFill` of the `contract` field).
    Ok(())
}

/// A payment of a customer's invoice or sale, or of a supplier's purchase (a document of another
/// module, read through the core view [`PaidDealView`]): the operation `op`, the deal party and the
/// contract of the source, the bank account that its payment details name, the total, the invoice,
/// the VAT rate and the purpose.
fn from_paid_deal(
    ctx: &dyn engine::BoundedReads,
    s: &MoneyDocSpec,
    basis: &CapSource<PaidDealView>,
    op: Op,
    invoice: bool,
    amount: Amount,
    doc: &mut Document,
) -> Result<()> {
    let f = MoneyShared::F;
    let src = &basis.doc;
    s.set_op(doc, op);
    // Copies the deal party and the contract of the source (the same keys in every type).
    if let Some(cp) = basis.view.counterparty {
        doc.header.write(f.counterparty, cp);
    }
    if let Some(contract) = basis.view.contract {
        doc.header.write(f.contract, contract);
    }
    // The buyer pays to the bank account that the payment details of the invoice (sale) name
    // (`engine::cash::receiving`).
    if s.holder == HolderKind::Bank
        && op == Op::CustomerPayment
        && s.ops.contains(&op)
        && let Some(account) = basis.view.bank_account
    {
        doc.header.write(BankAmount::F.bank_account, account);
    }
    if amount.is_positive() {
        set_amount(ctx, s, doc, amount)?;
    }
    if invoice && s.has_invoice() {
        doc.header.write(f.invoice, Link::new(src.id));
    }
    // The rate of VAT is derived by the recalculation (`recalc::derive_payment_vat_rate`).
    let text = format!(
        "Оплата згідно з документом {} від {}",
        src.number,
        kernel::format_date_ua(src.date)
    );
    set_text(s, doc, text);
    Ok(())
}

/// The payment of dividends accrued by a decision of the participants, for the first participant
/// with a sum left to pay (`dividends::first_due`); a type without the operation gets nothing.
fn from_dividends(
    ctx: &dyn engine::BoundedReads,
    s: &MoneyDocSpec,
    decision: &Document,
    taken: &Taken,
    doc: &mut Document,
) -> Result<Remainder<()>> {
    if !s.ops.contains(&Op::DividendPayment) {
        return Ok(taken.whole());
    }
    let f = MoneyShared::F;
    s.set_op(doc, Op::DividendPayment);
    super::recalc::fill_fixed_item(ctx, doc, Op::DividendPayment)?;
    let due = super::dividends::first_due(ctx, decision, taken)?;
    if let Some((participant, left)) = *due.get() {
        doc.header.write(f.counterparty, Ref::new(participant));
        // «Видати» of a cash order is derived from the participant (`recalc::derive_issued_to`)
        set_amount(ctx, s, doc, left)?;
    }
    let text = format!(
        "Виплата дивідендів згідно з документом {} від {}",
        decision.number,
        kernel::format_date_ua(decision.date)
    );
    set_text(s, doc, text);
    Ok(due.map(|_| ()))
}

/// The four money documents «на підставі» documents of other modules, by their capabilities: the
/// customer pays an invoice for payment (`Cap::InvoiceForPayment`) and a sale
/// (`Cap::Supply(Customer)`), and a purchase (`Cap::Supply(Supplier)`) is paid to the supplier
/// ([`from_paid_deal`]); a decision on the dividends (`Cap::DividendsAccrual`) gives the payment to
/// a participant ([`from_dividends`]).
macro_rules! from_other_modules {
    ($($kind:ty => $spec:expr),* $(,)?) => {$(
        impl FromBasis<ByCap<InvoiceForPaymentPaid>> for $kind {
            fn from_basis(
                basis: &CapSource<PaidDealView>,
                taken: &Taken,
                ctx: &dyn engine::InteractiveReads,
                doc: &mut Document,
            ) -> Result<Remainder<()>> {
                paid_deal(ctx, &$spec, basis, Op::CustomerPayment, Deal::Invoice, taken, doc)
            }
        }
        impl FromBasis<ByCap<SupplyCustomerPaid>> for $kind {
            fn from_basis(
                basis: &CapSource<PaidDealView>,
                taken: &Taken,
                ctx: &dyn engine::InteractiveReads,
                doc: &mut Document,
            ) -> Result<Remainder<()>> {
                paid_deal(ctx, &$spec, basis, Op::CustomerPayment, Deal::Supply, taken, doc)
            }
        }
        impl FromBasis<ByCap<SupplySupplierPaid>> for $kind {
            fn from_basis(
                basis: &CapSource<PaidDealView>,
                taken: &Taken,
                ctx: &dyn engine::InteractiveReads,
                doc: &mut Document,
            ) -> Result<Remainder<()>> {
                paid_deal(ctx, &$spec, basis, Op::SupplierPayment, Deal::Supply, taken, doc)
            }
        }
        impl FromBasis<ByCap<DividendsAccrual>> for $kind {
            fn from_basis(
                basis: &CapSource<NoFields>,
                taken: &Taken,
                ctx: &dyn engine::InteractiveReads,
                doc: &mut Document,
            ) -> Result<Remainder<()>> {
                from_dividends(ctx, &$spec, &basis.doc, taken, doc)
            }
        }
    )*};
}

/// What a payment «на підставі» pays: an invoice for payment or a document of the debt (a sale,
/// a purchase).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Deal {
    Invoice,
    Supply,
}

/// What is left to pay of the deal `src` (`took` holds the posted documents that refer to it). For
/// an invoice it is its total less what the receipts that name it have paid (counted by the
/// `InvoicePayments` port). For a sale or a purchase it is the debt left on the document
/// (`engine::settlements::allocation::debt_left`: its change of the debt with the payments, the
/// returns and the adjustments that refer to it, not above the debt of its contract on `date`).
fn deal_left(
    ctx: &dyn engine::BoundedReads,
    src: &Document,
    total: Amount,
    deal: Deal,
    date: kernel::Date,
    took: &[Document],
) -> Result<Amount> {
    match deal {
        Deal::Invoice => Ok(
            (total - crate::queries::invoice_payments::paid_in(ctx, src, took)?)
                .max_of(Amount::ZERO),
        ),
        Deal::Supply => engine::settlements::allocation::debt_left(
            ctx,
            src,
            took,
            kernel::MomentBound::end_of_day(date),
        ),
    }
}

/// A payment «на підставі» a deal ([`from_paid_deal`]). If the type pays the deal by the operation
/// `op` (a receipt from the customer, a payment to the supplier), it takes what is left to pay; a
/// type without the operation uses the base as a template (its total).
fn paid_deal(
    ctx: &dyn engine::BoundedReads,
    s: &MoneyDocSpec,
    basis: &CapSource<PaidDealView>,
    op: Op,
    deal: Deal,
    taken: &Taken,
    doc: &mut Document,
) -> Result<Remainder<()>> {
    let invoice = deal == Deal::Invoice;
    let total = basis
        .doc
        .totals
        // A base without a total has nothing to pay (a blank total is zero); a damaged stored total
        // is an error that names it, not a payment of zero.
        .get_amount(SOURCE_TOTAL)?;
    if !s.ops.contains(&op) {
        from_paid_deal(ctx, s, basis, op, invoice, total, doc)?;
        return Ok(taken.whole());
    }
    let left = taken.rest(|took| deal_left(ctx, &basis.doc, total, deal, doc.date, took))?;
    from_paid_deal(ctx, s, basis, op, invoice, *left.get(), doc)?;
    Ok(left.map(|_| ()))
}

from_other_modules!(
    BankReceipt => BANK_RECEIPT,
    BankPayment => BANK_PAYMENT,
    CashReceipt => CASH_RECEIPT,
    CashExpense => CASH_EXPENSE,
);

/// Registers the factories of a money document from documents of other modules, after those from
/// its own module, in order of precedence: a document with several of the capabilities counts as an
/// invoice first, then as a sale, then as a purchase.
pub(crate) fn based_on_other_modules<K>(d: TypedDocDecl<'_, K>) -> TypedDocDecl<'_, K>
where
    K: TypedDocument
        + FromBasis<ByCap<InvoiceForPaymentPaid>>
        + FromBasis<ByCap<SupplyCustomerPaid>>
        + FromBasis<ByCap<SupplySupplierPaid>>
        + FromBasis<ByCap<DividendsAccrual>>,
{
    d.based_on::<ByCap<InvoiceForPaymentPaid>>()
        .based_on::<ByCap<SupplyCustomerPaid>>()
        .based_on::<ByCap<SupplySupplierPaid>>()
        .based_on::<ByCap<DividendsAccrual>>()
}

/// «Списання з банківського рахунку» на підставі «Надходження на банківський рахунок» refunds the
/// money received: it takes the deal party and the contract of the receipt and its amount (in the
/// currency of its bank account), and fills the purpose.
impl FromBasis<BankReceipt> for BankPayment {
    fn from_basis(
        basis: &DocDraft<BankReceipt>,
        taken: &Taken,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let f = MoneyShared::F;
        BANK_PAYMENT.set_op(doc, Op::CustomerRefund);
        // Copies the deal party and the contract (the same keys in every operation).
        let shared = MoneyShared::of(&basis.doc)?;
        if let Some(cp) = shared.counterparty {
            doc.header.write(f.counterparty, cp);
        }
        if let Some(contract) = shared.contract {
            doc.header.write(f.contract, contract);
        }
        // Takes what is left of the receipt to refund, in the currency of its bank account: the
        // amount received less the refunds already posted on its basis, of any date (no more than
        // was received is refunded under the document).
        let left = taken.rest(|took| refund_left(basis.header.amount, took))?;
        if let Some(amount) = *left.get()
            && amount.amount().is_positive()
        {
            doc.header.write_cur(BankAmount::F.amount, amount);
        }
        doc.header.write(
            f.purpose,
            format!(
                "Повернення коштів, отриманих згідно з документом {} від {}",
                basis.doc.number,
                kernel::format_date_ua(basis.doc.date)
            ),
        );
        Ok(left.map(|_| ()))
    }
}

/// What is left to refund of a receipt of `received` (for [`FromBasis<BankReceipt>`] of «Списання з
/// банківського рахунку»): the amount less the refunds to the customer among `took` (the posted
/// documents that refer to the receipt), not below zero; `None` if the receipt has no amount.
fn refund_left(received: Option<CurAmount>, took: &[Document]) -> Result<Option<CurAmount>> {
    let Some(received) = received else {
        return Ok(None);
    };
    let mut refunded = Amount::ZERO;
    for d in took.iter().filter(|d| d.doc_type == BANK_PAYMENT.code) {
        if BANK_PAYMENT.op_of(d)? != Some(Op::CustomerRefund) {
            continue;
        }
        if let Some(a) = d.header.read(BankAmount::F.amount.as_value::<Amount>())? {
            refunded += a;
        }
    }
    Ok(Some(CurAmount::new(
        (received.amount() - refunded).max_of(Amount::ZERO),
        received.currency(),
    )))
}

/// A money document на підставі «Авансовий звіт»: a receipt returns the remainder of the advance,
/// and a payment reimburses the overspending (Положення НБУ № 148, розд. II). It gets the employee,
/// the operation, the amount and the purpose (the basis of a cash order).
fn from_advance_report(
    ctx: &dyn engine::BoundedReads,
    s: &MoneyDocSpec,
    basis: &DocDraft<AdvanceReportKind>,
    doc: &mut Document,
) -> Result<()> {
    if let Some(employee) = basis.header.employee {
        doc.header.write(MoneyShared::F.employee, employee);
    }
    // The totals are amounts of the report itself, so a malformed one is an error.
    let totals_keys = AdvanceReportTotals::key_list();
    Error::check(
        basis
            .problems
            .iter()
            .filter(|p| totals_keys.contains(&p.field.as_str()))
            .cloned()
            .collect(),
    )?;
    let (op, amount) = match s.direction() {
        Direction::In => (Op::AccountableReturn, basis.totals.remainder),
        Direction::Out => (Op::AccountableIssue, basis.totals.overspent),
    };
    s.set_op(doc, op);
    super::recalc::fill_fixed_item(ctx, doc, op)?;
    if let Some(amount) = amount.filter(|a| a.is_positive()) {
        set_amount(ctx, s, doc, amount)?;
    }
    let text = format!(
        "За авансовим звітом {} від {}",
        basis.doc.number,
        kernel::format_date_ua(basis.doc.date)
    );
    set_text(s, doc, text);
    Ok(())
}

/// The four money documents на підставі «Авансовий звіт» ([`from_advance_report`]).
macro_rules! from_advance_report {
    ($($kind:ty => $spec:expr),* $(,)?) => {$(
        impl FromBasis<AdvanceReportKind> for $kind {
            fn from_basis(
                basis: &DocDraft<AdvanceReportKind>,
                taken: &Taken,
                ctx: &dyn engine::InteractiveReads,
                doc: &mut Document,
            ) -> Result<Remainder<()>> {
                from_advance_report(ctx, &$spec, basis, doc)?;
                Ok(taken.whole())
            }
        }
    )*};
}

from_advance_report!(
    BankReceipt => BANK_RECEIPT,
    BankPayment => BANK_PAYMENT,
    CashReceipt => CASH_RECEIPT,
    CashExpense => CASH_EXPENSE,
);

/// Sets the holder of a document of the type.
fn set_holder(s: &MoneyDocSpec, doc: &mut Document, id: Id) {
    match s.holder {
        HolderKind::Bank => doc.header.write(BankAmount::F.bank_account, Ref::new(id)),
        HolderKind::Cash => doc.header.write(CashAmount::F.cash_desk, Ref::new(id)),
    }
}

/// Sets the amount of a document of the type to the number from the source, in the currency of the
/// holder: a payment of a document is in the document's currency, and the contract of the payment
/// is in the currency of the holder (the checks reject any other).
fn set_amount(
    ctx: &dyn engine::BoundedReads,
    s: &MoneyDocSpec,
    doc: &mut Document,
    amount: Amount,
) -> Result<()> {
    // saturate: a draft without an amount is in hryvnias
    let currency = amount_of(ctx, s, doc)?.map_or(Currency::UAH, |a| a.currency());
    doc.header
        .write_cur(s.amount_field(), CurAmount::new(amount, currency));
    Ok(())
}

/// The text of a document «на підставі»: the purpose of a payment instruction, the basis of a
/// cash order.
fn set_text(s: &MoneyDocSpec, doc: &mut Document, text: String) {
    let f = MoneyShared::F;
    match s.holder {
        HolderKind::Bank => doc.header.write(f.purpose, text),
        HolderKind::Cash => doc.header.write(f.basis, text),
    }
}
