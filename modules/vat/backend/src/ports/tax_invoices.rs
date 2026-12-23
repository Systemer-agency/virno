//! The provider of `engine::ports::IssuedTaxInvoices` (the tax invoices of a period with their
//! state in ЄРПН: the state lines of `vat.erpnStatus.list` of their months) and of
//! `engine::ports::PurchaseTaxInvoices` (the supplier's tax invoices registered on a purchase, with
//! the last day to register an adjustment to each, п. 192.1 абз. 2 ПКУ).

use crate::rules::notices::VatNotice;
use engine::notice::Notice;
use std::collections::BTreeMap;

use engine::kinds::{Contract, Counterparty};
use engine::ports::{IssuedTaxInvoice, IssuedTaxInvoices, PurchaseTaxInvoices};
use engine::prelude::*;
use engine::typed::{Ref, TypedRow};

use crate::domain::rules::DeadlineRules;
use crate::invoices::documents::TAX_INVOICE;
use crate::invoices::documents::incoming_tax_invoice::{
    IncomingTaxInvoiceHeader, credit_right_date, drawn_on, purchase_id_of, registrations_of,
};
use crate::invoices::queries::first_event::ContractKey;
use crate::invoices::registers::erpn::simulator::{issued_documents, status_line};
use crate::vat_return::queries::declaration::line15::{self, InvoiceTerm};

/// [`IssuedTaxInvoices`] over the tax invoices of the module.
pub struct TaxInvoices;

impl IssuedTaxInvoices for TaxInvoices {
    fn adjustment_last_day(
        &self,
        ctx: &dyn engine::BoundedReads,
        invoice_date: Date,
    ) -> Result<Date> {
        Ok(DeadlineRules::load(ctx, invoice_date)?.final_registration_day(invoice_date))
    }

    fn tax_invoices(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        from: Date,
        to: Date,
    ) -> Result<Vec<IssuedTaxInvoice>> {
        let docs = ctx.all_documents(&DocFilter {
            org: Some(*org),
            types: Some(vec![TAX_INVOICE.into()]),
            from: Some(from),
            to: Some(to),
            include_deleted: Some(false),
            ..Default::default()
        })?;
        // Reads the states of the issued documents for every month of the range.
        let today = ctx.app().today();
        let mut statuses: BTreeMap<Id, String> = BTreeMap::new();
        let mut month = Period::of(from);
        while month <= Period::of(to) {
            for d in issued_documents(ctx, org, month.first_day(), month.last_day())? {
                let line = status_line(ctx, &d, today)?;
                if let Some(code) = serde_json::to_value(line.status)?.as_str() {
                    statuses.insert(line.doc_id, code.to_string());
                }
            }
            month = month.next();
        }
        let mut out = Vec::with_capacity(docs.len());
        for d in docs {
            out.push(IssuedTaxInvoice {
                id: d.id,
                date: d.date,
                number: d.number.clone(),
                counterparty: d.header.get_id("counterparty")?,
                erpn_status: statuses.get(&d.id).cloned(),
            });
        }
        Ok(out)
    }
}

/// [`PurchaseTaxInvoices`] built on the registrations of the supplier's tax invoices
/// (`registrations_of`) and the term of an adjustment to each ([`InvoiceTerm`]: п. 192.1 абз. 2
/// ПКУ, [`DeadlineRules::final_registration_day`]); the texts are those of line 15
/// ([`InvoiceTerm::late_warning`], [`InvoiceTerm::short_warning`]).
pub struct SupplierTaxInvoices;

impl PurchaseTaxInvoices for SupplierTaxInvoices {
    fn return_warnings(
        &self,
        ctx: &dyn PostingReads,
        purchase: &Id,
        on: Date,
    ) -> Result<Vec<Notice>> {
        let Some(purchase) = ctx.document_opt(purchase)? else {
            return Ok(Vec::new());
        };
        let supply = crate::queries::buyer_supply::is_supply(ctx, &purchase.org, on)?;
        let ordinary_deadline = DeadlineRules::load(ctx, on)?.deadline(on);
        let mut out = Vec::new();
        for d in registrations_of(ctx, &purchase)? {
            let drawn = drawn_on(&d)?;
            // п. 192.1 абз. 2 ПКУ, the parameter on the date of the tax invoice
            let rules = DeadlineRules::load(ctx, drawn)?;
            let term = InvoiceTerm {
                registration: d.id,
                // Required by the registration (`validate`).
                number: d
                    .header
                    .read_req(IncomingTaxInvoiceHeader::F.supplier_number)?,
                drawn,
                last_day: rules.final_registration_day(drawn),
                max_days: rules.max_days,
                returned_on: on,
                ordinary_deadline,
                // This is a return of goods, not a refund of a prepayment.
                refund: false,
                self_invoice: false,
            };
            if term.late() {
                // The buyer's supply under the option (а), line 15 under (б).
                out.push(term_notice(if supply {
                    term.supply_warning()
                } else {
                    term.late_warning()
                }));
            } else if term.short() {
                out.push(term_notice(term.short_warning()));
            }
        }
        Ok(out)
    }

    /// The terms of the tax invoices that the line 15 decrease in the month of the refund corrects
    /// for the contract ([`line15::invoice_terms`]), for the refund of a prepayment only:
    /// [`InvoiceTerm::late_warning`] if late, [`InvoiceTerm::short_warning`] if short.
    fn refund_warnings(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        supplier: &Ref<Counterparty>,
        contract: Option<&Ref<Contract>>,
        on: Date,
    ) -> Result<Vec<Notice>> {
        let key = ContractKey {
            counterparty: Some(supplier.id()),
            contract: contract.map(|c| c.id()),
        };
        let Some(r) = line15::return_credit(ctx, org, Period::of(on))?
            .into_iter()
            .find(|r| r.key == key)
        else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for t in line15::invoice_terms(ctx, org, &r, on)? {
            if !t.refund {
                continue;
            }
            if t.late() {
                out.push(term_notice(t.late_warning()));
            } else if t.short() {
                out.push(term_notice(t.short_warning()));
            }
        }
        Ok(out)
    }

    fn buyer_supply(
        &self,
        ctx: &dyn PostingReads,
        ret: &Document,
        party: (Id, Id),
        gross: Amount,
        vat: Amount,
    ) -> Result<Option<(Amount, Amount)>> {
        let key = crate::invoices::queries::first_event::ContractKey {
            counterparty: Some(party.0),
            contract: Some(party.1),
        };
        crate::queries::buyer_supply::supply_part(ctx, ret, key, gross, vat)
    }

    fn compensated_goods(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        through: Date,
        items: &[Id],
    ) -> Result<BTreeMap<Id, Vec<(Date, Qty)>>> {
        crate::invoices::queries::compensating::compensated_goods(ctx, org, through, Some(items))
    }

    /// A registration of the supplier's tax invoice: the purchase of its field, else the document
    /// it was entered «на підставі» ([`registrations_of`] finds it by either).
    fn credit_purchase(&self, _ctx: &dyn PostingReads, doc: &Document) -> Result<Option<Id>> {
        if doc.doc_type != crate::invoices::documents::INCOMING {
            return Ok(None);
        }
        Ok(purchase_id_of(doc).or(doc.based_on))
    }

    fn without_credit(&self, ctx: &dyn PostingReads, purchase: &Id) -> Result<bool> {
        let Some(purchase) = ctx.document_opt(purchase)? else {
            return Ok(false);
        };
        Ok(registrations_of(ctx, &purchase)?.is_empty())
    }

    /// The date the supplier drew up the incoming tax invoice `invoice`; `None` for another
    /// document.
    fn supplier_date(&self, ctx: &dyn PostingReads, invoice: &Id) -> Result<Option<Date>> {
        let Some(doc) = ctx.document_opt(invoice)? else {
            return Ok(None);
        };
        if doc.doc_type != crate::invoices::documents::INCOMING {
            return Ok(None);
        }
        let h = crate::invoices::documents::incoming_tax_invoice::IncomingTaxInvoiceHeader::F;
        doc.header.read(h.supplier_date)
    }

    /// Reads the first posted registration of the purchase ([`registrations_of`]): its mark of the
    /// use (`creditUsage`), else its date of the registration in ЄРПН (blank means the date of the
    /// document, as `fill` writes it).
    fn purchase_credit(
        &self,
        ctx: &dyn PostingReads,
        purchase: &Id,
    ) -> Result<engine::ports::PurchaseCredit> {
        use crate::model::codes::CreditUsage;
        use engine::ports::PurchaseCredit;
        let Some(purchase) = ctx.document_opt(purchase)? else {
            return Ok(PurchaseCredit::None);
        };
        let Some(d) = registrations_of(ctx, &purchase)?.into_iter().next() else {
            return Ok(PurchaseCredit::None);
        };
        Ok(
            match crate::invoices::queries::compensating::usage_of(&d)? {
                Some(CreditUsage::Exempt | CreditUsage::NotObject) => PurchaseCredit::Compensated,
                Some(CreditUsage::Mixed) => {
                    match crate::invoices::queries::compensating::taxable_share(
                        ctx, &d.org, d.date,
                    )? {
                        Some(share) => PurchaseCredit::Mixed {
                            invoice: d.id,
                            taxable_share: share.percent,
                        },
                        // A posted invoice has its share (the posting refuses without one).
                        None => PurchaseCredit::Registered { registered: d.date },
                    }
                }
                _ => PurchaseCredit::Registered {
                    registered: credit_right_date(&d)?,
                },
            },
        )
    }

    fn compensating_timing(
        &self,
        ctx: &dyn engine::BoundedReads,
        org: &Id,
        on: Date,
    ) -> Result<engine::ports::CompensatingTiming> {
        crate::model::policy::compensating_timing(&ctx.policy(org, on)?)
    }

    fn recipient_vat_on_nonresident_services(
        &self,
        ctx: &dyn engine::BoundedReads,
        org: &Id,
        on: Date,
    ) -> Result<bool> {
        let policy = ctx
            .policy(org, on)?
            .section::<crate::model::policy::VatPolicy>()?;
        Ok(policy.nonresident_services == crate::model::policy::NonresidentServices::RecipientVat)
    }

    fn nonresident_services_without_vat(
        &self,
        ctx: &dyn engine::BoundedReads,
        org: &Id,
        on: Date,
    ) -> Result<Option<Notice>> {
        if self.recipient_vat_on_nonresident_services(ctx, org, on)? {
            return Ok(None);
        }
        Ok(Some(Notice::new(
            VatNotice::SingleTaxNonresidentServicesNoVat,
            NONRESIDENT_SERVICES_NO_VAT,
        )))
    }
}

/// The notice about the term of an adjustment to a supplier's tax invoice (п. 192.1 абз. 2 ПКУ):
/// one code for a return of goods and a refund of a prepayment, with the text for the case.
fn term_notice(message: String) -> Notice {
    Notice::new(VatNotice::SupplierInvoiceAdjustmentTerm, message)
}

/// By default the program charges no recipient VAT on a nonresident's services to a payer of the
/// single tax without VAT, and warns prominently
/// ([`PurchaseTaxInvoices::nonresident_services_without_vat`]).
const NONRESIDENT_SERVICES_NO_VAT: &str = "Програма не нараховує ПДВ на послуги нерезидента: платника єдиного податку без ПДВ від нього звільнено (пп. 3 п. 297.1 ПКУ; постанова Верховного Суду від 23.07.2025 у справі № 520/32392/24). ДПС вважає інакше: отримувач має нарахувати 20 % за ст. 208 ПКУ і подати розрахунок податкових зобов'язань (ЗІР 101.01 № 41990, 101.20 № 37020). Постанова від штрафу не звільняє (пп. 112.8.2, 112.8.3 ПКУ); можливі донарахування і спір. Нарахування за позицією ДПС вмикається в обліковій політиці (розділ «ПДВ», «ПДВ на послуги нерезидента в платника єдиного податку»)";
