//! Renders a query plan ([`super::plan`]) to SQL. This is the only place that assembles SQL text.
//!
//! Every name in the text is a `&'static str` constant: the columns of the read model (checked by
//! [`QueryPlan::check`] before a plan is rendered), their sources in the tables of the core and the
//! fixed projections below. Values (including account codes, ids, dates, JSON paths and patterns)
//! are always parameters (`?N`). The SQL is plain standard SQL (`CASE`, `COALESCE`, `IN`,
//! `UNION ALL`, row values, `LIKE … ESCAPE`) so that it runs on PostgreSQL too; the caller does the
//! grouping by period, account levels and hierarchies.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use kernel::MomentBound;

use crate::platform::ledger::registers::SqlParams;
use crate::platform::sql::{self, Sql};

use super::plan::{
    Agg, Cond, DOC_COLS, Expr, INFO_COLS, JsonPath, Op, Param, Pick, QueryPlan, Relation, Table,
};
use crate::platform::analytics::AnalyticTypeCode;
use crate::platform::ledger::folds::Folds;

/// The analytics of a plan as resolved by the core ([`super::ReadCtx::query`]): for every type the
/// plan reads, the accounts of the chart that have its kind at subconto positions 1, 2, 3; the
/// accounts whose analytics is derived from their subconto (the ceiling `DerivedOnly`); for every
/// type the plan reads, where its derived value comes from by the rules in force at the date; and
/// the date of the derived analytics.
#[derive(Debug, Clone, Default)]
pub(super) struct Analytics {
    pub(super) slots: BTreeMap<AnalyticTypeCode, [Vec<String>; 3]>,
    pub(super) derived: Vec<String>,
    pub(super) derived_slots: BTreeMap<AnalyticTypeCode, Vec<DerivedSlot>>,
    pub(super) at: Option<NaiveDate>,
}

/// Where a derived type is read from in an organization: its rule in force at [`Analytics::at`] is
/// on and names the subconto kind (`derivedFromSubconto`). `accounts` are the accounts of the
/// ceiling `DerivedOnly` that the rule covers and that keep that kind at the subconto position
/// `slot` (0–2). The record of `analytics_derived` is read under the value of that slot only, never
/// under another subconto of the account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DerivedSlot {
    pub(super) org: kernel::Id,
    pub(super) slot: usize,
    pub(super) accounts: Vec<String>,
}

/// The register of the derived analytics and the key of its value
/// (`platform::analytics::registers::ANALYTICS_DERIVED`).
const DERIVED_REGISTER: &str = crate::platform::analytics::registers::ANALYTICS_DERIVED;
const DERIVED_VALUE: &str = crate::platform::analytics::registers::DERIVED_VALUE;

/// What rendering needs besides the plan: the resolved analytics, the relation whose sides
/// [`Expr::Analytic`] reads and the folds of the books ([`super::ReadCtx::query`] takes them for a
/// plan of [`Relation::AnalyticTotals`], so their buffer is already in the tables).
struct Cx<'a> {
    an: &'a Analytics,
    rel: &'a Relation,
    folds: Option<&'a Folds<'a>>,
}

/// How a column of the read model is written in a query: the column `c` under the prefix (`t.`,
/// `d.`, `r.` or none) of the relation it is read from, or its source inside a branch.
type ColMap<'a> = &'a dyn Fn(&'static str, &'static str) -> Sql;

/// A plan value as a parameter; a date becomes `YYYY-MM-DD`.
impl rusqlite::ToSql for Param {
    fn to_sql(&self) -> rusqlite::Result<rusqlite::types::ToSqlOutput<'_>> {
        Ok(match self {
            Param::Text(s) => rusqlite::types::ToSqlOutput::from(s.as_str()),
            Param::Int(i) => rusqlite::types::ToSqlOutput::from(*i),
            Param::Date(d) => rusqlite::types::ToSqlOutput::from(d.format("%Y-%m-%d").to_string()),
        })
    }
}

fn op_sql(op: Op) -> &'static str {
    match op {
        Op::Eq => "=",
        Op::Ne => "<>",
        Op::Lt => "<",
        Op::Le => "<=",
        Op::Gt => ">",
        Op::Ge => ">=",
    }
}

/// The core table an attribute reads.
fn table_sql(t: Table) -> &'static str {
    match t {
        Table::Catalog => "pri_core_catalog_items",
        Table::Document => "pri_core_documents",
    }
}

/// The columns of a side row (aliases of the [`Relation::Sides`] subquery) and their sources in the
/// debit and credit branches: first the columns of the model ([`super::plan::SIDE_NAMES`]), then
/// the keys of the sets of dimensions of this side and of the other one, which only
/// [`Expr::Analytic`] reads (a set is not a column of the model).
const SIDE_COLS: [(&str, &str, &str); 29] = [
    ("id", "id", "id"),
    ("org_id", "org_id", "org_id"),
    ("recorder_id", "recorder_id", "recorder_id"),
    ("line_no", "line_no", "line_no"),
    ("source", "source", "source"),
    ("date", "date", "date"),
    ("seq", "seq", "seq"),
    ("content", "content", "content"),
    ("side", "'dr'", "'cr'"),
    ("acc", "dr_account", "cr_account"),
    ("corr", "cr_account", "dr_account"),
    ("s1", "dr_sub1", "cr_sub1"),
    ("s2", "dr_sub2", "cr_sub2"),
    ("s3", "dr_sub3", "cr_sub3"),
    ("c1", "cr_sub1", "dr_sub1"),
    ("c2", "cr_sub2", "dr_sub2"),
    ("c3", "cr_sub3", "dr_sub3"),
    ("cur", "dr_currency", "cr_currency"),
    ("dr", "amount", "0"),
    ("cr", "0", "amount"),
    ("qdr", "COALESCE(dr_qty, 0)", "0"),
    ("qcr", "0", "COALESCE(cr_qty, 0)"),
    ("cdr", "COALESCE(dr_cur_amount, 0)", "0"),
    ("ccr", "0", "COALESCE(cr_cur_amount, 0)"),
    ("co", "dr_carrier", "cr_carrier"),
    ("cco", "cr_carrier", "dr_carrier"),
    ("kind", "entry_kind", "entry_kind"),
    ("dims", "dr_dims", "cr_dims"),
    ("cdims", "cr_dims", "dr_dims"),
];

/// The value of the key `path` in the JSON column `col`: `json_extract(col, ?)`. A composite value
/// (`presentation`: an address, a person's name, `typed::composite`) is read by its single line,
/// `<path>.presentation`, and an old string of such a field as is.
fn json_value(of: &Sql, path: &JsonPath, presentation: bool, p: &mut SqlParams) -> Sql {
    let ph = p.push(path.to_string());
    let col = of.sql_text();
    if presentation {
        let line = p.push(
            path.child(crate::typed::composite::PRESENTATION)
                .to_string(),
        );
        crate::sql!("COALESCE(json_extract({col}, {line}), json_extract({col}, {ph}))")
    } else {
        crate::sql!("json_extract({col}, {ph})")
    }
}

/// `CASE WHEN <acc> IN (…) THEN <s1> WHEN … END`: the subconto at the positions given by `lists`.
fn slot_case(acc: &Sql, subs: &[Sql; 3], lists: &[Vec<String>; 3], p: &mut SqlParams) -> Sql {
    let mut branches = Vec::new();
    for (sub, list) in subs.iter().zip(lists) {
        if list.is_empty() {
            continue;
        }
        let phs: Vec<String> = list.iter().map(|v| p.push(v.clone())).collect();
        branches.push(crate::sql!(
            "WHEN {} IN ({}) THEN {}",
            acc.sql_text(),
            phs.join(", "),
            sub.sql_text()
        ));
    }
    if branches.is_empty() {
        Sql::lit("NULL")
    } else {
        crate::sql!("CASE {} ELSE NULL END", Sql::join(branches, " ").sql_text())
    }
}

/// [`Expr::Analytic`]: the first of the slot, the cost object, the set and the derived value that is present.
fn analytic(
    side: super::plan::SideSel,
    code: &AnalyticTypeCode,
    prefix: &'static str,
    map: ColMap<'_>,
    cx: &Cx<'_>,
    p: &mut SqlParams,
) -> Sql {
    // `QueryPlan::check` has verified that the side belongs to the relation
    let Some(sc) = side.cols(cx.rel) else {
        return Sql::lit("NULL");
    };
    let acc = map(sql::col(sc.acc), prefix);
    let subs = sc.subs.map(|subs| subs.map(|c| map(sql::col(c), prefix)));
    let carrier = map(sql::col(sc.carrier), prefix);
    let dims = map(sql::col(sc.dims), prefix);
    let empty: [Vec<String>; 3] = Default::default();
    // A relation without the subconto (the fold) has no row of an account with a slot of the type.
    let slot = match &subs {
        // saturate: a type no account keeps in a slot has no slot branch
        Some(subs) => slot_case(&acc, subs, cx.an.slots.get(code).unwrap_or(&empty), p),
        None => Sql::lit("NULL"),
    };
    let ty = p.push(code.as_str().to_string());
    let mut parts = vec![
        slot,
        crate::sql!(
            "(SELECT o.id FROM pri_core_catalog_items o WHERE o.id = {} AND o.subtype = {ty})",
            carrier.sql_text()
        ),
        crate::platform::analytics::dim_set::value_in_set(&dims, code, p),
    ];
    if let (Some(subs), Some(groups)) = (&subs, cx.an.derived_slots.get(code))
        && !groups.is_empty()
    {
        // The derived value is the `analytics_derived` record keyed by (the value in the slot of
        // the rule's kind, the type): d1 is the slot value, d2 the type code.
        use crate::platform::ledger::info::LatestValue;
        let value = |p: &mut SqlParams| {
            let path = p.push(format!("$.{DERIVED_VALUE}"));
            crate::sql!("json_extract({}, {path})", LatestValue::VALUE)
        };
        let latest = LatestValue::new(p, DERIVED_REGISTER, value, cx.an.at);
        let org = map("org_id", prefix);
        let type_ph = crate::sql!("{ty}");
        let mut branches = Vec::new();
        for g in groups {
            // Checked by the resolution: a slot of a subconto position.
            let Some(sub) = subs.get(g.slot) else {
                continue;
            };
            let o = p.push(g.org);
            let accounts: Vec<String> = g.accounts.iter().map(|a| p.push(a.clone())).collect();
            branches.push(crate::sql!(
                "WHEN {} = {o} AND {} IN ({}) THEN {}",
                org.sql_text(),
                acc.sql_text(),
                accounts.join(", "),
                latest.subquery(&org, &[(1, &type_ph), (0, sub)]).sql_text()
            ));
        }
        if !branches.is_empty() {
            parts.push(crate::sql!(
                "CASE {} ELSE NULL END",
                Sql::join(branches, " ").sql_text()
            ));
        }
    }
    crate::sql!("COALESCE({})", Sql::join(parts, ", ").sql_text())
}

fn render_expr(
    e: &Expr,
    prefix: &'static str,
    map: ColMap<'_>,
    cx: &Cx<'_>,
    p: &mut SqlParams,
) -> Sql {
    match e {
        Expr::Col(c) => map(sql::col(c), prefix),
        Expr::Analytic { side, code } => analytic(*side, code, prefix, map, cx, p),
        Expr::Json {
            col,
            path,
            flag,
            presentation,
        } => {
            let value = json_value(&map(sql::col(col), prefix), path, *presentation, p);
            if *flag {
                crate::sql!("COALESCE({}, 0)", value.sql_text())
            } else {
                value
            }
        }
        Expr::Attr { of, step } => {
            let base = render_expr(of, prefix, map, cx, p);
            let alias = crate::sql!("a{}", sql::int(e.attr_depth()));
            let pick = match &step.pick {
                Pick::Col(c) => crate::sql!("{}.{}", alias.sql_text(), sql::col(c)),
                Pick::Json {
                    path,
                    flag,
                    presentation,
                } => {
                    let of =
                        crate::sql!("{}.{}", alias.sql_text(), sql::col(step.table.json_col()));
                    let value = json_value(&of, path, *presentation, p);
                    if *flag {
                        crate::sql!("COALESCE({}, 0)", value.sql_text())
                    } else {
                        value
                    }
                }
            };
            let a = alias.sql_text();
            crate::sql!(
                "(SELECT {} FROM {} {a} WHERE {a}.id = {})",
                pick.sql_text(),
                sql::table(table_sql(step.table)),
                base.sql_text()
            )
        }
        Expr::InFlag { col: c, list } => {
            if list.is_empty() {
                Sql::lit("0")
            } else {
                let phs: Vec<String> = list.iter().map(|v| p.push(v.clone())).collect();
                crate::sql!(
                    "CASE WHEN {} IN ({}) THEN 1 ELSE 0 END",
                    map(sql::col(c), prefix).sql_text(),
                    phs.join(", ")
                )
            }
        }
    }
}

fn render_cond(
    c: &Cond,
    prefix: &'static str,
    map: ColMap<'_>,
    cx: &Cx<'_>,
    p: &mut SqlParams,
) -> Sql {
    match c {
        Cond::And(list) if list.is_empty() => Sql::lit("1 = 1"),
        Cond::Or(list) if list.is_empty() => Sql::lit("1 = 0"),
        Cond::And(list) => {
            let parts: Vec<Sql> = list
                .iter()
                .map(|c| render_cond(c, prefix, map, cx, p))
                .collect();
            crate::sql!("({})", Sql::join(parts, " AND ").sql_text())
        }
        Cond::Or(list) => {
            let parts: Vec<Sql> = list
                .iter()
                .map(|c| render_cond(c, prefix, map, cx, p))
                .collect();
            crate::sql!("({})", Sql::join(parts, " OR ").sql_text())
        }
        Cond::Not(inner) => crate::sql!(
            "(CASE WHEN {} THEN 1 ELSE 0 END) = 0",
            render_cond(inner, prefix, map, cx, p).sql_text()
        ),
        Cond::Cmp { expr, op, value } => {
            let rendered = render_expr(expr, prefix, map, cx, p);
            let e = rendered.sql_text();
            let v = p.push(value.clone());
            if *op == Op::Ne {
                crate::sql!("({e} IS NULL OR {e} <> {v})")
            } else {
                crate::sql!("{e} {} {v}", sql::col(op_sql(*op)))
            }
        }
        Cond::In {
            expr,
            values,
            negate,
        } => {
            if values.is_empty() {
                return Sql::lit(if *negate { "1 = 1" } else { "1 = 0" });
            }
            let rendered = render_expr(expr, prefix, map, cx, p);
            let e = rendered.sql_text();
            let phs: Vec<String> = values.iter().map(|v| p.push(v.clone())).collect();
            if *negate {
                crate::sql!("({e} IS NULL OR {e} NOT IN ({}))", phs.join(", "))
            } else {
                crate::sql!("{e} IN ({})", phs.join(", "))
            }
        }
        Cond::Null { expr, negate } => {
            let rendered = render_expr(expr, prefix, map, cx, p);
            let e = rendered.sql_text();
            if *negate {
                crate::sql!("{e} IS NOT NULL")
            } else {
                crate::sql!("{e} IS NULL")
            }
        }
        Cond::Like {
            expr,
            pattern,
            negate,
        } => {
            let rendered = render_expr(expr, prefix, map, cx, p);
            let e = rendered.sql_text();
            // `usearch` folds as `kernel::search::fold` (Unicode case, one apostrophe): any
            // text of the pattern is a parameter, the SQL does not depend on its letters
            let v = p.push(pattern.clone());
            if *negate {
                crate::sql!("({e} IS NULL OR usearch({e}) NOT LIKE {v} ESCAPE '\\')")
            } else {
                crate::sql!("usearch({e}) LIKE {v} ESCAPE '\\'")
            }
        }
        Cond::Bound { bound, included } => {
            let m = bound.moment();
            let d = p.push(m.date.format("%Y-%m-%d").to_string());
            let s = p.push(m.seq);
            let op = match (bound, included) {
                (MomentBound::Before(_), true) => "<",
                (MomentBound::Through(_), true) => "<=",
                (MomentBound::Before(_), false) => ">=",
                (MomentBound::Through(_), false) => ">",
            };
            crate::sql!(
                "({}, {}) {op} ({d}, {s})",
                map("date", prefix).sql_text(),
                map("seq", prefix).sql_text()
            )
        }
        Cond::Const(true) => Sql::lit("1 = 1"),
        Cond::Const(false) => Sql::lit("1 = 0"),
    }
}

/// Columns of the outer query: `<prefix><col>`.
fn outer(c: &'static str, prefix: &'static str) -> Sql {
    crate::sql!("{prefix}{c}")
}

fn side_branch(debit: bool, conds: &[Cond], cx: &Cx<'_>, p: &mut SqlParams) -> Sql {
    let cols: Vec<Sql> = SIDE_COLS
        .iter()
        .map(|(alias, d, c)| {
            crate::sql!(
                "{} AS {}",
                sql::col(if debit { d } else { c }),
                sql::col(alias)
            )
        })
        .collect();
    let account = if debit { "dr_account" } else { "cr_account" };
    // Inside a branch the aliases are the raw columns of `led_core_gl_entries`.
    let map = |c: &'static str, _prefix: &'static str| -> Sql {
        match SIDE_COLS.iter().find(|(alias, _, _)| *alias == c) {
            Some((_, d, cr)) => Sql::lit(if debit { d } else { cr }),
            // A column that is not an alias of the projection is a raw column of
            // `led_core_gl_entries`.
            None => Sql::lit(c),
        }
    };
    let mut wh = vec![crate::sql!("{account} IS NOT NULL")];
    for c in conds {
        wh.push(render_cond(c, "", &map, cx, p));
    }
    crate::sql!(
        "SELECT {} FROM led_core_gl_entries WHERE {}",
        Sql::join(cols, ", ").sql_text(),
        Sql::join(wh, " AND ").sql_text()
    )
}

fn base_conds(conds: &[Cond], alias: &'static str, cx: &Cx<'_>, p: &mut SqlParams) -> Sql {
    let parts: Vec<Sql> = conds
        .iter()
        .map(|c| crate::sql!(" AND {}", render_cond(c, alias, &outer, cx, p).sql_text()))
        .collect();
    Sql::join(parts, "")
}

/// The key index of the records (`pri_core_info_records__ix_key`: the register, then the
/// organization and `d1…d3` as `coalesce(…, '')`, then the period). When the plan compares the
/// organization or a dimension for equality with a non-empty value, this repeats the condition in
/// the form the index uses. A read of the records of a register (`InfoHistory`, `InfoSlice`) then
/// searches the records of the organization (and of the given dimensions) rather than every record
/// of the register (the same as `info::dims_cond`).
fn info_key_conds(conds: &[Cond], p: &mut SqlParams) -> Sql {
    const KEY: [&str; 4] = ["org_id", "d1", "d2", "d3"];
    let parts: Vec<Sql> = conds
        .iter()
        .filter_map(|c| {
            if let Cond::Cmp {
                expr: Expr::Col(col),
                op: Op::Eq,
                value: value @ Param::Text(t),
            } = c
                && KEY.contains(col)
                && !t.is_empty()
            {
                Some((*col, value))
            } else {
                None
            }
        })
        .map(|(col, value)| {
            let v = p.push(value.clone());
            crate::sql!(" AND coalesce(r.{}, '') = {v}", sql::col(col))
        })
        .collect();
    Sql::join(parts, "")
}

fn select_cols(cols: &[&'static str], alias: &'static str) -> Sql {
    let parts: Vec<Sql> = cols
        .iter()
        .map(|c| crate::sql!("{alias}.{} AS {}", sql::col(c), sql::col(c)))
        .collect();
    Sql::join(parts, ", ")
}

/// The rows of [`Relation::AnalyticTotals`]: the fold `BY_ANALYTICS` with its columns renamed to
/// the names of the model (a part of the key that a side lacks is empty text in the fold and `NULL`
/// here). Accounts that have one of the plan's types in a subconto slot, or whose analytics is
/// derived, are left out, because the fold keeps no subconto ([`Relation::AnalyticTotals`]).
fn analytic_totals_from(_folds: &Folds<'_>, cx: &Cx<'_>, p: &mut SqlParams) -> Sql {
    let mut outside: Vec<&String> = cx.an.slots.values().flatten().flatten().collect();
    outside.extend(&cx.an.derived);
    outside.sort();
    outside.dedup();
    let without = if outside.is_empty() {
        Sql::lit("")
    } else {
        let phs: Vec<String> = outside.into_iter().map(|a| p.push(a.clone())).collect();
        crate::sql!(" WHERE account NOT IN ({})", phs.join(", "))
    };
    crate::sql!(
        "(SELECT org_id, period, account AS acc, NULLIF(carrier, '') AS co, \
         NULLIF(dims, '') AS dims, dr_amount AS dr, cr_amount AS cr, alloc_dr AS adr, \
         alloc_cr AS acr FROM drv_core_gl_analytics_totals{}) t",
        without.sql_text()
    )
}

fn render_from(from: &Relation, cx: &Cx<'_>, p: &mut SqlParams) -> Sql {
    match from {
        Relation::Entries => Sql::lit("led_core_gl_entries t"),
        Relation::AnalyticTotals => match cx.folds {
            Some(folds) => analytic_totals_from(folds, cx, p),
            // The core runs a plan of the fold with its folds (`ReadCtx::query`); without them the
            // relation is empty, never the tables with the buffer of the connection outside.
            None => Sql::lit(
                "(SELECT NULL AS org_id, NULL AS period, NULL AS acc, NULL AS co, NULL AS dims, \
                 0 AS dr, 0 AS cr, 0 AS adr, 0 AS acr WHERE 0) t",
            ),
        },
        Relation::Movements { register } => {
            let ph = p.push(register.clone());
            crate::sql!("(SELECT * FROM led_core_reg_movements WHERE register = {ph}) t")
        }
        Relation::Sides { branch } => {
            let d = side_branch(true, branch, cx, p);
            let c = side_branch(false, branch, cx, p);
            crate::sql!("({} UNION ALL {}) t", d.sql_text(), c.sql_text())
        }
        Relation::Docs {
            doc_type,
            table,
            base,
        } => {
            let cols = select_cols(&DOC_COLS, "d");
            let (lines, join) = match table {
                Some(t) => {
                    let ph = p.push(JsonPath::new(["tables", t.as_str()]).to_string());
                    (
                        Sql::lit(", l.key + 1 AS line_no, l.value AS line"),
                        crate::sql!(", json_each(d.body, {ph}) l"),
                    )
                }
                None => (Sql::lit(""), Sql::lit("")),
            };
            let ty = p.push(doc_type.clone());
            let wh = base_conds(base, "d.", cx, p);
            crate::sql!(
                "(SELECT {}{} FROM pri_core_documents d{} WHERE d.type = {ty}{}) t",
                cols.sql_text(),
                lines.sql_text(),
                join.sql_text(),
                wh.sql_text()
            )
        }
        Relation::InfoHistory { register, base } => {
            let cols = select_cols(&INFO_COLS, "r");
            let ph = p.push(register.clone());
            let wh = base_conds(base, "r.", cx, p);
            let key = info_key_conds(base, p);
            crate::sql!(
                "(SELECT {} FROM pri_core_info_records r WHERE r.register = {ph}{}{}) t",
                cols.sql_text(),
                wh.sql_text(),
                key.sql_text()
            )
        }
        Relation::InfoSlice {
            register,
            partition,
            base,
        } => {
            let cols = select_cols(&INFO_COLS, "r");
            let keys: Vec<Sql> = partition
                .iter()
                .map(|c| crate::sql!("COALESCE(r.{}, '')", sql::col(c)))
                .collect();
            // The record of the latest document for a key and date: the single order that every
            // read of the records uses.
            let latest = crate::platform::ledger::info::LATEST_FIRST;
            let over = if keys.is_empty() {
                crate::sql!("ORDER BY r.period DESC{}", latest)
            } else {
                // Records of one date and key: the last by the other dimensions (deterministic).
                let rest: Vec<Sql> = INFO_COLS[..3]
                    .iter()
                    .filter(|c| !partition.contains(c))
                    .map(|c| crate::sql!(", COALESCE(r.{}, '') DESC", sql::col(c)))
                    .collect();
                crate::sql!(
                    "PARTITION BY {} ORDER BY r.period DESC{}{}",
                    Sql::join(keys, ", ").sql_text(),
                    latest,
                    Sql::join(rest, "").sql_text()
                )
            };
            let ph = p.push(register.clone());
            let wh = base_conds(base, "r.", cx, p);
            let key = info_key_conds(base, p);
            let names: Vec<Sql> = INFO_COLS
                .iter()
                .map(|c| crate::sql!("s.{}", sql::col(c)))
                .collect();
            crate::sql!(
                "(SELECT {} FROM (SELECT {}, ROW_NUMBER() OVER ({}) AS rn \
                 FROM pri_core_info_records r WHERE r.register = {ph}{}{}) s WHERE s.rn = 1) t",
                Sql::join(names, ", ").sql_text(),
                cols.sql_text(),
                over.sql_text(),
                wh.sql_text(),
                key.sql_text()
            )
        }
    }
}

/// The chronological order of information register records: the period, the dimensions, then the
/// shared order of two records with the same key and date
/// ([`crate::platform::ledger::info::EARLIEST_FIRST`]).
const INFO_CHRONOLOGICAL: &str = crate::__const_concat!(
    " ORDER BY t.period, t.d1, t.d2, t.d3",
    crate::platform::ledger::info::EARLIEST_FIRST,
);

/// `ORDER BY` of a list of records of the source.
fn chronological(from: &Relation) -> Sql {
    Sql::lit(match from {
        Relation::Docs { table: Some(_), .. } => " ORDER BY t.date, t.seq, t.id, t.line_no",
        Relation::Docs { table: None, .. } => " ORDER BY t.date, t.seq, t.id",
        Relation::InfoHistory { .. } | Relation::InfoSlice { .. } => INFO_CHRONOLOGICAL,
        Relation::Entries | Relation::Sides { .. } | Relation::Movements { .. } => {
            " ORDER BY t.date, t.seq, t.recorder_id, t.line_no"
        }
        Relation::AnalyticTotals => " ORDER BY t.period, t.acc, t.co, t.dims",
    })
}

fn render_agg(a: &Agg) -> Sql {
    match a {
        Agg::Sum(c) => crate::sql!("SUM(t.{})", sql::col(c)),
        Agg::SumIn(c) => crate::sql!(
            "SUM(CASE WHEN t.sign > 0 THEN t.{} ELSE 0 END)",
            sql::col(c)
        ),
        Agg::SumOut(c) => crate::sql!(
            "SUM(CASE WHEN t.sign < 0 THEN t.{} ELSE 0 END)",
            sql::col(c)
        ),
        Agg::SumSigned(c) => crate::sql!("SUM(t.sign * t.{})", sql::col(c)),
        Agg::Count => Sql::lit("COUNT(*)"),
    }
}

/// Renders a plan: the text and its parameters. The text depends only on the shape of the plan
/// (the number of values of a list included), never on the values themselves.
pub(super) fn render(
    plan: &QueryPlan,
    an: &Analytics,
    folds: Option<&Folds<'_>>,
) -> (String, SqlParams) {
    let mut p = SqlParams::new();
    let cx = Cx {
        an,
        rel: &plan.from,
        folds,
    };
    let from = render_from(&plan.from, &cx, &mut p);
    let keys: Vec<Sql> = plan
        .keys
        .iter()
        .map(|k| render_expr(k, "t.", &outer, &cx, &mut p))
        .collect();
    let mut select: Vec<Sql> = keys.clone();
    select.extend(plan.aggs.iter().map(render_agg));
    if select.is_empty() {
        select.push(Sql::lit("COUNT(*)"));
    }
    let mut sql = crate::sql!(
        "SELECT {} FROM {}",
        Sql::join(select, ", ").sql_text(),
        from.sql_text()
    );
    let conds: Vec<Sql> = plan
        .conds
        .iter()
        .map(|c| render_cond(c, "t.", &outer, &cx, &mut p))
        .collect();
    if !conds.is_empty() {
        sql = crate::sql!(
            "{} WHERE {}",
            sql.sql_text(),
            Sql::join(conds, " AND ").sql_text()
        );
    }
    if !plan.aggs.is_empty() && !keys.is_empty() {
        sql = crate::sql!(
            "{} GROUP BY {}",
            sql.sql_text(),
            Sql::join(keys, ", ").sql_text()
        );
    }
    if plan.chronological {
        sql = crate::sql!("{}{}", sql.sql_text(), chronological(&plan.from).sql_text());
    }
    if let Some(n) = plan.limit {
        // No table holds more than `i64::MAX` rows, so this is the same as no limit.
        let ph = p.push(kernel::count::len_i64(n));
        sql = crate::sql!("{} LIMIT {ph}", sql.sql_text());
    }
    (sql.sql_text().to_string(), p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::parse_date;
    use kernel::search::like_escape;

    fn text(plan: &QueryPlan) -> String {
        render(plan, &Analytics::default(), None).0
    }

    #[test]
    fn a_turnover_query_pushes_conditions_into_both_branches() {
        let mut plan = QueryPlan::new(Relation::Sides {
            branch: vec![
                Cond::Cmp {
                    expr: Expr::Col("org_id"),
                    op: Op::Eq,
                    value: Param::Text("org".into()),
                },
                Cond::In {
                    expr: Expr::Col("acc"),
                    values: vec![Param::Text("361".into())],
                    negate: false,
                },
            ],
        });
        plan.keys = vec![Expr::Col("acc"), Expr::Col("date")];
        plan.aggs = vec![Agg::Sum("dr"), Agg::Count];
        plan.conds = vec![Cond::Bound {
            bound: MomentBound::start_of_day(parse_date("2025-01-01").unwrap()),
            included: false,
        }];
        let (sql, p) = render(&plan, &Analytics::default(), None);
        assert!(sql.contains("dr_account IN (?2)"), "{sql}");
        assert!(sql.contains("cr_account IN (?4)"), "{sql}");
        assert!(sql.contains("GROUP BY t.acc, t.date"), "{sql}");
        assert!(sql.contains("(t.date, t.seq) >= (?5, ?6)"), "{sql}");
        assert_eq!(p.values.len(), 6);
    }

    #[test]
    fn negations_keep_empty_values_and_like_is_escaped() {
        let e = Expr::Col("content");
        let plan = QueryPlan {
            conds: vec![
                Cond::Cmp {
                    expr: e.clone(),
                    op: Op::Ne,
                    value: Param::Text("x".into()),
                },
                Cond::Like {
                    expr: e.clone(),
                    pattern: format!("%{}%", like_escape("50%_\\")),
                    negate: false,
                },
                Cond::Not(Box::new(Cond::Null {
                    expr: e,
                    negate: true,
                })),
                Cond::In {
                    expr: Expr::Col("acc"),
                    values: vec![],
                    negate: false,
                },
            ],
            ..QueryPlan::new(Relation::Entries)
        };
        let sql = text(&plan);
        assert!(
            sql.contains("(t.content IS NULL OR t.content <> ?1)"),
            "{sql}"
        );
        assert!(
            sql.contains("usearch(t.content) LIKE ?2 ESCAPE '\\'"),
            "{sql}"
        );
        assert!(
            sql.contains("(CASE WHEN t.content IS NOT NULL THEN 1 ELSE 0 END) = 0"),
            "{sql}"
        );
        assert!(sql.ends_with("1 = 0"), "{sql}");
        assert_eq!(like_escape("50%_\\"), "50\\%\\_\\\\");
    }

    #[test]
    fn the_analytic_of_a_side_is_the_slot_the_cost_object_the_set_and_the_derived_value() {
        use super::super::plan::SideSel;
        let division = AnalyticTypeCode::parse("division").unwrap();
        let plan = QueryPlan {
            keys: vec![Expr::Analytic {
                side: SideSel::Own,
                code: division.clone(),
            }],
            aggs: vec![Agg::Sum("dr")],
            ..QueryPlan::new(Relation::Sides { branch: vec![] })
        };
        let an = Analytics {
            slots: BTreeMap::from([(
                division.clone(),
                [vec!["23".into()], vec![], vec!["91".into(), "92".into()]],
            )]),
            derived: vec!["361".into()],
            derived_slots: BTreeMap::from([(
                division,
                vec![DerivedSlot {
                    org: kernel::Id::new(),
                    slot: 1,
                    accounts: vec!["361".into()],
                }],
            )]),
            at: Some(kernel::parse_date("2026-12-31").unwrap()),
        };
        let (sql, p) = render(&plan, &an, None);
        assert!(
            sql.contains(
                "COALESCE(CASE WHEN t.acc IN (?1) THEN t.s1 WHEN t.acc IN (?2, ?3) THEN t.s3 ELSE NULL END, \
                 (SELECT o.id FROM pri_core_catalog_items o WHERE o.id = t.co AND o.subtype = ?4), \
                 (SELECT i.value FROM led_core_dim_set_items i WHERE i.set_key = t.dims AND i.type = ?5), \
                 CASE WHEN t.org_id = ?9 AND t.acc IN (?10) THEN (SELECT json_extract(r.value, ?7) FROM pri_core_info_records r \
                 WHERE r.register = ?6 AND coalesce(r.org_id, '') = +t.org_id AND coalesce(r.d2, '') = +?4 AND coalesce(r.d1, '') = +t.s2 AND r.period <= ?8 ORDER BY r.period DESC"
            ),
            "{sql}"
        );
        // The keys of the sets go into the projection of the sides, never into the model.
        assert!(sql.contains("dr_dims AS dims, cr_dims AS cdims"), "{sql}");
        assert_eq!(p.values.len(), 10);
        // Without the derived accounts there is no fourth branch.
        let sql = text(&plan);
        assert!(!sql.contains("pri_core_info_records"), "{sql}");
        assert!(
            sql.starts_with("SELECT COALESCE(NULL, (SELECT o.id"),
            "{sql}"
        );
    }

    #[test]
    fn register_movements_read_one_register() {
        let plan = QueryPlan {
            keys: vec![Expr::Col("d1")],
            aggs: vec![Agg::SumIn("r1"), Agg::SumOut("r1"), Agg::SumSigned("r2")],
            limit: Some(10),
            ..QueryPlan::new(Relation::Movements {
                register: "stock".into(),
            })
        };
        let (sql, p) = render(&plan, &Analytics::default(), None);
        assert_eq!(
            sql,
            "SELECT t.d1, SUM(CASE WHEN t.sign > 0 THEN t.r1 ELSE 0 END), \
             SUM(CASE WHEN t.sign < 0 THEN t.r1 ELSE 0 END), SUM(t.sign * t.r2) \
             FROM (SELECT * FROM led_core_reg_movements WHERE register = ?1) t GROUP BY t.d1 LIMIT ?2"
        );
        assert_eq!(p.values.len(), 2);
    }

    #[test]
    fn documents_and_information_records_read_their_own_tables() {
        use super::super::plan::Step;
        let org = Cond::Cmp {
            expr: Expr::Col("org_id"),
            op: Op::Eq,
            value: Param::Text("org".into()),
        };
        let counterparty = Expr::Json {
            col: "body",
            path: JsonPath::new(["header", "counterparty"]),
            flag: false,
            presentation: false,
        };
        let plan = QueryPlan {
            keys: vec![
                Expr::Col("date"),
                Expr::Json {
                    col: "line",
                    path: JsonPath::new(["qty"]),
                    flag: false,
                    presentation: false,
                },
                Expr::Attr {
                    of: Box::new(Expr::Attr {
                        of: Box::new(counterparty),
                        step: Step {
                            table: Table::Catalog,
                            pick: Pick::Col("parent_id"),
                        },
                    }),
                    step: Step {
                        table: Table::Catalog,
                        pick: Pick::Json {
                            path: JsonPath::new(["vatPayer"]),
                            flag: true,
                            presentation: false,
                        },
                    },
                },
            ],
            chronological: true,
            ..QueryPlan::new(Relation::Docs {
                doc_type: "trade.sales_invoice".into(),
                table: Some("goods".into()),
                base: vec![org.clone()],
            })
        };
        let (sql, p) = render(&plan, &Analytics::default(), None);
        assert_eq!(
            sql,
            "SELECT t.date, json_extract(t.line, ?4), (SELECT COALESCE(json_extract(a2.data, ?6), 0) \
             FROM pri_core_catalog_items a2 WHERE a2.id = (SELECT a1.parent_id FROM pri_core_catalog_items a1 \
             WHERE a1.id = json_extract(t.body, ?5))) FROM (SELECT d.id AS id, d.org_id AS org_id, \
             d.number AS number, d.date AS date, d.seq AS seq, d.status AS status, \
             d.deletion_mark AS deletion_mark, d.comment AS comment, d.based_on_id AS based_on_id, \
             d.body AS body, l.key + 1 AS line_no, l.value AS line FROM pri_core_documents d, \
             json_each(d.body, ?1) l WHERE d.type = ?2 AND d.org_id = ?3) t \
             ORDER BY t.date, t.seq, t.id, t.line_no"
        );
        assert_eq!(p.values.len(), 6);
        let slice = QueryPlan {
            keys: vec![Expr::Col("period"), Expr::Col("d1")],
            ..QueryPlan::new(Relation::InfoSlice {
                register: "payroll.hr".into(),
                partition: vec!["d1"],
                base: vec![org],
            })
        };
        let sql = render(&slice, &Analytics::default(), None).0;
        assert!(
            sql.contains(&format!(
                "ROW_NUMBER() OVER (PARTITION BY COALESCE(r.d1, '') ORDER BY r.period DESC{}, \
                 COALESCE(r.d2, '') DESC, COALESCE(r.d3, '') DESC) AS rn FROM pri_core_info_records r \
                 WHERE r.register = ?1 AND r.org_id = ?2 AND coalesce(r.org_id, '') = ?3) s WHERE s.rn = 1) t",
                crate::platform::ledger::info::LATEST_FIRST
            )),
            "{sql}"
        );
    }

    #[test]
    fn the_aliases_of_a_side_are_the_columns_of_the_model() {
        let aliases: Vec<&str> = SIDE_COLS
            .iter()
            .map(|(a, _, _)| *a)
            .filter(|a| !["dims", "cdims"].contains(a))
            .collect();
        assert_eq!(aliases, super::super::plan::SIDE_NAMES);
    }
}
