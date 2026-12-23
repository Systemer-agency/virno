//! `statements.bs_assets_eq_liabilities` (B1): the balance sheet balances, that is, line 1300
//! «Баланс» of the assets equals line 1900 of the equity and liabilities (НП(С)БО 1, додаток 1,
//! форма № 1). An imbalance that equals the balance of 00 is the unbalanced opening;
//! `engine.opening_account_zero` reports it with the difference of the balance sheet, so it is not
//! reported again here.
//!
//! Gate of the closing (`Cl·Bus`): the step «Контрольні перевірки» asks the registry for the
//! reporting rules with the gate of the closing; the approval of the statements asks for this rule
//! too.

use chrono::NaiveDate;
use engine::format::money;
use engine::prelude::*;
use engine::{Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level};
use engine::{Outcome, RuleMeta};

use super::{Dates, REPORTING, RNP1, SINCE, reporting_dates, strict};
use crate::model::forms::bs;
use crate::queries::totals::compute_balance_sheet_by;

/// The key of an imbalance finding: its date.
#[derive(serde::Serialize)]
struct ImbalanceKey {
    date: NaiveDate,
}

/// The details of an imbalance finding.
#[derive(serde::Serialize)]
struct ImbalanceDetails {
    date: NaiveDate,
    assets: Amount,
    liabilities: Amount,
    difference: Amount,
    opening: Amount,
}

/// The JSON of a structure.
fn value_of<T: serde::Serialize>(t: &T) -> Result<Value> {
    serde_json::to_value(t).map_err(|e| Error::internal(e.to_string()))
}

/// Code of the rule.
pub const BS_ASSETS_EQ_LIABILITIES: &str = "statements.bs_assets_eq_liabilities";

pub struct BalanceSheetBalances;

impl Invariant for BalanceSheetBalances {
    fn code(&self) -> &str {
        BS_ASSETS_EQ_LIABILITIES
    }

    fn label(&self) -> &str {
        "Баланс: актив (рядок 1300) дорівнює пасиву (рядок 1900)"
    }

    fn norm(&self) -> &str {
        "НП(С)БО 1 «Загальні вимоги до фінансової звітності», додаток 1, форма № 1 (рядки 1300, 1900); Закон № 996-XIV ст. 11 ч. 1 (звітність — на підставі даних обліку)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(
                "НП(С)БО 1",
                "дод. 1, ф. № 1 (р. 1300, 1900)",
                RNP1.0,
                RNP1.1,
                RNP1.2,
            ))
            .also(Basis::verified("Закон № 996-XIV", "ст. 11 ч. 1", 2026, 4, 1))
            .area(REPORTING)
            .level(Level::L4)
            .gate(Gate::Close)
            .outcome(Outcome::Business)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .legal_paths(&[engine::closing::MONTH_CLOSING])
            .violation_test("modules/statements/backend/src/rules/invariants/balance.rs::an_imbalance_not_explained_by_00_is_reported")
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        for date in reporting_dates(ctx, org, area, Dates::Closed)? {
            // The account balances at the ends of the closed months are read once.
            let bs = compute_balance_sheet_by(&ctx.read, org, date, &|q, at| {
                ctx.account_balance(org, q, at)
            });
            let bs = if strict(area) {
                bs?
            } else {
                // Without an edition of the form for the date there is nothing to compare.
                match engine::unless_refused(bs)? {
                    Some(bs) => bs,
                    None => continue,
                }
            };
            let (assets, liabilities) =
                (bs.line(&bs::ASSETS), bs.line(&bs::EQUITY_AND_LIABILITIES));
            let Some(diff) = imbalance(assets, liabilities, bs.opening_account) else {
                continue;
            };
            out.push(
                Finding::new(format!(
                    "Баланс не збігається: актив {} ≠ пасив {} (різниця {})",
                    money(assets),
                    money(liabilities),
                    money(diff)
                ))
                .cause("Залишок якогось рахунку не потрапив до жодного рядка балансу")
                .fix("Перевірте відповідність рахунків рядкам звіту «Баланс» і рахунки з нестандартними залишками")
                .link(crate::reports::balance_sheet::link(org, date))
                .key(value_of(&ImbalanceKey { date })?)
                .magnitude(diff.into())
                .at(date)
                .details(value_of(&ImbalanceDetails {
                    date,
                    assets,
                    liabilities,
                    difference: diff,
                    opening: bs.opening_account,
                })?),
            );
        }
        Ok(())
    }
}

/// The imbalance of the balance sheet the rule reports: assets − equity and liabilities, unless
/// it is zero or equals the balance of 00 with the opposite sign (the unbalanced opening,
/// `engine.opening_account_zero`).
pub fn imbalance(assets: Amount, liabilities: Amount, opening: Amount) -> Option<Amount> {
    let diff = assets - liabilities;
    (!diff.is_zero() && diff != -opening).then_some(diff)
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.rule(BalanceSheetBalances);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The violation case of `statements.bs_assets_eq_liabilities`: every balance of the chart
    /// reaches a line of the balance sheet (a user's sub-account by its class), so the public API
    /// cannot unbalance it except through 00, which the rule of the opening reports. An imbalance
    /// of 1 000,00 that 00 does not explain is a finding; 1 000,00 with 00 = −1 000,00 is not.
    #[test]
    fn an_imbalance_not_explained_by_00_is_reported() {
        let a = |v: i64| Amount::from_int(v);
        assert_eq!(imbalance(a(10_000), a(9_000), a(0)), Some(a(1_000)));
        assert_eq!(imbalance(a(10_000), a(9_000), a(-1_000)), None);
        assert_eq!(imbalance(a(9_000), a(9_000), a(0)), None);
        assert_eq!(imbalance(a(10_000), a(9_000), a(-400)), Some(a(1_000)));
    }
}
