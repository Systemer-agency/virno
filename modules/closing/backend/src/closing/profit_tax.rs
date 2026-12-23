//! `closing.profit_tax` (80): profit tax for the quarter (or the year, by the accounting policy),
//! cumulative from the beginning of the year (ПКУ ст. 137): tax = object of taxation × rate − tax
//! accrued earlier in the year. Posted as Дт 981 Кт 641 (subconto «Податок на прибуток»); a
//! negative difference (a loss after a profitable quarter) is a reversal (сторно) of the same
//! entry.
//!
//! The object of taxation is built as in the return J0100130 ([`compute_profit_tax`]):
//! 1. the financial result before taxation: line 2290 of form 2-м for the year to date (класи 7 і 9
//!    без 98 і без закриття на 79);
//! 2. tax differences (ПКУ ст. 138), only when the policy says so (`applyTaxDifferences`). The
//!    accounting depreciation and the accounting residual value of fixed assets sold or liquidated
//!    are added back; the tax depreciation and their tax residual value are subtracted (пп. 138.1,
//!    138.2). The figures come from the assets module (the port `engine::ports::AssetTaxes`), which
//!    owns the asset data. From the same port (`AssetTaxes::revaluation_differences`): the
//!    write-down (уцінка) and impairment losses of fixed and intangible assets included in the
//!    expenses are added back, and their revaluation within the earlier write-down and the reversal
//!    of the impairment are subtracted (п. 138.1 абз. 3, п. 138.2 абз. 4, 5). This covers only the
//!    assets that are fixed assets of ПКУ пп. 14.1.138 or intangible assets by the tax group of the
//!    card, not by the account. Then come the differences of reserves and provisions (ПКУ ст. 139)
//!    from the ledger ([`ReserveTaxDifferences`]). The expenses on forming the reserve for doubtful
//!    debts (Кт 38 against expenses, step 46) are added back, and its release to income (Дт 38
//!    Кт 71) is subtracted (пп. 139.2.1, 139.2.2). The expenses on forming provisions for future
//!    expenses (Кт 47 against expenses) are added back; the expenses covered from them and the
//!    decrease of a provision released to income (Дт 47 Кт 71x) are subtracted (пп. 139.1.1,
//!    139.1.2 абз. 2, 3), except for the provisions for vacations and other payments related to the
//!    remuneration of employees (471, 477), which пп. 139.1.1 excludes. Finally, for a Дія Сіті
//!    resident on the general conditions, there are the purchases from single tax payers above 20%
//!    of the expenses of the previous year (пп. 140.5.17, РІ 3.1.15, [`single_tax_purchases`]);
//! 3. the negative object of taxation of previous years (п. 140.4.4). It always applies, also to
//!    payers with income ≤ 40 млн грн who do not apply the differences (пп. 134.1.1). A large
//!    taxpayer (the status «Податковий статус», пп. 14.1.24) deducts 50% of the loss not covered on
//!    1 January (п. 140.4.4 абз. 2–4, п. 4-2 підрозд. 4 розд. XX); the rest is carried forward. A
//!    loss not above 10% of the positive object of the period computed without it is deducted in
//!    full (п. 140.4.4 абз. 5). See [`crate::queries::tax_losses`].
//!
//! The tax is that of the return in whole hryvnias, rounded half away from zero. The form of наказ
//! Мінфіну № 897 names only the unit «грн»; the whole hryvnias come from the format of the DPS
//! J0100130 (`DGdecimal0`) and from the position of the DPS, ЗІР 102.20.02 № 29725: «у гривнях без
//! копійок з відповідним округленням за загальновстановленими правилами». Line 06 =
//! round(round(line 04) × rate). So the accrual on 641 equals the declared liability to be paid
//! (ПКУ п. 57.1) and leaves no kopecks after the payment.
//!
//! The reporting period and the differences come from [`crate::queries::profit_tax_regime`]: above
//! 40 млн грн of income of the previous year, the law makes the period a quarter and the
//! differences mandatory whatever the policy says. An individual entrepreneur
//! (`organization.kind = fop`) is not a payer of the profit tax under any tax system (ПКУ п. 133.1
//! names legal entities).
//!
//! A Дія Сіті resident on the special conditions on the last day of the period is taxed not on the
//! financial result but on the operations equated to the withdrawal of capital (п. 141.10,
//! п. 141.91 ПКУ, unverified). The step accrues nothing, explains why and shows the tax on
//! withdrawn capital of the year to date, which the documents `closing.capital_withdrawal` accrue
//! on their dates ([`crate::queries::capital_tax`]). Their entries on 98 (source
//! `closing.capital_withdrawal_tax`) are not the profit tax accrued earlier in the year.

use crate::documents::bad_debt_writeoff::WriteoffSource;
use crate::model::norms::{
    DOUBTFUL_DEBT_DIFFERENCES, LARGE_PAYER_FULL_LOSS_LIMIT, LARGE_PAYER_LOSS_SHARE,
    PROFIT_TAX_RATE, SINGLE_TAX_PURCHASES_SHARE,
};
use crate::registers::dividend_advance::{AdvanceOp, DIVIDEND_ADVANCE, DividendAdvanceRecord};
use crate::rules::notices::ClosingNotice;
use engine::kinds::Tax;
use engine::notice::{Notice, NoticeCatalog};
use engine::prelude::*;
use engine::typed::Kind;
use engine::typed::RegisterRecord as _;
use kernel::{Percent, Rounding, Share};
use serde::Serialize;

use crate::domain::format::{money, tax_period_label};
use crate::domain::profit_tax::{
    LargePayerLimits, TaxBadDebt, WrittenOffAgainst, bad_debt_difference, losses_deducted, percent,
};
use crate::ports::income_statement;
use crate::queries::profit_tax_regime::{ProfitTaxRegime, regime};
use crate::queries::single_tax::{self, ExpensesBasis};
use crate::queries::tax_losses::{LossSource, prior_tax_losses};
use crate::regforms::j0100130::return_values;
use engine::closing::gl::{acc, net_credit_turnover_excluding};
use engine::platform::closing::StepKind;
use regforms::forms::Dec0;

pub struct ProfitTax;

engine::closing_step_kind!(
    /// The step `closing.profit_tax` (80).
    pub ProfitTaxStep = "closing.profit_tax"
);

/// Tax differences of fixed assets for the year to date (from the assets module).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ClosingAssetTaxDifferences")]
#[serde(rename_all = "camelCase")]
pub struct AssetTaxDifferences {
    /// Accounting depreciation (increases the result).
    pub accounting_depreciation: Amount,
    /// Tax depreciation (decreases the result).
    pub tax_depreciation: Amount,
    /// Accounting residual value of assets sold or liquidated (increases the result).
    pub disposed_book_value: Amount,
    /// Tax residual value of assets sold or liquidated (decreases the result).
    pub disposed_tax_book_value: Amount,
    /// The write-down (уцінка) and the impairment losses of fixed and intangible assets
    /// included in the expenses (п. 138.1 абз. 3 ПКУ, РІ 1.1.1.1): increase the result.
    pub impairment: Amount,
    /// The revaluation within the write-down earlier included in the expenses (п. 138.2 абз. 4
    /// ПКУ, РІ 1.2.1.1): decreases the result.
    pub revaluation_gain: Amount,
    /// The reversal of the impairment within the losses earlier included in the expenses
    /// (п. 138.2 абз. 5 ПКУ, РІ 1.2.1.2): decreases the result.
    pub impairment_reversal: Amount,
    /// The part of the write-down, the revaluation and the impairment taken for fixed assets by
    /// the account, the entries naming no card (a warning; `AssetTaxes::revaluation_differences`).
    #[serde(skip)]
    #[schemars(skip)]
    pub assumed_without_card: Amount,
    /// The accounts of `assumed_without_card`.
    #[serde(skip)]
    #[schemars(skip)]
    pub assumed_accounts: Vec<String>,
    /// The write-down and the impairment of assets that are not fixed assets of ПКУ пп. 14.1.138
    /// nor intangible assets: no difference (an explanation).
    #[serde(skip)]
    #[schemars(skip)]
    pub outside_impairment: Amount,
    /// The revaluation and the reversal of the impairment of such assets.
    #[serde(skip)]
    #[schemars(skip)]
    pub outside_gain: Amount,
    /// The reversals above the limit of п. 138.2 абз. 4, 5 ПКУ by object (a warning).
    #[serde(skip)]
    #[schemars(skip)]
    pub excesses: Vec<engine::ports::ReversalExcess>,
    /// The write-down and the revaluation of investment property (100) through 975 / 746 (a
    /// warning).
    #[serde(skip)]
    #[schemars(skip)]
    pub investment_property_revaluation: Amount,
    /// The figures by tax group (the appendix АМ, [`crate::regforms::j0110630`]); empty when
    /// the provider of the port gives no breakdown.
    #[serde(skip)]
    #[schemars(skip)]
    pub groups: Vec<engine::ports::TaxGroupFigures>,
}

impl AssetTaxDifferences {
    pub fn increase(&self) -> Amount {
        self.accounting_depreciation + self.disposed_book_value + self.impairment
    }

    pub fn decrease(&self) -> Amount {
        self.tax_depreciation
            + self.disposed_tax_book_value
            + self.revaluation_gain
            + self.impairment_reversal
    }

    /// `increase − decrease`: the change of the financial result.
    pub fn net(&self) -> Amount {
        self.increase() - self.decrease()
    }
}

/// The difference of пп. 140.5.17 ПКУ for the year to date.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ClosingSingleTaxPurchases")]
#[serde(rename_all = "camelCase")]
pub struct SingleTaxPurchases {
    /// The organization is a Дія Сіті resident on the general conditions and the rule is in
    /// force (the parameter has a value).
    pub applies: bool,
    /// Value of the purchases from single tax payers (credit of 63, 685 against anything but
    /// cash, VAT and the opening balances, by counterparties with `taxSystem = SINGLE_*`).
    pub purchases: Amount,
    /// Expenses of any activity (line 2285 of form 2-м) of the previous year, or of the current
    /// year for a legal entity registered in it; `None` if unknown (`expensesSource = UNKNOWN`).
    pub expenses: Option<Amount>,
    /// Where [`SingleTaxPurchases::expenses`] come from.
    pub expenses_source: ExpensesBasis,
    #[schemars(with = "Decimal")]
    pub share: Share,
    /// `expenses × share`; `None` when the expenses are unknown.
    pub limit: Option<Amount>,
    /// `max(0, purchases − limit)`: increases the result (РІ 3.1.15); zero when the limit is
    /// unknown.
    pub excess: Amount,
    /// The limit is unknown and the purchases are not zero: the text of the warning.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
    /// The books start after 1 January: the purchases before that day are not in the program.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub books_from: Option<Date>,
    /// The year of the computation (the texts name the year of the expenses).
    #[serde(skip)]
    #[schemars(skip)]
    pub year: i32,
}

/// The difference of пп. 140.5.17 ПКУ: «на суму вартості майна, робіт, послуг (крім роялті),
/// придбаного … резидентом Дія Сіті — платником податку на прибуток підприємств на загальних
/// підставах у платників єдиного податку протягом податкового (звітного) року, в розмірі, що
/// перевищує 20 відсотків суми витрат від будь-якої діяльності, визначених за показниками Звіту про
/// фінансові результати … за попередній річний звітний період». The purchases and the limit come
/// from [`crate::queries::single_tax`] (one function with the base of пп. 141.9¹.2.12). A legal
/// entity «зареєстровані протягом звітного (податкового) року (новостворені)» takes the expenses of
/// the current year (абз. 2), by the date of its registration on the card.
pub fn single_tax_purchases(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<SingleTaxPurchases> {
    let mut out = SingleTaxPurchases::default();
    let Some((share, _)) = SINGLE_TAX_PURCHASES_SHARE.version(ctx, to)? else {
        return Ok(out);
    };
    if !ctx.tax_regime(org, to)?.general_resident() {
        return Ok(out);
    }
    out.applies = true;
    out.share = share;
    out.year = kernel::Year::of(to).get();
    out.purchases = single_tax::settlements(ctx, org, from, to)?.purchases;
    out.books_from = single_tax::books_after(ctx, org, from)?;
    let limit = single_tax::limit(ctx, org, share, from, to)?;
    out.expenses = limit.expenses;
    out.expenses_source = limit.basis;
    out.limit = limit.limit;
    out.excess = limit.excess(out.purchases);
    out.warning = limit.unknown_text(out.year, out.purchases, "придбань (пп. 140.5.17 ПКУ)");
    Ok(out)
}

/// Reserve for doubtful debts (Наказ 291).
const DOUBTFUL_RESERVE: &str = engine::acc::DOUBTFUL_DEBTS_PROVISION.code();
/// Expense account of doubtful and bad debts.
const DOUBTFUL_EXPENSE: &str = engine::acc::BAD_DEBTS.code();
/// Provisions (забезпечення).
const PROVISIONS: &str = engine::acc::PROVISIONS.code();
/// Provisions for vacations (471) and for material incentives (477): payments related to the
/// remuneration of employees, which create no tax difference (пп. 139.1.1 ПКУ excludes them).
const PAYROLL_PROVISIONS: [&str; 2] = ["471", "477"];

/// Expense accounts: production costs (23), expenses by elements (class 8) and by function (class
/// 9). When the corresponding account of a reserve or a provision is one of these, the amount is
/// its expense; any other account of class 2 is inventory (Дт 473 Кт 201: materials used for a
/// warranty repair at the expense of the provision).
fn is_expense(corr: &str) -> bool {
    corr.starts_with(engine::acc::PRODUCTION.code())
        || corr.starts_with('8')
        || corr.starts_with('9')
}

/// Receivable accounts a bad debt is written off from (34, 36, 37).
fn is_receivable(corr: &str) -> bool {
    corr.starts_with(engine::acc::SHORT_TERM_BILLS_RECEIVED.code())
        || corr.starts_with(engine::acc::CUSTOMERS.code())
        || corr.starts_with(engine::acc::OTHER_DEBTORS_GROUP.code())
}

/// Income accounts (class 7): a reserve or a provision released to income.
fn is_income(corr: &str) -> bool {
    corr.starts_with('7')
}

/// Tax differences of reserves and provisions for the year to date (ПКУ ст. 139), from the
/// turnovers of 38 and 47 by corresponding account. Amounts keep the sign of storno entries:
/// a red storno of the formation reduces the formation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ClosingReserveTaxDifferences")]
#[serde(rename_all = "camelCase")]
pub struct ReserveTaxDifferences {
    /// Expenses on forming provisions for future expenses, except the payroll provisions
    /// (Кт 472–478 against expenses; пп. 139.1.1, РІ 2.1.1): increase the result.
    pub provisions_formed: Amount,
    /// Expenses covered from such provisions (Дт 472–478 against anything but expenses and
    /// income; пп. 139.1.2 абз. 2, РІ 2.2.1): decrease the result.
    pub provisions_used: Amount,
    /// Expenses on forming the reserve for doubtful debts (Кт 38 against expenses, Дт 944 Кт 38;
    /// пп. 139.2.1, РІ 2.1.2): increase the result.
    pub doubtful_formed: Amount,
    /// Release of the reserve for doubtful debts to income (Дт 38 Кт 719; пп. 139.2.2, РІ 2.2.2):
    /// decreases the result.
    pub doubtful_released: Amount,
    /// The decrease of provisions of 472–478 released to income (Дт 47 Кт 71x): «на суму
    /// коригування (зменшення) забезпечень … на яку збільшився фінансовий результат до
    /// оподаткування» (пп. 139.1.2 абз. 3 ПКУ, ред. Закону № 1797-VIII), РІ 2.2.1 together
    /// with [`Self::provisions_used`]: decreases the result.
    pub provisions_released: Amount,
    /// Write-offs of bad debts above the reserve by the acts «Списання безнадійної дебіторської
    /// заборгованості» (пп. 139.2.1 абз. 3, РІ 2.1.3; the edition by date is
    /// [`crate::model::norms::DOUBTFUL_DEBT_DIFFERENCES`]): they increase the result.
    pub written_off_over_reserve: Amount,
    /// Written-off debts that meet пп. 14.1.11, including those written off at the expense of the
    /// reserve, by the same acts (пп. 139.2.2 ред. Закону № 1797-VIII, РІ 2.2.3): they decrease the
    /// result.
    pub written_off_bad: Amount,
    /// Not computed: receivables written off to expenses outside the reserve (Дт 944 against
    /// anything but 38) without an act «Списання безнадійної дебіторської заборгованості». The
    /// difference of пп. 139.2.1 / 139.2.2 depends on whether the debt is bad by пп. 14.1.11,
    /// which the ledger does not say.
    pub written_off_directly: Amount,
    /// Not computed: receivables written off at the expense of the reserve (Дт 38 Кт 34–37) without
    /// such an act, because the decrease of пп. 139.2.2 needs to know whether the debt meets
    /// пп. 14.1.11.
    pub written_off_reserve_manually: Amount,
}

impl ReserveTaxDifferences {
    pub fn increase(&self) -> Amount {
        self.provisions_formed + self.doubtful_formed + self.written_off_over_reserve
    }

    pub fn decrease(&self) -> Amount {
        self.provisions_decrease() + self.doubtful_released + self.written_off_bad
    }

    /// РІ 2.2.1: the expenses covered from provisions and the decrease of provisions released to
    /// income (пп. 139.1.2 абз. 2, 3 ПКУ).
    pub fn provisions_decrease(&self) -> Amount {
        self.provisions_used + self.provisions_released
    }

    /// `increase − decrease`: the change of the financial result.
    pub fn net(&self) -> Amount {
        self.increase() - self.decrease()
    }
}

/// Differences of reserves and provisions for `from..=to` from the ledger (ПКУ ст. 139).
pub fn reserve_tax_differences(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<ReserveTaxDifferences> {
    let mut d = ReserveTaxDifferences::default();
    if ctx.account(DOUBTFUL_RESERVE)?.is_some() {
        for r in ctx.corr_turnovers(org, DOUBTFUL_RESERVE, from, to)? {
            if is_expense(&r.corr) {
                d.doubtful_formed += r.cr - r.dr;
            } else if is_income(&r.corr) {
                d.doubtful_released += r.dr - r.cr;
            }
        }
    }
    if ctx.account(PROVISIONS)?.is_some() {
        for r in ctx.corr_turnovers(org, PROVISIONS, from, to)? {
            if PAYROLL_PROVISIONS.contains(&r.account.as_str())
                || r.corr.starts_with(PROVISIONS)
                || r.corr.is_empty()
            {
                continue;
            }
            if is_expense(&r.corr) {
                d.provisions_formed += r.cr - r.dr;
            } else if is_income(&r.corr) {
                d.provisions_released += r.dr - r.cr;
            } else {
                d.provisions_used += r.dr - r.cr;
            }
        }
    }
    // For the acts of the write-off of bad debts, the edition of пп. 139.2 is the one on the date
    // of each act.
    let (mut by_act_expense, mut by_act_reserve) = (Amount::ZERO, Amount::ZERO);
    for w in crate::documents::bad_debt_writeoff::written_off(ctx, org, from, to)? {
        let against = match w.source {
            WriteoffSource::Reserve => {
                by_act_reserve += w.amount;
                WrittenOffAgainst::Reserve
            }
            WriteoffSource::Expense => {
                by_act_expense += w.amount;
                WrittenOffAgainst::Expenses
            }
        };
        let tax_bad = if w.sign.is_bad() {
            TaxBadDebt::Meets
        } else {
            TaxBadDebt::DoesNot
        };
        // Before the first edition (01.01.2015), the program knows no write-off difference.
        let Some((edition, _)) = DOUBTFUL_DEBT_DIFFERENCES.version(ctx, w.date)? else {
            continue;
        };
        let (up, down) = bad_debt_difference(edition, against, tax_bad, w.amount);
        d.written_off_over_reserve += up;
        d.written_off_bad += down;
    }
    if ctx.account(DOUBTFUL_EXPENSE)?.is_some() {
        let expensed: Amount = ctx
            .corr_turnovers(org, DOUBTFUL_EXPENSE, from, to)?
            .iter()
            // The reserve itself and the closing to 79 are not write-offs.
            .filter(|r| !r.corr.starts_with(DOUBTFUL_RESERVE) && !is_income(&r.corr))
            .map(|r| r.dr - r.cr)
            .sum();
        d.written_off_directly = expensed - by_act_expense;
    }
    if ctx.account(DOUBTFUL_RESERVE)?.is_some() {
        // Дт 38 Кт 34–37: a write-off at the expense of the reserve (not the moves between the
        // articles of 38, not the release to income)
        let against: Amount = ctx
            .corr_turnovers(org, DOUBTFUL_RESERVE, from, to)?
            .iter()
            .filter(|r| is_receivable(&r.corr))
            .map(|r| r.dr - r.cr)
            .sum();
        d.written_off_reserve_manually = against - by_act_reserve;
    }
    Ok(d)
}

/// The limit of the loss carry-forward of a large taxpayer (п. 140.4.4 ПКУ) in a computation.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LargePayerLoss {
    /// The organization is a large taxpayer (50% limit of the loss carry-forward).
    pub large_taxpayer: bool,
    /// A large taxpayer deducts the loss in full: it is not above 10% of the object without it
    /// (п. 140.4.4 абз. 5 ПКУ).
    pub loss_within_ten_percent: bool,
    /// The limits of a large taxpayer in force (the norms of п. 140.4.4 at the end of the period;
    /// `None` if not a large taxpayer or the period is before 2022): the texts of the basis name
    /// their percentages, not numbers from the code.
    #[serde(skip)]
    #[schemars(skip)]
    pub limits: Option<LargePayerLimits>,
}

/// Cumulative profit tax computation for a period end (all amounts year-to-date).
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ClosingProfitTaxComputation")]
#[serde(rename_all = "camelCase")]
pub struct ProfitTaxComputation {
    /// Income per accounting (line 2280 of form 2-м; declaration line 01).
    pub income: Amount,
    /// Expenses per accounting without the profit tax (line 2285; declaration line 02).
    pub expenses: Amount,
    /// Financial result before taxation (line 2290; declaration line 03).
    pub accounting_profit: Amount,
    /// The policy applies the tax differences of ст. 138.
    pub tax_differences: bool,
    /// Tax differences were requested but the assets module that provides them is missing.
    pub tax_differences_unavailable: bool,
    /// Tax differences of fixed assets (zero without `tax_differences`).
    pub assets: AssetTaxDifferences,
    /// Tax differences of reserves and provisions, ст. 139 (zero without `tax_differences`).
    pub reserves: ReserveTaxDifferences,
    /// пп. 140.5.17: purchases of a Дія Сіті resident on the general conditions from single tax
    /// payers (zero without `tax_differences`).
    pub single_tax_purchases: SingleTaxPurchases,
    /// Result after the differences, before the losses of previous years.
    pub result_before_losses: Amount,
    /// Negative object of taxation of previous years not covered on 1 January.
    pub prior_losses: Amount,
    /// Where `prior_losses` comes from.
    pub prior_losses_source: LossSource,
    /// The limit of the loss carry-forward of a large taxpayer (п. 140.4.4 ПКУ); its keys are keys
    /// of the computation too.
    #[serde(flatten)]
    pub large: LargePayerLoss,
    /// Part of `prior_losses` that reduces the result of the year.
    pub losses_deducted: Amount,
    /// Object of taxation (negative: a loss).
    pub taxable_profit: Amount,
    // The rate of the profit tax (ПКУ п. 136.1; the parameter `closing.profit_tax_rate`), written
    // as its fraction (`"0.18"`). It has no doc comment, because that would be a description in the
    // schema of the API.
    #[serde(with = "crate::domain::profit_tax::as_fraction")]
    #[schemars(with = "Decimal")]
    pub rate: Percent,
    /// Object of taxation of the return in whole hryvnias (line 04: rounded lines 02 and 03 РІ).
    pub declared_object: Amount,
    /// Tax due for the year to date, as declared in whole hryvnias (line 06).
    pub tax: Amount,
    /// Tax already accrued earlier in the year.
    pub accrued: Amount,
    /// Entry of this period: `tax − accrued`.
    pub delta: Amount,
    /// Negative value carried to the next year if the year ended here: the negative object of
    /// taxation plus the part of the old loss a large taxpayer could not deduct.
    pub loss_carried_forward: Amount,
    /// Reporting period and differences in force for the year (policy and the 40 млн limit).
    pub regime: ProfitTaxRegime,
    /// The part of the year with the regime of the period (the whole year unless a Дія Сіті
    /// resident changes the regime); the figures are cumulative from `part.from`.
    pub part: crate::queries::capital_tax::RegimePeriod,
}

impl ProfitTaxComputation {
    /// Sum of the differences that change the accounting result (declaration line 03 РІ).
    pub fn differences_total(&self) -> Amount {
        self.assets.net() + self.reserves.net() + self.single_tax_purchases.excess
            - self.losses_deducted
    }
}

/// Tax differences of fixed assets for `from..=to` from the assets module (the port
/// `engine::ports::AssetTaxes`); `None` when the application has no fixed assets. The port only
/// reads.
pub fn asset_tax_differences(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<Option<AssetTaxDifferences>> {
    let Some(assets) = ctx.port::<dyn engine::ports::AssetTaxes>() else {
        return Ok(None);
    };
    let d = assets.depreciation_differences(ctx, org, from, to)?;
    // п. 138.1 абз. 3, п. 138.2 абз. 4, 5 ПКУ: the module of the cards decides by the tax group of
    // the card which write-down is a write-down of a fixed or intangible asset.
    let r = assets.revaluation_differences(ctx, org, from, to)?;
    Ok(Some(AssetTaxDifferences {
        accounting_depreciation: d.accounting_depreciation,
        tax_depreciation: d.tax_depreciation,
        disposed_book_value: d.disposed_book_value,
        disposed_tax_book_value: d.disposed_tax_book_value,
        impairment: r.impairment,
        revaluation_gain: r.revaluation_gain,
        impairment_reversal: r.impairment_reversal,
        assumed_without_card: r.assumed_without_card,
        assumed_accounts: r.assumed_accounts,
        outside_impairment: r.outside_impairment,
        outside_gain: r.outside_gain,
        excesses: r.excesses,
        investment_property_revaluation: r.investment_property_revaluation,
        // For the appendix АМ: the tax depreciation and the balance values by tax group for the
        // same reporting period (from 1 January or the start of the part of the year).
        groups: assets.by_tax_group(ctx, org, from, to)?,
    }))
}

/// Notes on the write-down, revaluation and impairment differences (п. 138.1 абз. 3, п. 138.2
/// абз. 4, 5 ПКУ): a warning for the entries without a card that are taken for fixed assets by
/// their account, and an explanation of the sums of the assets outside the differences
/// (пп. 14.1.138 ПКУ).
fn asset_writedown_notes(a: &AssetTaxDifferences, rate: Percent) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    if !a.assumed_without_card.is_zero() {
        out.push(
            Diagnostic::from(Notice::new(ClosingNotice::ProfitTaxWritedownWithoutCard,
                format!(
                    "Уцінка, дооцінка, втрати від зменшення чи вигоди від відновлення корисності без картки активу (рахунки {}): {}. Податкову групу програма бере з картки; без неї вважає актив основним засобом і враховує суму в різницях п. 138.1, 138.2 ПКУ (рядки 1.1.1.1, 1.2.1.1, 1.2.1.2 додатка РІ)",
                    a.assumed_accounts.join(", "),
                    money(a.assumed_without_card)
                )))
            .cause("Малоцінний необоротний матеріальний актив, актив вартістю до 20 000 грн, бібліотечний фонд чи земельна ділянка не є основним засобом (пп. 14.1.138 ПКУ): різниці за ними не виникають"),
        );
    }
    for x in &a.excesses {
        let object = match &x.card {
            Some(name) => format!("«{name}»"),
            None => format!("за рахунком {}", x.account),
        };
        let within = x.reversal - x.excess - x.cross;
        let opening = "Уцінки й втрати від зменшення корисності до початку обліку в програмі враховано лише з «Введення залишків необоротних активів»";
        if !x.excess.is_zero() {
            let tax = x.excess.percent(rate, Rounding::Kopeck);
            let d = match (x.impairment, x.limit.is_zero()) {
                (true, true) => Diagnostic::from(Notice::new(ClosingNotice::ProfitTaxImpairmentReversalOverLosses,
                    format!(
                        "Вигоди від відновлення корисності {object} {} визнано, хоча невідновлених втрат від зменшення його корисності немає (НП(С)БО 28 п. 4, 18). Фінансовий результат для податку на прибуток на них не зменшено (п. 138.2 ПКУ). {opening}",
                        money(x.reversal)
                    ))).cause("Якщо це дооцінка після уцінки — сторнуйте проводку Кт 742 і проведіть Дт 10x Кт 746: фінансовий результат для податку зменшиться в межах уцінок (п. 138.2 ПКУ)"),
                (true, false) => Diagnostic::from(Notice::new(ClosingNotice::ProfitTaxImpairmentReversalOverLosses,
                    format!(
                        "Вигоди від відновлення корисності {object} {} перевищують невідновлені втрати від зменшення його корисності ({}), на {}. За НП(С)БО 28 п. 4, 18 балансова вартість після відновлення не може перевищувати ту, що була б без попередніх втрат. Фінансовий результат зменшено лише на {} (п. 138.2 ПКУ), {} лишилися в об'єкті оподаткування. {opening}",
                        money(x.reversal), money(x.limit), money(x.excess), money(within), money(x.excess)
                    ))).cause(format!(
                    "Перевірте суму відновлення: зайве сторнуйте з проводки Дт {} Кт 742; якщо об'єкт обліковується за переоціненою вартістю — перевищення проводять як дооцінку на рахунок 411",
                    x.account
                )),
                (false, true) => Diagnostic::from(Notice::new(ClosingNotice::ProfitTaxRevaluationOverWritedowns,
                    format!(
                        "Об'єкт {object} раніше не уцінювали і втрат від зменшення його корисності не визнавали, тому дооцінку {} включають до капіталу в дооцінках (рахунок 411, НП(С)БО 7 п. 19), а не до інших доходів. Фінансовий результат за п. 138.2 ПКУ не зменшено. {opening}",
                        money(x.reversal)
                    ))).cause(format!(
                    "Сторнуйте {} з проводки Дт {} Кт 746 і проведіть Дт {} Кт 411 {} — податок зменшиться на {}. Якщо це не дооцінка (наприклад, оприбуткування лишків), проводку не змінюйте: різниці за нею немає",
                    money(x.excess), x.account, x.account, money(x.excess), money(tax)
                )),
                (false, false) => Diagnostic::from(Notice::new(ClosingNotice::ProfitTaxRevaluationOverWritedowns,
                    format!(
                        "Дооцінка {object} {} перевищує попередні уцінки і втрати від зменшення корисності цього об'єкта, не покриті дооцінками й відновленням корисності ({}), на {}. За НП(С)БО 7 п. 20 перевищення включають до капіталу в дооцінках (рахунок 411), а не до інших доходів. Фінансовий результат зменшено лише на {} (п. 138.2 ПКУ), {} лишилися в об'єкті оподаткування. {opening}",
                        money(x.reversal), money(x.limit), money(x.excess), money(within), money(x.excess)
                    ))).cause(format!(
                    "Сторнуйте {} з проводки Дт {} Кт 746 і проведіть Дт {} Кт 411 {} — податок зменшиться на {}. Якщо це не дооцінка (наприклад, оприбуткування лишків), проводку не змінюйте: різниці за нею немає",
                    money(x.excess), x.account, x.account, money(x.excess), money(tax)
                )),
            };
            out.push(d);
        }
        // A provisional decision: a revaluation within the impairment losses is right in the
        // accounting (НП(С)БО 7 п. 20), but п. 138.2 абз. 4 decreases the result only within the
        // write-downs
        if !x.cross.is_zero() {
            out.push(Diagnostic::from(Notice::new(ClosingNotice::ProfitTaxRevaluationWithinImpairment,
                format!(
                    "Дооцінку {object} {} віднесено до доходів у межах попередніх втрат від зменшення корисності — за НП(С)БО 7 п. 20 це правильно. Фінансовий результат для податку на прибуток на неї не зменшено: п. 138.2 ПКУ зменшує його на дооцінку лише в межах попередніх уцінок, а в межах втрат від зменшення корисності — лише на вигоди від відновлення корисності. Норма допускає й інше прочитання (сукупна межа, як у НП(С)БО 7 п. 20): тоді податок менший на {}, але є ризик донарахування (тимчасове рішення, правило уточнюється). Якщо вартість зросла, бо зникли ознаки зменшення корисності, це відновлення корисності: Дт 131 Кт 742",
                    money(x.cross),
                    money(x.cross.percent(rate, Rounding::Kopeck))
                ))));
        }
    }
    if !a.investment_property_revaluation.is_zero() {
        out.push(Diagnostic::from(Notice::new(ClosingNotice::ProfitTaxInvestmentPropertyRevaluation,
            format!(
                "Уцінка чи дооцінка інвестиційної нерухомості (рахунок 100) через 975 / 746: {}. Інвестиційну нерухомість не переоцінюють: за справедливою вартістю зміни відображають на рахунках 710 / 940, за первісною — лише зменшення й відновлення корисності (НП(С)БО 32 п. 18, 22). Суму враховано в різницях п. 138.1, 138.2 ПКУ як за основним засобом",
                money(a.investment_property_revaluation)
            ))));
    }
    if !(a.outside_impairment.is_zero() && a.outside_gain.is_zero()) {
        out.push(Diagnostic::from(Notice::new(ClosingNotice::ProfitTaxWritedownOutside,
            format!(
                "Уцінка і втрати від зменшення корисності {}, дооцінка і вигоди від відновлення корисності {} активів, що не є основними засобами за пп. 14.1.138 ПКУ (земля, бібліотечні фонди, малоцінні необоротні матеріальні активи, активи до 20 000 грн), у різниці не входять",
                money(a.outside_impairment),
                money(a.outside_gain)
            ))));
    }
    out
}

/// The tax on withdrawn capital debited to 98 by the documents `closing.capital_withdrawal` in
/// `from..=to`: it is not part of the profit tax of ст. 134 accrued earlier in the year.
fn capital_tax_on_98(ctx: &ReadCtx<'_>, org: &Id, from: Date, to: Date) -> Result<Amount> {
    if ctx.account(acc::PROFIT_TAX_EXPENSE)?.is_none() {
        return Ok(Amount::ZERO);
    }
    Ok(ctx
        .account_turnovers(
            org,
            &AccountQuery::new(acc::PROFIT_TAX_EXPENSE)
                .only_source(crate::queries::capital_tax::CAPITAL_TAX_SOURCE),
            from,
            to,
        )?
        .iter()
        .map(|r| r.dr - r.cr)
        .sum())
}

/// The outcome of the step for a Дія Сіті resident on the special conditions: no tax on the
/// financial result (ст. 134 ПКУ does not apply), the tax on withdrawn capital of the year to
/// date for information.
fn special_regime_outcome(read: &ReadCtx<'_>, org: &Id, period: Period) -> Result<StepOutcome> {
    let mut out = StepOutcome::skipped();
    out.diagnostics.push(
        Diagnostic::from(Notice::new(ClosingNotice::ProfitTaxDiiaCitySpecial,
            "Резидент Дія Сіті на особливих умовах: податок з фінансового результату не нараховується"))
        .cause("Об'єкт оподаткування резидента на особливих умовах — операції, прирівняні до виведення капіталу (п. 141.10, п. 135.2 ПКУ), а не фінансовий результат (ст. 134 ПКУ); податкові різниці не застосовуються"),
    );
    let s = crate::queries::capital_tax::summary(read, org, period.last_day())?;
    let by_kind = s
        .kinds
        .iter()
        .map(|k| {
            format!(
                "{} — база {}, податок {}",
                k.label,
                money(k.base),
                money(k.tax)
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    out.diagnostics.push(Diagnostic::from(Notice::new(ClosingNotice::CapitalWithdrawalTaxTotal,
        format!(
            "Податок на виведений капітал з початку {} року: база {}, податок {}{}; сплата — до {} (у строк {}, п. 57.1 ПКУ)",
            period.year(),
            money(s.base),
            money(s.tax),
            if by_kind.is_empty() { String::new() } else { format!(" ({by_kind})") },
            kernel::format_date_ua(s.payment_deadline),
            match (s.loss_of_status_end, s.period) {
                (Some(end), _) => crate::queries::capital_tax::loss_of_status_declaration(end),
                (None, crate::queries::capital_tax::CapitalTaxPeriod::Year) =>
                    format!("декларації за {} рік", period.year()),
                (None, crate::queries::capital_tax::CapitalTaxPeriod::Quarter) => "декларації за квартал".to_string(),
            }
        ))));
    if let Some(text) = crate::queries::capital_tax::regime_year_text(read, org, period.year())? {
        out.diagnostics.push(Diagnostic::from(Notice::new(
            ClosingNotice::ProfitTaxDiiaCityRegimeChanged,
            text,
        )));
    }
    // «Бази ПнВК з обліку»: compares the base of пп. 141.9¹.2.12 ПКУ from the ledger with the
    // operations declared. The tax liability of the object is that of the annual return
    // (п. 137.10.4 ПКУ), so a difference is a warning at the end of the part of the year. With
    // nothing paid and nothing declared, there is nothing to say (as in the notes of the return).
    if let Some(b) = single_tax::payments_base(read, org, period.last_day())?
        && !(b.payments.is_zero() && b.declared.is_zero())
    {
        let part_end = crate::queries::capital_tax::regime_period_of(read, org, period.last_day())?
            .to
            == period.last_day();
        match b.warning() {
            Some(w) if part_end => out.diagnostics.push(
                Diagnostic::from(Notice::new(
                    ClosingNotice::CapitalSingleTaxPaymentsBaseMismatch,
                    w,
                ))
                .cause(b.text()),
            ),
            _ => out.diagnostics.push(Diagnostic::from(Notice::new(
                ClosingNotice::CapitalSingleTaxPaymentsBase,
                b.text(),
            ))),
        }
    }
    Ok(out)
}

/// The profit tax accrued before the start of the books: the turnover of 98 of the document
/// «Обороти до початку обліку», which the income statement of the year includes (the provider of
/// `IncomeStatementTotals` takes the data «до початку обліку» for a period from 1 January). The
/// previous program accrued the tax of those months, so it is tax «нараховано раніше», not tax to
/// accrue again. Zero for a period that the data do not belong to.
fn pre_start_tax(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: chrono::NaiveDate,
    to: chrono::NaiveDate,
) -> Result<Amount> {
    let frame = engine::year_frame::YearFrame::of_date(ctx, org, to)?;
    let Some((first, last)) = frame.pre_start_range() else {
        return Ok(Amount::ZERO);
    };
    if from != first || to < last {
        return Ok(Amount::ZERO);
    }
    let (dr, cr) = frame.pre_start(ctx)?.turnover(acc::PROFIT_TAX_EXPENSE);
    Ok(dr - cr)
}

/// Computes the cumulative profit tax at the end of `period`.
pub fn compute_profit_tax(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
) -> Result<ProfitTaxComputation> {
    let to = period.last_day();
    // For a Дія Сіті resident whose regime changes within the year, the tax period on the general
    // conditions is the part of the year with that regime (cumulative within it, п. 137.4 ПКУ). The
    // financial result of the months on the special conditions is not an object of ст. 134
    // (пп. 137.10.1 ПКУ); see `capital_tax::RegimePeriod`.
    let part = crate::queries::capital_tax::regime_period_of(ctx, org, to)?;
    let from = part.from;
    let is = income_statement::totals(ctx, org, from, to)?;
    let (income, expenses, accounting_profit) = (is.income, is.expenses, is.result_before_tax);
    let regime = regime(ctx, org, period.year())?;
    let (assets, unavailable) = if regime.apply_differences {
        match asset_tax_differences(ctx, org, from, to)? {
            Some(d) => (d, false),
            // Without the assets module there is no difference at all: the accounting
            // depreciation stays in the result (and a warning explains it).
            None => (AssetTaxDifferences::default(), true),
        }
    } else {
        (AssetTaxDifferences::default(), false)
    };
    let reserves = if regime.apply_differences {
        reserve_tax_differences(ctx, org, from, to)?
    } else {
        ReserveTaxDifferences::default()
    };
    // пп. 134.1.1 абз. 4–5: a payer ≤ 40 млн that does not apply the differences skips this one
    // too, because пп. 140.5.17 is not among the exceptions (the negative object of previous years,
    // пп. 140.4.8, пп. 140.5.16, п. 140.6). Scenario:
    // `closing/profit-tax-diia-city-general-single-tax-purchases-no-differences`.
    let single_tax = if regime.apply_differences {
        single_tax_purchases(ctx, org, from, to)?
    } else {
        SingleTaxPurchases::default()
    };
    let result_before_losses =
        accounting_profit + assets.net() + reserves.net() + single_tax.excess;
    // In the general part after the special conditions within the same year, the negative object of
    // the years before them is not used (`capital_tax::LOSSES_SURVIVE_SPECIAL_CONDITIONS`).
    let prior = if !part.special
        && !part.from_year_start()
        && !crate::queries::capital_tax::LOSSES_SURVIVE_SPECIAL_CONDITIONS
    {
        crate::queries::tax_losses::PriorLosses {
            amount: Amount::ZERO,
            source: LossSource::None,
        }
    } else {
        prior_tax_losses(ctx, org, period.year())?
    };
    // A fact of the status «Податковий статус» on the last day of the period, not an option of the
    // policy.
    let large_taxpayer = engine::tax_profile::status_doc::large_taxpayer_on(ctx, org, to)?;
    // п. 140.4.4 абз. 3–5 ПКУ: the limits of a large taxpayer are dated norms (first applied to the
    // periods of 2022, п. 4-2 підрозд. 4 розд. XX); before them there are none.
    let large_limits = if large_taxpayer {
        match (
            LARGE_PAYER_LOSS_SHARE.on(ctx, to)?,
            LARGE_PAYER_FULL_LOSS_LIMIT.on(ctx, to)?,
        ) {
            (Some(share), Some(full_limit)) => Some(LargePayerLimits { share, full_limit }),
            (None, _) | (_, None) => None,
        }
    } else {
        None
    };
    let (losses_deducted, loss_within_ten_percent) =
        losses_deducted(prior.amount, result_before_losses, large_limits);
    let taxable_profit = result_before_losses - losses_deducted;
    let rate = PROFIT_TAX_RATE.on(ctx, to)?;
    // Tax accrued earlier: the debit of 98 against anything but the closing to 79 and the deferred
    // tax (17, 54: step `closing.deferred_tax`, П(С)БО 17), which is not the current tax.
    let accrued = -net_credit_turnover_excluding(
        ctx,
        org,
        acc::PROFIT_TAX_EXPENSE,
        from,
        to,
        &[
            acc::RESULT,
            acc::DEFERRED_TAX_ASSET,
            acc::DEFERRED_TAX_LIABILITY,
        ],
    )? - capital_tax_on_98(ctx, org, from, to)?
        + pre_start_tax(ctx, org, from, to)?;
    // A year (or part of a year) on the special conditions has no object of ст. 134 (пп. 137.10.1
    // ПКУ), so it adds nothing to the negative object. The negative object of the years before it
    // is carried on only by the provisional decision
    // (`capital_tax::LOSSES_SURVIVE_SPECIAL_CONDITIONS`, unverified); by default it is not.
    let loss_carried_forward = if part.special {
        if crate::queries::capital_tax::LOSSES_SURVIVE_SPECIAL_CONDITIONS {
            prior.amount
        } else {
            Amount::ZERO
        }
    } else {
        (-taxable_profit).max_of(Amount::ZERO) + (prior.amount - losses_deducted)
    };
    let mut c = ProfitTaxComputation {
        income,
        expenses,
        accounting_profit,
        tax_differences: regime.apply_differences,
        tax_differences_unavailable: unavailable,
        assets,
        reserves,
        single_tax_purchases: single_tax,
        result_before_losses,
        prior_losses: prior.amount,
        prior_losses_source: prior.source,
        large: LargePayerLoss {
            large_taxpayer,
            loss_within_ten_percent,
            limits: large_limits,
        },
        losses_deducted,
        taxable_profit,
        rate,
        declared_object: Amount::ZERO,
        tax: Amount::ZERO,
        accrued,
        delta: Amount::ZERO,
        loss_carried_forward,
        regime,
        part,
    };
    // The tax of the return: whole-hryvnia lines (наказ Мінфіну № 897), and line 06 = round(max(0,
    // line 04) × rate) is the liability that the payer declares and pays (ПКУ п. 57.1).
    let v = return_values(&c, Dec0::ZERO, rate);
    c.declared_object = Amount::new(v.r004.decimal());
    c.tax = Amount::new(v.r006.decimal());
    c.delta = c.tax - c.accrued;
    Ok(c)
}

/// Explanation of the object of taxation for the diagnostic.
fn basis_text(c: &ProfitTaxComputation) -> String {
    let mut basis = format!(
        "фінансовий результат до оподаткування {}",
        money(c.accounting_profit)
    );
    if c.tax_differences {
        basis.push_str(&format!(
            ", + бухгалтерська амортизація {}, − податкова амортизація {}",
            money(c.assets.accounting_depreciation),
            money(c.assets.tax_depreciation),
        ));
        if !(c.assets.disposed_book_value.is_zero() && c.assets.disposed_tax_book_value.is_zero()) {
            basis.push_str(&format!(
                ", + залишкова вартість ОЗ, що вибули, за бухгалтерським обліком {}, − за податковим обліком {}",
                money(c.assets.disposed_book_value),
                money(c.assets.disposed_tax_book_value),
            ));
        }
        for (amount, text) in [
            (
                c.assets.impairment,
                "+ уцінка і втрати від зменшення корисності основних засобів і нематеріальних активів (п. 138.1 ПКУ)",
            ),
            (
                -c.assets.revaluation_gain,
                "− дооцінка в межах попередньої уцінки (п. 138.2 ПКУ)",
            ),
            (
                -c.assets.impairment_reversal,
                "− відновлення корисності в межах попередніх втрат (п. 138.2 ПКУ)",
            ),
        ] {
            if !amount.is_zero() {
                basis.push_str(&format!(", {text} {}", money(amount.abs())));
            }
        }
        let st = &c.single_tax_purchases;
        if let (false, Some(expenses)) = (st.excess.is_zero(), st.expenses) {
            basis.push_str(&format!(
                ", + придбане в платників єдиного податку {} понад {} від {} ({}) — {} (пп. 140.5.17 ПКУ)",
                money(st.purchases),
                percent(st.share.as_percent()),
                st.expenses_source.text(st.year),
                money(expenses),
                money(st.excess)
            ));
        }
        let r = &c.reserves;
        for (amount, text) in [
            (
                r.doubtful_formed,
                "+ витрати на формування резерву сумнівних боргів (пп. 139.2.1 ПКУ)",
            ),
            (
                -r.doubtful_released,
                "− зменшення резерву сумнівних боргів (пп. 139.2.2 ПКУ)",
            ),
            (
                r.written_off_over_reserve,
                "+ списання безнадійної заборгованості понад резерв (пп. 139.2.1 ПКУ)",
            ),
            (
                -r.written_off_bad,
                "− списана заборгованість з ознаками пп. 14.1.11, зокрема за рахунок резерву (пп. 139.2.2 ПКУ)",
            ),
            (
                r.provisions_formed,
                "+ витрати на формування забезпечень (пп. 139.1.1 ПКУ)",
            ),
            (
                -r.provisions_used,
                "− витрати за рахунок забезпечень (пп. 139.1.2 ПКУ)",
            ),
            (
                -r.provisions_released,
                "− зменшення забезпечень з віднесенням на доходи (пп. 139.1.2 абз. 3 ПКУ)",
            ),
        ] {
            if !amount.is_zero() {
                basis.push_str(&format!(", {text} {}", money(amount.abs())));
            }
        }
    }
    if !c.prior_losses.is_zero() {
        match c.large.limits {
            Some(l) if c.large.loss_within_ten_percent => basis.push_str(&format!(
                ", − від'ємне значення об'єкта оподаткування минулих років {} у повному обсязі: не більше {} об'єкта без його урахування (п. 140.4.4 абз. 5 ПКУ)",
                money(c.losses_deducted),
                l.full_limit.format_ua()
            )),
            Some(l) if c.losses_deducted < c.prior_losses => basis.push_str(&format!(
                ", − {} від'ємного значення об'єкта оподаткування минулих років ({} з {})",
                l.share.format_ua(),
                money(c.losses_deducted),
                money(c.prior_losses)
            )),
            Some(_) | None => basis.push_str(&format!(
                ", − від'ємне значення об'єкта оподаткування минулих років {}",
                money(c.losses_deducted)
            )),
        }
    }
    if c.tax_differences || !c.prior_losses.is_zero() {
        basis.push_str(&format!(
            ", об'єкт оподаткування {}",
            money(c.taxable_profit)
        ));
    }
    basis.push_str(&format!(
        "; рядок 04 декларації в цілих гривнях — {}",
        money(c.declared_object)
    ));
    basis
}

/// Warnings about the parts of ст. 139 ПКУ the ledger cannot compute, for the step, the
/// declaration and the XML package.
pub fn reserve_warnings(c: &ProfitTaxComputation) -> Vec<(ClosingNotice, String)> {
    let mut out = Vec::new();
    if !c.tax_differences {
        return out;
    }
    let r = &c.reserves;
    if !r.written_off_directly.is_zero() {
        out.push((
            ClosingNotice::ProfitTaxBadDebtsWriteOff,
            format!(
                "Дебіторську заборгованість {} списано на витрати (Дт 944) поза резервом сумнівних боргів без документа «Списання безнадійної дебіторської заборгованості»: різницю за пп. 139.2.1 / 139.2.2 ПКУ не враховано",
                money(r.written_off_directly)
            ),
        ));
    }
    if !r.written_off_reserve_manually.is_zero() {
        out.push((
            ClosingNotice::ProfitTaxBadDebtsReserveManual,
            format!(
                "Дебіторську заборгованість {} списано за рахунок резерву сумнівних боргів (Дт 38) без документа «Списання безнадійної дебіторської заборгованості»: зменшення фінансового результату за пп. 139.2.2 ПКУ не враховано",
                money(r.written_off_reserve_manually)
            ),
        ));
    }
    out
}

/// The text of a warning of [`reserve_warnings`] with its action, as the declaration and the
/// package show it (no field of an action there).
pub fn reserve_remark(code: ClosingNotice, text: &str) -> String {
    // saturate: every code of reserve_warnings has an action in the catalogue
    format!("{text}. {}", code.spec().fix.how().unwrap_or_default())
}

impl ClosingStep for ProfitTax {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        ProfitTaxStep::CODE
    }

    fn label(&self) -> &str {
        "Нарахування податку на прибуток"
    }

    fn order(&self) -> u32 {
        80
    }

    fn scope(&self) -> StepScope {
        StepScope::QuarterEnd
    }

    fn posts_to(&self) -> &[&str] {
        &[acc::PROFIT_TAX_EXPENSE, acc::TAXES]
    }

    /// The register of the credit of the advance payments on the dividends.
    fn registers(&self) -> &[&str] {
        &[DIVIDEND_ADVANCE]
    }

    /// The step applies to a payer of the profit tax: a legal entity on the general system on the
    /// last day of the month (a ФОП is not one, п. 133.1 ПКУ; a payer of the single tax is exempt,
    /// п. 297.1 ПКУ). For another organization the step does not run and says nothing.
    fn applies(&self) -> Option<engine::Visibility> {
        Some(engine::Visibility::all([
            engine::Visibility::legal_entity(),
            engine::Visibility::flag(engine::ProfileFlag::GeneralSystem),
        ]))
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        // Checks the differences that a payer above the limit must apply through the rule of the
        // registry, the one check for them.
        let required = cx.check_rules(
            org,
            period,
            &engine::RuleScope::rules(&[crate::rules::TAX_DIFFERENCES_WHEN_REQUIRED]),
            engine::Gate::Close,
        )?;
        let read = cx.read();
        // A resident of Дія Сіті on the special conditions (п. 141.10 ПКУ): no tax on the financial
        // result (a ФОП and a payer of the single tax never get here: `applies`).
        if read
            .tax_regime(org, period.last_day())?
            .special_conditions()
        {
            return special_regime_outcome(&read, org, period);
        }
        // Before 01.01.2015 (Закон № 71-VIII; recognized by the limit of пп. 134.1.1 not being in
        // force), the object came from the tax accounting of ст. 135–143 of the old edition. The
        // program does not compute it; the accountant books the tax of the return.
        if crate::model::norms::INCOME_LIMIT
            .on(&read, period.last_day())?
            .is_none()
        {
            let mut out = StepOutcome::skipped();
            out.diagnostics.push(Diagnostic::from(Notice::new(
                ClosingNotice::ProfitTaxBefore2015,
                crate::model::norms::PROFIT_TAX_BEFORE_2015,
            )));
            return Ok(out);
        }
        let regime = regime(&read, org, period.year())?;
        let yearly = regime.yearly();
        let mut out = StepOutcome::default();
        if let Some(text) =
            crate::queries::capital_tax::regime_year_text(&read, org, period.year())?
        {
            out.diagnostics.push(Diagnostic::from(Notice::new(
                ClosingNotice::ProfitTaxDiiaCityRegimeChanged,
                text,
            )));
        }
        // The general part of the year ends before 31 December when the resident passes to the
        // special conditions (пп. 141.10.2 ПКУ): its tax period ends here, also for an annual
        // payer (п. 60 підрозд. 4 розд. XX ПКУ).
        let part = crate::queries::capital_tax::regime_period_of(&read, org, period.last_day())?;
        let part_ends = part.to == period.last_day() && !part.to_year_end();
        for text in &regime.overrides {
            out.diagnostics.push(
                Diagnostic::from(Notice::new(ClosingNotice::ProfitTaxRegimeByLaw, text.clone()))
                    .cause("Податковий (звітний) період встановлює Кодекс за доходом попереднього року: до 40 млн грн — рік, більше — квартал (п. 137.4, п. 137.5 ПКУ); відмова від різниць дозволена лише платнику з доходом до 40 млн грн (пп. 134.1.1 ПКУ)"),
            );
        }
        if yearly && !period.is_year_end() && !part_ends {
            out.skipped = true;
            out.diagnostics.push(Diagnostic::from(Notice::new(
                ClosingNotice::ProfitTaxYearly,
                "Податок на прибуток визначається за рік: нарахування — під час закриття грудня",
            )));
            return Ok(out);
        }
        let c = compute_profit_tax(&read, org, period)?;
        let label = if part.whole_year() {
            tax_period_label(period, yearly)
        } else {
            format!(
                "період {} на загальних умовах",
                crate::queries::capital_tax::period_text(part.from, period.last_day())
            )
        };
        // A payer above the limit must adjust the result (пп. 134.1.1): without the data of the
        // differences the tax cannot be computed.
        if !required.is_empty() {
            out.diagnostics.extend(required);
            return Ok(out);
        }
        if c.tax_differences_unavailable {
            out.diagnostics.push(
                Diagnostic::from(Notice::new(ClosingNotice::TaxDepreciationMissing,
                    "Податкові різниці за необоротними активами не враховано: модуль обліку необоротних активів не підключено"))
                .cause("Облікова політика вимагає застосовувати податкові різниці, але дані податкової амортизації та вибуття ОЗ відсутні"),
            );
        }
        for d in asset_writedown_notes(&c.assets, c.rate) {
            out.diagnostics.push(d);
        }
        for (code, text) in reserve_warnings(&c) {
            out.diagnostics
                .push(Diagnostic::from(Notice::new(code, text)));
        }
        if let Some(w) = &c.single_tax_purchases.warning {
            out.diagnostics.push(Diagnostic::from(Notice::new(
                ClosingNotice::SingleTaxLimitUnknown,
                w.clone(),
            )));
        }
        out.diagnostics.push(Diagnostic::from(Notice::new(ClosingNotice::ProfitTaxComputed,
            format!(
                "Податок на прибуток за {label} наростаючим підсумком: {}; податок {} × {} = {}; нараховано раніше {}; {} {}",
                basis_text(&c),
                percent(c.rate),
                money(c.declared_object.max_of(Amount::ZERO)),
                money(c.tax),
                money(c.accrued),
                if c.delta.is_negative() { "сторно" } else { "донараховано" },
                money(c.delta.abs())
            ))));
        if !c.prior_losses.is_zero() {
            out.diagnostics.push(Diagnostic::from(Notice::new(ClosingNotice::ProfitTaxPriorLosses,
                format!(
                    "Від'ємне значення об'єкта оподаткування на 01.01.{} — {} ({}); зменшує результат на {}",
                    period.year(),
                    money(c.prior_losses),
                    c.prior_losses_source.label(period.year()),
                    money(c.losses_deducted)
                ))));
        }
        if !c.taxable_profit.is_positive() {
            out.diagnostics.push(Diagnostic::from(Notice::new(ClosingNotice::ProfitTaxLoss,
                format!(
                    "За {label} з початку року немає оподатковуваного прибутку: податок не нараховується; від'ємне значення об'єкта оподаткування {}",
                    money(c.taxable_profit.abs())
                ))));
        }
        // ПКУ абз. 4, 5 пп. 57.1-1.2: the advance payments on the dividends are credited against
        // the tax of the year (line 16.4.1 of the appendix ЗП), and the rest is carried to the next
        // years. The credit of the year is recorded at its end.
        if period.is_year_end() {
            let (_, zp) = crate::regforms::j0111630::dividend_advance_values(
                &read,
                org,
                period,
                Dec0::round_uah(c.tax.decimal()),
                c.rate,
            )?;
            if let Some(z) = zp.filter(|z| !z.r01641.is_zero()) {
                out.movements.movement(
                    DividendAdvanceRecord {
                        operation: AdvanceOp::Credited,
                        amount: Amount::new(z.r01641.decimal()),
                        excess: Amount::ZERO,
                        base: Amount::ZERO,
                    }
                    .receipt(),
                );
                out.diagnostics.push(Diagnostic::from(Notice::new(ClosingNotice::ProfitTaxDividendAdvance,
                    format!(
                        "Авансові внески при виплаті дивідендів зараховано у зменшення податку на прибуток за {} рік: {} (рядок 16.4.1 додатка ЗП); на наступні роки переноситься {} (рядок 16.4.2, абз. 5 пп. 57.1-1.2 ПКУ)",
                        period.year(),
                        money(Amount::new(z.r01641.decimal())),
                        money(Amount::new(z.r01642.decimal()))
                    ))));
            }
        }
        if c.delta.is_zero() {
            out.skipped = out.movements.is_empty();
            return Ok(out);
        }
        let tax_item = read.require_catalog_by_code(Tax::CODE, Tax::PROFIT_TAX.code())?;
        out.movements.entry(
            GlEntry::between(
                engine::acc::INCOME_TAX_ORDINARY.account(),
                engine::acc::TAXES.account(),
                c.delta,
            )
            .cr_subs([tax_item.id])
            .content(format!(
                "Податок на прибуток за {label}: {} × {} − нараховано раніше {}",
                percent(c.rate),
                money(c.declared_object.max_of(Amount::ZERO)),
                money(c.accrued)
            )),
        );
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_differences_sum_up() {
        let a = |s: &str| -> Amount { s.parse().unwrap() };
        let d = AssetTaxDifferences {
            accounting_depreciation: a("3000"),
            tax_depreciation: a("1800"),
            disposed_book_value: a("34000"),
            disposed_tax_book_value: a("34800"),
            ..Default::default()
        };
        // + 3 000 + 34 000 = 37 000; − 1 800 − 34 800 = 36 600; net +400
        assert_eq!(d.increase(), a("37000"));
        assert_eq!(d.decrease(), a("36600"));
        assert_eq!(d.net(), a("400"));
    }

    #[test]
    fn corresponding_accounts_of_reserves() {
        // expenses: production costs, class 8, class 9; inventory of class 2 is not an expense
        for corr in ["231", "23", "85", "93", "944", "92"] {
            assert!(is_expense(corr), "{corr}");
        }
        for corr in ["201", "22", "281", "361", "631", "719"] {
            assert!(!is_expense(corr), "{corr}");
        }
        assert!(is_income("719") && is_income("791") && !is_income("944"));
    }

    #[test]
    fn reserve_differences_sum_up() {
        let a = |s: &str| -> Amount { s.parse().unwrap() };
        let d = ReserveTaxDifferences {
            provisions_formed: a("5000"),
            provisions_used: a("2000"),
            doubtful_formed: a("7400"),
            doubtful_released: a("1000"),
            provisions_released: a("300"),
            written_off_directly: a("700"),
            written_off_over_reserve: a("50"),
            written_off_bad: a("80"),
            written_off_reserve_manually: a("90"),
        };
        // + 5 000 + 7 400 + 50 (РІ 2.1.3) = 12 450; − 2 000 − 300 (пп. 139.1.2 абз. 3) − 1 000
        // − 80 (РІ 2.2.3) = 3 380; the write-offs without an act are warnings only
        assert_eq!(d.increase(), a("12450"));
        assert_eq!(d.decrease(), a("3380"));
        assert_eq!(d.provisions_decrease(), a("2300"));
        assert_eq!(d.net(), a("9070"));
    }
}
