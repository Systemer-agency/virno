//! `analytics.field.list {org, date?, docType?}`, for a client and an agent: the types that the
//! «Аналітика» block shows in an organization on a date, their labels, where their values come from
//! (with the filter of the choice), and the accounts with presence and role. With `docType`, it
//! reports where the document keeps its blocks (the header, the rows of a table with «Розподілити
//! рядок», a cost address) and gives no field for a type without a block.

use chrono::NaiveDate;
use kernel::Id;
use schemars::JsonSchema;
use serde::Serialize;

use crate::accounting::analytics::org::{AnalyticsField, fields};
use crate::error::Result;
use crate::kinds::Organization;
use crate::typed::Kind;
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct FieldListInput {
        org: ["required", "uuid"],
        date: "date",
        docType: "string",
    }
}

/// Where a document keeps a block of analytics: the header (`table` absent) or a
/// row of a table; a block of «Аналітика» or a cost address.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DocumentBlock {
    /// The table whose rows hold the field; absent means the header.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table: Option<String>,
    /// The field key.
    pub field: String,
    /// `ANALYTICS` or `COST_ADDRESS`.
    pub kind: crate::meta::FieldKind,
    /// The row offers «Розподілити рядок».
    pub split: bool,
}

/// The fields of the «Аналітика» block of an organization on a date.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FieldListOutput {
    #[schemars(with = "String")]
    pub org: Id,
    pub date: NaiveDate,
    pub fields: Vec<AnalyticsField>,
    /// With `docType`: the blocks of the document; absent without it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocks: Option<Vec<DocumentBlock>>,
}

pub struct FieldList;

impl Query for FieldList {
    const NAME: &'static str = "analytics.field.list";
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Поля блоку «Аналітика» документів на дату";
    const DETAILS: &'static str = "З типом документа — де документ тримає блоки аналітики (шапка, рядки таблиці з «Розподілити рядок», адреса витрат); тип без блоку полів не має. Види, увімкнені правилами організації на дату: підписи однини й множини, звідки значення (власний список — об'єкти аналітики виду, чи довідник) з фільтром вибору модуля, рахунки з обов'язковістю і роллю (об'єкт витрат, вимір, похідна — за стелею рахунку), типове значення.";
    type Speed = crate::usecase::Fast;
    type Input = FieldListInput;
    type Output = FieldListOutput;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<FieldListOutput>()
    }

    fn execute(
        &self,
        input: FieldListInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<FieldListOutput> {
        let date = input.date.map_or_else(|| ctx.today(), |d| d.into_inner());
        ctx.catalog_item_of(Organization::CODE, &input.org)?;
        let blocks = match &input.doc_type {
            Some(ty) => {
                let meta = ctx.app().document_meta(ty).ok_or_else(|| {
                    crate::error::Error::field("docType", format!("Типу документа «{ty}» немає"))
                })?;
                Some(document_blocks(meta))
            }
            None => None,
        };
        let fields = match &blocks {
            Some(b) if b.is_empty() => Vec::new(),
            Some(_) | None => fields(ctx, &input.org, date)?,
        };
        Ok(FieldListOutput {
            org: *input.org,
            date,
            fields,
            blocks,
        })
    }
}

/// The analytics blocks of a document type, from its metadata.
fn document_blocks(meta: &crate::meta::DocumentTypeMeta) -> Vec<DocumentBlock> {
    use crate::meta::FieldKind;
    let is_block = |k: FieldKind| matches!(k, FieldKind::Analytics | FieldKind::CostAddress);
    let mut out: Vec<DocumentBlock> = meta
        .fields
        .iter()
        .filter(|f| is_block(f.kind))
        .map(|f| DocumentBlock {
            table: None,
            field: f.name.clone(),
            kind: f.kind,
            split: f.split,
        })
        .collect();
    for t in &meta.tables {
        out.extend(
            t.fields
                .iter()
                .filter(|f| is_block(f.kind))
                .map(|f| DocumentBlock {
                    table: Some(t.name.clone()),
                    field: f.name.clone(),
                    kind: f.kind,
                    split: f.split,
                }),
        );
    }
    out
}
