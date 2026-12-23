//! Reading the ledger through a query plan: the read API that a caller outside storage (the report
//! builder) uses instead of SQL and a connection.
//!
//! * [`plan`]: the read model of the relations ([`Relation`]: entries, sides of entries, movements
//!   of a register, documents and the rows of their tables, the history and the slice of an
//!   information register) and the expressions, conditions and aggregates over their columns
//!   ([`QueryPlan`]);
//! * [`ReadCtx::query`]: runs a plan within [`Limits`] (a deadline, a maximum number of rows); it
//!   first checks every name in the plan against the model, so a plan cannot reach a column the
//!   model does not publish;
//! * [`ReadCtx::catalog_subtree`], [`ReadCtx::catalog_names`]: the two catalog reads that a builder
//!   filter expands into.
//!
//! The SQL text, its dialect (`json_extract`, `json_each`, `ROW_NUMBER`) and the time-based
//! interruption stay in this module ([`sql`] and [`exec`] are private), so a move to PostgreSQL
//! changes them here, not in the callers.

mod catalog;
mod exec;
pub mod plan;
mod sql;
#[cfg(any(test, feature = "test-stubs"))]
pub mod trace;

use std::time::Instant;

use crate::ctx::ReadCtx;
use crate::error::Error;

pub use plan::{
    Agg, Col, Cond, Expr, JsonPath, KeyVal, Op, Param, Pick, QueryPlan, Relation, Row, SideSel,
    Step, Table,
};

/// How long a read for a report or `ledger.query.run` may take: one limit for all reads by plan
/// (the builder's report, the public contract). A statement that exceeds it is interrupted.
pub const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);

/// The limits of a query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The statement is interrupted at this moment.
    pub deadline: Instant,
    /// Most rows of the result.
    pub max_rows: usize,
}

/// Why a query gave no rows.
#[derive(Debug)]
pub enum QueryError {
    /// The [`Limits`] deadline passed, before or during the query.
    Deadline,
    /// The result has more rows than [`Limits::max_rows`].
    TooManyRows,
    /// A plan outside the model of reading (an internal error) or an error of the database.
    Failed(Error),
}

impl From<Error> for QueryError {
    fn from(e: Error) -> Self {
        QueryError::Failed(e)
    }
}

impl ReadCtx<'_> {
    /// Runs a plan: the rows of its keys and aggregates, at most `limits.max_rows`, before
    /// `limits.deadline`.
    pub fn query(&self, plan: &QueryPlan, limits: Limits) -> Result<Vec<Row>, QueryError> {
        plan.check()?;
        let analytics = self.resolve_analytics(plan)?;
        // The folds have a single read path, which first writes the connection's buffer into the
        // tables.
        let folds = match plan.from {
            Relation::AnalyticTotals => Some(self.folds()?),
            Relation::Entries
            | Relation::Sides { .. }
            | Relation::Movements { .. }
            | Relation::Docs { .. }
            | Relation::InfoHistory { .. }
            | Relation::InfoSlice { .. } => None,
        };
        exec::grouped(self.conn(), plan, &analytics, folds.as_ref(), limits)
    }

    /// Resolves the analytics a plan reads against the chart of accounts of the database: the
    /// positions of each type among the subconto of the accounts, and the accounts whose analytics
    /// is derived ([`Expr::Analytic`]).
    fn resolve_analytics(&self, plan: &QueryPlan) -> crate::error::Result<sql::Analytics> {
        let codes = plan.analytic_codes();
        if codes.is_empty() {
            return Ok(sql::Analytics::default());
        }
        let chart = self.chart()?;
        let mut slots = std::collections::BTreeMap::new();
        for code in codes {
            let mut lists: [Vec<String>; 3] = Default::default();
            for a in chart.all() {
                if let Some(i) = a.subconto_index(code.as_str())
                    && let Some(list) = lists.get_mut(i)
                {
                    list.push(a.code.clone());
                }
            }
            slots.insert(code, lists);
        }
        let derived: Vec<&crate::platform::ledger::accounts::Account> = chart
            .all()
            .filter(|a| !a.subconto.is_empty() && self.app().derived_analytics(&chart, &a.code))
            .collect();
        let derived_slots = self.derived_slots(&chart, &derived, &slots, plan.at)?;
        Ok(sql::Analytics {
            slots,
            derived: derived.iter().map(|a| a.code.clone()).collect(),
            derived_slots,
            at: plan.at,
        })
    }

    /// Where the derived types of a plan come from ([`sql::DerivedSlot`]). In every organization it
    /// takes the rule of the type in force at `at` (the latest if none) that is on and names a
    /// subconto kind (`derivedFromSubconto`), and applies it to the accounts of the ceiling
    /// `DerivedOnly` that the rule covers (its most specific mask allows the type) and that keep
    /// that kind. A type without such a rule has no derived value, whatever records
    /// `analytics_derived` keeps. The read is bounded: a database keeps a handful of organizations,
    /// and a type has one rule in each.
    fn derived_slots(
        &self,
        chart: &crate::platform::ledger::accounts::Chart,
        derived: &[&crate::platform::ledger::accounts::Account],
        codes: &std::collections::BTreeMap<
            crate::platform::analytics::AnalyticTypeCode,
            [Vec<String>; 3],
        >,
        at: Option<chrono::NaiveDate>,
    ) -> crate::error::Result<
        std::collections::BTreeMap<
            crate::platform::analytics::AnalyticTypeCode,
            Vec<sql::DerivedSlot>,
        >,
    > {
        use crate::platform::analytics::org_rules::AnalyticsRule;
        let mut out = std::collections::BTreeMap::new();
        if derived.is_empty() {
            return Ok(out);
        }
        // saturate: with no date, this takes the rules in force now and later, the latest of each
        // type
        let date = at.unwrap_or(chrono::NaiveDate::MAX);
        for org in self.organizations()? {
            for rule in AnalyticsRule::in_force(self, &org.id, date)? {
                let body = &rule.body;
                let (true, true, Some(kind)) = (
                    codes.contains_key(&rule.analytic_type),
                    body.enabled,
                    body.derived_from_subconto.as_deref(),
                ) else {
                    continue;
                };
                let mut by_slot: std::collections::BTreeMap<usize, Vec<String>> =
                    std::collections::BTreeMap::new();
                for a in derived {
                    let takes = body.presence(chart, &a.code).is_some_and(|p| p.allows());
                    if let (true, Some(i @ 0..3)) = (takes, a.subconto_index(kind)) {
                        by_slot.entry(i).or_default().push(a.code.clone());
                    }
                }
                let groups: &mut Vec<sql::DerivedSlot> =
                    out.entry(rule.analytic_type.clone()).or_default();
                groups.extend(
                    by_slot
                        .into_iter()
                        .map(|(slot, accounts)| sql::DerivedSlot {
                            org: org.id,
                            slot,
                            accounts,
                        }),
                );
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TestApp;
    use std::time::Duration;

    fn limits() -> Limits {
        Limits {
            deadline: Instant::now() + Duration::from_secs(5),
            max_rows: 10,
        }
    }

    #[test]
    fn a_query_refuses_a_plan_outside_the_model_and_keeps_its_limits() {
        let t = TestApp::new();
        t.read(|ctx| {
            let foreign = QueryPlan {
                keys: vec![Expr::Col("password_hash")],
                ..QueryPlan::new(Relation::Entries)
            };
            match ctx.query(&foreign, limits()) {
                Err(QueryError::Failed(e)) => assert!(e.to_string().contains("password_hash")),
                other => panic!("{other:?}"),
            }
            let count = QueryPlan {
                aggs: vec![Agg::Count],
                ..QueryPlan::new(Relation::Entries)
            };
            let rows = ctx.query(&count, limits()).unwrap();
            assert_eq!(
                rows,
                vec![Row {
                    keys: vec![],
                    vals: vec![0]
                }]
            );
            let past = Limits {
                deadline: Instant::now(),
                max_rows: 10,
            };
            assert!(matches!(ctx.query(&count, past), Err(QueryError::Deadline)));
            let none = Limits {
                max_rows: 0,
                ..limits()
            };
            assert!(matches!(
                ctx.query(&count, none),
                Err(QueryError::TooManyRows)
            ));
            Ok(())
        });
    }

    /// On an account with derived analytics, the derived value is read through the key index of the
    /// records (the register, the organization and both dimensions, `coalesce(…, '')`), never by
    /// the register alone, because the subquery runs for each side of such an account.
    #[test]
    fn the_derived_value_is_read_by_the_key_index_of_the_records() {
        let at = Some(kernel::parse_date("2026-12-31").unwrap());
        let code = crate::platform::analytics::AnalyticTypeCode::parse("user.t1").unwrap();
        let plan = QueryPlan {
            keys: vec![Expr::Analytic {
                side: SideSel::Own,
                code,
            }],
            aggs: vec![Agg::Sum("dr")],
            at,
            ..QueryPlan::new(Relation::Sides { branch: vec![] })
        };
        let an = sql::Analytics {
            slots: Default::default(),
            derived: vec!["361".into()],
            derived_slots: [(
                plan.analytic_codes().into_iter().next().unwrap(),
                vec![sql::DerivedSlot {
                    org: kernel::Id::new(),
                    slot: 1,
                    accounts: vec!["361".into()],
                }],
            )]
            .into(),
            at,
        };
        let (text, p) = sql::render(&plan, &an, None);
        let t = TestApp::new();
        let refs = p.refs();
        let lines: Vec<String> = t
            .conn
            .prepare(&format!("EXPLAIN QUERY PLAN {text}"))
            .unwrap()
            .query_map(refs.as_slice(), |r| r.get::<_, String>(3))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let records: Vec<&String> = lines
            .iter()
            .filter(|l| l.contains("pri_core_info_records"))
            .collect();
        // The subquery for the rule's slot (the grouping key repeats it).
        assert!(!records.is_empty(), "{lines:#?}");
        for l in records {
            assert!(
                l.contains(
                    "USING INDEX pri_core_info_records__ix_key (register=? AND <expr>=? AND <expr>=? AND <expr>=?"
                ),
                "{l}"
            );
        }
    }

    /// A builder slice of a register (`InfoSlice`) reads the organization's records through the key
    /// index, never every record of the register.
    #[test]
    fn a_slice_of_a_register_reads_the_records_of_the_organization_by_the_key_index() {
        let org = Cond::Cmp {
            expr: Expr::Col("org_id"),
            op: Op::Eq,
            value: Param::Text(kernel::Id::new().to_string()),
        };
        let slice = QueryPlan {
            keys: vec![Expr::Col("period"), Expr::Col("d1")],
            ..QueryPlan::new(Relation::InfoSlice {
                register: "analytics_rules".into(),
                partition: vec!["d1"],
                base: vec![org],
            })
        };
        let (text, p) = sql::render(&slice, &sql::Analytics::default(), None);
        let t = TestApp::new();
        let refs = p.refs();
        let lines: Vec<String> = t
            .conn
            .prepare(&format!("EXPLAIN QUERY PLAN {text}"))
            .unwrap()
            .query_map(refs.as_slice(), |r| r.get::<_, String>(3))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert!(
            lines.iter().any(|l| l.contains(
                "SEARCH r USING INDEX pri_core_info_records__ix_key (register=? AND <expr>=?)"
            )),
            "{lines:#?}"
        );
    }

    #[test]
    fn a_date_is_a_parameter_of_its_text() {
        let d = kernel::parse_date("2025-03-01").unwrap();
        let p = QueryPlan {
            conds: vec![Cond::Cmp {
                expr: Expr::Col("date"),
                op: Op::Ge,
                value: Param::Date(d),
            }],
            aggs: vec![Agg::Count],
            ..QueryPlan::new(Relation::Entries)
        };
        let t = TestApp::new();
        let (rows, log) = trace::record(|| t.read(|ctx| Ok(ctx.query(&p, limits()).unwrap())));
        assert_eq!(rows.len(), 1);
        assert_eq!(log.len(), 1);
        assert!(log[0].sql.ends_with("WHERE t.date >= ?1"), "{}", log[0].sql);
        assert_eq!(log[0].params, vec!["\"2025-03-01\"".to_string()]);
    }
}
