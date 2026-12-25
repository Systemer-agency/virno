//! «Податкова накладна» (`vat.tax_invoice`): the document, its print form and the tax invoice of
//! type 14 of the recipient of a nonresident's services.

pub mod print {
    pub mod tax_invoice;
}
mod invariants;
mod meta;
mod model;
mod reverse_charge;

pub use meta::{CONSOLIDATED_KINDS, FIRST_EVENT_BASIS};
pub use model::{TaxInvoice, TaxInvoiceHeader};
pub use reverse_charge::{reverse_charge_cover, reverse_charge_refusal};

use engine::ModuleBuilder;
use engine::acc;
use engine::caps::refs::{VatFirstEventCustomer, VatFirstEventSupplierDeal};
use engine::cash::DealView;
use engine::document::{BasedOnCheck, Phase};
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{ByCap, CapSource, FieldSet, FromBasis, NoFields, Remainder, Taken, TypedRow};
use engine::vat::VatRate;

use reverse_charge::{reverse_charge_credit, reverse_charge_draft};

use crate::invoices::documents::TAX_INVOICE;
use crate::invoices::documents::common::{
    basis_of, erpn_extra, invoice_content, register_sums, vat_tax_ref,
};
use crate::invoices::documents::numbering;
use crate::invoices::documents::rows::{self, InvoiceTotals, ROWS};
use crate::invoices::registers::erpn;
use crate::model::codes::FirstEvent;
use crate::model::reasons::ReasonType;
use crate::registers::vat_invoices::{
    self as register, InvoiceDirection, InvoiceKind, InvoiceMovement,
};
use crate::rules::VatNotice;

/// Registers the document and its print form.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(TaxInvoice)
        .print(print::tax_invoice::TaxInvoiceForm)
        .typed::<TaxInvoice>()
        .invariants()
        // The basis «на підставі» for the recipient of a nonresident's services is registered
        // first, so a type with both first events is a source of type 14.
        .based_on::<ByCap<VatFirstEventSupplierDeal>>()
        .based_on::<ByCap<VatFirstEventCustomer>>()
        .legal_path(super::DATED_BY_EVENT);
}

/// A tax invoice of type 14 «на підставі» the first event of a recipient of a nonresident's
/// services: the act (purchase) or the payment (п. 208.2 ПКУ). Its deal party and contract are read
/// through the view of the core ([`DealView`]).
impl FromBasis<ByCap<VatFirstEventSupplierDeal>> for TaxInvoice {
    fn from_basis(
        basis: &CapSource<DealView>,
        taken: &Taken,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        reverse_charge_draft(ctx, doc, basis)?;
        Ok(taken.whole())
    }
}

/// The seller's tax invoice «на підставі» its first event, a sale or a customer payment (п. 187.1,
/// 201.1 ПКУ). It takes the part of the first event not yet covered and is built as
/// `vat.taxInvoice.generate` builds it.
impl FromBasis<ByCap<VatFirstEventCustomer>> for TaxInvoice {
    fn from_basis(
        basis: &CapSource<NoFields>,
        taken: &Taken,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        // Takes the part of the first event that no tax invoice covers yet: the remainder of the
        // base by the VAT events, with the function of `vat.taxInvoice.generate`.
        let left = taken
            .rest(|_| crate::invoices::documents::generator::draft_for_source(ctx, &basis.doc))?;
        Ok(left.map(|(draft, warnings)| {
            doc.date = draft.date;
            for (k, v) in draft.header {
                doc.header.insert(k, v);
            }
            doc.tables = draft.tables;
            doc.comment = match warnings.messages().next() {
                Some(w) => format!("{}. {w}", draft.comment),
                None => draft.comment,
            };
        }))
    }
}

/// Whether a tax document (a tax invoice, an adjustment) names the document of the first event that
/// the program recorded (`sourceDocument`, the grouped `sourceDocuments`): that document booked the
/// liability (`engine::vat::liability`).
///
/// The warning for a tax invoice that the program drew up from a document of the first event
/// (shipment or payment, given to the buyer, not of type 14; `sourceDocument`: a draft of
/// «Сформувати ПН» or «на підставі») when its amount, with the tax invoices of the contract issued
/// through its date, is above the rises of the first event of the contract through that day. This
/// is the invariant «Σ ПН ≤ покриття першої події на дату кожної ПН» (ПКУ п. 187.1, 201.1: a tax
/// invoice is drawn up on the date of the liabilities, so without a first event there is no tax
/// invoice). Without the warning, a draft of «Сформувати ПН» on an advance, left over after a
/// back-dated sale settled the money, is posted without a word. A tax invoice keyed in by hand with
/// the manual entries of its liability has no rise of the first event in `vat_events` by
/// construction and gets no warning.
pub(crate) fn first_event_excess(ctx: &dyn PostingReads, doc: &Document) -> Result<Option<String>> {
    Ok(first_event_excess_of(ctx, doc)?.map(|e| {
        format!(
            "Податкова накладна перевищує першу подію за договором на свою дату на {} (з ПДВ): на {} перша подія — {}, податкові накладні з цією — {}. Перевірте, чи не погасило аванс відвантаження, введене заднім числом: ПН складається лише на дату першої події (п. 187.1, 201.1 ПКУ)",
            crate::model::rates::money(e.excess),
            crate::model::rates::ua_date(doc.date),
            crate::model::rates::money(e.rises),
            crate::model::rates::money(e.issued),
        )
    }))
}

/// For a tax invoice of the first event: how much the tax invoices of its contract exceed the rises
/// of the first event up to its date ([`first_event_excess`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FirstEventExcess {
    /// The tax invoices with this one above the rises (with VAT).
    pub excess: Amount,
    /// The rises of the first event through the date.
    pub rises: Amount,
    /// The tax invoices of the contract through the date with this one.
    pub issued: Amount,
}

/// [`FirstEventExcess`] of `doc`, or `None` if it is not a tax invoice of the first event or there
/// is no excess.
pub(crate) fn first_event_excess_of(
    ctx: &dyn PostingReads,
    doc: &Document,
) -> Result<Option<FirstEventExcess>> {
    use crate::invoices::queries::first_event::{ContractKey, Direction, load, walk};
    use crate::registers::vat_invoices::{
        InvoiceBasis, InvoiceDirection, REGISTER, VatInvoiceRecord,
    };
    let h = TaxInvoiceHeader::F;
    let basis = doc.header.read(h.first_event)?;
    if !matches!(basis, Some(FirstEvent::Shipment | FirstEvent::Payment))
        || is_reverse_charge(doc)?
        || !doc.header.blank_at(h.reason_type)
    {
        return Ok(None);
    }
    let key = ContractKey {
        counterparty: doc.header.read(h.counterparty)?.map(|c| c.id()),
        contract: doc.header.read(h.contract)?.map(|c| c.id()),
    };
    if key.counterparty.is_none() {
        return Ok(None);
    }
    let through = MomentBound::end_of_day(doc.date);
    let rises: Amount = load(ctx, &doc.org, Direction::Out, through, Some(key))?
        .into_values()
        .flat_map(walk)
        .map(|s| s.delta().max_of(Amount::ZERO))
        .sum();
    let v = VatInvoiceRecord::F;
    let mut filter = DimFilter::new()
        .dim(v.direction, &InvoiceDirection::Out)
        .is_in(
            v.basis.name(),
            [InvoiceBasis::Shipment.code(), InvoiceBasis::Payment.code()],
        );
    if let Some(cp) = key.counterparty {
        filter = filter.eq(v.counterparty.name(), cp.to_string());
    }
    if let Some(c) = key.contract {
        filter = filter.eq(v.contract.name(), c.to_string());
    }
    let since = kernel::dates::OPEN_START;
    let issued: Amount = ctx
        .turnovers_excluding(
            REGISTER,
            &doc.org,
            since,
            doc.date,
            &filter,
            &[],
            Periodicity::None,
            &Exclude {
                recorder: Some(doc.id),
                sources: Vec::new(),
            },
        )?
        .iter()
        .map(|r| -> Result<Amount> {
            Ok(
                r.receipt.amount(v.base.name())? + r.receipt.amount(v.vat.name())?
                    - r.expense.amount(v.base.name())?
                    - r.expense.amount(v.vat.name())?,
            )
        })
        .sum::<Result<Amount>>()?;
    let t = crate::invoices::documents::rows::InvoiceTotals::F;
    let own = [doc.totals.read(t.amount)?, doc.totals.read(t.vat)?]
        .into_iter()
        .flatten()
        .sum::<Amount>();
    let excess = issued + own - rises;
    if !excess.is_positive() {
        return Ok(None);
    }
    Ok(Some(FirstEventExcess {
        excess,
        rises,
        issued: issued + own,
    }))
}

/// The error text for a tax invoice on the daily totals (type 11) whose rows do not add up to the
/// lines of the day of its Z-reports; `None` for another invoice or when the sums agree. The lines
/// are those the Z-reports give through the port of the core (`engine::vat::supply::SupplyLines`:
/// the goods sold that day less the same-day returns, the amount with VAT of the receipt and the
/// VAT the Z-report booked). The invoice of the taxed goods has their amount with VAT and VAT, and
/// the invoice of the exempt goods the amount of the exempt ones (п. 201.4 ПКУ, Порядок № 1307
/// п. 14, 17). A row is never a quantity × price product that has drifted from the Z-report (5 000
/// × 16,6667 = 83 333,50 against 83 333,33).
pub(crate) fn daily_totals_mismatch(
    ctx: &dyn PostingReads,
    doc: &Document,
) -> Result<Option<String>> {
    use engine::vat::supply::LineChange;
    let h = TaxInvoiceHeader::F;
    if doc.header.read(h.reason_type)? != Some(ReasonType::DailyTotals) {
        return Ok(None);
    }
    let Some(sources) = doc.header.read(h.source_documents)? else {
        return Ok(None);
    };
    if sources.is_empty() {
        return Ok(None);
    }
    let (mut exempt, mut taxed, mut taxed_vat) = (Amount::ZERO, Amount::ZERO, Amount::ZERO);
    for link in sources {
        let Some(src) = ctx.document_opt(&link.id())? else {
            continue;
        };
        let Some(lines) = engine::vat::supply::supply_lines(ctx.app(), ctx, &src) else {
            return Ok(None);
        };
        for l in lines? {
            // The day of a line is its own (a shift across midnight), else the day of the report.
            let day = match l.date {
                Some(d) => d,
                None => src.date,
            };
            if l.change != LineChange::Supply || day != doc.date {
                continue;
            }
            let gross = l.weight.round(kernel::Rounding::Kopeck);
            if VatRate::parse(&l.rate).is_some_and(|r| r.is_taxed()) {
                taxed += gross;
                let Some(vat) = l.vat else {
                    return Err(Error::internal(format!(
                        "рядок «{}» Z-звіту {} без ПДВ, який провів Z-звіт",
                        l.description, src.number
                    )));
                };
                taxed_vat += vat;
            } else {
                exempt += gross;
            }
        }
    }
    // The sums of the rows: the totals are theirs (`engine.document_lines_equal_totals`).
    let (net, vat, _) = rows::row_totals(doc.rows(ROWS))?;
    let mut exempt_only = true;
    for r in doc.rows(ROWS) {
        if r.read(rows::InvoiceRow::F.vat_rate)?
            .is_none_or(|r| r.is_taxed())
        {
            exempt_only = false;
        }
    }
    let (want, want_vat) = if exempt_only {
        (exempt, Amount::ZERO)
    } else {
        (taxed, taxed_vat)
    };
    if net + vat == want && vat == want_vat {
        return Ok(None);
    }
    Ok(Some(format!(
        "податкова накладна за щоденними підсумками не дорівнює Z-звітам дня: {} з ПДВ {} проти {} з ПДВ {}; обсяг і ПДВ рядків мають бути такими, як у Z-звітах (п. 201.4 ПКУ)",
        crate::model::rates::money(net + vat),
        crate::model::rates::money(vat),
        crate::model::rates::money(want),
        crate::model::rates::money(want_vat),
    )))
}

pub fn has_event_document(doc: &Document) -> bool {
    let h = TaxInvoiceHeader::F;
    !doc.header.blank_at(h.source_document) || !doc.header.blank_at(h.source_documents)
}

/// Whether a tax document books liabilities in the ledger itself (`engine::vat::liability`). A
/// decreasing adjustment does (Дт 641 Кт 643 on its registration, пп. 192.1.1 ПКУ, the last
/// paragraph), and so does a tax invoice of type 14. Any other tax invoice and an increasing
/// adjustment do not, whether created from a document or keyed in by hand: the document of the
/// event or a manual operation booked the liability.
pub fn books_liability(doc: &Document) -> Result<bool> {
    if doc.doc_type == crate::invoices::documents::TAX_ADJUSTMENT {
        // A decrease books Дт 641 Кт 643 on its registration, and a correction without a change of
        // the amount books nothing.
        use crate::invoices::documents::tax_adjustment::{Effect, effect, is_redundant};
        match effect(doc)? {
            Effect::NoChange => return Ok(false),
            Effect::Decrease if is_redundant(doc)? => return Ok(false),
            Effect::Decrease => return Ok(true),
            Effect::Increase => {}
        }
    }
    Ok(is_reverse_charge(doc)?
        || engine::vat::liability::invoice_books_liability(has_event_document(doc)))
}

/// Whether a tax invoice is drawn up by the recipient of a nonresident's services (type 14).
pub fn is_reverse_charge(doc: &Document) -> Result<bool> {
    Ok(doc.doc_type == TAX_INVOICE
        && doc.header.read(TaxInvoiceHeader::F.reason_type)?
            == Some(ReasonType::NonresidentServices))
}

impl DocumentType for TaxInvoice {
    fn meta(&self) -> DocumentTypeMeta {
        meta::meta()
    }

    /// «На підставі» a sale or a customer payment gives the uncovered part of its first event; «на
    /// підставі» a purchase of services from a nonresident or a payment to it gives a tax invoice
    /// of type 14. This check decides who draws up the tax invoice of the source: the seller for a
    /// sale or a customer payment once posted, the recipient only for services of a nonresident.
    fn based_on_check(
        &self,
        ctx: &dyn engine::InteractiveReads,
        src: &Document,
    ) -> Result<BasedOnCheck> {
        crate::invoices::documents::based_on::tax_invoice(ctx, src)
    }

    fn extra_json(&self, ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<Value>> {
        erpn_extra(ctx, doc)
    }

    /// [`Phase::Edit`]: the details without which ЄРПН rejects the document (УКТЗЕД / ДКПП, unit) are shown at save and post time but do not block posting ([`rows::registration_warnings`]). A benefit code that the handbooks of the ДПС do not admit on the date is also reported ([`rows::benefit_code_warnings`]). [`Phase::Withdraw`]: a tax invoice registered in ЄРПН (or under review, or awaiting the buyer) cannot be unposted or marked for deletion. The state of the register is read from the module's own table `pri_vat_erpn_statuses` (`r.own_tables()`, [`erpn::check_can_unpost`]). The rules of posting are the invariants of the structure. An unchosen use of type 14 is reported on posting ([`Self::check_books`]).
    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit => return Ok(()),
            Phase::Withdraw => return erpn::check_can_unpost(ctx, doc, "Податкову накладну"),
        }
        out.notices(rows::registration_warnings(ctx, doc)?);
        // A nonresident without «Країна» gets a warning here; in the file for ЄРПН it is an error.
        let counterparty = doc
            .header
            .read(TaxInvoiceHeader::F.counterparty)?
            .map(|c| c.id());
        if let Some(msg) =
            crate::invoices::regforms::nonresident_without_country(ctx, counterparty)?
        {
            out.notice(Notice::on(
                VatNotice::NonresidentCountryMissing,
                TaxInvoiceHeader::F.counterparty.error(msg),
            ));
        }
        out.notices(crate::invoices::documents::unit_codes::ambiguity_warnings(
            ctx, doc,
        )?);
        out.notices(crate::invoices::documents::unit_codes::imei_warnings(
            ctx, doc,
        )?);
        out.notices(crate::invoices::documents::unit_codes::confirmed_non_standard(doc)?);
        out.notices(rows::quantity_price_warnings(doc)?);
        // Checks the benefit code against the handbooks of the ДПС on the date of the tax invoice
        // (Порядок № 1307, п. 16 пп. 7).
        out.notices(rows::benefit_code_warnings(ctx, doc)?);
        if is_reverse_charge(doc)? {
            out.notices(reverse_charge::disputed_rate_warning(ctx, doc)?);
        }
        Ok(())
    }

    /// The posting check: a tax invoice of type 14 of an organization with untaxed supplies whose
    /// use is not chosen ([`crate::invoices::queries::compensating::unmarked_use_warning`]). The
    /// share of ст. 199 ПКУ reads the returns of the year, so this warning belongs to posting.
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase == Phase::Commit
            && out.shows_warnings()
            && has_event_document(doc)
            && let Some(w) = first_event_excess(ctx, doc)?
        {
            out.notice(Notice::on(
                VatNotice::TaxInvoiceAboveFirstEvent,
                TaxInvoiceHeader::F.first_event.error(w),
            ));
        }
        if phase == Phase::Commit
            && let Some(e) = daily_totals_mismatch(ctx, doc)?
        {
            out.error(FieldError::new(ROWS, e));
        }
        if phase == Phase::Commit
            && out.shows_warnings()
            && is_reverse_charge(doc)?
            && let Some(w) = crate::invoices::queries::compensating::unmarked_use_warning(ctx, doc)?
        {
            out.notice(Notice::on(
                VatNotice::CreditUsageNotChosen,
                FieldError::new(crate::invoices::queries::compensating::USAGE_FIELD, w),
            ));
        }
        Ok(())
    }

    /// Fills the sequential number under monthly numbering (п. 6 Порядку № 1307). It reads the
    /// documents of the month, so it runs only on saving ([`numbering::fill`]).
    fn fill_on_save(&self, ctx: &dyn engine::PostingReads, doc: &mut Document) -> Result<()> {
        numbering::fill(ctx, doc)
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let h = TaxInvoiceHeader::F;
        // The first event comes from the field's `default_value` (the platform also puts it on
        // save), and the type of a tax invoice that is not given to the buyer is derived
        // ([`crate::invoices::documents::derived::REASON_TYPE`]).
        rows::recalc_issued_invoice_rows(ctx, doc)?;
        // The use of a purchase applies only to the credit of type 14.
        if !is_reverse_charge(doc)? {
            doc.header.unset(h.credit_usage);
        }
        crate::invoices::documents::unit_codes::normalize(doc);
        // The flag is written only when the column is shown, so documents without such goods stay
        // as they were.
        if crate::invoices::documents::unit_codes::shown(ctx, doc)? {
            rows::set(&mut doc.header, h.unit_codes_shown, true);
        } else {
            doc.header.unset(h.unit_codes_shown);
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = TaxInvoiceHeader::read(&doc.header)?;
        let totals = InvoiceTotals::read(&doc.totals)?;
        let (cp, contract) = (h.counterparty, h.contract);
        let vat = totals.vat;
        let tax = Some(vat_tax_ref(ctx)?);
        let mut set = MovementSet::new();
        let content = || invoice_content("податкова накладна", doc);
        // The document of the first event booked the liability (Кт 641) itself, so a tax invoice
        // books no liability itself, not even one drawn up by hand. The exception is type 14, where
        // the recipient charges the VAT (п. 208.2 ПКУ; `engine::vat::liability`).
        let books = books_liability(doc)?;
        if h.is_reverse_charge() && engine::vat::liability::reverse_charge_on_644() {
            // The liability of type 14 is booked Дт 644 Кт 641 on the date of the invoice
            // (п. 208.2): Дт 644 holds the credit that is not confirmed until the registration
            // (п. 198.6 ПКУ).
            set.entry(
                acc::entry(
                    acc::TAX_CREDIT.with((cp, contract)),
                    acc::TAXES.with(tax),
                    vat,
                )
                .content(content()),
            );
        } else if books {
            set.entry(
                acc::entry(
                    acc::TAX_LIABILITIES.with((
                        cp,
                        contract,
                        engine::vat::balance_kind::tax_invoice_scheme_kind(ctx)?,
                    )),
                    acc::TAXES.with(tax),
                    vat,
                )
                .content(content()),
            );
        }
        // Порядок № 1307 п. 16: рядки II–V — ПДВ від обсягів постачання
        // (`rows::balance_vat_to_rate_totals`). So the kopecks above the VAT that the documents of
        // the first event booked on 641 are the liability of the invoice too: Дт 949 Кт 641. The
        // VAT is not charged to the buyer, so it is an other operating expense (Інструкція № 291,
        // рахунок 94). **(unverified)** the account of the rounding.
        // saturate: no rounding of VAT to the totals of the rates: none to book
        let rounding = totals.vat_rounding.unwrap_or_default();
        if !rounding.is_zero() && !books {
            set.entry(
                acc::entry(
                    acc::OTHER_OPERATING_EXPENSE_ITEMS.with(None),
                    acc::TAXES.with(tax),
                    rounding,
                )
                .content(invoice_content(
                    "округлення ПДВ рядка II (п. 16 Порядку № 1307), податкова накладна",
                    doc,
                )),
            );
        }
        for m in register::movements(
            &InvoiceMovement {
                counterparty: cp,
                contract,
                direction: InvoiceDirection::Out,
                kind: InvoiceKind::Invoice,
                basis: basis_of(&h),
                positive: true,
            },
            &register_sums(doc.rows(ROWS))?,
        ) {
            set.movement(m);
        }
        if h.is_reverse_charge() {
            reverse_charge_credit(ctx, doc, &mut set, &h, vat)?;
            crate::invoices::queries::compensating::post_liabilities(
                ctx,
                doc,
                &format!("за ПН типу 14 № {}", doc.number),
                &mut set,
            )?;
        }
        Ok(set)
    }

    /// Keeps the ЄРПН state «не подано» in step with the books: posting writes it, while unposting
    /// and the deletion mark remove it, in the same transaction as the transition. So registration
    /// deadlines can find unregistered documents through the index of the states instead of reading
    /// every document of 1095 days ([`erpn::keep_in_step`]).
    fn after(
        &self,
        tx: &mut WriteCtx<'_>,
        doc: &Document,
        _event: engine::document::Event,
    ) -> Result<()> {
        erpn::keep_in_step(tx, doc)
    }
}
