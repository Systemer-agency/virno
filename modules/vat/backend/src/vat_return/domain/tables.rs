//! The rows of DPS form tables (Д1, Д2, Д3 and the tables of a clarifying calculation), as pure
//! logic: read from the form data by their key and value columns, summed by key, with the storno
//! rows between a filed and a corrected table, and written back.

use engine::prelude::*;
use regforms::FormData;

/// A table of an annex as rows: key columns (text) and value columns (numbers).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableRow {
    pub key: Vec<String>,
    pub values: Vec<Decimal>,
}

/// Columns of a table of an annex.
#[derive(Debug, Clone, Copy)]
pub struct TableSpec {
    pub key: &'static [&'static str],
    pub values: &'static [&'static str],
}

fn text_of(v: &regforms::FieldValue) -> String {
    match v {
        regforms::FieldValue::Text(s) => s.trim().to_string(),
        regforms::FieldValue::Number(d) => d.normalize().to_string(),
        regforms::FieldValue::Date(d) => d.format("%d%m%Y").to_string(),
        regforms::FieldValue::Flag(b) => if *b { "1" } else { "" }.to_string(),
    }
}

/// The rows of a table of `d` (in `ROWNUM` order). A value column that holds a text that is not a
/// number is an error: a zero in its place would be «раніше подано» of a clarifying calculation.
pub fn table_rows(d: &FormData, spec: TableSpec) -> Result<Vec<TableRow>> {
    let mut rownums: Vec<u32> = spec
        .key
        .iter()
        .chain(spec.values.iter())
        .filter_map(|t| d.rows.get(*t))
        .flat_map(|m| m.keys().copied())
        .collect();
    rownums.sort_unstable();
    rownums.dedup();
    rownums
        .into_iter()
        .map(|n| {
            let key = spec
                .key
                .iter()
                .map(|t| {
                    d.rows
                        .get(*t)
                        .and_then(|m| m.get(&n))
                        .map(text_of)
                        // saturate: a cell missing from the stored form is blank
                        .unwrap_or_default()
                })
                .collect();
            let mut values = Vec::with_capacity(spec.values.len());
            for t in spec.values {
                let v = regforms::filed::cell_number(d, t, n).map_err(Error::internal)?;
                // saturate: a cell missing from the stored form is zero (the form leaves it
                // blank)
                values.push(v.unwrap_or_default().decimal());
            }
            Ok(TableRow { key, values })
        })
        .collect()
}

/// The rows of a table in several files, summed by key ([`merge`]).
pub fn merged_rows<'a>(
    forms: impl IntoIterator<Item = &'a FormData>,
    spec: TableSpec,
) -> Result<Vec<TableRow>> {
    let mut rows = Vec::new();
    for f in forms {
        rows.extend(table_rows(f, spec)?);
    }
    Ok(merge(rows))
}

/// Rows of several documents summed by key (first appearance order); rows that sum to zero are
/// dropped.
pub fn merge(rows: impl IntoIterator<Item = TableRow>) -> Vec<TableRow> {
    let mut out: Vec<TableRow> = Vec::new();
    for r in rows {
        match out.iter_mut().find(|o| o.key == r.key) {
            Some(o) => {
                for (a, b) in o.values.iter_mut().zip(&r.values) {
                    *a += *b;
                }
            }
            None => out.push(r),
        }
    }
    out.retain(|r| r.values.iter().any(|v| !v.is_zero()));
    out
}

/// Storno rows of a clarifying calculation (Порядок № 21 розд. VI п. 8): for every row whose
/// values changed, the filed row with the sign «−» and then the correct row.
pub fn storno(filed: &[TableRow], corrected: &[TableRow]) -> Vec<TableRow> {
    let mut keys: Vec<&Vec<String>> = Vec::new();
    for r in filed.iter().chain(corrected) {
        if !keys.contains(&&r.key) {
            keys.push(&r.key);
        }
    }
    let mut out = Vec::new();
    for k in keys {
        let a = filed.iter().find(|r| &r.key == k);
        let b = corrected.iter().find(|r| &r.key == k);
        if a.map(|r| &r.values) == b.map(|r| &r.values) {
            continue;
        }
        if let Some(a) = a {
            out.push(TableRow {
                key: a.key.clone(),
                values: a.values.iter().map(|v| -*v).collect(),
            });
        }
        if let Some(b) = b {
            out.push(b.clone());
        }
    }
    out
}

/// Writes rows into the table columns of `d` from row 1.
pub fn put_rows(d: &mut FormData, spec: TableSpec, rows: &[TableRow]) {
    for (n, r) in (1u32..).zip(rows.iter()) {
        for (tag, v) in spec.key.iter().zip(&r.key) {
            if !v.is_empty() {
                d.cell(tag, n, v.as_str());
            }
        }
        for (tag, v) in spec.values.iter().zip(&r.values) {
            if !v.is_zero() {
                d.cell(tag, n, Amount::new(*v));
            }
        }
    }
}

/// The sum of a value column of rows.
pub fn column_sum(rows: &[TableRow], index: usize) -> Amount {
    Amount::new(rows.iter().map(|r| r.values[index]).sum())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(k: &str, v: i64) -> TableRow {
        TableRow {
            key: vec![k.into()],
            values: vec![Decimal::from(v)],
        }
    }

    #[test]
    fn storno_gives_the_changed_rows_only() {
        let filed = vec![row("A", 100), row("B", 50)];
        let corrected = vec![row("A", 100), row("B", 30), row("C", 5)];
        let s = storno(&filed, &corrected);
        assert_eq!(s, vec![row("B", -50), row("B", 30), row("C", 5)]);
    }

    #[test]
    fn merge_sums_by_key_and_drops_zero_rows() {
        let m = merge(vec![
            row("A", 100),
            row("B", 50),
            row("B", -50),
            row("A", 1),
        ]);
        assert_eq!(m, vec![row("A", 101)]);
    }
}
