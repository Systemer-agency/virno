//! Bounded full reads that the draft hooks of the forms (`DocumentType::fill`, `from_basis`,
//! `fill_check`) need beyond the core's `catalog_items_page`: the accrual kinds including the
//! deleted ones, and the headers of one organization's documents for one month. A page of at most
//! [`PAGE_MAX`] stands for the whole set; a larger set is rejected, never truncated, because a
//! calculation over only some of the kinds or documents would be wrong without any warning.

use engine::platform::api::interactive::PAGE_MAX;
use engine::prelude::*;

/// All items matching `filter` (its `limit` is set here) in one bounded page; an internal error if
/// the catalog has more items than a page holds.
pub fn catalog_whole(
    ctx: &dyn engine::BoundedReads,
    mut filter: engine::CatalogFilter,
) -> Result<Vec<CatalogItem>> {
    filter.limit = Some(PAGE_MAX);
    filter.offset = None;
    let (items, total) = ctx.catalog_page(&filter)?;
    // saturate: a count that does not fit a `usize` is more than any page
    if match usize::try_from(total) {
        Ok(t) => t > items.len(),
        Err(_) => true,
    } {
        return Err(Error::internal(format!(
            "довідник «{}» має {total} елементів — більше, ніж {PAGE_MAX} на одній сторінці",
            filter.catalog_type
        )));
    }
    Ok(items)
}

/// The headers (header and totals) of every document of `filter` (its `limit` is set here), that
/// is, one organization's documents for one month, which a draft hook or the cheap check of
/// «Заповнити» reads ([`engine::InteractiveReads`]): one bounded page by the journal indexes; an
/// internal error when the page is full, never a truncated result.
pub fn document_heads_whole(
    ctx: &dyn engine::InteractiveReads,
    mut filter: DocFilter,
) -> Result<Vec<Document>> {
    filter.limit = Some(PAGE_MAX);
    filter.offset = None;
    let heads = ctx.document_heads_page(&filter)?;
    // saturate: a length that does not fit in `i64` counts as a full page
    if match i64::try_from(heads.len()) {
        Ok(n) => n >= PAGE_MAX,
        Err(_) => true,
    } {
        return Err(Error::internal(format!(
            "документів за умовою понад {PAGE_MAX} — більше, ніж на одній сторінці"
        )));
    }
    Ok(heads)
}

/// The posted documents of `org` of the types `types` that name one of `parties` in a party field,
/// dated `from..=to` (`None` leaves that end open), each once, in the order of the books (date,
/// sequence, id). Uses the core's party index
/// ([`engine::BoundedReads::posted_documents_of_party`]): bounded by the parties × the window,
/// regardless of the database size. Types the application does not know are left out.
pub fn posted_of_parties(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    types: &[&str],
    parties: &[Id],
    from: Option<chrono::NaiveDate>,
    to: Option<chrono::NaiveDate>,
) -> Result<Vec<Document>> {
    let types: Vec<&str> = types
        .iter()
        .copied()
        .filter(|t| ctx.app().document_meta(t).is_some())
        .collect();
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for p in parties {
        for d in
            ctx.posted_documents_of_party(org, &types, engine::typed::AnyItemRef(*p), from, to)?
        {
            if seen.insert(d.id) {
                out.push(d);
            }
        }
    }
    out.sort_by_key(|d| (d.date, d.seq, d.id));
    Ok(out)
}

/// The posted documents of `org` of the types `types` for the accounting months `from..=to` (the
/// header field `period`), in the order of the books. Uses the core's month index
/// ([`engine::BoundedReads::posted_documents_of_period`]): bounded by the organization × the
/// months. Types the application does not know are left out.
pub fn posted_of_months(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    types: &[&str],
    from: Period,
    to: Period,
) -> Result<Vec<Document>> {
    let types: Vec<&str> = types
        .iter()
        .copied()
        .filter(|t| ctx.app().document_meta(t).is_some())
        .collect();
    ctx.posted_documents_of_period(org, &types, from, to)
}
