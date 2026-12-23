//! Where the cost of a tax goes: an object's cost address (its account, item of expenses, division
//! and the organization's types) or a calculation's account, and the Dt expense Ct 641 entry of an
//! accrual (Інструкція до Плану рахунків, наказ МФУ № 291; П(С)БО 16 «Витрати»: taxes are part of
//! expenses).

use std::fmt;

use engine::acc::ChartAccount;
use engine::analytics::{Analytics, CostAddress};
use engine::kinds::{Division, ExpenseItem};
use engine::prelude::*;
use engine::typed::{Account, Kind, Ref};

use super::accounts;
use super::taxes::TaxExpense;

/// A tax expense: the debit account and its analytics values.
#[derive(Clone, PartialEq)]
pub struct Expense {
    pub account: Account,
    pub analytics: Analytics,
}

/// The text of the expense in the fingerprint of a closed month (`closing::register`). It keeps the
/// format of the stored fingerprints (`Expense { account: "92", item: None, division: None }`), so
/// the fingerprints of closed months stay the same; the other analytics values follow only when
/// there are any.
impl fmt::Debug for Expense {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut d = f.debug_struct("Expense");
        d.field("account", &self.account.code())
            .field("item", &self.analytics.get(ExpenseItem::CODE))
            .field("division", &self.analytics.get(Division::CODE));
        let rest: Vec<(&str, Id)> = self
            .analytics
            .iter()
            .map(|(k, v)| (k.as_str(), *v))
            .filter(|(k, _)| *k != ExpenseItem::CODE && *k != Division::CODE)
            .collect();
        if !rest.is_empty() {
            d.field("analytics", &rest);
        }
        d.finish()
    }
}

impl Expense {
    /// The expense at an object's cost address, 92 if it has none. `item` is the expense item of
    /// the tax on the card, which overrides the item of the address (a vehicle keeps its fuel item
    /// there).
    pub fn of_address(
        address: Option<&CostAddress>,
        item: Option<Option<Ref<ExpenseItem>>>,
    ) -> Result<Self> {
        let (account, mut analytics) = match address {
            Some(a) => (a.account.clone(), a.analytics.clone()),
            None => (accounts::DEFAULT_EXPENSE.account(), Analytics::default()),
        };
        if let Some(item) = item {
            let mut values: Vec<(&str, Id)> = analytics
                .iter()
                .map(|(k, v)| (k.as_str(), *v))
                .filter(|(k, _)| *k != ExpenseItem::CODE)
                .collect();
            if let Some(i) = item {
                values.push((ExpenseItem::CODE, i.id()));
            }
            analytics = Analytics::of(values)?;
        }
        Ok(Expense { account, analytics })
    }

    /// The account from a header field of a calculation, or `default` if it is empty.
    pub fn of_header<K>(account: Option<Account>, default: ChartAccount<K>) -> Self {
        Expense {
            account: account
                .filter(|a| !a.code().is_empty())
                .unwrap_or_else(|| default.account()),
            analytics: Analytics::default(),
        }
    }

    /// The Dt expense Ct 641 entry of an accrual of `tax` (an item of the `tax` catalog), with the
    /// object's analytics and its item of expenses, or else the module's item `default_item`.
    pub fn entry(
        &self,
        ctx: &dyn PostingReads,
        chart: &Chart,
        default_item: TaxExpense,
        tax: &CatalogItem,
        amount: Amount,
        content: String,
    ) -> Result<GlEntry> {
        let analytics = match self.analytics.get(ExpenseItem::CODE) {
            Some(_) => self.analytics.clone(),
            None => Analytics::of([(ExpenseItem::CODE, default_item.item(ctx)?.id)])?
                .over(&self.analytics),
        };
        Ok(
            GlEntry::between(self.account.clone(), accounts::TAXES.account(), amount)
                .dr_analytics(chart, &analytics)
                .cr_subs([tax.id])
                .content(content),
        )
    }
}
