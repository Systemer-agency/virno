//! The expense plan by cost object and its comparison with the actuals.
//!
//! * The plan is the module's register `sample.plan`: one record per organization, cost object and
//!   month (dated the first day of the month); a record for the same month replaces the earlier
//!   one.
//! * The actuals are the debit turnover of account 23 «Виробництво» by the cost object of the entry
//!   side (`ledger.query.run`, the column `co`), with the rights of the user who runs the report.
//! * The deviation is actuals minus plan.

use std::collections::BTreeMap;

use module_sdk::host::{
    ById, CommandCall, Host, ReadCall, ReadHost, ReadHostExt, RegisterRead, RegisterWrite,
};
use module_sdk::query::{Filter, Group, LedgerQuery, Measure, Op, Relation, Target};
use module_sdk::registrar::{CommandMethod, QueryMethod, ReportHandler, params};
use module_sdk::report::{ColumnKind, ReportColumn, ReportLine, ReportTable, RowStyle};
use module_sdk::{Amount, Datelike, Id, NaiveDate, SdkError};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::{ACCOUNT, PLAN};

/// The parameters of the report and of the reading method.
#[derive(Debug, Deserialize)]
struct Period {
    org: Id,
    from: NaiveDate,
    to: NaiveDate,
}

/// The parameters of `sample.plan.set`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlanOfMonth {
    org: Id,
    cost_object: Id,
    month: NaiveDate,
    amount: Amount,
}

/// A line's cost object: its id and name (the name only with the right to read it).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CostObject {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// A line of the comparison.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    /// `None` for the account 23 sides without a cost object.
    pub cost_object: Option<CostObject>,
    pub plan: Amount,
    pub fact: Amount,
    /// The fact minus the plan.
    pub deviation: Amount,
}

/// A plan record as the host reads it back.
#[derive(Debug, Deserialize)]
struct PlanRecord {
    date: NaiveDate,
    dimensions: PlanKey,
    resources: PlanAmount,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlanKey {
    cost_object: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PlanAmount {
    amount: Amount,
}

/// The first day of the month of `date`, which is the date of a plan record.
fn month_of(date: NaiveDate) -> Result<NaiveDate, SdkError> {
    NaiveDate::from_ymd_opt(date.year(), date.month(), 1)
        .ok_or_else(|| SdkError::internal(format!("перший день місяця дати {date}")))
}

/// An amount from the `ledger.query.run` response: a decimal amount as text.
fn amount_of(v: &Value) -> Result<Amount, SdkError> {
    match v {
        Value::Null => Ok(Amount::ZERO),
        Value::String(s) => s.parse().map_err(|e| {
            SdkError::internal(format!("сума «{s}» у відповіді ledger.query.run: {e}"))
        }),
        Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => {
            Ok(serde_json::from_value(v.clone())?)
        }
    }
}

/// The plan and the fact of the cost objects of the organization over the period.
fn compare(host: &mut dyn ReadHost, p: &Period) -> Result<Vec<Line>, SdkError> {
    // key: the cost object id ("" if none); value: (name, plan, fact)
    let mut lines: BTreeMap<String, (Option<String>, Amount, Amount)> = BTreeMap::new();
    let fact = host.ledger_query(LedgerQuery {
        relation: Relation::Sides,
        org: p.org,
        from: p.from,
        to: p.to,
        filter: vec![Filter {
            target: Target::Col("acc".to_string()),
            side: None,
            op: Op::Eq,
            values: vec![ACCOUNT.to_string()],
        }],
        group_by: vec![Group {
            target: Target::Col("co".to_string()),
            side: None,
        }],
        measures: vec![Measure::sum("dr")],
        limit: None,
    })?;
    for row in &fact.rows {
        let (Some(key), Some(sum)) = (row.first(), row.last()) else {
            continue;
        };
        let object: Option<CostObject> = serde_json::from_value(key.clone())?;
        let (id, name) = match object {
            Some(o) => (o.id, o.name),
            None => (String::new(), None),
        };
        let line = lines
            .entry(id)
            .or_insert((name, Amount::ZERO, Amount::ZERO));
        line.2 += amount_of(sum)?;
    }
    let mut dimensions = Map::new();
    dimensions.insert("org".to_string(), json!(p.org));
    let records: Vec<PlanRecord> = host.read_as(ReadCall::RegisterRead(RegisterRead {
        register: crate::code(PLAN),
        on: None,
        dimensions,
    }))?;
    let first = month_of(p.from)?;
    for r in records
        .into_iter()
        .filter(|r| r.date >= first && r.date <= p.to)
    {
        let id = r.dimensions.cost_object.unwrap_or_default();
        let line = lines
            .entry(id)
            .or_insert((None, Amount::ZERO, Amount::ZERO));
        line.1 += r.resources.amount;
    }
    let mut out = Vec::new();
    for (id, (name, plan, fact)) in lines {
        let cost_object = if id.is_empty() {
            None
        } else {
            let name = match name {
                Some(n) => Some(n),
                // A cost object with a plan and no fact: its name from its card.
                None => {
                    let item = host.read(ReadCall::CatalogGet(ById {
                        id: id
                            .parse()
                            .map_err(|_| SdkError::internal(format!("об'єкт витрат «{id}»")))?,
                    }))?;
                    item.get("name").and_then(Value::as_str).map(str::to_string)
                }
            };
            Some(CostObject { id, name })
        };
        out.push(Line {
            cost_object,
            plan,
            fact,
            deviation: fact - plan,
        });
    }
    out.sort_by(|a, b| {
        let key = |l: &Line| {
            l.cost_object
                .as_ref()
                .map(|o| (o.name.clone().unwrap_or_default(), o.id.clone()))
        };
        key(a).cmp(&key(b))
    });
    Ok(out)
}

/// Totals over the lines: plan, fact, deviation.
fn totals(lines: &[Line]) -> (Amount, Amount, Amount) {
    lines.iter().fold(
        (Amount::ZERO, Amount::ZERO, Amount::ZERO),
        |(p, f, d), l| (p + l.plan, f + l.fact, d + l.deviation),
    )
}

/// `sample.planFact.get`: the lines and their totals.
pub struct PlanFactQuery;

impl QueryMethod for PlanFactQuery {
    fn call(&self, host: &mut dyn ReadHost, p: Value) -> Result<Value, SdkError> {
        let p: Period = params(&p)?;
        let lines = compare(host, &p)?;
        let (plan, fact, deviation) = totals(&lines);
        Ok(json!({
            "lines": lines,
            "totals": {"plan": plan, "fact": fact, "deviation": deviation},
        }))
    }
}

/// The report «План і факт витрат за об'єктами».
pub struct PlanFactReport;

impl ReportHandler for PlanFactReport {
    fn run(&self, host: &mut dyn ReadHost, p: &Value) -> Result<ReportTable, SdkError> {
        let p: Period = params(p)?;
        let lines = compare(host, &p)?;
        let column = |key: &str, label: &str, kind| ReportColumn {
            key: key.to_string(),
            label: label.to_string(),
            kind,
        };
        let cells = |object: Value, plan: Amount, fact: Amount, deviation: Amount| {
            let mut c = Map::new();
            c.insert("costObject".to_string(), object);
            c.insert("plan".to_string(), json!(plan));
            c.insert("fact".to_string(), json!(fact));
            c.insert("deviation".to_string(), json!(deviation));
            c
        };
        let rows = lines
            .iter()
            .map(|l| {
                let name = match &l.cost_object {
                    Some(o) => o.name.clone().unwrap_or_else(|| o.id.clone()),
                    None => "Без об'єкта витрат".to_string(),
                };
                ReportLine {
                    level: 0,
                    cells: cells(json!(name), l.plan, l.fact, l.deviation),
                    style: RowStyle::Normal,
                }
            })
            .collect();
        let (plan, fact, deviation) = totals(&lines);
        Ok(ReportTable {
            title: "План і факт витрат за об'єктами".to_string(),
            subtitle: format!(
                "Рахунок {ACCOUNT} «Виробництво», {} – {}",
                p.from.format("%d.%m.%Y"),
                p.to.format("%d.%m.%Y")
            ),
            columns: vec![
                column("costObject", "Об'єкт витрат", ColumnKind::String),
                column("plan", "План", ColumnKind::Amount),
                column("fact", "Факт", ColumnKind::Amount),
                column("deviation", "Відхилення", ColumnKind::Amount),
            ],
            rows,
            totals: cells(Value::Null, plan, fact, deviation),
            notices: Vec::new(),
        })
    }
}

/// `sample.plan.set`: the plan of a cost object for a month.
pub struct PlanSet;

impl CommandMethod for PlanSet {
    fn call(&self, host: &mut dyn Host, p: Value) -> Result<Value, SdkError> {
        let p: PlanOfMonth = params(&p)?;
        let month = month_of(p.month)?;
        let mut dimensions = Map::new();
        dimensions.insert("org".to_string(), json!(p.org));
        dimensions.insert("costObject".to_string(), json!(p.cost_object));
        let mut resources = Map::new();
        resources.insert("amount".to_string(), json!(p.amount));
        host.command(CommandCall::RegisterWrite(RegisterWrite {
            register: crate::code(PLAN),
            date: Some(month),
            dimensions,
            resources,
        }))?;
        Ok(json!({
            "org": p.org,
            "costObject": p.cost_object,
            "month": month,
            "amount": p.amount,
        }))
    }
}
