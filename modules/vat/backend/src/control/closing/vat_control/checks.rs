//! Checks of the step `vat.control` for the special events and the corrections of the return that
//! are not rules of the registry: the terms of incoming decreases, a filed month whose books
//! changed.

use crate::invoices::documents::incoming_tax_adjustment::IncomingTaxAdjustmentHeader;
use engine::prelude::*;
use engine::typed::TypedRow;

use crate::invoices::documents::INCOMING_ADJUSTMENT;
use crate::model::rates::{money, ua_date};
use crate::rules::notices::VatNotice;
use engine::notice::Notice;

/// The books of a filed month differ from its filed revision:
/// a clarifying calculation is needed (п. 50.1 ПКУ).
pub(super) fn filed_differs(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
) -> Result<Vec<Diagnostic>> {
    let filed = crate::vat_return::queries::filed::Filed::load(ctx, org, None)?;
    let Some(rev) = filed.latest(period) else {
        return Ok(Vec::new());
    };
    let m = crate::vat_return::queries::declaration::month(
        ctx,
        org,
        period,
        &filed,
        &crate::vat_return::queries::declaration::MonthInput::default(),
    )?;
    let lines = crate::vat_return::queries::declaration::lines_of(&m.figures, &m.totals);
    let diff = crate::vat_return::queries::declaration::diff_of(rev, &lines)?;
    if diff.is_empty() {
        return Ok(Vec::new());
    }
    // Shows the first [`SHOWN`] changed lines with the filed and the computed value, not only one,
    // so the accountant sees the scale of the difference.
    const SHOWN: usize = 6;
    let plain = crate::vat_return::documents::vat_correction::whole;
    let mut lines: Vec<String> = diff
        .iter()
        .take(SHOWN)
        .map(|d| {
            if d.vat_before == d.vat_after {
                format!(
                    "{} (обсяг): подано {}, за даними {}",
                    d.code,
                    plain(d.base_before),
                    plain(d.base_after)
                )
            } else {
                format!(
                    "{}: подано {}, за даними {}",
                    d.code,
                    plain(d.vat_before),
                    plain(d.vat_after)
                )
            }
        })
        .collect();
    if diff.len() > SHOWN {
        lines.push(format!("ще {} рядк.", diff.len().saturating_sub(SHOWN)));
    }
    Ok(vec![Diagnostic::from(
        Notice::new(
            VatNotice::FiledDiffers,
            format!(
                "Дані обліку за {} відрізняються від поданої декларації ({})",
                period.label_ua(),
                lines.join("; ")
            ),
        )
        .cause(format!(
            "Після подання {} змінено документи періоду або облікову політику, що діє в ньому",
            crate::model::rates::ua_date(rev.submission.d_fill)
        )),
    )])
}

/// Posted documents of a type of a period (not deleted).
fn posted_of(ctx: &ReadCtx<'_>, org: &Id, period: Period, doc_type: &str) -> Result<Vec<Document>> {
    if ctx.app().document_meta(doc_type).is_none() {
        return Ok(Vec::new());
    }
    ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![doc_type.into()]),
        from: Some(period.first_day()),
        to: Some(period.last_day()),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })
}

/// Formats the buyer's term and the norm of the version it is read from, for example « протягом 18
/// календарних днів з дня отримання (ПКУ п. 89 підрозд. 2 розд. XX абз. 4)» (under martial law
/// п. 89 абз. 4, 18 days, not п. 201.10). Returns nothing without a term.
fn buyer_term(days: Option<i64>, basis: Option<&str>) -> String {
    match (days, basis) {
        (Some(n), Some(b)) => format!(" протягом {n} календарних днів з дня отримання ({b})"),
        (Some(n), None) => format!(" протягом {n} календарних днів з дня отримання"),
        (None, _) => String::new(),
    }
}

/// Controls that are not rules: the terms of incoming decreases. The Z-reports, the special events,
/// the services of nonresidents and the payment of VAT from the СЕА account are rules of the
/// registry (`crate::control::rules`).
pub(super) fn control_diagnostics(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
) -> Result<Vec<Diagnostic>> {
    let mut out = Vec::new();
    // incoming decreases registered late
    for d in posted_of(ctx, org, period, INCOMING_ADJUSTMENT)? {
        if let Some(t) = crate::invoices::documents::incoming_deadline(ctx, &d)?
            && t.days_late > 0
        {
            out.push(
                Diagnostic::from(Notice::new(VatNotice::IncomingAdjustmentLate, format!(
                        "Вхідний РК № {} отримано {}, зареєстровано {}: строк реєстрації {} порушено на {} дн.",
                        d.header
                            .read(IncomingTaxAdjustmentHeader::F.supplier_number)?
                            // saturate: an adjustment without the supplier's number names none
                            .unwrap_or_default(),
                        ua_date(t.received),
                        ua_date(t.registered),
                        ua_date(t.deadline),
                        t.days_late
                    ),
                )
                .cause(format!(
                    "РК на зменшення реєструє отримувач (п. 192.1 абз. 5 ПКУ){}; {}: {}",
                    buyer_term(t.days, t.deadline_basis.as_deref()),
                    match t.penalty_basis.as_deref() {
                        Some(b) => format!("штраф за {b}"),
                        None => "штраф".to_string(),
                    },
                    money(t.penalty)
                ))
                .link(Link::Document { id: d.id })),
            );
        }
    }
    Ok(out)
}
