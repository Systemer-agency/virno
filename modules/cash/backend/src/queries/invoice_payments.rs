//! What receipts of money have paid on the invoices for payment to customers
//! (`Cap::InvoiceForPayment`). One convention serves the whole program: the matching of a bank
//! statement (how much of an invoice is left to pay, [`crate::statement::matcher`]) and the port
//! `engine::ports::InvoicePayments` (the signal and the report «Рахунки покупцям без оплати» of the
//! trade module).
//!
//! A posted «Надходження на банківський рахунок» or «Прибутковий касовий ордер» pays an invoice if
//! its field «Рахунок на оплату» names the invoice or, when the field is blank, if it was entered
//! on the basis of the invoice. Only a receipt from the invoice's payer counts, and only into a
//! bank account or a cash desk in the currency of the invoice's contract, so the hryvnia equivalent
//! of a receipt is never compared with a total in dollars. A payment without a reference, an offset
//! and a refund of a payment pay no invoice: the program does not guess which invoice the money is
//! for.

use std::collections::HashMap;

use crate::documents::money_common::shared::MoneyShared;
use engine::cash::PaidDealView;
use engine::cash::{Holder, HolderKind};
use engine::prelude::*;
use engine::typed::TypedRow;

use crate::documents::money_common::INVOICE_FIELD;

/// An invoice whose payments are counted: its buyer and the currency of its contract.
pub(crate) struct PaidInvoice {
    pub id: Id,
    pub buyer: Option<Id>,
    pub currency: String,
}

/// What the receipts of `org` dated through `to` (`None` means every date) paid on each of
/// `invoices`, in the invoice currency; an invoice with no payment is absent.
pub(crate) fn paid_of<'a>(
    ctx: &ReadCtx<'_>,
    org: &Id,
    invoices: impl IntoIterator<Item = &'a PaidInvoice>,
    to: Option<Date>,
) -> Result<HashMap<Id, Amount>> {
    let mut paid: HashMap<Id, Amount> = HashMap::new();
    let by_id: HashMap<Id, &PaidInvoice> = invoices.into_iter().map(|i| (i.id, i)).collect();
    if by_id.is_empty() {
        return Ok(paid);
    }
    let receipts = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![
            crate::documents::BANK_RECEIPT.code.into(),
            crate::documents::CASH_RECEIPT.code.into(),
        ]),
        to,
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ..Default::default()
    })?;
    add_paid(ctx, org, &by_id, receipts, &mut paid)?;
    Ok(paid)
}

/// Adds to `paid` what each of `receipts` paid on the invoices `by_id`, by the accepted convention:
/// a receipt pays the invoice in its field «Рахунок на оплату», otherwise its base document; it
/// must come from the invoice's payer and go into a holder in the invoice currency.
fn add_paid(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    by_id: &HashMap<Id, &PaidInvoice>,
    receipts: Vec<Document>,
    paid: &mut HashMap<Id, Amount>,
) -> Result<()> {
    let mut holder_currency: HashMap<Id, String> = HashMap::new();
    for d in receipts {
        // The invoice of the header, otherwise the document it was entered on the basis of.
        let invoice = d.header.get_id(INVOICE_FIELD)?.or(d.based_on);
        let Some(inv) = invoice.as_ref().and_then(|id| by_id.get(id)) else {
            continue;
        };
        let payer = d.header.read(MoneyShared::F.counterparty)?.map(|r| r.id());
        if inv.buyer.is_some() && inv.buyer != payer {
            continue;
        }
        let kind = if d.doc_type == crate::documents::CASH_RECEIPT.code {
            HolderKind::Cash
        } else {
            HolderKind::Bank
        };
        let Some(holder) = d.header.get_id(kind.field())? else {
            continue;
        };
        let currency = match holder_currency.get(&holder) {
            Some(c) => c.clone(),
            None => {
                let c =
                    Holder::load(ctx, kind, org, engine::cash::HolderRef::new(holder))?.currency;
                holder_currency.insert(holder, c.clone());
                c
            }
        };
        if currency != inv.currency {
            continue;
        }
        let amount = match d.header.get("amount") {
            Some(Value::String(s)) => stored_amount(s, "сума оплати рахунку")?,
            _ => continue,
        };
        *paid.entry(inv.id).or_insert(Amount::ZERO) += amount;
    }
    Ok(())
}

/// The invoices for payment of `org` (without the deletion mark), each with its buyer and the
/// currency of its contract (UAH if there is no contract).
pub(crate) fn invoices(ctx: &ReadCtx<'_>, org: &Id) -> Result<Vec<(Document, PaidInvoice)>> {
    let types = ctx.app().documents_with(Cap::InvoiceForPayment);
    if types.is_empty() {
        return Ok(Vec::new());
    }
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(types),
        include_deleted: Some(false),
        ..Default::default()
    })?;
    let mut contract_currency: HashMap<Id, String> = HashMap::new();
    let mut out = Vec::with_capacity(docs.len());
    for d in docs {
        let paid = paid_invoice(ctx, &d, &mut contract_currency)?;
        out.push((d, paid));
    }
    Ok(out)
}

/// The invoice `d` whose payments are counted: its buyer and the currency of its contract (UAH
/// without one). `contract_currency` caches the currencies of the contracts read so far.
fn paid_invoice(
    ctx: &dyn engine::BoundedReads,
    d: &Document,
    contract_currency: &mut HashMap<Id, String>,
) -> Result<PaidInvoice> {
    // The deal party and the contract of an invoice of any module: the keys of the capability
    // (`engine::cash::PaidDealView`).
    let deal = PaidDealView::F;
    let currency = match d.header.read(deal.contract)?.map(|r| r.id()) {
        None => engine::info::UAH.to_string(),
        Some(c) => match contract_currency.get(&c) {
            Some(code) => code.clone(),
            None => {
                let code = engine::fx::contract_currency(ctx, &c)?;
                contract_currency.insert(c, code.clone());
                code
            }
        },
    };
    Ok(PaidInvoice {
        id: d.id,
        buyer: d.header.read(deal.counterparty)?.map(|r| r.id()),
        currency,
    })
}

/// The provider of the port `engine::ports::InvoicePayments`.
pub struct InvoicePaymentsPort;

impl engine::ports::InvoicePayments for InvoicePaymentsPort {
    fn paid(&self, ctx: &ReadCtx<'_>, org: &Id, to: Date) -> Result<HashMap<Id, Amount>> {
        let invoices = invoices(ctx, org)?;
        paid_of(ctx, org, invoices.iter().map(|(_, i)| i), Some(to))
    }

    /// Sums what the receipts that name the invoice paid, by the same convention. They name it in
    /// the field «Рахунок на оплату» or «на підставі» (found through the core's index of links).
    fn paid_for(&self, ctx: &ReadCtx<'_>, invoice: &Document) -> Result<Amount> {
        let mut docs: Vec<Document> = Vec::new();
        let mut seen: Vec<Id> = Vec::new();
        for e in engine::links::index::referring(ctx, &invoice.id)? {
            if seen.contains(&e.doc) {
                continue;
            }
            seen.push(e.doc);
            if let Some(d) = ctx.document_opt(&e.doc)?
                && d.status == DocStatus::Posted
                && !d.deletion_mark
            {
                docs.push(d);
            }
        }
        paid_in(ctx, invoice, &docs)
    }
}

/// What the receipts among `docs` (the posted documents that refer to the invoice) paid on it, by
/// the accepted convention. The port and a payment «на підставі» the invoice
/// (`engine::typed::Taken`) share this one calculation.
pub(crate) fn paid_in(
    ctx: &dyn engine::BoundedReads,
    invoice: &Document,
    docs: &[Document],
) -> Result<Amount> {
    let inv = paid_invoice(ctx, invoice, &mut HashMap::new())?;
    let by_id: HashMap<Id, &PaidInvoice> = HashMap::from([(inv.id, &inv)]);
    let types = [
        crate::documents::BANK_RECEIPT.code,
        crate::documents::CASH_RECEIPT.code,
    ];
    let receipts: Vec<Document> = docs
        .iter()
        .filter(|d| types.contains(&d.doc_type.as_str()) && d.org == invoice.org)
        .cloned()
        .collect();
    let mut paid = HashMap::new();
    add_paid(ctx, &invoice.org, &by_id, receipts, &mut paid)?;
    // The map holds only the invoice that `by_id` names, once that invoice has a payment.
    Ok(paid.into_values().sum())
}
