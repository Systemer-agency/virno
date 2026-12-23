//! What a demo template reads from the registers and catalogs of the core, typed by their records
//! and markers: because of the layering, the platform's [`Demo`] does not know the core, so these
//! methods of it live here, next to the records they read (no raw identifier pairs, no resource
//! names as strings).

use chrono::NaiveDate;
use kernel::{Amount, Id, MomentBound, Qty};
use serde::Serialize;

use crate::accounting::cash::register::CashRecord;
use crate::accounting::catalogs::Predefined;
use crate::accounting::stock::register::StockRecord;
use crate::demo::{Demo, TaxDue};
use crate::error::Result;
use crate::kinds::{Item, Tax, Warehouse};
use crate::platform::ledger::registers::DimFilter;
use crate::typed::{Kind, Ref};

impl TaxDue {
    /// A tax left to pay on `date` from the bank account or cash desk `account` (the amount exactly
    /// as the document gets it: a string or an [`Amount`]).
    pub fn new(
        date: NaiveDate,
        account: Id,
        tax: Ref<Tax>,
        amount: impl Serialize,
    ) -> Result<Self> {
        Ok(TaxDue {
            date,
            account,
            tax: tax.id(),
            amount: serde_json::to_value(amount)?,
            purpose: None,
        })
    }
}

impl Demo<'_, '_> {
    /// The predefined item `p` of a catalog of the core; a template without it is an error.
    pub fn predefined<K: Kind>(&self, p: Predefined<K>) -> Result<Ref<K>> {
        Ok(Ref::new(self.by_code(K::CODE, p.code())?))
    }

    /// The quantity of `item` in `warehouse` at the end of the running day (the register
    /// [`StockRecord`]): a volume part never sells more than this (the engine refuses negative
    /// stock).
    pub fn stock_on_hand(&self, warehouse: Ref<Warehouse>, item: Ref<Item>) -> Result<Qty> {
        let at = MomentBound::end_of_day(self.today_of_run());
        let filter = DimFilter::new()
            .eq(StockRecord::F.warehouse.name(), warehouse)
            .eq(StockRecord::F.item.name(), item);
        Ok(self
            .ctx
            .read()
            .balance_of::<StockRecord>(&self.org, at, &filter)?
            .iter()
            .map(|r| r.qty)
            .sum())
    }

    /// The money in a bank account or cash desk at the end of the current day, in its currency (the
    /// [`CashRecord`] register), minus the taxes left to pay from it by that day ([`Demo::owe`],
    /// paid later on their dates). A volume part checks it before any outflow, because the engine
    /// rejects negative money.
    pub fn money_on(&self, account: Id) -> Result<Amount> {
        let today = self.today_of_run();
        let at = MomentBound::end_of_day(today);
        let filter = DimFilter::new().eq(CashRecord::F.account.name(), account);
        let on: Amount = self
            .ctx
            .read()
            .balance_of::<CashRecord>(&self.org, at, &filter)?
            .iter()
            // All rows of one bank account or cash desk are in its single currency.
            .map(|r| r.cur_amount.amount())
            .sum();
        // The taxes left to pay from the account by today: a part pays them later on their dates
        // (the story's «Сплата податків» at the end of the month), so that money is not free today
        // (without this, the sole proprietor's account would go to −2 312,63 and the shops' second
        // account to −14 227,37).
        let mut owed = Amount::ZERO;
        for d in self
            .dues()
            .iter()
            .filter(|d| d.account == account && d.date <= today)
        {
            owed += d.amount_value()?;
        }
        Ok(on - owed)
    }
}
