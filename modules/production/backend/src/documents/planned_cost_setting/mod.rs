//! «Встановлення планової собівартості» (`production.planned_cost_setting`): the planned
//! (normative) cost of one unit of products, semi-finished products and services by cost articles,
//! valid from the document date. Posting writes the periodic register `production.planned_cost`; a
//! later setting of an item replaces its whole calculation (НП(С)БО 9 п. 21: the normative cost is
//! corrected to the actual production cost; МР 2 п. 2.20).

pub mod from_bom;

use std::collections::{BTreeMap, BTreeSet};

use engine::kinds::{ExpenseItem, Item};
use engine::prelude::*;
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FieldSet, Kind, Ref, TableId,
};

use super::common::{check_product, path, row_msg};
use crate::model::SECTION;
use crate::model::fields;
use crate::model::plan::{Plan, PlanLine};
use crate::registers::PLANNED_COST;

engine::document_kind!(
    /// «Встановлення планової собівартості».
    pub PlannedCostSetting = "production.planned_cost_setting"
);
engine::typed_document!(
    PlannedCostSetting => header = PlannedCostHeader, tables = PlannedCostTables,
    totals = PlannedCostTotals
);

/// Code of the document type.
pub const PLANNED_COST_SETTING: &str = PlannedCostSetting::CODE;

/// The header of «Встановлення планової собівартості».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct PlannedCostHeader {
    #[field(label = "Підстава (наказ, калькуляція)", ctor = text)]
    pub basis: Option<String>,
}

/// A row of «Калькуляція»: the planned amount of an article per one unit of a product.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct PlanRow {
    #[field(label = "Продукт", meta = fields::output_product)]
    pub product: Ref<Item>,
    #[field(
        label = "Стаття калькуляції",
        meta = fields::article_choices
    )]
    pub expense_item: Ref<ExpenseItem>,
    #[field(label = "Сума на одиницю")]
    pub amount: Price,
}

/// The table parts of «Встановлення планової собівартості».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct PlannedCostTables {
    #[table(label = "Калькуляція")]
    pub rows: Vec<PlanRow>,
}

/// The parameters of «Заповнити за специфікацією» (`production.plannedCost.fill`): the product or,
/// if empty, every product of the calculation.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct PlannedFillParams {
    #[field(
        label = "Продукт",
        meta = fields::output_product,
        hint = "Порожнє — усі продукти калькуляції"
    )]
    pub item: Option<Ref<Item>>,
}

/// The totals: the number of items in the calculation.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct PlannedCostTotals {
    #[field(no_meta)]
    pub items: Option<i64>,
}

pub(crate) const ROWS: TableId<PlanRow, PlannedCostTables> = PlannedCostTables::F.rows;

/// «Встановлення планової собівартості».
pub struct PlannedCostSettingType;

impl DocumentType for PlannedCostSettingType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            PLANNED_COST_SETTING,
            "Встановлення планової собівартості",
            "Встановлення планової собівартості",
        )
        .total_labels(&[("items", "Позицій")])
        .number_prefix("ВПС-")
        // The proposal by the specification is a command of the form.
        .command(
            DocumentCommand::new(crate::usecases::PLANNED_FILL, "Заповнити за специфікацією")
                .hint("Статті специфікації продукту («Матеріали», напівфабрикати) = норма / кількість, на яку задано норми, × собівартість матеріалу на дату документа; рядки інших статей лишаються")
                .params(PlannedFillParams::field_metas()),
        )
        .header_of::<PlannedCostHeader>()
        .tables_of::<PlannedCostTables>()
    }

    fn fill(&self, _r: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let items: BTreeSet<Ref<Item>> = doc
            .table_draft(ROWS)
            .strict()?
            .iter()
            .filter_map(|r| r.product)
            .collect();
        PlannedCostTotals {
            items: Some(kernel::count::len_i64(items.len())),
        }
        .write(&mut doc.totals);
        Ok(())
    }

    fn post(&self, _ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let mut by_item: BTreeMap<Ref<Item>, Vec<PlanLine>> = BTreeMap::new();
        let mut order: Vec<Ref<Item>> = Vec::new();
        for row in doc.table(ROWS)? {
            if !by_item.contains_key(&row.product) {
                order.push(row.product);
            }
            by_item.entry(row.product).or_default().push(PlanLine {
                article: row.expense_item,
                amount: row.amount,
            });
        }
        let mut set = MovementSet::new();
        for item in order {
            set.info(InfoWrite {
                register: PLANNED_COST.into(),
                org: Some(doc.org),
                period: doc.date,
                dims: vec![item.to_string()],
                // saturate: an item without lines has none
                value: Plan::to_value(by_item.get(&item).map_or(&[], Vec::as_slice)),
            });
        }
        Ok(set)
    }
}

/// The invariants of «Встановлення планової собівартості» (`engine::typed::DocInvariants`):
/// production products, expense articles, one row per product and article, a planned cost of a
/// product not below zero (a deducted article, such as return waste or a by-product, is negative)
/// and one posted setting of a product per date.
impl DocInvariants for PlannedCostSetting {
    type Reading = DocDraft<PlannedCostSetting>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let r = PlanRow::F;
        let (name, label) = (ROWS.name(), ROWS.label());
        let rows = &doc.tables.rows;
        if rows.is_empty() {
            errors.push(FieldError::new(name, "Додайте статті планової калькуляції"));
        }
        let mut seen = BTreeSet::new();
        let mut items = BTreeSet::new();
        // The planned cost of each product: (its first row, the sum of its articles).
        let mut totals: BTreeMap<_, (usize, kernel::Exact)> = BTreeMap::new();
        for (i, row) in rows.iter().enumerate() {
            let item = row.product;
            check_product(
                ctx,
                &path(name, i, r.product.name()),
                Some((label, i)),
                item,
                fields::OUTPUT_KINDS,
                errors,
            )?;
            let article = row.expense_item;
            if let Some(a) = article
                && let Some(e) = ctx.catalog_item_opt(&a.id())?
                && (e.catalog_type != ExpenseItem::CODE || e.is_group)
            {
                errors.push(FieldError::new(
                    path(name, i, r.expense_item.name()),
                    row_msg(
                        label,
                        i,
                        &format!("«{}» — не стаття витрат, оберіть статтю", e.name),
                    ),
                ));
            }
            if let (Some(it), Some(a)) = (item, article)
                && !seen.insert((it, a))
            {
                errors.push(FieldError::new(
                    path(name, i, r.expense_item.name()),
                    row_msg(
                        label,
                        i,
                        "стаття для цього продукту вже є — об'єднайте рядки",
                    ),
                ));
            }
            // An article that is deducted (the return waste, a by-product) is negative by its
            // nature: the product as a whole is not.
            if let Some(it) = item {
                items.insert(it);
                let t = totals.entry(it).or_insert((i, kernel::Exact::ZERO));
                if let Some(a) = row.amount {
                    t.1 += kernel::Exact::from(a);
                }
            }
        }
        for (first, total) in totals.values() {
            if total.decimal().is_sign_negative() && !total.decimal().is_zero() {
                errors.push(FieldError::new(
                    path(name, *first, r.amount.name()),
                    row_msg(
                        label,
                        *first,
                        "планова собівартість продукту від'ємна: статті, що вираховуються (зворотні відходи, супутня продукція), більші за витрати",
                    ),
                ));
            }
        }
        // One posted setting per item and date: a second one would silently replace the first.
        let f = DocFilter {
            org: Some(doc.doc.org),
            from: Some(doc.doc.date),
            to: Some(doc.doc.date),
            status: Some(DocStatus::Posted),
            limit: None,
            ..Default::default()
        };
        for other in ctx.find::<PlannedCostSetting>(&f)? {
            if other.doc.id == doc.doc.id || other.doc.deletion_mark {
                continue;
            }
            for row in &other.tables.rows {
                let it = row.product;
                if items.contains(&it) {
                    errors.push(FieldError::new(
                        "date",
                        format!(
                            "На {} планову собівартість «{}» уже встановлено документом {}. Змініть той документ або оберіть іншу дату",
                            kernel::format_date_ua(doc.doc.date),
                            ctx.repr(&it.to_string())?,
                            other.doc.number
                        ),
                    ));
                    items.remove(&it);
                }
            }
        }
        Ok(())
    }
}

/// Registers the document type with its invariants.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(PlannedCostSettingType)
        .place(SECTION, 70)
        .typed::<PlannedCostSetting>()
        .invariants();
}
