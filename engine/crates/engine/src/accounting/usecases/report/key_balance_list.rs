//! `report.keyBalance.list {org, date}` returns «Ключові залишки» головної: the balances of 30, 31,
//! 36, 63, 681, 371 at the end of `date`, broken down by their analytics, plus the money (30 + 31)
//! and the balance of 00 (`accounting::key_balances`: the rule of the balance sheet lives on the
//! server).
//!
//! It is an artifact of a database (`platform::artifacts`), kept per database, the caller's rights
//! and the change mark of the books; after a change of the books the dashboard asks again with
//! `ifNoneMatch`, and «not modified» costs no computation.

use crate::accounting::key_balances::{KeyBalances, key_balances};
use crate::accounting::kinds::Organization;
use crate::error::{Error, Result};
use crate::platform::artifacts::{Artifact, ChangeClass, OfBase, Src};
use crate::typed::Kind;

crate::input! {
    #[derive(Debug)]
    pub struct ReportKeyBalanceListInput {
        org: ["required", "uuid"],
        date: ["required", "date"],
    }
}

pub struct ReportKeyBalanceList;

impl Artifact for ReportKeyBalanceList {
    const NAME: &'static str = "report.keyBalance.list";
    /// The balances of the books, as the trial balance shows them.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::report_of("trial_balance");
    const DESCRIPTION: &'static str = "Ключові залишки на кінець дня";
    const DETAILS: &'static str = "Сальдо 30, 31, 36, 63, 681, 371 на кінець date, розгорнуто за аналітикою, що тримає сальдо (debit і credit окремо), money — 30 + 31, opening — сальдо 00.";
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("org", "Організація"), ("date", "Дата")];
    const CLASSES: &'static [ChangeClass] = &[ChangeClass::Books];
    type Scope = OfBase;
    /// A fast read, O(analytics): the current balances («now») of the open keys of the accounts
    /// minus their entries after the day (the folds of the books by analytics).
    type Speed = crate::usecase::Fast;
    type Input = ReportKeyBalanceListInput;
    type Output = KeyBalances;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<KeyBalances>()
    }

    fn build(&self, input: ReportKeyBalanceListInput, src: Src<'_>) -> Result<KeyBalances> {
        let Some(ctx) = src.ctx() else {
            return Err(Error::field(
                "org",
                "Ключові залишки читають базу: увійдіть",
            ));
        };
        // An unknown organization is the caller's mistake; a failed read of the database remains an
        // error.
        match ctx.catalog_item_opt(&input.org)? {
            Some(item) if item.catalog_type == <Organization as Kind>::CODE => {}
            Some(_) | None => return Err(Error::field("org", "Організацію не знайдено")),
        }
        key_balances(ctx, &input.org, *input.date)
    }

    /// The build has no balances: the key accounts are its part of `buildId`.
    fn fingerprint(&self, _app: &crate::app::App) -> Result<Option<serde_json::Value>> {
        Ok(Some(serde_json::to_value(
            crate::accounting::key_balances::KEY_ACCOUNTS,
        )?))
    }
}
