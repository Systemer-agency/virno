//! Filling the output document from the specifications of its products:
//!
//! * «Заповнити матеріали за нормами» ([`fill_by_spec`]): the materials (backflush) and, if the
//!   table is empty, the returnable waste;
//! * «Заповнити відходи за специфікаціями» ([`fill_waste_by_spec`]): only the returnable waste,
//!   like BAS «Заповнити → Зворотні відходи за специфікаціями», so that the materials issued by a
//!   requisition are not issued a second time;
//! * a waste row whose item is chosen and whose quantity is still blank ([`complete_waste_rows`],
//!   on every recalculation) gets the norm of the specification × the output; its price of possible
//!   use and the product are derived fields (`documents::derived::WASTE_BY_SPEC`).
//!
//! The waste of a specification: `qty = norm × output / qtyBase` (0,001), valued at the price of
//! possible use (НП(С)БО 16 «Витрати», п. 12).

use engine::kinds::Item;
use engine::prelude::*;
use engine::typed::{Ref, TypedRow};

use super::model::{BackflushLine, ProductionOutputHeader, WasteLine};
use super::{MATERIALS, PRODUCTS, WASTE};
use crate::documents::common::spec_of;
use crate::model::catalogs::prod_bom;

/// A returnable waste row that a specification gives for one main product of the document.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SpecWaste {
    pub(crate) item: Ref<Item>,
    pub(crate) qty: Qty,
    pub(crate) price: Price,
    pub(crate) product: Ref<Item>,
}

impl SpecWaste {
    fn row(&self) -> Row {
        let w = WasteLine::F;
        let mut r = Row::new();
        r.write(w.item, self.item);
        r.write(w.qty, self.qty);
        r.write(w.price, self.price);
        r.write(w.product, self.product);
        r
    }
}

/// A main product of the document: the product, its quantity and its specification.
type MainProduct = (Ref<Item>, Qty, Option<Ref<prod_bom::Bom>>);

/// The document's main products (not by-products) with a chosen item, in row order; the materials
/// and waste of their specifications are filled for them.
fn main_products(doc: &Document) -> Result<Vec<MainProduct>> {
    let mut out = Vec::new();
    for row in doc.table_draft(PRODUCTS).strict()? {
        if row.by_product == Some(true) {
            continue;
        }
        let Some(product) = row.item else {
            continue;
        };
        // saturate: a blank field of a draft counts as zero, as in the form and in the
        // recalculation
        out.push((product, row.qty.unwrap_or(Qty::ZERO), row.bom));
    }
    Ok(out)
}

/// Whether `product` is a main product of the document.
pub(crate) fn makes(doc: &Document, product: Id) -> Result<bool> {
    Ok(main_products(doc)?.iter().any(|(p, ..)| p.id() == product))
}

/// Returns the specification waste of the document's main products, in the order of the products
/// and of the rows of each specification, and the products without a specification.
pub(crate) fn spec_waste(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<(Vec<SpecWaste>, Vec<Ref<Item>>)> {
    let mut out = Vec::new();
    let mut missing = Vec::new();
    for (product, qty, bom) in main_products(doc)? {
        let Some(spec) = spec_of(ctx, doc, product, bom)? else {
            missing.push(product);
            continue;
        };
        for x in &spec.waste {
            out.push(SpecWaste {
                item: x.item,
                qty: prod_bom::scale(x.qty, qty, spec.qty_base),
                price: x.price,
                product,
            });
        }
    }
    Ok((out, missing))
}

/// The product names for a message.
fn names(ctx: &ReadCtx<'_>, products: &[Ref<Item>]) -> Result<String> {
    let mut out = Vec::with_capacity(products.len());
    for p in products {
        out.push(ctx.repr(&p.to_string())?);
    }
    Ok(out.join(", "))
}

/// `production.materials.fill` of an output document: fills in the materials (backflush) and the
/// returnable waste from the specifications of its products.
pub(crate) fn fill_by_spec(ctx: &ReadCtx<'_>, doc: &mut Document) -> Result<()> {
    let (m, h) = (BackflushLine::F, ProductionOutputHeader::F);
    let mut materials: Vec<Row> = Vec::new();
    let mut missing: Vec<Ref<Item>> = Vec::new();
    for (product, qty, bom) in main_products(doc)? {
        let Some(spec) = spec_of(ctx, doc, product, bom)? else {
            missing.push(product);
            continue;
        };
        for (material, norm) in spec.norms_for(qty) {
            let mut r = Row::new();
            r.write(m.item, material.item);
            r.write(m.qty, norm);
            r.write(m.product, product);
            if let Some(e) = material.expense_item {
                r.write(m.expense_item, e);
            }
            materials.push(r);
        }
    }
    if materials.is_empty() && !missing.is_empty() {
        return Err(Error::field(
            format!("tables.{}", PRODUCTS.name()),
            format!("Немає специфікацій для: {}", names(ctx, &missing)?),
        ));
    }
    *doc.rows_mut(MATERIALS.name()) = materials;
    if doc.rows(WASTE.name()).is_empty() {
        let (waste, _) = spec_waste(ctx, doc)?;
        *doc.rows_mut(WASTE.name()) = waste.iter().map(SpecWaste::row).collect();
    }
    doc.header.write(h.backflush, true);
    // The warehouse of the materials is a derived field: the warehouse of the division
    // (`documents::derived::MATERIALS_WAREHOUSE`).
    Ok(())
}

/// `production.waste.fill` of an output document: rebuilds the «Зворотні відходи» table from the
/// specifications of its products; the materials and the backflush are not touched.
pub(crate) fn fill_waste_by_spec(ctx: &ReadCtx<'_>, doc: &mut Document) -> Result<()> {
    let (waste, missing) = spec_waste(ctx, doc)?;
    if waste.is_empty() {
        let path = format!("tables.{}", PRODUCTS.name());
        return Err(Error::field(
            path,
            if missing.is_empty() {
                "У специфікаціях продуктів документа немає зворотних відходів".to_string()
            } else {
                format!("Немає специфікацій для: {}", names(ctx, &missing)?)
            },
        ));
    }
    *doc.rows_mut(WASTE.name()) = waste.iter().map(SpecWaste::row).collect();
    Ok(())
}

/// On every recalculation, a waste row whose item is chosen and whose quantity is still blank gets
/// the specification waste of the one main product that gives this item (the product of the row, if
/// set): the quantity, the price and the product wherever they are blank. A quantity typed by the
/// accountant is kept, as is every row of a posted document (its quantity is positive, `validate`).
/// A row without a product whose item two products give is left to the accountant (or to the
/// command, which makes a row per product).
pub(crate) fn complete_waste_rows(
    ctx: &dyn engine::BoundedReads,
    doc: &mut Document,
) -> Result<()> {
    let w = WasteLine::F;
    let open: Vec<usize> = doc
        .rows(WASTE.name())
        .iter()
        .enumerate()
        .filter(|(_, r)| !r.blank_at(w.item) && r.blank_at(w.qty))
        .map(|(i, _)| i)
        .collect();
    if open.is_empty() {
        return Ok(());
    }
    let (waste, _) = spec_waste(ctx, doc)?;
    for i in open {
        let row = &mut doc.rows_mut(WASTE.name())[i];
        let (Some(item), product) = (row.read(w.item)?, row.read(w.product)?) else {
            continue;
        };
        let found: Vec<&SpecWaste> = waste
            .iter()
            .filter(|x| x.item == item && product.is_none_or(|p| p == x.product))
            .collect();
        let [x] = found.as_slice() else {
            continue;
        };
        row.write(w.qty, x.qty);
        // The price and the product are derived fields (`documents::derived::WASTE_BY_SPEC`).
    }
    Ok(())
}
