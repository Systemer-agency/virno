//! The supplier's penalty for a late registration of a tax invoice or an adjustment in ЄРПН (ПКУ
//! ст. 120-1, п. 90 підрозд. 2 розд. XX): what it is computed on, its forecast and its wording. The
//! rates and the deadlines are those of [`DeadlineRules`].

use chrono::NaiveDate;
use engine::notice::Notice;
use engine::prelude::*;
use kernel::Percent;

use super::simulator::{
    StatusLine, adjusted_id, buyer_registers, consolidated_of, of_198_5, reason_of, sum_of,
};
use crate::domain::rules::{DeadlineRules, MinBasePenalty, PenaltyBase, citation};
use crate::invoices::documents::rows::InvoiceTotals;
use crate::invoices::documents::{TAX_ADJUSTMENT, TAX_INVOICE};
use crate::model::codes::Consolidated;
use crate::model::norms::MIN_BASE_PENALTY;
use crate::model::rates::{money, ua_date};
use crate::rules::VatRunNotice;

/// The supplier's penalty for a registration (or a forecast) on one day ([`late_penalty`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LatePenalty {
    pub days_late: i64,
    pub amount: Amount,
    /// The legal paragraph: the article of the version of the scale (or of the penalty by volume)
    /// that `amount` is computed from. `None` means no penalty.
    pub basis: Option<String>,
    /// The other penalty that the tax authority may apply.
    pub by_scale: Option<ScaleRisk>,
}

/// The penalty by the general scale from the VAT that the tax authority may apply to the consolidated
/// tax invoice on the excess of the base (or to its adjustment) instead of 2 % of the volume: п. 120-1.1
/// refers to «абзац одинадцятий» of п. 201.4, and Закон № 5064-IX made that invoice абзац тринадцятий.
#[derive(Debug, Clone, PartialEq)]
pub struct ScaleRisk {
    pub amount: Amount,
    /// The article of the scale.
    pub basis: String,
    /// The day the renumbering took effect: the start of the norm's version.
    pub since: NaiveDate,
}

/// The supplier's penalty for a registration (or a forecast) on `on`. A decreasing adjustment that
/// the buyer registers ([`buyer_registers`]) carries no supplier penalty (the buyer's own is
/// [`DeadlineRules::buyer_penalty`]). A decreasing adjustment that the supplier registers itself, for
/// a tax invoice not given to the buyer (п. 192.1 абз. 6 ПКУ: types 02, 11, …), is fined like any
/// other document: п. 120-1.1 абз. 1 ПКУ fines the payer «на якого відповідно до вимог статей 192 і
/// 201 цього Кодексу покладено обов'язок щодо такої реєстрації» for the late registration of
/// «податкової накладної та/або розрахунку коригування», and its closed list of exceptions has no
/// decreasing adjustment. Under martial law the deadline of п. 89 and the scale of п. 90 підрозд. 2
/// розд. XX apply (2 % of the VAT of the adjustment, in absolute value, for up to 15 days).
pub fn late_penalty(
    ctx: &dyn engine::BoundedReads,
    rules: &DeadlineRules,
    doc: &Document,
    on: NaiveDate,
) -> Result<LatePenalty> {
    if buyer_registers(ctx, doc)? {
        return Ok(LatePenalty::default());
    }
    let t = InvoiceTotals::F;
    let vat = sum_of(doc, t.vat)?;
    let base = sum_of(doc, t.amount)?;
    let PenaltyRule { by, min_base } = penalty_rule(ctx, doc)?;
    let mut out = LatePenalty {
        days_late: rules.days_late(doc.date, on),
        amount: rules.penalty(doc.date, on, vat, base, by),
        basis: rules
            .penalty_basis(doc.date, on, vat, by)
            .map(str::to_string),
        by_scale: None,
    };
    // The violation is committed when the deadline expires, so the reservation goes by the norm of
    // that day, not of the day the document is drawn up.
    if !min_base || vat.is_zero() || by != PenaltyBase::Volume || out.basis.is_none() {
        return Ok(out);
    }
    let Some((MinBasePenalty::VolumeDisputed, version)) =
        MIN_BASE_PENALTY.version(ctx, rules.deadline(doc.date))?
    else {
        return Ok(out);
    };
    if let Some(scale) = rules.penalty_basis(doc.date, on, vat, PenaltyBase::Vat) {
        out.basis = Some(citation(&version.legal_ref).to_string());
        out.by_scale = Some(ScaleRisk {
            amount: rules.penalty(doc.date, on, vat, base, PenaltyBase::Vat),
            basis: scale.to_string(),
            since: version.valid_from,
        });
    }
    Ok(out)
}

/// The warning on a document registered (or sent) late: the deadline, the delay and the penalty; for
/// a document with a [`ScaleRisk`], both penalties and why there are two.
pub(super) fn late_notice(rules: &DeadlineRules, doc: &Document, p: &LatePenalty) -> Notice {
    let head = format!(
        "Порушено строк реєстрації ({}) на {} дн.: штраф {}",
        ua_date(rules.deadline(doc.date)),
        p.days_late,
        money(p.amount)
    );
    let cited = match p.basis.as_deref() {
        Some(b) => format!(" ({b})"),
        None => String::new(),
    };
    let text = match (&p.by_scale, rules.zero_rate) {
        (Some(risk), Some((rate, cap))) => format!(
            "{head} — {} обсягу постачання, не більше {}{cited}. Увага: п. 120-1.1 досі посилається на «абзац одинадцятий» п. 201.4, а з {} {} — абзац тринадцятий. Якщо контролюючий орган застосує загальну шкалу від суми ПДВ ({}), штраф — {}.",
            Percent::from_fraction(rate).format_ua(),
            money(cap).replace(",00", ""),
            ua_date(risk.since),
            if doc.doc_type == TAX_ADJUSTMENT {
                "накладна, до якої складено розрахунок коригування,"
            } else {
                "ця накладна"
            },
            risk.basis,
            money(risk.amount)
        ),
        _ => format!("{head}{cited}"),
    };
    Notice::new(VatRunNotice::RegistrationLate, text)
}

/// «прогноз штрафу за <пункт> на сьогодні: <сума>» of a status line; with the second sum if the tax
/// authority may fine the document by the scale ([`StatusLine::penalty_by_scale`]).
pub fn penalty_forecast(line: &StatusLine) -> String {
    let of = match line.penalty_basis.as_deref() {
        Some(b) => format!(" за {b}"),
        None => String::new(),
    };
    format!(
        "прогноз штрафу{of} на сьогодні: {}{}",
        money(line.penalty),
        scale_note(line)
    )
}

/// «; за загальною шкалою від суми ПДВ (<пункт>) — <сума>» of a status line with a second penalty,
/// otherwise empty.
pub fn scale_note(line: &StatusLine) -> String {
    match (line.penalty_by_scale, line.scale_basis.as_deref()) {
        (Some(sum), Some(b)) => format!(
            "; якщо контролюючий орган застосує загальну шкалу від суми ПДВ ({b}) — {}",
            money(sum)
        ),
        _ => String::new(),
    }
}

/// What the penalty of a document is computed on ([`penalty_rule`]).
struct PenaltyRule {
    by: PenaltyBase,
    /// The consolidated tax invoice on the excess of the base over the actual price, or an
    /// adjustment of it.
    min_base: bool,
}

/// The base of the penalty for a late registration of a document (п. 120-1.1 абз. 7–12 ПКУ, Закон
/// № 466-IX):
/// - by volume (2 %, at most 1 020 грн): a tax invoice of п. 198.5 ПКУ for the operations of
///   пп. «а»–«г» (types 08 «не є об'єктом», 09 «звільнені», 13 «не у господарській діяльності», 04
///   «у межах балансу») or of ст. 199 ПКУ (consolidated, code 2);
/// - the consolidated tax invoice on the excess of the base over the actual price (code 3, type 15:
///   «податкової накладної, складеної відповідно до абзацу одинадцятого пункту 201.4») goes by the
///   version of `vat.late_penalty_min_base` on its date (by volume);
/// - an adjustment is treated as the tax invoice it adjusts, by the date of that tax invoice;
/// - any other document is fined by its VAT.
fn penalty_rule(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<PenaltyRule> {
    const BY_VAT: PenaltyRule = PenaltyRule {
        by: PenaltyBase::Vat,
        min_base: false,
    };
    let of = |ti: &Document| -> Result<PenaltyRule> {
        let consolidated = consolidated_of(ti)?;
        let min_base = consolidated == Some(Consolidated::MinBase);
        let by = if of_198_5(reason_of(ti)?) || consolidated == Some(Consolidated::PartialUse) {
            PenaltyBase::Volume
        } else if min_base {
            // The tax invoice is drawn up by the paragraph of п. 201.4 in force on its date,
            // and the same date applies to an adjustment («розрахунку коригування, складеного
            // до такої податкової накладної»). There is a version for every day from
            // 01.01.2011, so a date without one is a gap in the data, not a reason to use the
            // scale.
            match MIN_BASE_PENALTY.version(ctx, ti.date)? {
                Some((rule, _)) => rule.base(),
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
        };
        Ok(PenaltyRule { by, min_base })
    };
    if doc.doc_type == TAX_INVOICE {
        return of(doc);
    }
    match adjusted_id(doc)? {
        Some(id) => match ctx.document_opt(&id)? {
            Some(ti) => of(&ti),
            None => Ok(BY_VAT),
        },
        None => Ok(BY_VAT),
    }
}
