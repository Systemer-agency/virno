//! Document `payroll.indexation_base` «Встановлення базового місяця індексації» (Порядок проведення
//! індексації, постанова КМУ від 17.07.2003 № 1078, п. 5): sets an employee's base month of
//! indexation from a date. The indexation itself is in [`crate::payroll::calc::indexation`].

pub mod print {
    pub mod indexation_order;
}

use engine::kinds::Employee;
use engine::prelude::*;
use engine::typed::{DocDraft, DocFields, DocInvariants, DocTables, FieldEnum, Kind, Ref, TableId};

engine::document_kind!(
    /// «Встановлення базового місяця індексації».
    pub IndexationBase = "payroll.indexation_base"
);

engine::typed_document!(IndexationBase => header = IndexationBaseHeader, tables = IndexationBaseTables);

pub const INDEXATION_DOC: &str = IndexationBase::CODE;

/// Why the base month is set.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexationReason {
    #[value(
        code = "BUDGET_LAW",
        label = "Закон про Державний бюджет (новий базовий місяць)"
    )]
    BudgetLaw,
    #[value(code = "RAISE", label = "Підвищення окладу")]
    Raise,
    #[value(code = "HIRE", label = "Прийняття на роботу (базовий місяць посади)")]
    Hire,
    #[value(code = "OTHER", label = "Інше")]
    Other,
}

/// The header: the reason.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct IndexationBaseHeader {
    #[field(label = "Причина", default_value(json!(IndexationReason::Raise.code())))]
    pub reason: Option<IndexationReason>,
}

/// A row of «Працівники»: an employee's base month and the fixed indexation from it.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct IndexationBaseLine {
    #[field(party(role = EMPLOYEE),
        label = "Працівник",
        choice(crate::hr::worked_in_month())
    )]
    pub employee: Ref<Employee>,
    #[field(label = "Базовий місяць")]
    pub base_month: Period,
    #[field(
        label = "Фіксована величина індексації",
        default,
        hint = "Сума, що нараховується щомісяця до наступного перевищення порогу (п. 5 Порядку № 1078)"
    )]
    pub fixed_amount: Amount,
}

/// The table parts of the document.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct IndexationBaseTables {
    #[table(label = "Працівники")]
    pub rows: Vec<IndexationBaseLine>,
}

/// The document rows.
pub const ROWS: TableId<IndexationBaseLine, IndexationBaseTables> = IndexationBaseTables::F.rows;

/// «Встановлення базового місяця індексації».
pub struct IndexationBaseType;

impl DocumentType for IndexationBaseType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            INDEXATION_DOC,
            "Встановлення базового місяця індексації",
            "Базові місяці індексації",
        )
        .number_prefix("БМІ-")
        .printable()
        .header_of::<IndexationBaseHeader>()
        .tables_of::<IndexationBaseTables>()
    }

    fn post(&self, _ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
        // The monthly payroll reads the base months.
        Ok(MovementSet::new())
    }
}

/// Invariants of the base month of indexation (`engine::typed::DocInvariants`): at least one
/// employee, a non-negative fixed amount, and every employee belongs to the organization. The
/// document is read as a draft: a malformed fixed amount or employee is reported as that field's
/// error and stops the document's own checks.
impl DocInvariants for IndexationBase {
    type Reading = DocDraft<IndexationBase>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let f = IndexationBaseLine::F;
        doc.strict_fields(&[], &[ROWS.column(f.fixed_amount), ROWS.column(f.employee)])?;
        if doc.tables.rows.is_empty() {
            errors.push(FieldError::new(
                ROWS.name(),
                "Додайте хоча б одного працівника",
            ));
        }
        for (i, r) in doc.tables.rows.iter().enumerate() {
            if r.fixed_amount.is_some_and(|a| a.is_negative()) {
                errors.push(ROWS.row_error(
                    i,
                    f.fixed_amount,
                    "фіксована величина не може бути від'ємною",
                ));
            }
            if let Some(e) = r.employee
                && let Some(item) = ctx.catalog_item_opt(&e.id())?
                && item.org != Some(doc.doc.org)
            {
                errors.push(ROWS.row_error(
                    i,
                    f.employee,
                    format!("працівник «{}» належить іншій організації", item.name),
                ));
            }
        }
        Ok(())
    }
}

/// Registers the document type and its print forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(IndexationBaseType)
        .place("payroll", 65)
        .print(print::indexation_order::IndexationOrder)
        .typed::<IndexationBase>()
        .invariants();
}
