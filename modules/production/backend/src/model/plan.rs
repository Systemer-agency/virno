//! The planned (normative) unit cost of products, semi-finished products and services by cost
//! articles. The output is valued at it during the month and corrected to the actual cost at its
//! end (НП(С)БО 9 п. 21; МР 2 п. 2.20).
//!
//! The periodic register `production.planned_cost` keeps one record per item and effective date
//! (dimension: the item); its value is the whole calculation `{articles: [{article, amount}]}`. A
//! later setting replaces the item's whole calculation, so an article left out of it no longer
//! applies.

use engine::kinds::{ExpenseItem, Item};
use engine::prelude::*;
use engine::typed::Ref;
use serde::Serialize;

use crate::registers::PLANNED_COST;

/// One article of a planned calculation: amount per one unit of the item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanLine {
    pub article: Ref<ExpenseItem>,
    pub amount: Price,
}

/// The value of a record of `production.planned_cost`: the articles of the calculation.
#[derive(Debug, Clone, PartialEq, Serialize)]
struct PlanValue<'a> {
    articles: &'a [PlanLine],
}

/// A planned calculation of an item valid from `valid_from`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub item: Ref<Item>,
    pub valid_from: Date,
    pub lines: Vec<PlanLine>,
    /// The `production.planned_cost_setting` that set it.
    pub source: Option<Id>,
}

/// The planned cost of one unit of a product from the planned per-unit amounts of its articles:
/// exactly their sum. It serves both a calculation ([`Plan::unit_cost`]) and the proposal from the
/// specification (`production.plannedCost.calculate` → `total`).
pub fn unit_cost_of(amounts: impl IntoIterator<Item = Price>) -> Price {
    amounts.into_iter().fold(Price::ZERO, |acc, a| {
        Price::new(acc.decimal() + a.decimal())
    })
}

impl Plan {
    /// Planned cost of one unit (Σ articles, [`unit_cost_of`]).
    pub fn unit_cost(&self) -> Price {
        unit_cost_of(self.lines.iter().map(|l| l.amount))
    }

    /// Planned amount of an article per unit (zero when the plan has no such article).
    pub fn article(&self, article: Ref<ExpenseItem>) -> Price {
        self.lines
            .iter()
            .filter(|l| l.article == article)
            .fold(Price::ZERO, |acc, l| {
                Price::new(acc.decimal() + l.amount.decimal())
            })
    }

    /// Planned amounts of a quantity by articles: `P_e = round(qty × plan_e, 2)`,
    /// in the order of the calculation, without zero lines.
    pub fn amounts(&self, qty: Qty) -> Vec<(Ref<ExpenseItem>, Amount)> {
        let mut out: Vec<(Ref<ExpenseItem>, Amount)> = Vec::new();
        for l in &self.lines {
            let a = l.amount * qty;
            if a.is_zero() {
                continue;
            }
            match out.iter_mut().find(|(id, _)| *id == l.article) {
                Some((_, sum)) => *sum += a,
                None => out.push((l.article, a)),
            }
        }
        out
    }

    /// The value stored in the register.
    pub fn to_value(lines: &[PlanLine]) -> Value {
        // saturate: a structure of ids, dates and texts always serializes
        serde_json::to_value(PlanValue { articles: lines }).unwrap_or(Value::Null)
    }

    /// The plan from a stored record. The setting writes every line with its article and amount
    /// ([`Plan::to_value`]), so a line that cannot be read is an error in the record, not a zero
    /// planned cost.
    fn from_record(item: Ref<Item>, rec: engine::info::InfoRecord) -> Result<Plan> {
        let unread = |what: &str| {
            Error::internal(format!(
                "Планова собівартість: {what} рядка запису регістру не читається"
            ))
        };
        let mut lines = Vec::new();
        for a in rec.value["articles"].as_array().into_iter().flatten() {
            let article = match a["article"].as_str().map(Id::parse) {
                Some(Ok(id)) => Ref::new(id),
                Some(Err(_)) | None => return Err(unread("стаття")),
            };
            let amount = match a["amount"].as_str().map(str::parse::<Price>) {
                Some(Ok(p)) => p,
                Some(Err(_)) | None => return Err(unread("сума")),
            };
            lines.push(PlanLine { article, amount });
        }
        Ok(Plan {
            item,
            valid_from: rec.period,
            lines,
            source: rec.recorder,
        })
    }
}

/// The planned calculation of an item valid on a date; `None` if there is no planned cost.
pub fn planned(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    item: Ref<Item>,
    date: Date,
) -> Result<Option<Plan>> {
    Ok(ctx
        .slice_last(PLANNED_COST, Some(org), date, &[&item.to_string()])?
        .map(|rec| Plan::from_record(item, rec))
        .transpose()?
        .filter(|p| !p.lines.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_by_articles_round_each_article() {
        // Worked example 2: «Стіл» 1 200 / 400 / 88 / 100 / 212 per unit, 8 pcs → 9 600 / 3 200 /
        // 704 / 800 / 1 696 = 16 000,00.
        let ids: Vec<Ref<ExpenseItem>> = (0..5).map(|_| Ref::new(Id::new())).collect();
        let prices = ["1200", "400", "88", "100", "212"];
        let plan = Plan {
            item: Ref::new(Id::new()),
            valid_from: "2026-11-01".parse().unwrap(),
            lines: ids
                .iter()
                .zip(prices)
                .map(|(id, p)| PlanLine {
                    article: *id,
                    amount: p.parse().unwrap(),
                })
                .collect(),
            source: None,
        };
        assert_eq!(plan.unit_cost(), "2000".parse().unwrap());
        let a = plan.amounts(Qty::from_int(8));
        let got: Vec<String> = a.iter().map(|(_, x)| x.to_string()).collect();
        assert_eq!(got, ["9600.00", "3200.00", "704.00", "800.00", "1696.00"]);
        // A third of a kopeck is rounded per article: 0,3333 × 1 = 0,33.
        let p = Plan {
            lines: vec![PlanLine {
                article: ids[0],
                amount: "0.3333".parse().unwrap(),
            }],
            ..plan.clone()
        };
        assert_eq!(p.amounts(Qty::from_int(1))[0].1, "0.33".parse().unwrap());
        assert_eq!(plan.article(ids[4]), "212".parse().unwrap());
        assert_eq!(plan.article(Ref::new(Id::new())), Price::ZERO);
    }
}
