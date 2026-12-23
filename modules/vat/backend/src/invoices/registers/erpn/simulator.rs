//! Deterministic ERPN simulator: submission, explanation of a suspended invoice, registration of a
//! decreasing adjustment by the buyer, statuses and deadlines.
//!
//! Rules of a submission (in this order):
//! 1. more than 1095 days after the date of the tax invoice (for an adjustment — of the tax invoice
//!    it adjusts, п. 192.1 абз. 2 ПКУ) → `rejected`;
//! 2. an adjustment to a tax invoice that is not registered in ЄРПН on the submission date →
//!    `rejected`: register the tax invoice first (п. 192.1, 201.10 ПКУ; Порядок ведення ЄРПН, ПКМУ
//!    від 29.12.2010 № 1246, п. 12 — «(перевірити пункт)»);
//! 3. a row without УКТЗЕД/ДКПП → `rejected` (the reasons of rules 2 and 3 are given together);
//! 4. an adjustment decreasing liabilities of a VAT-payer buyer → `awaitingBuyer` (the buyer
//!    registers it, `vat.erpn.registerByBuyer`);
//! 5. a document registered by the supplier whose VAT exceeds the registration limit of СЕА ПДВ
//!    (ΣНакл, ПКУ п. 200-1.3) on the submission date → `rejected` with the missing amount
//!    (`seaShortage`): top up the VAT account and submit again;
//! 6. the counterparty is marked risky → `suspended`;
//! 7. the total exceeds 1.5 × the average total of the tax invoices registered in the previous 3
//!    months ([`super::demo_model::simulator_model`], a model of the program, not a norm) and some
//!    УКТЗЕД/ДКПП codes are missing from the payer's data table → `suspended`;
//! 8. otherwise → `registered`.
//!
//! Every outcome carries the registration deadline (martial or general regime) and the penalty for
//! late registration (ПКУ ст. 120-1) computed from the submission date.
//!
//! A decreasing adjustment reduces the liabilities only once registered (ПКУ пп. 192.1.1, the last
//! paragraph): the registration writes its entry Dt 641 Ct 643 dated with the registration date
//! (see [`crate::invoices::documents::decrease_entry`]).

use chrono::NaiveDate;
use engine::prelude::*;
use schemars::JsonSchema;
use serde::Serialize;

use crate::domain::rules::{DeadlineRules, PenaltyBase};
use engine::core_catalogs::CounterpartyData;
use engine::kinds::Counterparty;
use engine::notice::{Notice, Notices};
use engine::typed::{AnyDocRef, Kind, TypedRow};

use crate::invoices::documents::rows::{InvoiceRow, InvoiceTotals, ROWS};
use crate::invoices::documents::tax_adjustment::TaxAdjustmentHeader;
use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;
use crate::invoices::documents::{self as docs, TAX_ADJUSTMENT, TAX_INVOICE};
use crate::invoices::registers::erpn::data_table;
use crate::invoices::registers::erpn::{self, ErpnStatus, Submission, Submitted};
use crate::model::codes::{AdjustmentKind, Consolidated};
use crate::model::norms::MIN_BASE_PENALTY;
use crate::model::rates::{money, ua_date};
use crate::model::reasons::ReasonType;
use crate::rules::VatRunNotice;
use crate::sea;

/// What was done with a document in the ЄРПН: the action of a receipt
/// (`pri_vat_erpn_log_entries.action`, `vat.erpnReceipt.list`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum ErpnAction {
    /// Sent for registration (`vat.erpn.submit`).
    #[value(code = "SUBMIT")]
    Submit,
    /// An explanation of a suspended document.
    #[value(code = "EXPLAIN")]
    Explain,
    /// Registered by the buyer.
    #[value(code = "BUYER_REGISTER")]
    BuyerRegister,
    /// The state entered from M.E.Doc (`vat.erpn.record`).
    #[value(code = "RECORD")]
    Record,
}

/// Result of `vat.erpn.submit` (and of the other state changes).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "VatErpnSubmitResult")]
pub struct SubmitResult {
    pub doc_id: Id,
    pub status: ErpnStatus,
    pub status_label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub deadline: NaiveDate,
    pub days_late: i64,
    pub penalty: Amount,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reg_number: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub registered_at: Option<NaiveDate>,
    /// Missing registration limit of СЕА ПДВ when the document was rejected for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sea_shortage: Option<Amount>,
    /// The call's notices with their catalog codes (`crate::rules::VatRunNotice`): the late
    /// registration with its penalty, the СЕА ПДВ limit after it.
    pub warnings: Notices,
}

/// Outcome of the deterministic rules.
#[derive(Debug, Clone, PartialEq)]
struct Verdict {
    status: Submitted,
    reason: String,
    sea_shortage: Option<Amount>,
}

impl Verdict {
    fn new(status: Submitted, reason: String) -> Verdict {
        Verdict {
            status,
            reason,
            sea_shortage: None,
        }
    }
}

/// The tax invoice an adjustment adjusts (`None` for a tax invoice).
fn adjusted_id(doc: &Document) -> Result<Option<Id>> {
    Ok(doc
        .header
        .read(TaxAdjustmentHeader::F.tax_invoice)?
        .map(|r| r.id()))
}

/// The recipient of an issued tax invoice or adjustment (one name in both headers).
fn counterparty_of(doc: &Document) -> Result<Option<Id>> {
    Ok(doc
        .header
        .read(TaxInvoiceHeader::F.counterparty)?
        .map(|r| r.id()))
}

/// The reason type of a tax invoice (`None` if blank; a malformed stored type is an error naming
/// the field).
fn reason_of(ti: &Document) -> Result<Option<ReasonType>> {
    ti.header.read(TaxInvoiceHeader::F.reason_type)
}

/// The code of a consolidated tax invoice (`None` if blank; a malformed stored code is an error
/// naming the field).
fn consolidated_of(ti: &Document) -> Result<Option<Consolidated>> {
    ti.header.read(TaxInvoiceHeader::F.consolidated)
}

/// A total of an issued document (`vat`, `amount`, `total` of [`InvoiceTotals`]), zero when
/// blank.
fn sum_of(doc: &Document, field: engine::typed::FieldId<Amount, impl Sized>) -> Result<Amount> {
    // saturate: a blank total is zero (see the doc comment above)
    Ok(doc.totals.read(field)?.unwrap_or(Amount::ZERO))
}

/// The operations of п. 198.5 ПКУ (пп. «а»–«г»): types 04, 08, 09, 13.
fn of_198_5(reason: Option<ReasonType>) -> bool {
    matches!(
        reason,
        Some(
            ReasonType::NonProductionUse
                | ReasonType::NotObjectSupplies
                | ReasonType::ExemptSupplies
                | ReasonType::NonBusinessUse
        )
    )
}

/// Whether a document is an adjustment that decreases the liabilities. Its entry Dt 641 Ct 643
/// is booked on the registration date, whoever registers it (п. 192.1.1 абз. 4 ПКУ).
pub fn is_decrease(doc: &Document) -> Result<bool> {
    // A blank kind is a decrease, as in the form's default (`tax_adjustment::effect`). A correction
    // that does not change the amount is registered by the supplier (п. 192.1 абз. 4 ПКУ). For a
    // change of the nomenclature the sign of its VAT decides (a provisional decision). A kind not
    // in the list, or rows that cannot be read, are an error, not a decrease.
    Ok(doc.doc_type == TAX_ADJUSTMENT
        && crate::invoices::documents::tax_adjustment::is_decrease(doc)?)
}

/// Whether the buyer registers a document in ЄРПН. This is so only for a decreasing adjustment of a
/// tax invoice drawn up for a VAT-payer buyer and given to it (п. 192.1 абз. 3, 5 ПКУ). The
/// supplier registers (п. 192.1 абз. 6 ПКУ) an adjustment of a tax invoice «які не підлягали
/// наданню отримувачу (покупцю) — платнику податку»: one with a reason type (02 to a non-payer, 11
/// of the daily totals, 14, 15, …) or drawn up for a non-payer.
pub fn buyer_registers(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<bool> {
    // A decrease of rows without VAT (a tax invoice «Без ПДВ») is registered by the supplier
    // ([`crate::invoices::documents::tax_adjustment::decreases_credit`]). That check reads the
    // rows, so a document loaded with its heading only is read in full.
    if !is_decrease(doc)? {
        return Ok(false);
    }
    // A heading with VAT means a taxed decrease. One without it (a few kopecks at 20 % or rows «Без
    // ПДВ») is read in full, which is rare.
    let stored_vat = doc.totals.read(InvoiceTotals::F.vat)?;
    if doc.rows(ROWS).is_empty() && stored_vat.is_some_and(|v| !v.is_zero()) {
        return recipient_payer(ctx, doc);
    }
    let whole = if doc.rows(ROWS).is_empty() {
        ctx.document_opt(&doc.id)?
    } else {
        None
    };
    let read = match &whole {
        Some(d) => d,
        None => doc,
    };
    if !crate::invoices::documents::tax_adjustment::decreases_credit(read)? {
        return Ok(false);
    }
    recipient_payer(ctx, doc)
}

/// Whether the recipient of the tax invoice that a decreasing adjustment adjusts registers the
/// adjustment: the invoice was given to the recipient (no reason type), and the recipient was a VAT
/// payer on the invoice date (п. 192.1 абз. 5 ПКУ).
fn recipient_payer(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<bool> {
    let invoice = match adjusted_id(doc)? {
        Some(id) => ctx.document_opt(&id)?,
        None => None,
    };
    let given = invoice
        .as_ref()
        .is_none_or(|i| i.header.blank_at(TaxInvoiceHeader::F.reason_type));
    if !given {
        return Ok(false);
    }
    // Checks that the buyer was a VAT payer when the tax invoice was given to it.
    // saturate: an adjustment that names no invoice in the books takes the buyer's status on its
    // own date
    let on = invoice.as_ref().map_or(doc.date, |i| i.date);
    Ok(match counterparty_of(doc)? {
        Some(id) => engine::vat::counterparty_vat_payer_on(
            &ctx.catalog_item_of(Counterparty::CODE, &id)?.data,
            on,
        )?,
        None => false,
    })
}

/// Whether the supplier is liable for the registration of a document: everything except the
/// decreasing adjustments the buyer registers ([`buyer_registers`]).
pub fn supplier_registers(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<bool> {
    Ok(!buyer_registers(ctx, doc)?)
}

/// The last day a document can be registered in ЄРПН, and the limit in days: 1095 days from the
/// date of the tax invoice, or for an adjustment from the date of the tax invoice it adjusts («не
/// може бути зареєстрований … пізніше 1095 календарних днів з дати складання податкової накладної,
/// до якої складений», п. 192.1 абз. 2 ПКУ). For a tax invoice itself, neither п. 201.10 ПКУ nor
/// the Порядок ведення ЄРПН (ПКМУ № 1246) names a limit: it is the limitation period of ст. 102 ПКУ
/// as the ДПС reads it (ЗІР 101.16 № 38103, a position, not a norm; `vat.reg_max_days`).
pub fn final_registration_day(
    ctx: &ReadCtx<'_>,
    doc: &Document,
) -> Result<(NaiveDate, Option<i64>)> {
    let mut base = doc.date;
    if doc.doc_type == TAX_ADJUSTMENT
        && let Some(id) = adjusted_id(doc)?
        && let Some(ti) = ctx.document_opt(&id)?
    {
        base = ti.date;
    }
    let rules = DeadlineRules::load(ctx, base)?;
    Ok((
        rules.final_registration_day(base),
        rules.max_days.map(|d| d.get()),
    ))
}

/// The supplier's penalty base and amount for a registration (or a forecast) on `on`. A decreasing
/// adjustment that the buyer registers ([`buyer_registers`]) carries no supplier penalty (the
/// buyer's own is [`DeadlineRules::buyer_penalty`]). A decreasing adjustment that the supplier
/// registers itself, for a tax invoice not given to the buyer (п. 192.1 абз. 6 ПКУ: types 02, 11,
/// …), is fined like any other document: п. 120-1.1 абз. 1 ПКУ fines the payer «на якого відповідно
/// до вимог статей 192 і 201 цього Кодексу покладено обов'язок щодо такої реєстрації» for the late
/// registration of «податкової накладної та/або розрахунку коригування», and its closed list of
/// exceptions has no decreasing adjustment. Under martial law the deadline of п. 89 and the scale
/// of п. 90 підрозд. 2 розд. XX apply (2 % of the VAT of the adjustment, in absolute value, for up
/// to 15 days).
pub fn penalty_on(
    ctx: &dyn engine::BoundedReads,
    rules: &DeadlineRules,
    doc: &Document,
    on: NaiveDate,
) -> Result<(i64, Amount)> {
    if buyer_registers(ctx, doc)? {
        return Ok((0, Amount::ZERO));
    }
    let t = InvoiceTotals::F;
    let vat = sum_of(doc, t.vat)?;
    let base = sum_of(doc, t.amount)?;
    let by = penalty_base(ctx, doc)?;
    Ok((
        rules.days_late(doc.date, on),
        rules.penalty(doc.date, on, vat, base, by),
    ))
}

/// The legal paragraph of the penalty that [`penalty_on`] gives for the same arguments: the article
/// in the version of the scale (or of the penalty by volume) it is computed from. The rate and the
/// paragraph are one dated record. `None` means no supplier penalty.
pub fn penalty_basis_on(
    ctx: &dyn engine::BoundedReads,
    rules: &DeadlineRules,
    doc: &Document,
    on: NaiveDate,
) -> Result<Option<String>> {
    if buyer_registers(ctx, doc)? {
        return Ok(None);
    }
    let t = InvoiceTotals::F;
    let vat = sum_of(doc, t.vat)?;
    let base = sum_of(doc, t.amount)?;
    let by = penalty_base(ctx, doc)?;
    let Some(basis) = rules.penalty_basis(doc.date, on, vat, base, by) else {
        return Ok(None);
    };
    if by != PenaltyBase::LargerOfTwo || vat.is_zero() {
        return Ok(Some(basis.to_string()));
    }
    // Both penalties are shown, the larger one is the forecast.
    let (Some(by_volume), Some(by_scale)) = (
        rules.penalty_basis(doc.date, on, vat, base, PenaltyBase::Volume),
        rules.penalty_basis(doc.date, on, vat, base, PenaltyBase::Vat),
    ) else {
        // If one of the two is not in force on the date, the penalty is the other one.
        return Ok(Some(basis.to_string()));
    };
    let volume = rules.penalty(doc.date, on, vat, base, PenaltyBase::Volume);
    let scale = rules.penalty(doc.date, on, vat, base, PenaltyBase::Vat);
    Ok(Some(format!(
        "{by_volume} чи {by_scale} — більший з двох, доки норму не уточнено: {} і {}",
        money(volume),
        money(scale)
    )))
}

/// A penalty's paragraph in parentheses, to follow its amount: ` (п. 90 підрозд. 2 розд. XX ПКУ)`
/// ([`penalty_basis_on`]). Empty if there is none (the martial law rate is not from ст. 120-1).
pub fn penalty_cited(basis: Option<&str>) -> String {
    match basis {
        Some(b) => format!(" ({b})"),
        None => String::new(),
    }
}

/// «прогноз штрафу за <пункт> на сьогодні» with the penalty paragraph of a status line
/// ([`StatusLine::penalty_basis`]), or «прогноз штрафу на сьогодні» if there is none.
pub fn penalty_forecast(basis: Option<&str>) -> String {
    match basis {
        Some(b) => format!("прогноз штрафу за {b} на сьогодні"),
        None => "прогноз штрафу на сьогодні".to_string(),
    }
}

/// The base of the penalty for a late registration of a document (п. 120-1.1 абз. 7–12 ПКУ, Закон
/// № 466-IX):
/// - by volume (2 %, at most 1 020 грн): a tax invoice of п. 198.5 ПКУ for the operations of
///   пп. «а»–«г» (types 08 «не є об'єктом», 09 «звільнені», 13 «не у господарській діяльності», 04
///   «у межах балансу») or of ст. 199 ПКУ (consolidated, code 2);
/// - the consolidated tax invoice on the excess of the base over the actual price (code 3, type 15:
///   «податкової накладної, складеної відповідно до абзацу одинадцятого пункту 201.4») goes by the
///   version of `vat.late_penalty_min_base` on its date (by volume; from 28.11.2026 the larger of
///   the two, a provisional decision);
/// - an adjustment is treated as the tax invoice it adjusts, by the date of that tax invoice;
/// - any other document is fined by its VAT.
pub fn penalty_base(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<PenaltyBase> {
    let of = |ti: &Document| -> Result<PenaltyBase> {
        let consolidated = consolidated_of(ti)?;
        Ok(
            if of_198_5(reason_of(ti)?) || consolidated == Some(Consolidated::PartialUse) {
                PenaltyBase::Volume
            } else if consolidated == Some(Consolidated::MinBase) {
                // The tax invoice is drawn up by the paragraph of п. 201.4 in force on its date,
                // and the same date applies to an adjustment («розрахунку коригування, складеного
                // до такої податкової накладної»). There is a version for every day from
                // 01.01.2011, so a date without one is a gap in the data, not a reason to use the
                // scale.
                match MIN_BASE_PENALTY.version(ctx, ti.date)? {
                    Some((by, _)) => by,
                    None => {
                        return Err(Error::business(format!(
                            "Норму «{}» на {} не задано",
                            MIN_BASE_PENALTY.def().label,
                            ua_date(ti.date)
                        )));
                    }
                }
            } else {
                PenaltyBase::Vat
            },
        )
    };
    if doc.doc_type == TAX_INVOICE {
        return of(doc);
    }
    match adjusted_id(doc)? {
        Some(id) => match ctx.document_opt(&id)? {
            Some(ti) => of(&ti),
            None => Ok(PenaltyBase::Vat),
        },
        None => Ok(PenaltyBase::Vat),
    }
}

/// Whether a document is a consolidated tax invoice of п. 198.5 / п. 199.1 ПКУ (code 1 or 2 of the
/// consolidated tax invoice, п. 11 Порядку № 1307, with reason type 04, 08, 09 or 13: the
/// operations of пп. «а»–«г» п. 198.5 and ст. 199), or an adjustment of one. Its registration
/// deadline is 20 calendar days after the month (п. 201.10 ПКУ).
pub fn is_consolidated_compensating(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<bool> {
    let of = |d: &Document| -> Result<bool> {
        Ok(matches!(
            consolidated_of(d)?,
            Some(Consolidated::NonBusiness | Consolidated::PartialUse)
        ) && of_198_5(reason_of(d)?))
    };
    if doc.doc_type == TAX_INVOICE {
        return of(doc);
    }
    match adjusted_id(doc)? {
        Some(id) => match ctx.document_opt(&id)? {
            Some(ti) => of(&ti),
            None => Ok(false),
        },
        None => Ok(false),
    }
}

/// The deadline rules of an issued document on its date: those of a consolidated tax invoice of
/// п. 198.5 / п. 199.1 ПКУ for it and its adjustments ([`is_consolidated_compensating`]).
pub fn rules_of(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<DeadlineRules> {
    Ok(DeadlineRules::load(ctx, doc.date)?.consolidated(is_consolidated_compensating(ctx, doc)?))
}

/// The registration deadline of an issued document. Normally it is the supplier's deadline
/// (п. 201.10 ПКУ, п. 89 підрозд. 2 розд. XX), also for a decreasing adjustment the supplier
/// registers (п. 192.1 абз. 6 ПКУ). For a decreasing adjustment the buyer registers it is 15 (18
/// under martial law) days from the day the buyer receives it (п. 192.1 абз. 5, п. 201.10 ПКУ;
/// п. 89 підрозд. 2 розд. XX: «протягом 18 календарних днів з дня отримання такого розрахунку
/// коригування … отримувачем»), shown for information. An adjustment not yet sent has no such
/// deadline, because the days run from the sending, so the result is the deadline if it is sent on
/// `today` (not «07.09 — залишилось −66 дн.» for an adjustment of 20.08 that is still with the
/// supplier).
pub fn deadline_of(
    ctx: &dyn engine::BoundedReads,
    rules: &DeadlineRules,
    doc: &Document,
    rec: Option<&Submission>,
    today: NaiveDate,
) -> Result<NaiveDate> {
    Ok(if supplier_registers(ctx, doc)? {
        rules.deadline(doc.date)
    } else {
        rules.buyer_deadline(
            rec.map(|r| r.submitted_at)
                .unwrap_or_else(|| today.max(doc.date)),
        )
    })
}

fn load_issued(ctx: &ReadCtx<'_>, doc_id: &Id) -> Result<Document> {
    let doc = ctx.document(doc_id)?;
    if doc.doc_type != TAX_INVOICE && doc.doc_type != TAX_ADJUSTMENT {
        return Err(Error::validation(
            "Реєструвати в ЄРПН можна лише податкові накладні та розрахунки коригування",
        ));
    }
    Ok(doc)
}

fn doc_label(doc: &Document) -> &'static str {
    if doc.doc_type == TAX_INVOICE {
        "Податкова накладна"
    } else {
        "Розрахунок коригування"
    }
}

/// Average total of registered tax invoices of the `months` months before the month of `date`:
/// `(average, count)`.
fn history_average(
    ctx: &ReadCtx<'_>,
    org: &Id,
    date: NaiveDate,
    months: i32,
    exclude: &AnyDocRef,
) -> Result<(Amount, usize)> {
    let this = Period::of(date);
    let from = this.add_months(-months).first_day();
    let to = this.prev().last_day();
    // Reads the organization's tax invoices in the window, totals only (the document rows are not
    // needed), and picks the registered ones by looking up each one's state by its key. The window
    // bounds the read, not the set of all registered documents in the database.
    let docs = ctx.all_document_heads(&DocFilter {
        org: Some(*org),
        types: Some(vec![TAX_INVOICE.into()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        from: Some(from),
        to: Some(to),
        ids_not: [exclude.id()].into_iter().collect(),
        ..Default::default()
    })?;
    let mut sum = Amount::ZERO;
    let mut n = 0usize;
    for d in docs {
        if erpn::status_of(ctx, &d.id)? != ErpnStatus::Registered {
            continue;
        }
        if let Some(Value::String(s)) = d.totals.get("total") {
            sum += stored_amount(s, "сума зареєстрованої ПН")?;
            n += 1;
        }
    }
    if n == 0 {
        return Ok((Amount::ZERO, 0));
    }
    // saturate: no documents to average: zero
    let avg = sum.div_dec(Decimal::from(n)).unwrap_or(Amount::ZERO);
    Ok((avg, n))
}

/// Why an adjustment's tax invoice blocks its registration: the invoice is not registered in ЄРПН
/// as of `on` (not submitted, suspended, rejected or registered later). The register accepts an
/// adjustment only to a registered tax invoice: the adjustment changes the liabilities and the tax
/// credit of that invoice (п. 192.1 ПКУ), and both are registered in ЄРПН by the rules of п. 201.10
/// ПКУ (Порядок ведення ЄРПН, ПКМУ від 29.12.2010 № 1246, п. 12 — «(перевірити пункт)»). `None` for
/// a tax invoice or a registered basis.
fn unregistered_basis(ctx: &ReadCtx<'_>, doc: &Document, on: NaiveDate) -> Result<Option<String>> {
    if doc.doc_type != TAX_ADJUSTMENT {
        return Ok(None);
    }
    let Some(ti_id) = adjusted_id(doc)? else {
        return Ok(None);
    };
    let Some(ti) = ctx.document_opt(&ti_id)? else {
        return Ok(None);
    };
    let rec = erpn::submission(ctx, &ti.id)?;
    let state = match &rec {
        Some(r) if r.status == Submitted::Registered => match r.registered_at {
            Some(at) if at > on => format!("зареєстровано лише {}", ua_date(at)),
            _ => return Ok(None),
        },
        Some(r) => r.status.label().to_lowercase(),
        None => ErpnStatus::NotSubmitted.label().to_lowercase(),
    };
    Ok(Some(format!(
        "Податкову накладну № {} від {} не зареєстровано в ЄРПН на {} (стан: {state}): розрахунок коригування до незареєстрованої ПН не приймається. Спершу зареєструйте податкову накладну, потім подайте розрахунок коригування повторно",
        ti.number,
        ua_date(ti.date),
        ua_date(on)
    )))
}

/// Outcome of the deterministic rules.
fn evaluate(ctx: &ReadCtx<'_>, doc: &Document, on: NaiveDate) -> Result<Verdict> {
    let (last_day, max_days) = final_registration_day(ctx, doc)?;
    if let Some(max_days) = max_days
        && on > last_day
    {
        let from = if doc.doc_type == TAX_ADJUSTMENT {
            "з дати складання податкової накладної, до якої складено РК (п. 192.1 ПКУ)"
        } else {
            "з дати складання"
        };
        return Ok(Verdict::new(
            Submitted::Rejected,
            format!(
                "Пропущено граничний строк реєстрації: {max_days} днів {from} (останній день — {})",
                ua_date(last_day)
            ),
        ));
    }
    // A rejection receipt names all the reasons of rules 2 and 3 together, so a document fixed for
    // one reason only is not rejected again for the other.
    let mut refusals = Vec::new();
    if let Some(reason) = unregistered_basis(ctx, doc, on)? {
        refusals.push(reason);
    }
    // The only list of the rows' mandatory details: the document warns from it, and the file check
    // reports it.
    let missing: Vec<String> = crate::invoices::documents::rows::missing_requisites(ctx, doc)?
        .into_iter()
        .filter(|m| m.requisite.refused_by_erpn())
        .map(|m| (m.row + 1).to_string())
        .collect();
    if !missing.is_empty() {
        refusals.push(format!(
            "Не зазначено код УКТЗЕД / ДКПП (рядки {}). Заповніть коди та подайте документ повторно",
            missing.join(", ")
        ));
    }
    if !refusals.is_empty() {
        return Ok(Verdict::new(Submitted::Rejected, refusals.join(". ")));
    }
    let cp = match counterparty_of(doc)? {
        Some(id) => Some(ctx.catalog_item_of(Counterparty::CODE, &id)?),
        None => None,
    };
    // The supplier registers an adjustment of a tax invoice that was not given to the buyer (a
    // reason type: 02, 11, 15 …; п. 192.1 абз. 6 ПКУ, Порядок № 1307 п. 26 абз. 3).
    if buyer_registers(ctx, doc)? {
        // saturate: a missing counterparty gets an empty name
        let cp_name = cp.as_ref().map(|c| c.name.clone()).unwrap_or_default();
        return Ok(Verdict::new(
            Submitted::AwaitingBuyer,
            format!("РК на зменшення надіслано покупцю «{cp_name}» для реєстрації в ЄРПН"),
        ));
    }
    // A tax invoice of the recipient of a nonresident's services (and an adjustment of it) gives
    // the same amount of tax credit when registered: it is in both ΣНаклОтр and ΣНаклВид and does
    // not use the limit (п. 200¹.3 ПКУ).
    let reverse_charge = crate::invoices::documents::is_reverse_charge(doc)?
        || crate::invoices::documents::adjusts_reverse_charge(ctx, doc)?;
    if !is_decrease(doc)? && !reverse_charge {
        let vat = sum_of(doc, InvoiceTotals::F.vat)?;
        // Already declared: ΣПеревищ holds its VAT, so registering it is neutral.
        let cal = engine::calendar::NormCalendar::load(ctx)?;
        let neutral = if sea::counted_in_excess(ctx, &cal, doc, on)? {
            vat
        } else {
            Amount::ZERO
        };
        // ΣНакл without ΣОвердрафт first: when the VAT fits it, it fits ΣНакл (ΣОвердрафт is
        // not negative) and the returns of the history behind ΣОвердрафт are not computed
        let fits = |limit: Amount| !vat.is_positive() || limit + neutral >= vat;
        let limit = if fits(sea::balance_before_overdraft(ctx, &doc.org, on)?) {
            None
        } else {
            Some(sea::balance(ctx, &doc.org, on)?.balance + neutral)
        };
        if let Some(limit) = limit.filter(|l| !fits(*l - neutral)) {
            let shortage = vat - limit;
            return Ok(Verdict {
                status: Submitted::Rejected,
                reason: format!(
                    "Недостатня сума ліміту реєстрації в СЕА ПДВ: ΣНакл {} на {}, ПДВ документа {}, не вистачає {}. Поповніть електронний рахунок ПДВ і подайте документ повторно",
                    money(limit),
                    ua_date(on),
                    money(vat),
                    money(shortage)
                ),
                sea_shortage: Some(shortage),
            });
        }
    }
    let risky = match cp.as_ref() {
        Some(c) => c.data.read(CounterpartyData::F.risky)? == Some(true),
        None => false,
    };
    if let Some(cp) = cp.as_ref().filter(|_| risky) {
        return Ok(Verdict::new(
            Submitted::Suspended,
            format!(
                "Реєстрацію зупинено: контрагент «{}» має ознаку ризиковості (Порядок КМУ № 1165). Подайте пояснення та документи",
                cp.name
            ),
        ));
    }
    let sim = super::demo_model::simulator_model();
    let (avg, count) = history_average(ctx, &doc.org, doc.date, sim.months, &AnyDocRef(doc.id))?;
    let total = sum_of(doc, InvoiceTotals::F.total)?;
    let threshold = avg.mul_dec(sim.ratio.fraction());
    if count > 0 && total > threshold {
        let table = data_table::load(ctx, &doc.org)?;
        let mut uncovered: Vec<String> = Vec::new();
        for r in doc.rows(ROWS) {
            // saturate: a row without УКТ ЗЕД has none
            let code = r.read(InvoiceRow::F.uktzed)?.unwrap_or_default();
            let code = code.trim();
            if !table.covers(code) {
                uncovered.push(code.to_string());
            }
        }
        uncovered.sort();
        uncovered.dedup();
        if !uncovered.is_empty() {
            return Ok(Verdict::new(
                Submitted::Suspended,
                format!(
                    "Реєстрацію зупинено: сума {} перевищує {} × середню суму зареєстрованих ПН за {} попередні місяці ({}), а коди {} відсутні в таблиці даних платника. Подайте пояснення або оновіть таблицю даних",
                    money(total),
                    sim.ratio.fraction().normalize(),
                    sim.months,
                    money(avg),
                    uncovered.join(", ")
                ),
            ));
        }
    }
    Ok(Verdict::new(
        Submitted::Registered,
        "Зареєстровано в ЄРПН".to_string(),
    ))
}

/// The registration date `on` of `doc` must be in an open period if the registration books entries
/// on that date (see [`book_registration`]). The error says why the registration touches the closed
/// month and what to do. The lock message alone («Документи з датою … змінювати не можна») does not
/// say that the document itself is unchanged but its registration books the tax credit (a tax
/// invoice of type 14: Dt 641 Ct 644 on the registration date, п. 198.6 ПКУ) or the decrease of the
/// liabilities (a decreasing adjustment: Dt 641 Ct 643, пп. 192.1.1 ПКУ, the last paragraph).
fn registration_period_open(ctx: &ReadCtx<'_>, doc: &Document, on: NaiveDate) -> Result<()> {
    let Err(e) = ctx.check_period_open(&doc.org, on) else {
        return Ok(());
    };
    let Error::PeriodLocked { lock_date, .. } = &e else {
        return Err(e);
    };
    let lock = *lock_date;
    let what = if is_decrease(doc)? {
        "Реєстрація розрахунку коригування на зменшення зменшує податкові зобов'язання проводкою Дт 641 Кт 643 датою реєстрації (пп. 192.1.1 ПКУ)"
    } else {
        "Реєстрація ПН типу 14 проводить податковий кредит (Дт 641 Кт 644) датою реєстрації (п. 198.6 ПКУ)"
    };
    let after = if is_decrease(doc)? {
        "зменшення податкових зобов'язань увійде в декларацію місяця реєстрації"
    } else {
        "ПН, зареєстрована в строк, однаково дає податковий кредит у декларації за місяць її складання (п. 198.2 ПКУ), а проводку буде датовано днем реєстрації"
    };
    Err(e.with_lock_hint(format!(
        "{what}, тож дата реєстрації має бути у відкритому періоді. Щоб зареєструвати документ датою {}, відкрийте цей місяць («Закриття місяця» → «Відкрити місяць»), зареєструйте документ і закрийте місяць повторно. Або вкажіть дату реєстрації після {}: {after}",
        ua_date(on),
        ua_date(lock)
    )))
}

/// Books the entries that arise on the registration date: a registered decreasing adjustment
/// reduces the liabilities (Dt 641 Ct 643, пп. 192.1.1 ПКУ, the last paragraph); a registered tax invoice of the
/// recipient of a nonresident's services gives the tax credit (Dt 641 Ct 644, Dt 644 Ct 643,
/// п. 198.1 «в», п. 198.6, п. 208.2 ПКУ). The primary movements of the posted document are
/// recomputed with its ЄРПН state, the same way a repost computes them. Fails when the
/// registration date is in a closed period.
fn book_registration(ctx: &mut WriteCtx<'_>, doc: &Document, rec: &Submission) -> Result<()> {
    let books = is_decrease(doc)? || docs::is_reverse_charge(doc)?;
    if !books || rec.status != Submitted::Registered || !doc.is_posted() {
        return Ok(());
    }
    if let Some(on) = rec.registered_at {
        registration_period_open(&ctx.read(), doc, on)?;
    }
    // Rebuilds the posting of the registered type with the ЄРПН state: the same set a repost of the
    // document would write.
    ctx.repost_primary(&doc.id)
}

fn next_reg_number(ctx: &mut WriteCtx<'_>) -> Result<String> {
    let n = ctx.next_counter("vat_erpn_reg_number")?;
    Ok(format!("9{n:09}"))
}

fn result_of(
    ctx: &dyn engine::InteractiveReads,
    doc: &Document,
    rec: &Submission,
    sea_shortage: Option<Amount>,
    warnings: Notices,
) -> Result<SubmitResult> {
    let rules = rules_of(ctx, doc)?;
    let on = match rec.status {
        Submitted::Rejected => rec.submitted_at.max(ctx.today()),
        Submitted::Registered | Submitted::Suspended | Submitted::AwaitingBuyer => rec.submitted_at,
    };
    let (days_late, penalty) = penalty_on(ctx, &rules, doc, on)?;
    Ok(SubmitResult {
        doc_id: doc.id,
        status: rec.status.status(),
        status_label: rec.status.label().to_string(),
        reason: if rec.reason.is_empty() {
            None
        } else {
            Some(rec.reason.clone())
        },
        deadline: deadline_of(ctx, &rules, doc, Some(rec), rec.submitted_at)?,
        days_late,
        penalty,
        reg_number: rec.reg_number.clone(),
        registered_at: rec.registered_at,
        sea_shortage,
        warnings,
    })
}

engine::receipt! {
    /// What a ЄРПН action wrote (the record of the document's state) and what the call computed
    /// while holding the writer: the warnings (the late registration with its penalty, the СЕА ПДВ
    /// limit after it) and, for a rejection, the missing СЕА ПДВ limit (a scan of the VAT account
    /// that [`answer`] does not repeat). [`answer`] reads the rest of [`SubmitResult`] after the
    /// commit.
    pub struct Registration {
        pub doc_id: Id,
        pub warnings: engine::usecase::Notices,
        pub sea_shortage: Option<Amount>,
    }
}

impl Registration {
    fn of(doc: &Document, warnings: Vec<Notice>) -> Registration {
        Registration {
            doc_id: doc.id,
            sea_shortage: None,
            warnings: warnings.into_iter().collect(),
        }
    }
}

/// Builds the response of a ЄРПН action from its receipt: the document's record as the database
/// holds it now, its deadline and penalty, and the call's warnings.
pub fn answer(ctx: &dyn engine::InteractiveReads, done: &Registration) -> Result<SubmitResult> {
    let doc = ctx.document(&done.doc_id)?;
    let rec = erpn::submission(ctx, &doc.id)?
        .ok_or_else(|| Error::internal(format!("немає стану в ЄРПН документа {}", doc.id)))?;
    let warnings = done.warnings.notices().clone();
    result_of(ctx, &doc, &rec, done.sea_shortage, warnings)
}

/// Whether the issued documents of the organization are registered in ЄРПН outside the
/// program (M.E.Doc) by the accounting policy on the date of `doc` (`vat.erpnExternal`).
pub fn external(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<bool> {
    Ok(
        crate::model::policy::VatPolicy::load(ctx, &doc.org, doc.date)?.erpn_mode()
            == crate::model::policy::ErpnMode::External,
    )
}

/// The refusal of a simulator action in the external mode: the register is M.E.Doc's.
fn refuse_external(ctx: &ReadCtx<'_>, doc: &Document, what: &str) -> Result<()> {
    if external(ctx, doc)? {
        return Err(Error::business(format!(
            "За обліковою політикою ПН і РК реєструють у ЄРПН через M.E.Doc (прапорець «ПН і РК реєструють через M.E.Doc»): {what} у програмі не виконується. Вивантажте XML для M.E.Doc, а реєстраційний номер і дату з квитанції введіть у «ПДВ» → «Реєстр ПН» дією «Стан у ЄРПН (M.E.Doc)»"
        )));
    }
    Ok(())
}

/// What the accountant records from M.E.Doc (`vat.erpn.record`).
#[derive(Debug, Clone)]
pub struct Recorded {
    pub status: Submitted,
    pub reg_number: Option<String>,
    pub on: NaiveDate,
    pub reason: Option<String>,
}

/// `vat.erpn.record`: records the ЄРПН state of an issued document as M.E.Doc shows it (registered
/// with the real registration number and date from the receipt, suspended or not accepted), in the
/// external mode of the policy (`vat.erpnExternal = true`). Nothing is judged here, because the
/// register belongs to the DPS. The registration date drives everything that depends on it: the
/// deadline and the penalty (п. 201.10, ст. 120-1 ПКУ; counted from the submission date, which is
/// the registration date for a document registered immediately and the date of the first submission
/// for one registered after a suspension), and the entries booked on the registration date (a
/// decreasing adjustment, п. 192.1.1 абз. 4 ПКУ; a tax invoice of type 14, п. 198.6). A recorded
/// state can be corrected by recording it again.
pub fn record(ctx: &mut WriteCtx<'_>, doc_id: &Id, r: &Recorded) -> Result<Registration> {
    let doc = load_issued(ctx, doc_id)?;
    let label = doc_label(&doc);
    if !external(&ctx.read(), &doc)? {
        return Err(Error::business(format!(
            "Реєстраційні дані з M.E.Doc вводять, коли за обліковою політикою ПН і РК реєструють через M.E.Doc (прапорець «ПН і РК реєструють через M.E.Doc»). Зараз діє навчальний симулятор: надішліть {} {} у ЄРПН дією «Надіслати в ЄРПН» («ПДВ» → «Реєстр ПН», F7)",
            label.to_lowercase(),
            doc.number
        )));
    }
    if doc.deletion_mark || !doc.is_posted() {
        return Err(Error::business(format!(
            "{label} {}: реєстраційні дані вводять лише для проведеного документа",
            doc.number
        )));
    }
    let mut errors = Vec::new();
    if r.on < doc.date {
        errors.push(FieldError::new(
            "date",
            format!(
                "Дата {} раніша за дату документа {}",
                ua_date(r.on),
                ua_date(doc.date)
            ),
        ));
    }
    let (last_day, max_days) = final_registration_day(ctx, &doc)?;
    if let Some(max_days) = max_days
        && r.status == Submitted::Registered
        && r.on > last_day
    {
        errors.push(FieldError::new(
            "date",
            format!(
                "Після {} ({max_days} днів з дати складання, п. 192.1, 201.10 ПКУ) документ у ЄРПН не реєструється: перевірте дату квитанції",
                ua_date(last_day)
            ),
        ));
    }
    // saturate: a record without the registration number has none
    let number = r.reg_number.as_deref().map(str::trim).unwrap_or_default();
    if r.status == Submitted::Registered {
        if number.is_empty() {
            errors.push(FieldError::new(
                "regNumber",
                "Вкажіть реєстраційний номер документа в ЄРПН з квитанції",
            ));
        } else if !number.bytes().all(|b| b.is_ascii_digit()) {
            errors.push(FieldError::new(
                "regNumber",
                "Реєстраційний номер у ЄРПН складається лише з цифр",
            ));
        }
    }
    Error::check(errors)?;
    if r.status == Submitted::Registered && (is_decrease(&doc)? || docs::is_reverse_charge(&doc)?) {
        registration_period_open(&ctx.read(), &doc, r.on)?;
    }
    let prior = erpn::submission(ctx, &doc.id)?;
    // A document registered after a suspension: the timeliness is judged by the first submission
    // (as `explain` of the simulator).
    let submitted_at = match &prior {
        Some(p) if p.status == Submitted::Suspended && r.status == Submitted::Registered => {
            p.submitted_at.min(r.on)
        }
        _ => r.on,
    };
    let reason = r
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| match r.status {
            Submitted::Registered => "Зареєстровано в ЄРПН (дані M.E.Doc)".to_string(),
            Submitted::Suspended => "Реєстрацію зупинено (дані M.E.Doc)".to_string(),
            // The input of `vat.erpn.record` accepts only REGISTERED, SUSPENDED and REJECTED.
            Submitted::Rejected | Submitted::AwaitingBuyer => {
                "Не прийнято до реєстрації (дані M.E.Doc)".to_string()
            }
        });
    let rec = Submission {
        doc_id: doc.id,
        status: r.status,
        reason,
        submitted_at,
        registered_at: (r.status == Submitted::Registered).then_some(r.on),
        reg_number: (r.status == Submitted::Registered).then(|| number.to_string()),
        explanation: None,
        snapshot: erpn::snapshot(&doc),
    };
    erpn::store(ctx, &doc.org, &rec, ErpnAction::Record.code())?;
    book_registration(ctx, &doc, &rec)?;
    let rules = rules_of(ctx, &doc)?;
    let mut warnings = Vec::new();
    if r.status == Submitted::Registered {
        let (days_late, penalty) = penalty_on(ctx, &rules, &doc, submitted_at)?;
        if !rules.supported() {
            warnings.push(Notice::new(
                VatRunNotice::RegistrationPenaltyTransitional,
                crate::domain::rules::TRANSITIONAL_NOTE,
            ));
        } else if rules.beyond_scale(doc.date, submitted_at) {
            warnings.push(Notice::new(
                VatRunNotice::RegistrationLate,
                format!(
                    "Порушено строк реєстрації ({}) на {days_late} дн. {}",
                    ua_date(rules.deadline(doc.date)),
                    crate::domain::rules::SCALE_END_NOTE
                ),
            ));
        } else if days_late > 0 {
            let basis = penalty_basis_on(ctx, &rules, &doc, submitted_at)?;
            warnings.push(Notice::new(
                VatRunNotice::RegistrationLate,
                format!(
                    "Порушено строк реєстрації ({}) на {days_late} дн.: штраф {}{}",
                    ua_date(rules.deadline(doc.date)),
                    money(penalty),
                    penalty_cited(basis.as_deref())
                ),
            ));
        }
        if let Some(w) = unregistered_basis(ctx, &doc, r.on)? {
            warnings.push(Notice::new(VatRunNotice::AdjustmentInvoiceUnregistered, w));
        }
        // ЄРПН registered it, so the limit of СЕА ПДВ was enough (п. 200¹.3 ПКУ): a shortfall
        // in the books means the movements of the VAT account are not all entered
        let reverse_charge =
            docs::is_reverse_charge(&doc)? || docs::adjusts_reverse_charge(ctx, &doc)?;
        if !is_decrease(&doc)? && !reverse_charge {
            let vat = sum_of(&doc, InvoiceTotals::F.vat)?;
            let limit = sea::balance(ctx, &doc.org, r.on)?.balance;
            if vat.is_positive() && limit.is_negative() {
                warnings.push(Notice::new(VatRunNotice::SeaLimitNegative, format!(
                    "За даними програми ΣНакл на {} після реєстрації — {}: внесіть поповнення електронного рахунку ПДВ і залишок ΣНакл, щоб ліміт реєстрації в програмі збігався з Електронним кабінетом (п. 200¹.3 ПКУ)",
                    ua_date(r.on),
                    money(limit)
                )));
            }
        }
    }
    Ok(Registration::of(&doc, warnings))
}

/// `vat.erpn.submit`: sends a posted tax invoice or adjustment to the (simulated) ERPN.
pub fn submit(ctx: &mut WriteCtx<'_>, doc_id: &Id, on: Option<NaiveDate>) -> Result<Registration> {
    let doc = load_issued(ctx, doc_id)?;
    let label = doc_label(&doc);
    refuse_external(ctx, &doc, "надсилання в навчальний симулятор ЄРПН")?;
    if doc.deletion_mark {
        return Err(Error::business(format!(
            "{label} {}: документ позначено на вилучення, реєструвати його не можна",
            doc.number
        )));
    }
    if !doc.is_posted() {
        return Err(Error::business(format!(
            "{label} {}: перед реєстрацією в ЄРПН проведіть документ",
            doc.number
        )));
    }
    if let Some(rec) = erpn::submission(ctx, &doc.id)? {
        let msg = match rec.status {
            Submitted::Registered => Some(format!(
                "{label} {}: документ уже зареєстровано в ЄРПН (№ {})",
                doc.number,
                // saturate: a record without the registration number names none
                rec.reg_number.unwrap_or_default()
            )),
            Submitted::Suspended => Some(format!(
                "Реєстрацію документа {} зупинено: подайте пояснення (vat.erpn.explain)",
                doc.number
            )),
            Submitted::AwaitingBuyer => Some(format!(
                "Документ {} очікує реєстрації покупцем",
                doc.number
            )),
            Submitted::Rejected => None,
        };
        if let Some(m) = msg {
            return Err(Error::business(m));
        }
    }
    // An adjustment names the tax invoice it adjusts (Порядок № 1307 п. 21; HPODNUM, HPODFILL). An
    // adjustment of a tax invoice of the previous program is not registered until the accountant
    // gives that invoice's number and date.
    if doc.doc_type == TAX_ADJUSTMENT
        && crate::invoices::documents::tax_adjustment::adjusted(&ctx.read(), &doc)?.is_none()
    {
        return Err(Error::field(
            TaxAdjustmentHeader::F.previous_invoice_number.name(),
            format!(
                "Розрахунок коригування {} не називає податкової накладної, що коригується: впишіть номер і дату ПН попередньої програми та графи її рядка зі знаком «−» (п. 21, 23 Порядку № 1307) — без них ЄРПН розрахунок не прийме",
                doc.number
            ),
        ));
    }
    let on = on.unwrap_or_else(|| ctx.today());
    if on < doc.date {
        return Err(Error::field(
            "date",
            format!(
                "Дата подання {} раніша за дату документа {}",
                ua_date(on),
                ua_date(doc.date)
            ),
        ));
    }
    let verdict = evaluate(ctx, &doc, on)?;
    let status = verdict.status;
    if status == Submitted::Registered && is_decrease(&doc)? {
        registration_period_open(&ctx.read(), &doc, on)?;
    }
    let (reg_number, registered_at) = if status == Submitted::Registered {
        (Some(next_reg_number(ctx)?), Some(on))
    } else {
        (None, None)
    };
    let rec = Submission {
        doc_id: doc.id,
        status,
        reason: verdict.reason,
        submitted_at: on,
        registered_at,
        reg_number,
        explanation: None,
        snapshot: erpn::snapshot(&doc),
    };
    erpn::store(ctx, &doc.org, &rec, ErpnAction::Submit.code())?;
    book_registration(ctx, &doc, &rec)?;
    let mut warnings = Vec::new();
    let rules = rules_of(ctx, &doc)?;
    let (days_late, penalty) = penalty_on(ctx, &rules, &doc, on)?;
    if !rules.supported() {
        warnings.push(Notice::new(
            VatRunNotice::RegistrationPenaltyTransitional,
            crate::domain::rules::TRANSITIONAL_NOTE,
        ));
    } else if status != Submitted::Rejected && rules.beyond_scale(doc.date, on) {
        warnings.push(Notice::new(
            VatRunNotice::RegistrationLate,
            format!(
                "Порушено строк реєстрації ({}) на {days_late} дн. {}",
                ua_date(rules.deadline(doc.date)),
                crate::domain::rules::SCALE_END_NOTE
            ),
        ));
    } else if days_late > 0 && status != Submitted::Rejected {
        let basis = penalty_basis_on(ctx, &rules, &doc, on)?;
        warnings.push(Notice::new(
            VatRunNotice::RegistrationLate,
            format!(
                "Порушено строк реєстрації ({}) на {days_late} дн.: штраф {}{}",
                ua_date(rules.deadline(doc.date)),
                money(penalty),
                penalty_cited(basis.as_deref())
            ),
        ));
    }
    Ok(Registration {
        sea_shortage: verdict.sea_shortage,
        ..Registration::of(&doc, warnings)
    })
}

/// `vat.erpn.explain`: explanation of a suspended document → registered by the commission. The
/// timeliness is judged by the original submission date.
pub fn explain(
    ctx: &mut WriteCtx<'_>,
    doc_id: &Id,
    text: &str,
    on: Option<NaiveDate>,
) -> Result<Registration> {
    let doc = load_issued(ctx, doc_id)?;
    refuse_external(ctx, &doc, "пояснення в навчальному симуляторі ЄРПН")?;
    let mut rec = match erpn::submission(ctx, &doc.id)? {
        Some(r) if r.status == Submitted::Suspended => r,
        _ => {
            return Err(Error::business(format!(
                "Пояснення подається лише до документа, реєстрацію якого зупинено. Стан документа {}: {}",
                doc.number,
                erpn::status_of(ctx, &doc.id)?.label().to_lowercase()
            )));
        }
    };
    let text = text.trim();
    if text.chars().count() < 10 {
        return Err(Error::field(
            "text",
            "Пояснення має містити щонайменше 10 символів: опишіть операцію та додані документи",
        ));
    }
    let on = on.unwrap_or_else(|| ctx.today()).max(rec.submitted_at);
    if is_decrease(&doc)? {
        registration_period_open(&ctx.read(), &doc, on)?;
    }
    rec.status = Submitted::Registered;
    rec.reason = "Зареєстровано за рішенням комісії після розгляду пояснень".to_string();
    rec.explanation = Some(text.to_string());
    rec.registered_at = Some(on);
    rec.reg_number = Some(next_reg_number(ctx)?);
    erpn::store(ctx, &doc.org, &rec, ErpnAction::Explain.code())?;
    book_registration(ctx, &doc, &rec)?;
    Ok(Registration::of(&doc, Vec::new()))
}

/// `vat.erpn.registerByBuyer`: simulated registration of a decreasing adjustment by the buyer. The
/// liabilities are reduced on the registration date (entry Dt 641 Ct 643 of that date).
pub fn buyer_register(
    ctx: &mut WriteCtx<'_>,
    doc_id: &Id,
    on: Option<NaiveDate>,
) -> Result<Registration> {
    let doc = load_issued(ctx, doc_id)?;
    refuse_external(
        ctx,
        &doc,
        "реєстрація покупцем у навчальному симуляторі ЄРПН",
    )?;
    let mut rec = match erpn::submission(ctx, &doc.id)? {
        Some(r) if r.status == Submitted::AwaitingBuyer => r,
        _ => {
            return Err(Error::business(format!(
                "Документ {} не очікує реєстрації покупцем",
                doc.number
            )));
        }
    };
    let on = on.unwrap_or_else(|| ctx.today()).max(rec.submitted_at);
    registration_period_open(&ctx.read(), &doc, on)?;
    rec.status = Submitted::Registered;
    rec.reason = "Зареєстровано покупцем".to_string();
    rec.registered_at = Some(on);
    rec.reg_number = Some(next_reg_number(ctx)?);
    erpn::store(ctx, &doc.org, &rec, ErpnAction::BuyerRegister.code())?;
    book_registration(ctx, &doc, &rec)?;
    Ok(Registration::of(&doc, Vec::new()))
}

/// One line of `vat.erpnStatus.list` / `vat.deadline.list`.
#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "VatErpnStatusLine")]
pub struct StatusLine {
    pub doc_id: Id,
    #[serde(rename = "type")]
    pub doc_type: String,
    pub type_label: String,
    /// Kind of an adjustment (absent for a tax invoice).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<AdjustmentKind>,
    pub number: String,
    pub date: NaiveDate,
    pub posted: bool,
    pub counterparty: Option<Id>,
    #[serde(rename = "counterparty$")]
    pub counterparty_repr: String,
    pub total: Amount,
    pub vat: Amount,
    /// `total` signed by the change of the liabilities, as the list totals add it up
    /// ([`PeriodTotals`]): «+» for a tax invoice and an increasing adjustment, «−» for a decreasing
    /// one, the sign of its rows for a change of the nomenclature, and 0 for a correction that does
    /// not change the amount (п. 192.1 ПКУ; `tax_adjustment::signed_change`).
    pub signed_total: Amount,
    /// `vat` with the same sign.
    pub signed_vat: Amount,
    pub status: ErpnStatus,
    pub status_label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub deadline: NaiveDate,
    /// A decreasing adjustment that the buyer registers (п. 192.1 абз. 5 ПКУ): its deadline runs
    /// from when the buyer receives it, and it carries no supplier penalty.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub buyer_registers: bool,
    /// Days left until the deadline (negative = overdue); `None` once registered.
    pub days_left: Option<i64>,
    pub days_late: i64,
    /// Penalty for a registered document, or a forecast as of today for a pending one.
    pub penalty: Amount,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reg_number: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub registered_at: Option<NaiveDate>,
    /// The document is registered in ЄРПН through M.E.Doc (`vat.erpnExternal = true`): the
    /// registration number and date are entered by `vat.erpn.record`, the simulator actions are
    /// not offered.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub external: bool,
    /// The norm of the deadline (the article of the version it is read from), for the texts of
    /// the panel «Потребує уваги»; not a column of the list.
    #[serde(skip)]
    #[schemars(skip)]
    pub deadline_basis: Option<String>,
    /// The legal paragraph of the penalty ([`penalty_basis_on`]), or `None` if there is no penalty.
    #[serde(skip)]
    #[schemars(skip)]
    pub penalty_basis: Option<String>,
}

/// The recipient of an issued document that has no counterparty, named as on its form: the payer
/// itself for the tax invoices of п. 198.5 / 199.1 ПКУ and of the other [`reasons::own_recipient`]
/// types (п. 11, 12 Порядку № 1307) and for their adjustments; «Неплатник» for the consolidated
/// invoice to non-payers. So the registry column «Контрагент» is not empty for a consolidated
/// invoice and its adjustment.
fn recipient_without_counterparty(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<String> {
    let reason = if doc.doc_type == TAX_INVOICE {
        reason_of(doc)?
    } else {
        match adjusted_id(doc)? {
            Some(id) => match ctx.document_opt(&id)? {
                Some(ti) => reason_of(&ti)?,
                None => None,
            },
            None => None,
        }
    };
    if reason.is_some_and(ReasonType::own_recipient) {
        return Ok(crate::invoices::regforms::own_party(ctx, &doc.org)?.name);
    }
    if reason == Some(ReasonType::NonPayer) {
        return Ok(crate::invoices::print::common::NON_PAYER.to_string());
    }
    Ok(String::new())
}

/// Status line of an issued document as of `today`.
pub fn status_line(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    today: NaiveDate,
) -> Result<StatusLine> {
    let rules = rules_of(ctx, doc)?;
    let rec = erpn::submission_in(ctx, &doc.org, engine::typed::AnyDocRef(doc.id))?;
    let status = rec
        .as_ref()
        .map(|r| r.status.status())
        // saturate: a document never submitted has no record: «не подано»
        .unwrap_or(ErpnStatus::NotSubmitted);
    let deadline = deadline_of(ctx, &rules, doc, rec.as_ref(), today)?;
    let penalty_date = match (&rec, status) {
        (Some(r), ErpnStatus::Registered | ErpnStatus::Suspended | ErpnStatus::AwaitingBuyer) => {
            r.submitted_at
        }
        _ => today,
    };
    let (days_late, penalty) = penalty_on(ctx, &rules, doc, penalty_date)?;
    let penalty_basis = penalty_basis_on(ctx, &rules, doc, penalty_date)?;
    let buyer_registers = !supplier_registers(ctx, doc)?;
    let cp = counterparty_of(doc)?;
    let (signed_vat, signed_total) = signed_amounts(doc)?;
    Ok(StatusLine {
        doc_id: doc.id,
        doc_type: doc.doc_type.clone(),
        type_label: doc_label(doc).to_string(),
        kind: if doc.doc_type == TAX_ADJUSTMENT {
            // A blank kind is a decrease, as in the form's default.
            Some(match doc.header.read(TaxAdjustmentHeader::F.kind)? {
                Some(k) => k,
                None => AdjustmentKind::Decrease,
            })
        } else {
            None
        },
        number: doc.number.clone(),
        date: doc.date,
        posted: doc.is_posted(),
        counterparty: cp,
        counterparty_repr: match cp {
            Some(c) => ctx.repr(&c.to_string())?,
            None => recipient_without_counterparty(ctx, doc)?,
        },
        total: sum_of(doc, InvoiceTotals::F.total)?,
        vat: sum_of(doc, InvoiceTotals::F.vat)?,
        signed_total,
        signed_vat,
        status,
        status_label: status.label().to_string(),
        reason: rec
            .as_ref()
            .map(|r| r.reason.clone())
            .filter(|r| !r.is_empty()),
        deadline,
        buyer_registers,
        days_left: if status == ErpnStatus::Registered {
            None
        } else {
            Some((deadline - today).num_days())
        },
        days_late,
        penalty,
        reg_number: rec.as_ref().and_then(|r| r.reg_number.clone()),
        registered_at: rec.as_ref().and_then(|r| r.registered_at),
        external: external(ctx, doc)?,
        deadline_basis: rules
            .deadline_basis(doc.date, buyer_registers)
            .map(str::to_string),
        penalty_basis,
    })
}

/// Totals of the tax invoices and adjustments in a list of the registry or of the deadlines
/// (`vat.erpnStatusTotals.get`, `vat.deadlineTotals.get`). The client only shows them: it neither
/// adds up the lines nor gives an adjustment its sign.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "VatErpnTotals")]
pub struct PeriodTotals {
    /// The number of documents in the list.
    pub count: usize,
    /// The amount with VAT: tax invoices and increasing adjustments count with «+», decreasing ones
    /// with «−», a change of the nomenclature by the sign of its rows, and a correction that does
    /// not change the amount as zero (п. 192.1 ПКУ; [`docs::tax_adjustment::signed_change`]).
    pub total: Amount,
    /// The VAT, with the same signs.
    pub vat: Amount,
    /// Σ `penalty` of the lines: the penalties for a late registration, charged or a forecast as
    /// of today ([`StatusLine::penalty`]).
    pub penalties: Amount,
}

/// [`PeriodTotals`] of the documents `documents` as their lines ([`status_line`]) show them on
/// `today`.
pub fn period_totals(
    ctx: &dyn engine::BoundedReads,
    documents: &[Document],
    today: NaiveDate,
) -> Result<PeriodTotals> {
    let lines = documents
        .iter()
        .map(|doc| status_line(ctx, doc, today))
        .collect::<Result<Vec<_>>>()?;
    Ok(PeriodTotals::of_lines(&lines))
}

impl PeriodTotals {
    /// Adds up the lines of a list (the [`status_line`] of each of its documents).
    pub fn of_lines(lines: &[StatusLine]) -> PeriodTotals {
        let mut out = PeriodTotals {
            count: lines.len(),
            total: Amount::ZERO,
            vat: Amount::ZERO,
            penalties: Amount::ZERO,
        };
        for line in lines {
            out.total += line.signed_total;
            out.vat += line.signed_vat;
            out.penalties += line.penalty;
        }
        out
    }
}

/// A document's `(vat, total)` signed by the change of the liabilities
/// ([`StatusLine::signed_total`]); also used for the documents of `vat.taxInvoice.generate`.
pub(crate) fn signed_amounts(doc: &Document) -> Result<(Amount, Amount)> {
    if doc.doc_type == TAX_ADJUSTMENT {
        let (vat, _, total) = docs::tax_adjustment::signed_change(doc)?;
        Ok((vat, total))
    } else {
        Ok((
            sum_of(doc, InvoiceTotals::F.vat)?,
            sum_of(doc, InvoiceTotals::F.total)?,
        ))
    }
}

/// Issued documents (tax invoices and adjustments, not marked for deletion) dated in a range,
/// in date order.
pub fn issued_documents(
    ctx: &dyn PostingReads,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<Document>> {
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![TAX_INVOICE.into(), TAX_ADJUSTMENT.into()]),
        from: Some(from),
        to: Some(to),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    Ok(docs)
}
