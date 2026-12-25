//! «Заява зі скаргою (Д6)» (`vat.complaint`): the application of п. 201.10 ПКУ, the annex Д6 of the
//! VAT return (J0215826 / F0215826, наказ МФУ № 21 у ред. наказу № 400, «Заява про допущення
//! продавцем товарів / послуг помилок при зазначенні обов'язкових реквізитів податкової накладної
//! та/або порушення продавцем / покупцем граничних термінів реєстрації в Єдиному реєстрі податкових
//! накладних податкової накладної та/або розрахунку коригування»).
//!
//! **Basis** (ПКУ п. 201.10, ред. від 01.11.2026): «У разі допущення продавцем … помилок при
//! зазначенні обов'язкових реквізитів податкової накладної … та/або порушення продавцем/покупцем
//! граничних термінів реєстрації в Єдиному реєстрі податкових накладних (крім … реєстрація яких
//! зупинена згідно з пунктом 201.16 …) податкової накладної та/або розрахунку коригування
//! покупець/продавець таких товарів/послуг має право додати до податкової декларації за звітний
//! податковий період заяву із скаргою на такого продавця/покупця. Таке право зберігається за ним
//! протягом 365 календарних днів, що настають за граничним терміном подання податкової декларації
//! за звітний (податковий) період, у якому не надано податкову накладну …». Порядок № 21 розд. III
//! п. 16: the application is the annex Д6 (in the text of zakon.rada the annex keeps its earlier
//! number «Д7»; the form of ред. № 400 is «Додаток 6», J0215826); the copies of the documents go to
//! the tax office within the term of the return.
//!
//! **What chekchek fills** ([`candidates`], the command «Заповнити» `vat.complaint.fill`, which the
//! form runs by itself on a new draft, `onNew`: the candidates are computed over the history of the
//! books, and `doc.new` reads by a key only):
//!
//! * purchases from a VAT payer whose first event (payment or receipt) is not covered by a
//!   registered incoming tax invoice after the supplier's deadline of registration (п. 201.10):
//!   «Податкова накладна», no number (виноска до графи 6);
//! * incoming tax invoices registered after that deadline (the date of the registration of the card
//!   or the import from M.E.Doc);
//! * issued decreasing adjustments the buyer has not registered within its term (15 / 18 days from
//!   the receipt, п. 192.1 абз. 5, п. 201.10, п. 89 підрозд. 2 розд. XX ПКУ): the complaint of the
//!   seller about the buyer.
//!
//! Only rows that are within the 365 days of the right and not in another posted application are
//! offered. The 365 days run from the deadline of the return of the period in which the deadline of
//! the registration passed ([`last_day_of_right`]; «Порушення строку реєстрації відбувається не в
//! місяці складання ПН і не в місяці постачання, а в той день, коли закінчився встановлений законом
//! строк реєстрації»). In the last month of that right, after the end it would have counted from
//! the month of the document, the application gets a warning, not an error (`check` of the
//! document). The accountant keeps, edits or adds rows (errors in the required details of a
//! received tax invoice are entered by hand), and the return of the month of the application
//! carries it as Д6. The document books nothing.

mod model;
pub mod print;

pub use model::{Complaint, ComplaintHeader, ComplaintKind, ComplaintRow, ComplaintTables};

use std::collections::BTreeMap;

use chrono::Duration;
use engine::ModuleBuilder;
use engine::core_catalogs::CounterpartyData;
use engine::document::Phase;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{AnyDocRef, DocDraft, DocInvariants, FieldSet, Kind, Ref, TableId, TypedRow};

use crate::domain::rules::DeadlineRules;
use crate::invoices::documents::incoming_tax_invoice::{
    self, IncomingTaxInvoiceHeader, RegistrationState,
};
use crate::invoices::documents::{INCOMING, TAX_ADJUSTMENT};
use crate::invoices::queries::first_event::{self, Direction};
use crate::invoices::registers::erpn::{self, Submitted};
use crate::model::rates::ua_date;
use crate::rules::VatNotice;

/// Code of the document.
pub const COMPLAINT: &str = <Complaint as Kind>::CODE;
/// The table of the application (table of Д6).
pub const ROWS_TABLE: TableId<ComplaintRow, ComplaintTables> = ComplaintTables::F.rows;

/// Registers the document and its print form.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(Complaint)
        .place("vat", 56)
        .print(print::ComplaintForm)
        .typed::<Complaint>()
        .invariants();
}

/// The last day of `org`'s right to file the application for a document whose registration deadline
/// was `deadline` (п. 201.10 ПКУ: «протягом 365 календарних днів, що настають за граничним терміном
/// подання податкової декларації за звітний (податковий) період, у якому … порушено граничні
/// терміни реєстрації»). It is 365 days after the filing deadline of the return for the buyer's
/// reporting period that holds `deadline`: a month, or the quarter of a ФОП (п. 202.3 ПКУ; read by
/// the single function `vat_return_period_holding`). For a tax invoice of 20.12.2025 (registration
/// deadline 18.01.2026, martial law), that is the January 2026 return, due 20.02.2026, so the right
/// runs through 20.02.2027. For a quarterly payer with a deadline in February 2027, it is the
/// return for the I quarter 2027, due 10.05.2027, so the right runs through 09.05.2028. The term is
/// the norm `vat.complaint_days` as of the registration deadline.
///
/// `None` means the right has no term: before 01.01.2014 (Закон № 657-VII), п. 201.10 gave the
/// buyer the right to attach the application to the return with no term in days.
pub fn last_day_of_right(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    deadline: Date,
) -> Result<Option<Date>> {
    right_from(ctx, org, deadline)
}

/// Returns the date 365 days (the norm on `date`) after the filing deadline of `org`'s return for
/// the reporting period that holds `date`.
fn right_from(ctx: &dyn engine::BoundedReads, org: &Id, date: Date) -> Result<Option<Date>> {
    let Some(days) = crate::model::norms::COMPLAINT_DAYS.on(ctx, date)? else {
        return Ok(None);
    };
    let cal = engine::calendar::NormCalendar::load(ctx)?;
    let period = engine::tax_profile::vat_return_period_holding(ctx, org, date)?;
    Ok(Some(
        period.filing_deadline(&cal)? + Duration::days(days.get()),
    ))
}

/// The end of the right counted from the reporting period of the document itself (the stricter
/// reading). An application dated after it but by [`last_day_of_right`] is accepted with a warning.
/// `None` if there is no term on the date (before 01.01.2014).
pub fn last_day_by_document_month(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    date: Date,
) -> Result<Option<Date>> {
    right_from(ctx, org, date)
}

/// The registration deadline of the document that a row complains about. For a decreasing
/// adjustment the buyer did not register, it is 15 (18) days from receipt (п. 192.1 абз. 5,
/// п. 201.10, п. 89 підрозд. 2 розд. XX ПКУ), that is, from the date it was sent to the buyer. For
/// a tax invoice or any other adjustment, it is the п. 201.10 deadline for its date.
pub fn registration_deadline(
    ctx: &dyn engine::BoundedReads,
    kind: Option<ComplaintKind>,
    date: Date,
    source: Option<Id>,
) -> Result<Date> {
    let rules = DeadlineRules::load(ctx, date)?;
    if kind == Some(ComplaintKind::Adjustment)
        && let Some(id) = source
        && let Some(d) = ctx.document_opt(&id)?
        && d.doc_type == TAX_ADJUSTMENT
        && !is_increase(&d)
        && let Some(rec) = erpn::submission(ctx, &id)?
        && crate::invoices::registers::erpn::simulator::buyer_registers(ctx, &d)?
    {
        return Ok(rules.buyer_deadline(rec.submitted_at));
    }
    Ok(rules.deadline(date))
}

/// A row the program offers.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub kind: ComplaintKind,
    pub counterparty: Option<Id>,
    pub date: Date,
    pub number: String,
    pub base: Amount,
    pub vat: Amount,
    pub description: String,
    pub source: Id,
}

/// Whether an issued adjustment increases the liabilities ([`crate::invoices::documents::tax_adjustment::effect`]).
fn is_increase(adj: &Document) -> bool {
    // saturate: an adjustment whose effect cannot be determined (a draft without a kind) is not an
    // increase
    crate::invoices::documents::tax_adjustment::is_increase(adj).unwrap_or(false)
}

fn row_of(c: &Candidate, ipn: String) -> Row {
    let f = ComplaintRow::F;
    let mut r = Row::new();
    set(&mut r, f.kind, c.kind);
    if let Some(cp) = c.counterparty {
        set(&mut r, f.counterparty, Ref::new(cp));
    }
    set(&mut r, f.ipn, ipn);
    set(&mut r, f.doc_date, c.date);
    if !c.number.is_empty() {
        set(&mut r, f.doc_number, c.number.clone());
    }
    set(&mut r, f.base, c.base);
    set(&mut r, f.vat, c.vat);
    set(&mut r, f.description, c.description.clone());
    set(
        &mut r,
        f.source_document,
        engine::typed::Link::new(c.source),
    );
    r
}

/// Sets a field of a row to the stored form of `value`.
fn set<T: engine::typed::FieldValue>(
    row: &mut Row,
    field: engine::typed::FieldId<T, impl Sized>,
    value: T,
) {
    crate::invoices::documents::rows::set(row, field, value);
}

fn ipn_of(ctx: &dyn engine::BoundedReads, cp: Option<Id>) -> Result<String> {
    Ok(match cp {
        Some(id) => match ctx.catalog_item_opt(&id)? {
            Some(i) => i
                .data
                .read(CounterpartyData::F.ipn)?
                .map(|v| v.to_string().trim().to_string())
                // saturate: a counterparty without ІПН (not a VAT payer) has none to list
                .unwrap_or_default(),
            None => String::new(),
        },
        None => String::new(),
    })
}

/// The sources already in another posted application.
fn already_claimed(ctx: &ReadCtx<'_>, org: &Id, except: &AnyDocRef) -> Result<Vec<Id>> {
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![COMPLAINT.into()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ..Default::default()
    })?;
    let mut out = Vec::new();
    for d in docs.into_iter().filter(|d| d.id != except.id()) {
        for r in d.table_draft(ROWS_TABLE).strict()? {
            if let Some(id) = r.source_document {
                out.push(id.id());
            }
        }
    }
    Ok(out)
}

/// A first event of a purchase from a VAT payer (a payment or a receipt) that no registered
/// incoming tax invoice covers after the supplier's registration deadline (п. 187.1, 201.10 ПКУ,
/// п. 89 підрозд. 2 розд. XX), still within the 365 days of the right to the application and not in
/// any posted application. One rule produces both the first rows that [`candidates`] offers and the
/// «Надходження без вхідної ПН» signal of «Закупівля» (`crate::review::signals`).
#[derive(Debug, Clone, PartialEq)]
pub struct UncoveredPurchase {
    pub key: first_event::ContractKey,
    /// The document of the first event.
    pub recorder: Id,
    pub date: Date,
    /// The part of the first event that no tax invoice covers (gross), and its VAT.
    pub open: Amount,
    pub vat: Amount,
    /// The supplier's deadline to register the tax invoice of `date`.
    pub deadline: Date,
    /// The last day of the right to the application ([`last_day_of_right`]); `None` if there is no
    /// term (before 01.01.2014).
    pub right_until: Option<Date>,
}

/// `org`'s [`UncoveredPurchase`]s as of `on`. `except` is an application whose own rows do not
/// count as «already claimed» (the one being filled). A contract's registered incoming tax invoices
/// cover its first events starting from the earliest.
pub fn uncovered_purchases(
    ctx: &ReadCtx<'_>,
    org: &Id,
    on: Date,
    except: &AnyDocRef,
) -> Result<Vec<UncoveredPurchase>> {
    let claimed = already_claimed(ctx, org, except)?;
    let mut suspended = Vec::new();
    for w in incoming_tax_invoice::waiting(ctx, org, on, on)? {
        if w.state == RegistrationState::Suspended {
            suspended.extend(incoming_tax_invoice::waiting_source(ctx, &w)?);
        }
    }
    let mut out = Vec::new();
    for (key, _, registered) in
        crate::control::queries::ratios::credit_at_risk(ctx, org, Period::of(on))?
    {
        let Some(events) = first_event::load(
            ctx,
            org,
            Direction::In,
            MomentBound::end_of_day(on),
            Some(key),
        )?
        .remove(&key) else {
            continue;
        };
        let mut covered = registered;
        for step in first_event::walk(events) {
            let delta = step.delta();
            // A first event from the opening balances had its tax invoice registered in the
            // previous program, so there is nothing to complain about.
            if !delta.is_positive() || first_event::is_opening(ctx, &step)? {
                continue;
            }
            let part = covered.min_of(delta).max_of(Amount::ZERO);
            covered -= part;
            let open = delta - part;
            let date = step.group.moment.date;
            let deadline = DeadlineRules::load(ctx, date)?.deadline(date);
            // The application does not apply to a tax invoice whose registration is suspended
            // («крім податкових накладних/розрахунків коригування, реєстрація яких зупинена»,
            // п. 201.10 ПКУ).
            if !open.is_positive()
                || claimed.contains(&step.group.recorder)
                || suspended.contains(&step.group.recorder)
                || deadline >= on
            {
                continue;
            }
            let right_until = last_day_of_right(ctx, org, deadline)?;
            if right_until.is_some_and(|last| on > last) {
                continue;
            }
            let vat = if delta.is_zero() {
                Amount::ZERO
            } else {
                Amount::new(open.decimal() * step.delta_vat().decimal() / delta.decimal())
            };
            out.push(UncoveredPurchase {
                key,
                recorder: step.group.recorder,
                date,
                open,
                vat,
                deadline,
                right_until,
            });
        }
    }
    Ok(out)
}

/// The rows the program offers for an application dated `on` (see the module documentation).
pub fn candidates(
    ctx: &ReadCtx<'_>,
    org: &Id,
    on: Date,
    except: &AnyDocRef,
) -> Result<Vec<Candidate>> {
    let claimed = already_claimed(ctx, org, except)?;
    let in_right = |deadline: Date| -> Result<bool> {
        Ok(last_day_of_right(ctx, org, deadline)?.is_none_or(|last| on <= last))
    };
    let mut out: Vec<Candidate> = Vec::new();
    // The numbers of the tax invoices that the supplier gave but did not register.
    let mut numbers = BTreeMap::new();
    for w in incoming_tax_invoice::waiting(ctx, org, on, on)? {
        if let (Some(source), Some(number)) = (
            incoming_tax_invoice::waiting_source(ctx, &w)?,
            w.doc
                .header
                .read(IncomingTaxInvoiceHeader::F.supplier_number)?,
        ) {
            numbers.insert(source, number);
        }
    }
    // Purchases without a registered incoming tax invoice after the supplier's deadline.
    for u in uncovered_purchases(ctx, org, on, except)? {
        out.push(Candidate {
            kind: ComplaintKind::TaxInvoice,
            counterparty: u.key.counterparty,
            date: u.date,
            // saturate: a purchase whose tax invoice is not in the books has no number
            number: numbers.remove(&u.recorder).unwrap_or_default(),
            base: u.open - u.vat,
            vat: u.vat,
            description: format!(
                "Продавець не склав / не зареєстрував у ЄРПН податкову накладну на першу подію {} ({}): граничний строк реєстрації — {} (п. 187.1, 201.10 ПКУ)",
                ua_date(u.date),
                ctx.repr(&u.recorder.to_string())?,
                ua_date(u.deadline)
            ),
            source: u.recorder,
        });
    }
    // Incoming tax invoices registered late.
    let incoming = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![INCOMING.into()]),
        to: Some(on),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    for d in incoming {
        let h = <IncomingTaxInvoiceHeader as FieldSet>::read_draft(&d.header).strict()?;
        // saturate: an invoice without the supplier's date counts as drawn up on its own date
        let drawn = h.supplier_date.unwrap_or(d.date);
        let Some(registered) = h.registration_date else {
            continue;
        };
        let deadline = DeadlineRules::load(ctx, drawn)?.deadline(drawn);
        if registered <= deadline || claimed.contains(&d.id) || !in_right(deadline)? {
            continue;
        }
        let sums =
            crate::domain::rows::sums_by_rate(d.rows(crate::invoices::documents::rows::ROWS))?;
        out.push(Candidate {
            kind: ComplaintKind::TaxInvoice,
            counterparty: h.counterparty.map(|c| c.id()),
            date: drawn,
            // saturate: an invoice without the supplier's number lists none
            number: h.supplier_number.clone().unwrap_or_default(),
            base: sums.values().map(|s| s.base).sum(),
            vat: sums.values().map(|s| s.vat).sum(),
            description: format!(
                "Продавець зареєстрував податкову накладну в ЄРПН {} — після граничного строку {} (п. 201.10 ПКУ)",
                ua_date(registered),
                ua_date(deadline)
            ),
            source: d.id,
        });
    }
    // Issued decreasing adjustments the buyer has not registered in its term.
    let adjustments = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![TAX_ADJUSTMENT.into()]),
        to: Some(on),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    for d in adjustments {
        if is_increase(&d) || claimed.contains(&d.id) {
            continue;
        }
        let Some(rec) = erpn::submission(ctx, &d.id)? else {
            continue;
        };
        if rec.status != Submitted::AwaitingBuyer {
            continue;
        }
        let deadline = DeadlineRules::load(ctx, d.date)?.buyer_deadline(rec.submitted_at);
        if deadline >= on || !in_right(deadline)? {
            continue;
        }
        let sums =
            crate::domain::rows::sums_by_rate(d.rows(crate::invoices::documents::rows::ROWS))?;
        let base: Amount = sums.values().map(|s| s.base).sum();
        let vat: Amount = sums.values().map(|s| s.vat).sum();
        out.push(Candidate {
            kind: ComplaintKind::Adjustment,
            counterparty: d
                .header
                .read(crate::invoices::documents::tax_adjustment::TaxAdjustmentHeader::F.counterparty)?
                .map(|c| c.id()),
            date: d.date,
            number: crate::invoices::documents::numbering::serial_of(&d)
                .map(|s| s.to_string())
                .unwrap_or_else(|| d.number.clone()),
            base: -base,
            vat: -vat,
            description: format!(
                "Покупець не зареєстрував у ЄРПН розрахунок коригування на зменшення, отриманий {}: граничний строк — {} (п. 192.1 абз. 5, п. 201.10 ПКУ)",
                ua_date(rec.submitted_at),
                ua_date(deadline)
            ),
            source: d.id,
        });
    }
    out.sort_by_key(|c| c.date);
    Ok(out)
}

/// Fills the rows of an application with the [`candidates`] (the command `vat.complaint.fill`).
pub fn fill_rows(ctx: &ReadCtx<'_>, doc: &mut Document) -> Result<()> {
    let list = candidates(ctx, &doc.org, doc.date, &AnyDocRef(doc.id))?;
    let mut rows = Vec::new();
    for c in &list {
        rows.push(row_of(c, ipn_of(ctx, c.counterparty)?));
    }
    *doc.rows_mut(ROWS_TABLE.name()) = rows;
    Ok(())
}

/// Posted applications of a period (the annex Д6 of its return).
pub fn posted_in(ctx: &dyn PostingReads, org: &Id, period: Period) -> Result<Vec<Document>> {
    ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![COMPLAINT.into()]),
        from: Some(period.first_day()),
        to: Some(period.last_day()),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })
}

impl DocumentType for Complaint {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            COMPLAINT,
            "Заява зі скаргою на продавця / покупця (Д6)",
            "Заяви зі скаргою (Д6)",
        )
        .number_prefix("Д6-")
        .hryvnia_only()
        // розділ «ПДВ», після річного перерахунку частки
        .command(
            DocumentCommand::new(crate::usecases::COMPLAINT_FILL, "Заповнити")
                .hint("Несвоєчасно зареєстровані ПН і РК, на які ще можна подати скаргу (365 днів права, п. 201.10 ПКУ) і яких немає в інших заявах; наявні рядки замінюються")
                .on_new(),
        )
        .header_of::<ComplaintHeader>()
        .tables_of::<ComplaintTables>()
    }

    /// «Заповнити» (`vat.complaint.fill`): the form runs it on a new draft too (`onNew`).
    fn fill_command(&self) -> Option<&'static str> {
        Some(crate::usecases::COMPLAINT_FILL)
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let f = ComplaintRow::F;
        for r in doc.rows_mut(ROWS_TABLE.name()) {
            if r.read(f.ipn)?.is_none_or(|v| v.trim().is_empty()) {
                let ipn = ipn_of(ctx, r.read(f.counterparty)?.map(|c| c.id()))?;
                if !ipn.is_empty() {
                    set(r, f.ipn, ipn);
                }
            }
        }
        Ok(())
    }

    /// In the last month of the right, after the end it would have when counted from the month of
    /// the document (the stricter reading (б)), the application is accepted with a warning, because
    /// the ДПС may count the 365 days from the return for the month of the document.
    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        let table = ROWS_TABLE.name();
        for (i, r) in doc.table_draft(ROWS_TABLE).strict()?.iter().enumerate() {
            let Some(date) = r.doc_date else {
                continue;
            };
            let deadline =
                registration_deadline(ctx, r.kind, date, r.source_document.map(|s| s.id()))?;
            let (Some(strict), Some(right)) = (
                last_day_by_document_month(ctx, &doc.org, date)?,
                last_day_of_right(ctx, &doc.org, deadline)?,
            ) else {
                continue;
            };
            if doc.date > strict && doc.date <= right {
                out.notice(Notice::on(
                    VatNotice::ComplaintLastMonthDisputed,
                    FieldError::new(
                    format!("{table}[{i}].{}", ComplaintRow::F.doc_date.name()),
                    format!(
                        "Останній місяць права на скаргу: 365 днів рахуються від граничного строку декларації за {}, у якому сплив строк реєстрації {} (п. 201.10 ПКУ), — до {}. Якщо рахувати від декларації за місяць документа ({}), строк минув {}: ДПС може так рахувати й не розглянути заяву",
                        Period::of(deadline).label_ua(),
                        ua_date(deadline),
                        ua_date(right),
                        Period::of(date).label_ua(),
                        ua_date(strict)
                    ),
                )));
            }
        }
        Ok(())
    }
}

/// The application's invariants on its structure (`engine::typed::DocInvariants`): its rows, that
/// the organization is a VAT payer, the 365 days of the right for every document, and the
/// counterparty's ІПН. The document is read as a draft, so a malformed row value is an error of
/// that row only.
impl DocInvariants for Complaint {
    type Reading = DocDraft<Complaint>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let table = ROWS_TABLE.name();
        // The rows are read strictly (`table_draft(…).strict()`): the problems of the table.
        doc.strict_table(ROWS_TABLE)?;
        let rows = &doc.tables.rows;
        let date = doc.doc.date;
        if rows.is_empty() {
            return Err(Error::field(
                table,
                "Заява без документів: додайте ПН чи РК, на які подається скарга (п. 201.10 ПКУ)",
            ));
        }
        if !ctx.is_vat_payer(&doc.doc.org, date)? {
            return Err(Error::business(
                "Заява зі скаргою додається до декларації з ПДВ: організація не є платником ПДВ на дату заяви",
            ));
        }
        let f = ComplaintRow::F;
        for (i, r) in rows.iter().enumerate() {
            let Some(doc_date) = r.doc_date else {
                continue;
            };
            let deadline =
                registration_deadline(ctx, r.kind, doc_date, r.source_document.map(|s| s.id()))?;
            let last = last_day_of_right(ctx, &doc.doc.org, deadline)?;
            if let Some(last) = last
                && date > last
            {
                errors.push(FieldError::new(
                    format!("{table}[{i}].{}", f.doc_date.name()),
                    format!(
                        "Право на скаргу щодо документа від {} минуло {}: воно зберігається 365 календарних днів після граничного строку подання декларації за {}, у якому сплив строк реєстрації {} (п. 201.10 ПКУ)",
                        ua_date(doc_date),
                        ua_date(last),
                        Period::of(deadline).label_ua(),
                        ua_date(deadline)
                    ),
                ));
            } else if doc_date > date {
                errors.push(FieldError::new(
                    format!("{table}[{i}].{}", f.doc_date.name()),
                    "Дата документа пізніша за дату заяви",
                ));
            }
            if r.ipn.as_deref().is_none_or(|v| v.trim().is_empty()) {
                errors.push(FieldError::new(
                    format!("{table}[{i}].{}", f.ipn.name()),
                    "Вкажіть індивідуальний податковий номер продавця / покупця (графа 4 Д6): у картці контрагента його немає",
                ));
            }
        }
        Ok(())
    }
}
