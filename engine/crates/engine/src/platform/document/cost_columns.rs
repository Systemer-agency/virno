//! Document cost columns: a table column holding the cost a calculator books for the row
//! ([`DocumentTypeMeta::cost_column`]), the total that sums it, and what is left of another column
//! after the cost ([`DocumentTypeMeta::cost_rest`]: the markup of a transfer into a store = its
//! sale value − the cost).
//!
//! **A document shows the amounts of its entries.** Filling a draft writes an estimate of the cost
//! as of the draft's moment ([`crate::stock::estimate_issues`], an
//! [`Estimated`](crate::stock::Estimated) amount). A posted document is read with the cost the
//! calculator `source` wrote for its rows: [`PostedTotals`], laid over the stored body on every
//! [`ReadCtx`] read (`doc.get`, `doc.list` and its sort by amount, print, reports, the typed reads
//! of the modules). A retroactive cost recalculation changes the entries, so it changes the
//! document without reposting it. It never rewrites the stored body (the calculator writes only its
//! own derived rows). The writes of a document's lifecycle read the stored body
//! ([`ReadCtx::stored_document_opt`]): saving, posting and unposting keep the fill's estimate, not
//! the figures of the books.
//!
//! **The row of an entry.** The entries of a costing request carry its line. When posting a type
//! with a cost table, the request for part `p` of row `i` in a table of `n` rows gets line
//! [`cost_line`]`(n, i, p)` = `p·n + i + 1`, and [`row_of_line`] reads it back. A row is one
//! request (part 0) unless the posting splits it, as «Списання товарів» splits natural loss within
//! the norms from the shortage beyond them. Rule Т12 `engine.cost_columns_equal_entries`
//! (`platform::integrity::guarantees`) checks the numbering against the stored requests.

use std::collections::{BTreeMap, HashMap, HashSet};

use kernel::{Amount, Id};

use super::{DocStatus, Document, Read};
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::fields::{Fields, Row};
use crate::meta::{CostColumn, CostRows, DocumentTypeMeta, FieldKind};
use crate::platform::sql::{Sql, SqlParams};
use crate::typed::FieldValue;

/// The line of the costing request (and its entries) for part `part` of row `row` in a cost table
/// of `rows` rows: `part · rows + row + 1`. The rows come first (part 0, lines `1..=rows`), then
/// the second parts of the rows a posting splits, in row order.
pub fn cost_line(rows: usize, row: usize, part: usize) -> Result<i64> {
    part.checked_mul(rows)
        .and_then(|l| l.checked_add(row))
        .and_then(|l| l.checked_add(1))
        // saturate: a line past i64 is the error below, not a value
        .and_then(|l| i64::try_from(l).ok())
        .ok_or_else(|| Error::internal("забагато рядків у таблиці собівартості"))
}

/// The row, in a cost table of `rows` rows, that entry line `line` belongs to ([`cost_line`]);
/// `None` if the line is outside the table (the header, line 0, or a table without rows).
pub fn row_of_line(rows: usize, line: i64) -> Option<usize> {
    // saturate: a table past i64 rows or without rows has no line of an entry
    let rows_n = i64::try_from(rows).ok().filter(|n| *n > 0)?;
    if line < 1 {
        return None;
    }
    // saturate: the remainder of a positive line by the rows is a row (never negative)
    usize::try_from((line - 1) % rows_n).ok()
}

/// The cost of a row of a posted document as its entries give it: only [`PostedTotals`] makes
/// one, so an estimate of a fill ([`crate::stock::Estimated`]) never passes for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(transparent)]
pub struct PostedCost(Amount);

impl PostedCost {
    /// The amount of the entries.
    pub fn amount(self) -> Amount {
        self.0
    }
}

/// The figures of one cost column of a posted document: the cost of each row and the total.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostedColumn {
    pub column: CostColumn,
    /// Per table row (empty for a head read without its tables); `None` if the row has no entries
    /// from the source (a [`CostRows::Valued`] row valued otherwise).
    pub rows: Vec<Option<PostedCost>>,
    pub total: PostedCost,
}

/// The cost columns of a posted document read from the entries of their calculators.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PostedTotals {
    pub columns: Vec<PostedColumn>,
}

/// Entry sums of a source by recorder and line.
type LineSums = HashMap<Id, BTreeMap<i64, Amount>>;

impl PostedTotals {
    /// The cost columns of `doc` built from `lines` (per document line, the sums of the entries
    /// from the source of `meta`); `tables` says whether the document carries its tables (a head
    /// gets only totals).
    fn of(
        meta: &DocumentTypeMeta,
        doc: &Document,
        lines: &BTreeMap<i64, Amount>,
        tables: bool,
    ) -> Result<Self> {
        let mut columns: Vec<PostedColumn> = Vec::new();
        for c in &meta.cost_columns {
            let n = doc.rows(&c.table).len();
            let (rows, total) = match &c.rest_of {
                None if tables => {
                    let mut rows: Vec<Option<Amount>> = vec![None; n];
                    for (line, amount) in lines {
                        if let Some(r) = row_of_line(n, *line).and_then(|i| rows.get_mut(i)) {
                            *r = Some(match *r {
                                Some(sum) => sum + *amount,
                                None => *amount,
                            });
                        }
                    }
                    let total = rows.iter().flatten().copied().sum();
                    (rows, total)
                }
                // A head: the entries on the row lines (there are none on the header, rule Т12).
                None => (
                    Vec::new(),
                    lines
                        .iter()
                        .filter(|(l, _)| **l >= 1)
                        .map(|(_, a)| *a)
                        .sum(),
                ),
                Some(of) => {
                    let cost = columns
                        .iter()
                        .find(|p| p.column.table == c.table && p.column.rest_of.is_none())
                        .ok_or_else(|| {
                            Error::internal(format!(
                                "колонка «{}» — залишок після собівартості без колонки собівартості",
                                c.column
                            ))
                        })?;
                    if tables {
                        let mut rows = Vec::with_capacity(n);
                        for (i, row) in doc.rows(&c.table).iter().enumerate() {
                            // saturate: a blank value of a stored row is zero, as the fill wrote it
                            let value = row.opt_amount(of)?.unwrap_or_default();
                            // saturate: a row without entries of the source has no cost
                            let cost = cost.rows.get(i).copied().flatten().unwrap_or_default();
                            rows.push(Some(value - cost.amount()));
                        }
                        let total = rows.iter().flatten().copied().sum();
                        (rows, total)
                    } else {
                        (Vec::new(), rest_total_of_head(doc, c, cost)?)
                    }
                }
            };
            columns.push(PostedColumn {
                column: c.clone(),
                rows: rows.into_iter().map(|r| r.map(PostedCost)).collect(),
                total: PostedCost(total),
            });
        }
        Ok(PostedTotals { columns })
    }

    /// Writes the figures into the body of `doc` (row cells and totals).
    fn lay_over(&self, doc: &mut Document) {
        for p in &self.columns {
            if let Some(rows) = doc.tables.get_mut(&p.column.table) {
                for (row, cost) in rows.iter_mut().zip(&p.rows) {
                    match (cost, p.column.rows) {
                        (Some(cost), _) => put(row, &p.column.column, cost.amount()),
                        (None, CostRows::Every) => put(row, &p.column.column, Amount::ZERO),
                        // A row valued otherwise has no cost of the calculator: the stored estimate
                        // of its fill is not shown for one.
                        (None, CostRows::Valued) => {
                            row.remove(&p.column.column);
                        }
                    }
                }
            }
            if let Some(t) = &p.column.total {
                put(&mut doc.totals, t, p.total.amount());
            }
        }
    }
}

/// The rest total of a head (no rows): the value the rest is taken from, less the posted cost. The
/// stored rest and stored cost add up to that value, because the fill wrote them so.
fn rest_total_of_head(doc: &Document, c: &CostColumn, cost: &PostedColumn) -> Result<Amount> {
    let stored_rest = match &c.total {
        // saturate: a blank total of a stored head is zero, as the fill wrote it
        Some(t) => doc.totals.opt_amount(t)?.unwrap_or_default(),
        None => Amount::ZERO,
    };
    let stored_cost = match &cost.column.total {
        // saturate: a blank total of a stored head is zero, as the fill wrote it
        Some(t) => doc.totals.opt_amount(t)?.unwrap_or_default(),
        None => Amount::ZERO,
    };
    Ok(stored_rest + stored_cost - cost.total.amount())
}

/// Writes an amount into a cell as the typed fields write it.
fn put(row: &mut Row, key: &str, amount: Amount) {
    row.insert(key.to_string(), amount.write_value());
}

/// Whether a document is read with the figures from its entries: it is posted and its type has a
/// cost column.
fn shown_from_entries<'m>(app: &'m crate::App, doc: &Document) -> Option<&'m DocumentTypeMeta> {
    if doc.status != DocStatus::Posted {
        return None;
    }
    app.document_meta(&doc.doc_type)
        .filter(|m| !m.cost_columns.is_empty())
}

/// The cost column source of a type (one per type, `App::build`).
fn source_of(meta: &DocumentTypeMeta) -> Option<&str> {
    meta.cost_columns.first().map(|c| c.source.as_str())
}

impl ReadCtx<'_> {
    /// The cost columns of a posted document whose type has them, taken from its entries
    /// ([`PostedTotals`]); `None` for a draft or a type without cost columns.
    pub fn posted_totals(&self, doc: &Document) -> Result<Option<PostedTotals>> {
        let Some(meta) = shown_from_entries(self.app(), doc) else {
            return Ok(None);
        };
        let Some(source) = source_of(meta).map(str::to_string) else {
            return Ok(None);
        };
        let ids = HashSet::from([doc.id]);
        let sums = self.cost_line_sums(&source, &ids)?;
        let empty = BTreeMap::new();
        // saturate: a posted document without entries of the source has no cost
        let lines = sums.get(&doc.id).unwrap_or(&empty);
        Ok(Some(PostedTotals::of(meta, doc, lines, true)?))
    }

    /// Lays the cost columns of the posted documents of `docs` over their stored bodies: one
    /// query of the entries per source for the whole page.
    pub(super) fn lay_posted_costs(&self, docs: &mut [Document], read: Read) -> Result<()> {
        let app = self.app();
        let mut by_source: BTreeMap<String, HashSet<Id>> = BTreeMap::new();
        for d in docs.iter() {
            if let Some(m) = shown_from_entries(app, d)
                && let Some(s) = source_of(m)
            {
                by_source.entry(s.to_string()).or_default().insert(d.id);
            }
        }
        if by_source.is_empty() {
            return Ok(());
        }
        let mut sums: LineSums = HashMap::new();
        for (source, ids) in &by_source {
            sums.extend(self.cost_line_sums(source, ids)?);
        }
        let empty = BTreeMap::new();
        for d in docs.iter_mut() {
            let Some(meta) = shown_from_entries(app, d) else {
                continue;
            };
            // saturate: a posted document without entries of the source has no cost
            let lines = sums.get(&d.id).unwrap_or(&empty);
            let posted = PostedTotals::of(meta, d, lines, matches!(read, Read::Whole))?;
            posted.lay_over(d);
        }
        Ok(())
    }

    /// Sums the entries of `source` for the recorders `ids`, by line.
    fn cost_line_sums(&self, source: &str, ids: &HashSet<Id>) -> Result<LineSums> {
        // The input class of this read for a verdict: the entries of the books (the document reads
        // noted their own class).
        let _entries = crate::platform::verdict::capture::typed(
            self.capture_key(),
            crate::platform::verdict::Input::any_date(crate::platform::verdict::What::Class(
                crate::platform::ledger::writer::InputClass::Entries,
            )),
        );
        let mut p = SqlParams::new();
        let source_ph = p.push(source.to_string());
        let of_ids = p.ids_in("recorder_id", ids, false);
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT recorder_id, line_no, SUM(amount) FROM led_core_gl_entries
              WHERE source = {source_ph} AND {of_ids} GROUP BY recorder_id, line_no"
        ))?;
        let rows = stmt.query_map(p.refs().as_slice(), |r| {
            Ok((r.get::<_, Id>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
        })?;
        let mut out: LineSums = HashMap::new();
        for row in rows {
            let (id, line, amount) = row?;
            out.entry(id)
                .or_default()
                .insert(line, Amount::from_scaled(amount));
        }
        Ok(out)
    }
}

/// The document amount a journal sorts by (`DocOrderBy::Total`). For posted documents of types
/// whose cost column sums into `total` (or `amount`), it is the sum of the source's entries on row
/// lines, as [`ReadCtx::document_opt`] shows it; `None` if there is no such type. Other documents
/// sort by their stored `total` (or `amount`).
pub(super) fn order_total_sql(app: &crate::App, p: &mut SqlParams) -> Option<Sql> {
    const TOTAL: &str = store::totals_value!("total");
    const AMOUNT: &str = store::totals_value!("amount");
    let mut arms: Vec<Sql> = Vec::new();
    for m in app.document_metas() {
        let Some(c) = m.cost_columns.iter().find(|c| c.rest_of.is_none()) else {
            continue;
        };
        if !matches!(c.total.as_deref(), Some("total" | "amount")) {
            continue;
        }
        let (ty, source) = (p.push(m.code.clone()), p.push(c.source.clone()));
        let posted = p.push(DocStatus::Posted.code().to_string());
        arms.push(crate::sql!(
            "WHEN type = {ty} AND status = {posted} THEN (SELECT COALESCE(SUM(g.amount), 0) / 100.0 \
             FROM led_core_gl_entries g WHERE g.recorder_id = pri_core_documents.id \
             AND g.source = {source} AND g.line_no >= 1)"
        ));
    }
    if arms.is_empty() {
        return None;
    }
    let arms = Sql::join(arms, " ");
    Some(crate::sql!(
        "(CASE {} ELSE CAST(COALESCE({TOTAL}, {AMOUNT}) AS REAL) END)",
        arms.sql_text()
    ))
}

/// Problems in a type's cost column declarations (`App::build`). It checks that the table and
/// column exist, the column is an amount, the total is a labelled total of the type, there is one
/// cost table and one cost column per type, and a rest has a cost column in its table and is taken
/// from an amount column.
pub fn declaration_problems(meta: &DocumentTypeMeta) -> Vec<String> {
    let mut out = Vec::new();
    let at = |what: String| format!("document `{}`: cost column {what}", meta.code);
    let amount_column = |table: &str, column: &str| -> Option<String> {
        let Some(t) = meta.tables.iter().find(|t| t.name == table) else {
            return Some(format!("`{table}.{column}`: no table `{table}`"));
        };
        match t.fields.iter().find(|f| f.name == column) {
            None => Some(format!("`{table}.{column}`: no column `{column}`")),
            Some(f) if f.kind != FieldKind::Amount => {
                Some(format!("`{table}.{column}`: the column is not an amount"))
            }
            Some(_) => None,
        }
    };
    let costs: Vec<&CostColumn> = meta
        .cost_columns
        .iter()
        .filter(|c| c.rest_of.is_none())
        .collect();
    if costs.len() > 1 {
        out.push(at(format!(
            "`{}` and `{}`: one cost column per type",
            costs[0].column, costs[1].column
        )));
    }
    for c in &meta.cost_columns {
        if let Some(p) = amount_column(&c.table, &c.column) {
            out.push(at(p));
        }
        if c.rows == CostRows::Valued {
            let required = meta
                .tables
                .iter()
                .find(|t| t.name == c.table)
                .and_then(|t| t.fields.iter().find(|f| f.name == c.column))
                .is_some_and(|f| f.required);
            if required || c.total.is_some() || c.rest_of.is_some() {
                out.push(at(format!(
                    "`{}.{}`: a column of the valued rows is optional, without a total or a rest",
                    c.table, c.column
                )));
            }
        }
        if let Some(t) = &c.total
            && !meta.total_labels.iter().any(|l| &l.key == t)
        {
            out.push(at(format!(
                "`{}.{}`: the total `{t}` has no label (`total_labels`)",
                c.table, c.column
            )));
        }
        if c.source.is_empty() {
            out.push(at(format!("`{}.{}`: no source", c.table, c.column)));
        }
        if let Some(of) = &c.rest_of {
            if let Some(p) = amount_column(&c.table, of) {
                out.push(at(format!("`{}` is the rest of {p}", c.column)));
            }
            if !costs.iter().any(|k| k.table == c.table) {
                out.push(at(format!(
                    "`{}.{}`: a rest without a cost column of its table",
                    c.table, c.column
                )));
            }
        }
        if costs.first().is_some_and(|k| k.table != c.table) {
            out.push(at(format!(
                "`{}.{}`: one cost table per type",
                c.table, c.column
            )));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_reads_back_to_its_row() {
        // Three rows: lines 1..3 are the rows, 4..6 the second parts.
        assert_eq!(cost_line(3, 0, 0).unwrap(), 1);
        assert_eq!(cost_line(3, 2, 0).unwrap(), 3);
        assert_eq!(cost_line(3, 1, 1).unwrap(), 5);
        for row in 0..3 {
            for part in 0..2 {
                assert_eq!(row_of_line(3, cost_line(3, row, part).unwrap()), Some(row));
            }
        }
        assert_eq!(row_of_line(3, 0), None);
        assert_eq!(row_of_line(0, 1), None);
    }
}
