//! `norms.versions.diff {code, validFrom, origin?, withFrom?, withOrigin?}` — compares two editions
//! of a norm list side by side: which rows the edition of `validFrom` added, removed or changed
//! (and in which columns) against the edition of `withFrom`. By default that is the previous one
//! calculations see (the latest started before it, the accountant's version taking precedence over
//! the built-in one). `origin` / `withOrigin` pick a layer on a date that has both, to compare the
//! accountant's version with the built-in one it overrides. A row is identified by its first column
//! (the code of a rate, the kind of a service, the threshold of a scale); a list whose first column
//! repeats is compared by whole rows.

use chrono::NaiveDate;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::error::{Error, FieldError, Result};
use crate::platform::ledger::norms::{
    NormColumn, NormDef, NormForm, NormUnit, NormVersion, Origin, layered, parse_decimal,
    undeclared_norm_text,
};
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct NormsVersionsDiffInput {
        code: ["trim", "required", "string"],
        validFrom: ["required", "date"],
        origin: {"one_of": Origin},
        withFrom: "date",
        withOrigin: {"one_of": Origin},
    }
}

/// A row present in both redactions with other cells.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct NormRowChange {
    /// The first column of the row (its identity).
    pub key: String,
    pub before: Value,
    pub after: Value,
    /// The columns whose cells differ.
    pub cells: Vec<&'static str>,
}

/// The difference between two editions of a norm list.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NormListDiff {
    pub code: String,
    pub columns: &'static [NormColumn],
    /// The edition compared against (`None` if the norm had no earlier version, so every row is
    /// added).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<NormVersion>,
    /// The edition of `validFrom`.
    pub after: NormVersion,
    pub added: Vec<Value>,
    pub removed: Vec<Value>,
    pub changed: Vec<NormRowChange>,
    /// How many rows are the same.
    pub unchanged: usize,
}

pub struct NormsVersionsDiff;

impl Query for NormsVersionsDiff {
    const NAME: &'static str = "norms.versions.diff";
    /// Anyone who has logged in can read the norms.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Порівняння двох редакцій норми";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("code", "Код норми"),
        ("validFrom", "Редакція з"),
        ("withFrom", "Порівняти з редакцією з"),
        ("withOrigin", "Шар редакції для порівняння"),
    ];
    const DETAILS: &'static str = "Без withFrom — з попередньою редакцією, яку бачать розрахунки. Рядок упізнається за першим стовпцем.";
    type Speed = crate::usecase::Fast;
    type Input = NormsVersionsDiffInput;
    type Output = NormListDiff;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: NormsVersionsDiffInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<NormListDiff> {
        let def = ctx
            .app()
            .norm_def(&input.code)
            .ok_or_else(|| Error::field("code", undeclared_norm_text(&input.code)))?;
        if def.form != NormForm::List {
            return Err(Error::field(
                "code",
                format!(
                    "Норма «{}» — не перелік: редакції порівнюють лише для норм-переліків",
                    def.label
                ),
            ));
        }
        let stored = ctx.norm_version_rows(Some(&input.code))?;
        let origin = input.origin.map(|o| o.get());
        let with_origin = input.with_origin.map(|o| o.get());
        let after = pick(&stored, *input.valid_from, origin).ok_or_else(|| {
            Error::field(
                "validFrom",
                format!(
                    "Редакції норми «{}» з {} немає",
                    def.label,
                    kernel::format_date_ua(*input.valid_from)
                ),
            )
        })?;
        let before = match input.with_from.map(|d| d.into_inner()) {
            Some(date) => Some(pick(&stored, date, with_origin).ok_or_else(|| {
                Error::field(
                    "withFrom",
                    format!(
                        "Редакції норми «{}» з {} немає",
                        def.label,
                        kernel::format_date_ua(date)
                    ),
                )
            })?),
            None => layered(&stored)
                .into_iter()
                .filter(|v| v.valid_from < after.valid_from)
                .max_by_key(|v| v.valid_from),
        };
        let mut problems = Vec::new();
        let after_rows = rows_of(&after, "validFrom", &mut problems);
        let before_rows = match &before {
            Some(v) => rows_of(v, "withFrom", &mut problems),
            None => Vec::new(),
        };
        Error::check(problems)?;
        let (added, removed, changed, unchanged) = diff(&def, &before_rows, &after_rows);
        Ok(NormListDiff {
            code: input.code,
            columns: def.columns,
            before,
            after,
            added,
            removed,
            changed,
            unchanged,
        })
    }
}

/// The version of `date` (from the layer `origin`, if given), preferring a version that applies
/// over a draft and the accountant's over the built-in one, with a withdrawn one last.
fn pick(stored: &[NormVersion], date: NaiveDate, origin: Option<Origin>) -> Option<NormVersion> {
    stored
        .iter()
        .filter(|v| v.valid_from == date && origin.is_none_or(|o| v.origin == o))
        .min_by_key(|v| (v.withdrawn, !v.status.applies(), v.origin != Origin::User))
        .cloned()
}

/// The rows of an edition: the JSON objects of its value.
fn rows_of(
    v: &NormVersion,
    field: &str,
    problems: &mut Vec<FieldError>,
) -> Vec<Map<String, Value>> {
    match serde_json::from_str::<Value>(&v.value) {
        Ok(Value::Array(rows)) => rows
            .into_iter()
            .filter_map(|r| match r {
                Value::Object(m) => Some(m),
                Value::Null
                | Value::Bool(_)
                | Value::Number(_)
                | Value::String(_)
                | Value::Array(_) => None,
            })
            .collect(),
        Ok(_) | Err(_) => {
            problems.push(FieldError::new(
                field,
                format!(
                    "Редакція з {} не є переліком рядків",
                    kernel::format_date_ua(v.valid_from)
                ),
            ));
            Vec::new()
        }
    }
}

/// The cell text by the column's unit: a code as it is, a flag as `1` / `0`, a number without
/// trailing zeros (`20` and `20.00` are the same rate).
fn cell(row: &Map<String, Value>, c: &NormColumn) -> String {
    let raw = match row.get(c.name) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(true)) => "1".to_string(),
        Some(Value::Bool(false)) => "0".to_string(),
        Some(_) | None => String::new(),
    };
    match c.unit {
        NormUnit::Code | NormUnit::Month => raw,
        NormUnit::Uah
        | NormUnit::UahPerDay
        | NormUnit::UahPerHour
        | NormUnit::Rate
        | NormUnit::Percent
        | NormUnit::Share
        | NormUnit::Multiple
        | NormUnit::Days
        | NormUnit::Months
        | NormUnit::Hours
        | NormUnit::Count
        | NormUnit::Eur
        | NormUnit::UahPerEur
        | NormUnit::Flag => match parse_decimal(&raw) {
            Some(d) => d.normalize().to_string(),
            None => raw,
        },
    }
}

type Diff = (Vec<Value>, Vec<Value>, Vec<NormRowChange>, usize);

/// Added, removed and changed rows of `after` against `before`, and how many are the same.
fn diff(def: &NormDef, before: &[Map<String, Value>], after: &[Map<String, Value>]) -> Diff {
    let cells = |r: &Map<String, Value>| -> Vec<String> {
        def.columns.iter().map(|c| cell(r, c)).collect()
    };
    let first =
        |r: &Map<String, Value>| -> Option<String> { def.columns.first().map(|c| cell(r, c)) };
    let unique = |rows: &[Map<String, Value>]| {
        let mut keys: Vec<Option<String>> = rows.iter().map(first).collect();
        let n = keys.len();
        keys.sort();
        keys.dedup();
        keys.len() == n
    };
    // The identity of a row: its first column, or the whole row when the first column repeats.
    let by_first = !def.columns.is_empty() && unique(before) && unique(after);
    let key = |r: &Map<String, Value>| -> String {
        match first(r) {
            Some(k) if by_first => k,
            Some(_) | None => cells(r).join("\u{1f}"),
        }
    };
    let mut added = Vec::new();
    let mut changed = Vec::new();
    let mut unchanged = 0;
    for a in after {
        let k = key(a);
        match before.iter().find(|b| key(b) == k) {
            None => added.push(Value::Object(a.clone())),
            Some(b) => {
                let (cb, ca) = (cells(b), cells(a));
                let differ: Vec<&'static str> = def
                    .columns
                    .iter()
                    .zip(cb.iter().zip(ca.iter()))
                    .filter(|(_, (x, y))| x != y)
                    .map(|(c, _)| c.name)
                    .collect();
                if differ.is_empty() {
                    unchanged += 1;
                } else {
                    changed.push(NormRowChange {
                        key: k,
                        before: Value::Object(b.clone()),
                        after: Value::Object(a.clone()),
                        cells: differ,
                    });
                }
            }
        }
    }
    let removed = before
        .iter()
        .filter(|b| {
            let k = key(b);
            !after.iter().any(|a| key(a) == k)
        })
        .map(|b| Value::Object(b.clone()))
        .collect();
    (added, removed, changed, unchanged)
}
