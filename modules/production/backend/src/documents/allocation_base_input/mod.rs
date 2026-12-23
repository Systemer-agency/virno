//! «Дані для розподілу витрат» (`production.allocation_base_input`): a division's manual bases for
//! a month (machine hours, standard hours and the like), used when the base of the direct costs or
//! of the overhead is `manual`, or the capacity is measured manually.

use std::collections::BTreeSet;

use engine::kinds::{Division, Item};
use engine::prelude::*;
use engine::typed::RegisterRecord;
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FieldEnum, FieldSet, Kind, Ref,
};

use super::common::{check_division, check_product, path, row_msg};
use crate::model::SECTION;
use crate::model::fields;
use crate::registers::BaseRecord;

engine::document_kind!(
    /// «Дані для розподілу витрат».
    pub AllocationBaseInput = "production.allocation_base_input"
);
engine::typed_document!(
    AllocationBaseInput => header = AllocationBaseHeader, tables = AllocationBaseTables,
    totals = AllocationBaseTotals
);

/// Code of the document type.
pub const ALLOCATION_BASE_INPUT: &str = AllocationBaseInput::CODE;

/// What a manual base is for (by default the overhead, step B).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum BasePurpose {
    #[value(
        code = "DIRECT",
        label = "Розподіл прямих витрат без продукту (крок A)"
    )]
    Direct,
    #[value(
        code = "OVERHEAD",
        label = "Розподіл загальновиробничих витрат (крок B)"
    )]
    #[default]
    Overhead,
    #[value(code = "CAPACITY", label = "Фактична потужність підрозділу")]
    Capacity,
}

pub const PURPOSES: &[(&str, &str)] = BasePurpose::OPTIONS;

/// The header of «Дані для розподілу витрат».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct AllocationBaseHeader {
    #[field(
        label = "Підрозділ",
        meta = fields::division_choices,
        derived(crate::documents::derived::DIVISION, &["date"])
    )]
    pub division: Ref<Division>,
    /// Blank means the field's default (`BasePurpose::default`), which `doc.new` fills in.
    #[field(
        label = "Призначення",
        default,
        default_value(json!(BasePurpose::Overhead.code()))
    )]
    pub purpose: BasePurpose,
    #[field(label = "Одиниця бази", hint = "Машино-години, нормо-години тощо")]
    pub unit: Option<String>,
}

/// A row of «Бази»: a product's base value (the division's for the capacity).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct AllocationBaseRow {
    #[field(
        label = "Продукт",
        hint = "Для фактичної потужності продукт не вказують",
        meta = fields::output_product
    )]
    pub product: Option<Ref<Item>>,
    #[field(label = "Значення бази")]
    pub value: Qty,
}

/// The table parts of «Дані для розподілу витрат».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct AllocationBaseTables {
    #[table(label = "Бази")]
    pub rows: Vec<AllocationBaseRow>,
}

/// The totals: the sum of the values.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct AllocationBaseTotals {
    #[field(no_meta)]
    pub value: Option<Qty>,
}

const F: <AllocationBaseHeader as FieldSet>::Ids = AllocationBaseHeader::F;
const R: <AllocationBaseRow as FieldSet>::Ids = AllocationBaseRow::F;

/// «Дані для розподілу витрат».
pub struct AllocationBaseInputType;

impl DocumentType for AllocationBaseInputType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            ALLOCATION_BASE_INPUT,
            "Дані для розподілу витрат",
            "Дані для розподілу витрат",
        )
        .total_labels(&[("value", "Величина бази")])
        .moves(&[BaseRecord::CODE])
        .number_prefix("ДРВ-")
        .header_of::<AllocationBaseHeader>()
        .tables_of::<AllocationBaseTables>()
    }

    fn new_draft(
        &self,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        _based_on: Option<&Document>,
    ) -> Result<()> {
        doc.date = Period::of(doc.date).last_day();
        // The division is a derived field (`documents::derived::DIVISION`).
        Ok(())
    }

    fn fill(&self, _r: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let rows = doc.table_draft(AllocationBaseTables::F.rows).strict()?;
        let total = rows
            .iter()
            // saturate: a blank row value adds nothing to the base
            .map(|r| r.value.unwrap_or(Qty::ZERO))
            .sum::<Qty>();
        AllocationBaseTotals { value: Some(total) }.write(&mut doc.totals);
        Ok(())
    }

    fn post(&self, _ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = AllocationBaseHeader::read(&doc.header)?;
        let mut set = MovementSet::new();
        for row in doc.table(AllocationBaseTables::F.rows)? {
            set.movement(
                BaseRecord {
                    division: Some(h.division),
                    product: row.product,
                    purpose: Some(h.purpose),
                    value: row.value,
                }
                .receipt(),
            );
        }
        Ok(set)
    }
}

/// The invariants of «Дані для розподілу витрат» (`engine::typed::DocInvariants`): the
/// division, a product per row (none for the capacity), one row per product, no negative value.
impl DocInvariants for AllocationBaseInput {
    type Reading = DocDraft<AllocationBaseInput>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let (h, rows) = (&doc.header, &doc.tables.rows);
        let table = AllocationBaseTables::F.rows;
        let (name, label) = (table.name(), table.label());
        check_division(ctx, &doc.doc, F.division.name(), h.division, errors)?;
        let capacity = h.purpose == Some(BasePurpose::Capacity);
        if rows.is_empty() {
            errors.push(FieldError::new(name, "Додайте значення бази"));
        }
        let mut seen = BTreeSet::new();
        for (i, row) in rows.iter().enumerate() {
            let p = row.product;
            let at = path(name, i, R.product.name());
            if capacity {
                if p.is_some() {
                    errors.push(FieldError::new(
                        &at,
                        row_msg(
                            label,
                            i,
                            "фактичну потужність задають для підрозділу загалом, без продукту",
                        ),
                    ));
                }
            } else if p.is_none() {
                errors.push(FieldError::new(
                    &at,
                    row_msg(label, i, "вкажіть продукт, до якого належить база"),
                ));
            }
            check_product(ctx, &at, Some((label, i)), p, fields::OUTPUT_KINDS, errors)?;
            if !seen.insert(p) {
                errors.push(FieldError::new(
                    &at,
                    row_msg(
                        label,
                        i,
                        "значення для цього продукту вже є — об'єднайте рядки",
                    ),
                ));
            }
            if row.value.is_some_and(|v| v.is_negative()) {
                errors.push(FieldError::new(
                    path(name, i, R.value.name()),
                    row_msg(label, i, "значення бази не може бути від'ємним"),
                ));
            }
        }
        Ok(())
    }
}

/// Registers the document type with its invariants.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(AllocationBaseInputType)
        .place(SECTION, 60)
        .typed::<AllocationBaseInput>()
        .invariants();
}
