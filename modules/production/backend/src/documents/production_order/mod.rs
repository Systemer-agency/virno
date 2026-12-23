//! «Виробниче замовлення» (`production.order`): the planned quantity of a product for a division,
//! with a due date. It makes no entries: the order writes its plan to the register
//! `production.orders`, requisitions and output documents refer to it («Ввести на підставі»), and
//! the report «Виконання виробничих замовлень» compares the plan with the output.

use chrono::NaiveDate;
use engine::accounting::analytics::object::AnalyticObject;
use engine::kinds::{Division, Item};
use engine::prelude::*;
use engine::typed::RegisterRecord;
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTotals, FieldEnum, FieldSet, Kind, Ref, TypedRow,
};

use super::common::{check_division, check_product};
use crate::model::SECTION;
use crate::model::catalogs::prod_bom::{Bom, BomData};
use crate::model::fields;
use crate::registers::OrderRecord;

engine::document_kind!(
    /// «Виробниче замовлення».
    pub ProductionOrder = "production.order"
);
engine::typed_document!(
    ProductionOrder => header = ProductionOrderHeader, totals = ProductionOrderTotals
);

/// Code of the document type.
pub const PRODUCTION_ORDER: &str = ProductionOrder::CODE;

/// The state of an order (open by default).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OrderStatus {
    #[default]
    #[value(code = "OPEN", label = "Відкрите")]
    Open,
    #[value(code = "CLOSED", label = "Виконане (закрите)")]
    Closed,
}

pub const STATUSES: &[(&str, &str)] = OrderStatus::OPTIONS;

/// The header of «Виробниче замовлення».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ProductionOrderHeader {
    #[field(
        key,
        label = "Підрозділ",
        meta = fields::division_choices,
        derived(crate::documents::derived::DIVISION, &["date"])
    )]
    pub division: Ref<Division>,
    #[field(key, label = "Продукт", meta = fields::output_product)]
    pub product: Ref<Item>,
    #[field(label = "Кількість")]
    pub qty: Qty,
    #[field(label = "Строк виконання")]
    pub due_date: Option<NaiveDate>,
    #[field(
        label = "Специфікація",
        choice(
            ChoiceParam::field(BomData::F.product.name(), Self::F.product)
                .message("Специфікація «{value}» складена для іншого продукту")
        ),
        auto_fill
    )]
    pub bom: Option<Ref<Bom>>,
    #[field(
        label = "Стан",
        default,
        default_value(json!(OrderStatus::Open.code())),
        outcomes(&[
            (OrderStatus::Open.code(), ValueOutcome::Pending),
            (OrderStatus::Closed.code(), ValueOutcome::Done),
        ])
    )]
    pub status: OrderStatus,
    /// The object of the order among the cost objects: the costs of the order go to it on 23 (the
    /// job-order costing, НП(С)БО 16 п. 11).
    #[field(
        label = "Об'єкт витрат",
        hint = "Об'єкт витрат замовлення (вид «Виробниче замовлення»): на нього відносять витрати замовлення на рахунку 23",
        meta = order_object
    )]
    pub cost_object: Option<Ref<AnalyticObject>>,
}

/// Limits the order's object to objects of the type «Виробниче замовлення».
fn order_object(f: FieldMeta) -> FieldMeta {
    f.subtype(crate::model::ORDER_TYPE)
}

/// The totals of an order: its quantity.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct ProductionOrderTotals {
    #[field(no_meta)]
    pub qty: Option<Qty>,
}

const F: <ProductionOrderHeader as FieldSet>::Ids = ProductionOrderHeader::F;

/// «Виробниче замовлення».
pub struct ProductionOrderType;

impl DocumentType for ProductionOrderType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            PRODUCTION_ORDER,
            "Виробниче замовлення",
            "Виробничі замовлення",
        )
        .total_labels(&[engine::meta::total_labels::QTY])
        .moves(&[OrderRecord::CODE])
        .number_prefix("ЗВ-")
        .header_of::<ProductionOrderHeader>()
    }

    // The division is a derived field (`documents::derived::DIVISION`).

    fn fill(&self, _r: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        // A blank state takes the default of the field, open (`OrderStatus::default`).
        // saturate: a blank field of a draft is zero, as the form and the recalculation show it
        let qty = doc.header.read(F.qty)?.unwrap_or(Qty::ZERO);
        ProductionOrderTotals { qty: Some(qty) }.write(&mut doc.totals);
        Ok(())
    }

    fn post(&self, _ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = ProductionOrderHeader::read(&doc.header)?;
        let mut set = MovementSet::new();
        set.movement(
            OrderRecord {
                order: Some(Ref::new(doc.id)),
                division: Some(h.division),
                product: Some(h.product),
                qty: h.qty,
            }
            .receipt(),
        );
        Ok(set)
    }
}

/// The invariants of «Виробниче замовлення» (`engine::typed::DocInvariants`): the
/// division, a product of production, a positive quantity, the due date, the specification of
/// the product.
impl DocInvariants for ProductionOrder {
    type Reading = DocDraft<ProductionOrder>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let h = &doc.header;
        check_division(ctx, &doc.doc, F.division.name(), h.division, errors)?;
        let product = check_product(
            ctx,
            F.product.name(),
            None,
            h.product,
            fields::OUTPUT_KINDS,
            errors,
        )?;
        if !h.qty.is_some_and(|v| v.is_positive()) {
            errors.push(FieldError::new(
                F.qty.name(),
                "Кількість має бути більшою за нуль",
            ));
        }
        // The object of the order is of its type (`FieldMeta::subtype` offers only those).
        if let Some(o) = h.cost_object
            && let Some(item) = ctx.catalog_item_opt(&o.id())?
            && item.subtype.as_deref() != Some(crate::model::ORDER_TYPE)
        {
            errors.push(FieldError::new(
                F.cost_object.name(),
                format!("«{}» — не об'єкт виду «Виробниче замовлення»", item.name),
            ));
        }
        if let Some(due) = h.due_date
            && due < doc.doc.date
        {
            errors.push(FieldError::new(
                F.due_date.name(),
                "Строк виконання не може бути ранішим за дату замовлення",
            ));
        }
        if let (Some(p), Some(b)) = (&product, h.bom)
            && let Some(spec) = ctx.catalog_item_opt(&b.id())?
            && spec.data.read(BomData::F.product)? != Some(Ref::new(p.id))
        {
            errors.push(FieldError::new(
                F.bom.name(),
                format!("Специфікація «{}» складена для іншого продукту", spec.name),
            ));
        }
        Ok(())
    }
}

/// Registers the document type with its invariants.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(ProductionOrderType)
        .place(SECTION, 5)
        .typed::<ProductionOrder>()
        .invariants();
}
