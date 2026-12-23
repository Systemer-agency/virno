//! Named sets of chart accounts ([`AccountSet`]): a group that the program's rules ask about
//! («гроші», «розрахунки з контрагентами», «витрати за елементами»), named once from the chart
//! constants instead of a list of prefixes typed at every use
//! (`["30", "31", "33"].iter().any(|p| e.cr.starts_with(p))`). A set covers its accounts and their
//! sub-accounts, the organization's included ([`AccountSet::covers`]).
//!
//! ```
//! use engine::acc;
//! use engine::gl::GlEntry;
//! let e = GlEntry::between(
//!     acc::DOMESTIC_CUSTOMERS.account(),
//!     acc::BANK_UAH.account(),
//!     kernel::Amount::from_int(5),
//! );
//! assert!(acc::MONEY.covers(&e.cr) && !acc::MONEY.covers(&e.dr));
//! assert!(acc::SETTLEMENTS_WITH_COUNTERPARTIES.covers(&e.dr));
//! ```
//!
//! A set is made only here, from chart constants, so a code that is not an account of the chart is
//! not a member of any set.
//!
//! ```compile_fail,E0624
//! let _ = engine::acc::AccountSet::of(&[]);
//! ```

use std::fmt;

use super::account::AnyAccount;
use super::chart291::{
    ADMINISTRATIVE_EXPENSES, AMORTIZATION, BANK_ACCOUNTS, CASH, CUSTOMERS,
    EQUITY_PARTICIPATION_INCOME, EQUITY_PARTICIPATION_LOSSES, FINANCIAL_EXPENSES, FIXED_ASSETS,
    INTANGIBLE_ASSETS, LABOR_COSTS, MATERIAL_COSTS, OTHER_DEBTORS_GROUP, OTHER_EXPENSES,
    OTHER_FINANCIAL_INCOME, OTHER_FUNDS, OTHER_INCOME, OTHER_OPERATING_COSTS,
    OTHER_OPERATING_EXPENSES, OTHER_SETTLEMENTS, OTHER_TANGIBLE_ASSETS, OVERHEADS, PRODUCTION,
    PRODUCTION_DEFECTS, SELLING_EXPENSES, SOCIAL_CONTRIBUTIONS, SUPPLIERS_GROUP, TAX_CREDIT,
    TAX_LIABILITIES,
};
use crate::platform::typed::Account;

/// A named set of accounts of the chart: its members and their sub-accounts.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct AccountSet {
    name: &'static str,
    members: &'static [AnyAccount],
}

impl AccountSet {
    /// The set `name` of `members` (only this module names a set).
    const fn of(name: &'static str, members: &'static [AnyAccount]) -> Self {
        AccountSet { name, members }
    }

    /// Whether `account` is a member of the set or a sub-account of a member.
    pub fn covers(&self, account: &Account) -> bool {
        self.members.iter().any(|m| m.covers(account))
    }

    /// The member that covers `account` (the account of the set it belongs to).
    pub fn member_of(&self, account: &Account) -> Option<AnyAccount> {
        self.members.iter().copied().find(|m| m.covers(account))
    }

    /// The members of the set, in the order of the chart.
    pub fn members(&self) -> &'static [AnyAccount] {
        self.members
    }

    /// The name of the set (for messages and tests).
    pub fn name(&self) -> &'static str {
        self.name
    }
}

impl fmt::Debug for AccountSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AccountSet({}: ", self.name)?;
        f.debug_list().entries(self.members).finish()?;
        f.write_str(")")
    }
}

/// «Гроші»: 30 «Готівка», 31 «Рахунки в банках», 33 «Інші кошти» (Інструкція № 291, клас 3; НП(С)БО
/// 1 «Гроші та їх еквіваленти» без 351).
pub const MONEY: AccountSet = AccountSet::of(
    "MONEY",
    &[CASH.any(), BANK_ACCOUNTS.any(), OTHER_FUNDS.any()],
);

/// Готівка й рахунки в банках: 30, 31 (Інструкція № 291).
pub const CASH_AND_BANK: AccountSet =
    AccountSet::of("CASH_AND_BANK", &[CASH.any(), BANK_ACCOUNTS.any()]);

/// Розрахунки з контрагентами: 36 «Розрахунки з покупцями та замовниками», 37 «Розрахунки з різними
/// дебіторами», 63 «Розрахунки з постачальниками та підрядниками», 68 «Розрахунки за іншими
/// операціями»: these are the accounts for which the law names counterparty analytics
/// (`engine.entry_required_subconto`).
pub const SETTLEMENTS_WITH_COUNTERPARTIES: AccountSet = AccountSet::of(
    "SETTLEMENTS_WITH_COUNTERPARTIES",
    &[
        CUSTOMERS.any(),
        OTHER_DEBTORS_GROUP.any(),
        SUPPLIERS_GROUP.any(),
        OTHER_SETTLEMENTS.any(),
    ],
);

/// Необоротні активи, що амортизуються: 10 «Основні засоби», 11 «Інші необоротні матеріальні
/// активи», 12 «Нематеріальні активи» (Інструкція № 291, клас 1; знос — 13).
pub const DEPRECIABLE_ASSETS: AccountSet = AccountSet::of(
    "DEPRECIABLE_ASSETS",
    &[
        FIXED_ASSETS.any(),
        OTHER_TANGIBLE_ASSETS.any(),
        INTANGIBLE_ASSETS.any(),
    ],
);

/// Витрати за елементами — клас 8: 80 «Матеріальні витрати», 81 «Витрати на оплату праці», 82
/// «Відрахування на соціальні заходи», 83 «Амортизація», 84 «Інші операційні витрати» (Інструкція
/// № 291, клас 8; П(С)БО 16 п. 21).
pub const EXPENSES_BY_ELEMENT: AccountSet = AccountSet::of(
    "EXPENSES_BY_ELEMENT",
    &[
        MATERIAL_COSTS.any(),
        LABOR_COSTS.any(),
        SOCIAL_CONTRIBUTIONS.any(),
        AMORTIZATION.any(),
        OTHER_OPERATING_COSTS.any(),
    ],
);

/// Рахунки витрат за функціями, на які схема «класи 8 і 9» спершу пише витрату за елементом: 23
/// «Виробництво», 24 «Брак у виробництві», 91 «Загальновиробничі витрати», 92 «Адміністративні
/// витрати», 93 «Витрати на збут», 94 «Інші витрати операційної діяльності» (Інструкція № 291,
/// класи 2 і 9; `costs::element`).
pub const FUNCTION_EXPENSES: AccountSet = AccountSet::of(
    "FUNCTION_EXPENSES",
    &[
        PRODUCTION.any(),
        PRODUCTION_DEFECTS.any(),
        OVERHEADS.any(),
        ADMINISTRATIVE_EXPENSES.any(),
        SELLING_EXPENSES.any(),
        OTHER_OPERATING_EXPENSES.any(),
    ],
);

/// ПДВ у зобов'язаннях і кредиті: 643 «Податкові зобов'язання», 644 «Податковий кредит»
/// (Інструкція № 291, рахунок 64). ПДВ у розрахунках з бюджетом — 641 з аналітикою «ПДВ»; роль
/// проводки ПДВ дає `engine::accounting::vat` (правило `vat-accounts`).
pub const VAT_LIABILITY_AND_CREDIT: AccountSet = AccountSet::of(
    "VAT_LIABILITY_AND_CREDIT",
    &[TAX_LIABILITIES.any(), TAX_CREDIT.any()],
);

/// Доходи й витрати фінансових операцій, що закриваються на 792 «Результат від фінансових
/// операцій»: 72 «Дохід від участі в капіталі», 73 «Інші фінансові доходи», 95 «Фінансові
/// витрати», 96 «Втрати від участі в капіталі» (Інструкція № 291, рахунок 79).
pub const FINANCIAL_OPERATIONS: AccountSet = AccountSet::of(
    "FINANCIAL_OPERATIONS",
    &[
        EQUITY_PARTICIPATION_INCOME.any(),
        OTHER_FINANCIAL_INCOME.any(),
        FINANCIAL_EXPENSES.any(),
        EQUITY_PARTICIPATION_LOSSES.any(),
    ],
);

/// Доходи й витрати іншої діяльності, що закриваються на 793 «Результат від іншої діяльності»: 74
/// «Інші доходи», 97 «Інші витрати» (Інструкція № 291, рахунок 79).
pub const OTHER_ACTIVITIES: AccountSet = AccountSet::of(
    "OTHER_ACTIVITIES",
    &[OTHER_INCOME.any(), OTHER_EXPENSES.any()],
);

/// Every named set (used by the tests and by the measurement of the `account-literals` rule).
pub const ALL: &[AccountSet] = &[
    MONEY,
    CASH_AND_BANK,
    SETTLEMENTS_WITH_COUNTERPARTIES,
    DEPRECIABLE_ASSETS,
    EXPENSES_BY_ELEMENT,
    FUNCTION_EXPENSES,
    VAT_LIABILITY_AND_CREDIT,
    FINANCIAL_OPERATIONS,
    OTHER_ACTIVITIES,
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounting::chart::chart_291;
    use crate::platform::ledger::accounts::Chart;

    /// Every member is an account of the chart, no member is under another member of the same set,
    /// and a set covers exactly what the chart tree puts under its members.
    #[test]
    fn the_sets_are_groups_of_the_chart() {
        let chart = Chart::from_accounts(chart_291());
        for set in ALL {
            assert!(!set.members().is_empty(), "{}", set.name());
            for m in set.members() {
                assert!(chart.get(m.code()).is_some(), "{} {}", set.name(), m);
                for other in set.members() {
                    assert!(
                        m == other || !chart.is_under(m.code(), other.code()),
                        "{}: {m} is under {other}",
                        set.name()
                    );
                }
            }
            for a in chart.all() {
                let account = Account::parse(&a.code, &chart).unwrap();
                let by_tree = set
                    .members()
                    .iter()
                    .any(|m| chart.is_under(&a.code, m.code()));
                assert_eq!(set.covers(&account), by_tree, "{} {}", set.name(), a.code);
            }
        }
    }

    #[test]
    fn money_is_cash_bank_and_other_funds() {
        let chart = Chart::from_accounts(chart_291());
        let p = |c: &str| Account::parse(c, &chart).unwrap();
        assert!(MONEY.covers(&p("301")) && MONEY.covers(&p("311")) && MONEY.covers(&p("333")));
        assert!(!MONEY.covers(&p("351")) && !MONEY.covers(&p("34")));
        assert_eq!(MONEY.member_of(&p("312")).map(AnyAccount::code), Some("31"));
        assert!(!CASH_AND_BANK.covers(&p("331")));
    }
}
