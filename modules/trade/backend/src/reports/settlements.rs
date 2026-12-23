//! «Стан розрахунків з контрагентами» (`trade.settlements`) with aging of debts.

use std::collections::BTreeMap;

use engine::prelude::*;
use engine::report::ColumnKey;
use engine::report::{Params, params_object};
use engine::typed::{ColumnValue, Ref, ReportRow, ReportRowValues, ReportTotals};

use super::RECONCILIATION_ACT;
use crate::documents::common::Side;
use crate::domain::aging::{Bucket, bucket, buckets};
use crate::model::settings::AGING_INTERVALS_DAYS;
use crate::queries::settlement_debts::{contract_debts, overdue_over};

/// Report code.
pub const SETTLEMENTS: &str = "trade.settlements";

/// The parameter «Лише договори з простроченням понад перший інтервал»: keeps only the contracts
/// with a debt overdue beyond the first interval of `trade.aging_intervals_days`, the debts that
/// the signals «Прострочена заборгованість покупців / постачальникам» count.
pub const OVERDUE_BEYOND_FIRST: &str = "overdueBeyondFirst";

pub struct SettlementsReport;

/// The fixed columns of a row: a side, a counterparty or a contract and its debt and advances;
/// the aging columns follow ([`bucket_columns`]).
#[derive(ReportRow, Debug, Default, Clone)]
struct SettlementsRow {
    #[column(label = "Контрагент / договір")]
    name: String,
    #[column(label = "Заборгованість")]
    debt: Option<Amount>,
    #[column(label = "Аванси")]
    advance: Option<Amount>,
}

/// The totals of the fixed columns (zeros kept).
#[derive(ReportTotals, Debug, Default, Clone)]
#[totals(of = SettlementsRow)]
struct SettlementsTotals {
    debt: Option<Amount>,
    advance: Option<Amount>,
}

/// The aging columns: one per bucket ([`buckets`] of the setting `trade.aging_intervals_days`),
/// the key and the label of the bucket.
fn bucket_columns(buckets: &[Bucket]) -> impl Iterator<Item = (ColumnKey<Amount>, &str)> {
    buckets
        .iter()
        .map(|b| (ColumnKey::dynamic(b.key.clone()), b.label.as_str()))
}

/// A turnover cell: a zero is blank.
fn flow(a: Amount) -> Option<Amount> {
    (!a.is_zero()).then_some(a)
}

#[derive(Default)]
struct Totals {
    debt: Amount,
    advance: Amount,
    buckets: BTreeMap<String, Amount>,
}

impl Totals {
    fn add(&mut self, other: &Totals) {
        self.debt += other.debt;
        self.advance += other.advance;
        for (k, v) in &other.buckets {
            *self.buckets.entry(k.clone()).or_insert(Amount::ZERO) += *v;
        }
    }

    /// A totals row named `name` at level `level` (zeros blank).
    fn row(&self, level: u32, name: String) -> ReportRow {
        let mut row = ReportRow::of(
            level,
            &SettlementsRow {
                name,
                debt: flow(self.debt),
                advance: flow(self.advance),
            },
        );
        for (k, v) in &self.buckets {
            row = row.put(&ColumnKey::<Amount>::dynamic(k.clone()), v);
        }
        row
    }

    /// The report totals: every column, zeros kept (a bucket with no debt shows zero).
    fn put(&self, buckets: &[Bucket], result: &mut ReportResult) {
        result.set_totals(&SettlementsTotals {
            debt: Some(self.debt),
            advance: Some(self.advance),
        });
        for (col, _) in bucket_columns(buckets) {
            // A bucket the debt has no portion in: zero
            // saturate: a bucket the debt has no portion in: zero (the comment above).
            let v = self.buckets.get(col.key()).copied().unwrap_or(Amount::ZERO);
            result.totals.insert(col.key().to_string(), v.cell());
        }
    }
}

fn act_drill(org: &Id, on: Date, cp: &str, contract: Option<&str>) -> Drill {
    let from = kernel::dates::first_day_of_year(on);
    let mut params = json!({"org": org, "from": from, "to": on, "counterparty": cp});
    if let Some(c) = contract {
        params["contract"] = json!(c);
    }
    Drill::report(RECONCILIATION_ACT, params)
}

impl Report for SettlementsReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(SETTLEMENTS, "Стан розрахунків з контрагентами")
            .keywords(&[
                "борг контрагента",
                "дебіторська заборгованість",
                "кредиторська заборгованість",
                "винні",
            ])
            .params(vec![
                FieldMeta::reference("org", "Організація", "organization").required(),
                FieldMeta::date("date", "На дату").required(),
                FieldMeta::enumeration(
                    "side",
                    "Розрахунки",
                    &[
                        ("CUSTOMER", "З покупцями"),
                        ("SUPPLIER", "З постачальниками"),
                    ],
                ),
                FieldMeta::reference("counterparty", "Контрагент", "counterparty"),
                FieldMeta::boolean(
                    OVERDUE_BEYOND_FIRST,
                    "Лише договори з простроченням понад перший інтервал",
                ),
            ])
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = params_object(params)?;
        let org = Params(&p).org()?;
        let on = p.get_date("date")?.unwrap_or_else(|| ctx.today());
        let side_filter = match p.opt_text_of("side", "Розрахунки")? {
            None => None,
            Some(s) => Some(
                Side::parse(&s).ok_or_else(|| Error::field("side", "Невідомий вид розрахунків"))?,
            ),
        };
        let overdue_only = p.flag_of(
            OVERDUE_BEYOND_FIRST,
            "Лише договори з простроченням понад перший інтервал",
        )?;
        let names = ctx.names();
        let intervals = AGING_INTERVALS_DAYS.get(ctx)?;
        let aging = buckets(&intervals);
        // The first interval is the threshold of the filter and of the overdue debt signals.
        // saturate: with no intervals chosen, the threshold is zero days
        let first = intervals.first().map_or(0, |d| d.get());
        let mut columns = SettlementsRow::columns();
        columns.extend(bucket_columns(&aging).map(|(col, label)| col.column(label)));
        let subtitle = if overdue_only {
            format!(
                "на {}; лише прострочене понад {}",
                kernel::format_date_ua(on),
                kernel::words::counted(first, ["день", "дні", "днів"])
            )
        } else {
            format!("на {}", kernel::format_date_ua(on))
        };
        let mut result = ReportResult::new("Стан розрахунків з контрагентами", subtitle, columns);

        // Side → counterparty → [(contract, totals)].
        type Contracts = Vec<(Option<String>, Totals)>;
        let mut tree: BTreeMap<String, BTreeMap<String, Contracts>> = BTreeMap::new();
        for d in contract_debts(
            ctx,
            &org,
            on,
            side_filter,
            p.get_id("counterparty")?.map(Ref::new),
        )? {
            // The filter of the signals: the contracts with a debt overdue beyond the first
            // interval.
            if overdue_only && overdue_over(&d, on, first).next().is_none() {
                continue;
            }
            let mut t = Totals {
                debt: d.debt,
                advance: d.advance,
                ..Totals::default()
            };
            for portion in &d.portions {
                *t.buckets
                    .entry(bucket(&aging, on, portion.due).to_string())
                    .or_insert(Amount::ZERO) += portion.amount;
            }
            tree.entry(d.side.code().to_string())
                .or_default()
                // saturate: a debt without a counterparty groups under the blank key
                .entry(d.counterparty.map(|c| c.to_string()).unwrap_or_default())
                .or_default()
                .push((d.contract.map(|c| c.to_string()), t));
        }

        let f = SettlementsRow::F;
        // Every column of a contract row drills down into the reconciliation act.
        let drilled: Vec<&str> = [f.name.name(), f.debt.name(), f.advance.name()]
            .into_iter()
            .chain(aging.iter().map(|b| b.key.as_str()))
            .collect();
        let mut grand: BTreeMap<String, Totals> = BTreeMap::new();
        for side in ["CUSTOMER", "SUPPLIER"] {
            let Some(cps) = tree.get(side) else {
                continue;
            };
            let side_label = if side == "CUSTOMER" {
                "Розрахунки з покупцями"
            } else {
                "Розрахунки з постачальниками"
            };
            let mut side_total = Totals::default();
            let mut cp_rows: Vec<(String, ReportRow)> = Vec::new();
            for (cp, contracts) in cps {
                let mut cp_total = Totals::default();
                let mut children = Vec::new();
                for (contract, t) in contracts {
                    cp_total.add(t);
                    let drill = act_drill(&org, on, cp, contract.as_deref());
                    let label = match contract {
                        Some(c) => names.get(c),
                        None => "Без договору".to_string(),
                    };
                    let row = t.row(2, label).drill_cells(&drilled, &drill);
                    children.push(row);
                }
                side_total.add(&cp_total);
                let cp_name = names.get(cp);
                let mut row = cp_total
                    .row(1, cp_name.clone())
                    .style(RowStyle::Group)
                    .drill(f.name.name(), act_drill(&org, on, cp, None));
                row.children = children;
                cp_rows.push((cp_name, row));
            }
            cp_rows.sort_by_cached_key(|(name, _)| engine::catalog::uk_sort_key(name));
            let mut row = side_total
                .row(0, side_label.to_string())
                .style(RowStyle::Group);
            row.children = cp_rows.into_iter().map(|(_, r)| r).collect();
            result.rows.push(row);
            grand.insert(side.to_string(), side_total);
        }
        // saturate: a side with no debts has an empty total
        let customer = grand.remove("CUSTOMER").unwrap_or_default();
        // saturate: a side with no debts has an empty total
        let supplier = grand.remove("SUPPLIER").unwrap_or_default();
        match side_filter {
            Some(Side::Customer) => customer.put(&aging, &mut result),
            Some(Side::Supplier) => supplier.put(&aging, &mut result),
            None => {}
        }
        result.totals.put("receivable", customer.debt);
        result.totals.put("advancesReceived", customer.advance);
        result.totals.put("payable", supplier.debt);
        result.totals.put("advancesIssued", supplier.advance);
        Ok(result)
    }
}
