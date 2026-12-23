//! A pass over many parties reads their posted documents in groups. «Заповнити» of the payroll
//! fills every employee, and each employee's calculation reads the documents that name him by the
//! index of the parties ([`ReadCtx::posted_documents_of_party`]: the vacations, the absences, the
//! deductions, the indexation, …) — about seven reads per person, 2 281 for a payroll of 306
//! people, checked again after every posting.
//!
//! Inside [`grouped_by_party`] such a read of one of the parties of the pass, of its organization,
//! is answered from one read of the documents of its types for **every** party of the pass, made at
//! the first such read and grouped by party: one read per set of types for the whole pass, however
//! many people there are. The answer is exactly that of the index: the same documents (posted, not
//! marked for deletion, naming the party in a party field, dated in the window by the date of the
//! reference), in the same order (date, sequence, id), each once. The read also notes the same
//! class for a verdict (the documents of the types of the organization). A read of another party,
//! of another organization or outside the pass reads the index.
//!
//! The pass holds the reads of a context, so no document changes while the groups live; they are
//! dropped when it ends.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;
use kernel::Id;

use crate::codes::CodeEnum;
use crate::ctx::ReadCtx;
use crate::document::Document;
use crate::error::Result;
use crate::platform::sql;

/// The number of parties in one statement of the grouped read: under the parameter limit of SQLite,
/// with room for the organization and the types.
const CHUNK: usize = 500;

struct Pass {
    /// The address of the context's connection.
    conn: usize,
    org: Id,
    parties: BTreeSet<Id>,
    /// By the set of the types (sorted): the documents of each party with the dates of their
    /// references to it.
    groups: BTreeMap<Vec<String>, ByParty>,
}

/// The documents of each party of a pass, with the dates of their references to it.
type ByParty = BTreeMap<Id, Vec<(Document, Vec<NaiveDate>)>>;

thread_local! {
    static PASSES: RefCell<Vec<Pass>> = const { RefCell::new(Vec::new()) };
}

fn key(conn: &rusqlite::Connection) -> usize {
    std::ptr::from_ref(conn).addr()
}

/// Runs `f` and groups the reads that find the documents of `parties` of `org` through the index of
/// the parties (see the module docs). `reads` is the context the groups are read from.
pub fn grouped_by_party<R>(
    reads: &dyn crate::posting::BoundedReads,
    org: &Id,
    parties: &[Id],
    f: impl FnOnce() -> R,
) -> R {
    let ctx = crate::platform::document::posting::reads::bounded_read_ctx(reads);
    PASSES.with(|p| {
        p.borrow_mut().push(Pass {
            conn: key(ctx.capture_key()),
            org: *org,
            parties: parties.iter().copied().collect(),
            groups: BTreeMap::new(),
        });
    });
    struct Pop;
    impl Drop for Pop {
        fn drop(&mut self) {
            PASSES.with(|p| p.borrow_mut().pop());
        }
    }
    let _pop = Pop;
    f()
}

/// The answer of a pass to [`ReadCtx::posted_documents_of_party`]. `None` if no pass of the
/// organization holds the party, and the index is read.
pub(crate) fn answer(
    ctx: &ReadCtx<'_>,
    org: &Id,
    types: &[&str],
    party: crate::typed::AnyItemRef,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> Result<Option<Vec<Document>>> {
    let party = &party.id();
    let k = key(ctx.capture_key());
    let mut set: Vec<String> = types.iter().map(|t| (*t).to_string()).collect();
    set.sort_unstable();
    set.dedup();
    let held = PASSES.with(|p| {
        p.borrow().iter().rev().find(|s| s.conn == k).and_then(|s| {
            (s.org == *org && s.parties.contains(party))
                .then(|| (s.groups.contains_key(&set), s.parties.clone()))
        })
    });
    let Some((loaded, parties)) = held else {
        return Ok(None);
    };
    if !loaded {
        let groups = load(ctx, org, &set, &parties)?;
        PASSES.with(|p| {
            if let Some(s) = p.borrow_mut().iter_mut().rev().find(|s| s.conn == k) {
                s.groups.insert(set.clone(), groups);
            }
        });
    }
    let in_window = |d: &NaiveDate| from.is_none_or(|f| *d >= f) && to.is_none_or(|t| *d <= t);
    Ok(PASSES.with(|p| {
        p.borrow()
            .iter()
            .rev()
            .find(|s| s.conn == k)
            .and_then(|s| s.groups.get(&set))
            .and_then(|g| g.get(party))
            .map(|docs| {
                docs.iter()
                    .filter(|(_, dates)| dates.iter().any(in_window))
                    .map(|(d, _)| d.clone())
                    .collect()
            })
            .or(Some(Vec::new()))
    }))
}

/// The posted documents of `types` of `org`, not marked for deletion, that name one of `parties` in
/// a party field: by party, in the order of the books, with the dates of their references.
fn load(ctx: &ReadCtx<'_>, org: &Id, types: &[String], parties: &BTreeSet<Id>) -> Result<ByParty> {
    let parties: Vec<&Id> = parties.iter().collect();
    // The references: by the primary key of the index (the party first), a chunk of parties a
    // statement.
    let mut refs: BTreeMap<(Id, Id), Vec<NaiveDate>> = BTreeMap::new();
    for chunk in parties.chunks(CHUNK) {
        let mut p = sql::SqlParams::new();
        let items = p.push_list(chunk.iter().map(|i| i.to_string()));
        let o = p.push(*org);
        let ts = p.push_list(types.iter().cloned());
        let text = format!(
            "SELECT item_id, doc_id, date FROM drv_core_document_refs
              WHERE item_id IN {items} AND org_id = {o} AND type IN {ts} AND party = 1"
        );
        let mut stmt = ctx.conn().prepare(&text)?;
        let rows = stmt.query_map(p.refs().as_slice(), |r| {
            Ok((
                r.get::<_, Id>(0)?,
                r.get::<_, Id>(1)?,
                r.get::<_, NaiveDate>(2)?,
            ))
        })?;
        for row in rows {
            let (item, doc, date) = row?;
            refs.entry((item, doc)).or_default().push(date);
        }
    }
    let ids: Vec<Id> = refs
        .keys()
        .map(|(_, d)| *d)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut docs: BTreeMap<Id, Document> = BTreeMap::new();
    for chunk in ids.chunks(CHUNK) {
        let mut p = sql::SqlParams::new();
        let text = format!(
            "SELECT {} FROM pri_core_documents WHERE id IN {}
               AND status = {} AND deletion_mark = 0",
            crate::platform::document::DOC_COLS,
            p.push_list(chunk.iter().map(|i| i.to_string())),
            p.push(crate::DocStatus::Posted.sql())
        );
        let mut stmt = ctx.conn().prepare(&text)?;
        let rows = stmt.query_map(p.refs().as_slice(), crate::platform::document::row_to_doc)?;
        let mut page: Vec<Document> = rows.collect::<rusqlite::Result<_>>()?;
        // The cost columns of their entries.
        ctx.lay_posted_costs(&mut page, crate::platform::document::Read::Whole)?;
        for d in page {
            docs.insert(d.id, d);
        }
    }
    let mut out: ByParty = BTreeMap::new();
    for ((item, doc), dates) in refs {
        if let Some(d) = docs.get(&doc) {
            out.entry(item).or_default().push((d.clone(), dates));
        }
    }
    for list in out.values_mut() {
        list.sort_by_key(|(d, _)| (d.date, d.seq, d.id));
    }
    Ok(out)
}
