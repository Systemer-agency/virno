//! `analytics.rule.list {org, date?}` returns an organization's analytics rules in force on a date
//! (today by default), one per type.

use chrono::NaiveDate;
use kernel::Id;
use schemars::JsonSchema;
use serde::Serialize;

use crate::accounting::analytics::ceiling::{CeilingAccount, ceiling_accounts};
use crate::error::Result;
use crate::kinds::Organization;
use crate::platform::analytics::org_rules::{AnalyticsRule, RuleBody};
use crate::typed::Kind;
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct RuleListInput {
        org: ["required", "uuid"],
        date: "date",
    }
}

/// A rule in force with the name of its type.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RuleView {
    pub analytic_type: String,
    /// The name of the type as shown to the accountant.
    pub name: String,
    /// The date the rule acts from.
    pub valid_from: NaiveDate,
    #[serde(flatten)]
    pub body: RuleBody,
}

/// The rules of an organization on a date.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RuleListOutput {
    #[schemars(with = "String")]
    pub org: Id,
    pub date: NaiveDate,
    pub rules: Vec<RuleView>,
    /// The accounts a type may be used on, with their ceiling and its norm. They are the rows of a
    /// client's rules; an account outside them takes no type.
    pub ceiling: Vec<CeilingAccount>,
}

/// The rules of `org` on `date`, as the API returns them.
pub(crate) fn rules_on(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    date: NaiveDate,
) -> Result<RuleListOutput> {
    ctx.catalog_item_of(Organization::CODE, org)?;
    let mut rules = Vec::new();
    for r in AnalyticsRule::in_force(ctx, org, date)? {
        let code = r.analytic_type.as_str().to_string();
        let name = crate::accounting::analytics::types::type_name(ctx, &code)?;
        rules.push(RuleView {
            analytic_type: code,
            name,
            valid_from: r.from,
            body: r.body,
        });
    }
    Ok(RuleListOutput {
        org: *org,
        date,
        rules,
        ceiling: ceiling_accounts(&ctx.chart()?),
    })
}

pub struct RuleList;

impl Query for RuleList {
    const NAME: &'static str = "analytics.rule.list";
    /// Read like the accounting policy.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Правила аналітики організації на дату";
    const DETAILS: &'static str = "Правило кожного виду, чинне на дату (без дати — робоча дата): чи ввімкнено вид, з якої дати, на яких рахунках він обов'язковий, дозволений чи заборонений, звідки типове значення.";
    type Speed = crate::usecase::Fast;
    type Input = RuleListInput;
    type Output = RuleListOutput;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<RuleListOutput>()
    }

    fn execute(
        &self,
        input: RuleListInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<RuleListOutput> {
        let date = input.date.map_or_else(|| ctx.today(), |d| d.into_inner());
        rules_on(ctx, &input.org, date)
    }
}
