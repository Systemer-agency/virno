//! `closing.deferred_tax` (81): deferred tax assets and liabilities on the annual balance date
//! (П(С)БО 17 «Податок на прибуток»). It applies only to the full framework
//! (`organization.reportingFramework = full`; small and micro enterprises report under НП(С)БО 25
//! without deferred taxes), and no policy option switches it off.
//!
//! * Temporary differences of non-current assets: the carrying amount minus the tax base of every
//!   asset (the port `engine::ports::AssetTaxes` of the assets module). A carrying amount above the
//!   tax base is a taxable difference (deferred tax liability), below it a deductible one (deferred
//!   tax asset) (П(С)БО 17 п. 4, 9, 10).
//! * The negative object of taxation carried forward is a deductible item (П(С)БО 17 п. 13), unless
//!   the policy says `deferredTaxOnLosses: false` (future taxable profit not probable).
//! * Without the tax differences (a payer with income ≤ 40 млн грн that does not apply them, ПКУ
//!   пп. 134.1.1) the tax base equals the carrying amount: there is no temporary difference and any
//!   balance of 17/54 is reversed.
//! * Amounts = difference × the rate of the profit tax (П(С)БО 17 п. 14). The step brings the
//!   balances of 17 and 54 to the required amounts: Дт 17 Кт 981 / Дт 981 Кт 17 and Дт 981 Кт 54 /
//!   Дт 54 Кт 981. Order 81: after the current tax (80) and before 98 is closed to 79 (85).
//! * The tax of the operations on the equity accounts is a change of equity, not an expense or
//!   income (НП(С)БО 17 п. 4 абз. 1, пп. 4.1, абз. 4): a payer with the tax differences takes the
//!   net revaluation of the year (credit minus debit of 411/412 against 10–13, НП(С)БО 7 п. 19, 20)
//!   times the rate as the tax through equity, less what is already posted in the year between
//!   class 4 and 54/17 (the accountant's Дт 411 Кт 54 with the revaluation), and posts the rest Дт
//!   411 Кт 54 / Дт 54 Кт 411. The decrease of the difference by depreciation is an operation of
//!   the result and goes through 981. A payer without the differences has no temporary difference
//!   at all: a balance of 54 / 17 created through equity goes back the same way (Дт 54 Кт 411 / Дт
//!   411 Кт 17), and the rest goes through 981.

use crate::model::norms::PROFIT_TAX_RATE;
use crate::rules::notices::ClosingNotice;
use engine::core_catalogs::ReportingFramework;
use engine::kinds::Organization;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::Kind;
use kernel::{Percent, Rounding};
use serde::Serialize;

use crate::closing::compute_profit_tax;
use crate::domain::format::{money, num};
use crate::model::policy::ClosingPolicy;
use engine::closing::gl::{acc, end_of, net_or_zero};
use engine::platform::closing::StepKind;

pub struct DeferredTax;

/// The revaluation surplus of non-current assets (Інструкція № 291, субрахунок 411): the
/// equity account of the deferred tax of a revaluation (НП(С)БО 17 п. 4 абз. 4).
const REVALUATION_SURPLUS: &str = engine::acc::FIXED_ASSET_REVALUATION.code();
/// Equity accounts of the revaluation of non-current assets (411, 412) and the asset and
/// depreciation accounts that they correspond with (10–13; НП(С)БО 7 п. 19, 20, НП(С)БО 8): the
/// same correspondence as in line 2400 of form № 2.
const REVALUATION_ACCOUNTS: [&str; 2] = ["411", "412"];
const NON_CURRENT_ACCOUNTS: [&str; 4] = ["10", "11", "12", "13"];
/// Class 4 «Власний капітал і забезпечення зобов'язань»: the deferred tax against it is the tax
/// recognized through equity (НП(С)БО 17 п. 4 абз. 4).
const EQUITY_CLASS: &str = "4";

engine::closing_step_kind!(
    /// The step `closing.deferred_tax` (81).
    pub DeferredTaxStep = "closing.deferred_tax"
);

/// Deferred tax computation on a balance date.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeferredTaxComputation {
    /// Sum of the taxable temporary differences.
    pub taxable: Amount,
    /// Sum of the deductible temporary differences (assets).
    pub deductible: Amount,
    /// Loss carried forward taken as deductible.
    pub losses: Amount,
    /// The rate of the profit tax, written as its fraction (`"0.18"`).
    #[serde(with = "crate::domain::profit_tax::as_fraction")]
    pub rate: Percent,
    /// Required balance of 17.
    pub asset: Amount,
    /// Required balance of 54.
    pub liability: Amount,
    /// Whether the payer applies the tax differences in the year (ПКУ пп. 134.1.1): without
    /// them there is no temporary difference (the tax base equals the carrying amount).
    pub apply_differences: bool,
}

/// The part of the year's change of 17 / 54 recognized through equity (НП(С)БО 17 п. 4 абз. 4).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EquityPart {
    /// `S`: the net revaluation of the year — credit minus debit of 411/412 against 10–13 (zero
    /// without the tax differences).
    pub revaluation: Amount,
    /// `T = S × rate`: the tax of the revaluation of the year.
    pub tax: Amount,
    /// `M`: the net increase of the liability already posted in the year against class 4
    /// (Дт 4x Кт 54 − Дт 54 Кт 4x − (Дт 17 Кт 4x − Дт 4x Кт 17)).
    pub posted: Amount,
    /// The change of 54 the step posts through 411: `+` Дт 411 Кт 54, `−` Дт 54 Кт 411.
    pub liability: Amount,
    /// The change of 17 the step posts through 411: `−` Дт 411 Кт 17 (only the reversal of a
    /// payer without the differences).
    pub asset: Amount,
}

/// Net credit − debit of `account` against the accounts under `corr` for `from..=to`.
fn net_credit_against(
    ctx: &ReadCtx<'_>,
    org: &Id,
    account: &str,
    corr: &[&str],
    from: Date,
    to: Date,
) -> Result<Amount> {
    if ctx.account(account)?.is_none() {
        return Ok(Amount::ZERO);
    }
    Ok(ctx
        .corr_turnovers(org, account, from, to)?
        .iter()
        .filter(|r| corr.iter().any(|c| r.corr.starts_with(c)))
        .map(|r| r.cr - r.dr)
        .sum())
}

/// The amount `wanted` limited to `0..=limit` (no part when either is not positive).
fn capped(wanted: Amount, limit: Amount) -> Amount {
    if wanted.is_positive() && limit.is_positive() {
        wanted.min(limit)
    } else {
        Amount::ZERO
    }
}

/// The part of the change of 17 / 54 that goes through equity at the end of `period` (a December),
/// given the balances `have_asset` / `have_liability` (positive) before the step and the required
/// balances of `c` (НП(С)БО 17 п. 4 абз. 1, пп. 4.1, абз. 4).
pub fn equity_part(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
    c: &DeferredTaxComputation,
    have_asset: Amount,
    have_liability: Amount,
) -> Result<EquityPart> {
    let to = period.last_day();
    let equity = [EQUITY_CLASS];
    if !c.apply_differences {
        // Without temporary differences (ПКУ пп. 134.1.1 абз. 8, НП(С)БО 17 п. 3), a balance
        // created through equity since the start of the books goes back the same way, and the rest
        // through 981.
        let from = kernel::dates::FIRST_ACCEPTED;
        let through_equity_54 =
            net_credit_against(ctx, org, acc::DEFERRED_TAX_LIABILITY, &equity, from, to)?;
        let through_equity_17 =
            -net_credit_against(ctx, org, acc::DEFERRED_TAX_ASSET, &equity, from, to)?;
        return Ok(EquityPart {
            liability: -capped(through_equity_54, have_liability - c.liability),
            asset: -capped(through_equity_17, have_asset - c.asset),
            ..Default::default()
        });
    }
    let from = kernel::dates::first_day_of_year(to);
    let mut revaluation = Amount::ZERO;
    for account in REVALUATION_ACCOUNTS {
        revaluation += net_credit_against(ctx, org, account, &NON_CURRENT_ACCOUNTS, from, to)?;
    }
    // To the kopeck, as the balances of the step (НП(С)БО 17 п. 4 абз. 4: «на розраховану з цієї
    // операції суму податку»).
    let tax = revaluation.percent(c.rate, Rounding::Kopeck);
    let posted = net_credit_against(ctx, org, acc::DEFERRED_TAX_LIABILITY, &equity, from, to)?
        + net_credit_against(ctx, org, acc::DEFERRED_TAX_ASSET, &equity, from, to)?;
    Ok(EquityPart {
        revaluation,
        tax,
        posted,
        liability: tax - posted,
        asset: Amount::ZERO,
    })
}

/// Whether the deferred tax applies to an organization on a date. It applies to a payer of the
/// profit tax (the general system on the date) that compiles the full statements (НП(С)БО 1):
/// НП(С)БО 17 п. 2 binds it, and no option of the policy turns it off. The simplified statements of
/// НП(С)БО 25 show the current tax only.
pub fn applies(ctx: &ReadCtx<'_>, org: &Id, date: Date) -> Result<bool> {
    // The set of the statements of the year comes from its one provider, not from the undated card.
    let full = engine::year_frame::category::of_year(ctx, org, kernel::Year::of(date))?.framework()
        == Some(ReportingFramework::Full);
    if !full {
        return Ok(false);
    }
    // The tax system on the date comes from the dated tax profile, not from the card.
    Ok(engine::tax_profile::profile_on(ctx, org, date)?
        .tax_system()
        .is_general())
}

/// Computes the deferred tax at the end of `period` (a December).
pub fn compute_deferred_tax(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
) -> Result<DeferredTaxComputation> {
    let date = period.last_day();
    let current = compute_profit_tax(ctx, org, period)?;
    let policy = ClosingPolicy::for_org(ctx, org, date)?;
    let mut c = DeferredTaxComputation {
        rate: PROFIT_TAX_RATE.on(ctx, date)?,
        apply_differences: current.regime.apply_differences,
        ..Default::default()
    };
    if current.regime.apply_differences
        && let Some(assets) = ctx.port::<dyn engine::ports::AssetTaxes>()
    {
        for row in assets.tax_bases(ctx, org, date)? {
            let diff = row.carrying_amount - row.tax_base;
            if diff.is_positive() {
                c.taxable += diff;
            } else {
                c.deductible -= diff;
            }
        }
    }
    if policy.deferred_tax_on_losses {
        c.losses = current.loss_carried_forward;
    }
    // To the kopeck, the general rounding of an amount (НП(С)БО 17 п. 11, 13: the deferred tax =
    // the temporary differences × the rate).
    c.asset = (c.deductible + c.losses).percent(c.rate, Rounding::Kopeck);
    c.liability = c.taxable.percent(c.rate, Rounding::Kopeck);
    Ok(c)
}

/// The content of the entries of the deferred tax through equity.
const EQUITY_CONTENT: &str = "Відстрочений податок з дооцінки (уцінки) необоротних активів — через капітал у дооцінках (НП(С)БО 17 п. 4)";

/// A change with its sign («+1 350,00 грн», «−1 998,00 грн», «0,00 грн»).
fn signed(a: Amount) -> String {
    if a.is_positive() {
        format!("+{}", money(a))
    } else if a.is_negative() {
        format!("−{}", money(-a))
    } else {
        money(a)
    }
}

/// The part of the diagnostic about the change through equity.
fn equity_text(c: &DeferredTaxComputation, eq: &EquityPart) -> String {
    if c.apply_differences {
        format!(
            "через капітал у дооцінках зобов'язання {} (операції року з дооцінки (уцінки) {} × {} = {}, уже проведено {})",
            signed(eq.liability),
            money(eq.revaluation),
            super::percent(c.rate),
            money(eq.tax),
            money(eq.posted)
        )
    } else {
        format!(
            "без податкових різниць: сальдо, утворене через капітал, повернуто через капітал у дооцінках — зобов'язання {}, актив {}",
            signed(eq.liability),
            signed(eq.asset)
        )
    }
}

impl ClosingStep for DeferredTax {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        DeferredTaxStep::CODE
    }

    fn label(&self) -> &str {
        "Відстрочені податкові активи і зобов'язання"
    }

    fn order(&self) -> u32 {
        81
    }

    fn posts_to(&self) -> &[&str] {
        &[
            acc::PROFIT_TAX_EXPENSE,
            acc::DEFERRED_TAX_ASSET,
            acc::DEFERRED_TAX_LIABILITY,
            REVALUATION_SURPLUS,
        ]
    }

    fn scope(&self) -> StepScope {
        StepScope::YearEnd
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let read = cx.read();
        let organization = read.catalog_item_of(Organization::CODE, org)?;
        if engine::core_catalogs::OrgKind::of(&organization)? == engine::core_catalogs::OrgKind::Fop
            || !applies(&read, org, period.last_day())?
        {
            return Ok(StepOutcome::skipped());
        }
        if read
            .tax_regime(org, period.last_day())?
            .special_conditions()
        {
            // A resident on the special conditions has no tax on the financial result, so it has no
            // temporary differences of П(С)БО 17 to recognize (no transition is applied to the
            // balances recognized earlier; unverified).
            let mut out = StepOutcome::skipped();
            out.diagnostics.push(Diagnostic::from(Notice::new(ClosingNotice::DeferredTaxDiiaCitySpecial,
                "Резидент Дія Сіті на особливих умовах: відстрочені податки з фінансового результату не визнаються")));
            return Ok(out);
        }
        let c = compute_deferred_tax(&read, org, period)?;
        let at = end_of(period);
        let have_asset = net_or_zero(&read, org, acc::DEFERRED_TAX_ASSET, at)?;
        let have_liability = -net_or_zero(&read, org, acc::DEFERRED_TAX_LIABILITY, at)?;
        let eq = equity_part(&read, org, period, &c, have_asset, have_liability)?;
        let mut out = StepOutcome::default();
        // Through equity first (НП(С)БО 17 п. 4 абз. 4), the rest of the change through 981 (п. 4
        // абз. 1).
        if eq.liability.is_positive() {
            out.movements.entry(
                GlEntry::between(
                    engine::acc::FIXED_ASSET_REVALUATION.account(),
                    engine::acc::DEFERRED_TAX_LIABILITIES.account(),
                    eq.liability,
                )
                .content(EQUITY_CONTENT),
            );
        } else if eq.liability.is_negative() {
            out.movements.entry(
                GlEntry::between(
                    engine::acc::DEFERRED_TAX_LIABILITIES.account(),
                    engine::acc::FIXED_ASSET_REVALUATION.account(),
                    -eq.liability,
                )
                .content(EQUITY_CONTENT),
            );
        }
        if eq.asset.is_negative() {
            out.movements.entry(
                GlEntry::between(
                    engine::acc::FIXED_ASSET_REVALUATION.account(),
                    engine::acc::DEFERRED_TAX_ASSETS.account(),
                    -eq.asset,
                )
                .content(EQUITY_CONTENT),
            );
        }
        let d_asset = c.asset - have_asset - eq.asset;
        if d_asset.is_positive() {
            out.movements.entry(
                GlEntry::between(
                    engine::acc::DEFERRED_TAX_ASSETS.account(),
                    engine::acc::INCOME_TAX_ORDINARY.account(),
                    d_asset,
                )
                .content("Збільшення відстроченого податкового активу (НП(С)БО 17)"),
            );
        } else if d_asset.is_negative() {
            out.movements.entry(
                GlEntry::between(
                    engine::acc::INCOME_TAX_ORDINARY.account(),
                    engine::acc::DEFERRED_TAX_ASSETS.account(),
                    -d_asset,
                )
                .content("Зменшення відстроченого податкового активу (НП(С)БО 17)"),
            );
        }
        let d_liability = c.liability - have_liability - eq.liability;
        if d_liability.is_positive() {
            out.movements.entry(
                GlEntry::between(
                    engine::acc::INCOME_TAX_ORDINARY.account(),
                    engine::acc::DEFERRED_TAX_LIABILITIES.account(),
                    d_liability,
                )
                .content("Збільшення відстроченого податкового зобов'язання (НП(С)БО 17)"),
            );
        } else if d_liability.is_negative() {
            out.movements.entry(
                GlEntry::between(
                    engine::acc::DEFERRED_TAX_LIABILITIES.account(),
                    engine::acc::INCOME_TAX_ORDINARY.account(),
                    -d_liability,
                )
                .content("Зменшення відстроченого податкового зобов'язання (НП(С)БО 17)"),
            );
        }
        out.diagnostics.push(Diagnostic::from(Notice::new(ClosingNotice::DeferredTaxComputed,
            // For a loss, the base of the asset is the negative object of taxation (the tax loss
            // before the income of the deferred tax), not the net loss after it (the net loss would
            // give 15 188,66 × 18 % instead of 18 522,76 × 18 %).
            format!(
                "Відстрочений податок на 31.12.{}: тимчасові різниці, що підлягають оподаткуванню, {}; що підлягають вирахуванню, {}; від'ємне значення об'єкта оподаткування, що переноситься, {} (податковий збиток до оподаткування, а не чистий збиток після доходу з податку; НП(С)БО 17 п. 13); актив ({} + {}) × {} = {} (було {}), зобов'язання {} × {} = {} (було {}); {}; через витрати (дохід) з податку на прибуток: актив {}, зобов'язання {}",
                period.year(),
                money(c.taxable),
                money(c.deductible),
                num(c.losses),
                num(c.deductible),
                num(c.losses),
                super::percent(c.rate),
                money(c.asset),
                money(have_asset),
                num(c.taxable),
                super::percent(c.rate),
                money(c.liability),
                money(have_liability),
                equity_text(&c, &eq),
                signed(d_asset),
                signed(d_liability)
            ))));
        out.skipped = out.movements.is_empty();
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reversal_through_equity_is_capped_by_the_balance() {
        let a = |s: &str| -> Amount { s.parse().unwrap() };
        // 54 created through equity 4 320, balance 7 720 (opening 3 400 included): 4 320 back
        assert_eq!(capped(a("4320"), a("7720")), a("4320"));
        // The balance partly decreased through 981 before: no more than the balance.
        assert_eq!(capped(a("4320"), a("1000")), a("1000"));
        // Nothing goes through equity, or there is nothing to reverse.
        assert_eq!(capped(a("0"), a("7720")), Amount::ZERO);
        assert_eq!(capped(a("-500"), a("7720")), Amount::ZERO);
        assert_eq!(capped(a("4320"), a("0")), Amount::ZERO);
    }

    #[test]
    fn signed_changes() {
        let a = |s: &str| -> Amount { s.parse().unwrap() };
        assert!(signed(a("1350")).starts_with('+'));
        assert!(signed(a("-1998")).starts_with('−'));
        assert!(!signed(Amount::ZERO).starts_with(['+', '−']));
    }
}
