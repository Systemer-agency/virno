//! `ledger.query.run` is the public contract for reading the books: a query plan over the entries
//! or over the sides of the entries, with the analytics by the codes of their types. It is the same
//! plan and the same executor ([`ReadCtx::query`]) as the report builder's, so an external system,
//! a module and the builder read the same rows. The key of a set of dimensions never leaves the
//! core: a value of a type is read by `{"analytic": "<code>"}`, and the cost object of a side is
//! the column `co`. The method's schema is static (the codes of the types are values, not keys),
//! the limits are those of the builder, and the permission is that of the general ledger reports
//! (an agent's token with the scope `READ` reads with it).

use chrono::NaiveDate;
use kernel::{Amount, Id, Qty};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Value, json};

use crate::ctx::ReadCtx;
use crate::error::{Error, FieldError, Result};
use crate::platform::analytics::AnalyticTypeCode;
use crate::platform::ledger::query::{
    Agg, Cond, Expr, Limits, Op, Param, QueryError, QueryPlan, Relation, SideSel,
};
use crate::usecase::Query;

/// Most rows of an answer.
pub const MAX_ROWS: usize = 10_000;
/// How long a query may run: the same as other reads by a plan.
pub use crate::platform::ledger::query::TIMEOUT;

crate::input! {
    #[derive(Debug)]
    pub struct QueryRunInput {
        relation: ["required", {"one_of": QueryRelation}],
        org: ["required", "uuid"],
        from: ["required", "date"],
        to: ["required", "date"],
        filter: {"list_of_objects": {
            col: "string",
            analytic: "analytic_type_code",
            side: {"one_of": QuerySide},
            op: ["required", {"one_of": FilterOp}],
            values: {"list_of": "string"},
        }},
        groupBy: {"list_of_objects": {
            col: "string",
            analytic: "analytic_type_code",
            side: {"one_of": QuerySide},
        }},
        measures: ["required", {"list_of_objects": {
            sum: "string",
            count: "boolean",
        }}],
        limit: ["positive_integer", {"max_number": 10000}],
    }
}

/// The columns whose sums are money: the rest of the sums are quantities.
const MONEY: &[&str] = &[
    "amount",
    "dr",
    "cr",
    "cdr",
    "ccr",
    "dr_cur_amount",
    "cr_cur_amount",
];
/// The reference columns (a cost object or a subconto): their values are returned as `{id, name}`
/// ([`named`]).
const REFERENCE: &[&str] = &[
    "co",
    "cco",
    "dr_carrier",
    "cr_carrier",
    "origin_carrier",
    "s1",
    "s2",
    "s3",
    "c1",
    "c2",
    "c3",
    "dr_sub1",
    "dr_sub2",
    "dr_sub3",
    "cr_sub1",
    "cr_sub2",
    "cr_sub3",
    "origin_sub1",
    "origin_sub2",
    "origin_sub3",
];

/// The answer: the names of the columns (the keys, then the measures) and the rows.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QueryRunOutput {
    pub columns: Vec<String>,
    /// A row: one value per column. An analytic value, a subconto or a cost object is `{id, name}`
    /// (the name only with permission to read its catalog); a sum of money is a decimal amount, a
    /// sum of a quantity is a quantity, and a count is an integer. The rows are sorted by the keys,
    /// ascending (an empty value first).
    pub rows: Vec<Vec<Value>>,
}

/// A key of the response: how the plan reads it and how its value is returned.
enum KeyOut {
    Plain(String),
    Reference(String),
}

/// What the query reads (`relation`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
pub enum QueryRelation {
    /// One row per side of an entry ([`Relation::Sides`]).
    #[value(code = "SIDES")]
    Sides,
    /// One row per entry ([`Relation::Entries`]).
    #[value(code = "ENTRIES")]
    Entries,
}

/// The side whose value a filter or a grouping reads (`side`, [`SideSel`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
pub enum QuerySide {
    /// The side of the row itself, in the sides relation.
    #[value(code = "OWN")]
    Own,
    /// The other side of a row of the sides.
    #[value(code = "CORR")]
    Corr,
    #[value(code = "DR")]
    Dr,
    #[value(code = "CR")]
    Cr,
    /// The origin of a class 8 entry.
    #[value(code = "ORIGIN")]
    Origin,
}

/// The condition of a filter (`op`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
pub enum FilterOp {
    #[value(code = "EQ")]
    Eq,
    #[value(code = "NE")]
    Ne,
    #[value(code = "IN")]
    In,
    #[value(code = "NOT_IN")]
    NotIn,
    #[value(code = "NULL")]
    Null,
    #[value(code = "NOT_NULL")]
    NotNull,
}

/// The side of a value: the one given, else the default side of the relation.
fn side_of(side: Option<QuerySide>, relation: QueryRelation) -> SideSel {
    match side {
        Some(QuerySide::Own) => SideSel::Own,
        Some(QuerySide::Corr) => SideSel::Corr,
        Some(QuerySide::Dr) => SideSel::Dr,
        Some(QuerySide::Cr) => SideSel::Cr,
        Some(QuerySide::Origin) => SideSel::Origin,
        None if relation == QueryRelation::Entries => SideSel::Dr,
        None => SideSel::Own,
    }
}

/// The column of `relation` with this name (`None` if it is not a column of the read model).
fn column(relation: &Relation, name: &str) -> Option<&'static str> {
    relation.columns().iter().copied().find(|c| *c == name)
}

pub struct QueryRun;

/// An analytic value, a subconto or a cost object in a row of the response: its id and name. The
/// name is given only when the caller may read the catalog of the value (or the documents of its
/// type); a value that is neither an item nor a document (a code) is its own name.
#[derive(serde::Serialize)]
struct NamedValue {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
}

/// [`NamedValue`] of the stored text of a value, its name by the rights of the caller.
fn named(ctx: &ReadCtx<'_>, text: String) -> Result<NamedValue> {
    use crate::platform::access::{CatAction, DocAction, PermCode};
    let perm = match Id::parse(&text) {
        Ok(id) => match ctx.catalog_item_opt(&id)? {
            Some(item) => Some(PermCode::catalog(&item.catalog_type, CatAction::Read)),
            None => ctx
                .document_type_of(&id)?
                .map(|t| PermCode::document(&t, DocAction::Read)),
        },
        // saturate: a value that is not an id (a code of an enum) is neither an item nor a
        // document, so no permission guards its name
        Err(_) => None,
    };
    let name = match perm {
        Some(p) if !ctx.access().can_code(&p) => None,
        _ => Some(ctx.repr(&text)?),
    };
    Ok(NamedValue { id: text, name })
}

impl Query for QueryRun {
    const NAME: &'static str = "ledger.query.run";
    /// A plan over a period: a computation for the read connections, as a report.
    type Speed = crate::usecase::SlowOnLargeData;
    /// The permission of the general ledger reports, for the same books as the trial balance.
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::report_of(crate::accounting::reports::TrialBalance::CODE);
    const DESCRIPTION: &'static str = "Читання книги за планом запиту";
    const DETAILS: &'static str = "Проводки (ENTRIES) або сторони проводок (SIDES: acc, corr, s1–s3, c1–c3, co — об'єкт витрат сторони, cco — кореспондентної, kind — вид проводки, dr, cr, qdr, qcr, cdr, ccr) організації за період: відбір, групування й суми — той самий план і той самий виконавець, що в конструктора звітів. Аналітика — за кодом виду ({\"analytic\": \"division\"}): аналітика рахунку, об'єкт витрат або значення аналітики проводки; на рахунках розрахунків і запасів — похідне значення на кінець періоду. Значення аналітики й об'єкта витрат — {id, name}; назва — лише з правом читання довідника значення. Внутрішні обороти розподілу — kind = ALLOCATION.";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("relation", "Що читати"),
        ("from", "Початок періоду"),
        ("to", "Кінець періоду"),
        ("filter", "Відбір"),
        ("filter.col", "Стовпець"),
        ("filter.analytic", "Вид аналітики"),
        ("filter.side", "Сторона"),
        ("filter.op", "Умова"),
        ("filter.values", "Значення"),
        ("groupBy", "Групування"),
        ("groupBy.col", "Стовпець"),
        ("groupBy.analytic", "Вид аналітики"),
        ("groupBy.side", "Сторона"),
        ("measures", "Показники"),
        ("measures.sum", "Сума стовпця"),
        ("measures.count", "Кількість рядків"),
        ("limit", "Найбільше рядків"),
    ];
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[crate::usecase::ErrorCode::Business];
    type Input = QueryRunInput;
    type Output = QueryRunOutput;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<QueryRunOutput>()
    }

    fn execute(&self, input: QueryRunInput, ctx: &ReadCtx<'_>) -> Result<QueryRunOutput> {
        let rel = input.relation.get();
        let org: Id = *input.org;
        let (from, to): (NaiveDate, NaiveDate) = (input.from.into_inner(), input.to.into_inner());
        let mut errors = Vec::new();
        if from > to {
            errors.push(FieldError::new(
                "from",
                "Початок періоду пізніший за кінець",
            ));
        }
        let scope = vec![
            Cond::Cmp {
                expr: Expr::Col("org_id"),
                op: Op::Eq,
                value: Param::Text(org.to_string()),
            },
            Cond::Cmp {
                expr: Expr::Col("date"),
                op: Op::Ge,
                value: Param::Date(from),
            },
            Cond::Cmp {
                expr: Expr::Col("date"),
                op: Op::Le,
                value: Param::Date(to),
            },
        ];
        let shape = if rel == QueryRelation::Sides {
            Relation::Sides { branch: vec![] }
        } else {
            Relation::Entries
        };
        // A value in the plan: a column, or the value of a type on a side.
        let expr = |path: String,
                    col: Option<&str>,
                    analytic: Option<&str>,
                    side: Option<QuerySide>,
                    errors: &mut Vec<FieldError>|
         -> Option<(Expr, KeyOut)> {
            match (col, analytic) {
                (Some(c), None) => match column(&shape, c) {
                    Some(c) if REFERENCE.contains(&c) => {
                        Some((Expr::Col(c), KeyOut::Reference(c.to_string())))
                    }
                    Some(c) => Some((Expr::Col(c), KeyOut::Plain(c.to_string()))),
                    None => {
                        errors.push(FieldError::new(
                            format!("{path}.col"),
                            format!("Стовпця «{c}» немає серед стовпців {}", rel.code()),
                        ));
                        None
                    }
                },
                (None, Some(a)) => match AnalyticTypeCode::parse(a) {
                    Ok(code) => Some((
                        Expr::Analytic {
                            side: side_of(side, rel),
                            code,
                        },
                        KeyOut::Reference(a.to_string()),
                    )),
                    Err(e) => {
                        errors.push(FieldError::new(format!("{path}.analytic"), e));
                        None
                    }
                },
                _ => {
                    errors.push(FieldError::new(
                        path,
                        "Укажіть або стовпець (col), або вид аналітики (analytic)",
                    ));
                    None
                }
            }
        };
        let mut conds = Vec::new();
        for (i, f) in input.filter.iter().flatten().enumerate() {
            let path = format!("filter.{i}");
            let Some((e, _)) = expr(
                path,
                f.col.as_deref(),
                f.analytic.as_deref(),
                f.side.map(|s| s.get()),
                &mut errors,
            ) else {
                continue;
            };
            let values: Vec<Param> = f
                .values
                .iter()
                .flatten()
                .flatten()
                .map(|v| Param::Text(v.to_string()))
                .collect();
            let first = values.first().cloned();
            conds.push(match (f.op.get(), first) {
                (FilterOp::Null, _) => Cond::Null {
                    expr: e,
                    negate: false,
                },
                (FilterOp::NotNull, _) => Cond::Null {
                    expr: e,
                    negate: true,
                },
                (FilterOp::In, _) => Cond::In {
                    expr: e,
                    values,
                    negate: false,
                },
                (FilterOp::NotIn, _) => Cond::In {
                    expr: e,
                    values,
                    negate: true,
                },
                (op, Some(value)) => Cond::Cmp {
                    expr: e,
                    op: if op == FilterOp::Ne { Op::Ne } else { Op::Eq },
                    value,
                },
                (_, None) => {
                    errors.push(FieldError::new(
                        format!("filter.{i}.values"),
                        "Укажіть значення умови",
                    ));
                    continue;
                }
            });
        }
        let mut keys = Vec::new();
        let mut outs = Vec::new();
        for (i, g) in input.group_by.iter().flatten().enumerate() {
            if let Some((e, o)) = expr(
                format!("groupBy.{i}"),
                g.col.as_deref(),
                g.analytic.as_deref(),
                g.side.map(|s| s.get()),
                &mut errors,
            ) {
                keys.push(e);
                outs.push(o);
            }
        }
        let mut aggs = Vec::new();
        let mut measure_names = Vec::new();
        for (i, m) in input.measures.iter().enumerate() {
            match (m.sum.as_deref(), m.count) {
                (Some(c), None | Some(false)) => match column(&shape, c) {
                    Some(c) => {
                        aggs.push(Agg::Sum(c));
                        measure_names.push(c.to_string());
                    }
                    None => errors.push(FieldError::new(
                        format!("measures.{i}.sum"),
                        format!("Стовпця «{c}» немає серед стовпців {}", rel.code()),
                    )),
                },
                (None, Some(true)) => {
                    aggs.push(Agg::Count);
                    measure_names.push("count".to_string());
                }
                _ => errors.push(FieldError::new(
                    format!("measures.{i}"),
                    "Показник — або сума стовпця (sum), або кількість рядків (count: true)",
                )),
            }
        }
        Error::check(errors)?;
        let all: Vec<Cond> = scope.into_iter().chain(conds).collect();
        // The conditions of the sides go into both branches (the indexes of the accounts work).
        let mut plan = match shape {
            Relation::Sides { .. } => QueryPlan::new(Relation::Sides { branch: all }),
            other @ (Relation::Entries
            | Relation::AnalyticTotals
            | Relation::Movements { .. }
            | Relation::Docs { .. }
            | Relation::InfoHistory { .. }
            | Relation::InfoSlice { .. }) => QueryPlan {
                conds: all,
                ..QueryPlan::new(other)
            },
        };
        plan.keys = keys;
        plan.aggs = aggs.clone();
        plan.at = Some(to);
        let max_rows = match input.limit {
            // livr has checked 1…10 000: a failed conversion is a defect, not a missing limit
            Some(n) => usize::try_from(n)
                .map_err(|e| Error::internal(format!("ліміт рядків {n}: {e}")))?
                .min(MAX_ROWS),
            None => MAX_ROWS,
        };
        let mut rows = ctx
            .query(
                &plan,
                Limits {
                    deadline: std::time::Instant::now() + TIMEOUT,
                    max_rows,
                },
            )
            .map_err(|e| match e {
                QueryError::Deadline => Error::business(format!(
                    "Запит не встиг за {} с: звузьте період чи відбір",
                    TIMEOUT.as_secs()
                )),
                QueryError::TooManyRows => Error::business(format!(
                    "Понад {max_rows} рядків: звузьте відбір або групування"
                )),
                QueryError::Failed(e) => e,
            })?;
        let mut columns: Vec<String> = outs
            .iter()
            .map(|o| match o {
                KeyOut::Plain(n) | KeyOut::Reference(n) => n.clone(),
            })
            .collect();
        columns.extend(measure_names.iter().cloned());
        let mut out = Vec::with_capacity(rows.len());
        // Each value is named once, however many rows it appears in.
        let mut names: std::collections::HashMap<String, Value> = std::collections::HashMap::new();
        in_key_order(&mut rows);
        for r in rows {
            let mut cells = Vec::with_capacity(columns.len());
            for (k, o) in r.keys.iter().zip(&outs) {
                cells.push(match (o, k.text()) {
                    (_, None) => Value::Null,
                    (KeyOut::Plain(_), Some(t)) => Value::String(t),
                    (KeyOut::Reference(_), Some(t)) => match names.get(&t) {
                        Some(v) => v.clone(),
                        None => {
                            let v = serde_json::to_value(named(ctx, t.clone())?)?;
                            names.insert(t, v.clone());
                            v
                        }
                    },
                });
            }
            for ((v, a), name) in r.vals.iter().zip(&aggs).zip(&measure_names) {
                cells.push(match a {
                    Agg::Count => json!(v),
                    Agg::Sum(_) | Agg::SumIn(_) | Agg::SumOut(_) | Agg::SumSigned(_)
                        if MONEY.contains(&name.as_str()) =>
                    {
                        json!(Amount::from_scaled(*v))
                    }
                    Agg::Sum(_) | Agg::SumIn(_) | Agg::SumOut(_) | Agg::SumSigned(_) => {
                        json!(Qty::from_scaled(*v))
                    }
                });
            }
            out.push(cells);
        }
        Ok(QueryRunOutput { columns, rows: out })
    }
}

/// Puts the rows of a response in one stable order, whatever plan SQLite picks for the grouping: by
/// the values of the keys in key order (an empty value first, numbers before texts, as SQLite
/// orders them), then by the measures. Rows with the same keys and the same measures are the same
/// row.
fn in_key_order(rows: &mut [crate::platform::ledger::query::Row]) {
    rows.sort_by(|a, b| a.keys.cmp(&b.keys).then_with(|| a.vals.cmp(&b.vals)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::ledger::query::{KeyVal, Row};

    /// The order of the rows does not depend on the order in which the query returned them.
    #[test]
    fn the_rows_go_by_their_keys_whatever_order_they_came_in() {
        let row = |keys: Vec<KeyVal>, v: i64| Row {
            keys,
            vals: vec![v],
        };
        let text = |s: &str| KeyVal::Text(s.to_string());
        let sorted = vec![
            row(vec![KeyVal::Null, text("b")], 5),
            row(vec![text("361"), KeyVal::Null], 1),
            row(vec![text("361"), text("a")], 2),
            row(vec![text("361"), text("a")], 3),
            row(vec![text("92"), text("a")], 4),
        ];
        for shift in 0..sorted.len() {
            let mut rows = sorted.clone();
            rows.rotate_left(shift);
            rows.reverse();
            in_key_order(&mut rows);
            assert_eq!(rows, sorted, "shift {shift}");
        }
    }
}
