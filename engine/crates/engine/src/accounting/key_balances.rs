//! «Ключові залишки» головної (`report.keyBalance.list`): the balances of the money and settlement
//! accounts at the end of a day. The server computes them by the balance sheet rule; the client
//! only displays them.
//!
//! **The rule** (НП(С)БО 1 «Загальні вимоги до фінансової звітності», розд. IV, п. 3, абз. 2:
//! «Згортання статей активів і зобов'язань, доходів і витрат є неприпустимим…», звірено з
//! першоджерелом 10.12.2026; the balance sheet shows debtors and creditors of the same account
//! separately, in lines 1125, 1130, 1155 and 1615, 1635): each account balance is **expanded** by
//! full analytics, so one debtor's debt never nets against another's overpayment. This is the same
//! detail as in the account's trial balance (ОСВ) (Інструкція № 291: 36 and 63 have analytics by
//! each customer and supplier). Money is the net balance of 30 «Готівка» and 31 «Рахунки в банках».
//! It is not line 1165 of the balance sheet, which also includes 33 «Інші кошти» (Методичні
//! рекомендації № 433, п. 2.35). Account 00 (the auxiliary account for opening balances) is
//! reported separately: it has no balance once the opening balances are complete.
//!
//! The accounts and their names are those of Інструкція № 291 (наказ Мінфіну від 30.11.1999): 30,
//! 31, 36 «Розрахунки з покупцями та замовниками», 63 «Розрахунки з постачальниками та
//! підрядниками», 681 «Розрахунки за авансами одержаними», 371 «Розрахунки за виданими авансами»
//! (advances have their own accounts: a received advance is on the credit of 681, an issued one on
//! the debit of 371).
//!
//! The read takes the current balances of the open keys of these accounts by full analytics
//! (`drv_core_gl_detail_balances`, `GlTotalsBy`) and subtracts their entries after the day. The
//! cost is O(analytics), however many years the books span, so this is an interactive read.

use chrono::NaiveDate;
use kernel::{Amount, Id, MomentBound};
use schemars::JsonSchema;
use serde::Serialize;

use crate::InteractiveReads;
use crate::error::Result;
use crate::platform::ledger::accounts::Chart;
use crate::platform::ledger::gl::AccountQuery;

/// The key accounts, in the order of the dashboard.
pub const KEY_ACCOUNTS: [&str; 6] = ["30", "31", "36", "63", "681", "371"];

/// The money accounts: their net balances added up are the money of the organization.
pub const MONEY_ACCOUNTS: [&str; 2] = ["30", "31"];

/// The auxiliary account of the opening balances (`00`).
pub const OPENING_ACCOUNT: &str = crate::acc::OPENING_BALANCES.code();

/// The expanded balance of a key account at the end of the day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct KeyBalance {
    /// The code of the account (Інструкція № 291).
    pub account: String,
    /// The sum of the debit balances of the account's analytics: what is owed to the organization,
    /// or the money it holds.
    pub debit: Amount,
    /// The credit balances of its analytics added up: what the organization owes.
    pub credit: Amount,
}

/// The key balances of an organization at the end of `date`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct KeyBalances {
    pub date: NaiveDate,
    /// [`KEY_ACCOUNTS`] in their order.
    pub accounts: Vec<KeyBalance>,
    /// The net balance of 30 and 31.
    pub money: Amount,
    /// The net balance of 00 (debit positive). If it is not zero, the opening balances do not
    /// balance.
    pub opening: Amount,
    /// The warning about unbalanced opening balances for the organization. The text depends on its
    /// kind: a ФОП keeps no accounts, while a legal entity is told about 00 and capital. `None` if
    /// the opening balances are balanced.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opening_note: Option<String>,
}

/// The warning of an unbalanced 00 (`opening`, debit positive) on `date` for the organization
/// card `org`.
fn opening_note(
    org: &crate::catalog::CatalogItem,
    opening: Amount,
    date: NaiveDate,
) -> crate::error::Result<Option<String>> {
    use crate::typed::TypedRow;
    if opening.is_zero() {
        return Ok(None);
    }
    let credit = opening.is_negative();
    let amount = kernel::format_amount_ua(if credit { -opening } else { opening });
    let side = if credit {
        "дебетові залишки більші за кредитові"
    } else {
        "кредитові залишки більші за дебетові"
    };
    // Assets not entered yet leave 00 short of credit: fixed assets have their own document.
    let assets = if !credit
        && org
            .data
            .read_or_default(crate::core_catalogs::OrganizationData::F.has_fixed_assets)?
    {
        " або введіть основні засоби й НМА документом «Введення залишків необоротних активів» (розділ «ОЗ і НМА»)"
    } else {
        ""
    };
    Ok(Some(match crate::core_catalogs::OrgKind::of(org)? {
        crate::core_catalogs::OrgKind::Fop => format!(
            "Залишки на початок обліку не збалансовані: {side} на {amount} грн. Перевірте документ «Введення залишків»{assets}."
        ),
        crate::core_catalogs::OrgKind::Legal => format!(
            "Залишки на початок обліку не збалансовані: сальдо рахунку 00 «Допоміжний рахунок (введення залишків)» на {} — {amount} {} ({side}). Перевірте капітал (40, 44) у документі «Введення залишків»{assets}.",
            date.format("%d.%m.%Y"),
            if credit { "Кт" } else { "Дт" }
        ),
    }))
}

/// How many leading analytics of `account` keep a balance: those before its first turnover-only
/// kind.
fn balance_levels(ctx: &dyn InteractiveReads, chart: &Chart, account: &str) -> Result<usize> {
    Ok(chart
        .require(account)?
        .subconto
        .iter()
        .take_while(|k| !ctx.app().is_turnover_only(k))
        .count())
}

/// The expanded balance of `account` (its subtree) at the end of `date`: per the analytics that
/// keep a balance, the debit and the credit balances added up apart.
fn expanded(
    ctx: &dyn InteractiveReads,
    chart: &Chart,
    org: &Id,
    account: &str,
    date: NaiveDate,
) -> Result<KeyBalance> {
    let rows = ctx.account_balance_by_folds(
        org,
        &AccountQuery::new(account).by_subconto(balance_levels(ctx, chart, account)?),
        MomentBound::end_of_day(date),
    )?;
    let (mut debit, mut credit) = (Amount::ZERO, Amount::ZERO);
    for r in rows {
        let net = r.dr - r.cr;
        if net.is_negative() {
            credit -= net;
        } else {
            debit += net;
        }
    }
    Ok(KeyBalance {
        account: account.to_string(),
        debit,
        credit,
    })
}

/// The key balances of `org` at the end of `date` (module documentation).
pub fn key_balances(ctx: &dyn InteractiveReads, org: &Id, date: NaiveDate) -> Result<KeyBalances> {
    let chart = ctx.chart()?;
    let accounts = KEY_ACCOUNTS
        .iter()
        .map(|a| expanded(ctx, &chart, org, a, date))
        .collect::<Result<Vec<_>>>()?;
    let money = accounts
        .iter()
        .filter(|b| MONEY_ACCOUNTS.contains(&b.account.as_str()))
        .fold(Amount::ZERO, |sum, b| sum + b.debit - b.credit);
    let opening = expanded(ctx, &chart, org, OPENING_ACCOUNT, date)?;
    let opening = opening.debit - opening.credit;
    let opening_note = match ctx.catalog_item_opt(org)? {
        Some(card) => opening_note(&card, opening, date)?,
        None => None,
    };
    Ok(KeyBalances {
        date,
        accounts,
        money,
        opening,
        opening_note,
    })
}
