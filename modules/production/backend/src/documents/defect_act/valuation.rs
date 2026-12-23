//! The valuation of a final shop defect posted without a planned cost: the level step of the
//! closing values it at the actual cost (Дт 24 Кт 23), and the print form and the report «Втрати
//! від браку» read the share of each act here.

use engine::prelude::*;
use engine::typed::FieldSet;
use kernel::Exact;

use super::{DEFECT_ACT, DefectActHeader, DefectKind, DefectSource};
use crate::domain::calc::allocate;
use engine::acc;

/// Whether a posted act is waiting for (or has got) the closing's valuation at the actual cost: a
/// final shop defect without its own debits to 24 (the product had no planned cost when the act was
/// posted).
pub(crate) fn valued_by_closing(ctx: &ReadCtx<'_>, act: &Document) -> Result<bool> {
    if act.status != DocStatus::Posted || act.doc_type != DEFECT_ACT {
        return Ok(false);
    }
    let h = DefectActHeader::read_draft(&act.header).strict()?;
    if h.defect_kind != Some(DefectKind::Final) || h.source.is_some_and(DefectSource::from_stock) {
        return Ok(false);
    }
    Ok(!ctx.recorder_entries(&act.id)?.iter().any(|e| {
        e.entry.dr.starts_with(acc::PRODUCTION_DEFECTS.code()) && !e.entry.amount.is_zero()
    }))
}

/// The cost of a defect valued by the closing, by costing article (the id of the expense item). The
/// month's level step values all such acts of a (division, product) together (Дт 24 Кт 23), and
/// every act takes its share by quantity. Empty for an act valued by itself, and before the
/// closing.
pub(crate) fn closing_valuation(
    ctx: &ReadCtx<'_>,
    act: &Document,
) -> Result<Vec<(String, Amount)>> {
    if !valued_by_closing(ctx, act)? {
        return Ok(Vec::new());
    }
    let key = |d: &Document| -> Result<(Option<String>, Option<String>)> {
        let h = DefectActHeader::read_draft(&d.header).strict()?;
        Ok((
            h.division.map(|i| i.to_string()),
            h.product.map(|i| i.to_string()),
        ))
    };
    let (division, product) = key(act)?;
    let period = Period::of(act.date);
    let mut by_article: std::collections::BTreeMap<String, Amount> = Default::default();
    for e in ctx.gl_entries(&EntryQuery {
        org: Some(act.org),
        from: Some(period.first_day()),
        to: Some(period.last_day()),
        dr: Some(acc::PRODUCTION_DEFECTS.to_string()),
        cr: Some(acc::PRODUCTION.to_string()),
        ..Default::default()
    })? {
        let g = &e.entry;
        if e.source.starts_with("production.level_")
            && g.dr_sub[0] == division
            && g.dr_sub[1] == product
        {
            *by_article
                // saturate: an entry without a subconto gets a separate key
                .entry(g.cr_sub[0].clone().unwrap_or_default())
                .or_default() += g.amount;
        }
    }
    if by_article.is_empty() {
        return Ok(Vec::new());
    }
    // The acts sharing the valuation, in a stable order.
    let mut weights: Vec<Exact> = Vec::new();
    let mut index = None;
    for d in ctx.all_documents(&DocFilter {
        org: Some(act.org),
        types: Some(vec![DEFECT_ACT.into()]),
        from: Some(period.first_day()),
        to: Some(period.last_day()),
        status: Some(DocStatus::Posted),
        ascending: true,
        ..Default::default()
    })? {
        if d.deletion_mark
            || key(&d)? != (division.clone(), product.clone())
            || !valued_by_closing(ctx, &d)?
        {
            continue;
        }
        if d.id == act.id {
            index = Some(weights.len());
        }
        let qty = DefectActHeader::read_draft(&d.header).strict()?.qty;
        // saturate: a blank quantity has zero weight
        weights.push(Exact::from(qty.unwrap_or(Qty::ZERO)));
    }
    let Some(i) = index else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for (article, total) in by_article {
        let share = if weights.len() == 1 {
            total
        } else {
            allocate(total, &weights)
                // saturate: weights that sum to zero allocate none
                .ok()
                .and_then(|v| v.get(i).copied())
                // saturate: weights that sum to zero allocate none
                .unwrap_or(Amount::ZERO)
        };
        out.push((article, share));
    }
    Ok(out)
}
