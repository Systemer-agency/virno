//! Sheets of known kinds: the header row, the table kind, the columns mapped to fields (by the
//! dictionary or by the accountant) and the rows. An «ОСВ по рахунку» of 1С is turned into flat
//! balance rows ([`osv`]).

pub mod fields;
pub mod osv;

use std::collections::BTreeMap;

use chrono::NaiveDate;
use kernel::{Amount, Qty};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::dict::{dict, normalize_value};
use crate::model::{FileCurAmount, Level};
use crate::read::{Cell, RawSheet, values};
use crate::report::{Issue, MigrationNotice, Noticed};
use fields::{SheetField, SheetKind, balances as bf};

/// The accountant's choice for a sheet (`sheets[]` of the input).
#[derive(Debug, Clone, Default)]
pub struct SheetOverride {
    pub file: usize,
    pub sheet: usize,
    pub kind: Option<SheetKind>,
    /// field → header text or column number (from 1)
    pub columns: Map<String, Value>,
    /// The levels of an ОСВ as the accountant specified them (`None` at a position means a code
    /// that is not a level).
    pub levels: Option<Vec<Option<Level>>>,
    pub account: Option<String>,
}

/// A column of the header.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "MigrationColumn")]
pub struct Column {
    /// From 1, as in Excel.
    pub index: usize,
    pub header: String,
    pub field: Option<String>,
    pub field_label: Option<String>,
}

/// A data row: field → cell.
#[derive(Debug, Clone)]
pub struct DataRow {
    pub num: usize,
    pub cells: BTreeMap<String, Cell>,
}

impl DataRow {
    pub fn cell(&self, field: SheetField) -> &Cell {
        // Reads a column of the file by the key of its field (`columns.yaml`), not a field of a
        // card.
        let key = field.name();
        // saturate: a column the row does not have is an empty cell
        self.cells.get(key).unwrap_or(&Cell::Empty)
    }

    /// Trimmed non-empty text of a field.
    pub fn text(&self, field: SheetField) -> Option<String> {
        let t = self.cell(field).text();
        (!t.is_empty()).then_some(t)
    }

    pub fn has(&self, field: SheetField) -> bool {
        self.cells.contains_key(field.name())
    }
}

/// The «ОСВ по рахунку» details of a sheet.
#[derive(Debug, Clone, Default)]
pub struct OsvInfo {
    pub account: Option<String>,
    pub period: Option<OsvPeriod>,
    pub org_name: Option<String>,
    /// Our subconto kinds of the levels 1, 2, 3 (`drop`, `currency`, `batch`, or `None` when
    /// unknown).
    pub levels: Vec<Option<Level>>,
    /// Names of the levels in the file.
    pub level_names: Vec<String>,
    pub indicators: Vec<crate::model::Indicator>,
}

/// The period of an «ОСВ по рахунку».
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, schemars::JsonSchema)]
#[schemars(rename = "MigrationOsvPeriod")]
pub struct OsvPeriod {
    pub from: NaiveDate,
    pub to: NaiveDate,
}

/// A balance on an account of the file, with subconto values (from a flat table or a leaf
/// row of an ОСВ).
#[derive(Debug, Clone)]
pub struct BalanceRow {
    pub file: String,
    pub sheet: usize,
    pub row: usize,
    pub account: String,
    pub account_name: Option<String>,
    pub subs: Vec<Option<String>>,
    /// Our subconto kinds for `subs` (from «Вид субконто N» or the levels of an ОСВ); `None` means
    /// that they follow the positions of our account.
    pub kinds: Option<Vec<Option<Level>>>,
    pub dr: Amount,
    pub cr: Amount,
    pub qty: Option<Qty>,
    /// The currency as the file names it (a code, a number or a name: the run finds it).
    pub currency: Option<String>,
    pub cur_amount: Option<FileCurAmount>,
}

/// A recognized sheet.
#[derive(Debug, Clone)]
pub struct Sheet {
    pub file: usize,
    pub file_name: String,
    pub sheet: usize,
    pub title: String,
    pub kind: Option<SheetKind>,
    /// 0–100: the share of the kind's fields found among the columns.
    pub confidence: u32,
    pub header_row: usize,
    pub columns: Vec<Column>,
    pub rows: Vec<DataRow>,
    pub osv: Option<OsvInfo>,
    /// Balance rows of `balances` / `trial_balance` sheets; the turnover rows of a `turnovers`
    /// sheet (its `dr` / `cr` are the turnovers of the period, [`SheetKind::Turnovers`]).
    pub balances: Vec<BalanceRow>,
    pub errors: Vec<Issue>,
    pub warnings: Vec<Noticed>,
    /// The first rows as text (for the wizard).
    pub sample: Vec<Vec<String>>,
}

impl Sheet {
    pub fn is_balances(&self) -> bool {
        self.kind.is_some_and(SheetKind::is_balances)
    }

    /// The warning `code` of the sheet ([`Sheet::issue`]).
    fn notice(&self, code: MigrationNotice, row: Option<usize>, message: String) -> Noticed {
        Noticed::of(code, self.issue("", row, message))
    }

    fn issue(&self, code: &str, row: Option<usize>, message: String) -> Issue {
        Issue {
            code: code.to_string(),
            file: Some(self.file_name.clone()),
            sheet: Some(self.sheet),
            row,
            message,
            ..Default::default()
        }
    }
}

/// Maps the headers of a header row to the fields of `kind`.
fn header_fields(kind: SheetKind, headers: &[String]) -> Vec<Option<String>> {
    let d = dict();
    let mut seen = Vec::new();
    headers
        .iter()
        .map(|h| {
            let f = d.field_of(kind.code(), h).map(str::to_string);
            match f {
                // The first column of a field wins.
                Some(f) if seen.contains(&f) => None,
                Some(f) => {
                    seen.push(f.clone());
                    Some(f)
                }
                None => None,
            }
        })
        .collect()
}

fn required_ok(kind: SheetKind, fields: &[Option<String>]) -> bool {
    let Some(def) = dict().kinds.get(kind.code()) else {
        return false;
    };
    def.required.iter().all(|r| {
        r.split('|')
            .any(|alt| fields.iter().any(|f| f.as_deref() == Some(alt)))
    })
}

/// The kind with the most fields found (and its required fields present), its confidence.
fn detect_kind(headers: &[String]) -> Option<(SheetKind, u32)> {
    let mut best: Option<(SheetKind, usize, u32)> = None;
    // The kinds of `columns.yaml` are kinds of the code (`crate::check::columns`).
    for (code, def) in &dict().kinds {
        let Some(kind) = SheetKind::parse(code) else {
            continue;
        };
        let fields = header_fields(kind, headers);
        if !required_ok(kind, &fields) {
            continue;
        }
        let n = fields.iter().filter(|f| f.is_some()).count();
        let total = def.fields.len().max(1);
        // saturate: the share of the recognised cells is at most 100 %
        let conf = u32::try_from(n * 100 / total).unwrap_or(100);
        if best.as_ref().is_none_or(|(_, m, _)| n > *m) {
            best = Some((kind, n, conf));
        }
    }
    best.map(|(k, _, c)| (k, c))
}

/// Recognizes a sheet. `over` is the accountant's choice for it.
pub fn recognize(
    file: usize,
    file_name: &str,
    index: usize,
    raw: &RawSheet,
    over: Option<&SheetOverride>,
) -> Sheet {
    let mut s = Sheet {
        file,
        file_name: file_name.to_string(),
        sheet: index,
        title: raw.title.clone(),
        kind: None,
        confidence: 0,
        header_row: 0,
        columns: Vec::new(),
        rows: Vec::new(),
        osv: None,
        balances: Vec::new(),
        errors: Vec::new(),
        warnings: Vec::new(),
        sample: raw
            .rows
            .iter()
            .take(20)
            .map(|r| r.cells.iter().map(Cell::text).collect())
            .collect(),
    };
    let forced = over.and_then(|o| o.kind);
    if forced == Some(SheetKind::Skip) {
        s.kind = Some(SheetKind::Skip);
        return s;
    }
    if forced == Some(SheetKind::TrialBalance) || (forced.is_none() && osv::looks_like_osv(raw)) {
        s.kind = Some(SheetKind::TrialBalance);
        s.confidence = 100;
        osv::parse(&mut s, raw, over);
        return s;
    }
    // The header row: the first of 30 with at least two known columns.
    let d = dict();
    let header = raw.rows.iter().take(30).position(|r| {
        r.cells
            .iter()
            .filter(|c| d.is_known_header(&c.text()))
            .count()
            >= 2
    });
    let Some(h) = header else {
        let code = "header_not_found";
        s.errors.push(s.issue(
            code,
            None,
            crate::read::FileError::new(code, file_name).message,
        ));
        return s;
    };
    let hrow = &raw.rows[h];
    s.header_row = hrow.num;
    let headers: Vec<String> = hrow.cells.iter().map(Cell::text).collect();
    let kind = match forced {
        Some(k) => Some((k, 100)),
        None => detect_kind(&headers),
    };
    let Some((kind, conf)) = kind else {
        let code = "sheet_kind_unknown";
        s.errors.push(s.issue(
            code,
            None,
            crate::read::FileError::new(code, file_name).message,
        ));
        s.columns = headers
            .iter()
            .enumerate()
            .map(|(i, h)| Column {
                index: i + 1,
                header: h.clone(),
                field: None,
                field_label: None,
            })
            .collect();
        return s;
    };
    let mut fields = header_fields(kind, &headers);
    if let Some(o) = over {
        for (field, col) in &o.columns {
            let pos = match col {
                Value::Number(n) => n
                    .as_u64()
                    // saturate: a column number that is not an index is none
                    .and_then(|n| usize::try_from(n).ok())
                    .and_then(|n| n.checked_sub(1)),
                Value::String(t) => headers
                    .iter()
                    .position(|h| normalize_value(h) == normalize_value(t)),
                Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => None,
            };
            for f in fields.iter_mut() {
                if f.as_deref() == Some(field.as_str()) {
                    *f = None;
                }
            }
            if let Some(p) = pos {
                if fields.len() <= p {
                    fields.resize(p + 1, None);
                }
                fields[p] = Some(field.clone());
            }
        }
    }
    s.kind = Some(kind);
    s.confidence = conf;
    s.columns = headers
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let field = fields.get(i).cloned().flatten();
            Column {
                index: i + 1,
                header: h.clone(),
                field_label: field
                    .as_deref()
                    .and_then(|f| d.field_label(kind.code(), f))
                    .map(str::to_string),
                field,
            }
        })
        .collect();
    for r in &raw.rows[h + 1..] {
        if r.is_blank() {
            continue;
        }
        let mut cells = BTreeMap::new();
        for (i, f) in fields.iter().enumerate() {
            if let Some(f) = f {
                let c = r.cell(i).clone();
                if !c.is_empty() {
                    cells.insert(f.clone(), c);
                }
            }
        }
        if cells.is_empty() {
            continue;
        }
        s.rows.push(DataRow { num: r.num, cells });
    }
    // The turnovers share the names of the balance fields (`fields::turnovers`): one reader.
    if matches!(kind, SheetKind::Balances | SheetKind::Turnovers) {
        flat_balances(&mut s);
    }
    s
}

/// The flat table of balances → balance rows; format errors per row.
fn flat_balances(s: &mut Sheet) {
    let rows = std::mem::take(&mut s.rows);
    let sub_kinds = [bf::SUB_KIND1, bf::SUB_KIND2, bf::SUB_KIND3];
    let has_kinds = rows.iter().any(|r| sub_kinds.iter().any(|f| r.has(*f)));
    let label = |s: &Sheet, f: SheetField| -> String {
        s.columns
            .iter()
            .find(|c| c.field.as_deref() == Some(f.name()))
            .map(|c| c.header.clone())
            .unwrap_or_else(|| f.to_string())
    };
    for r in &rows {
        let Some(account) = r.text(bf::ACCOUNT) else {
            continue;
        };
        let account: String = account.chars().filter(|c| !c.is_whitespace()).collect();
        let mut problem: Option<Issue> = None;
        let mut amount_of = |field: SheetField, s: &Sheet| -> Amount {
            match values::amount(r.cell(field)) {
                // saturate: an empty cell of an amount is zero in the trial balance
                Ok(v) => v.unwrap_or(Amount::ZERO),
                Err(_) => {
                    if problem.is_none() {
                        let column = label(s, field);
                        let mut i = s.issue(
                            "amount_format",
                            Some(r.num),
                            format!(
                                "{}, рядок {}: «{}» — некоректна сума (колонка «{column}»)",
                                s.file_name,
                                r.num,
                                r.cell(field).text()
                            ),
                        );
                        i.column = Some(column);
                        i.field = Some(field.to_string());
                        problem = Some(i);
                    }
                    Amount::ZERO
                }
            }
        };
        let dr = amount_of(bf::DR, s);
        let cr = amount_of(bf::CR, s);
        let cur_amount = amount_of(bf::CUR_AMOUNT, s);
        let qty = match values::qty(r.cell(bf::QTY)) {
            Ok(q) => q,
            Err(_) => {
                if problem.is_none() {
                    let column = label(s, bf::QTY);
                    let mut i = s.issue(
                        "qty_format",
                        Some(r.num),
                        format!(
                            "{}, рядок {}: «{}» — некоректна кількість (колонка «{column}»)",
                            s.file_name,
                            r.num,
                            r.cell(bf::QTY).text()
                        ),
                    );
                    i.column = Some(column);
                    i.field = Some(bf::QTY.to_string());
                    problem = Some(i);
                }
                None
            }
        };
        if problem.is_none() && !dr.is_zero() && !cr.is_zero() {
            problem = Some(s.issue(
                "both_sides",
                Some(r.num),
                format!(
                    "{}, рядок {}: сальдо вказано і в Дт, і в Кт — залиште одну сторону (розгорнуте сальдо подається окремими рядками)",
                    s.file_name, r.num
                ),
            ));
        }
        if let Some(mut p) = problem {
            p.account = Some(account.clone());
            s.errors.push(p);
            continue;
        }
        let subs = [bf::SUB1, bf::SUB2, bf::SUB3]
            .iter()
            .map(|f| r.text(*f))
            .collect();
        let kinds = has_kinds.then(|| {
            sub_kinds
                .iter()
                .map(|f| r.text(*f).and_then(|k| dict().subconto_kinds.get(&k)))
                .collect()
        });
        s.balances.push(BalanceRow {
            file: s.file_name.clone(),
            sheet: s.sheet,
            row: r.num,
            account,
            account_name: r.text(bf::ACCOUNT_NAME),
            subs,
            kinds,
            dr,
            cr,
            qty,
            currency: r.text(bf::CURRENCY),
            cur_amount: FileCurAmount::of(cur_amount),
        });
    }
    s.rows = rows;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_are_detected_by_columns() {
        let k = |h: &[&str]| {
            detect_kind(&h.iter().map(|s| s.to_string()).collect::<Vec<_>>()).map(|k| k.0)
        };
        assert_eq!(
            k(&["Найменування", "Код за ЄДРПОУ", "ІПН"]),
            Some(SheetKind::Counterparties)
        );
        assert_eq!(
            k(&[
                "Найменування",
                "Тип складу",
                "Адреса",
                "Відповідальна особа"
            ]),
            Some(SheetKind::Warehouses)
        );
        assert_eq!(
            k(&["Номер рахунку", "Банк", "Валюта", "Вид рахунку"]),
            Some(SheetKind::BankAccounts)
        );
        assert_eq!(
            k(&["Рахунок", "Субконто 1", "Сальдо Дт", "Сальдо Кт"]),
            Some(SheetKind::Balances)
        );
        assert_eq!(
            k(&["Рахунок", "Назва рахунку", "Оборот Дт", "Оборот Кт"]),
            Some(SheetKind::Turnovers)
        );
        assert_eq!(k(&["Щось", "Інше"]), None);
    }
}
