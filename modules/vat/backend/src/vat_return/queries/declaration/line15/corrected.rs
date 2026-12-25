//! The tax invoices a decrease of line 15 corrects: the rows of table 2.2 of Д1 (графи 3.1, 3.2).

use engine::prelude::*;

use super::{ReturnCredit, shares};

/// A part of the line 15 decrease, grouped by the tax invoices it corrects: a row of table 2.2 of
/// Д1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorrectedPart {
    /// The period in which the corrected tax invoices were drawn up: графа 3.1 «Податкові накладні,
    /// які коригуються: період складання» (the form of Д1, наказ № 400, makes no exception for line
    /// 15; ЗІР 101.24 № 43270). `None` if no registered tax invoice of the supplier is found (графа
    /// 3.1 is then left blank, unverified).
    pub invoice: Option<Period>,
    /// Whether the corrected tax invoices are for a purchase of non-current assets (графа 3.2).
    pub assets: bool,
    /// The share of the decrease, positive.
    pub base: Amount,
    pub vat: Amount,
}

/// The tax invoices that a contract's line 15 decrease corrects, grouped by the period they were
/// drawn up in and the non-current-assets flag (table 2.2 of Д1, графи 3.1 and 3.2).
///
/// Line 15 stands in for the supplier's adjustment that is not registered yet, so графа 3.1 names
/// the tax invoice that adjustment is drawn up to ([`shares`]): the invoice whose rows hold the
/// returned goods, each invoice only within what is left of it (Порядок № 1307 п. 21, 23). The
/// line's decrease (which may be less than the month's returns, see [`return_credit`]) is shared in
/// proportion to what the returns took from each invoice (unverified: the form gives no rule for
/// this). If no tax invoice is left, графа 3.1 stays blank (unverified: without a tax invoice there
/// is no credit for line 15 to reduce).
pub fn corrected_invoices(
    ctx: &ReadCtx<'_>,
    org: &Id,
    r: &ReturnCredit,
    through: Date,
) -> Result<Vec<CorrectedPart>> {
    let (line_base, line_vat) = r.line15();
    if !line_vat.is_positive() {
        return Ok(Vec::new());
    }
    // Maps (tax invoice period, non-current assets) to the share of the line's gross it takes.
    let mut weights: Vec<((Option<Period>, bool), Amount)> = Vec::new();
    // The parts compensated by the liabilities of п. 198.5 ПКУ are no line 15.
    for s in shares(ctx, org, r, through)?
        .into_iter()
        .filter(|s| !s.self_invoice)
    {
        match weights.iter_mut().find(|(k, _)| *k == s.key) {
            Some((_, g)) => *g += s.gross,
            None => weights.push((s.key, s.gross)),
        }
    }
    // The part line 14 shows is of the tax invoice its adjustment names (графа 3.3).
    for (id, base, vat) in &r.registered {
        let Some(key) = adjusted_key(ctx, id)? else {
            continue;
        };
        if let Some((_, g)) = weights.iter_mut().find(|(k, _)| *k == key) {
            *g = (*g - *base - *vat).max_of(Amount::ZERO);
        }
    }
    if weights.iter().all(|(_, g)| g.is_zero()) {
        return Ok(Vec::new());
    }
    // Splits the line's VAT by the same shares; the rounding remainder goes to the largest share.
    let mut by: Vec<Amount> = weights.iter().map(|(_, g)| *g).collect();
    if !r.registered.is_empty() {
        by = crate::domain::sign::allocate(line_base + line_vat, &by)?;
        for ((_, g), part) in weights.iter_mut().zip(&by) {
            *g = *part;
        }
    }
    let vats = crate::domain::sign::allocate(line_vat, &by)?;
    let mut out = Vec::new();
    for (((invoice, assets), gross), vat) in weights.into_iter().zip(vats) {
        if gross.is_zero() && vat.is_zero() {
            continue;
        }
        out.push(CorrectedPart {
            invoice,
            assets,
            base: gross - vat,
            vat,
        });
    }
    Ok(out)
}

/// The period of drawing up of the tax invoice the adjustment `id` corrects and its mark of
/// non-current assets (table 2.2 of Д1, графи 3.1 and 3.2); `None`: no tax invoice in the base.
fn adjusted_key(ctx: &dyn PostingReads, id: &Id) -> Result<Option<(Option<Period>, bool)>> {
    use crate::invoices::documents::incoming_tax_adjustment::IncomingTaxAdjustmentHeader;
    use crate::invoices::documents::incoming_tax_invoice::{acquires_assets, drawn_on};
    use engine::typed::TypedRow;
    let Some(doc) = ctx.document_opt(id)? else {
        return Ok(None);
    };
    let Some(link) = doc
        .header
        .read(IncomingTaxAdjustmentHeader::F.tax_invoice)?
    else {
        return Ok(None);
    };
    let Some(invoice) = ctx.document_opt(&link.id())? else {
        return Ok(None);
    };
    Ok(Some((
        Some(Period::of(drawn_on(&invoice)?)),
        acquires_assets(ctx, &invoice)?,
    )))
}
