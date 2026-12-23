//! The presented values of № 1-підприємництво, by algorithm R of the kernel ([`kernel::thousands`]:
//! one rule of a presented value for every form in thousands) with the controls of the form and
//! this rule: a total is rounded from its own exact value, and its difference goes to the
//! components, one unit each, the «інші» line of the formula first (1190, 2190, «Інші зміни
//! вартості активів»); a zero line takes nothing and no line changes its sign.
//!
//! Units (Роз'яснення Держстату до № 1-підприємництво від 10.07.2025 № 19.1.2-12/33-25, розд. I
//! п. 3): «тисячі гривень з одним десятковим знаком, крім показників розділів "Наявність і рух
//! необоротних активів, амортизація", "Капітальні інвестиції" – тисячі гривень у цілих числах».
//!
//! Sections 8 and 9.1 add up both by rows and by columns. They are rounded in two passes: the state
//! columns (the value at the start and the end of the year; гр. 1 of 9.1) top-down over the rows of
//! the form, then every row across its columns with those values fixed; the totals of the other
//! columns are the sums of the presented rows (like «Разом» of form № 4).

use std::collections::BTreeMap;

use kernel::Amount;
use kernel::thousands::{RoundSpec, Rounded, round};
use serde::Deserialize;

/// The step for thousands with one decimal (100 UAH).
pub const TENTHS: u32 = 100;
/// The step for whole thousands.
pub const WHOLE: u32 = 1000;

/// The rounding data of a two-dimensional section of the form (`editions.json`).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SectionRounding {
    /// The row totals: row → `"A+B+…"` (the controls of the form: «сума ряд. 1100, 1300»).
    pub rows: BTreeMap<String, String>,
    /// The key totals: rounded from their exact values, never a receiver of a difference.
    pub key: Vec<String>,
    /// The «інші» rows of a total, in the order of preference.
    #[serde(default)]
    pub others: BTreeMap<String, Vec<String>>,
    /// The state columns, which are rounded first, top-down over the rows.
    pub state_columns: Vec<String>,
    /// The control of a row across its columns: `"11=1+2+3-5+10"`.
    pub balance: String,
    /// The «інші» columns of a row control («Інші зміни вартості активів»).
    #[serde(default)]
    pub balance_others: Vec<String>,
    /// «у тому числі» columns and their column (`["4", "3"]`: гр. 4 із гр. 3).
    #[serde(default)]
    pub memos: Vec<(String, String)>,
    /// Columns of a row that are another column of it: row → `[(column, source)]` (land and the
    /// unfinished investments are not depreciated: the residual value is the original one).
    #[serde(default)]
    pub same_as: BTreeMap<String, Vec<(String, String)>>,
}

/// `"A+B-C"` → `[(1, A), (1, B), (-1, C)]`.
fn terms(formula: &str) -> Vec<(i64, String)> {
    let mut out = Vec::new();
    let mut sign = 1;
    let mut code = String::new();
    for ch in formula.chars().filter(|c| !c.is_whitespace()) {
        if ch == '+' || ch == '-' {
            if !code.is_empty() {
                out.push((sign, std::mem::take(&mut code)));
            }
            sign = if ch == '-' { -1 } else { 1 };
        } else {
            code.push(ch);
        }
    }
    if !code.is_empty() {
        out.push((sign, code));
    }
    out
}

/// One column: the total `total` of the lines `lines` (in the order of the form), with the total as
/// a key line (the form says «Усього по підприємству (рядок 300) (сума рядків за видами економічної
/// діяльності)», «ряд. 400 … (сума рядків 401÷488 гр.1)»).
pub fn total_of(total: &str, lines: &[(String, Amount)], step: u32) -> Rounded {
    let sum = lines.iter().fold(Amount::ZERO, |a, (_, v)| a + *v);
    let mut exact: BTreeMap<String, Amount> = lines.iter().cloned().collect();
    exact.insert(total.to_string(), sum);
    let spec = RoundSpec {
        formulas: BTreeMap::from([(
            total.to_string(),
            lines.iter().map(|(l, _)| (1, l.clone())).collect(),
        )]),
        order: std::iter::once(total.to_string())
            .chain(lines.iter().map(|(l, _)| l.clone()))
            .collect(),
        roots: vec![total.to_string()],
        protected: [total.to_string()].into(),
        ..RoundSpec::default()
    };
    round(&exact, &spec, step)
}

/// A line outside every formula of the form: `R(exact)`.
pub fn own(exact: Amount, step: u32) -> i64 {
    round(
        &BTreeMap::from([(String::new(), exact)]),
        &RoundSpec::default(),
        step,
    )
    .get("")
}

/// The presented values of a two-dimensional section. `cells` maps row → column → exact UAH (the
/// rows in the order of the form, every row with every column); `outside` lists the rows that are
/// not in the totals of `data.rows` (1400, 1500 of section 8; the «із ряд.» rows of 9.1). Returns
/// row → column → units of `step`.
pub fn section(
    data: &SectionRounding,
    cells: &[(String, BTreeMap<String, Amount>)],
    step: u32,
) -> BTreeMap<String, BTreeMap<String, i64>> {
    let order: Vec<String> = cells.iter().map(|(r, _)| r.clone()).collect();
    let row_formulas: BTreeMap<String, Vec<(i64, String)>> = data
        .rows
        .iter()
        .map(|(r, f)| (r.clone(), terms(f)))
        .collect();
    let components: Vec<&String> = row_formulas.values().flatten().map(|(_, c)| c).collect();
    let exact_of = |row: &str, col: &str| -> Amount {
        cells
            .iter()
            .find(|(r, _)| r == row)
            .and_then(|(_, c)| c.get(col).copied())
            // saturate: a cell that the section does not have is blank on the form, so it is zero
            .unwrap_or(Amount::ZERO)
    };
    // Pass 1: the columns of a state top-down over the rows.
    let rows_spec = RoundSpec {
        formulas: row_formulas.clone(),
        order: order.clone(),
        roots: row_formulas
            .keys()
            .filter(|r| !components.contains(r))
            .cloned()
            .collect(),
        protected: data.key.iter().cloned().collect(),
        others: data.others.clone(),
        ..RoundSpec::default()
    };
    // saturate: the control in the data always has «=» (checked by the unit test of the editions);
    // without it the row has no components and every column is its own R(exact)
    let (target, parts) = data.balance.split_once('=').unwrap_or((&data.balance, ""));
    let target = target.trim();
    let balance = terms(parts);
    let is_total = |r: &str| row_formulas.contains_key(r);
    let mut state: BTreeMap<String, Rounded> = BTreeMap::new();
    for col in &data.state_columns {
        let exact: BTreeMap<String, Amount> = order
            .iter()
            .map(|r| (r.clone(), exact_of(r, col)))
            .collect();
        let mut spec = rows_spec.clone();
        for (row, values) in cells.iter().filter(|(r, _)| !is_total(r)) {
            let same = data
                .same_as
                .get(row)
                .and_then(|v| v.iter().find(|(c, _)| c == col))
                .and_then(|(_, source)| state.get(source));
            if let Some(source) = same {
                spec.preset.insert(row.clone(), source.get(row));
            } else if col == target
                && balance.iter().all(|(_, c)| {
                    state.contains_key(c) || values.get(c).is_none_or(|v| v.is_zero())
                })
            {
                // A row without a movement keeps its value through the year (the end = the
                // presented start), so no «інші зміни» appear where there were none.
                let v = balance
                    .iter()
                    .filter_map(|(k, c)| state.get(c).map(|r| k * r.get(row)))
                    .sum();
                spec.preset.insert(row.clone(), v);
            }
        }
        state.insert(col.clone(), round(&exact, &spec, step));
    }
    // Pass 2: every non-total row across its columns, with the state columns fixed.
    let mut out: BTreeMap<String, BTreeMap<String, i64>> = BTreeMap::new();
    for (row, values) in cells.iter().filter(|(r, _)| !is_total(r)) {
        let preset: BTreeMap<String, i64> = state
            .iter()
            .map(|(col, r)| (col.clone(), r.get(row)))
            .collect();
        let mut columns: Vec<String> = values.keys().cloned().collect();
        // saturate: the columns of the form are numbers; any other key goes last among ties
        columns.sort_by_key(|c| c.parse::<u32>().unwrap_or(u32::MAX));
        let spec = RoundSpec {
            formulas: BTreeMap::from([(target.to_string(), balance.clone())]),
            order: columns,
            roots: vec![target.to_string()],
            others: BTreeMap::from([(target.to_string(), data.balance_others.clone())]),
            memos: data
                .memos
                .iter()
                .map(|(m, p)| (m.clone(), Some(p.clone())))
                .collect(),
            preset,
            ..RoundSpec::default()
        };
        let rounded = round(values, &spec, step);
        let mut units = rounded.units().clone();
        // What no movement of the row can take goes to «Інші зміни вартості активів», the column of
        // the form that closes a row (гр. 11 = гр. 1 + 2 + 3 − 5 + 10).
        if let Some(other) = data.balance_others.first() {
            for r in rounded.residuals() {
                *units.entry(other.clone()).or_default() += r.missing;
            }
        }
        out.insert(row.clone(), units);
    }
    // The totals of the rows: the state columns of pass 1, the others the sums of the rows.
    let columns: Vec<String> = cells
        .first()
        .map(|(_, c)| c.keys().cloned().collect())
        // saturate: a section without rows has no columns
        .unwrap_or_default();
    for row in order.iter().filter(|r| row_formulas.contains_key(*r)) {
        let mut v = BTreeMap::new();
        for col in &columns {
            let units = match state.get(col) {
                Some(r) => r.get(row),
                None => sum_of(row, col, &row_formulas, &out),
            };
            v.insert(col.clone(), units);
        }
        out.insert(row.clone(), v);
    }
    out
}

/// The total of the rows for a column that is not a state column: the sum of its presented rows.
fn sum_of(
    row: &str,
    col: &str,
    formulas: &BTreeMap<String, Vec<(i64, String)>>,
    rows: &BTreeMap<String, BTreeMap<String, i64>>,
) -> i64 {
    match formulas.get(row) {
        Some(terms) => terms
            .iter()
            .map(|(k, r)| k * sum_of(r, col, formulas, rows))
            .sum(),
        // saturate: a row with no value in the column is blank on the form
        None => rows.get(row).and_then(|c| c.get(col)).copied().unwrap_or(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(v: i64) -> Amount {
        Amount::from_int(v)
    }

    #[test]
    fn a_total_is_its_own_rounding_and_a_class_takes_the_difference() {
        // 1 040 + 1 040 = 2 080: 300 = 20,8 → 21 tenths… of 0,1: 10,4 + 10,4 = 20,8 → 20,8
        let r = total_of(
            "300",
            &[("62.01".into(), a(1_040)), ("62.02".into(), a(1_060))],
            TENTHS,
        );
        assert_eq!((r.get("300"), r.get("62.01"), r.get("62.02")), (21, 10, 11));
        let r = total_of(
            "300",
            &[("62.01".into(), a(1_050)), ("62.02".into(), a(1_050))],
            TENTHS,
        );
        // 2 100 → 21; 10,5 → 11 each gives 22, so −1 goes to the first of the equally close ones.
        assert_eq!((r.get("300"), r.get("62.01"), r.get("62.02")), (21, 10, 11));
    }

    #[test]
    fn own_is_r_of_the_exact_value() {
        assert_eq!(own(a(199_500), WHOLE), 200);
        assert_eq!(own("183310.60".parse().unwrap(), TENTHS), 1833);
    }

    fn assets() -> SectionRounding {
        SectionRounding {
            rows: BTreeMap::from([
                ("1000".into(), "1100+1300".into()),
                ("1100".into(), "1110+1190".into()),
            ]),
            key: vec!["1000".into()],
            others: BTreeMap::from([("1100".into(), vec!["1190".into()])]),
            state_columns: vec!["1".into(), "11".into()],
            balance: "11=1+3-5+10".into(),
            balance_others: vec!["10".into()],
            memos: vec![("6".into(), "5".into())],
            same_as: BTreeMap::new(),
        }
    }

    fn row(start: i64, received: i64, disposed: i64, sold: i64) -> BTreeMap<String, Amount> {
        let end = start + received - disposed;
        BTreeMap::from([
            ("1".into(), a(start)),
            ("3".into(), a(received)),
            ("5".into(), a(disposed)),
            ("6".into(), a(sold)),
            ("10".into(), Amount::ZERO),
            ("11".into(), a(end)),
        ])
    }

    #[test]
    fn the_total_of_a_state_is_rounded_and_the_rows_add_up_both_ways() {
        // The start: 1000 = 2 800 → 3 (key); 1110 = 1 400 → 1, 1190 = 1 400 → 1, so +1 goes to the
        // «інші» line 1190 = 2. The end: 1000 = 4 400 → 4; 1190 has no movement, so its end is its
        // presented start 2, and 1110 = 4 − 2 = 2 (3 000 is off by one, the bound of the rule). The
        // row of 1110: 2 = 1 + received, so received 1 600 → 1; neither row has «інші зміни».
        let cells = vec![
            ("1000".to_string(), row(2_800, 1_600, 0, 0)),
            ("1100".to_string(), row(2_800, 1_600, 0, 0)),
            ("1110".to_string(), row(1_400, 1_600, 0, 0)),
            ("1190".to_string(), row(1_400, 0, 0, 0)),
            ("1300".to_string(), row(0, 0, 0, 0)),
        ];
        let out = section(&assets(), &cells, WHOLE);
        let get = |r: &str, c: &str| out[r][c];
        assert_eq!((get("1000", "1"), get("1000", "11")), (3, 4));
        assert_eq!((get("1190", "1"), get("1190", "11")), (2, 2));
        assert_eq!(
            (get("1110", "1"), get("1110", "11"), get("1110", "3")),
            (1, 2, 1)
        );
        // The totals of a movement column are the sums of the rows.
        assert_eq!(get("1000", "3"), get("1110", "3") + get("1190", "3"));
        for r in ["1000", "1100", "1110", "1190"] {
            assert_eq!(
                get(r, "11"),
                get(r, "1") + get(r, "3") - get(r, "5") + get(r, "10"),
                "row {r}"
            );
            assert_eq!(get(r, "10"), 0, "no other changes in {r}");
        }
    }
}
