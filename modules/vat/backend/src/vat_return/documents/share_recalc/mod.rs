//! «Річний перерахунок частки ПДВ (п. 199.4 ПКУ)» (`vat.share_recalculation`): the recalculation of
//! the share of the taxable supplies of ст. 199 ПКУ by the actual volumes of the calendar year, and
//! the correction of the compensating liabilities of the year.
//!
//! **Basis** (ПКУ ред. від 01.11.2026):
//!
//! * п. 199.4: «Платник податку за підсумками календарного року здійснює перерахунок частки
//!   використання товарів/послуг та необоротних активів в оподатковуваних операціях виходячи з
//!   фактичних обсягів проведених протягом року оподатковуваних та неоподатковуваних операцій»
//!   (абзац другий про перерахунок необоротних активів за другий і третій рік виключено Законом
//!   № 643-VIII з 2015 року);
//! * п. 199.5: the share of п. 199.2–199.4 «застосовується для проведення коригування сум
//!   податкових зобов'язань, зазначених у пункті 199.1», the results go to the return of the last
//!   period of the year;
//! * the form Д5 (J0215726, наказ МФУ № 21 у ред. наказу № 400): table 1 row 1 is the share of the
//!   current calendar year, «розраховується у декларації за грудень»; table 2 is the recalculation
//!   by every consolidated tax invoice of п. 199.1 and its adjustment, the result «відображаються у
//!   рядках 4.1.1, 4.2.1 та/або рядку 4.3.1 декларації за останній податковий період року».
//!
//! **What the document does.** It is dated in December of the year (the last period, п. 199.5). The
//! fill command computes ([`plan`]; saving does not):
//!
//! * the actual share of the year: the volumes of the twelve returns of the year by columns 4 and 5
//!   of table 1 of Д5 ([`compensating::volumes`]; the supplies that are not an object of VAT are in
//!   the denominator, unverified);
//! * for every incoming tax invoice of the year with the use «Частково в оподатковуваних операціях»
//!   — its VAT included in the tax credit of the year (the part above the first event waits for it
//!   and is not here, [`credit_of_year`]), the compensating liabilities charged on it (the
//!   `vat_events` event `PARTIAL_USE`) and the liabilities by the actual share: VAT × (100 − share)
//!   / 100, rounded to kopecks as the posting of the invoice rounds them
//!   ([`compensating::liability`]), every purchase on its own;
//! * the rows by the consolidated tax invoice of type 08 or 09 code 2 that covers the purchase and
//!   by VAT rate: the change of the volume and of the VAT. A purchase with both (Порядок № 1307
//!   п. 11 — the exempt supplies and those that are not an object) has a row of each: the
//!   recalculated liabilities are divided by the actual untaxed volumes of the year of each kind.
//!
//! Posting: the difference of every row books Дт 949 Кт 641 (ПДВ) on the document date, an increase
//! as is, a decrease as a red storno (the document of the event books the liabilities on 641,
//! `engine::vat::liability::direct`). «Сформувати ПН» of the month draws up an adjustment to every
//! consolidated tax invoice of the rows (`crate::invoices::documents::generator`): the adjustment
//! books nothing, and its decrease belongs to the return of the month of the document, not of its
//! registration (п. 199.5, [`is_recalc_adjustment`]). The return of December shows them in lines
//! 4.1.1–4.3.1 and the annex Д5 (`crate::vat_return::regforms::j0200126`).

mod model;
pub mod print;

pub use model::{ShareRecalcHeader, ShareRecalcRow, ShareRecalcTables, ShareRecalculation};

use std::collections::BTreeMap;

use engine::ModuleBuilder;
use engine::acc;
use engine::accounting::registers::vat_events::{VatEventKind, VatEventRecord};
use engine::document::Phase;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{
    AnyDocRef, DocDraft, DocInvariants, FieldSet, InfoRecordValue, Kind, RegisterRecord, TableId,
    TypedRow,
};
use kernel::{VatCreditCoef, Year};

use crate::domain::rows::sums_by_rate;
use crate::invoices::documents::TAX_ADJUSTMENT;
use crate::invoices::documents::rows::ROWS;
use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;
use crate::invoices::queries::compensating::{self as comp};
use crate::invoices::queries::first_event::{self, SpecialKind};
use crate::model::codes::CreditUsage;
use crate::model::rates::ua_date;
use crate::model::reasons::ReasonType;
use crate::registers::actual_share::{ACTUAL_SHARE, ActualShareRecord};
use crate::rules::VatNotice;

/// Code of the document.
pub const SHARE_RECALC: &str = <ShareRecalculation as Kind>::CODE;
/// The table of the consolidated tax invoices of the year.
pub const RECALC_ROWS: TableId<ShareRecalcRow, ShareRecalcTables> = ShareRecalcTables::F.invoices;

/// Registers the document and its print form.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(ShareRecalculation)
        .place("vat", 55)
        .print(print::ShareRecalculationForm)
        .typed::<ShareRecalculation>()
        .invariants();
}

/// A row of the recalculation: one consolidated tax invoice of type 08 or 09 code 2 and one VAT
/// rate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanRow {
    pub tax_invoice: Id,
    pub invoice_date: Date,
    pub invoice_number: String,
    pub rate: String,
    /// The volume and VAT of the invoice's purchases (the incoming tax invoices).
    pub purchase_base: Amount,
    pub purchase_vat: Amount,
    /// The share of taxable supplies at which the liabilities were charged.
    pub applied_share: VatCreditCoef,
    /// The compensating liabilities charged during the year (volume and VAT).
    pub charged_base: Amount,
    pub charged_vat: Amount,
    /// The liabilities by the actual share of the year.
    pub recalc_base: Amount,
    pub recalc_vat: Amount,
    /// The change of each of the row's purchases separately (п. 199.4, 199.5 ПКУ: the п. 199.1
    /// liabilities are charged on each purchase): the adjustment to the consolidated tax invoice
    /// changes each purchase's row by its own difference.
    pub purchases: Vec<PurchaseDelta>,
}

/// The change of the compensating liabilities of one purchase of a [`PlanRow`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PurchaseDelta {
    /// The document of the tax credit of the purchase (the incoming tax invoice, the tax invoice
    /// of type 14).
    pub credit_document: Id,
    pub base_delta: Amount,
    pub vat_delta: Amount,
}

impl PlanRow {
    pub fn base_delta(&self) -> Amount {
        self.recalc_base - self.charged_base
    }
    pub fn vat_delta(&self) -> Amount {
        self.recalc_vat - self.charged_vat
    }
}

/// The recalculation of a year.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub year: Year,
    /// Column 5 of table 1 of Д5: the taxable volume of the year, with kopecks.
    pub taxable: Amount,
    /// Column 4: the total volume of the year.
    pub total: Amount,
    /// Column 6: the actual share of the taxable supplies, percent with 2 decimals.
    pub share: Option<VatCreditCoef>,
    pub rows: Vec<PlanRow>,
    /// What prevents the recalculation (a purchase without its consolidated tax invoice).
    pub problems: Vec<String>,
}

/// The purchases of the year with the use of ст. 199 ПКУ: `(incoming tax invoice, rate) →
/// (charged volume, charged VAT)` from the `vat_events` events `PARTIAL_USE`.
fn charged_of_year(
    ctx: &dyn PostingReads,
    org: &Id,
    year: Year,
) -> Result<BTreeMap<(Id, String), (Amount, Amount)>> {
    let from = year.first_day();
    let to = year.last_day();
    let mut out: BTreeMap<(Id, String), (Amount, Amount)> = BTreeMap::new();
    for e in first_event::load_special(ctx, org, from, to)? {
        if e.kind != SpecialKind::PartialUse {
            continue;
        }
        let entry = out.entry((e.recorder, e.rate.to_string())).or_default();
        entry.0 += e.gross - e.vat;
        entry.1 += e.vat;
    }
    Ok(out)
}

/// By rate, the volume and VAT of the incoming tax invoice `doc` included in the tax credit of
/// `year`: its own credit rows and the parts from the «Податковий кредит датою першої події»
/// calculator dated in the year (`vat.invoices`, with the document as recorder). The part above the
/// first event waits for that event (ПКУ п. 198.2) and has no п. 199.1 liabilities yet (they come
/// with its credit), so the п. 199.4 recalculation does not include it. Its base is the VAT on
/// which the year's liabilities were charged (e.g. 10 000,00 of the credit, not the 12 000,00 of
/// the invoice).
fn credit_of_year(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    doc: &Document,
    year: Year,
) -> Result<BTreeMap<String, crate::domain::rows::RateSums>> {
    use crate::registers::vat_invoices::{
        InvoiceDirection, InvoiceKind, REGISTER, VatInvoiceRecord,
    };
    let r = VatInvoiceRecord::F;
    let (from, to) = (year.first_day(), year.last_day());
    let mut out: BTreeMap<String, crate::domain::rows::RateSums> = BTreeMap::new();
    for m in ctx.movements(
        &MovementQuery::new(REGISTER, *org)
            .recorder(doc.id)
            .through(MomentBound::end_of_day(to)),
    )? {
        if m.moment.date < from
            || m.row.dim(r.direction.name()) != Some(InvoiceDirection::In.code())
            || m.row.dim(r.kind.name()) != Some(InvoiceKind::Invoice.code())
        {
            continue;
        }
        // saturate: every register row carries its rate (a required dimension); the empty key only
        // preserves the sum and never matches a rate of the consolidated invoice
        let rate = m.row.dim(r.rate.name()).unwrap_or_default();
        let e = out.entry(rate.to_string()).or_default();
        let (base, vat) = (m.row.amount(r.base.name())?, m.row.amount(r.vat.name())?);
        if m.sign < 0 {
            e.base -= base;
            e.vat -= vat;
        } else {
            e.base += base;
            e.vat += vat;
        }
    }
    Ok(out)
}

/// The year's volumes from before the start of accounting in the program, as entered in the
/// document: `(taxable, total)`, that is, columns 5 and 4 of table 1 of Д5 for the months the
/// database does not have (п. 199.4 ПКУ takes «фактичних обсягів проведених протягом року»). A
/// malformed stored volume is an error that names the field.
pub fn prior_volumes(doc: &Document) -> Result<(Amount, Amount)> {
    let f = ShareRecalcHeader::F;
    // saturate: a volume from before the program that was not entered is zero (see the doc above)
    let get = |id| Ok::<_, Error>(doc.header.read(id)?.unwrap_or(Amount::ZERO));
    Ok((get(f.prior_taxable_volume)?, get(f.prior_total_volume)?))
}

/// The liabilities of one purchase in one of its consolidated tax invoices.
#[derive(Clone, Copy)]
struct Part {
    purchase: crate::domain::rows::RateSums,
    /// `(base, VAT)` charged during the year.
    charged: (Amount, Amount),
    /// `(base, VAT)` by the actual share of the year.
    recalc: (Amount, Amount),
}

impl Part {
    /// The part of the exempt supplies: of the charged liabilities by the volumes `charged_kinds`,
    /// of the recalculated ones by `kinds` of the year; the purchase — as the charged liabilities,
    /// so that both tax invoices show the one share of п. 199.2.
    fn exempt(&self, charged_kinds: &comp::UntaxedKinds, kinds: &comp::UntaxedKinds) -> Part {
        let (base, vat) = charged_kinds.exempt_sums(self.purchase.base, self.purchase.vat);
        // No untaxed supplies in the year: the volumes the liabilities were charged by.
        let recalc = if kinds.total().is_zero() {
            charged_kinds
        } else {
            kinds
        };
        Part {
            purchase: crate::domain::rows::RateSums { base, vat },
            charged: charged_kinds.exempt_sums(self.charged.0, self.charged.1),
            recalc: recalc.exempt_sums(self.recalc.0, self.recalc.1),
        }
    }

    fn minus(&self, o: &Part) -> Part {
        Part {
            purchase: crate::domain::rows::RateSums {
                base: self.purchase.base - o.purchase.base,
                vat: self.purchase.vat - o.purchase.vat,
            },
            charged: (self.charged.0 - o.charged.0, self.charged.1 - o.charged.1),
            recalc: (self.recalc.0 - o.recalc.0, self.recalc.1 - o.recalc.1),
        }
    }
}

/// The recalculation of `year` (п. 199.4 ПКУ). `prior` holds the volumes from before the start of
/// accounting in the program, `(taxable, total)` ([`prior_volumes`]).
pub fn plan(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    year: Year,
    prior: (Amount, Amount),
) -> Result<Plan> {
    let (taxable, untaxed) = comp::volumes(ctx, org, &comp::year_periods(year))?;
    let (prior_taxable, prior_total) = prior;
    let taxable = taxable + prior_taxable;
    let untaxed = untaxed + (prior_total - prior_taxable).max_of(Amount::ZERO);
    let share = VatCreditCoef::of_supplies(taxable, untaxed);
    // «виходячи з фактичних обсягів» of the year — the untaxed ones by their kind; the volumes
    // entered for the months before the program have no kinds (unverified)
    let kinds = comp::UntaxedKinds::of_periods(ctx, org, &comp::year_periods(year))?;
    let mut problems = Vec::new();
    let mut rows: BTreeMap<(Date, Id, String), PlanRow> = BTreeMap::new();
    // The goods of ст. 199 the untaxed supplies of the year took: they left the recalculation (a
    // provisional decision).
    let charged = charged_of_year(ctx, org, year)?;
    let used = if charged.is_empty() {
        BTreeMap::new()
    } else {
        engine::vat::compensated::mixed_used(ctx, org, year.last_day())?
    };
    for ((incoming, rate), (charged_base, charged_vat)) in charged {
        let doc = ctx.document(&incoming)?;
        let sums = if doc.doc_type == crate::invoices::documents::INCOMING {
            credit_of_year(ctx, org, &doc, year)?
        } else {
            sums_by_rate(doc.rows(ROWS))?
        };
        let Some(purchase) = sums.get(&rate) else {
            continue;
        };
        let (purchase, charged_base, charged_vat) = match used_untaxed(&doc, &rate, &used)? {
            Some(used) if purchase.vat.is_positive() => {
                // Takes the part of the invoice that is left, and the same proportion of its
                // liabilities.
                let left = |a: Amount| {
                    Amount::new(
                        a.decimal() * (purchase.vat - used.vat).decimal() / purchase.vat.decimal(),
                    )
                };
                (
                    crate::domain::rows::RateSums {
                        base: purchase.base - used.base,
                        vat: purchase.vat - used.vat,
                    },
                    left(charged_base),
                    left(charged_vat),
                )
            }
            Some(_) | None => (*purchase, charged_base, charged_vat),
        };
        let invoices = crate::invoices::documents::generator::special_invoices_for(
            ctx,
            org,
            SpecialKind::PartialUse,
            &AnyDocRef(incoming),
        )?;
        // Of a payer with both kinds of untaxed supplies — two consolidated tax invoices, of type
        // 08 and of type 09 (Порядок № 1307 п. 11).
        let (mut not_object, mut exempt) = (None, None);
        let mut drafts = [false, false];
        for d in invoices {
            let of_exempt =
                d.header.read(TaxInvoiceHeader::F.reason_type)? == Some(ReasonType::ExemptSupplies);
            if !d.is_posted() {
                drafts[usize::from(of_exempt)] = true;
            } else if of_exempt {
                exempt.get_or_insert(d);
            } else {
                not_object.get_or_insert(d);
            }
        }
        let (recalc_base, recalc_vat) = match share {
            Some(s) => {
                let vat = comp::liability_of(purchase.vat, Some(CreditUsage::Mixed), Some(s));
                let base = if purchase.vat.is_zero() {
                    Amount::ZERO
                } else {
                    Amount::new(purchase.base.decimal() * vat.decimal() / purchase.vat.decimal())
                };
                (base, vat)
            }
            None => (charged_base, charged_vat),
        };
        let whole = Part {
            purchase,
            charged: (charged_base, charged_vat),
            recalc: (recalc_base, recalc_vat),
        };
        let parts = match (not_object, exempt) {
            (Some(n), Some(e)) => {
                // The liabilities charged — by the volumes of the period of their share, the
                // recalculated ones — by the actual volumes of the year.
                let charged_kinds = comp::untaxed_kinds(ctx, org, doc.date)?;
                let part = whole.exempt(&charged_kinds, &kinds);
                vec![(n, whole.minus(&part)), (e, part)]
            }
            (Some(d), None) if !drafts[1] => vec![(d, whole)],
            (None, Some(d)) if !drafts[0] => vec![(d, whole)],
            // None, or the second of the two is not posted yet.
            (None, _) | (_, None) => {
                problems.push(format!(
                    "{} від {}: зведену податкову накладну за ст. 199 ПКУ (тип 08 чи 09, код 2) не складено або не проведено — сформуйте ПН за {}",
                    credit_document_label(&doc)?,
                    ua_date(doc.date),
                    Period::of(doc.date).label_ua()
                ));
                continue;
            }
        };
        for (invoice, part) in parts {
            let key = (invoice.date, invoice.id, rate.clone());
            let row = rows.entry(key).or_insert_with(|| PlanRow {
                tax_invoice: invoice.id,
                invoice_date: invoice.date,
                invoice_number: crate::invoices::documents::numbering::serial_of(&invoice)
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| invoice.number.clone()),
                rate: rate.clone(),
                purchase_base: Amount::ZERO,
                purchase_vat: Amount::ZERO,
                applied_share: VatCreditCoef::ZERO,
                charged_base: Amount::ZERO,
                charged_vat: Amount::ZERO,
                recalc_base: Amount::ZERO,
                recalc_vat: Amount::ZERO,
                purchases: Vec::new(),
            });
            row.purchase_base += part.purchase.base;
            row.purchase_vat += part.purchase.vat;
            row.charged_base += part.charged.0;
            row.charged_vat += part.charged.1;
            row.recalc_base += part.recalc.0;
            row.recalc_vat += part.recalc.1;
            row.purchases.push(PurchaseDelta {
                credit_document: incoming,
                base_delta: part.recalc.0 - part.charged.0,
                vat_delta: part.recalc.1 - part.charged.1,
            });
        }
    }
    let mut rows: Vec<PlanRow> = rows.into_values().collect();
    for r in rows.iter_mut() {
        // The share the liabilities were charged at: 100 − charged / VAT × 100 (the share used by
        // the documents of the invoice, all of them from the year: п. 199.2 / 199.3).
        r.applied_share = if r.purchase_vat.is_positive() {
            let applied = (Decimal::from(100)
                - r.charged_vat.decimal() * Decimal::from(100) / r.purchase_vat.decimal())
            .round_dp_with_strategy(2, rust_decimal::RoundingStrategy::MidpointAwayFromZero);
            // The compensating liabilities of ст. 199 are within the VAT of the purchase.
            VatCreditCoef::new(applied.normalize()).map_err(|e| Error::business(e.to_string()))?
        } else {
            VatCreditCoef::HUNDRED
        };
    }
    Ok(Plan {
        year,
        taxable,
        total: taxable + untaxed,
        share,
        rows,
        problems,
    })
}

/// The part of the incoming tax invoice `doc` at `rate` (`(base, VAT)`) whose goods the year's
/// untaxed supplies took (`used`, per invoice and item) (`engine::vat::compensated`). Those
/// supplies charged the п. 198.5 ПКУ liabilities on the rest of the credit when they were made, so
/// the annual п. 199.4 recalculation no longer counts these goods (a provisional decision): of
/// 1 000 pieces + VAT 6 000,00 with 500 sold exempt, the recalculation takes 3 000,00 and the
/// 1 200,00 charged on them. The goods are taken from the item's rows in their order; `None` if
/// nothing is taken.
fn used_untaxed(
    doc: &Document,
    rate: &str,
    used: &BTreeMap<(Id, Id), Qty>,
) -> Result<Option<crate::domain::rows::RateSums>> {
    use crate::invoices::documents::rows::{InvoiceRow, row_qty};
    let mut left: BTreeMap<Id, Qty> = BTreeMap::new();
    let mut out = crate::domain::rows::RateSums::default();
    for row in doc.rows(ROWS) {
        let Some(item) = row.read(InvoiceRow::F.item)?.map(|r| r.id()) else {
            continue;
        };
        let qty = Qty::new(row_qty(row)?.value());
        if !qty.is_positive() {
            continue;
        }
        let used = match left.get(&item) {
            Some(q) => *q,
            None => match used.get(&(doc.id, item)) {
                Some(q) => *q,
                None => Qty::ZERO,
            },
        };
        let take = used.min_of(qty);
        left.insert(item, used - take);
        if !take.is_positive() {
            continue;
        }
        for (r, sums) in sums_by_rate(std::slice::from_ref(row))? {
            if r == rate {
                out.base += take.share_of(qty, sums.base);
                out.vat += take.share_of(qty, sums.vat);
            }
        }
    }
    Ok((out.vat.is_positive() || out.base.is_positive()).then_some(out))
}

/// How a document of the tax credit is named in the messages: «Вхідна ПН №12», «ПН типу 14
/// ПН-000003».
fn credit_document_label(doc: &Document) -> Result<String> {
    Ok(if doc.doc_type == crate::invoices::documents::INCOMING {
        let number = doc
            .header
            .read(
                crate::invoices::documents::incoming_tax_invoice::IncomingTaxInvoiceHeader::F
                    .supplier_number,
            )?
            // saturate: an invoice without the supplier's number names none
            .unwrap_or_default();
        format!("Вхідна ПН № {number}")
    } else {
        format!("ПН типу 14 {}", doc.number)
    })
}

/// The year's posted tax-credit documents of purchases ([`comp::CREDIT_DOCUMENTS`]: the incoming
/// tax invoices, the tax invoices of type 14) that have no use of the purchase set, so their credit
/// is kept in full, as for a purchase used only in taxable supplies; and their VAT.
pub fn unmarked_of_year(
    ctx: &dyn PostingReads,
    org: &Id,
    year: Year,
) -> Result<(Vec<Document>, Amount)> {
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(
            comp::CREDIT_DOCUMENTS
                .iter()
                .map(|t| t.to_string())
                .collect(),
        ),
        from: Some(year.first_day()),
        to: Some(year.last_day()),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    let mut kept: Vec<Document> = Vec::new();
    for d in docs {
        if (d.doc_type == crate::invoices::documents::INCOMING
            || crate::invoices::documents::tax_invoice::is_reverse_charge(&d)?)
            && comp::usage_of(&d)?.is_none()
            && !crate::invoices::documents::incoming_tax_invoice::awaits(&d)?
        {
            kept.push(d);
        }
    }
    let docs = kept;
    let vat = docs
        .iter()
        .map(|d| {
            Ok(d.totals
                .read(crate::invoices::documents::rows::InvoiceTotals::F.vat)?
                // saturate: a blank VAT of a document is zero, as its form shows it
                .unwrap_or(Amount::ZERO))
        })
        .sum::<Result<Amount>>()?;
    Ok((docs, vat))
}

/// Explains the credit kept whole in a year with untaxed supplies. The п. 199.4 ПКУ recalculation
/// corrects only the purchases distributed under ст. 199 during the year. A purchase with no use
/// set is the payer's statement that it served only taxable supplies, and the program cannot
/// distribute it by itself. `None` if every purchase has its use or the year has no untaxed
/// supplies.
fn unmarked_note(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    year: Year,
    share: Option<VatCreditCoef>,
) -> Result<Option<String>> {
    let Some(share) = share.filter(|s| *s < VatCreditCoef::HUNDRED) else {
        return Ok(None);
    };
    let (docs, vat) = unmarked_of_year(ctx, org, year)?;
    if docs.is_empty() {
        return Ok(None);
    }
    let names: Vec<String> = docs
        .iter()
        .take(5)
        .map(|d| {
            Ok(format!(
                "{} від {}",
                credit_document_label(d)?,
                ua_date(d.date)
            ))
        })
        .collect::<Result<_>>()?;
    let more = if docs.len() > names.len() {
        format!(" і ще {}", docs.len() - names.len())
    } else {
        String::new()
    };
    Ok(Some(format!(
        "Частка неоподатковуваних операцій {year} року — {} %, а документів податкового кредиту без «Використання придбання» — {} (ПДВ {}): їх перерахунок не зачіпає, для них кредит лишається повністю, як за придбаннями лише для оподатковуваних операцій ({}{more}). Перерахунок за п. 199.4 ПКУ виправляє лише придбання, розподілені за ст. 199 протягом року. Якщо серед них є придбання загального призначення (оренда, програмне забезпечення, зв'язок), укажіть у документі «Частково в оподатковуваних операціях» — ПЗ за п. 199.1 ПКУ нарахуються в місяці придбання (у закритому місяці — після його відкриття, з уточнюючим розрахунком, ст. 50 ПКУ)",
        ua_percent(Decimal::from(100) - share.value()),
        docs.len(),
        crate::model::rates::money(vat),
        names.join(", ")
    )))
}

fn ua_percent(p: Decimal) -> String {
    p.normalize().to_string().replace('.', ",")
}

/// The start of accounting in the program if it falls in `year` after 1 January, so the database
/// lacks months of that year (`engine::closing::accounting_start`).
fn incomplete_year(ctx: &dyn PostingReads, org: &Id, year: Year) -> Result<Option<Date>> {
    let january = year.first_day();
    Ok(comp::accounting_start(ctx, org)?.filter(|s| *s > january && year.contains(*s)))
}

/// Whether «Сформувати ПН» drew up the adjustment for a recalculation (its `sourceDocument` is a
/// [`SHARE_RECALC`]). Such an adjustment posts nothing, because the recalculation already posted
/// the difference, and its decrease belongs to the return for the month of its date, the last
/// period of the year (п. 199.5 ПКУ), not to the month of its registration.
pub fn is_recalc_adjustment(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<bool> {
    if doc.doc_type != TAX_ADJUSTMENT {
        return Ok(false);
    }
    let field = crate::invoices::documents::tax_adjustment::TaxAdjustmentHeader::F.source_document;
    let Some(src) = doc.header.read(field)? else {
        return Ok(false);
    };
    Ok(ctx.document_type_of(&src.id())?.as_deref() == Some(SHARE_RECALC))
}

/// Posted recalculations of an organization dated in a range.
pub fn posted_in(ctx: &dyn PostingReads, org: &Id, from: Date, to: Date) -> Result<Vec<Document>> {
    ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![SHARE_RECALC.into()]),
        from: Some(from),
        to: Some(to),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })
}

/// The change of the compensating liabilities of п. 199.1 ПКУ charged on the purchase of `doc` by the
/// posted recalculations dated through `to`: the liabilities on its credit of the year by the actual
/// share less those charged in the year. Without the consolidated tax invoice the rows of the
/// document go by, so it depends on nothing but the books and the recalculation itself.
pub fn change_of(ctx: &dyn PostingReads, doc: &Document, to: Date) -> Result<Amount> {
    let mut out = Amount::ZERO;
    if comp::usage_of(doc)? != Some(CreditUsage::Mixed) {
        return Ok(out);
    }
    for recalc in posted_in(ctx, &doc.org, doc.date, to)? {
        let year = year_of(&recalc);
        let Some(share) = recalc.header.read(ShareRecalcHeader::F.actual_share)? else {
            continue;
        };
        let mut charged = Amount::ZERO;
        for m in ctx.recorder_movements(&doc.id)? {
            if m.register != first_event::EVENTS || !year.contains(m.moment.date) {
                continue;
            }
            let e = VatEventRecord::from_movement(&m)?;
            if e.event == VatEventKind::PartialUse {
                charged += if m.sign < 0 {
                    -e.vat_amount
                } else {
                    e.vat_amount
                };
            }
        }
        let actual: Amount = credit_of_year(ctx, &doc.org, doc, year)?
            .values()
            .map(|s| comp::liability_of(s.vat, Some(CreditUsage::Mixed), Some(share)))
            .sum();
        out += actual - charged;
    }
    Ok(out)
}

/// The adjustments drawn up for a recalculation (not deleted), in date order.
pub fn adjustments_of(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    recalc: &AnyDocRef,
) -> Result<Vec<Document>> {
    crate::invoices::documents::generator::existing_for(ctx, org, TAX_ADJUSTMENT, recalc)
}

/// The recalculation of `doc` as computed now: [`plan`] for its year with its volumes from before
/// the start of accounting.
pub fn plan_of(ctx: &dyn PostingReads, doc: &Document) -> Result<Plan> {
    plan(ctx, &doc.org, year_of(doc), prior_volumes(doc)?)
}

fn year_of(doc: &Document) -> Year {
    Year::of(doc.date)
}

/// A share as the document keeps it: its digits without trailing zeros (`52.9`, `100`).
fn stored(share: VatCreditCoef) -> Result<VatCreditCoef> {
    VatCreditCoef::new(share.value().normalize()).map_err(|e| Error::internal(e.to_string()))
}

/// Fills the recalculation from its [`plan`] over the year's books, together with the note on
/// purchases with no use set ([`unmarked_note`]). This is the «Заповнити» command
/// (`vat.shareRecalculation.fill`), which the form runs on a new draft and on an accepted change of
/// the date or of the volumes from before the start of accounting. A posted recalculation that has
/// adjustments keeps its rows.
pub fn fill_plan(ctx: &dyn PostingReads, doc: &mut Document) -> Result<()> {
    if doc.is_posted()
        && let Some(old) = ctx.document_opt(&doc.id)?
        && old.is_posted()
        && !adjustments_of(ctx, &doc.org, &AnyDocRef(doc.id))?.is_empty()
    {
        for f in ShareRecalcHeader::computed() {
            let f = f.as_ref();
            match old.header.get(f) {
                Some(v) => {
                    doc.header.insert(f.to_string(), v.clone());
                }
                None => {
                    doc.header.remove(f);
                }
            }
        }
        doc.tables = old.tables.clone();
        return Ok(());
    }
    let year = year_of(doc);
    let p = plan(ctx, &doc.org, year, prior_volumes(doc)?)?;
    fill_from_plan(doc, &p)?;
    let f = ShareRecalcHeader::F;
    // saturate(input): `fill_plan` reads the input of a form, card or draft before it is saved; the
    // generic check on save reports a malformed field
    let note = if doc.table_draft(RECALC_ROWS).value.is_empty() {
        None
    } else {
        let share = doc.header.read(f.actual_share)?;
        unmarked_note(ctx, &doc.org, year, share)?
    };
    match note {
        Some(n) => set(&mut doc.header, f.unmarked_note, n),
        None => doc.header.unset(f.unmarked_note),
    }
    Ok(())
}

fn fill_from_plan(doc: &mut Document, p: &Plan) -> Result<()> {
    let f = ShareRecalcHeader::F;
    let h = &mut doc.header;
    set(h, f.year, p.year);
    set(h, f.taxable_volume, p.taxable);
    set(h, f.total_volume, p.total);
    match p.share {
        Some(s) => {
            set(h, f.actual_share, stored(s)?);
            let untaxed = VatCreditCoef::new(Decimal::from(100) - s.value())
                .map_err(|e| Error::internal(e.to_string()))?;
            set(h, f.untaxed_share, stored(untaxed)?);
        }
        None => {
            h.unset(f.actual_share);
            h.unset(f.untaxed_share);
        }
    }
    set(
        h,
        f.vat_delta,
        p.rows.iter().map(PlanRow::vat_delta).sum::<Amount>(),
    );
    let rows: Vec<ShareRecalcRow> = p
        .rows
        .iter()
        .map(|r| {
            Ok(ShareRecalcRow {
                tax_invoice: Some(engine::typed::Link::new(r.tax_invoice)),
                vat_rate: Some(r.rate.clone()),
                purchase_base: r.purchase_base,
                purchase_vat: r.purchase_vat,
                applied_share: Some(stored(r.applied_share)?),
                charged_base: r.charged_base,
                charged_vat: r.charged_vat,
                recalc_base: r.recalc_base,
                recalc_vat: r.recalc_vat,
                base_delta: r.base_delta(),
                vat_delta: r.vat_delta(),
            })
        })
        .collect::<Result<_>>()?;
    // The rows are computed from scratch, so no key of an earlier row remains.
    doc.tables.shift_remove(RECALC_ROWS.name());
    doc.set_table(RECALC_ROWS, &rows);
    Ok(())
}

/// Sets a header field to the stored form of `value`. The field is always written, as the save
/// writes its figures.
fn set<T: engine::typed::FieldValue>(
    row: &mut Row,
    field: engine::typed::FieldId<T, impl Sized>,
    value: T,
) {
    crate::invoices::documents::rows::set(row, field, value);
}

impl DocumentType for ShareRecalculation {
    /// The withdrawal check reads the tax adjustments drawn up for the recalculation, drafts
    /// included (field `sourceDocument`), by the key of the references: «спершу позначте на
    /// вилучення розрахунки коригування перерахунку».
    fn withdrawal_reads_referrers(&self) -> bool {
        true
    }

    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            SHARE_RECALC,
            "Річний перерахунок частки ПДВ (п. 199.4)",
            "Річні перерахунки частки ПДВ",
        )
        .number_prefix("ПЧ-")
        // Posting writes entries and does not move any register.
        .writes_entries()
        .hryvnia_only()
        // розділ «ПДВ», після уточнюючих розрахунків
        .command(
            DocumentCommand::new(crate::usecases::SHARE_RECALC_FILL, "Заповнити")
                .hint("Фактична частка року, рядки перерахунку за вхідними ПН з частковим використанням і різниця ПЗ — за даними обліку")
                .on_new()
                // The year is the year of the date; the volumes before the start of accounting in
                // the program enter the share ([`prior_volumes`]).
                .on_change(&[
                    "date",
                    ShareRecalcHeader::F.prior_total_volume.name(),
                    ShareRecalcHeader::F.prior_taxable_volume.name(),
                ]),
        )
        .header_of::<ShareRecalcHeader>()
        .tables_of::<ShareRecalcTables>()
    }

    fn fill_command(&self) -> Option<&'static str> {
        Some(crate::usecases::SHARE_RECALC_FILL)
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let mut set = MovementSet::new();
        let item = ctx.catalog_by_code(
            <engine::kinds::ExpenseItem as Kind>::CODE,
            comp::EXPENSE_ITEM,
        )?;
        let tax = engine::vat::liability::vat_tax_id(ctx)?;
        let h = ShareRecalcHeader::read(&doc.header)?;
        let percent = |s: Option<VatCreditCoef>| {
            s.map(|s| s.to_string().replace('.', ","))
                // saturate: no share: blank
                .unwrap_or_default()
        };
        let actual = percent(h.actual_share);
        for r in doc.table(RECALC_ROWS)? {
            if r.vat_delta.is_zero() {
                continue;
            }
            let invoice = match r.tax_invoice {
                Some(id) => ctx.repr(&id.id().to_string())?,
                None => String::new(),
            };
            let entry = acc::entry(
                acc::OTHER_OPERATING_EXPENSE_ITEMS
                    .with(item.as_ref().map(|i| engine::typed::Ref::new(i.id))),
                acc::TAX_LIABILITIES.with((
                    None,
                    None,
                    engine::vat::balance_kind::tax_invoice_scheme_kind(ctx)?,
                )),
                r.vat_delta,
            )
            .content(format!(
                "Перерахунок ПЗ за п. 199.1 ПКУ (п. 199.4 ПКУ, {invoice}): частка {} % → {} %",
                percent(r.applied_share),
                actual
            ));
            // Кт 641 (ПДВ) by the document itself; a decrease is a red storno, so that
            // the turnover of 641 against 949 is the liability of the return (line 4.1.1)
            set.entry(engine::vat::liability::direct(entry, tax.as_deref()));
        }
        // The credit left of the year's purchases changes with it (the register's documentation).
        let record = ActualShareRecord {
            year: year_of(doc).to_string(),
            share: h.actual_share,
        };
        set.info(InfoWrite {
            register: ACTUAL_SHARE.into(),
            org: Some(ctx.org()),
            period: doc.date,
            dims: record.dims().into_iter().flatten().collect(),
            value: record.value(),
        });
        Ok(set)
    }

    /// Posting checks against the year's books and other documents: months of the year that the
    /// database lacks and whose volumes are not entered (п. 199.4 ПКУ takes the whole year); the
    /// year's purchases with no use set; adjustments of the posted recalculation not drawn up yet.
    /// [`Phase::Withdraw`]: a recalculation with adjustments drawn up cannot be unposted or marked
    /// for deletion.
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Commit if out.shows_warnings() => {}
            Phase::Edit | Phase::Commit => return Ok(()),
            Phase::Withdraw => {
                let live: Vec<Document> = adjustments_of(ctx, &doc.org, &AnyDocRef(doc.id))?;
                if let Some(first) = live.first() {
                    return Err(Error::business(format!(
                        "До перерахунку складено розрахунок коригування {} від {}: спершу позначте на вилучення розрахунки коригування перерахунку",
                        first.number,
                        ua_date(first.date)
                    )));
                }
                return Ok(());
            }
        }
        let year = year_of(doc);
        let f = ShareRecalcHeader::F;
        if let Some(start) = incomplete_year(ctx, &doc.org, year)?
            && doc.header.blank_at(f.prior_total_volume)
        {
            out.notice(Notice::on(
                VatNotice::SharePriorVolumesMissing,
                FieldError::new(
                f.prior_total_volume.name(),
                format!(
                    "Облік у програмі ведеться з {}: обсягів постачання {year} року до цієї дати в базі немає, а п. 199.4 ПКУ рахує частку за фактичними обсягами всього року. Введіть обсяги до початку обліку з декларацій попередньої програми (графи 4 і 5 т. 1 Д5 — рядки 1.1–1.3, 2.1, 3, 5, 7.1); без них частку пораховано лише з даних бази",
                    ua_date(start)
                ),
            )));
        }
        // saturate(input): `check_books` reads the input of a form, card or draft before it is
        // saved; the generic check on save reports a malformed field
        let rows = doc.table_draft(RECALC_ROWS).value;
        // The note the plan wrote by «Заповнити» (it reads the purchases of the year).
        if !rows.is_empty()
            && let Some(note) = doc.header.read(f.unmarked_note)?
        {
            out.notice(Notice::on(
                VatNotice::ShareUnmarkedPurchases,
                FieldError::new(RECALC_ROWS.name(), note),
            ));
        }
        if !doc.is_posted() || rows.is_empty() {
            return Ok(());
        }
        let mut done = Vec::new();
        for d in adjustments_of(ctx, &doc.org, &AnyDocRef(doc.id))? {
            done.extend(adjusted_invoice(&d)?);
        }
        let invoices = rows
            .iter()
            // saturate: a row without a change of VAT changes nothing
            .filter(|r| !r.vat_delta.unwrap_or(Amount::ZERO).is_zero())
            .filter_map(|r| r.tax_invoice)
            .filter(|id| !done.contains(&id.id()))
            .count();
        if invoices > 0 {
            out.notice(Notice::on(
                VatNotice::ShareAdjustmentsPending,
                FieldError::new(
                RECALC_ROWS.name(),
                format!(
                    "Розрахунки коригування до зведених ПН ({invoices}) ще не складено: «ПДВ → Сформувати ПН» за {} складе їх датою перерахунку (п. 199.5 ПКУ, т. 2 Д5)",
                    Period::of(doc.date).label_ua()
                ),
            )));
        }
        Ok(())
    }
}

/// The tax invoice an adjustment adjusts (its field «Податкова накладна, що коригується»).
/// A malformed stored reference is an error naming the field.
pub fn adjusted_invoice(adj: &Document) -> Result<Option<Id>> {
    Ok(adj
        .header
        .read(crate::invoices::documents::tax_adjustment::TaxAdjustmentHeader::F.tax_invoice)?
        .map(|r| r.id()))
}

/// The first reporting period of `year` that declares untaxed supplies, if the share of the year is
/// computed from it (п. 199.3 ПКУ: a payer with no untaxed supplies in the previous year, or a new
/// payer). The return of that period carries table 1 row 2 of Д5 (п. 199.3 абз. 2: «Розрахунок
/// частки … подається … одночасно з податковою декларацією звітного податкового періоду, в якому
/// задекларовані такі … операції»).
pub fn first_untaxed_period(
    ctx: &dyn PostingReads,
    org: &Id,
    year: Year,
) -> Result<Option<Period>> {
    let last = year.last_day();
    let Some(share) = comp::taxable_share(ctx, org, last)? else {
        return Ok(None);
    };
    if share.source != comp::ShareSource::FirstUntaxedPeriod {
        return Ok(None);
    }
    for p in comp::year_periods(year) {
        let (_, u) = comp::volumes(ctx, org, &[p])?;
        if u.is_positive() {
            return Ok(Some(p));
        }
    }
    Ok(None)
}

/// A row of table 1 of Д5: `(total volume, taxable volume, share of the taxable supplies)`.
pub type ShareRow = (Amount, Amount, VatCreditCoef);

/// A row of table 2 of Д5: the consolidated tax invoice, its recalculation adjustment and the
/// signed change by rate `(rate, base, vat)`.
#[derive(Debug, Clone)]
pub struct D5Row {
    pub invoice: Document,
    pub adjustment: Document,
    pub by_rate: Vec<(String, Amount, Amount)>,
}

/// The figures of annex Д5 (J0215726) of a period's return.
#[derive(Debug, Clone, Default)]
pub struct D5 {
    /// Table 1 row 1: the current calendar year's share (in the December return).
    pub current_year: Option<ShareRow>,
    /// Table 1 row 2: the share of the first period with untaxed supplies (п. 199.3 ПКУ).
    pub first_period: Option<ShareRow>,
    /// Table 2: the recalculation adjustments (in the December return).
    pub recalc: Vec<D5Row>,
    /// Remarks for the return (the recalculation is not made or its adjustments are missing).
    pub notes: Vec<engine::notice::Notice>,
}

impl D5 {
    pub fn is_empty(&self) -> bool {
        self.current_year.is_none() && self.first_period.is_none() && self.recalc.is_empty()
    }
}

/// Whether the year has a purchase with use under ст. 199 ПКУ, that is, a `PARTIAL_USE` event (one
/// filtered query of the register).
pub fn has_partial_use(ctx: &dyn PostingReads, org: &Id, year: Year) -> Result<bool> {
    let from = year.first_day();
    let to = year.last_day();
    Ok(!ctx
        .movements(
            &MovementQuery::new(first_event::EVENTS, *org)
                .filter(
                    DimFilter::new()
                        .eq("direction", "OUT")
                        .eq("event", comp::EVENT_PARTIAL),
                )
                .after(MomentBound::start_of_day(from))
                .through(MomentBound::end_of_day(to)),
        )?
        .is_empty())
}

fn share_row(taxable: Amount, untaxed: Amount) -> Option<ShareRow> {
    VatCreditCoef::of_supplies(taxable, untaxed).map(|s| (taxable + untaxed, taxable, s))
}

/// Annex Д5 of the return for `period`, or `None` if the return has none.
///
/// Д5 accompanies the returns of a year in which ст. 199 ПКУ applies, that is, the year has an
/// incoming tax invoice with the use «Частково в оподатковуваних операціях» or a recalculation. The
/// December return carries table 1 row 1 (the year's share, «розраховується у декларації за
/// грудень») and table 2 (the recalculation adjustments); for a п. 199.3 ПКУ payer, the return of
/// the first period with untaxed supplies carries table 1 row 2. Порядок № 21 розд. III п. 11:
/// «Додатки додаються до декларацій за наявності подій, які підлягають відображенню у таких
/// додатках».
pub fn d5_of(ctx: &dyn PostingReads, org: &Id, period: Period) -> Result<Option<D5>> {
    let year = period.year_of();
    let december = period.month() == 12;
    let recalcs = if december {
        posted_in(ctx, org, period.first_day(), period.last_day())?
    } else {
        Vec::new()
    };
    if recalcs.is_empty() && !has_partial_use(ctx, org, year)? {
        return Ok(None);
    }
    let mut d5 = D5::default();
    if december {
        // The volumes include those from before the start of accounting that the accountant entered
        // in the posted recalculation (п. 199.4 ПКУ: the whole year).
        let prior = recalcs
            .first()
            .map(prior_volumes)
            .transpose()?
            // saturate: no recalculation of the year yet: no volumes entered before the program
            .unwrap_or_default();
        let (t, u) = comp::volumes(ctx, org, &comp::year_periods(year))?;
        let t = t + prior.0;
        let u = u + (prior.1 - prior.0).max_of(Amount::ZERO);
        d5.current_year = share_row(t, u);
        if recalcs.is_empty() {
            d5.notes.push(engine::notice::Notice::new(crate::rules::VatReturnNotice::ShareRecalcMissing, format!(
                "У {year} році є вхідні ПН з використанням «Частково в оподатковуваних операціях» (ст. 199 ПКУ): проведіть «Річний перерахунок частки ПДВ (п. 199.4)» датою 31.12.{year} і сформуйте ПН за грудень — результат перерахунку відображається в декларації за грудень (п. 199.4, 199.5 ПКУ; таблиця 2 додатка 5)"
            )));
        }
    }
    if first_untaxed_period(ctx, org, year)? == Some(period) {
        let (t, u) = comp::volumes(ctx, org, &[period])?;
        d5.first_period = share_row(t, u);
    }
    for recalc in &recalcs {
        let adjustments: Vec<Document> = adjustments_of(ctx, org, &AnyDocRef(recalc.id))?
            .into_iter()
            .filter(|d| d.is_posted())
            .collect();
        let expected = recalc
            .table_draft(RECALC_ROWS)
            .strict()?
            .iter()
            // saturate: a row without a change of VAT changes nothing
            .filter(|r| !r.vat_delta.unwrap_or(Amount::ZERO).is_zero())
            .filter_map(|r| r.tax_invoice.map(|t| t.id()))
            .collect::<std::collections::BTreeSet<Id>>();
        let covered = adjustments
            .iter()
            .map(adjusted_invoice)
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .flatten()
            .collect::<std::collections::BTreeSet<Id>>();
        if expected.difference(&covered).next().is_some() {
            d5.notes.push(engine::notice::Notice::new(crate::rules::VatNotice::ShareAdjustmentsPending, format!(
                "Перерахунок частки {} від {}: розрахунки коригування до зведених ПН складено не всі — «Сформувати ПН» за {} складе решту; без них р. 4.1.1–4.3.1 і таблиця 2 додатка 5 неповні",
                recalc.number,
                ua_date(recalc.date),
                period.label_ua()
            )));
        }
        for adj in adjustments {
            let f = crate::invoices::documents::tax_adjustment::TaxAdjustmentHeader::F;
            let Some(invoice) = adj
                .header
                .read(f.tax_invoice)?
                .map(|r| ctx.document(&r.id()))
                .transpose()?
            else {
                continue;
            };
            let sign = Decimal::from(crate::invoices::documents::tax_adjustment::row_sign(
                adj.header.read(f.kind)?,
            ));
            let by_rate = sums_by_rate(adj.rows(ROWS))?
                .into_iter()
                .map(|(rate, s)| (rate, s.base.mul_dec(sign), s.vat.mul_dec(sign)))
                .collect();
            d5.recalc.push(D5Row {
                invoice,
                adjustment: adj,
                by_rate,
            });
        }
    }
    d5.recalc.sort_by_key(|r| {
        (
            r.invoice.date,
            r.invoice.seq,
            r.adjustment.date,
            r.adjustment.seq,
        )
    });
    Ok(if d5.is_empty() && d5.notes.is_empty() {
        None
    } else {
        Some(d5)
    })
}

/// The recalculation's invariants on its structure (`engine::typed::DocInvariants`): dated in
/// December (п. 199.4, 199.5 ПКУ), a VAT payer, one recalculation per year, the volumes from before
/// the start of accounting, purchases with partial use and the year's supplies to recalculate by.
impl DocInvariants for ShareRecalculation {
    type Reading = DocDraft<ShareRecalculation>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        _errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let (org, date) = (&doc.doc.org, doc.doc.date);
        let year = year_of(&doc.doc);
        if chrono::Datelike::month(&date) != 12 {
            return Err(Error::field(
                "date",
                format!(
                    "Перерахунок частки складається за підсумками календарного року — датою в грудні: його результат відображається в декларації за останній податковий період року (п. 199.4, 199.5 ПКУ). Вкажіть дату, наприклад 31.12.{year}"
                ),
            ));
        }
        if !ctx.is_vat_payer(org, date)? {
            return Err(Error::business(
                "Організація не є платником ПДВ на дату перерахунку: ст. 199 ПКУ не застосовується",
            ));
        }
        for other in posted_in(ctx, org, year.first_day(), year.last_day())? {
            if other.id != doc.doc.id {
                return Err(Error::business(format!(
                    "За {year} рік уже проведено перерахунок частки {} від {}: перерахунок за рік один (п. 199.4 ПКУ). Щоб перерахувати знову, зробіть непроведеним попередній документ",
                    other.number,
                    ua_date(other.date)
                )));
            }
        }
        let (prior_taxable, prior_total) = prior_volumes(&doc.doc)?;
        if prior_taxable > prior_total || prior_taxable.is_negative() {
            return Err(Error::field(
                ShareRecalcHeader::F.prior_taxable_volume.name(),
                "Оподатковувані операції не можуть бути від'ємними чи більшими за загальний обсяг постачання",
            ));
        }
        let p = plan(ctx, org, year, (prior_taxable, prior_total))?;
        if let Some(problem) = p.problems.first() {
            return Err(Error::business(problem.clone()));
        }
        if p.rows.is_empty() {
            let mut message = format!(
                "У {year} році немає вхідних ПН і ПН типу 14 з використанням «Частково в оподатковуваних операціях» (ст. 199 ПКУ): перераховувати нічого"
            );
            // Say why the credit kept whole is not recalculated.
            if let Some(note) = unmarked_note(ctx, org, year, p.share)? {
                message = format!("{message}. {note}");
            }
            return Err(Error::business(message));
        }
        if p.share.is_none() {
            return Err(Error::business(format!(
                "За {year} рік у деклараціях немає обсягів постачання: фактичну частку оподатковуваних операцій не визначити (п. 199.4 ПКУ)"
            )));
        }
        Ok(())
    }
}
