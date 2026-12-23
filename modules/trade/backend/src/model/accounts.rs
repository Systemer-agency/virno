//! Accounts used by trade postings.
//!
//! Defaults follow the chart of accounts of Наказ 291 and its Інструкція for a trading company:
//! customer returns reduce the revenue on 704, the unconfirmed VAT is kept on 643 / 644, and the
//! difference of a return price goes to 719 / 949. An organization can override any of them on the
//! policy form, section `trade_accounts`:
//!
//! ```json
//! {"trade_accounts": {"salesReturns": "704"}}
//! ```
//!
//! The accounts of goods and services (281, 902, 702, 703) do not belong to trade: they are in the
//! core section `item_accounts` (`engine::stock::goods_accounts`), shared by every goods document
//! (trade, inventory, production, fuel). The settlement accounts (361/362, 631/632, 681, 371) are
//! in the `settlement_accounts` section of the core settlements service
//! (`engine::settlements::SettlementAccounts`), shared by trade, cash, assets and the calculator
//! `settlement_split`; [`TradeAccounts::settlements`] carries them.

use engine::app::Policy;
use engine::policy::PolicySection;
use engine::prelude::*;
use engine::settlements::{SettlementAccounts, Side};
use engine::typed::{Account, DocFields, FieldSet, PostingAccount};

/// Policy section holding account overrides.
pub const POLICY_KEY: &str = TradeAccountsOptions::KEY;

/// The section's number in the order on the accounting policy: numbered, not printed (the accounts
/// of the working chart, not accounting methods).
pub const SECTION_NO: u16 = 19;

/// The title of the section on the policy form.
pub const SECTION_LABEL: &str = "Рахунки торгівлі";

/// Deductions from revenue: customer returns (704, the default of the chart).
const SALES_RETURNS: &str = engine::acc::REVENUE_DEDUCTIONS.code();
/// Unconfirmed tax liabilities (643).
const VAT_LIABILITY: &str = engine::acc::TAX_LIABILITIES.code();
/// Unconfirmed tax credit (644).
const VAT_CREDIT: &str = engine::acc::TAX_CREDIT.code();
/// Other operating income (719).
const OTHER_INCOME: &str = engine::acc::OTHER_OPERATING_INCOME_ITEMS.code();
/// Other operating expenses (949).
const OTHER_EXPENSE: &str = engine::acc::OTHER_OPERATING_EXPENSE_ITEMS.code();

/// Accounts of trade postings (all leaf accounts of the chart): the options of
/// [`TradeAccountsOptions`] with the defaults of the chart, the settlement accounts and the stock
/// account of goods of the core.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TradeAccounts {
    /// Deductions from revenue: customer returns.
    pub sales_returns: Account,
    /// Unconfirmed tax liabilities (ПЗ).
    pub vat_liability: Account,
    /// Unconfirmed tax credit (ПК).
    pub vat_credit: Account,
    /// Other operating income (return price above cost).
    pub other_income: Account,
    /// Other operating expenses (return price below cost).
    pub other_expense: Account,
    /// The settlement accounts of the core policy section `settlement_accounts` (not a key of
    /// `trade_accounts`).
    pub settlements: SettlementAccounts,
    /// The goods stock account from the core policy section `item_accounts` (281; not a key of
    /// `trade_accounts`), for a line whose item sets no stock account.
    pub goods_stock: Account,
}

/// The section [`POLICY_KEY`] of the accounting policy: one account per key of [`TradeAccounts`]
/// with the chart's default. These are the accounts of the working chart, not methods: settings of
/// the organization (numbered, not printed). A blank option means the chart's account. `policy.set`
/// checks that the account is in the chart and rejects any other name in the section.
#[derive(DocFields, PolicySection, Debug, Clone, PartialEq)]
#[policy(section = "trade_accounts")]
pub struct TradeAccountsOptions {
    #[field(
        label = "Повернення покупцям (вирахування з доходу)",
        default_value(json!(SALES_RETURNS))
    )]
    #[option(org_setting)]
    pub sales_returns: Option<PostingAccount>,
    #[field(
        label = "Податкові зобов'язання з ПДВ, не підтверджені",
        default_value(json!(VAT_LIABILITY))
    )]
    #[option(org_setting)]
    pub vat_liability: Option<PostingAccount>,
    #[field(
        label = "Податковий кредит з ПДВ, не підтверджений",
        default_value(json!(VAT_CREDIT))
    )]
    #[option(org_setting)]
    pub vat_credit: Option<PostingAccount>,
    #[field(
        label = "Інші операційні доходи (повернення дорожче собівартості)",
        default_value(json!(OTHER_INCOME))
    )]
    #[option(org_setting)]
    pub other_income: Option<PostingAccount>,
    #[field(
        label = "Інші операційні витрати (повернення дешевше собівартості)",
        default_value(json!(OTHER_EXPENSE))
    )]
    #[option(org_setting)]
    pub other_expense: Option<PostingAccount>,
}

/// Registers the section [`POLICY_KEY`] of the order (19, not printed) and its options (19.1–19.5,
/// not printed): the accounts of the working chart, not methods of accounting.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.policy(Policy::section(
        PolicyOrderSection::new(POLICY_KEY, SECTION_NO, SECTION_LABEL).printed(false),
    ));
    m.policy(Policy::typed::<TradeAccountsOptions>(|_, f| {
        // The clause is the option's position among the fields of the section. Every option is a
        // field; an entry that is not a field gets no number.
        match (1u16..)
            .zip(TradeAccountsOptions::field_metas())
            .find(|(_, x)| x.name == f.name)
        {
            Some((no, _)) => f.clause(no).into(),
            None => f.into(),
        }
    }));
}

/// The account that an option names; if blank, the chart account that the option defaults to.
fn account_or(account: Option<PostingAccount>, default: engine::acc::AnyAccount) -> Account {
    account.map_or_else(|| default.account(), |a| a.0)
}

impl Default for TradeAccounts {
    /// The chart's accounts (for a policy that names none).
    fn default() -> Self {
        TradeAccounts {
            sales_returns: engine::acc::REVENUE_DEDUCTIONS.account(),
            vat_liability: engine::acc::TAX_LIABILITIES.account(),
            vat_credit: engine::acc::TAX_CREDIT.account(),
            other_income: engine::acc::OTHER_OPERATING_INCOME_ITEMS.account(),
            other_expense: engine::acc::OTHER_OPERATING_EXPENSE_ITEMS.account(),
            settlements: SettlementAccounts::default(),
            goods_stock: engine::acc::GOODS_IN_WAREHOUSE.account(),
        }
    }
}

impl TradeAccounts {
    /// Accounts in effect under a policy (the section `trade_accounts` with the defaults of its
    /// options; the settlement accounts from `settlement_accounts`, the stock of goods from
    /// `item_accounts`).
    pub fn from_policy(policy: &AccountingPolicy) -> Result<Self> {
        let o = policy.section::<TradeAccountsOptions>()?;
        Ok(TradeAccounts {
            sales_returns: account_or(o.sales_returns, engine::acc::REVENUE_DEDUCTIONS.any()),
            vat_liability: account_or(o.vat_liability, engine::acc::TAX_LIABILITIES.any()),
            vat_credit: account_or(o.vat_credit, engine::acc::TAX_CREDIT.any()),
            other_income: account_or(
                o.other_income,
                engine::acc::OTHER_OPERATING_INCOME_ITEMS.any(),
            ),
            other_expense: account_or(
                o.other_expense,
                engine::acc::OTHER_OPERATING_EXPENSE_ITEMS.any(),
            ),
            settlements: SettlementAccounts::from_policy(policy)?,
            goods_stock: engine::stock::goods_accounts(policy)?.stock.map_or_else(
                || engine::acc::GOODS_IN_WAREHOUSE.account(),
                engine::stock::StockAccount::into_account,
            ),
        })
    }

    /// Accounts in effect for an organization on a date.
    pub fn for_org(ctx: &ReadCtx<'_>, org: &Id, date: Date) -> Result<Self> {
        Self::from_policy(&ctx.policy(org, date)?)
    }

    /// Receivables account of a customer contract.
    pub fn customer_account(&self, foreign: bool) -> &str {
        self.settlements.customer_account(foreign)
    }

    /// Payables account of a supplier contract.
    pub fn supplier_account(&self, foreign: bool) -> &str {
        self.settlements.supplier_account(foreign)
    }

    /// Advances received from customers (681).
    pub fn advances_received(&self) -> &str {
        self.settlements.advance(Side::Customer)
    }

    /// Advances issued to suppliers (371).
    pub fn advances_issued(&self) -> &str {
        self.settlements.advance(Side::Supplier)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A policy whose section `section` holds `value`.
    fn policy_with(section: &str, value: Value) -> AccountingPolicy {
        let mut p = AccountingPolicy::default();
        p.merge_json(section, value);
        p
    }

    /// An object of accounts built from `pairs`.
    fn accounts(pairs: &[(&str, &str)]) -> Value {
        Value::Object(
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), Value::from(*v)))
                .collect(),
        )
    }

    /// Every key [`TradeAccounts`] reads is an option of the form, and nothing else is declared.
    #[test]
    fn every_account_read_is_an_option() {
        let read = [
            "salesReturns",
            "vatLiability",
            "vatCredit",
            "otherIncome",
            "otherExpense",
        ];
        let declared: Vec<String> = TradeAccountsOptions::options()
            .into_iter()
            .map(|(f, _)| f.name)
            .collect();
        assert_eq!(declared, read);
        for name in read {
            let policy = policy_with(POLICY_KEY, accounts(&[(name, "7")]));
            assert!(TradeAccounts::from_policy(&policy).is_ok(), "{name}");
        }
    }

    #[test]
    fn defaults_follow_methodology() {
        let a = TradeAccounts::default();
        assert_eq!(a.sales_returns, "704");
        assert_eq!(a.customer_account(false), "361");
        assert_eq!(a.customer_account(true), "362");
        assert_eq!(a.supplier_account(false), "631");
        assert_eq!(a.supplier_account(true), "632");
        assert_eq!(a.advances_received(), "681");
        assert_eq!(a.advances_issued(), "371");
    }

    #[test]
    fn policy_overrides_are_merged_with_defaults() {
        let policy = policy_with(
            POLICY_KEY,
            accounts(&[("salesReturns", "7041"), ("vatCredit", "6441")]),
        );
        let a = TradeAccounts::from_policy(&policy).unwrap();
        assert_eq!(a.sales_returns, "7041");
        assert_eq!(a.vat_credit, "6441");
        assert_eq!(a.vat_liability, "643");
        assert_eq!(
            TradeAccounts::from_policy(&AccountingPolicy::default()).unwrap(),
            TradeAccounts::default()
        );
    }

    /// A malformed section is an error of its reader that names the section. The keys of another
    /// section (the goods accounts, the settlement accounts) are not read here (`policy.set`
    /// rejects them in `trade_accounts`), and the settlement accounts come from their own section.
    #[test]
    fn malformed_overrides_are_errors_and_other_sections_are_their_own() {
        let policy = policy_with(POLICY_KEY, Value::from("702"));
        let err = TradeAccounts::from_policy(&policy).unwrap_err();
        assert!(err.to_string().contains(POLICY_KEY), "{err}");
        let policy = policy_with(POLICY_KEY, accounts(&[("customers", "3611")]));
        assert_eq!(
            TradeAccounts::from_policy(&policy)
                .unwrap()
                .customer_account(false),
            "361"
        );
        let policy = policy_with(
            engine::settlements::accounts::POLICY_KEY,
            accounts(&[("customers", "3611")]),
        );
        assert_eq!(
            TradeAccounts::from_policy(&policy)
                .unwrap()
                .customer_account(false),
            "3611"
        );
    }
}
