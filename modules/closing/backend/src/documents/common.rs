//! Helpers shared by the documents of the module: the posted documents of a type (the error of
//! a table row is `TableId::row_error` of the invariants).

use engine::prelude::*;

/// Posted documents of a type of the organization dated `..=to`, newest first.
pub(crate) fn posted(
    ctx: &ReadCtx<'_>,
    org: &Id,
    doc_type: &str,
    to: Date,
) -> Result<Vec<Document>> {
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![doc_type.to_string()]),
        to: Some(to),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ..Default::default()
    })?;
    let mut docs = docs;
    docs.sort_by_key(|d| std::cmp::Reverse(d.moment()));
    Ok(docs)
}
