//! The profit tax regime of a year, by the income of the previous year.
//!
//! The Tax Code ties two choices of the payer to the income of the last annual reporting period,
//! determined by the accounting rules without indirect taxes:
//! * **reporting period**: a payer whose income does not exceed 40 млн грн files an annual return;
//!   every other payer files quarterly returns cumulative from the beginning of the year (ПКУ
//!   п. 137.4, п. 137.5);
//! * **tax differences**: only a payer with income ≤ 40 млн грн may decide not to adjust the
//!   financial result by the differences of розділ III (except the negative object of taxation of
//!   previous years); for a larger payer the adjustment is mandatory (ПКУ пп. 134.1.1).
//!
//! The accounting policy keeps the payer's choice about the differences
//! (`closing.applyTaxDifferences` of the section of this module, [`ClosingPolicy`]) and the period
//! of a payer whose income is not known (`closing.profitTaxPeriod`). [`regime`] combines them with
//! the law: the period follows the known income either way, a quarter above the limit and a year up
//! to it (п. 137.5 «встановлюється»), and above the limit the differences apply regardless of the
//! policy; the closing step explains the override.
//!
//! The income of the previous year (line 2280 of form 2-м, = 2000 + 2120 + 2240 of form 2) is taken
//! in this order:
//! 1. from the value entered by the accountant (`profitTax.priorYearIncome.set`, table
//!    `pri_closing_prior_incomes`): for the first year in the program or when the books of the
//!    previous year are incomplete;
//! 2. from the single provider of the figures of the previous year
//!    ([`engine::year_frame::prior_year`]), with the source: the ledger when the program has the
//!    previous year, otherwise the comparatives of the statements (form № 2);
//! 3. otherwise it is unknown (a new organization, or no comparatives): the policy applies as
//!    chosen.

use crate::rules::notices::ClosingNotice;
use engine::kinds::Organization;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::Kind;
use rusqlite::OptionalExtension;
use serde::Serialize;

use crate::domain::format::money;
use crate::model::policy::{ClosingPolicy, POLICY_KEY, ProfitTaxPeriod};

// The norm of the legislation: the income limit of ПКУ пп. 134.1.1 and п. 137.5 (грн).
use crate::model::norms::INCOME_LIMIT;

/// Where the income of the previous year comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ClosingIncomeSource")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum IncomeSource {
    /// Entered by the accountant (`profitTax.priorYearIncome.set`, or the comparatives entered
    /// over the ledger of the previous year).
    Entered,
    /// Line 2280 of the previous year computed from the ledger.
    Ledger,
    /// Line 2280 of the previous year from the comparatives of the statements (form № 2).
    Comparatives,
    /// No data: a new organization, or neither the ledger nor the comparatives have the year.
    None,
}

/// Income of the previous year and the regime of the profit tax it implies.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ClosingProfitTaxRegime")]
#[serde(rename_all = "camelCase")]
pub struct ProfitTaxRegime {
    pub org: Id,
    /// Year the regime applies to.
    pub year: i32,
    /// Income of `year − 1` (without indirect taxes); `None` without data.
    pub prior_year_income: Option<Amount>,
    pub income_source: IncomeSource,
    /// Value entered by the accountant, also when the ledger has data.
    pub entered: Option<Amount>,
    /// The limit of ПКУ пп. 134.1.1 / п. 137.5 in force on 1 January of the year. `None` before
    /// 01.01.2015, when the Code had no such limit (Закон № 71-VIII): nothing is overridden.
    pub limit: Option<Amount>,
    /// The income exceeds the limit.
    pub over_limit: bool,
    /// Period chosen by the policy (`closing.profitTaxPeriod`).
    #[schemars(with = "String", extend("enum" = <ProfitTaxPeriod as engine::codes::CodeEnum>::CODES))]
    pub policy_period: ProfitTaxPeriod,
    /// Differences chosen by the policy (`closing.applyTaxDifferences`).
    pub policy_differences: bool,
    /// Period in force: by the known income (a quarter above the limit, a year up to it), the
    /// policy when the income is unknown.
    #[schemars(with = "String", extend("enum" = <ProfitTaxPeriod as engine::codes::CodeEnum>::CODES))]
    pub period: ProfitTaxPeriod,
    /// Differences in force: the policy, or mandatory above the limit.
    pub apply_differences: bool,
    /// The law overrides the policy (texts for the accountant).
    pub overrides: Vec<String>,
}

impl ProfitTaxRegime {
    pub fn yearly(&self) -> bool {
        self.period == ProfitTaxPeriod::Year
    }
}

/// The income entered for `income_year` (the year *before* the regime year).
pub fn entered_prior_income(
    ctx: &dyn PostingReads,
    org: &Id,
    income_year: i32,
) -> Result<Option<Amount>> {
    // The rows of the organization (`own_tables_of`): a remembered read is of its organization.
    Ok(ctx
        .own_tables_of(org)
        .prepare_cached(
            "SELECT amount FROM pri_closing_prior_incomes WHERE org_id = :org AND year = :year",
        )?
        .query_row(&[(":year", &income_year)], |r| r.get::<_, i64>(0))
        .optional()?
        .map(Amount::from_scaled))
}

/// The income of the year before `year` (line 2280 of form 2-м), with its source, from the provider
/// of the previous year's figures.
fn prior_income(
    ctx: &dyn PostingReads,
    org: &Id,
    year: i32,
) -> Result<Option<(Amount, IncomeSource)>> {
    use engine::year_frame::{PriorColumn, YearFrame, prior_year};
    let y = kernel::Year::new(year).map_err(|e| Error::field("year", e.to_string()))?;
    let frame = YearFrame::of(ctx, org, y)?;
    Ok(prior_year::figure(
        ctx,
        &frame,
        "2-м",
        PriorColumn::PreviousYear,
        "2280",
        y.last_day(),
    )?
    .map(|f| {
        let source = match f.source() {
            kernel::PriorYearSource::Ledger => IncomeSource::Ledger,
            kernel::PriorYearSource::Comparatives => IncomeSource::Comparatives,
            kernel::PriorYearSource::Entered => IncomeSource::Entered,
        };
        (f.amount(), source)
    }))
}

/// The profit tax regime of `year`.
pub fn regime(ctx: &dyn PostingReads, org: &Id, year: i32) -> Result<ProfitTaxRegime> {
    let dec31 = Period::new(year, 12)
        .map_err(|e| Error::field("year", e.to_string()))?
        .last_day();
    // The policy in force at the end of the year: the choice is made for the whole year.
    let policy = ClosingPolicy::from_policy(&ctx.policy(org, dec31)?)?;
    regime_with_policy(ctx, org, year, &policy)
}

/// The profit tax regime of `year` under the given options of the section, including those of a
/// policy not saved yet: the check of `policy.set` warns before the accountant relies on a period
/// that the law overrides.
pub fn regime_with_policy(
    ctx: &dyn PostingReads,
    org: &Id,
    year: i32,
    policy: &ClosingPolicy,
) -> Result<ProfitTaxRegime> {
    let jan1 = Period::new(year, 1)
        .map_err(|e| Error::field("year", e.to_string()))?
        .first_day();
    // The limit of the year is a norm with versions (20 млн from 2015, 40 млн from 23.05.2020).
    // Before 01.01.2015 the norm is not in force: no limit, no override.
    let limit = INCOME_LIMIT.on(ctx, jan1)?;
    let entered = entered_prior_income(ctx, org, year - 1)?;
    let (income, source) = match entered {
        Some(v) => (Some(v), IncomeSource::Entered),
        None => match prior_income(ctx, org, year)? {
            Some((v, source)) => (Some(v), source),
            None => (None, IncomeSource::None),
        },
    };
    // Holds the income and the limit it exceeds; with no income or no limit, nothing is exceeded.
    let exceeded = income.zip(limit).filter(|(i, l)| i > l);
    let over_limit = exceeded.is_some();
    let mut overrides = Vec::new();
    // The Code sets the period, it is not a choice (п. 137.5 «встановлюється»): when the income of
    // the previous year is known, the period follows it either way; when it is unknown (a new
    // organization, no comparatives), the policy applies as chosen.
    let period = match income.zip(limit) {
        Some((i, l)) if i > l => ProfitTaxPeriod::Quarter,
        Some(_) => ProfitTaxPeriod::Year,
        None => policy.profit_tax_period,
    };
    if let Some((i, l)) = income.zip(limit)
        && period != policy.profit_tax_period
    {
        overrides.push(period_override(year, i, l, period));
    }
    let mut apply_differences = policy.apply_tax_differences;
    if let Some((exceeding, exceeded_limit)) = exceeded
        && !apply_differences
    {
        overrides.push(differences_override(year, exceeding, exceeded_limit));
        apply_differences = true;
    }
    Ok(ProfitTaxRegime {
        org: *org,
        year,
        prior_year_income: income,
        income_source: source,
        entered,
        limit,
        over_limit,
        policy_period: policy.profit_tax_period,
        policy_differences: policy.apply_tax_differences,
        period,
        apply_differences,
        overrides,
    })
}

/// The text of the period the law sets against the policy (ПКУ п. 137.4, п. 137.5): a quarter
/// above the limit, a year up to it.
fn period_override(year: i32, income: Amount, limit: Amount, period: ProfitTaxPeriod) -> String {
    match period {
        ProfitTaxPeriod::Quarter => format!(
            "Дохід за {} рік {} перевищує {}: податок на прибуток визначається поквартально наростаючим підсумком (п. 137.4, п. 137.5 ПКУ), хоча облікова політика встановлює річний період",
            year - 1,
            money(income),
            money(limit)
        ),
        ProfitTaxPeriod::Year => format!(
            "Дохід за {} рік {} не перевищує {}: податковий (звітний) період з податку на прибуток — рік (п. 137.5 ПКУ «встановлюється»), хоча облікова політика встановлює квартал; квартальних декларацій і квартального нарахування податку немає",
            year - 1,
            money(income),
            money(limit)
        ),
    }
}

/// The text of the differences the law makes mandatory above the limit (пп. 134.1.1 ПКУ).
fn differences_override(year: i32, income: Amount, limit: Amount) -> String {
    format!(
        "Дохід за {} рік {} перевищує {}: фінансовий результат коригується на різниці розділу III ПКУ обов'язково (пп. 134.1.1 ПКУ), хоча облікова політика встановлює «не застосовувати різниці»",
        year - 1,
        money(income),
        money(limit)
    )
}

/// The checks of `policy.set` when the income of the year before `validFrom` is known:
/// * a period that the income contradicts is rejected (1001) either way (a year above the limit, a
///   quarter up to it), because the Code sets the period (п. 137.4, п. 137.5 ПКУ «встановлюється»)
///   and the value is not a legal variant. A value that an edition already written keeps is only a
///   warning: the closing applies the law and explains it ([`regime_with_policy`]);
/// * a decision not to apply the differences above the limit is a warning (пп. 134.1.1 ПКУ): the
///   policy is saved, and the closing applies the differences.
///
/// Organizations that do not pay the profit tax (ФОП — п. 133.1 ПКУ; the simplified system) get
/// nothing.
pub fn policy_warnings(
    ctx: &dyn PostingReads,
    req: &engine::PolicyCheckRequest<'_>,
    issues: &mut engine::PolicyIssues,
) -> Result<()> {
    use chrono::Datelike;
    let organization = ctx.catalog_item_of(Organization::CODE, &req.org)?;
    if engine::core_catalogs::OrgKind::of(&organization)? == engine::core_catalogs::OrgKind::Fop {
        return Ok(());
    }
    // Reads the tax system on the date the policy takes effect (the dated tax profile).
    if !ctx
        .tax_profile(&req.org, req.valid_from)?
        .tax_system
        .is_general()
    {
        return Ok(());
    }
    // A section that the module's check rejects (`check_section`) already has its errors: no
    // warning is drawn from options that are not saved.
    let Ok(options) = ClosingPolicy::from_policy(req.policy) else {
        return Ok(());
    };
    let year = req.valid_from.year();
    let regime = regime_with_policy(ctx, &req.org, year, &options)?;
    let f = ClosingPolicy::F;
    if let (Some(income), Some(limit)) = (regime.prior_year_income, regime.limit)
        && regime.period != regime.policy_period
    {
        let field = format!("policy.{POLICY_KEY}.{}", f.profit_tax_period.name());
        let text = period_override(year, income, limit, regime.period);
        // An edition that cannot be read is not passed over: its error is the answer.
        let mut kept = false;
        for w in req.written(ctx)? {
            kept |= ClosingPolicy::from_policy(&w)?.profit_tax_period == regime.policy_period;
        }
        if kept {
            issues.notice(
                Notice::new(
                    ClosingNotice::ProfitTaxRegimeByLaw,
                    format!("{text}. Значення з уже записаної редакції: закриття періоду застосує вимогу закону; виправте облікову політику."),
                )
                .at(field),
            );
        } else {
            issues.error(
                field,
                format!("{text}. Оберіть «{}» або виправте дохід попереднього року у вікні «Податок на прибуток: режим {year}» («Закриття періоду»).", regime.period.label()),
            );
        }
    }
    if let (Some(income), Some(limit)) = (regime.prior_year_income, regime.limit)
        && regime.over_limit
        && !regime.policy_differences
    {
        let text = differences_override(year, income, limit);
        issues.notice(
            Notice::new(
                ClosingNotice::ProfitTaxRegimeByLaw,
                format!(
                    "{text}. Закриття періоду застосує вимогу закону; виправте облікову політику."
                ),
            )
            .at(format!(
                "policy.{POLICY_KEY}.{}",
                f.apply_tax_differences.name()
            )),
        );
    }
    Ok(())
}

/// Enters (or, with `None`, removes) the income of `income_year` that sets the regime of the next
/// year. Entering it changes the inputs of the next year's closing (fingerprint).
pub fn set_prior_income(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    income_year: i32,
    amount: Option<Amount>,
) -> Result<PriorIncomeEntered> {
    if amount.is_some_and(Amount::is_negative) {
        return Err(Error::field(
            "amount",
            "Дохід за рік не може бути від'ємним",
        ));
    }
    let first_day = Period::new(income_year + 1, 1)
        .map_err(|e| Error::field("year", e.to_string()))?
        .first_day();
    // `write_own` applies the period lock of the core on 1 January of the next year, whose regime
    // the income sets.
    let updated_at = ctx.stamp().to_string();
    ctx.write_own(
        crate::model::schema::PRIOR_INCOMES,
        Some(org),
        ChangeFrom::Date(first_day),
        |conn| match amount {
            None => conn.execute(
                "DELETE FROM pri_closing_prior_incomes WHERE org_id = ?1 AND year = ?2",
                rusqlite::params![org, income_year],
            ),
            Some(a) => conn.execute(
                "INSERT INTO pri_closing_prior_incomes(org_id, year, amount, updated_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(org_id, year) DO UPDATE SET amount = excluded.amount,
                   updated_at = excluded.updated_at",
                rusqlite::params![org, income_year, a.to_scaled(), updated_at],
            ),
        },
    )?;
    ctx.notify(engine::audit::AuditEntity::Closing, org, "CHANGED");
    Ok(PriorIncomeEntered {
        org: *org,
        year: i64::from(income_year) + 1,
        entered: amount,
    })
}

engine::receipt! {
    /// What `profitTax.priorYearIncome.set` wrote: the income of the year before `year`, entered
    /// for the regime of `year` (`None` if the entered value was removed). The regime itself is
    /// computed from the books: the client reads it again with `profitTax.regime.get`.
    #[derive(PartialEq, schemars::JsonSchema)]
    #[schemars(rename = "ClosingPriorIncomeEntered")]
    pub struct PriorIncomeEntered {
        pub org: Id,
        /// The year of the regime.
        pub year: i64,
        /// The entered income of the previous year.
        pub entered: Option<Amount>,
    }
}
