//! `numbering.*`: the numbering of an organization's documents by year, with the last number the
//! program gave to each document type, «Початковий номер» and the next number. An accountant who
//! moves from BAS in the middle of a year continues its numbering («ПКО — продовжити з 458»): the
//! next number the program gives is the start, and the gap check
//! (`engine.document_numbering_continuous`) counts from it.
//!
//! Everyone may read (`numbering.list`); setting the start requires the permission of the
//! accounting setup (`special:setup`, which covers the transfer from BAS / 1С).

mod list;
mod start_set;

pub use list::{NumberingList, NumberingListInput, NumberingListOutput};
pub use start_set::{NumberingStartSet, NumberingStartSetInput};

use schemars::JsonSchema;
use serde::Serialize;

use crate::app::CoreBuilder;
use crate::error::Result;
use crate::meta::DocumentTypeMeta;
use kernel::Id;

/// The numbering of one document type in an organization for a year.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "NumberingRow")]
pub struct NumberingRow {
    /// The document type.
    #[serde(rename = "type")]
    pub doc_type: String,
    /// Its name in the plural («Прибуткові касові ордери»).
    pub label: String,
    /// The prefix of its numbers (`ПКО-`).
    pub prefix: String,
    /// The last number of the program's sequence in the year (`459` of `ПКО-000459`): the largest
    /// that a document of the year holds or that the program gave; `null` if there is none yet. The
    /// counter that «Початковий номер» puts just below the start does not count: that number was
    /// given by the program the books came from.
    pub last: Option<i64>,
    /// «Початковий номер»: the first number of the program's sequence; `null` means it starts from
    /// 1.
    pub start: Option<i64>,
    /// The number the program gives to the next new document of the year (`ПКО-000458`).
    pub next: String,
}

/// The types that the program numbers: every document type with a prefix that a user creates.
pub(crate) fn numbered(meta: &DocumentTypeMeta) -> bool {
    !meta.is_system() && !meta.number_prefix.is_empty()
}

/// The document number for the sequence number `n` of a prefix, as the program formats it (`ПКО-` +
/// 6 digits).
fn sequential(prefix: &str, n: i64) -> String {
    format!("{prefix}{n:06}")
}

crate::receipt! {
    /// The numbering values of a document type in a year, as `numbering.start.set` computed them
    /// after its write. The counters read a whole year of documents, so the response keeps the
    /// values instead of reading them again.
    pub struct NumberingNumbers {
        pub doc_type: crate::usecase::Code,
        pub last: Option<i64>,
        pub start: Option<i64>,
        /// The sequence number of the next new document.
        pub next: i64,
    }
}

/// The numbering of `meta` for an organization in a year.
pub(crate) fn row(
    ctx: &crate::ctx::ReadCtx<'_>,
    org: &Id,
    meta: &DocumentTypeMeta,
    year: i32,
) -> Result<NumberingRow> {
    Ok(row_of(meta, &numbers(ctx, org, meta, year)?))
}

/// The row of `meta` with its numbers.
pub(crate) fn row_of(meta: &DocumentTypeMeta, n: &NumberingNumbers) -> NumberingRow {
    NumberingRow {
        doc_type: meta.code.clone(),
        label: meta.label_plural.clone(),
        prefix: meta.number_prefix.clone(),
        last: n.last,
        start: n.start,
        next: sequential(&meta.number_prefix, n.next),
    }
}

/// The numbering values of `meta` for an organization in a year.
pub(crate) fn numbers(
    ctx: &crate::ctx::ReadCtx<'_>,
    org: &Id,
    meta: &DocumentTypeMeta,
    year: i32,
) -> Result<NumberingNumbers> {
    let numbering = ctx.numbering_of(org, &meta.code, year)?;
    // As `doc.save` assigns it, the counter continues past the numbers already held.
    let below = numbering.first() - 1;
    let mut n = match numbering.last {
        Some(last) => last.max(below),
        None => below,
    } + 1;
    while ctx
        .document_with_number(
            org,
            &meta.code,
            year,
            &sequential(&meta.number_prefix, n),
            None,
        )?
        .is_some()
    {
        n += 1;
    }
    // A counter below the start is the number that the start set, not one the program gave; a
    // number below the start that a document holds (given before the start was set) is the
    // program's.
    let given = numbering.last.filter(|&last| last > below);
    let held = crate::accounting::invariants::numbering::largest_held(ctx, org, &meta.code, year)?;
    Ok(NumberingNumbers {
        doc_type: crate::usecase::Code::new(meta.code.as_str())?,
        last: given.max(held),
        start: numbering.start,
        next: n,
    })
}

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(NumberingList)
        .usecase(NumberingStartSet)
        // «Змінити номер» of a document, the other half of «Внутрішній №», is registered after
        // every older method because the order of `rpc.discover` is part of the contract.
        .usecase(crate::platform::api::rpc::usecases::doc::DocNumberSet);
}
