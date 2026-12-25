//! Shared by several tax documents: the tax «ПДВ», the checks of the organization and the contract,
//! the basis and the rates of `vat.invoices`, the ЄРПН state shown with a document, and the
//! adjusted tax invoice with its open amount.

use engine::prelude::*;

use engine::core_catalogs::ContractData;
use engine::kinds::{Contract, Counterparty, Organization, Tax};
use engine::typed::{AnyDocRef, DocDraft, FieldSet, Kind, Ref, TypedDocument, draft_in};
use engine::vat::VatRate;
use kernel::{Currency, FxRate};

use crate::domain::invoice_number::{InvoiceNumber, SameNumber};
use crate::domain::rows::{RateSums, sums_by_vat_rate};
use crate::invoices::documents::incoming_tax_invoice::IncomingTaxInvoiceHeader;
use crate::invoices::documents::rows::InvoiceTotals;
use crate::invoices::documents::rows::rate_sums;
use crate::invoices::documents::tax_adjustment::TaxAdjustmentHeader;
use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;
use crate::invoices::documents::{INCOMING_ADJUSTMENT, TAX_ADJUSTMENT};
use crate::invoices::queries::first_event::ContractKey;
use crate::model::codes::{AdjustmentKind, AdjustmentReason};
use crate::model::rates::ua_date;
use crate::model::reasons::ReasonType;
use crate::registers::vat_invoices::InvoiceBasis;
use crate::rules::VatNotice;
use engine::notice::Notice;
use engine::typed::TypedRow;

/// Basis dimension of `vat.invoices` for a tax invoice: what the liabilities arise from. It
/// routes the amounts to the lines of the VAT return (наказ № 21 у ред. наказу № 400):
/// `REVERSE_CHARGE` → 6.1 / 13.1, `NON_BUSINESS` → 4.1–4.3, the rest by the rate.
pub fn basis_of(h: &TaxInvoiceHeader) -> InvoiceBasis {
    match h.reason_type {
        Some(ReasonType::NonresidentServices) => InvoiceBasis::ReverseCharge,
        Some(r) if r.non_business() => InvoiceBasis::NonBusiness,
        Some(ReasonType::MinBase) => InvoiceBasis::MinBase,
        // The other types are routed by the first event (the line of the rate).
        Some(_) | None => InvoiceBasis::of_first_event(Some(h.first_event)),
    }
}

/// [`basis_of`] of a stored tax invoice (a blank first event gives `OTHER`; a malformed value gives
/// the error of its field).
pub fn invoice_basis(doc: &Document) -> Result<InvoiceBasis> {
    let h = TaxInvoiceHeader::read_draft(&doc.header).strict()?;
    Ok(match h.reason_type {
        Some(ReasonType::NonresidentServices) => InvoiceBasis::ReverseCharge,
        Some(r) if r.non_business() => InvoiceBasis::NonBusiness,
        Some(ReasonType::MinBase) => InvoiceBasis::MinBase,
        Some(_) | None => InvoiceBasis::of_first_event(h.first_event),
    })
}

/// Sums rows by the rate of the register, which is the rate of the row (a zero rate says which one
/// it is), in the order of the codes.
pub fn register_sums(rows: &[Row]) -> Result<Vec<(VatRate, RateSums)>> {
    let mut lines = Vec::new();
    for (rate, s) in rate_sums(rows)? {
        lines.push((rate, s.base, s.vat));
    }
    Ok(sums_by_vat_rate(lines))
}

pub const ADJUSTMENT_REASONS: &[(&str, &str)] = AdjustmentReason::OPTIONS;

/// Id of the seeded tax «ПДВ» (subconto of 641).
pub fn vat_tax(ctx: &dyn engine::BoundedReads) -> Result<Id> {
    Ok(vat_tax_ref(ctx)?.id())
}

/// The seeded tax «ПДВ» (the subconto of 641), its predefined element ([`Tax::VAT`]); in a database
/// without it, the error names the code.
pub fn vat_tax_ref(ctx: &dyn engine::BoundedReads) -> Result<Ref<Tax>> {
    Ok(Ref::new(
        ctx.require_catalog_by_code(Tax::CODE, Tax::VAT.code())?.id,
    ))
}

/// The organization of a tax document is a VAT payer on its date (a tax document is drawn up by
/// a payer only).
pub(super) fn check_vat_payer(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    date: Date,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let org_item = ctx.catalog_item_of(Organization::CODE, org)?;
    if !ctx.is_vat_payer(org, date)? {
        errors.push(FieldError::new(
            "org",
            format!(
                "Організація {} не є платником ПДВ: податкові документи не складаються",
                crate::domain::text::quoted(&org_item.name)
            ),
        ));
    }
    Ok(())
}

/// The contract must belong to the organization and the counterparty of the document. The
/// `contract` fields have the same rules as choice conditions (counterparty; organization through
/// implicit I1): the generic check reports the field first, and these texts are then dropped. This
/// check stays so that posting is correct whatever the client sends.
pub(super) fn check_contract(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    contract: Option<Ref<Contract>>,
    counterparty: Option<Ref<Counterparty>>,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let (Some(contract), Some(cp)) = (contract, counterparty) else {
        return Ok(());
    };
    let item = ctx.catalog_item_of(Contract::CODE, &contract.id())?;
    // Every tax document has the same keys for the deal party and the contract.
    let field = TaxInvoiceHeader::F.contract;
    if item.data.read(ContractData::F.counterparty)? != Some(cp) {
        errors.push(field.error(engine::choice::fill_placeholder(
            "Договір «{value}» укладено з іншим контрагентом",
            "value",
            &item.name,
        )));
    }
    if item.org.is_some_and(|o| o != *org) {
        errors.push(field.error(format!(
            "Договір «{}» належить іншій організації",
            item.name
        )));
    }
    Ok(())
}

/// Reads as a draft (`ctx.load_draft`) a tax document of this module that a reference names (the
/// tax invoice an adjustment corrects). `None` if it is not in the database or has another type;
/// the check of the reference reports it.
pub(super) fn draft_of_ref<K: TypedDocument>(
    ctx: &dyn engine::BoundedReads,
    r: Ref<K>,
) -> Result<Option<DocDraft<K>>> {
    Ok(ctx
        .document_opt(&r.id())?
        .filter(|d| d.doc_type == K::CODE)
        .map(|d| draft_in::<K>(d, &engine::typed::Currencies::of(ctx))))
}

/// The contract key from the header of a document of this module (by its own field `counterparty`).
pub fn contract_key(doc: &Document) -> Result<ContractKey> {
    Ok(ContractKey {
        counterparty: doc.header.get_id("counterparty")?,
        contract: doc.header.get_id("contract")?,
    })
}

/// The contract key of a document of any module (a purchase, a return or a payment «на підставі»
/// which a tax document is drawn up): its deal party, found by the role of the field
/// (`party(…, settles)`), not by this module's literal field `counterparty`.
pub fn deal_key(app: &engine::App, doc: &Document) -> Result<ContractKey> {
    Ok(ContractKey {
        counterparty: engine::document::party::deal_party_id(app, doc)?,
        // The contract of the deal is under the same key in every type with a deal (`DealView`).
        contract: doc
            .header
            .read(engine::cash::DealView::F.contract)?
            .map(|c| c.id()),
    })
}

pub(super) fn invoice_content(label: &str, doc: &Document) -> String {
    format!("ПДВ: {label} {} від {}", doc.number, ua_date(doc.date))
}

/// ЄРПН state shown with an issued document (`extra.erpn`): status, deadline, penalty.
pub(super) fn erpn_extra(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<Value>> {
    if doc.version == 0 {
        return Ok(None);
    }
    let line =
        crate::invoices::registers::erpn::simulator::status_line(ctx, doc, ctx.app().today())?;
    Ok(Some(json!({"erpn": {
        "status": line.status,
        "statusLabel": line.status_label,
        "reason": line.reason,
        "regNumber": line.reg_number,
        "registeredAt": line.registered_at,
        "deadline": line.deadline,
        "buyerRegisters": line.buyer_registers,
        "daysLeft": line.days_left,
        "daysLate": line.days_late,
        "penalty": line.penalty,
        "penaltyByScale": line.penalty_by_scale,
        "external": line.external,
    }})))
}

/// The currency code of a contract (`UAH` if it is not set, or if the contract or its currency no
/// longer exists), from the core service «Валюта».
pub fn contract_currency(ctx: &dyn engine::BoundedReads, contract: Option<Id>) -> Result<String> {
    Ok(match contract {
        Some(c) => engine::fx::foreign_currency(ctx, &c)?,
        None => None,
    }
    .unwrap_or_else(|| engine::fx::UAH.to_string()))
}

/// The currency of a document's contract ([`currency_of_contract`]).
pub fn contract_currency_of(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Currency> {
    currency_of_contract(ctx, contract_key(doc)?.contract)
}

/// The currency of a contract: the hryvnia if there is no contract or it is in hryvnias
/// ([`contract_currency`]). A stored currency code that is not three Latin letters is an error, not
/// the hryvnia: otherwise the amounts of the contract would be read in another currency.
pub fn currency_of_contract(
    ctx: &dyn engine::BoundedReads,
    contract: Option<Id>,
) -> Result<Currency> {
    let code = contract_currency(ctx, contract)?;
    Currency::parse(code.trim()).map_err(|e| Error::validation(e.to_string()))
}

/// The NBU rate of a currency on a date, used to convert an amount in that currency into hryvnias
/// ([`FxRate::convert`]; the rate of the hryvnia is 1). It is the rate the core reads
/// (`ReadCtx::rate`), with the same error «Курс валюти … не встановлено».
pub fn fx_rate(ctx: &dyn engine::BoundedReads, currency: Currency, date: Date) -> Result<FxRate> {
    if currency.is_uah() {
        return Ok(FxRate::uah());
    }
    let rate = ctx.rate(currency.as_str(), date)?;
    FxRate::entered(currency, rate).map_err(|e| Error::business(e.to_string()))
}

pub(crate) fn opt_str(v: Option<Id>) -> String {
    // saturate: a missing id gives a blank string
    v.map(|i| i.to_string()).unwrap_or_default()
}

/// A registered document of a supplier with the number of another one.
pub(crate) struct Registered {
    pub doc: Document,
    pub same: SameNumber,
    /// The number of the supplier as the document has it.
    pub number: String,
}

impl Registered {
    /// The documents of `docs` — of one supplier, kind and date — with `number`
    /// ([`InvoiceNumber::compare`]), the surest first: the same number, then one with the same
    /// digits and the sum `total`, then the rest.
    pub(crate) fn of_number(
        docs: Vec<Document>,
        number: &str,
        total: Option<Amount>,
    ) -> Result<Vec<Registered>> {
        let mut found = Vec::new();
        for doc in docs {
            let own = doc
                .header
                .read(IncomingTaxInvoiceHeader::F.supplier_number)?
                // saturate: a draft without the number of the supplier has the number of none
                .unwrap_or_default();
            if let Some(same) = InvoiceNumber::compare(&own, number) {
                let other_sum = doc.totals.read(InvoiceTotals::F.total)? != total;
                found.push((
                    same,
                    other_sum,
                    Registered {
                        doc,
                        same,
                        number: own,
                    },
                ));
            }
        }
        found.sort_by_key(|(same, other_sum, _)| (*same, *other_sum));
        Ok(found.into_iter().map(|(_, _, r)| r).collect())
    }
}

/// Another non-deleted document of `doc_type` of the organization with the same supplier,
/// supplier's number and date (a tax invoice or adjustment registered twice).
pub(super) fn supplier_duplicate(
    ctx: &dyn engine::PostingReads,
    doc_type: &str,
    doc: &Document,
    counterparty: &Id,
    number: &str,
    supplier_date: Date,
) -> Result<Option<Registered>> {
    let others = ctx.all_documents(&DocFilter {
        org: Some(doc.org),
        types: Some(vec![doc_type.into()]),
        include_deleted: Some(false),
        ids_not: [doc.id].into_iter().collect(),
        // Incoming tax invoices and incoming adjustments use the same names for these keys.
        where_: {
            let k = IncomingTaxInvoiceHeader::K;
            vec![
                k.counterparty.is(*counterparty),
                k.supplier_date.eq(&supplier_date),
            ]
        },
        ascending: true,
        ..Default::default()
    })?;
    let total = doc.totals.read(InvoiceTotals::F.total)?;
    Ok(Registered::of_number(others, number, total)?
        .into_iter()
        .next())
}

/// The error of a supplier's document `what` («ПН», «РК») registered before under the same
/// number; a number that only has the same digits is the warning of [`number_notices`].
pub(super) fn duplicate_error(
    what: &str,
    number: &str,
    supplier_date: Date,
    other: Option<&Registered>,
) -> Option<String> {
    let other = other.filter(|r| r.same == SameNumber::Exact)?;
    Some(format!(
        "{what} № {number} від {} цього постачальника вже зареєстровано документом {}",
        ua_date(supplier_date),
        other.doc.number
    ))
}

/// The warnings of the supplier's number of an incoming tax invoice or adjustment: another
/// document of the supplier and the day has the same digits — most likely the same document of
/// ЄРПН entered twice; the number is not one the register can have (п. 6 Порядку № 1307: digits
/// only, no zero in front).
pub(super) fn number_notices(
    ctx: &dyn engine::PostingReads,
    doc: &Document,
    what: &str,
    out: &mut DocChecks,
) -> Result<()> {
    // The supplier, the number and the date of the supplier's invoice and of its adjustment are
    // named alike.
    let h = IncomingTaxInvoiceHeader::F;
    let (Some(cp), Some(number), Some(date)) = (
        doc.header.read(h.counterparty)?,
        doc.header.read(h.supplier_number)?,
        doc.header.read(h.supplier_date)?,
    ) else {
        return Ok(());
    };
    let other = supplier_duplicate(ctx, &doc.doc_type, doc, &cp.id(), &number, date)?;
    if let Some(r) = other.filter(|r| r.same == SameNumber::Alike) {
        out.notice(Notice::on(
            VatNotice::SupplierNumberAlike,
            FieldError::new(
                h.supplier_number.name(),
                format!(
                    "Схожий документ уже є: {} — {what} № «{}» від {} цього самого постачальника. Номер {what} у ЄРПН — лише цифри (п. 6 Порядку № 1307), тож «{}» і «{number}» — найімовірніше один документ, і податковий кредит буде враховано двічі",
                    r.doc.number,
                    r.number,
                    ua_date(date),
                    r.number,
                ),
            ),
        ));
    }
    if !InvoiceNumber::is_of_register(&number) {
        out.notice(Notice::on(
            VatNotice::SupplierNumberNotOfRegister,
            FieldError::new(
                h.supplier_number.name(),
                format!(
                    "«{number}» — не номер {what} у ЄРПН: він містить лише цифри, без літер і нулів спереду, а після дробу — лише код операції (п. 6 Порядку № 1307). Перевірте, чи це не внутрішній номер документа постачальника"
                ),
            ),
        ));
    }
    Ok(())
}

/// Adjustments (non-deleted, any status) referring to a tax invoice, except `exclude`: issued
/// adjustments of an issued invoice, registered incoming adjustments of an incoming invoice.
pub fn adjustments_of(
    ctx: &dyn engine::BoundedReads,
    invoice: &Id,
    exclude: Option<&AnyDocRef>,
) -> Result<Vec<Document>> {
    // The adjustments that name the invoice, by the index of the links.
    let mut docs = ctx.documents_referring(invoice, TAX_ADJUSTMENT, "taxInvoice")?;
    docs.extend(ctx.documents_referring(invoice, INCOMING_ADJUSTMENT, "taxInvoice")?);
    docs.sort_by_key(|d| (d.date, d.seq));
    Ok(docs
        .into_iter()
        .filter(|d| exclude.is_none_or(|e| e.id() != d.id))
        .collect())
}

/// Gross amount of a tax invoice still open for decreasing adjustments:
/// invoice total + increases − decreases of the other adjustments.
pub fn open_amount(
    ctx: &dyn engine::BoundedReads,
    invoice: &Document,
    exclude: Option<&AnyDocRef>,
) -> Result<Amount> {
    let t = InvoiceTotals::F;
    // saturate: a blank total of a draft is zero, as the form shows it
    let mut open = invoice.totals.read(t.total)?.unwrap_or_default();
    for adj in adjustments_of(ctx, &invoice.id, exclude)? {
        // saturate: a blank total of an adjustment is zero, as the form shows it
        let total = adj.totals.read(t.total)?.unwrap_or_default();
        // Issued and incoming adjustments have the same kinds. The totals of a change of the
        // nomenclature are signed (20 % → 7 %: 6 000,00 out, 6 000,00 in, so 0,00 with VAT).
        if matches!(
            adj.header.read(TaxAdjustmentHeader::F.kind)?,
            Some(AdjustmentKind::Increase | AdjustmentKind::Nomenclature)
        ) {
            open += total;
        } else {
            open -= total;
        }
    }
    Ok(open)
}

/// The tax invoice that an adjustment corrects. Only a posted invoice of the same counterparty can
/// be chosen, and by default one of the same contract (a soft condition), because an adjustment
/// changes the supply the invoice was drawn up for (п. 192.1 ПКУ; Порядок № 1307, додаток 2).
pub(super) fn adjusted_invoice(
    f: FieldMeta,
    not_posted: &str,
    other_counterparty: &str,
) -> FieldMeta {
    // The deal party and the contract of an adjustment have the keys of those of its tax invoice
    // (`counterparty`, `contract`).
    let ti = TaxInvoiceHeader::F;
    f.choice(ChoiceParam::values("$status", &["POSTED"]).message(not_posted))
        .choice(
            ChoiceParam::field(ti.counterparty.name(), ti.counterparty).message(other_counterparty),
        )
        .choice(
            ChoiceParam::field(ti.contract.name(), ti.contract)
                .soft()
                .message("Податкову накладну «{value}» складено за іншим договором"),
        )
}

/// The contract field of an adjustment: the contract of the adjusted invoice (filled from it),
/// always one of the counterparty's. There is no `autoFill`: an adjustment of an invoice without a
/// contract must stay without one, otherwise the `vat.invoices` records of the contract would not
/// match. The kind of the contract follows the adjusted invoice (a sale, or a purchase of services
/// of a nonresident for type 14), so an issued adjustment has no separate condition on the kind.
pub(super) fn adjustment_contract(f: FieldMeta) -> FieldMeta {
    let h = TaxAdjustmentHeader::F;
    f.choice(
        ChoiceParam::field(ContractData::F.counterparty.name(), h.counterparty)
            .message("Договір «{value}» укладено з іншим контрагентом"),
    )
    .fill_from(h.tax_invoice, TaxInvoiceHeader::F.contract)
}
