//! An organization's analytics rules: the records of the dated register `analytics_rules`
//! ([`super::registers::ANALYTICS_RULES`]). The key is (the organization, the type code in `d1`),
//! the value is the JSON of [`RuleBody`], and the period is the date the rule applies from. Dates
//! work as in the accounting policy: the period lock rejects a record in a closed period.
//!
//! A rule does not set the role of a value on a side. The account ceiling
//! (`crate::accounting::analytics::ceiling`) and the type decide it: a type that may be a cost
//! object, on an account with the `CostObject` ceiling, is the cost object of the side; every other
//! allowed value is a dimension. The rules only narrow the ceiling, never widen it
//! (`analytics.rule.set` rejects a rule outside it).

use chrono::NaiveDate;
use kernel::Id;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::AnalyticTypeCode;

/// Whether a type goes on the sides of the accounts matching a mask. `rpc.discover` gets the codes
/// and the accountant's wording together ([`crate::labelled_codes!`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, crate::CodeEnum)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Presence {
    /// The value is required (in a document or card with an analytics block; a document without
    /// one, such as the payroll accrual, rightly gives the pool).
    #[value(code = "REQUIRED", label = "обов'язковий")]
    Required,
    /// The value may be given.
    #[value(code = "ALLOWED", label = "дозволений")]
    Allowed,
    /// The value is not given on these accounts.
    #[value(code = "FORBIDDEN", label = "заборонений")]
    Forbidden,
}

crate::labelled_codes!(Presence, "Presence");

impl Presence {
    /// Whether a value of the type may be on the side.
    pub fn allows(self) -> bool {
        match self {
            Presence::Required | Presence::Allowed => true,
            Presence::Forbidden => false,
        }
    }
}

/// Where the type goes: the accounts of the mask (the account and its sub-accounts) with the
/// presence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AccountRule {
    /// An account of the chart: «23», «70» (and its sub-accounts), «903».
    pub mask: String,
    pub presence: Presence,
}

/// Where a document takes the value of the type when the accountant leaves it empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DefaultSource {
    /// No default value.
    None,
    /// The value given by the rule itself.
    Value {
        #[schemars(with = "String")]
        value: Id,
    },
    /// A field of the document a module contributed as a default (`AnalyticsDefaults`): the
    /// contract, the counterparty of the document.
    Field { field: String },
}

/// The value of an `analytics_rules` record (the type code is its dimension `d1`, the date is its
/// period).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuleBody {
    /// The type is on in the organization from the date.
    pub enabled: bool,
    /// Where the type goes on a side; the most specific mask matching an account wins. An account
    /// no mask covers does not take the type.
    #[serde(default)]
    pub accounts: Vec<AccountRule>,
    /// Where a document takes the value when the accountant leaves it empty.
    #[serde(default = "no_default")]
    pub default: DefaultSource,
    /// The type is derived from the cost object of the side (`analytics_derived` at the date of
    /// the entry).
    #[serde(default)]
    pub derived_from_cost_object: bool,
    /// The type is derived from the subconto `kind` of the account (a contract → a project, a
    /// warehouse → a shop): read, never stored (the ceiling `DerivedOnly`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub derived_from_subconto: Option<String>,
}

fn no_default() -> DefaultSource {
    DefaultSource::None
}

impl RuleBody {
    /// The type's presence on `account` of `chart` by the most specific mask covering it, or `None`
    /// if no mask covers it (the type is not taken there).
    pub fn presence(
        &self,
        chart: &crate::platform::ledger::accounts::Chart,
        account: &str,
    ) -> Option<Presence> {
        self.accounts
            .iter()
            .filter(|r| chart.is_under(account, &r.mask))
            .max_by_key(|r| r.mask.len())
            .map(|r| r.presence)
    }
}

/// A rule of an organization in force: its type, the date it acts from and its body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalyticsRule {
    pub org: Id,
    pub from: NaiveDate,
    pub analytic_type: AnalyticTypeCode,
    pub body: RuleBody,
}

impl AnalyticsRule {
    /// The rules of `org` in force on `date`, one per type (each type's latest record up to that
    /// date), ordered by type code.
    pub fn in_force(
        ctx: &dyn crate::posting::BoundedReads,
        org: &Id,
        date: NaiveDate,
    ) -> crate::error::Result<Vec<AnalyticsRule>> {
        let mut latest: std::collections::BTreeMap<
            String,
            crate::platform::ledger::info::InfoRecord,
        > = std::collections::BTreeMap::new();
        for rec in ctx.info_history(super::registers::ANALYTICS_RULES, Some(org), &[])? {
            if rec.period > date {
                continue;
            }
            let Some(code) = rec.dims[0].clone() else {
                continue;
            };
            // The history is ordered by period: a later record of the type replaces the earlier
            // one.
            latest.insert(code, rec);
        }
        let mut out = Vec::with_capacity(latest.len());
        for (code, rec) in latest {
            let analytic_type =
                AnalyticTypeCode::parse(&code).map_err(crate::error::Error::internal)?;
            let body: RuleBody = serde_json::from_value(rec.value).map_err(|e| {
                crate::error::Error::internal(format!("правило аналітики «{code}»: {e}"))
            })?;
            out.push(AnalyticsRule {
                org: *org,
                from: rec.period,
                analytic_type,
                body,
            });
        }
        Ok(out)
    }
}

/// The most analytic types an organization may have on at a date (the cardinality of the
/// sets and the width of a document).
pub const MAX_ENABLED_TYPES: usize = 8;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_most_specific_mask_wins() {
        let chart = crate::platform::ledger::accounts::Chart::from_accounts(
            crate::accounting::chart::chart_291(),
        );
        let body: RuleBody = serde_json::from_value(serde_json::json!({
            "enabled": true,
            "accounts": [
                {"mask": "70", "presence": "ALLOWED"},
                {"mask": "703", "presence": "REQUIRED"},
                {"mask": "92", "presence": "FORBIDDEN"}
            ]
        }))
        .unwrap();
        assert_eq!(body.presence(&chart, "703"), Some(Presence::Required));
        assert_eq!(body.presence(&chart, "701"), Some(Presence::Allowed));
        assert_eq!(body.presence(&chart, "92"), Some(Presence::Forbidden));
        assert_eq!(body.presence(&chart, "23"), None);
        assert_eq!(body.default, DefaultSource::None);
    }
}
