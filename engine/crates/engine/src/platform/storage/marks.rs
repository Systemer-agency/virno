//! Document marks (`DerivedKind::Marks(Marks::Of)`): a row `(mark, doc_id → org_id)` for every mark
//! that its rule says a document carries now ([`MarkRule::judge`], a function of the document over
//! the state the write left). One function serves three users, so the owner of the rule needs no
//! separate code: the writer of a call writes `judge(now) − stored` for the documents the call
//! touched ([`write`]), the rebuild judges every document of the rule's types ([`rebuild`]), and
//! the check compares the two ([`check`]).
//!
//! The table of such a declaration has exactly the columns `mark, doc_id, org_id` (the build of the
//! app rejects any other, [`shape_errors`]): the read by the owner is bounded by mark and
//! organization (O(marked documents)).

use std::collections::BTreeMap;

use kernel::Id;
use rusqlite::OptionalExtension;

use super::Table;
use super::tiers::MarkRule;
use crate::ctx::{ReadCtx, WriteCtx};
use crate::document::DocFilter;
use crate::error::Result;
use crate::platform::write_guard::platform_write;

/// The columns of a table of marks, in order.
pub(crate) const COLUMNS: [&str; 3] = ["mark", "doc_id", "org_id"];

/// Reports a problem with `t` as the table of a mark declaration: its columns must be [`COLUMNS`].
pub(crate) fn shape_errors(t: &Table) -> Option<String> {
    let have: Vec<&str> = t.columns().iter().map(|c| c.name()).collect();
    (have != COLUMNS).then(|| {
        format!(
            "таблиця позначок {} має стовпці {have:?}, а не {COLUMNS:?}",
            t.name()
        )
    })
}

/// Every mark the rule gives now, as `(mark, document) → organization`.
fn wanted(r: &ReadCtx<'_>, rule: &dyn MarkRule) -> Result<BTreeMap<(String, Id), Id>> {
    let types = rule.types(r.app());
    let mut out = BTreeMap::new();
    if types.is_empty() {
        return Ok(out);
    }
    let docs = r.all_documents(&DocFilter {
        types: Some(types.iter().map(|t| (*t).to_string()).collect()),
        include_deleted: Some(true),
        ascending: true,
        ..Default::default()
    })?;
    for d in docs {
        for (code, holds) in rule.judge(r, &d)? {
            if holds {
                out.insert((code.to_string(), d.id), d.org);
            }
        }
    }
    Ok(out)
}

/// The stored marks of the table `t`.
fn stored(r: &ReadCtx<'_>, t: &Table) -> Result<BTreeMap<(String, Id), Id>> {
    let mut stmt = r.conn().prepare(&format!(
        "SELECT mark, doc_id, org_id FROM {}",
        crate::platform::sql::table(t.name())
    ))?;
    let rows = stmt.query_map([], |row| {
        Ok((
            (row.get::<_, String>(0)?, row.get::<_, Id>(1)?),
            row.get::<_, Id>(2)?,
        ))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Writes into `t` the marks of every document of the types of `rule`; the caller has emptied `t`.
pub(super) fn rebuild(ctx: &mut WriteCtx<'_>, t: &Table, rule: &dyn MarkRule) -> Result<()> {
    let marks = {
        let _hold = crate::posting::ReadOnlyPhase::begin(ctx.conn());
        wanted(&ctx.read(), rule)?
    };
    let conn = ctx.conn();
    let sql = format!(
        "INSERT INTO {}(mark, doc_id, org_id) VALUES (?1, ?2, ?3)",
        crate::platform::sql::table(t.name())
    );
    for ((code, id), org) in marks {
        platform_write(|| conn.execute(&sql, (code.as_str(), id.to_string(), org.to_string())))?;
    }
    Ok(())
}

/// Describes the marks stored in `t` that `rule` does not give, and those it gives that `t` lacks
/// (at most 20).
pub(super) fn check(r: &ReadCtx<'_>, t: &Table, rule: &dyn MarkRule) -> Result<Vec<String>> {
    let (want, have) = (wanted(r, rule)?, stored(r, t)?);
    let mut out = Vec::new();
    for (k, org) in &want {
        if have.get(k) != Some(org) {
            out.push(format!("позначки «{}» документа {} немає", k.0, k.1));
        }
    }
    for k in have.keys() {
        if !want.contains_key(k) {
            out.push(format!("зайва позначка «{}» документа {}", k.0, k.1));
        }
    }
    out.truncate(20);
    Ok(out)
}

/// Writes into `t` the marks of the documents `docs` as `rule` judges them now, at the commit stage
/// of a call, after all its writes. Only changes are written: if the judgement gives the stored
/// mark, the row stays as it is. A document that is no longer stored loses every mark.
pub(crate) fn write(
    ctx: &mut WriteCtx<'_>,
    t: &Table,
    rule: &dyn MarkRule,
    docs: impl IntoIterator<Item = Id>,
) -> Result<()> {
    // (mark, document, its organization if it carries the mark); a `None` mark means every mark of
    // a document that is gone
    let mut out: Vec<(Option<&'static str>, Id, Option<Id>)> = Vec::new();
    {
        let _hold = crate::posting::ReadOnlyPhase::begin(ctx.conn());
        let r = ctx.read();
        for id in docs {
            match r.document_opt(&id)? {
                Some(d) => {
                    for (code, holds) in rule.judge(&r, &d)? {
                        out.push((Some(code), id, holds.then_some(d.org)));
                    }
                }
                None => out.push((None, id, None)),
            }
        }
    }
    let conn = ctx.conn();
    let name = crate::platform::sql::table(t.name());
    for (code, id, org) in out {
        let Some(code) = code else {
            let sql = format!("DELETE FROM {name} WHERE doc_id = ?1");
            platform_write(|| conn.execute(&sql, [id.to_string()]))?;
            continue;
        };
        let stored: Option<String> = conn
            .prepare_cached(&format!(
                "SELECT org_id FROM {name} WHERE mark = ?1 AND doc_id = ?2"
            ))?
            .query_row((code, id.to_string()), |r| r.get(0))
            .optional()?;
        if stored == org.map(|o| o.to_string()) {
            continue;
        }
        let delete = format!("DELETE FROM {name} WHERE mark = ?1 AND doc_id = ?2");
        platform_write(|| conn.execute(&delete, (code, id.to_string())))?;
        if let Some(org) = org {
            let insert = format!("INSERT INTO {name}(mark, doc_id, org_id) VALUES (?1, ?2, ?3)");
            platform_write(|| conn.execute(&insert, (code, id.to_string(), org.to_string())))?;
        }
    }
    Ok(())
}
