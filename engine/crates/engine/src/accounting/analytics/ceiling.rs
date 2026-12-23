//! The core's ceiling: on which accounts a side may carry the cost object and a set of dimensions.
//! It is the same for every database and edition; an organization's rules only narrow it.
//!
//! | ceiling | accounts | cost object | set of dimensions |
//! |---|---|---|---|
//! | `CostObject` (Р) | 23, 24, 701–704, 901–903 | yes | yes |
//! | `Transit` (Т) | 80–84, the technical 899 | only in transit, with the function account (`origin_*`) | only in transit |
//! | `Dimensions` | 71x, 72, 73, 74, 91, 92, 93, 94x, 95, 96, 97 | no | yes |
//! | `DerivedOnly` | 15x, 20x, 22, 25–28, 36x, 37x, 63x, 68x | no | no: a derived dimension (contract → project, warehouse → point, capital investment object → product) is read from the analytics of the account at the date of a report, never stored |
//! | `None` | 39, 44 and everything not listed above (class 1 except 15x, 30–35, 38, class 4, class 5, 60–62, 64–67, 69, 79, 98, off-balance) | no | no |
//!
//! The norms:
//! * Р: the closing reads the cost object. НП(С)БО 16 п. 4, 7, 11–16 (the costs of a cost object,
//!   recognized with the revenue they earned); НП(С)БО 9 п. 6 (work in progress); НП(С)БО 15 п. 7,
//!   10–11 (revenue, net revenue); Інструкція № 291, рах. 23 («за видами виробництв, за статтями
//!   витрат і видами або групами продукції»), рах. 70; МР № 356 п. 39;
//! * Т: Інструкція № 291, клас 8 абз. 5 (written off monthly in correspondence with 23 and class
//!   9);
//! * the turnover accounts of `Dimensions`: a dimension only tags the turnover, and there is no
//!   work in progress there. НП(С)БО 16 п. 17, 19, 20 (costs outside the cost of sales); Інструкція
//!   № 291, рах. 91 («за місцями виникнення, центрами і статтями (видами) витрат»);
//! * `DerivedOnly`: the balances of settlements and stocks. A dimension present on one side of a
//!   document row and not on the other turns every slice of the balance into garbage, while the
//!   analytic accounts must equal the synthetic ones (Закон № 996-XIV ст. 9 ч. 3). So only what
//!   follows from the analytics of the account is allowed, and it is read, not stored;
//! * `None`: these accounts have the analytics of Інструкція № 291 (the employee, the cash desk,
//!   the bank account, the kind of a tax); 64x, 65: ПКУ п. 201.14, 199.1 (VAT has its own
//!   mechanism); 39: no analytics required, the cost object comes with the monthly write-off; 44
//!   carries the replaced account of a prior-year correction in `origin_*` only. **(unverified)**:
//!   the matrix is an interpretation, not a norm.

use crate::accounting::chart::{AnyAccount, acc};
pub use crate::platform::analytics::Ceiling;
use crate::platform::ledger::accounts::Chart;

/// The accounts of the `CostObject` ceiling (with their sub-accounts).
pub const COST_OBJECT_ACCOUNTS: &[AnyAccount] = &[
    acc::PRODUCTION.any(),
    acc::PRODUCTION_DEFECTS.any(),
    acc::REVENUE_FINISHED_GOODS.any(),
    acc::REVENUE_GOODS.any(),
    acc::REVENUE_SERVICES.any(),
    acc::REVENUE_DEDUCTIONS.any(),
    acc::COST_OF_FINISHED_GOODS_SOLD.any(),
    acc::COST_OF_GOODS_SOLD.any(),
    acc::COST_OF_SERVICES.any(),
];

/// The accounts of the `Transit` ceiling.
pub const TRANSIT_ACCOUNTS: &[AnyAccount] = &[
    acc::MATERIAL_COSTS.any(),
    acc::LABOR_COSTS.any(),
    acc::SOCIAL_CONTRIBUTIONS.any(),
    acc::AMORTIZATION.any(),
    acc::OTHER_OPERATING_COSTS.any(),
    acc::ELEMENT_COSTS_TRANSIT_ACCOUNT.any(),
];

/// The accounts of the `Dimensions` ceiling.
pub const DIMENSION_ACCOUNTS: &[AnyAccount] = &[
    acc::OTHER_OPERATING_INCOME.any(),
    acc::EQUITY_PARTICIPATION_INCOME.any(),
    acc::OTHER_FINANCIAL_INCOME.any(),
    acc::OTHER_INCOME.any(),
    acc::OVERHEADS.any(),
    acc::ADMINISTRATIVE_EXPENSES.any(),
    acc::SELLING_EXPENSES.any(),
    acc::OTHER_OPERATING_EXPENSES.any(),
    acc::FINANCIAL_EXPENSES.any(),
    acc::EQUITY_PARTICIPATION_LOSSES.any(),
    acc::OTHER_EXPENSES.any(),
];

/// The accounts of the `DerivedOnly` ceiling.
pub const DERIVED_ONLY_ACCOUNTS: &[AnyAccount] = &[
    acc::CAPITAL_INVESTMENTS.any(),
    acc::MATERIALS.any(),
    acc::LOW_VALUE_ITEMS.any(),
    acc::SEMI_FINISHED_PRODUCTS.any(),
    acc::FINISHED_GOODS.any(),
    acc::AGRICULTURAL_PRODUCTS.any(),
    acc::GOODS.any(),
    acc::CUSTOMERS.any(),
    acc::OTHER_DEBTORS_GROUP.any(),
    acc::SUPPLIERS_GROUP.any(),
    acc::OTHER_SETTLEMENTS.any(),
];

/// The accounts of the `CostObject` ceiling, formatted for the accountant: «23, 24, 701, …» (rule
/// texts are built from the lists, never written by hand).
pub fn cost_object_accounts_text() -> String {
    COST_OBJECT_ACCOUNTS
        .iter()
        .map(|a| a.code())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The accounts a set of dimensions may be on (`CostObject` and `Dimensions`), for the accountant.
pub fn dimension_accounts_text() -> String {
    COST_OBJECT_ACCOUNTS
        .iter()
        .chain(DIMENSION_ACCOUNTS)
        .map(|a| a.code())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The norms of the ceilings, for the accountant (the accounting core knows Інструкція № 291; the
/// platform keeps the ceiling itself).
impl Ceiling {
    /// What the ceiling lets a type do on the account and the norm of it, for the accountant (the
    /// hint of a cell of the rules).
    pub fn norm(self) -> &'static str {
        match self {
            Ceiling::CostObject => {
                "Об'єкт витрат і види аналітики: собівартість, незавершене виробництво й дохід за об'єктом витрат (НП(С)БО 16 п. 4, 7; НП(С)БО 9 п. 6; НП(С)БО 15 п. 10)"
            }
            Ceiling::Dimensions => {
                "Види аналітики обороту без об'єкта витрат: витрати й доходи періоду (НП(С)БО 16 п. 17; Інструкція № 291, рах. 91)"
            }
            Ceiling::DerivedOnly => {
                "Лише похідна аналітика з аналітики рахунку (договору, складу): у проводку вона не записується, інакше аналітичний облік розійдеться із синтетичним (Закон № 996-XIV ст. 9 ч. 3)"
            }
            Ceiling::Transit => {
                "Витрати класу 8 щомісяця списують на 23 і клас 9 — аналітика йде з рахунком витрат за функцією (Інструкція № 291, клас 8)"
            }
            Ceiling::None => {
                "Аналітику рахунку визначає Інструкція № 291; видів аналітики він не має"
            }
        }
    }
}

/// An account a type of analytics may be assigned to (the rows of an organization's rules):
/// accounts of the `CostObject`, `Dimensions` and, for a derived type, `DerivedOnly` ceilings.
#[derive(Debug, Clone, PartialEq, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CeilingAccount {
    #[schemars(with = "crate::usecase::refs::Account")]
    pub account: String,
    /// The account's name in the chart.
    #[serde(rename = "account$")]
    pub account_repr: String,
    pub ceiling: Ceiling,
    /// What the ceiling lets a type do there, with the norm ([`Ceiling::norm`]).
    pub norm: String,
}

/// The chart accounts a type may be assigned to, in the order of the ceilings and the lists: the
/// accounts the lists name (their sub-accounts follow them in a rule's mask).
pub fn ceiling_accounts(chart: &Chart) -> Vec<CeilingAccount> {
    [
        (COST_OBJECT_ACCOUNTS, Ceiling::CostObject),
        (DIMENSION_ACCOUNTS, Ceiling::Dimensions),
        (DERIVED_ONLY_ACCOUNTS, Ceiling::DerivedOnly),
    ]
    .into_iter()
    .flat_map(|(list, c)| list.iter().map(move |a| (a.code(), c)))
    .filter_map(|(code, c)| {
        chart.get(code).map(|a| CeilingAccount {
            account: code.to_string(),
            account_repr: a.name.clone(),
            ceiling: c,
            norm: c.norm().to_string(),
        })
    })
    .collect()
}

/// The ceiling of the chart's `account`: that of the first list it falls under (`None` for an empty
/// account). Accounts 70x and 90x outside 701–704 and 901–903 are not in the chart of Інструкція
/// № 291.
pub fn ceiling(chart: &Chart, account: &str) -> Ceiling {
    let under = |list: &[AnyAccount]| list.iter().any(|a| chart.is_under(account, a.code()));
    if account.is_empty() {
        Ceiling::None
    } else if under(COST_OBJECT_ACCOUNTS) {
        Ceiling::CostObject
    } else if under(TRANSIT_ACCOUNTS) {
        Ceiling::Transit
    } else if under(DIMENSION_ACCOUNTS) {
        Ceiling::Dimensions
    } else if under(DERIVED_ONLY_ACCOUNTS) {
        Ceiling::DerivedOnly
    } else {
        Ceiling::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ceiling_of_the_accounts_of_the_chart() {
        let chart = Chart::from_accounts(crate::accounting::chart::chart_291());
        for (account, expected) in [
            ("23", Ceiling::CostObject),
            ("703", Ceiling::CostObject),
            ("903", Ceiling::CostObject),
            ("24", Ceiling::CostObject),
            ("801", Ceiling::Transit),
            ("899", Ceiling::Transit),
            ("92", Ceiling::Dimensions),
            ("949", Ceiling::Dimensions),
            ("719", Ceiling::Dimensions),
            ("361", Ceiling::DerivedOnly),
            ("201", Ceiling::DerivedOnly),
            ("154", Ceiling::DerivedOnly),
            ("631", Ceiling::DerivedOnly),
            ("39", Ceiling::None),
            ("441", Ceiling::None),
            ("641", Ceiling::None),
            ("311", Ceiling::None),
            ("79", Ceiling::None),
            ("", Ceiling::None),
        ] {
            assert_eq!(ceiling(&chart, account), expected, "{account}");
        }
    }
}
