//! The settlement accounts: debts on 361/362 (customers) and 631/632 (suppliers), chosen by whether
//! the counterparty is domestic or foreign ([`foreign_accounts`]), and advances on 681 (received)
//! and 371 (issued), per Інструкція до Плану рахунків (наказ № 291), рах. 36, 63, субрах. 371, 681.
//!
//! An organization may name other leaf accounts in its accounting policy, section [`POLICY_KEY`]
//! (`settlement_accounts`):
//!
//! ```json
//! {"settlement_accounts": {"customers": "361", "customersForeign": "362", "advancesReceived": "681",
//!                         "suppliers": "631", "suppliersForeign": "632", "advancesIssued": "371"}}
//! ```
//!
//! Everything that posts or measures settlements reads them here: the documents of trade, cash and
//! assets, the calculator `settlement_split`, the exchange differences of settlements, the rule
//! `engine.settlements_match_ledger` and the register side of a manual entry.

use std::collections::BTreeSet;

use kernel::{Date, Id};
use serde::Deserialize;

use super::Side;
use crate::accounting::catalogs::CounterpartyKind;
use crate::accounting::policy::{AccountingPolicy, PolicyReadExt};
use crate::error::Result;
use crate::policy::PolicySection;
use crate::typed::{DocFields, PostingAccount};

/// The policy section of the settlement accounts.
pub const POLICY_KEY: &str = SettlementAccountsOptions::KEY;

/// The options of [`POLICY_KEY`]: one account for each key of [`SettlementAccounts`], with the
/// chart's default. They are accounts of the working chart, not methods, so they are settings of
/// the organization (numbered, not printed). A blank option means the account of the chart.
#[derive(DocFields, crate::policy::PolicySection, Debug, Clone, PartialEq)]
#[policy(section = "settlement_accounts")]
pub struct SettlementAccountsOptions {
    #[field(
        label = "Розрахунки з вітчизняними покупцями",
        default_value(serde_json::json!("361"))
    )]
    #[option(org_setting)]
    pub customers: Option<PostingAccount>,
    #[field(
        label = "Розрахунки з іноземними покупцями",
        default_value(serde_json::json!("362")),
        hint = "Нерезиденти — за договором і в гривні, і в іноземній валюті"
    )]
    #[option(org_setting)]
    pub customers_foreign: Option<PostingAccount>,
    #[field(label = "Аванси одержані", default_value(serde_json::json!("681")))]
    #[option(org_setting)]
    pub advances_received: Option<PostingAccount>,
    #[field(
        label = "Розрахунки з вітчизняними постачальниками",
        default_value(serde_json::json!("631"))
    )]
    #[option(org_setting)]
    pub suppliers: Option<PostingAccount>,
    #[field(
        label = "Розрахунки з іноземними постачальниками",
        default_value(serde_json::json!("632")),
        hint = "Нерезиденти — за договором і в гривні, і в іноземній валюті"
    )]
    #[option(org_setting)]
    pub suppliers_foreign: Option<PostingAccount>,
    #[field(label = "Аванси видані", default_value(serde_json::json!("371")))]
    #[option(org_setting)]
    pub advances_issued: Option<PostingAccount>,
}

/// The number of the section in the order on the accounting policy: numbered, not printed (these
/// are accounts of the working chart, not methods of accounting).
pub const SECTION_NO: u16 = 18;

/// The title of the section on the policy form.
pub const SECTION_LABEL: &str = "Рахунки розрахунків з контрагентами";

/// Registers the section [`POLICY_KEY`] and its options (on the policy form as clauses 18.1–18.6,
/// not printed): one account for each key of [`SettlementAccounts`], with the chart's default.
/// `policy.set` checks that the account is in the chart and rejects any other name in the section;
/// the values are read here.
pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    use crate::platform::policy::PolicyOrderSection;
    app.policy(crate::app::Policy::section(
        PolicyOrderSection::new(POLICY_KEY, SECTION_NO, SECTION_LABEL).printed(false),
    ));
    app.policy(crate::app::Policy::typed_numbered::<
        SettlementAccountsOptions,
    >());
}

/// Whether a counterparty is a nonresident ([`CounterpartyKind::nonresident`]). Returns `false` for
/// an item that does not exist (the document reports a broken reference, not this function) or that
/// belongs to another catalog; an unknown stored kind is an error naming the card.
pub fn is_nonresident(ctx: &dyn crate::posting::BoundedReads, counterparty: &Id) -> Result<bool> {
    match ctx.catalog_item_opt(counterparty)? {
        Some(c) => CounterpartyKind::nonresident(&c),
        None => Ok(false),
    }
}

/// The rule of the settlement sub-account: a counterparty's debts go to the sub-accounts of foreign
/// parties 362 / 632 if and only if the counterparty is a nonresident, whatever the currency of the
/// contract.
///
/// Інструкція № 291 divides the sub-accounts by the counterparty, not by the currency: 361 / 631
/// are розрахунки «з вітчизняними» покупцями (постачальниками), 362 / 632 «з іноземними»; where the
/// currency is the criterion, the Instruction says so (302, 312 «в іноземній валюті»). So a
/// nonresident under a hryvnia contract is on 362 / 632 (закрито нормою 14.11.2026), and a resident
/// under a contract in a currency is on 361 / 631 («критерієм розмежування 631/632 є саме
/// вітчизняний чи іноземний постачальник, а не гривня чи іноземна валюта договору»). The currency
/// of the contract decides only the currency accounting, that is, the amount in the currency and
/// the exchange differences. Settlements in a currency on the accounts of classes 3 and 6 are kept
/// in hryvnias and at the same time in the currency (Інструкція № 291, вступ до класу 3), so 361,
/// 362, 631 and 632 are all currency accounts of the chart, and a currency debt on any of them is a
/// monetary item revalued at the balance date (НП(С)БО 21 п. 7 «а», 8). A database made while a
/// resident under a currency contract went to 362 / 632 (a provisional decision) still has that
/// tail, and `engine.settlements_party_account` reports it.
///
/// Lenient: a missing item counts as a resident (the document reports a broken reference).
pub fn foreign_accounts(ctx: &dyn crate::posting::BoundedReads, counterparty: &Id) -> Result<bool> {
    is_nonresident(ctx, counterparty)
}

/// The settlement accounts of an organization (defaults of the chart merged with the policy
/// section [`POLICY_KEY`]).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct SettlementAccounts {
    /// Domestic customers (361).
    pub customers: String,
    /// Foreign customers, that is, nonresidents (362, [`foreign_accounts`]).
    pub customers_foreign: String,
    /// Advances received from customers (681).
    pub advances_received: String,
    /// Domestic suppliers (631).
    pub suppliers: String,
    /// Foreign suppliers, that is, nonresidents (632, [`foreign_accounts`]).
    pub suppliers_foreign: String,
    /// Advances issued to suppliers (371).
    pub advances_issued: String,
}

impl Default for SettlementAccounts {
    fn default() -> Self {
        SettlementAccounts {
            customers: Side::Customer.debt_account(false).into(),
            customers_foreign: Side::Customer.debt_account(true).into(),
            advances_received: Side::Customer.advance_account().into(),
            suppliers: Side::Supplier.debt_account(false).into(),
            suppliers_foreign: Side::Supplier.debt_account(true).into(),
            advances_issued: Side::Supplier.advance_account().into(),
        }
    }
}

impl SettlementAccounts {
    /// The accounts in effect under a policy. A malformed section is a business error (1006)
    /// naming the key, so a document is not posted to accounts nobody chose.
    pub fn from_policy(policy: &AccountingPolicy) -> Result<Self> {
        let o = policy.section::<SettlementAccountsOptions>()?;
        let d = Self::default();
        let or = |a: Option<PostingAccount>, default: String| {
            // saturate: a side with no account in the policy takes the account of the chart
            a.map_or(default, |a| a.code().to_string())
        };
        Ok(SettlementAccounts {
            customers: or(o.customers, d.customers),
            customers_foreign: or(o.customers_foreign, d.customers_foreign),
            advances_received: or(o.advances_received, d.advances_received),
            suppliers: or(o.suppliers, d.suppliers),
            suppliers_foreign: or(o.suppliers_foreign, d.suppliers_foreign),
            advances_issued: or(o.advances_issued, d.advances_issued),
        })
    }

    /// The accounts in effect for an organization on a date.
    pub fn for_org(ctx: &dyn crate::posting::BoundedReads, org: &Id, date: Date) -> Result<Self> {
        Self::from_policy(&ctx.policy(org, date)?)
    }

    /// The debt account of a side for a domestic or a foreign party (`foreign` —
    /// [`foreign_accounts`]: the counterparty, not the contract currency).
    pub fn debt(&self, side: Side, foreign: bool) -> &str {
        match (side, foreign) {
            (Side::Customer, false) => &self.customers,
            (Side::Customer, true) => &self.customers_foreign,
            (Side::Supplier, false) => &self.suppliers,
            (Side::Supplier, true) => &self.suppliers_foreign,
        }
    }

    /// The advance account of a side.
    pub fn advance(&self, side: Side) -> &str {
        match side {
            Side::Customer => &self.advances_received,
            Side::Supplier => &self.advances_issued,
        }
    }

    /// Receivables account of a customer contract (for `foreign`, see [`foreign_accounts`]).
    pub fn customer_account(&self, foreign: bool) -> &str {
        self.debt(Side::Customer, foreign)
    }

    /// Payables account of a supplier contract (for `foreign`, see [`foreign_accounts`]).
    pub fn supplier_account(&self, foreign: bool) -> &str {
        self.debt(Side::Supplier, foreign)
    }

    /// The accounts the policy names for each side, as given (`(customers, suppliers)`: the
    /// non-empty values of the section, without the defaults). The register rules and the register
    /// side of a manual entry measure these accounts in addition to the defaults. A malformed
    /// section is an error, as in [`from_policy`](Self::from_policy).
    pub fn policy_overrides(policy: &AccountingPolicy) -> Result<(Vec<String>, Vec<String>)> {
        let a = Self::from_policy(policy)?;
        let d = Self::default();
        let differ = |pairs: [(&String, &String); 3]| -> Vec<String> {
            pairs
                .into_iter()
                .filter(|(x, y)| x != y)
                .map(|(x, _)| x.clone())
                .collect()
        };
        Ok((
            differ([
                (&a.customers, &d.customers),
                (&a.customers_foreign, &d.customers_foreign),
                (&a.advances_received, &d.advances_received),
            ]),
            differ([
                (&a.suppliers, &d.suppliers),
                (&a.suppliers_foreign, &d.suppliers_foreign),
                (&a.advances_issued, &d.advances_issued),
            ]),
        ))
    }
}

/// Accounts of one side of settlements under a contract, as the calculator `settlement_split`
/// and the exchange differences of settlements measure them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideAccounts {
    /// Debt account the corrections are booked to (361/362, 631/632).
    pub debt: String,
    /// Advance account (681 / 371).
    pub advance: String,
    /// All debt accounts measured for the contract (the defaults and the policy).
    pub debt_accounts: BTreeSet<String>,
    /// All advance accounts measured for the contract.
    pub advance_accounts: BTreeSet<String>,
}

impl SideAccounts {
    /// Returns the accounts of `side` for a domestic (`foreign = false`) or a foreign party
    /// ([`foreign_accounts`]), under the organization's accounting policy on `date`. A policy value
    /// that is not a leaf account of the chart is ignored (the default is measured instead).
    pub fn resolve(
        ctx: &dyn crate::posting::BoundedReads,
        org: &Id,
        date: Date,
        side: Side,
        foreign: bool,
    ) -> Result<SideAccounts> {
        let chart = ctx.chart()?;
        let accounts = SettlementAccounts::from_policy(&ctx.policy(org, date)?)?;
        // A value that is not a leaf account of the chart is not measured (the default is).
        let pick = |code: &str, default: &str| -> String {
            if chart.is_leaf(code) {
                code.to_string()
            } else {
                default.to_string()
            }
        };
        let (debt_local, debt_foreign, advance) = (
            pick(accounts.debt(side, false), side.debt_account(false)),
            pick(accounts.debt(side, true), side.debt_account(true)),
            pick(accounts.advance(side), side.advance_account()),
        );
        let debt_accounts: BTreeSet<String> = [
            side.debt_account(false).to_string(),
            side.debt_account(true).to_string(),
            debt_local.clone(),
            debt_foreign.clone(),
        ]
        .into_iter()
        .collect();
        let advance_accounts: BTreeSet<String> =
            [side.advance_account().to_string(), advance.clone()]
                .into_iter()
                .collect();
        Ok(SideAccounts {
            debt: if foreign { debt_foreign } else { debt_local },
            advance,
            debt_accounts,
            advance_accounts,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn defaults_follow_the_chart() {
        let a = SettlementAccounts::default();
        assert_eq!(a.customer_account(false), "361");
        assert_eq!(a.customer_account(true), "362");
        assert_eq!(a.supplier_account(false), "631");
        assert_eq!(a.supplier_account(true), "632");
        assert_eq!(a.advance(Side::Customer), "681");
        assert_eq!(a.advance(Side::Supplier), "371");
    }

    #[test]
    fn policy_section_is_merged_with_defaults() {
        let policy: AccountingPolicy =
            serde_json::from_value(json!({"settlement_accounts": {"customers": "3611"}})).unwrap();
        let a = SettlementAccounts::from_policy(&policy).unwrap();
        assert_eq!(a.customers, "3611");
        assert_eq!(a.suppliers, "631");
        assert_eq!(
            SettlementAccounts::policy_overrides(&policy).unwrap(),
            (vec!["3611".to_string()], vec![])
        );
        // A key the section does not know and a value of another kind are refused by `policy.set`
        // (`unknown_keys`, the metadata of the options).
        assert_eq!(
            SettlementAccounts::policy_overrides(&AccountingPolicy::default()).unwrap(),
            (vec![], vec![])
        );
    }
}
