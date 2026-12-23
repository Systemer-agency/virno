//! «Вхідна податкова накладна» (`vat.incoming_tax_invoice`): the tax credit by a
//! supplier's tax invoice, checked against the first event of purchases, and the compensating
//! liabilities of a purchase not used in taxable supplies.

use engine::ModuleBuilder;
use engine::acc;
use engine::caps::refs::{SupplySupplierDeal, VatInputDeal};
use engine::cash::DealView;
use engine::document::{BasedOnCheck, Phase};
use engine::meta::derived;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{
    Basis, ByCap, CapSource, DocDraft, DocInvariants, FieldSet, FromBasis, Remainder, Taken,
    TypedRow,
};
use engine::vat::VatRate;
use kernel::{NetAmount, Share};

use crate::domain::rows::sums_by_rate;
use crate::domain::sign::Sign;
use crate::invoices::documents::INCOMING;
use crate::invoices::documents::common::{
    check_contract, check_vat_payer, contract_key, opt_str, supplier_duplicate, vat_tax_ref,
};
use crate::invoices::documents::rows::{
    self, IncomingInvoiceRow, IncomingInvoiceTables, InvoiceQty, InvoiceRow, InvoiceTotals, ROWS,
};
use crate::invoices::queries::input_credit::rows as input_rows;
use crate::invoices::queries::input_credit::schedule;
use crate::model::codes::CreditUsage;
use crate::model::rates::{money, ua_date};
use crate::model::sources::{PURCHASE, PURCHASES_OF, is_purchase};
use crate::registers::vat_invoices::{
    self as register, InvoiceBasis, InvoiceDirection, InvoiceKind, InvoiceMovement,
};
use crate::rules::VatNotice;

mod credit_month;
mod model;

pub use credit_month::{credit_right_date, drawing_month_open, suspended_days};
pub use model::{
    IncomingTaxInvoice, IncomingTaxInvoiceHeader, SUSPENDED_FROM_HINT, SUSPENDED_FROM_LABEL,
};

/// Registers the document.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(IncomingTaxInvoice)
        .typed::<IncomingTaxInvoice>()
        .invariants()
        .based_on::<ByCap<SupplySupplierDeal>>()
        .based_on::<ByCap<VatInputDeal>>()
        .legal_path(super::DATED_BY_EVENT);
    m.document_mark(&UNCONFIRMED_MARK);
}

/// A registration «на підставі» a purchase (`Cap::Supply(Supplier)`), filled by
/// [`fill_from_source`].
impl FromBasis<ByCap<SupplySupplierDeal>> for IncomingTaxInvoice {
    fn from_basis(
        basis: &CapSource<DealView>,
        taken: &Taken,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        // Takes the remainder of the purchase: its first event less what the posted registrations
        // that refer to it took (the same count as in «Заповнити за надходженням»).
        taken.rest(|took| fill_from_source(ctx, basis, doc, &registered(took)))
    }
}

/// A registration «на підставі» a document with input VAT (`Cap::VatInput`: the fee of a commission
/// agent, the services of a processor), filled by [`fill_from_source`].
impl FromBasis<ByCap<VatInputDeal>> for IncomingTaxInvoice {
    fn from_basis(
        basis: &CapSource<DealView>,
        taken: &Taken,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        // Takes the remainder of the purchase: its first event less what the posted registrations
        // that refer to it took (the same count as in «Заповнити за надходженням»).
        taken.rest(|took| fill_from_source(ctx, basis, doc, &registered(took)))
    }
}

const H: <IncomingTaxInvoiceHeader as FieldSet>::Ids = IncomingTaxInvoiceHeader::F;

/// The purchase of a registration: a posted purchase (any type with `Cap::Supply(Supplier)`) of
/// the supplier.
fn purchase_choices(f: FieldMeta) -> FieldMeta {
    f.choice(
        ChoiceParam::values("$status", &["POSTED"]).message(
            "{value} не проведено: ПН постачальника реєструють за проведеним надходженням",
        ),
    )
    .choice(
        // A purchase (`Cap::Supply(Supplier)`) of the deal party, in one condition.
        ChoiceParam::field(&format!("@{}", PURCHASES_OF.code), H.counterparty).message(
            "{value} — не закупівля від цього постачальника: ПН постачальника реєструють за його документом надходження",
        ),
    )
}

impl DocumentType for IncomingTaxInvoice {
    /// «Заповнити за надходженням» (the contract of «Заповнити»). The command needs the purchase
    /// chosen (its `needs`: without it, the core shows the command unavailable). What is left of
    /// the first event of the purchase is not cheap to read (its registrations and advances), so a
    /// purchase already taken whole is rejected on press as an error of the field «Документ
    /// надходження» (`purchase_fill_refusal`), and the check stays the default.
    fn fill_command(&self) -> Option<&'static str> {
        Some(crate::usecases::INCOMING_INVOICE_FILL)
    }

    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            INCOMING,
            "Вхідна податкова накладна",
            "Вхідні податкові накладні")
.total_labels(&crate::invoices::documents::rows::InvoiceTotals::LABELS)
        // The supplier's tax invoice is registered once (п. 198.6 ПКУ): a second registration
        // doubles the tax credit.
        .one_per_base(
            "Повторна реєстрація тієї самої податкової накладної постачальника подвоїть \
             податковий кредит (п. 198.6 ПКУ).",
        )
        // `vat_events`: the compensating liabilities of п. 198.5 «а» / ст. 199 ПКУ
        .moves(&["vat.invoices", "vat_events"])
        // The tax invoice of the supplier belongs to the deal of the purchase it is registered on.
        .capability(engine::Cap::Basis(engine::caps::BasisDeal::Sets))
        // This is the supplier's tax invoice that the organization records (п. 198.6 ПКУ), the
        // target of the notices of other modules that ask to record one (`Fix::document_with`).
        .capability(engine::caps::Cap::TaxInvoice(engine::settlements::Side::Supplier))
        .number_prefix("ВПН-")
        .hryvnia_only()
        .based_on_capability(PURCHASE)
        // The fee of a commission agent, the services of a processor (п. 198.1, 198.6 ПКУ).
        .based_on_capability(Cap::VatInput)
        // The supplier dates its tax invoice by its first event, which may be our prepayment
        // (п. 187.1 ПКУ), so it may legally be earlier than the receipt it is entered on.
        .base_date(BaseDate::may_precede("the tax invoice of the supplier is dated by his first event, which may be a prepayment before the receipt (п. 187.1 ПКУ); the tax credit follows the registration in ЄРПН, checked by the dates of the invoice itself"))
        // A supplier's tax invoice registered «на підставі» a purchase is the invoice of that
        // supply (п. 198.6, 201.1 «г», «д», 201.7 ПКУ), so it takes that purchase's supplier and
        // contract: the registrations of a purchase are found by their base too
        // (`purchase_remainder`, the fill and the rejection of a second one, the incoming
        // adjustment of a return). These fields are read-only while the purchase is its base; the
        // tax invoice of another supplier is registered on that supplier's own purchase or without
        // a base.
        .base_side(
            BaseSide::header(H.counterparty)
                .fixed()
                .message("ПН постачальника реєструється на підставі «{base}», де постачальник — «{expected}»: це ПН саме цього постачання, а не «{value}»"),
        )
        .base_side(BaseSide::header(H.contract).fixed())
        .command(
            DocumentCommand::new(crate::usecases::INCOMING_INVOICE_FILL, "Заповнити за надходженням")
                .hint("Постачальник, договір, дата ПН (якщо порожня) і рядки з ПДВ — з документа надходження; наявні рядки замінюються (Alt+F)")
                .needs(&[H.purchase.name()]),
        )
        .header_of::<IncomingTaxInvoiceHeader>()
        .tables_of::<IncomingInvoiceTables>()
        .totals_of::<InvoiceTotals>()
    }

    /// «На підставі» a purchase fills the supplier, contract, date and the item rows with the VAT
    /// of the purchase; the accountant enters the supplier's invoice number. Choosing the purchase
    /// in the field of a registration without rows fills it the same way as «на підставі».
    fn fields_changed(
        &self,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        changed: &[String],
    ) -> Result<()> {
        if !changed.iter().any(|c| c == H.purchase.name())
            || doc
                .rows(ROWS)
                .iter()
                .any(|r| !r.blank_at(InvoiceRow::F.item))
        {
            return Ok(());
        }
        match purchase_of(ctx, doc)? {
            Some(src) => {
                let taken =
                    engine::typed::Taken::of(ctx, engine::typed::AnyDocRef(src.id), &doc.id)?;
                fill_from_source(
                    ctx,
                    &purchase_source(ctx, &src)?,
                    doc,
                    &registered(taken.docs()?),
                )
            }
            None => Ok(()),
        }
    }

    /// The supplier's tax invoice exists only for a purchase from a resident VAT payer with VAT
    /// (п. 198.6, 201.1 ПКУ); import and services of a nonresident lead elsewhere.
    fn based_on_check(
        &self,
        ctx: &dyn engine::InteractiveReads,
        src: &Document,
    ) -> Result<BasedOnCheck> {
        crate::invoices::documents::based_on::incoming_invoice(ctx, src)
    }

    /// Warns about: a credit not covered by the first event on the date of the document (it is
    /// recognized on the date of the first event, ПКУ п. 198.2); an entered share of the previous
    /// year that differs from the supplies of that year in the database, in which case the database
    /// is used (ст. 199 ПКУ); untaxed supplies of the organization while the use of the purchase is
    /// not chosen (ст. 199 ПКУ).
    ///
    /// Each of these reads the books or other documents (the first event, the other registrations
    /// of the purchase, the supplies of the year, the uses of the goods), so they are warnings of
    /// the posting, not of the form.
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != Phase::Commit || !out.shows_warnings() {
            return Ok(());
        }
        if let Some(w) = first_event_warning(ctx, doc)? {
            out.notice(Notice::on(
                VatNotice::CreditAfterFirstEvent,
                FieldError::new(ROWS, w),
            ));
        }
        // An invoice entered next month offers the month it is drawn up in.
        if let Some(w) = credit_month::later_month_note(ctx, doc)? {
            out.notice(Notice::on(
                VatNotice::CreditMonthLater,
                FieldError::new("date", w),
            ));
        }
        if let Some(w) = purchase_warning(ctx, doc)? {
            out.notice(Notice::on(
                VatNotice::PurchaseRegisteredTwice,
                FieldError::new(H.purchase.name(), w),
            ));
        }
        if doc.header.read(H.credit_usage)? == Some(CreditUsage::Mixed)
            && let Some(share) =
                crate::invoices::queries::compensating::taxable_share(ctx, &doc.org, doc.date)?
        {
            for (code, w) in share.notes {
                out.notice(Notice::on(
                    code,
                    FieldError::new(crate::invoices::queries::compensating::USAGE_FIELD, w),
                ));
            }
        }
        // If the right to the goods of this invoice's advance was assigned before its registration,
        // the liabilities of п. 198.5 ПКУ follow the credit.
        for w in assigned_advance_warnings(ctx, doc)? {
            out.notice(Notice::on(
                VatNotice::AdvanceAssignedBeforeRegistration,
                FieldError::new(ROWS, w),
            ));
        }
        // An organization with untaxed supplies, the use not chosen.
        if let Some(w) = crate::invoices::queries::compensating::unmarked_use_warning(ctx, doc)? {
            out.notice(Notice::on(
                VatNotice::CreditUsageNotChosen,
                FieldError::new(crate::invoices::queries::compensating::USAGE_FIELD, w),
            ));
        }
        // Covers an invoice entered after the goods were used untaxed: the uses posted before it
        // charged the liabilities of п. 198.5 ПКУ without it. This applies whether or not it is
        // marked for an untaxed use, because the liabilities of goods without the credit wait for
        // its registration (`engine::vat::compensated`; the walk names only the stale uses).
        {
            let mut items: Vec<Id> = Vec::new();
            for r in doc.rows(ROWS) {
                if let Some(item) = r.read(crate::invoices::documents::rows::InvoiceRow::F.item)? {
                    items.push(item.id());
                }
            }
            let from = match doc.header.read(H.supplier_date)? {
                Some(d) => d.min(doc.date),
                None => doc.date,
            };
            // The uses of the locked period: charged by this document, not to be reposted.
            let locked = locked_pending(ctx, doc)?;
            let except: Vec<Id> = match &locked {
                Some(l) => l.parts.iter().map(|p| p.recorder).collect(),
                None => Vec::new(),
            };
            if let Some(n) = engine::vat::compensated::purchase_repost_warning_except(
                ctx, doc, &items, from, &except,
            )? {
                out.notice(n.at(ROWS));
            }
            if let Some(l) = locked {
                let rates = engine::vat::VatRates::on(ctx, l.date)?;
                let mut vat = Amount::ZERO;
                for p in &l.parts {
                    let line = engine::vat::conditional::ConditionalLine {
                        rate: p.rate,
                        min_base: None,
                    };
                    if let Some((_, v)) = engine::vat::conditional::liability(&rates, &line, p.cost)
                    {
                        vat += v;
                    }
                }
                if let Some(n) =
                    engine::vat::locked_pending::warning(ctx, &l.parts, vat, l.registered, l.date)?
                {
                    out.notice(n.at(ROWS));
                }
            }
        }
        Ok(())
    }

    /// The state is «Не підтверджена обліковими даними» while the first event of purchases does not
    /// cover the credit of the posted invoice, and «Підтверджена обліковими даними» once it does.
    /// It changes by itself when a payment or a receipt appears in the books, because the
    /// calculator `vat.input_credit` recognizes the credit on its date (ПКУ п. 198.2).
    fn business_state(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
    ) -> Result<Option<BusinessState>> {
        credit_state(ctx, doc)
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        rows::recalc_document_rows(ctx, doc)
    }

    /// Books the tax credit by the supplier's tax invoice on the date of the document: Дт 641 (ПДВ)
    /// Кт 644 and the `vat.invoices` movements by rate. The calculator `vat.input_credit` moves the
    /// part that the first event of purchases does not cover on that date to the date of the first
    /// event that covers it (ПКУ п. 198.2, [`crate::invoices::queries::input_credit`]).
    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = IncomingTaxInvoiceHeader::read(&doc.header)?;
        let totals = InvoiceTotals::read(&doc.totals)?;
        let (cp, contract) = (Some(h.counterparty), h.contract);
        let mut set = MovementSet::new();
        set.entry(
            acc::entry(
                acc::TAXES.with(Some(vat_tax_ref(ctx)?)),
                acc::TAX_CREDIT.with((cp, contract)),
                totals.vat,
            )
            .content(input_rows::content(doc, None)?),
        );
        for m in register::movements(
            &InvoiceMovement {
                counterparty: cp,
                contract,
                direction: InvoiceDirection::In,
                kind: InvoiceKind::Invoice,
                basis: InvoiceBasis::Other,
                positive: true,
            },
            &rows::rate_sums(doc.rows(ROWS))?,
        ) {
            set.movement(m);
        }
        crate::invoices::queries::compensating::post_liabilities(
            ctx,
            doc,
            &format!("за ПН № {}", h.supplier_number),
            &mut set,
        )?;
        // Charges here, on the first open day but not earlier than the registration (as
        // `engine::vat::locked_pending` does), the liabilities of п. 198.5 ПКУ that an assignment
        // of the right to the goods of this advance in the locked period owes on this credit.
        post_assigned_advances(ctx, doc, &h.supplier_number, &mut set)?;
        // Charges here, on the first open day, the compensating liabilities of п. 198.5 ПКУ that
        // waited for this registration in documents of the locked period
        // (`engine::vat::locked_pending`).
        if let Some(locked) = locked_pending(ctx, doc)? {
            // The VAT booked is for the warning of `check`.
            let _vat: Amount = engine::vat::locked_pending::post(
                ctx,
                &mut set,
                &locked.parts,
                locked.date,
                (INCOMING, &h.supplier_number),
            )?;
        }
        Ok(set)
    }
}

/// For a registration `doc`: the п. 198.5 ПКУ liabilities that assignments of the right to its
/// advance's goods owe on its credit ([`engine::ports::AssignedAdvances`]), and the day from which
/// the registration charges those of the locked period. Empty without the port, a contract or a
/// credit.
fn assigned_advance_charges(
    ctx: &dyn PostingReads,
    doc: &Document,
) -> Result<(Vec<engine::ports::AssignedAdvanceCharge>, Date)> {
    let registered = credit_right_date(doc)?;
    let date = engine::vat::locked_pending::charge_date(ctx, &doc.org, registered)?;
    let (Some(port), Some(contract)) = (
        ctx.port::<dyn engine::ports::AssignedAdvances>(),
        doc.header.read(H.contract)?,
    ) else {
        return Ok((Vec::new(), date));
    };
    let Some(counterparty) = doc.header.read(H.counterparty)? else {
        return Ok((Vec::new(), date));
    };
    let Some(credit) = InvoiceTotals::read_draft(&doc.totals)
        .strict()?
        .vat
        .filter(|v| v.is_positive())
    else {
        return Ok((Vec::new(), date));
    };
    let drawn = match doc.header.read(H.supplier_date)? {
        Some(d) => d,
        None => doc.date,
    };
    let lock = engine::vat::locked_pending::lock_date(ctx, &doc.org)?;
    let charges = port.owed(
        ctx,
        &doc.org,
        &engine::ports::AdvanceCredit {
            counterparty: counterparty.id(),
            contract: contract.id(),
            invoice: doc.id,
            drawn,
            registered,
            credit,
        },
        lock,
    )?;
    Ok((charges, date))
}

/// Books the liabilities of the locked period's assignments ([`assigned_advance_charges`]): Дт 644
/// «постачальник» Кт 641 (ПДВ) and, per rate, the event `NOT_OBJECT_USE` naming the assignment
/// (`engine::ports::ASSIGNMENT_ATTR`). These feed the consolidated tax invoice of type 08 of
/// «Сформувати ПН», whose графа 2 is this tax invoice of the supplier.
fn post_assigned_advances(
    ctx: &PostingCtx<'_>,
    doc: &Document,
    number: &str,
    set: &mut MovementSet,
) -> Result<()> {
    let (charges, date) = assigned_advance_charges(ctx, doc)?;
    let h = IncomingTaxInvoiceHeader::read(&doc.header)?;
    let at = Moment::end_of(date);
    let rates = engine::vat::VatRates::on(ctx, date)?;
    let tax = engine::vat::liability::vat_tax_id(ctx)?;
    for c in charges.iter().filter(|c| c.locked) {
        let vat = c.vat();
        if !vat.is_positive() {
            continue;
        }
        let assignment = match ctx.document_title(&c.assignment)? {
            Some(t) => t,
            None => c.assignment.to_string(),
        };
        let mut parties = vec![h.counterparty.id().to_string()];
        if let Some(c) = h.contract {
            parties.push(c.id().to_string());
        }
        let entry = GlEntry::between(acc::TAX_CREDIT.account(), acc::TAX_LIABILITIES.account(), vat)
            .dr_subs(parties.iter())
            .content(format!(
            "Податкові зобов'язання з ПДВ за пп. «а» п. 198.5 ПКУ: право на товар за авансом відступлено ({assignment}), ПН № {number} зареєстровано після закриття місяця відступлення"
        ))
        .at(at);
        set.entry(engine::vat::liability::direct(entry, tax.as_deref()));
        for (rate, base, v) in &c.parts {
            // The attributes: the rate and the base (the consolidated tax invoice reads them), the
            // document and the assignment (`engine::ports::ASSIGNMENT_ATTR`).
            let attrs = engine::vat::attrs::VatEventAttrs {
                vat_rate: engine::vat::attrs::VatEventAttrs::rate_of(rate)?,
                doc_type: Some(INCOMING.to_string()),
                base: Some(*base),
                assignment: Some(c.assignment),
                ..Default::default()
            };
            set.movement(
                engine::vat::VatEvent::out(engine::vat::conditional::Use::NotObject.event().code())
                    .amounts(*base + *v, *v)
                    .rate(&rates, rate)
                    .attrs(attrs)
                    .movement()
                    .at(at),
            );
        }
    }
    Ok(())
}

/// The warnings for a registration whose advance was assigned before it
/// ([`assigned_advance_charges`]): the liabilities are charged by this document (the assignment is
/// in the locked period) or by a repost of the assignment.
fn assigned_advance_warnings(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<String>> {
    let (charges, date) = assigned_advance_charges(ctx, doc)?;
    let mut out = Vec::new();
    for c in &charges {
        let assignment = match ctx.document_title(&c.assignment)? {
            Some(t) => t,
            None => c.assignment.to_string(),
        };
        let vat = money(c.vat());
        out.push(if c.locked {
            format!(
                "До реєстрації цієї ПН право на товар за цим авансом відступлено ({assignment}), а місяць відступлення закрито: ПЗ за пп. «а» п. 198.5 ПКУ {vat} нараховує ця ПН датою {} (Дт 644 Кт 641) — у періоді, коли виник податковий кредит; «Сформувати ПН» складе зведену ПН типу 08",
                ua_date(date)
            )
        } else {
            format!(
                "До реєстрації цієї ПН право на товар за цим авансом відступлено ({assignment}): ПЗ за пп. «а» п. 198.5 ПКУ {vat} у періоді податкового кредиту нарахує перепроведення документа відступлення — перепроведіть його"
            )
        });
    }
    Ok(out)
}

/// For a registration `doc`: the compensating liabilities that are still waiting on the uses, in
/// the locked period, of the goods of its purchase, and the day they are charged on
/// ([`engine::vat::locked_pending`]); `None` if there are none.
struct LockedPending {
    parts: Vec<engine::vat::locked_pending::LockedPart>,
    registered: Date,
    date: Date,
}

fn locked_pending(ctx: &dyn PostingReads, doc: &Document) -> Result<Option<LockedPending>> {
    let Some(purchase) = doc.header.read(H.purchase)? else {
        return Ok(None);
    };
    let mut items: Vec<Id> = Vec::new();
    for r in doc.rows(ROWS) {
        if let Some(item) = r.read(InvoiceRow::F.item)?
            && !items.contains(&item.id())
        {
            items.push(item.id());
        }
    }
    let parts = engine::vat::locked_pending::parts(
        ctx,
        &doc.org,
        engine::typed::AnyDocRef(purchase.id()),
        &items,
        doc.date,
    )?;
    if parts.is_empty() {
        return Ok(None);
    }
    let registered = credit_right_date(doc)?;
    let date = engine::vat::locked_pending::charge_date(ctx, &doc.org, registered)?;
    Ok(Some(LockedPending {
        parts,
        registered,
        date,
    }))
}

/// The structural invariants of the registration (`engine::typed::DocInvariants`): the organization
/// and the contract, the rows, the dates of the supplier's tax invoice and of its registration, a
/// tax invoice registered twice. The document is read as a draft, so its errors come with the
/// generic ones. A blank supplier's date or supplier raises only its own error.
impl DocInvariants for IncomingTaxInvoice {
    type Reading = DocDraft<IncomingTaxInvoice>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let (h, date) = (&doc.header, doc.doc.date);
        let supplier_date = doc.required(&h.supplier_date, H.supplier_date)?;
        let cp = doc.required(&h.counterparty, H.counterparty)?;
        check_vat_payer(ctx, &doc.doc.org, date, errors)?;
        check_contract(ctx, &doc.doc.org, h.contract, Some(cp), errors)?;
        rows::check_rows(doc.tables.goods.iter().map(|r| &r.line), errors);
        // A blank registration date means the date of the document (`fill`).
        // saturate: a blank registration date means the date of the document (the comment above)
        let registration = h.registration_date.unwrap_or(date);
        if supplier_date > date {
            errors.push(
                H.supplier_date
                    .error("Дата складання ПН не може бути пізнішою за дату документа"),
            );
        }
        if registration < supplier_date {
            errors.push(
                H.registration_date
                    .error("Дата реєстрації в ЄРПН не може бути ранішою за дату складання ПН"),
            );
        }
        // п. 198.6 абз. 5 ПКУ: only the credit by a tax invoice registered «з порушенням строку
        // реєстрації» belongs to the period of the registration. An invoice registered in time
        // confirms the credit on the date of the first event (п. 198.2), even when the registration
        // falls in the next month.
        if registration > date {
            let deadline = crate::domain::rules::DeadlineRules::load(ctx, supplier_date)?
                .deadline(supplier_date);
            if registration > deadline {
                errors.push(H.registration_date.error(format!(
                    "ПН зареєстровано із запізненням (строк — до {}), тож податковий кредит — не раніше реєстрації: дата документа має бути не раніше {} (п. 198.6 ПКУ)",
                    ua_date(deadline),
                    ua_date(registration)
                )));
            }
            // п. 201.10, 198.6 ПКУ: only a tax invoice already in ЄРПН gives the credit. The date
            // of the document no longer bounds the registration here, so today does. A registration
            // that has passed stays passed: a repost gives the same result.
            if registration > ctx.app().today() {
                errors.push(H.registration_date.error(format!(
                    "ПН ще не зареєстровано: {} ще не настало. Податковий кредит дає лише зареєстрована в ЄРПН накладна (п. 198.6, 201.10 ПКУ) — проведіть документ після реєстрації",
                    ua_date(registration)
                )));
            }
        }
        // п. 198.6 абз. 4 ПКУ: the days of a suspension of the registration (п. 201.16) run from
        // the date of the suspension to the day before the registration by the decision.
        if let Some(suspended) = h.suspended_from {
            if suspended < supplier_date {
                errors.push(
                    H.suspended_from.error(
                        "Дата зупинення реєстрації не може бути ранішою за дату складання ПН",
                    ),
                );
            }
            if suspended >= registration {
                errors.push(H.suspended_from.error(
                    "Дата зупинення реєстрації має бути ранішою за дату реєстрації в ЄРПН (за рішенням про реєстрацію)",
                ));
            }
        }
        // п. 198.6 абз. 4, 5 ПКУ (the credit within 365 calendar days from the date the tax invoice
        // is drawn up) is the rule `vat.credit_only_registered_in_term`
        // (`crate::control::rules::credit_term`), which rejects the posting with 1001. A blank
        // number is reported by the generic checks; the duplicate is searched for with the number
        // as typed.
        // saturate: a blank number is reported by the generic checks (the comment above)
        let number = h.supplier_number.as_deref().unwrap_or("");
        let duplicate =
            supplier_duplicate(ctx, INCOMING, &doc.doc, &cp.id(), number, supplier_date)?;
        if let Some(other) = duplicate {
            errors.push(H.supplier_number.error(format!(
                "ПН № {number} від {} цього постачальника вже зареєстровано документом {other}",
                ua_date(supplier_date)
            )));
        }
        Ok(())
    }
}

/// The last day of the right to the tax credit by a supplier's tax invoice or adjustment `d`
/// (п. 198.6 ПКУ, п. 80 підрозд. 2 розд. XX): the term in force on the date it was drawn up (the
/// document's own date if that is blank), plus the days its registration was suspended
/// ([`suspended_days`]).
pub fn final_credit_day(ctx: &dyn engine::BoundedReads, d: &Document) -> Result<chrono::NaiveDate> {
    let supplied = match d.header.read(H.supplier_date)? {
        Some(s) => s,
        None => d.date,
    };
    Ok(
        crate::domain::rules::DeadlineRules::load(ctx, supplied)?.final_credit_day(supplied)
            + chrono::Duration::days(suspended_days(ctx, d, supplied)?),
    )
}

/// The header field of the purchase the supplier's tax invoice is registered by.
pub const PURCHASE_FIELD: &str = H.purchase.name();

/// The purchase named in the field [`PURCHASE_FIELD`], `None` while it is blank.
pub fn purchase_of(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<Document>> {
    match purchase_id_of(doc) {
        Some(p) => ctx.document_opt(&p),
        None => Ok(None),
    }
}

/// The purchase named in the field [`PURCHASE_FIELD`] of a registration (`None` if the field is
/// blank or unreadable).
pub fn purchase_id_of(doc: &Document) -> Option<Id> {
    match doc.header.read(H.purchase) {
        Ok(Some(p)) => Some(p.id()),
        _ => None,
    }
}

/// The purchase `src` (of the field [`PURCHASE_FIELD`]) as the source of [`fill_from_source`]:
/// its deal read through the view of the core.
pub fn purchase_source(
    ctx: &dyn engine::InteractiveReads,
    src: &Document,
) -> Result<CapSource<DealView>> {
    <ByCap<SupplySupplierDeal> as Basis>::read(ctx, src)
}

/// Fills a registration of the supplier's tax invoice from its source, a purchase (also named in
/// the field [`PURCHASE_FIELD`]) or a document with input VAT (`Cap::VatInput`: the fee of a
/// commission agent, the services of a processor): the supplier, the contract, the date of the tax
/// invoice (when blank) and the item rows with the VAT of the source. Used by «Ввести на підставі»,
/// by choosing the purchase in the field of a registration without rows, and by the command
/// «Заповнити за надходженням» (`vat.incomingInvoice.fill`).
pub fn fill_from_source(
    ctx: &dyn engine::BoundedReads,
    source: &CapSource<DealView>,
    doc: &mut Document,
    registered: &[Document],
) -> Result<()> {
    let src = &source.doc;
    // The deal party and the contract of the purchase (`counterparty`, `contract`), read through
    // the view of the core.
    if let Some(cp) = source.view.counterparty {
        rows::set(&mut doc.header, H.counterparty, cp);
    }
    if let Some(c) = source.view.contract {
        rows::set(&mut doc.header, H.contract, c);
    }
    // The field names any purchase (`Cap::Supply(Supplier)`), a receipt of goods and services as
    // well as one of non-current assets. A document that only has input VAT (`Cap::VatInput`) is
    // the base, not the purchase.
    if is_purchase(ctx.app(), &src.doc_type) {
        rows::set(
            &mut doc.header,
            H.purchase,
            engine::typed::Link::new(src.id),
        );
    }
    // The supplier's date is derived for a purchase and taken from the source for a document with
    // input VAT.
    if !is_purchase(ctx.app(), &src.doc_type)
        && !derived::is_manual(&doc.header, H.supplier_date.name())
    {
        let date = Value::String(src.date.to_string());
        derived::set_manual_value(&mut doc.header, H.supplier_date.name(), date);
    }
    // A document that is not a purchase of its rows names the rows of the supplier's tax invoice
    // itself (`Cap::VatInput`: the fee of a commission agent, the services of a processor).
    let (rows_of, gross, vat) = match engine::vat::input::input_rows(ctx, src) {
        Some(input) => {
            let input = input?;
            let mut only = src.clone();
            only.tables.clear();
            only.tables.insert("services".into(), input.rows);
            (only, input.gross, input.vat)
        }
        // The totals of a purchase under a contract in a foreign currency are in that currency,
        // while the tax invoice takes the hryvnias of its first event (п. 188.1, 201.1 ПКУ).
        None => {
            let (gross, vat) = crate::invoices::queries::first_event::supply_in_uah(
                ctx,
                src,
                crate::invoices::queries::first_event::Direction::In,
            )?;
            (src.clone(), gross, vat)
        }
    };
    // For a purchase, takes only the part of its first event that no other registration of the
    // purchase took (п. 198.2, 198.6 ПКУ; the supplier's tax invoice of the remainder above an
    // advance, п. 187.1, 201.7).
    let (part, part_vat) = match purchase_remainder(ctx, src, registered.to_vec())? {
        Some(r) if r.gross < gross => (r.gross, r.vat),
        _ => (gross, vat),
    };
    let mut rows =
        crate::invoices::documents::generator::rows_for_part(ctx, &rows_of, part, part_vat, gross)?;
    if rows.is_empty() && part.is_positive() {
        rows = rows_of_objects(ctx, &rows_of, part, gross)?;
    }
    // Marks the rows as non-current assets according to the source (`asset_mark` reads it from the
    // source too; the field shows it in the form).
    if crate::model::sources::is_asset_acquisition(ctx.app(), &src.doc_type) {
        for r in &mut rows {
            rows::set(r, IncomingInvoiceRow::F.non_current_assets, true);
        }
    }
    *doc.rows_mut(ROWS) = rows;
    if doc.comment.trim().is_empty() {
        doc.comment = format!("За документом {}", ctx.repr(&src.id.to_string())?);
    }
    Ok(())
}

/// The rows of a purchase whose rows name an object of another catalog instead of nomenclature (a
/// receipt of non-current assets names the asset card): the name of the object, one unit, the
/// amount without VAT and the rate of the row, in the share that `part` is of `whole` (with VAT).
/// The recalculation computes the VAT of a row (п. 201.1 ПКУ: the description of the supply, the
/// volume without VAT, the rate).
fn rows_of_objects(
    ctx: &dyn engine::BoundedReads,
    src: &Document,
    part: Amount,
    whole: Amount,
) -> Result<Vec<Row>> {
    let share = match Share::of(part.into(), whole.into()) {
        Some(Ok(s)) if whole.is_positive() && part < whole => s,
        _ => Share::WHOLE,
    };
    let mut out = Vec::new();
    for (table, rows) in &src.tables {
        // Reads the rows of a purchase of another module; an error names their VAT rate field by
        // the label of its form.
        let rate_label = ctx
            .app()
            .doc_field_label(&src.doc_type, Some(table), "vatRate");
        for r in rows {
            let amount = r.get_amount("amount")?;
            let rate = r.text_of("vatRate", &rate_label)?;
            if !amount.is_positive() || rate.is_empty() || !r.is_blank("item") {
                continue;
            }
            let mut name = String::new();
            for v in r.values() {
                // saturate(not_only_ids): the values of a row (numbers, dates, texts, references)
                // are scanned for a card; a value that is not an id is of another kind
                if let Some(id) = v.as_str().and_then(|s| Id::parse(s).ok())
                    && let Some(item) = ctx.catalog_item_opt(&id)?
                {
                    name = item.name;
                    break;
                }
            }
            if name.is_empty() {
                continue;
            }
            let net = amount.part(share, kernel::Rounding::Kopeck);
            let f = InvoiceRow::F;
            let mut row = Row::new();
            rows::set_taken(&mut row, f.description, name);
            if share.is_whole() {
                rows::set(&mut row, f.qty, InvoiceQty::ONE);
                rows::set(&mut row, f.price, rows::InvoicePrice::of(net.decimal()));
            }
            rows::set(&mut row, f.amount, NetAmount::from_amount(net));
            match VatRate::parse(&rate) {
                Some(r) => rows::set_taken(&mut row, f.vat_rate, r),
                // A code that is not a rate: the check of the registration names it.
                None => {
                    row.insert(f.vat_rate.name().to_string(), Value::String(rate));
                }
            }
            out.push(row);
        }
    }
    Ok(out)
}

/// What of the first event of a purchase the registrations of the supplier's tax invoices
/// already named in their field [`PURCHASE_FIELD`] took ([`purchase_remainder`]).
#[derive(Debug, Clone)]
pub struct PurchaseRemainder {
    /// The rise of the contract's first event that the purchase caused (with VAT): the receipt less
    /// the advance it settles (the supplier's tax invoice for the advance is on the date of the
    /// payment, п. 187.1, 201.7 ПКУ).
    pub first_event: Amount,
    pub first_event_vat: Amount,
    /// The posted registrations of the purchase other than the one being entered.
    pub registered: Vec<Document>,
    pub registered_gross: Amount,
    /// What is left for another registration (never below zero).
    pub gross: Amount,
    pub vat: Amount,
}

/// The part of the first event of the purchase `purchase` (a document of
/// [`crate::model::sources::PURCHASE`]) that its posted registrations `registered` have not taken
/// ([`registered`] of the documents that took from it, `engine::typed::Taken`, or
/// [`registrations_except`]), not counting the one being entered. `None` for a document that raised
/// no first event of purchases (not posted, or not a purchase by its rows). One supply may have
/// several tax invoices of the supplier (п. 201.7 ПКУ: a full or a partial supply). Together they
/// do not exceed its first event; the rest is an excess that the schedule of the credit does not
/// recognize.
pub fn purchase_remainder(
    ctx: &dyn engine::BoundedReads,
    purchase: &Document,
    registered: Vec<Document>,
) -> Result<Option<PurchaseRemainder>> {
    if !is_purchase(ctx.app(), &purchase.doc_type) || !purchase.is_posted() {
        return Ok(None);
    }
    let key = crate::invoices::queries::first_event::ContractKey {
        counterparty: engine::document::party::deal_party_id(ctx.app(), purchase)?,
        contract: purchase.header.get_id("contract")?,
    };
    let events = crate::invoices::queries::first_event::load_of_key(
        ctx,
        &purchase.org,
        crate::invoices::queries::first_event::Direction::In,
        MomentBound::end_of_day(
            // saturate: the end of all data is the last day of the last year the program supports
            kernel::dates::year_last_day(kernel::MAX_YEAR).unwrap_or(chrono::NaiveDate::MAX),
        ),
        key,
    )?
    .remove(&key)
    // saturate: a contract with no events of purchases: none
    .unwrap_or_default();
    if !events.iter().any(|e| e.recorder == purchase.id) {
        return Ok(None);
    }
    let (mut first_event, mut first_event_vat) = (Amount::ZERO, Amount::ZERO);
    for step in crate::invoices::queries::first_event::walk(events)
        .iter()
        .filter(|s| s.group.recorder == purchase.id && s.delta().is_positive())
    {
        first_event += step.delta();
        first_event_vat += step.delta_vat();
    }
    let mut registered_gross = Amount::ZERO;
    let mut registered_vat = Amount::ZERO;
    for d in &registered {
        registered_gross += schedule::gross_of(&sums_by_rate(d.rows(ROWS))?);
        // saturate: a blank document total is zero, as the form shows it
        registered_vat += d.totals.read(InvoiceTotals::F.vat)?.unwrap_or_default();
    }
    Ok(Some(PurchaseRemainder {
        first_event,
        first_event_vat,
        gross: (first_event - registered_gross).max_of(Amount::ZERO),
        vat: (first_event_vat - registered_vat).max_of(Amount::ZERO),
        registered,
        registered_gross,
    }))
}

/// The registrations among the documents that took from a purchase (`engine::typed::Taken`).
pub fn registered(took: &[Document]) -> Vec<Document> {
    took.iter()
        .filter(|d| d.doc_type == INCOMING)
        .cloned()
        .collect()
}

/// The posted registrations of a purchase but `except` ([`registrations_of`]).
pub fn registrations_except(
    ctx: &dyn engine::BoundedReads,
    purchase: &Document,
    except: Option<Id>,
) -> Result<Vec<Document>> {
    Ok(registrations_of(ctx, purchase)?
        .into_iter()
        .filter(|d| Some(d.id) != except)
        .collect())
}

/// The posted registrations of the supplier's tax invoices for a purchase: those that name it in
/// the field [`PURCHASE_FIELD`] and those entered «на підставі» it, each once, in date order.
pub fn registrations_of(
    ctx: &dyn engine::BoundedReads,
    purchase: &Document,
) -> Result<Vec<Document>> {
    // By the index of the links: those that name the purchase, then those «на підставі» it.
    let all: Vec<Document> = ctx
        .documents_referring(&purchase.id, INCOMING, PURCHASE_FIELD)?
        .into_iter()
        .filter(|d| d.org == purchase.org && d.is_posted())
        .chain(
            ctx.documents_based_on(&purchase.id)?
                .into_iter()
                .filter(|d| d.doc_type == INCOMING && d.is_posted()),
        )
        .filter(|d| !d.deletion_mark)
        .collect();
    let mut out: Vec<Document> = Vec::new();
    for d in all {
        if !out.iter().any(|r| r.id == d.id) {
            out.push(d);
        }
    }
    Ok(out)
}

/// The source of a registration: the purchase named in the field [`PURCHASE_FIELD`], else the
/// document it was entered «на підставі» (a purchase of another type, such as a receipt of
/// non-current assets, is only the base, see `fill_from_source`).
pub fn source_of(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<Document>> {
    match purchase_of(ctx, doc)? {
        Some(p) => Ok(Some(p)),
        None => match doc.based_on {
            Some(b) => ctx.document_opt(&b),
            None => Ok(None),
        },
    }
}

/// The mark of a non-current asset purchase on the rows of a registration of the supplier's tax
/// invoice. Д1 marks such rows «+» in table 2.1 графа 5, and for an adjustment of the invoice in
/// table 2.2 графа 3.2 («ознака здійснення операцій з придбання (будівництва, спорудження,
/// створення) необоротних активів», the footnotes of the form, наказ Мінфіну № 21 у ред. № 400).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AssetMark {
    /// The rows: the item, the gross (with VAT) and the mark.
    rows: Vec<(Option<Id>, Amount, bool)>,
}

impl AssetMark {
    /// Whether any row of the invoice is of non-current assets. This is the mark of an adjustment
    /// of the invoice (table 2.2 графа 3.2 has one row per adjustment; a mixed invoice is marked,
    /// unverified).
    pub fn any(&self) -> bool {
        self.rows.iter().any(|(_, _, m)| *m)
    }

    /// Whether the rows of `item` are of non-current assets (any row, if `item` is `None`, meaning
    /// a share of the invoice as a whole).
    pub fn of_item(&self, item: Option<Id>) -> bool {
        match item {
            Some(_) => self.rows.iter().any(|(i, _, m)| *i == item && *m),
            None => self.any(),
        }
    }

    /// The share of the non-current asset rows in the gross of the invoice. `None` if none or all
    /// of the rows are marked (`any` tells which); otherwise it is the part of table 2.1 that the
    /// row with «+» takes.
    pub fn mixed_share(&self) -> Result<Option<Share>> {
        let assets: Amount = self
            .rows
            .iter()
            .filter(|(_, _, m)| *m)
            .map(|(_, g, _)| *g)
            .sum();
        let whole: Amount = self.rows.iter().map(|(_, g, _)| *g).sum();
        if assets.is_zero() || assets == whole {
            return Ok(None);
        }
        // A share outside 0…1 (rows with negative sums) is an error, not «not mixed».
        Share::of(assets.into(), whole.into())
            .transpose()
            .map_err(|e| {
                Error::internal(format!(
                    "частка рядків необоротних активів у ПН ({assets} з {whole}): {e}"
                ))
            })
    }
}

/// The [`AssetMark`] of a registration. A row is marked by its field «Придбання необоротних
/// активів» ([`IncomingInvoiceRow::non_current_assets`]). Every row is marked if the source of the
/// registration has [`crate::model::sources::ASSET_ACQUISITION`] (a receipt of non-current assets);
/// this also covers registrations saved before the field existed.
pub fn asset_mark(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<AssetMark> {
    let by_source = source_of(ctx, doc)?
        .is_some_and(|s| crate::model::sources::is_asset_acquisition(ctx.app(), &s.doc_type));
    let mut out = AssetMark::default();
    for r in doc.rows(ROWS) {
        let amount = r.read(InvoiceRow::F.amount)?.map(NetAmount::amount);
        let vat = r.read(InvoiceRow::F.vat)?;
        // saturate: a blank amount or VAT of a row is zero (a lenient reading of a saved row), so
        // the row adds nothing to the gross of the invoice
        let gross = amount.unwrap_or_default() + vat.unwrap_or_default();
        // saturate: a blank mark means «no», since the field is `default` and rows saved before the
        // field existed have no mark
        let marked = by_source || mark_of(r)?.unwrap_or(false);
        out.rows
            .push((r.read(InvoiceRow::F.item)?.map(|i| i.id()), gross, marked));
    }
    Ok(out)
}

/// The «Придбання необоротних активів» mark of a row as saved (`None` if blank).
fn mark_of(r: &Row) -> Result<Option<bool>> {
    r.read(IncomingInvoiceRow::F.non_current_assets)
}

/// Whether some row of the supplier's tax invoice of a registration is of a purchase of
/// non-current assets ([`AssetMark::any`]).
pub fn acquires_assets(ctx: &ReadCtx<'_>, doc: &Document) -> Result<bool> {
    Ok(asset_mark(ctx, doc)?.any())
}

/// The day the supplier drew up the tax invoice of a registration (`supplierDate`; the document
/// date while it is blank). It gives the period of Д1 table 2.1 графа 3 and table 2.2 графа 3.1.
pub fn drawn_on(doc: &Document) -> Result<Date> {
    // saturate: an invoice without the supplier's date counts as drawn up on the document's own
    // date
    Ok(doc.header.read(H.supplier_date)?.unwrap_or(doc.date))
}

/// The VAT of the supplier's tax invoice of a registration (its totals).
pub fn invoice_vat(doc: &Document) -> Result<Amount> {
    // saturate: a blank document total is zero, as the form shows it
    Ok(doc.totals.read(InvoiceTotals::F.vat)?.unwrap_or_default())
}

/// What is left of the supplier's tax invoice of a registration for a decrease that has no
/// registered adjustment yet (line 15 of the VAT return): its gross less its decreasing (plus its
/// increasing) incoming adjustments, in total and by the item of its rows. Under Порядок № 1307
/// п. 23 («показники рядка податкової накладної, що коригується, зазначаються із знаком «-»»), the
/// row of an adjustment repeats the row of the invoice, so a decrease never takes more than the
/// invoice, and its row of the item, holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Unadjusted {
    /// With VAT.
    pub gross: Amount,
    /// By the item of the rows, with VAT (`None` for rows without an item: an advance by a generic
    /// row).
    pub by_item: Vec<(Option<Id>, Amount)>,
}

impl Unadjusted {
    /// Whether the invoice names the nomenclature of its rows.
    pub fn has_items(&self) -> bool {
        self.by_item.iter().any(|(i, _)| i.is_some())
    }

    /// What is left of the rows of `item` (never above the whole invoice, never below zero).
    pub fn of_item(&self, item: Option<Id>) -> Amount {
        self.by_item
            .iter()
            .filter(|(i, _)| *i == item)
            .map(|(_, a)| *a)
            .sum::<Amount>()
            .min_of(self.gross)
            .max_of(Amount::ZERO)
    }

    /// Takes `amount` off the invoice and off its rows of `item` (when it has them).
    pub fn take(&mut self, item: Option<Id>, amount: Amount) {
        self.gross -= amount;
        if let Some((_, a)) = self.by_item.iter_mut().find(|(i, _)| *i == item) {
            *a -= amount;
        }
    }

    fn add_rows(&mut self, rows: &[Row], sign: Sign) -> Result<()> {
        for r in rows {
            let item = r.read(InvoiceRow::F.item)?.map(|i| i.id());
            let part = sign.apply(
                r.read(InvoiceRow::F.amount)?
                    .map(NetAmount::amount)
                    // saturate: a blank amount in a row is zero, as the form shows it
                    .unwrap_or_default()
                    // saturate: a row without VAT (exempt, not an object) is zero
                    + r.read(InvoiceRow::F.vat)?.unwrap_or_default(),
            );
            match self.by_item.iter_mut().find(|(i, _)| *i == item) {
                Some((_, a)) => *a += part,
                None => self.by_item.push((item, part)),
            }
        }
        Ok(())
    }
}

/// [`Unadjusted`] of the supplier's tax invoice of a registration on `through`.
pub fn unadjusted(ctx: &dyn PostingReads, doc: &Document, through: Date) -> Result<Unadjusted> {
    use crate::invoices::documents::incoming_tax_adjustment::{adjustments_of, row_sign};
    let mut out = Unadjusted {
        gross: schedule::gross_of(&sums_by_rate(doc.rows(ROWS))?),
        by_item: Vec::new(),
    };
    out.add_rows(doc.rows(ROWS), Sign::Increase)?;
    for adj in adjustments_of(ctx, doc, through)? {
        // A change of the nomenclature holds its rows signed, so they are added as they are.
        let sign = Sign::of(row_sign(&adj)? > 0);
        out.gross += sign.apply(schedule::gross_of(&sums_by_rate(adj.rows(ROWS))?));
        out.add_rows(adj.rows(ROWS), sign)?;
    }
    Ok(out)
}

/// Whether the registration is of the supplier's tax invoice for an advance: its source (the field
/// [`PURCHASE_FIELD`] or the base) is not a purchase. This is the invoice of a prepayment, which
/// the refund of the prepayment corrects.
pub fn of_advance(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<bool> {
    Ok(!source_of(ctx, doc)?.is_some_and(|s| is_purchase(ctx.app(), &s.doc_type)))
}

/// The posted registrations of the supplier's tax invoices under a contract (under the supplier, if
/// the contract is blank) dated through `through`, in date order.
pub fn registrations_of_contract(
    ctx: &dyn PostingReads,
    org: &Id,
    key: crate::invoices::queries::first_event::ContractKey,
    through: Date,
) -> Result<Vec<Document>> {
    let by = match (key.contract, key.counterparty) {
        (Some(c), _) => IncomingTaxInvoiceHeader::K.contract.is(c),
        (None, Some(cp)) => IncomingTaxInvoiceHeader::K.counterparty.is(cp),
        (None, None) => return Ok(Vec::new()),
    };
    Ok(ctx
        .all_documents(&DocFilter {
            org: Some(*org),
            types: Some(vec![INCOMING.into()]),
            status: Some(DocStatus::Posted),
            include_deleted: Some(false),
            to: Some(through),
            where_: vec![by],
            ascending: true,
            ..Default::default()
        })?
        .into_iter()
        .filter(|d| !d.deletion_mark)
        .collect())
}

/// Warns about a registration whose purchase its other registrations already cover: together they
/// exceed the first event of the purchase. The schedule handles the credit of the excess; this only
/// names the registrations.
fn purchase_warning(ctx: &dyn PostingReads, doc: &Document) -> Result<Option<String>> {
    // Takes the purchase named in the field, else the purchase the document was entered on.
    let purchase = source_of(ctx, doc)?.filter(|d| is_purchase(ctx.app(), &d.doc_type));
    let Some(purchase) = purchase else {
        return Ok(None);
    };
    let Some(r) = purchase_remainder(
        ctx,
        &purchase,
        registrations_except(ctx, &purchase, Some(doc.id))?,
    )?
    else {
        return Ok(None);
    };
    if r.registered.is_empty() {
        return Ok(None);
    }
    let own = schedule::gross_of(&sums_by_rate(doc.rows(ROWS))?);
    let together = r.registered_gross + own;
    if together <= r.first_event {
        return Ok(None);
    }
    let mut names = Vec::new();
    for d in &r.registered {
        names.push(format!("«{}»", ctx.repr(&d.id.to_string())?));
    }
    Ok(Some(format!(
        "За надходженням «{}» уже зареєстровано {}: разом з цією реєстрацією вхідні ПН становлять {} з ПДВ, а перша подія за надходженням — {} (аванс, на який ПН постачальник склав на дату оплати, сюди не входить). Якщо це та сама ПН постачальника, не проводьте документ; податковий кредит понад першу подію не визнається (ПКУ п. 198.2, 198.6)",
        ctx.repr(&purchase.id.to_string())?,
        names.join(", "),
        money(together),
        money(r.first_event)
    )))
}

/// The rejection text for filling from a purchase whose first event its registrations have already
/// taken (or an advance covers whole); `None` if something is left.
pub fn purchase_fill_refusal(
    ctx: &dyn engine::BoundedReads,
    purchase: &Document,
    except: Option<Id>,
) -> Result<Option<String>> {
    let Some(r) = purchase_remainder(ctx, purchase, registrations_except(ctx, purchase, except)?)?
    else {
        return Ok(None);
    };
    if r.gross.is_positive() {
        return Ok(None);
    }
    let name = ctx.repr(&purchase.id.to_string())?;
    if r.registered.is_empty() {
        return Ok(Some(format!(
            "Надходження «{name}» повністю покрито попередньою оплатою: ПН на неї постачальник склав на дату оплати (п. 187.1, 201.7 ПКУ). Зареєструйте ту ПН без документа надходження: ПДВ → Вхідні податкові накладні → Створити."
        )));
    }
    let mut names = Vec::new();
    for d in &r.registered {
        names.push(format!("«{}»", ctx.repr(&d.id.to_string())?));
    }
    Ok(Some(format!(
        "За надходженням «{name}» уже зареєстровано вхідну податкову накладну {}: відкрийте її. Повторна реєстрація тієї самої ПН постачальника подвоїла б податковий кредит (п. 198.6 ПКУ): ПН за ним покривають усю першу подію надходження ({}). Якщо постачальник склав на цю поставку ще одну ПН, зареєструйте її окремо: ПДВ → Вхідні податкові накладні → Створити.",
        names.join(", "),
        money(r.first_event)
    )))
}

/// State code of an incoming tax invoice whose credit the first event does not cover.
pub const UNCONFIRMED: &str = "UNCONFIRMED";
/// State code of an incoming tax invoice whose whole credit is recognized.
pub const CONFIRMED: &str = "CONFIRMED";
/// The state «Не підтверджена обліковими даними».
pub const UNCONFIRMED_LABEL: &str = "Не підтверджена обліковими даними";
/// The state «Підтверджена обліковими даними».
pub const CONFIRMED_LABEL: &str = "Підтверджена обліковими даними";
/// The warning for an invoice that exceeds the first event.
pub const ABOVE_FIRST_EVENT: &str = "Сума податкової накладної перевищує суму підтверджених перших подій в обліку. Податковий кредит буде відображено після реєстрації надходження або оплати";

/// The credit state of a posted incoming tax invoice, read from the books: the part that the
/// calculator `vat.input_credit` took back on the invoice date and has not yet recognized on the
/// date of a later first event (the calculator's own rows of `vat.invoices` with the invoice as
/// recorder). It is cheap (the movements of one recorder), so the journal shows it on every row.
pub fn credit_state(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Option<BusinessState>> {
    let Some(CreditParts {
        gross,
        uncovered,
        uncovered_vat,
        recognized_later,
    }) = credit_parts(ctx, doc)?
    else {
        return Ok(None);
    };
    Ok(Some(if uncovered.is_positive() {
        BusinessState {
            code: UNCONFIRMED.into(),
            label: UNCONFIRMED_LABEL.into(),
            outcome: ValueOutcome::Attention,
            hint: Some(format!(
                "Перша подія в обліку (оплата чи надходження) підтверджує {} з {} (з ПДВ): податковий кредит {} (ПДВ з непокритих {}) буде відображено після реєстрації надходження або оплати (ПКУ п. 198.2)",
                money(gross - uncovered),
                money(gross),
                money(uncovered_vat),
                money(uncovered)
            )),
        }
    } else {
        BusinessState {
            code: CONFIRMED.into(),
            label: CONFIRMED_LABEL.into(),
            outcome: ValueOutcome::Done,
            hint: recognized_later.then(|| {
                "Податковий кредит визнано датами першої події в обліку (ПКУ п. 198.2)".to_string()
            }),
        }
    }))
}

/// The parts of the credit of a posted incoming tax invoice (`credit_state`): the gross amount
/// of its rows, the part the first event does not cover yet, the VAT of that part, and whether the
/// calculator moved anything at all.
struct CreditParts {
    gross: Amount,
    uncovered: Amount,
    uncovered_vat: Amount,
    recognized_later: bool,
}

fn credit_parts(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<CreditParts>> {
    if doc.doc_type != INCOMING || !doc.is_posted() || doc.deletion_mark {
        return Ok(None);
    }
    let gross = schedule::gross_of(&sums_by_rate(doc.rows(ROWS))?);
    if !gross.is_positive() {
        return Ok(None);
    }
    // Reads the calculator's rows with this invoice as recorder (a bounded read: the rows of one
    // recorder).
    let rows: Vec<_> = ctx
        .recorder_movements(&doc.id)?
        .into_iter()
        .filter(|m| {
            m.register == register::REGISTER
                && m.source == crate::calculators::vat_input_credit::CODE
        })
        .collect();
    // Taken back (−) and recognized later (+): what is still below zero is not covered.
    let net: Amount = rows
        .iter()
        .map(|m| {
            let g = m.row.amount(
                crate::registers::vat_invoices::VatInvoiceRecord::F
                    .base
                    .name(),
            )? + m.row.amount(
                crate::registers::vat_invoices::VatInvoiceRecord::F
                    .vat
                    .name(),
            )?;
            Ok(if m.sign < 0 { -g } else { g })
        })
        .sum::<Result<Amount>>()?;
    let uncovered = (-net).max(Amount::ZERO).min(gross);
    // The tax credit is the VAT of the part (not «податковий кредит на 24 000,00» when 4 000,00 of
    // VAT was moved).
    let uncovered_vat: Amount = (-rows
        .iter()
        .map(|m| {
            let v = m.row.amount(
                crate::registers::vat_invoices::VatInvoiceRecord::F
                    .vat
                    .name(),
            )?;
            Ok(if m.sign < 0 { -v } else { v })
        })
        .sum::<Result<Amount>>()?)
    .max(Amount::ZERO);
    Ok(Some(CreditParts {
        gross,
        uncovered,
        uncovered_vat,
        recognized_later: !rows.is_empty(),
    }))
}

/// The VAT of the part of a posted incoming tax invoice's credit that the first event does not
/// cover yet (the state «Не підтверджена обліковими даними»). `None` if it is confirmed, not posted
/// or not an incoming tax invoice. The signal «Вхідні ПН не підтверджені обліковими даними» counts
/// these.
pub fn unconfirmed_vat(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<Amount>> {
    Ok(credit_parts(ctx, doc)?
        .filter(|p| p.uncovered.is_positive())
        .map(|p| p.uncovered_vat))
}

/// The mark «Не підтверджена обліковими даними» of a posted incoming tax invoice (`engine::marks`):
/// the first event does not cover part of its credit ([`unconfirmed_vat`]). The signal «Вхідні ПН
/// не підтверджені обліковими даними» reads the organization's marked invoices by the key of the
/// mark, not every incoming invoice in the history with its movements. The rule reads the invoice
/// and its own movements of the credit calculator, which a payment or a receipt of the contract
/// rewrites within its call. So the mark follows the movements of the invoice
/// ([`engine::marks::DocMark::own_movements`]), and no source type of another module is named.
pub static UNCONFIRMED_MARK: engine::marks::DocMark = engine::marks::DocMark {
    code: "vat.incoming_unconfirmed",
    types: &[INCOMING],
    document_sources: &[],
    card_sources: &[],
    own_movements: true,
    rule: |ctx, d| Ok(unconfirmed_vat(ctx, d)?.is_some()),
    of_document: |_, _| Ok(Vec::new()),
    of_card: |_, _| Ok(Vec::new()),
};

/// Warns about an invoice whose credit the first event does not cover on its date: the part, and
/// when it is recognized (ПКУ п. 198.2: the date of the buyer's first event).
fn first_event_warning(ctx: &dyn PostingReads, doc: &Document) -> Result<Option<String>> {
    if doc.header.read(H.counterparty)?.is_none() {
        return Ok(None);
    }
    let key = contract_key(doc)?;
    let gross = schedule::gross_of(&sums_by_rate(doc.rows(ROWS))?);
    if !gross.is_positive() {
        return Ok(None);
    }
    let plan = schedule::load(ctx, &doc.org, key, Some(doc))?;
    deferral_text(ctx, doc, key, gross, plan.of(&doc.id))
}

/// The text about the parts of `doc`'s credit recognized after its date (`None` if the whole credit
/// is recognized on its date).
pub(crate) fn deferral_text(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    key: crate::invoices::queries::first_event::ContractKey,
    gross: Amount,
    pieces: &[schedule::Piece],
) -> Result<Option<String>> {
    let on_date = pieces
        .iter()
        .find(|p| p.moment == doc.moment())
        .map(|p| p.gross)
        // saturate: if no piece of the first event falls on the date of the invoice, nothing is
        // covered then (п. 198.2 ПКУ)
        .unwrap_or(Amount::ZERO);
    if on_date >= gross {
        return Ok(None);
    }
    let scope = match key.contract {
        Some(c) => format!("договором «{}»", ctx.repr(&c.to_string())?),
        None => format!("постачальником «{}»", ctx.repr(&opt_str(key.counterparty))?),
    };
    let later: Vec<String> = pieces
        .iter()
        .filter(|p| p.moment != doc.moment())
        .map(|p| format!("{} — {}", money(p.gross), ua_date(p.moment.date)))
        .collect();
    let credited: Amount = pieces.iter().map(|p| p.gross).sum();
    // The warning, then the amounts the part with VAT and its VAT, the tax credit.
    let vat_of = |part: Amount| -> Result<Amount> {
        // saturate: a blank document total is zero, as the form shows it
        let vat = doc.totals.read(InvoiceTotals::F.vat)?.unwrap_or_default();
        Ok(Amount::new(
            vat.decimal() * part.decimal() / gross.decimal(),
        ))
    };
    let mut text = format!(
        "{ABOVE_FIRST_EVENT} (ПКУ п. 198.2). Вхідні ПН за {scope} перевищують першу подію (оплату чи надходження) на {} на {} з ПДВ (податковий кредит {})",
        ua_date(doc.date),
        money(gross - on_date),
        money(vat_of(gross - on_date)?)
    );
    if !later.is_empty() {
        text.push_str(&format!("; визнано {}", later.join(", ")));
    }
    if credited < gross {
        text.push_str(&format!(
            "; {} ще не покрито першою подією — внесіть оплату постачальнику чи надходження",
            money(gross - credited)
        ));
    }
    Ok(Some(text))
}
