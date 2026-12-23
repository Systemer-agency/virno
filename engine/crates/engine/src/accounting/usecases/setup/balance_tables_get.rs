//! `setup.balanceTables.get {}` returns the server's description of the tables of «Інші залишки» in
//! the wizard «Нове підприємство»: the accounts that «Капітал і інше» offers, the account and the
//! side of its new row, the account of a module whose row asks for more fields (471: «у т. ч. ЄСВ»,
//! `mod-payroll`) and the option of the policy that offers it; and the taxes of the catalog
//! «Податки» with their accounts, plus the account of a tax row without a tax. The client keeps no
//! chart account: a change of the chart or of a module changes the response, not the client.

use schemars::JsonSchema;
use serde::Serialize;

use crate::accounting::chart::acc;
use crate::accounting::invariants::required_kinds;
use crate::accounts::{AccountKind, Chart};
use crate::error::{Error, Result};
use crate::kinds::Tax;
use crate::typed::Kind;
use crate::usecase::{NoInput, Query};

/// The account class of «Капітал і інше»: клас 4 «Власний капітал та забезпечення зобов'язань» of
/// the chart (Інструкція № 291, рахунки 40–49). The first digit of the code is the class.
const EQUITY_CLASS: &str = "4";

/// The account of a new row of «Капітал і інше»: 401 «Статутний капітал» (the balance a new
/// organization has first).
const NEW_EQUITY_ROW: &str = acc::SHARE_CAPITAL.code();

/// The account of a row of «Податки» without a tax of the catalog: 641 «Розрахунки за податками».
const NEW_TAX_ROW: &str = acc::TAXES.code();

/// The side of an opening balance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "SetupBalanceSide")]
pub enum BalanceSide {
    Debit,
    Credit,
}

impl BalanceSide {
    /// The side of the usual balance of an account of `kind`: debit for an active one, credit for a
    /// passive or an active-passive one.
    fn of(kind: AccountKind) -> BalanceSide {
        match kind {
            AccountKind::Active => BalanceSide::Debit,
            AccountKind::Passive | AccountKind::ActivePassive => BalanceSide::Credit,
        }
    }
}

/// A field that a row of an account asks for besides the balance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[schemars(rename = "SetupOpeningRowField")]
pub struct OpeningRowField {
    /// The field's key in the row of the draft (`esv`).
    pub key: String,
    pub label: String,
}

/// An account «Капітал і інше» offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "SetupOpeningAccount")]
pub struct OpeningAccountOption {
    #[schemars(with = "crate::usecase::refs::Account")]
    pub account: String,
    /// The account's name from the chart.
    #[serde(rename = "account$")]
    pub account_repr: String,
    /// The side of its usual balance.
    pub side: BalanceSide,
    /// The fields that its row asks for besides the balance (for an account a module enters in
    /// parts).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<OpeningRowField>,
    /// The boolean option of the policy (`payroll.vacationReserve`) that offers the account while
    /// it is on; absent means it is always offered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub policy_option: Option<String>,
}

/// The account and the side of a new row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "SetupOpeningNewRow")]
pub struct NewRow {
    #[schemars(with = "crate::usecase::refs::Account")]
    pub account: String,
    #[serde(rename = "account$")]
    pub account_repr: String,
    pub side: BalanceSide,
}

/// The tab «Капітал і інше».
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "SetupEquityBalances")]
pub struct EquityBalances {
    /// The accounts to choose, in the order of the chart: the leaf accounts of class 4 a row
    /// without analytics may hold, and the accounts of the modules ([`OpeningAccountOption`]).
    pub accounts: Vec<OpeningAccountOption>,
    pub new_row: NewRow,
}

/// A tax from the catalog «Податки» with its account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "SetupTaxBalance")]
pub struct TaxOption {
    /// The code of the catalog item (`pdfo`).
    pub tax: String,
    pub name: String,
    /// «Рахунок розрахунків» from the tax's card.
    #[schemars(with = "crate::usecase::refs::Account")]
    pub account: String,
}

/// The tab «Податки».
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "SetupTaxBalances")]
pub struct TaxBalances {
    /// The taxes from the catalog «Податки», by name.
    pub taxes: Vec<TaxOption>,
    /// A row without a tax.
    pub new_row: NewRow,
}

/// The answer of `setup.balanceTables.get`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[schemars(rename = "SetupBalanceTables")]
pub struct SetupBalanceTables {
    pub equity: EquityBalances,
    pub taxes: TaxBalances,
}

pub struct BalanceTablesGet;

impl Query for BalanceTablesGet {
    const NAME: &'static str = "setup.balanceTables.get";
    /// A method of the wizard, as `setup.taxOption.list`.
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::processor("main.setup", crate::platform::access::ProcAction::View);
    const DESCRIPTION: &'static str = "Таблиці «Інших залишків» майстра: рахунки «Капітал і інше», рахунки податків, рахунок і сторона нового рядка";
    const AUDIENCE: crate::usecase::Audience = crate::usecase::Audience::Client;
    type Speed = crate::usecase::SlowOnLargeData;
    type Input = NoInput;
    type Output = SetupBalanceTables;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, _input: NoInput, ctx: &crate::ReadCtx<'_>) -> Result<SetupBalanceTables> {
        let chart = ctx.chart()?;
        let offers: Vec<crate::OpeningAccountOffer> = ctx
            .app()
            .setup_steps()
            .iter()
            .filter_map(|s| s.opening_account_offer())
            .collect();
        let accounts = chart
            .all()
            .filter(|a| a.code.starts_with(EQUITY_CLASS) && chart.is_leaf(&a.code))
            .filter_map(|a| {
                let offer = offers.iter().find(|o| o.account == a.code);
                // A row of «Капітал і інше» has no analytics: an account that requires one is
                // offered only by the module that enters it in parts.
                if offer.is_none() && !required_kinds(&chart, &a.code).is_empty() {
                    return None;
                }
                Some(OpeningAccountOption {
                    account: a.code.clone(),
                    account_repr: a.name.clone(),
                    side: BalanceSide::of(a.kind),
                    fields: offer
                        .map(|o| {
                            o.fields
                                .iter()
                                .map(|(key, label)| OpeningRowField {
                                    key: (*key).to_string(),
                                    label: (*label).to_string(),
                                })
                                .collect()
                        })
                        // saturate: an account no module offers is entered whole, without parts
                        .unwrap_or_default(),
                    policy_option: offer.and_then(|o| o.policy_option.clone()),
                })
            })
            .collect();
        let account_key = crate::core_catalogs::TaxData::F.account.name();
        let taxes = ctx
            .catalog_items(Tax::CODE, None)?
            .into_iter()
            .filter_map(|item| {
                let account = item.data.get(account_key)?.as_str()?.to_string();
                Some(TaxOption {
                    tax: item.code,
                    name: item.name,
                    account,
                })
            })
            .collect();
        Ok(SetupBalanceTables {
            equity: EquityBalances {
                accounts,
                new_row: new_row(&chart, NEW_EQUITY_ROW)?,
            },
            taxes: TaxBalances {
                taxes,
                new_row: new_row(&chart, NEW_TAX_ROW)?,
            },
        })
    }
}

/// The new row on `account`, with the side of its usual balance. The account comes from the
/// program's chart (Інструкція № 291): without it the table has no row to offer, so this is an
/// internal error rather than a nameless row.
fn new_row(chart: &Chart, account: &str) -> Result<NewRow> {
    let a = chart
        .get(account)
        .ok_or_else(|| Error::internal(format!("рахунку {account} немає в плані рахунків")))?;
    Ok(NewRow {
        account: account.to_string(),
        account_repr: a.name.clone(),
        side: BalanceSide::of(a.kind),
    })
}
