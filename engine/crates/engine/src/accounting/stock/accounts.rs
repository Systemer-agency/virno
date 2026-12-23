//! The accounts of an item by its kind: the stock account, the cost of sales and the revenue
//! (Інструкція до Плану рахунків, наказ Мінфіну № 291), and the stock account of an item under the
//! policy of an organization ([`StockAccounts`]).
//!
//! The accounts of goods and services that an organization may name in its accounting policy are
//! the core's [`POLICY_KEY`] section (`item_accounts`), options of the policy form:
//!
//! ```json
//! {"item_accounts": {"goodsStock": "282", "goodsCost": "902", "goodsRevenue": "701", "servicesRevenue": "703"}}
//! ```
//!
//! The core owns them, since the stock accounts of every goods document (trade, inventory,
//! production, fuel) follow them and the core must not read a module's key; the modules read them
//! here.

use serde_json::json;

use crate::app::CoreBuilder;
use crate::platform::policy::PolicyOrderSection;
use crate::policy::PolicySection;
use crate::typed::{Account, DocFields, PostingAccount};

/// Stock account of goods without an item card (the default of Наказ 291 for goods).
pub const DEFAULT_STOCK: &str = crate::acc::GOODS_IN_WAREHOUSE.code();

/// The policy section with the accounts of goods and services.
pub const POLICY_KEY: &str = ItemAccountsOptions::KEY;

/// The number of the section in the accounting policy order: numbered but not printed, as it holds
/// accounts of the working chart, not accounting methods.
pub const SECTION_NO: u16 = 17;

/// The section title on the policy form.
pub const SECTION_LABEL: &str = "Рахунки товарів і послуг";

/// The options of [`POLICY_KEY`]: the accounts of goods and services, defaulting to those of the
/// chart (Інструкція № 291: 281 «Товари на складі», 902 «Собівартість реалізованих товарів», 702
/// «Дохід від реалізації товарів», 703 «Дохід від реалізації робіт і послуг»). They are accounts of
/// the working chart, not accounting methods, so they are settings of the organization (numbered,
/// not printed). A blank option means the account of the chart (its default).
#[derive(DocFields, crate::policy::PolicySection, Debug, Clone, PartialEq)]
#[policy(section = "item_accounts")]
pub struct ItemAccountsOptions {
    #[field(label = "Товари на складі", default_value(json!(DEFAULT_STOCK)))]
    #[option(org_setting)]
    pub goods_stock: Option<PostingAccount>,
    #[field(
        label = "Собівартість реалізованих товарів",
        default_value(json!(GOODS_COST))
    )]
    #[option(org_setting)]
    pub goods_cost: Option<PostingAccount>,
    #[field(
        label = "Дохід від реалізації товарів",
        default_value(json!(GOODS_REVENUE))
    )]
    #[option(org_setting)]
    pub goods_revenue: Option<PostingAccount>,
    #[field(
        label = "Дохід від реалізації послуг",
        default_value(json!(SERVICES_REVENUE))
    )]
    #[option(org_setting)]
    pub services_revenue: Option<PostingAccount>,
}

const GOODS_COST: &str = crate::acc::COST_OF_GOODS_SOLD.code();
const GOODS_REVENUE: &str = crate::acc::REVENUE_GOODS.code();
const SERVICES_REVENUE: &str = crate::acc::REVENUE_SERVICES.code();

/// Registers the section [`POLICY_KEY`] and its options (clauses 17.1–17.4, not printed).
pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.policy(crate::app::Policy::section(
        PolicyOrderSection::new(POLICY_KEY, SECTION_NO, SECTION_LABEL).printed(false),
    ));
    app.policy(crate::app::Policy::typed_numbered::<ItemAccountsOptions>());
}

/// The accounts of an item and their owners: the witnesses [`StockAccount`] and [`IncomeAccount`],
/// with the only functions that make them ([`item_accounts`], [`goods_accounts`],
/// [`StockAccounts::of`]). They are in a separate module, so that neither the rest of this file nor
/// a module can make a stock or an income account any other way: no «typical» `"281"` alongside the
/// core rule.
mod witness {
    use std::fmt;

    use kernel::Id;
    use serde::Serialize;

    use super::{
        DEFAULT_STOCK, GOODS_COST, GOODS_REVENUE, ItemAccountsOptions, SERVICES_REVENUE, account_or,
    };
    use crate::acc;
    use crate::accounting::catalogs::ItemKind;
    use crate::accounting::policy::PostingPolicyExt;
    use crate::catalog::CatalogItem;
    use crate::error::Result;
    use crate::info::AccountingPolicy;
    use crate::platform::typed::Account;
    use crate::posting::{BoundedReads, PostingCtx};
    use crate::typed::TypedRow;

    /// An item's stock account (Інструкція № 291: 20, 22, 25, 26, 28 and their sub-accounts, or the
    /// item's own `stockAccount`): a subset of the chart that only the rule of the accounts of an
    /// item gives ([`item_accounts`], [`StockAccounts::of`]).
    ///
    /// ```compile_fail,E0423
    /// let _ = engine::stock::StockAccount(engine::acc::GOODS_IN_WAREHOUSE.account());
    /// ```
    #[must_use]
    #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
    #[serde(transparent)]
    #[repr(transparent)]
    pub struct StockAccount(Account);

    /// An item's revenue account (Інструкція № 291: 701, 702, 703, 712 or the account of the
    /// accounting policy): a subset of the chart that only the rule of the accounts of an item
    /// gives ([`item_accounts`]).
    ///
    /// ```compile_fail,E0423
    /// let _ = engine::stock::IncomeAccount(engine::acc::REVENUE_GOODS.account());
    /// ```
    #[must_use]
    #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
    #[serde(transparent)]
    #[repr(transparent)]
    pub struct IncomeAccount(Account);

    macro_rules! read {
        ($t:ident) => {
            impl $t {
                /// The account.
                pub fn account(&self) -> &Account {
                    &self.0
                }
                /// The account code.
                pub fn code(&self) -> &str {
                    self.0.code()
                }
                /// The account, taken.
                pub fn into_account(self) -> Account {
                    self.0
                }
            }
            /// Read-only access to the underlying account (`&StockAccount` works where a `&Account`
            /// or a `&str` is expected); nothing changes it in place.
            impl std::ops::Deref for $t {
                type Target = Account;
                fn deref(&self) -> &Account {
                    &self.0
                }
            }
            impl fmt::Display for $t {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    fmt::Display::fmt(&self.0, f)
                }
            }
            impl PartialEq<&str> for $t {
                fn eq(&self, other: &&str) -> bool {
                    self.0 == *other
                }
            }
        };
    }
    read!(StockAccount);
    read!(IncomeAccount);

    /// Accounts of an item: stock (none for services), cost of sales and revenue.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct ItemAccounts {
        pub stock: Option<StockAccount>,
        pub cost: Account,
        pub revenue: IncomeAccount,
    }

    /// The accounts of goods (stock, cost, revenue) under a policy: the options of
    /// [`POLICY_KEY`](super::POLICY_KEY) or the defaults of the chart.
    pub fn goods_accounts(policy: &AccountingPolicy) -> Result<ItemAccounts> {
        let o = policy.section::<ItemAccountsOptions>()?;
        Ok(ItemAccounts {
            stock: Some(StockAccount(account_or(o.goods_stock, DEFAULT_STOCK))),
            cost: account_or(o.goods_cost, GOODS_COST),
            revenue: IncomeAccount(account_or(o.goods_revenue, GOODS_REVENUE)),
        })
    }

    /// Accounts of an item under an accounting policy (Інструкція до Плану рахунків, наказ
    /// Мінфіну № 291):
    /// - product 26 / 901 / 701, semi 25 / 901 / 701 (готова продукція і напівфабрикати);
    /// - material 201 / 943 / 712, low_value 22 / 943 / 712 (реалізація інших оборотних
    ///   активів);
    /// - goods 281 / 902 / 702, or the accounts of the policy section
    ///   [`POLICY_KEY`](super::POLICY_KEY) (`goodsStock`, `goodsCost`, `goodsRevenue`;
    ///   [`goods_accounts`]);
    /// - service — / 903 / 703 (`item_accounts.servicesRevenue`).
    ///
    /// An explicit `item.stockAccount` replaces the stock account of a stock item.
    pub fn item_accounts(item: &CatalogItem, policy: &AccountingPolicy) -> Result<ItemAccounts> {
        let accounts = kind_accounts(ItemKind::of(item)?, policy)?;
        let explicit = match item
            .data
            .read(crate::core_catalogs::ItemData::F.stock_account)?
        {
            Some(a) => a.code().to_string(),
            None => String::new(),
        };
        let stock = match accounts.stock {
            // The account of the card: checked against the chart when the card is recorded.
            Some(_) if !explicit.trim().is_empty() => {
                Some(StockAccount(Account::stored(explicit.trim())))
            }
            s => s,
        };
        Ok(ItemAccounts { stock, ..accounts })
    }

    /// The accounts of an item kind under a policy: [`item_accounts`] for a card of the kind
    /// without its own `stockAccount`. The wizard chooses the stock account of a new card by it, so
    /// a card whose kind already gives the row's account keeps no separate account.
    pub fn kind_accounts(kind: ItemKind, policy: &AccountingPolicy) -> Result<ItemAccounts> {
        let of = |stock: acc::AnyAccount, cost: acc::AnyAccount, revenue: acc::AnyAccount| {
            (Some(stock.account()), cost.account(), revenue.account())
        };
        let (stock, cost, revenue) = match kind {
            ItemKind::Product => of(
                acc::FINISHED_GOODS.any(),
                acc::COST_OF_FINISHED_GOODS_SOLD.any(),
                acc::REVENUE_FINISHED_GOODS.any(),
            ),
            ItemKind::Semi => of(
                acc::SEMI_FINISHED_PRODUCTS.any(),
                acc::COST_OF_FINISHED_GOODS_SOLD.any(),
                acc::REVENUE_FINISHED_GOODS.any(),
            ),
            ItemKind::Material => of(
                acc::RAW_MATERIALS.any(),
                acc::COST_OF_MATERIALS_SOLD.any(),
                acc::OTHER_CURRENT_ASSET_SALES_INCOME.any(),
            ),
            ItemKind::LowValue => of(
                acc::LOW_VALUE_ITEMS.any(),
                acc::COST_OF_MATERIALS_SOLD.any(),
                acc::OTHER_CURRENT_ASSET_SALES_INCOME.any(),
            ),
            ItemKind::Goods => {
                let g = goods_accounts(policy)?;
                (g.stock.map(StockAccount::into_account), g.cost, g.revenue.0)
            }
            ItemKind::Service => (
                None,
                acc::COST_OF_SERVICES.account(),
                account_or(
                    policy.section::<ItemAccountsOptions>()?.services_revenue,
                    SERVICES_REVENUE,
                ),
            ),
        };
        Ok(ItemAccounts {
            stock: stock.map(StockAccount),
            cost,
            revenue: IncomeAccount(revenue),
        })
    }

    /// Stock accounts of an organization on a date: [`item_accounts`] (281 goods, 201
    /// materials, 22 low-value items, 25 semi-finished and 26 finished products, or the item's
    /// own `stockAccount`).
    pub struct StockAccounts {
        policy: AccountingPolicy,
    }

    impl StockAccounts {
        pub fn new(policy: AccountingPolicy) -> Self {
            StockAccounts { policy }
        }

        pub fn for_posting(ctx: &PostingCtx<'_>) -> Result<Self> {
            Ok(Self::new(ctx.policy()?))
        }

        /// The stock account of an item by [`item_accounts`]; a service or a missing item card gets
        /// 281 «Товари на складі».
        pub fn of(&self, ctx: &dyn BoundedReads, item: &Id) -> Result<StockAccount> {
            let stock = match ctx.catalog_item_opt(item)? {
                Some(it) if it.catalog_type == "item" => item_accounts(&it, &self.policy)?.stock,
                _ => None,
            };
            Ok(stock.unwrap_or_else(|| StockAccount(Account::stored(DEFAULT_STOCK))))
        }
    }
}

pub use witness::{
    IncomeAccount, ItemAccounts, StockAccount, StockAccounts, goods_accounts, item_accounts,
    kind_accounts,
};

/// The account an option names (read from the [`ItemAccountsOptions`] section); if blank, the
/// account of the chart that the option defaults to.
fn account_or(account: Option<PostingAccount>, default: &str) -> Account {
    // saturate: a kind with no account in the policy takes the account of the chart
    Account::stored(account.as_ref().map_or(default, |a| a.code()))
}
