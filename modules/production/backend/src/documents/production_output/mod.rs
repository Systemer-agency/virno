//! «Звіт виробництва за зміну (випуск продукції)» (`production.output`).
//!
//! * Products and semi-finished products are received at the planned cost by articles: Дт 26 (25)
//!   [item, warehouse] Кт 23 [article, division, item], `P = round(qty × plan, 2)` per article
//!   (НП(С)БО 9 п. 21, МР 2 п. 2.20: the normative cost during the month, corrected to the actual
//!   cost by the closing at its end). Without a planned cost the output is received in quantity at
//!   zero (an entry with the quantity and a zero amount).
//! * By-products (супутня продукція) are received at their fair value or the value of possible use
//!   and reduce the cost of the main product: Дт 26 / 20x Кт 23
//!   [materials, division, main product]; the closing does not correct them (НП(С)БО 16 п. 11).
//! * Returnable waste reduces the direct material costs at the price of possible use (НП(С)БО 16
//!   п. 12): Дт 209 (20x) Кт 23 [materials, division, product].
//! * Services to external customers get no entries: the closing transfers their cost to Дт 903.
//! * Backflush: the materials of the specifications are issued in the same document, as by a
//!   requisition.
//! * The returnable waste is filled from the specifications (norm × output, the price of possible
//!   use) by its own command and in a row whose item is chosen ([`fill`]).

pub(crate) mod fill;
mod meta;
pub mod model;
mod posting;
mod validate;

/// Print forms of the document.
pub mod print {
    pub mod production_report_form;
}

pub(crate) use fill::{fill_by_spec, fill_waste_by_spec};
pub use model::{
    BackflushLine, ProductLine, ProductLineDraft, ProductionOutput, ProductionOutputHeader,
    ProductionOutputTables, ProductionOutputTotals, ServiceLine, WasteLine,
};

use engine::core_catalogs::ItemKind;
use engine::document::Phase;
use engine::kinds::Item;
use engine::prelude::*;
use engine::stock::MovesStock;
use engine::typed::{
    DocDraft, FieldSet, FromBasis, Kind, Link, Ref, Remainder, TableId, Taken, TypedRow,
};

use super::common::{
    MaterialKeys, MaterialLine, default_expense_item, estimate_issues, item, path, row_msg,
};
use crate::documents::production_order::ProductionOrder;
use crate::model::plan::planned;
use crate::rules::notices::ProductionNotice;
use engine::acc;
use engine::notice::Notice;

/// Code of the document type.
pub const PRODUCTION_OUTPUT: &str = ProductionOutput::CODE;
pub(crate) const PRODUCTS: TableId<ProductLine, ProductionOutputTables> =
    ProductionOutputTables::F.products;
pub(crate) const SERVICES: TableId<ServiceLine, ProductionOutputTables> =
    ProductionOutputTables::F.services;
pub(crate) const MATERIALS: TableId<BackflushLine, ProductionOutputTables> =
    ProductionOutputTables::F.materials;
pub(crate) const WASTE: TableId<WasteLine, ProductionOutputTables> =
    ProductionOutputTables::F.waste;

const H: <ProductionOutputHeader as FieldSet>::Ids = ProductionOutputHeader::F;
const P: <ProductLine as FieldSet>::Ids = ProductLine::F;
const M: <BackflushLine as FieldSet>::Ids = BackflushLine::F;

/// «Звіт виробництва (випуск продукції)».
pub struct ProductionOutputType;

/// The main product whose cost a by-product or waste row reduces: the row's own main product
/// (`own`), or the only main product of the document.
pub(crate) fn main_product(
    products: &[ProductLineDraft],
    own: Option<Ref<Item>>,
) -> Option<Ref<Item>> {
    if own.is_some() {
        return own;
    }
    let mut mains = Vec::new();
    for r in products {
        if r.by_product != Some(true)
            && let Some(i) = r.item
            && !mains.contains(&i)
        {
            mains.push(i);
        }
    }
    match mains.as_slice() {
        [only] => Some(*only),
        _ => None,
    }
}

/// The materials table keys for the shared rules.
pub(crate) fn material_keys() -> MaterialKeys {
    MaterialKeys {
        item: M.item.erased(),
        qty: M.qty.erased(),
        expense_item: M.expense_item.erased(),
    }
}

impl From<&model::BackflushLineDraft> for MaterialLine {
    fn from(l: &model::BackflushLineDraft) -> Self {
        MaterialLine {
            item: l.item,
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            qty: l.qty.unwrap_or(Qty::ZERO),
            product: l.product,
            expense_item: l.expense_item,
        }
    }
}

impl DocumentType for ProductionOutputType {
    fn meta(&self) -> DocumentTypeMeta {
        meta::meta()
    }

    // The division is a derived field (`documents::derived::DIVISION`): of the order «на підставі»
    // which (`FromBasis<ProductionOrder>` below) the output is made, else the default.

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let (org, date) = (doc.org, doc.date);
        let mut total = Amount::ZERO;
        for row in doc.rows_mut(PRODUCTS.name()) {
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            let qty = row.read(P.qty)?.unwrap_or(Qty::ZERO);
            if row.read(P.by_product)? == Some(true) {
                // saturate: a blank field of a draft counts as zero, as in the form and in the
                // recalculation
                let v = row.read(P.by_product_value)?.unwrap_or(Amount::ZERO);
                // saturate: a zero quantity has no unit price
                row.write(P.planned_price, v.unit_price(qty).unwrap_or(Price::ZERO));
                row.write(P.planned_amount, v);
                total += v;
                continue;
            }
            let plan = match row.read(P.item)? {
                Some(i) => planned(ctx, &org, i, date)?,
                None => None,
            };
            let (price, amount) = match &plan {
                Some(p) => (
                    p.unit_cost(),
                    p.amounts(qty).iter().map(|(_, a)| *a).sum::<Amount>(),
                ),
                None => (Price::ZERO, Amount::ZERO),
            };
            row.write(P.planned_price, price);
            row.write(P.planned_amount, amount);
            total += amount;
        }
        // A waste row with the item chosen: the norm of the specification × the output.
        fill::complete_waste_rows(ctx, doc)?;
        let w = WasteLine::F;
        for row in doc.rows_mut(WASTE.name()) {
            let amount =
                // saturate: a blank field of a draft counts as zero, as in the form and in the
                // recalculation
                row.read(w.price)?.unwrap_or(Price::ZERO) * row.read(w.qty)?.unwrap_or(Qty::ZERO);
            row.write(w.amount, amount);
        }
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let products = doc.table_draft(PRODUCTS).value;
        for row in doc.rows_mut(MATERIALS.name()) {
            if !row.blank_at(M.expense_item) {
                continue;
            }
            let product = main_product(&products, row.read(M.product)?);
            if let Some(material) = item(ctx, row.read(M.item)?)?
                && let Some(e) = default_expense_item(
                    ctx,
                    &org,
                    date,
                    acc::PRODUCTION.code(),
                    &material,
                    product,
                )?
            {
                row.write(M.expense_item, e);
            }
        }
        let materials_wh = doc.header.read(H.materials_warehouse)?;
        // The estimate of each row is written (the cost column of the materials, no total: the
        // total of the output is the planned sum below).
        let _rows = estimate_issues(ctx, doc, MATERIALS.name(), M.amount_estimate, materials_wh)?;
        ProductionOutputTotals { total: Some(total) }.write(&mut doc.totals);
        Ok(())
    }

    /// For a row with a chosen specification, reads the specification by its id (in the form).
    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != Phase::Edit {
            return Ok(());
        }
        division_warnings(ctx, doc, out, |_, b| match b {
            Some(b) => Ok(ctx
                .catalog_item_opt(&b.id())?
                // saturate: a specification that does not parse yet (an incomplete card) warns about nothing
                .and_then(|it| crate::model::catalogs::prod_bom::Spec::of(&it).ok())),
            None => Ok(None),
        })
    }

    /// A row without a chosen specification takes the default one, found among all the
    /// specifications of the organization (a catalog scan), so this is reported when the document
    /// is posted, not in the form.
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
        division_warnings(ctx, doc, out, |p, b| match b {
            Some(_) => Ok(None),
            None => crate::model::catalogs::prod_bom::spec_for(ctx, &doc.org, p, doc.date),
        })
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        posting::post(ctx, doc)
    }
}

/// Raises the warning «специфікація … передбачає виготовлення в іншому підрозділі» for every
/// product row whose specification, `spec(product, chosen specification)`, names another division.
fn division_warnings(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    out: &mut DocChecks,
    spec: impl Fn(
        Ref<Item>,
        Option<Ref<crate::model::catalogs::prod_bom::Bom>>,
    ) -> Result<Option<crate::model::catalogs::prod_bom::Spec>>,
) -> Result<()> {
    let division = doc.header.read(H.division)?;
    for (i, row) in doc.table_draft(PRODUCTS).strict()?.iter().enumerate() {
        let Some(p) = row.item else {
            continue;
        };
        if let Some(s) = spec(p, row.bom)?
            && let (Some(sd), Some(d)) = (s.division, division)
            && sd != d
        {
            out.notice(Notice::on(
                ProductionNotice::BomOtherDivision,
                FieldError::new(
                    path(PRODUCTS.name(), i, P.item.name()),
                    row_msg(
                        PRODUCTS.label(),
                        i,
                        &format!(
                            "специфікація «{}» передбачає виготовлення в іншому підрозділі ({})",
                            s.name,
                            ctx.repr(&sd.to_string())?
                        ),
                    ),
                ),
            ));
        }
    }
    Ok(())
}

/// «Звіт виробництва» на підставі «Виробниче замовлення»: takes the order, its division and a row
/// of its product (a service goes into «Роботи (послуги)») with the quantity and the specification.
impl FromBasis<ProductionOrder> for ProductionOutput {
    fn from_basis(
        basis: &DocDraft<ProductionOrder>,
        taken: &Taken,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let o = &basis.header;
        doc.header.write(H.order, Link::new(basis.doc.id));
        if let Some(d) = o.division {
            doc.header.write(H.division, d);
        }
        if let Some(p) = o.product {
            let mut row = Row::new();
            row.write(P.item, p);
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            row.write(P.qty, o.qty.unwrap_or(Qty::ZERO));
            if let Some(b) = o.bom {
                row.write(P.bom, b);
            }
            let kind = item(ctx, Some(p))?.map(|i| ItemKind::of(&i)).transpose()?;
            let table = if kind == Some(ItemKind::Service) {
                SERVICES.name()
            } else {
                PRODUCTS.name()
            };
            doc.rows_mut(table).push(row);
        }
        Ok(taken.whole())
    }
}

/// Registers the document type with its print forms, invariants and the filling «на підставі».
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(ProductionOutputType)
        .place(crate::model::SECTION, 20)
        .print(print::production_report_form::ProductionReportForm)
        .typed::<ProductionOutput>()
        .invariants()
        .based_on::<ProductionOrder>()
        .moves_stock();
}
