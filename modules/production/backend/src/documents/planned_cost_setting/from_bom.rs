//! `production.plannedCost.calculate` proposes the planned materials cost of a product from its
//! specification. The «Заповнити за специфікацією» command of «Встановлення планової собівартості»
//! (`production.plannedCost.fill`, [`fill_from_bom`]) puts that proposal into the calculation; the
//! accountant enters the other articles.

use std::collections::BTreeSet;

use engine::core_catalogs::ItemKind;
use engine::kinds::{ExpenseItem, Item};
use engine::prelude::*;
use engine::stock::register::StockRecord;
use engine::typed::{Ref, TypedRow};
use kernel::Exact;
use schemars::JsonSchema;
use serde::Serialize;

use super::{PlanRow, ROWS};
use crate::model::articles::{self, code};
use crate::model::catalogs::prod_bom;
use crate::model::plan::planned;

/// A proposed line of a planned calculation.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlanProposal {
    #[schemars(with = "String")]
    pub item: Ref<Item>,
    #[schemars(with = "String")]
    pub article: Ref<ExpenseItem>,
    #[serde(rename = "article$")]
    pub article_name: String,
    /// Planned amount per unit of the product.
    #[schemars(with = "String")]
    pub amount: Price,
}

/// Result of `production.plannedCost.calculate`.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FromBom {
    #[schemars(with = "String")]
    pub item: Ref<Item>,
    #[schemars(with = "String")]
    pub bom: Id,
    #[serde(rename = "bom$")]
    pub bom_name: String,
    pub rows: Vec<PlanProposal>,
    /// The planned cost of one unit according to the proposal: Σ `amount` of `rows`, the sum that a
    /// «Встановлення планової собівартості» calculation with these rows gives
    /// ([`crate::model::plan::unit_cost_of`]).
    #[schemars(with = "String")]
    pub total: Price,
    /// Materials without a known cost on the date (no stock and no planned cost).
    pub missing: Vec<String>,
}

/// The planned materials cost of a product from its specification: the article `materials` (or the
/// article of the specification row; `semis_own` for semi-finished products) = Σ norm / qtyBase ×
/// the last unit cost of the material in stock on the date. A semi-finished product is valued at
/// its planned cost. The accountant enters the other articles.
pub fn planned_from_bom(
    ctx: &ReadCtx<'_>,
    org: &Id,
    item: Ref<Item>,
    date: Date,
) -> Result<FromBom> {
    let Some(spec) = prod_bom::spec_for(ctx, org, item, date)? else {
        // The param `item` of `production.plannedCost.calculate` (the product).
        return Err(Error::field(
            "item",
            format!(
                "Для «{}» немає специфікації на {}",
                ctx.repr(&item.to_string())?,
                kernel::format_date_ua(date)
            ),
        ));
    };
    let materials = Ref::new(articles::required_item(ctx, code::PRODUCTION_MATERIALS)?);
    let semis = Ref::new(articles::required_item(ctx, code::SEMIS_OWN)?);
    let mut by_article: Vec<(Ref<ExpenseItem>, Exact)> = Vec::new();
    let mut missing = Vec::new();
    let at = MomentBound::end_of_day(date);
    for m in &spec.materials {
        let it = ctx.catalog_item_opt(&m.item.id())?;
        let is_semi = it.as_ref().map(ItemKind::of).transpose()? == Some(ItemKind::Semi);
        let unit = if is_semi {
            planned(ctx, org, m.item, date)?.map(|p| Exact::from(p.unit_cost()))
        } else {
            None
        };
        let unit = match unit {
            Some(u) => Some(u),
            None => {
                let f = StockRecord::F;
                let r = ctx.balance_total(
                    StockRecord::CODE,
                    org,
                    at,
                    &DimFilter::new().dim(f.item, &m.item),
                )?;
                let q = r.qty(f.qty.name())?;
                if q.is_positive() {
                    Exact::from(r.amount(f.amount.name())?).checked_div(Exact::from(q))
                } else {
                    None
                }
            }
        };
        let Some(unit) = unit else {
            missing.push(ctx.repr(&m.item.to_string())?);
            continue;
        };
        let article = m
            .expense_item
            // saturate: an item without its own article goes to materials or semi-finished products
            .unwrap_or(if is_semi { semis } else { materials });
        let value = Exact::from(m.qty)
            .checked_div(Exact::from(spec.qty_base))
            // saturate: a material without a price has none
            .unwrap_or(Exact::ZERO)
            * unit;
        match by_article.iter_mut().find(|(a, _)| *a == article) {
            Some((_, v)) => *v += value,
            None => by_article.push((article, value)),
        }
    }
    let names = ctx.names();
    let rows: Vec<PlanProposal> = by_article
        .into_iter()
        .map(|(article, v)| PlanProposal {
            item,
            article,
            article_name: names.get(&article.to_string()),
            amount: v.to_price(),
        })
        .collect();
    Ok(FromBom {
        item,
        bom: spec.id,
        bom_name: spec.name,
        total: crate::model::plan::unit_cost_of(rows.iter().map(|r| r.amount)),
        rows,
        missing,
    })
}

/// «Заповнити за специфікацією» of «Встановлення планової собівартості» (the proposal from the
/// specification on the form, not only in the API). For the product `item`, or without it for every
/// product of the calculation, the proposal replaces the rows of the articles that the
/// specification gives ([`planned_from_bom`] on the document date: «Матеріали», own semi-finished
/// products, the articles of its rows); the rows of other articles stay. A material without a cost
/// on the date is an error, not a smaller amount.
pub(crate) fn fill_from_bom(
    ctx: &ReadCtx<'_>,
    doc: &mut Document,
    item: Option<Ref<Item>>,
) -> Result<()> {
    let r = PlanRow::F;
    let products: Vec<Ref<Item>> = match item {
        Some(i) => vec![i],
        None => {
            let mut out: Vec<Ref<Item>> = Vec::new();
            for row in doc.rows(ROWS.name()) {
                if let Some(p) = row.read(r.product)?
                    && !out.contains(&p)
                {
                    out.push(p);
                }
            }
            out
        }
    };
    if products.is_empty() {
        return Err(Error::field(
            "item",
            "Вкажіть продукт: у калькуляції ще немає рядків",
        ));
    }
    for product in products {
        let proposal = planned_from_bom(ctx, &doc.org, product, doc.date)?;
        if !proposal.missing.is_empty() {
            return Err(Error::business(format!(
                "«{}»: немає собівартості матеріалів на {} — {}. Без неї стаття «Матеріали» була б меншою: оприбуткуйте матеріали або задайте напівфабрикатам планову собівартість",
                ctx.repr(&product.to_string())?,
                kernel::format_date_ua(doc.date),
                proposal.missing.join(", ")
            )));
        }
        let articles: BTreeSet<Ref<ExpenseItem>> =
            proposal.rows.iter().map(|x| x.article).collect();
        // Which rows the proposal replaces, and where the new rows go: after the other articles of
        // the product, else at the end (read before the rows change: a read can fail).
        let mut replaced = Vec::new();
        let mut after_product = None;
        let mut kept = 0;
        for row in doc.rows(ROWS.name()) {
            let of_product = row.read(r.product)? == Some(product);
            let gone = of_product
                && row
                    .read(r.expense_item)?
                    .is_some_and(|a| articles.contains(&a));
            replaced.push(gone);
            if !gone {
                kept += 1;
                if of_product {
                    after_product = Some(kept);
                }
            }
        }
        let rows = doc.rows_mut(ROWS.name());
        let mut replaced = replaced.into_iter();
        rows.retain(|_| replaced.next() != Some(true));
        let at = match after_product {
            Some(at) => at,
            None => rows.len(),
        };
        let new: Vec<Row> = proposal
            .rows
            .iter()
            .map(|x| {
                let mut row = Row::new();
                row.write(r.product, product);
                row.write(r.expense_item, x.article);
                row.write(r.amount, x.amount);
                row
            })
            .collect();
        rows.splice(at..at, new);
    }
    Ok(())
}
