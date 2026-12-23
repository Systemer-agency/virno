//! The tax invoice on a buyer's advance drawn up in the previous program, before the start of
//! accounting. «Введення залишків» holds the advance of the contract (Кт 681, its VAT on 643 «ПДВ
//! авансу») and, in the same row, the rate, the number and the date of its tax invoice
//! (`engine::core_docs::SettlementLine`). A shipment that takes the advance at another rate needs
//! the calculation of adjustment with the code 104 to that tax invoice (п. 192.1 ПКУ; Порядок
//! № 1307 п. 21, 23). The adjustment names that invoice by its number and date
//! (`tax_adjustment::PreviousInvoice`), and the invoice's one row (the advance at its rate) is the
//! row that the adjustment takes out with «−» ([`invoice_of`]).

use engine::core_docs::{OpeningBalance, OpeningSide, SettlementLine};
use engine::kinds::Contract;
use engine::prelude::*;
use engine::typed::{Kind, Ref, TypedRow};
use engine::vat::VatRate;
use kernel::{GrossAmount, NetAmount};

use crate::invoices::documents::TAX_INVOICE;
use crate::invoices::documents::rows::{self as doc_rows, InvoiceRow, ROWS};
use crate::invoices::documents::tax_adjustment::PreviousInvoice;
use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;
use crate::model::codes::FirstEvent;

/// The name of the row of the tax invoice on an advance of the previous program. The program does
/// not know the text of its графа 3, so the row names the advance of the contract, and the
/// accountant checks it against the tax invoice before the registration (the warning of the
/// generator).
pub fn advance_row_name(contract: &str) -> String {
    format!("Попередня оплата за договором {contract}")
}

/// A buyer's advance of the opening balances under a contract: the amount with VAT, the VAT,
/// the rate and the tax invoice of the previous program, when the row gives them.
#[derive(Debug, Clone, PartialEq)]
pub struct OpeningAdvance {
    /// The document «Введення залишків».
    pub opening: Id,
    pub counterparty: Id,
    pub contract: Id,
    pub gross: Amount,
    pub vat: Amount,
    pub rate: Option<VatRate>,
    /// The number and the date of the tax invoice; `None` if the row does not give both.
    pub invoice: Option<PreviousInvoice>,
    /// The columns of the tax invoice row that the row of the opening balances gives.
    pub row: AdvanceInvoiceRow,
}

/// The row of the tax invoice of the previous program on an advance, as «Введення залишків» gives
/// it (Порядок № 1307 п. 23: the row with «−» repeats it in every column).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AdvanceInvoiceRow {
    /// The number of the row in the tax invoice; blank means the first row (the hint of the field).
    pub line: Option<i64>,
    pub description: Option<String>,
    pub uktzed: Option<String>,
    pub unit: Option<engine::typed::Ref<engine::core_catalogs::Unit>>,
    pub qty: Option<kernel::Qty>,
    pub price: Option<kernel::Price>,
}

/// The buyer's advance of `contract` in the posted «Введення залишків» `opening`: its rows of the
/// side «Покупець» with a negative amount under the contract, summed, with the details of the first
/// row that gives them.
pub fn opening_advance(opening: &Document, contract: &Id) -> Result<Option<OpeningAdvance>> {
    if opening.doc_type != OpeningBalance::CODE {
        return Ok(None);
    }
    let f = SettlementLine::F;
    let mut out: Option<OpeningAdvance> = None;
    for row in opening.rows(
        engine::core_docs::OpeningBalanceTables::F
            .settlements
            .name(),
    ) {
        // The amount of a row of posted opening balances is required (`validate`: not zero).
        let amount = row.read_req(f.amount)?;
        if row.read(f.side)? != Some(OpeningSide::Customer)
            || !amount.is_negative()
            || row.read(f.contract)?.map(|c| c.id()) != Some(*contract)
        {
            continue;
        }
        let Some(cp) = row.read(f.counterparty)? else {
            continue;
        };
        let number = row
            .read(f.advance_invoice_number)?
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty());
        let invoice = match (number, row.read(f.advance_invoice_date)?) {
            (Some(number), Some(date)) => Some(PreviousInvoice { number, date }),
            _ => None,
        };
        // The «ПДВ» of the row defaults to «no VAT», so a blank one is none.
        let vat = match row.read(f.vat_amount)? {
            Some(v) => v.abs(),
            None => Amount::ZERO,
        };
        let invoice_row = AdvanceInvoiceRow {
            line: row.read(f.advance_invoice_line)?,
            description: row.read(f.advance_invoice_description)?,
            uktzed: row.read(f.advance_invoice_uktzed)?,
            unit: row.read(f.advance_invoice_unit)?,
            qty: row.read(f.advance_invoice_qty)?,
            price: row.read(f.advance_invoice_price)?,
        };
        let rate = row.read(f.advance_vat_rate)?;
        match &mut out {
            Some(a) => {
                a.gross += -amount;
                a.vat += vat;
                a.rate = a.rate.or(rate);
                if a.invoice.is_none() {
                    a.invoice = invoice;
                    a.row = invoice_row;
                }
            }
            None => {
                out = Some(OpeningAdvance {
                    opening: opening.id,
                    counterparty: cp.id(),
                    contract: *contract,
                    gross: -amount,
                    vat,
                    rate,
                    invoice,
                    row: invoice_row,
                });
            }
        }
    }
    Ok(out)
}

/// The opening advance whose tax invoice of the previous program an adjustment names: the posted
/// «Введення залишків» of the organization with a buyer's row of the contract that has that number
/// and date. This is a bounded read (a draft hook groups the rows of an adjustment against it): it
/// reads the opening balances that name the buyer of the contract, by the index of the parties.
pub fn advance_of_invoice(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    contract: &Ref<Contract>,
    invoice: &PreviousInvoice,
) -> Result<Option<(Document, OpeningAdvance)>> {
    let card = ctx.catalog_item_of(<engine::kinds::Contract as Kind>::CODE, &contract.id())?;
    let Some(buyer) = card
        .data
        .read(engine::core_catalogs::ContractData::F.counterparty)?
    else {
        return Ok(None);
    };
    // The latest opening balances first, as the journal lists them.
    let openings =
        ctx.posted_documents_of_party(org, &[OpeningBalance::CODE], buyer.into(), None, None)?;
    for d in openings.into_iter().rev() {
        if let Some(a) = opening_advance(&d, &contract.id())?
            && a.invoice.as_ref() == Some(invoice)
        {
            return Ok(Some((d, a)));
        }
    }
    Ok(None)
}

impl OpeningAdvance {
    /// The rate of the advance: the one the row gives, else the taxed rate in force on the date of
    /// the opening balances at which the VAT share of the advance equals its VAT (as the event of
    /// the opening balances reads it, `engine::core_docs` `opening_vat_event`); `None` if unknown.
    pub fn rate(&self, rates: &engine::vat::VatRates) -> Option<VatRate> {
        self.rate.or_else(|| {
            VatRate::ALL.iter().copied().find(|r| {
                r.is_taxed()
                    && rates.percent(*r).is_some()
                    && rates
                        .in_gross(*r, GrossAmount::from_amount(self.gross))
                        .vat()
                        == self.vat
            })
        })
    }
}

/// The tax invoice of the previous program as a document of this program would hold it; it is only
/// read, never saved. It holds the number and the date (while the opening balances do not give
/// them, the number is blank and the date is that of the opening balances), the recipient and the
/// contract of the advance, and its one row (the advance at `rate`, the VAT of the opening
/// balances). The rows of an adjustment are grouped against it as against a tax invoice of this
/// program (`tax_adjustment::groups`).
pub fn invoice_of(
    opening: &Document,
    advance: &OpeningAdvance,
    rate: VatRate,
    invoice: Option<&PreviousInvoice>,
    contract_name: &str,
) -> Result<Document> {
    let (r, h) = (InvoiceRow::F, TaxInvoiceHeader::F);
    // Without the details: the tax invoice is older than the opening balances, and its number is
    // unknown.
    let (date, number) = match invoice {
        Some(i) => (i.date, i.number.clone()),
        None => (opening.date, String::new()),
    };
    let mut doc = Document::new(TAX_INVOICE, opening.org, date);
    doc.number = number;
    doc_rows::set(
        &mut doc.header,
        h.counterparty,
        engine::typed::Ref::new(advance.counterparty),
    );
    doc_rows::set(
        &mut doc.header,
        h.contract,
        engine::typed::Ref::new(advance.contract),
    );
    doc_rows::set(&mut doc.header, h.first_event, FirstEvent::Payment);
    if let Some(i) = invoice
        && let Some(serial) = i.serial()?
    {
        doc_rows::set(&mut doc.header, h.serial_number, serial);
    }
    let given = &advance.row;
    let mut row = Row::new();
    doc_rows::set_taken(
        &mut row,
        r.description,
        given
            .description
            .clone()
            .unwrap_or_else(|| advance_row_name(contract_name)),
    );
    if let Some(code) = &given.uktzed {
        doc_rows::set_taken(&mut row, r.uktzed, code.clone());
    }
    if let Some(unit) = given.unit {
        doc_rows::set_taken(&mut row, r.unit, unit);
    }
    if let Some(qty) = given.qty {
        doc_rows::set(&mut row, r.qty, doc_rows::InvoiceQty::of(qty.decimal()));
    }
    if let Some(price) = given.price {
        doc_rows::set(
            &mut row,
            r.price,
            doc_rows::InvoicePrice::of(price.decimal()),
        );
    }
    doc_rows::set_taken(&mut row, r.vat_rate, rate);
    doc_rows::set(
        &mut row,
        r.amount,
        NetAmount::from_amount(advance.gross - advance.vat),
    );
    doc_rows::set(&mut row, r.vat, advance.vat);
    doc_rows::set(&mut row, r.total, GrossAmount::from_amount(advance.gross));
    // The rows before it are not known, so they stay blank and the row keeps its number in the tax
    // invoice (`tax_adjustment::groups::current_lines` numbers the rows by their positions).
    let before = match given.line {
        Some(n) => n.max(1) - 1,
        None => 0,
    };
    let mut rows: Vec<Row> = (0..before).map(|_| Row::new()).collect();
    rows.push(row);
    *doc.rows_mut(ROWS) = rows;
    Ok(doc)
}

/// Whether a posted «Введення залишків» of the organization holds a buyer's advance of `contract`:
/// an adjustment under it may adjust a tax invoice of the previous program whose details the
/// accountant has not given yet.
pub fn has_opening_advance(
    ctx: &dyn PostingReads,
    org: &Id,
    contract: &Ref<Contract>,
) -> Result<bool> {
    for d in ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![OpeningBalance::CODE.into()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ..Default::default()
    })? {
        if opening_advance(&d, &contract.id())?.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}
