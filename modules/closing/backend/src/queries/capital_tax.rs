//! The tax on withdrawn capital (податок на виведений капітал, ПнВК) of a Дія Сіті resident that
//! chose the special conditions of taxation.
//!
//! * A resident with `profitRegime = SPECIAL` on a date (record `diia_city_status`,
//!   `ctx.tax_regime(org, date)?.special_conditions()`; after a record of the loss of the status
//!   the special conditions last to the end of its quarter, пп. 137.10.8 «б» ПКУ) is taxed not on
//!   the financial result (ст. 134 ПКУ) but on the operations equated to the withdrawal of capital
//!   (п. 135.2, п. 141.91 ПКУ — unverified): the step `closing.profit_tax` accrues nothing for such
//!   a period, and the document `closing.capital_withdrawal`
//!   ([`crate::documents::CapitalWithdrawal`]) accrues the tax of every operation on its date.
//! * The kind chooses the dated norm of the rate ([`WithdrawalKind::rate_norm`]): 9 %
//!   (`closing.diia_capital_tax_rate`, п. 136.8 ПКУ) and 18 %
//!   (`closing.diia_capital_tax_rate_high`, п. 136.1) for the objects п. 136.8 excludes:
//!   пп. 141.9¹.2.16, 141.9¹.2.17, 141.9¹.3, 141.9¹.4 (уточнено за нормою 08.11.2026). The form of
//!   the appendix ДІЯ (J0115030) prints 18 in column 4 of rows 37–40 only; the CFC has no row
//!   there: its tax goes to line 06.1 КІК of the return ([`CFC_KIND`], awaits clarification).
//! * The register `closing.capital_withdrawal_tax` (turnovers by kind and counterparty) gives the
//!   liability cumulative from the beginning of the year ([`summary`]). It holds `base`; `credit`,
//!   the tax of п. 141.4 on a non-resident's income that reduces the tax of the operation (column 5
//!   of the appendix, the **used** part only: `min(credit, base × rate)`, пп. 137.10.1 абз. 2); and
//!   `tax`.
//! * The entry account of the tax is a policy option ([`CapitalTaxCharge`]: Дт 981 Кт 641, П(С)БО
//!   17; Дт 443 for the dividends only), and the reporting period of the payment is the dated norm
//!   [`CAPITAL_TAX_PERIOD`](crate::model::norms::CAPITAL_TAX_PERIOD) (the year; the tax is paid by
//!   the deadline of the annual declaration, ПКУ п. 49.18.3 and п. 57.1).
//! * The appendix ДІЯ maps the kinds to its rows ([`dia_rows`]).

use chrono::{Datelike, NaiveDate};
use engine::notice::{Notice, Notices};
use engine::prelude::*;
use engine::typed::{FieldEnum, FieldSet, Kind};
use kernel::Percent;
use serde::Serialize;

use crate::documents::capital_withdrawal::{
    CapitalWithdrawal, WithdrawalHeader, WithdrawalHeaderDraft,
};
use crate::documents::capital_withdrawal_return::CapitalWithdrawalReturn;
pub use crate::domain::withdrawal::{Deduction, WithdrawalKind};
use crate::model::norms::{DIIA_CAPITAL_TAX_RATE, DIIA_CAPITAL_TAX_RATE_HIGH};
use crate::registers::capital_withdrawal_tax::CapitalTaxRecord;
use crate::rules::notices::{ClosingDeclarationNotice, ClosingFormNotice, ClosingNotice};

pub use crate::domain::capital_tax::{
    CapitalTaxBase, CapitalTaxPeriod, deadlines, loss_of_status_deadlines, tax_of, used_credit,
};

/// Document type code.
pub const CAPITAL_WITHDRAWAL: &str = CapitalWithdrawal::CODE;
/// Register of the tax by kind (turnovers).
pub use crate::registers::capital_withdrawal_tax::CAPITAL_TAX_REGISTER;
/// The source of the document's tax entry: the profit tax step uses it to tell this entry from its
/// own accrual on 98 (a year with both regimes).
pub const CAPITAL_TAX_SOURCE: &str = "closing.capital_withdrawal_tax";
/// The code of the norm that sets the reporting period of the tax (`YEAR` or `QUARTER`), read by
/// its typed key [`crate::model::norms::CAPITAL_TAX_PERIOD`].
pub const PERIOD_NORM: &str = crate::model::norms::CAPITAL_TAX_PERIOD.code();
/// The rate of the tax on withdrawn capital for a kind of operation on a date (the dated norm of
/// [`WithdrawalKind::rate_norm`]: 9 %, п. 136.8 ПКУ, or 18 %, п. 136.1).
pub fn rate_of(
    ctx: &dyn engine::BoundedReads,
    kind: WithdrawalKind,
    date: NaiveDate,
) -> Result<Percent> {
    kind.rate_norm()
        .on(ctx, date)?
        .ok_or_else(|| crate::domain::withdrawal::before_capital_tax(date))
}

/// The first day of the month following the quarter of `date`: 15.08.2026 → 01.10.2026.
pub fn after_quarter_of(date: NaiveDate) -> NaiveDate {
    engine::diia_city::after_quarter_of(date)
}

/// When the status is lost in the year of `date`, the last day of the special conditions in that
/// year: the last day of the quarter in which the record of the loss is entered (пп. 137.10.8 «б»
/// ПКУ). The tax of that year is declared in the «річна декларація … за податковий (звітний)
/// період, що закінчується останнім днем кварталу», not for the calendar year. `None` if the status
/// is not lost in the year, or is lost in the IV quarter (the period ends on 31.12 anyway).
pub fn loss_of_status_end(
    ctx: &dyn PostingReads,
    org: &Id,
    date: NaiveDate,
) -> Result<Option<NaiveDate>> {
    // Walks the records of the status by date; a record of the loss means that the organization is
    // not a resident from its date.
    for (from, _) in ctx.diia_city_history(org)? {
        if from.year() != date.year() || ctx.tax_regime(org, from)?.is_resident() {
            continue;
        }
        let Some(before) = from.pred_opt() else {
            continue;
        };
        // It must be a resident on the special conditions the day before the record, not in the
        // tail of an earlier loss (`special_conditions`), so that a second loss does not prolong
        // the first one.
        if !ctx.tax_regime(org, before)?.special_resident() {
            continue;
        }
        let end = kernel::dates::prev_day(after_quarter_of(from));
        if end.month() != 12 {
            return Ok(Some(end));
        }
    }
    Ok(None)
}

/// «річної декларації за період, що закінчується 30.09.2026 (пп. 137.10.8 «б» ПКУ)».
pub fn loss_of_status_declaration(end: NaiveDate) -> String {
    format!(
        "річної декларації за період, що закінчується {} (пп. 137.10.8 «б» ПКУ)",
        kernel::format_date_ua(end)
    )
}

/// A part of a year under one profit tax regime of a Дія Сіті resident: the special conditions (the
/// tax on withdrawn capital) or the general ones (ст. 134 ПКУ).
///
/// The regime changes only on the first day of a quarter: the special conditions start «з першого
/// числа місяця, наступного за кварталом» of the entry to the register or of the application
/// (пп. 141.10.2, 137.10.3 ПКУ), the general ones «з першого числа місяця, наступного за податковим
/// (звітним) кварталом» of the record of the loss of the status (пп. 137.10.8 «б»), or from 1
/// January after the resident gives the special conditions up (пп. 141.10.4, 137.10.8 «а»). So a
/// year is divided at quarter boundaries, and every part is a tax period of its own:
/// * the special part that ends within the year is declared in the «річна декларація … за
///   податковий (звітний) період, що закінчується останнім днем кварталу» of the record of the loss
///   (пп. 137.10.8 «б»);
/// * the special part that starts within the year is the «перший податковий (звітний) період» of
///   the resident (пп. 137.10.3), the base period being the year;
/// * the general part before the special conditions is the «податковий (звітний) період, протягом
///   якого … емітент … не був резидентом Дія Сіті - платником податку на особливих умовах» (п. 60
///   підрозд. 4 розд. XX ПКУ); its object is its own financial result, and an annual payer declares
///   it in lines 01–06 of the annual return of the year together with the special part
///   ([`ANNUAL_RETURN_COMBINES_PARTS`]);
/// * the general part after the special conditions takes the financial result of its own months
///   only: the resident on the special conditions «не визначають окремо об'єкт оподаткування,
///   передбачений підпунктом 134.1.1» (пп. 137.10.1), so neither regime taxes the result of the
///   special months (unverified: ПКУ has no explicit rule for this part).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ClosingRegimePeriod")]
#[serde(rename_all = "camelCase")]
pub struct RegimePeriod {
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub special: bool,
}

impl RegimePeriod {
    /// The part starts on 1 January.
    pub fn from_year_start(&self) -> bool {
        (self.from.month(), self.from.day()) == (1, 1)
    }

    /// The part ends on 31 December.
    pub fn to_year_end(&self) -> bool {
        (self.to.month(), self.to.day()) == (12, 31)
    }

    /// The part is the whole calendar year.
    pub fn whole_year(&self) -> bool {
        self.from_year_start() && self.to_year_end()
    }
}

/// A provisional decision (unverified, awaits clarification): the negative object of taxation of
/// the years **before** the special conditions is not carried to the general conditions after them.
/// The years on the special conditions have no object of пп. 134.1.1 (пп. 137.10.1 ПКУ), so the
/// chain of п. 140.4.4 is broken, as the DPS reads the case of a payer that comes back from the
/// simplified system. With `true` it is carried on. The loss of a year (or part of a year) on the
/// special conditions itself is never carried: there is no object that could be negative.
pub const LOSSES_SURVIVE_SPECIAL_CONDITIONS: bool = false;

/// A provisional decision (unverified, awaits clarification): an **annual** payer that passes to
/// the special conditions within the year files one annual return for both parts: lines 01–06 for
/// the general part (from 1 January to the day before the transition) and line 06.3 ДІЯ for the
/// special one, 17 = 06 + 06.1 КІК + 06.3 ДІЯ (п. 137.5 «в», пп. 137.10.3 ПКУ, the formula of line
/// 17 of the form; консультація ГУ ДПС в Івано-Франківській обл. від 22.04.2025). No separate
/// return is built for the general part. With `false` the general part would have its own return
/// for the period that ends before the transition.
pub const ANNUAL_RETURN_COMBINES_PARTS: bool = true;

/// The parts of `year`, each under one regime (a single part if the regime does not change). A
/// quarter has the regime in force on its last day (`ctx.tax_regime(org, date)`: after the record
/// of the loss the special conditions last to the end of its quarter).
pub fn regime_periods(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    year: i32,
) -> Result<Vec<RegimePeriod>> {
    let mut out: Vec<RegimePeriod> = Vec::new();
    for q in 0..4 {
        let from = NaiveDate::from_ymd_opt(year, q * 3 + 1, 1).ok_or_else(|| {
            Error::field("year", format!("Рік {year} поза допустимим діапазоном"))
        })?;
        let to = kernel::dates::prev_day(after_quarter_of(from));
        let special = ctx.tax_regime(org, to)?.special_conditions();
        match out.last_mut() {
            Some(last) if last.special == special => last.to = to,
            _ => out.push(RegimePeriod { from, to, special }),
        }
    }
    Ok(out)
}

/// The part of the year that contains `date`.
pub fn regime_period_of(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    date: NaiveDate,
) -> Result<RegimePeriod> {
    regime_periods(ctx, org, date.year())?
        .into_iter()
        .find(|p| p.from <= date && date <= p.to)
        .ok_or_else(|| Error::internal(format!("no regime period for {date}")))
}

/// The general part of `year` before the transition to the special conditions that last to 31
/// December. `None` if the year has no such transition.
pub fn general_part_before_special(
    ctx: &dyn PostingReads,
    org: &Id,
    year: i32,
) -> Result<Option<RegimePeriod>> {
    let periods = regime_periods(ctx, org, year)?;
    Ok(match periods.as_slice() {
        [general, .., last] if !general.special && last.special && last.to_year_end() => {
            Some(*general)
        }
        _ => None,
    })
}

/// Explains a year with both regimes: the parts, their tax and their declaration. `None` if one
/// regime holds all year.
pub fn regime_year_text(ctx: &dyn PostingReads, org: &Id, year: i32) -> Result<Option<String>> {
    let periods = regime_periods(ctx, org, year)?;
    if periods.len() < 2 {
        return Ok(None);
    }
    let combined = ANNUAL_RETURN_COMBINES_PARTS
        && crate::queries::profit_tax_regime::regime(ctx, org, year)?.yearly();
    Ok(Some(regime_change_text(year, &periods, combined)))
}

/// The text of [`regime_year_text`] for the given parts. `combined` means that the annual return
/// combines the general part before the transition with the special one
/// ([`ANNUAL_RETURN_COMBINES_PARTS`]).
pub fn regime_change_text(year: i32, periods: &[RegimePeriod], combined: bool) -> String {
    let d = kernel::format_date_ua;
    let parts = periods
        .iter()
        .map(|p| {
            let what = match (p.special, p.to_year_end()) {
                (true, false) => format!(
                    "особливі умови (податок на виведений капітал; річна декларація з додатком ДІЯ за період з {} по {}, пп. 137.10.8 «б» ПКУ)",
                    d(p.from),
                    d(p.to)
                ),
                (true, true) if !p.from_year_start() && combined => format!(
                    "особливі умови (податок на виведений капітал; перший податковий (звітний) період — з {}, пп. 137.10.3 ПКУ; одна декларація за {year} рік з додатком ДІЯ і рядками 01–06 загальної частини)",
                    d(p.from)
                ),
                (true, true) if !p.from_year_start() => format!(
                    "особливі умови (податок на виведений капітал; перший податковий (звітний) період — з {}, пп. 137.10.3 ПКУ; декларація за {year} рік з додатком ДІЯ)",
                    d(p.from)
                ),
                (true, true) => format!(
                    "особливі умови (податок на виведений капітал; декларація за {year} рік з додатком ДІЯ)"
                ),
                (false, false) if combined && p.from_year_start() => format!(
                    "загальні умови (податок з фінансового результату цієї частини року, ст. 134 ПКУ; рядки 01–06 річної декларації за {year} рік)"
                ),
                (false, false) => format!(
                    "загальні умови (податок з фінансового результату цієї частини року, ст. 134 ПКУ; декларація за період з {} по {})",
                    d(p.from),
                    d(p.to)
                ),
                (false, true) => format!(
                    "загальні умови (податок з фінансового результату цієї частини року, ст. 134 ПКУ; декларація за {year} рік)"
                ),
            };
            format!("{}–{} — {what}", d(p.from), d(p.to))
        })
        .collect::<Vec<_>>()
        .join("; ");
    format!(
        "У {year} році режим оподаткування прибутку резидента Дія Сіті змінювався, кожна частина року — окремий податковий період: {parts}. Фінансовий результат частини року на особливих умовах до об'єкта оподаткування на загальних умовах не входить (пп. 137.10.1 ПКУ — перевірити)"
    )
}

/// The period from–to as text: «з 01.10.2026 по 31.12.2026».
pub fn period_text(from: NaiveDate, to: NaiveDate) -> String {
    format!(
        "з {} по {}",
        kernel::format_date_ua(from),
        kernel::format_date_ua(to)
    )
}

/// What the tax is charged to (policy option `closing.capitalTaxCharge`).
#[derive(
    FieldEnum,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Default,
    serde::Deserialize,
    Serialize,
    PartialOrd,
    Ord,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CapitalTaxCharge {
    /// Expense of the profit tax: Дт 981 Кт 641 (П(С)БО 17); temporary.
    #[default]
    #[value(
        code = "EXPENSE",
        label = "Витрати з податку на прибуток: Дт 981 Кт 641 (НП(С)БО 17)"
    )]
    Expense,
    /// Charged to equity as part of the distribution of profit: Дт 443 Кт 641, for the dividends
    /// only ([`CapitalTaxCharge::account_for`]; an open reading).
    #[value(code = "EQUITY", label = "За рахунок власного капіталу: Дт 443 Кт 641")]
    Equity,
}

impl CapitalTaxCharge {
    /// The debit account of the tax entry for an operation of `kind`. «За рахунок власного
    /// капіталу» (Дт 443) is the distribution of profit, so it applies to the dividends only. The
    /// tax of every other operation (financial aid, interest, royalties, payments above the limits)
    /// arises from no operation on the equity accounts and is a profit tax expense, Дт 981 (НП(С)БО
    /// 17 п. 4 абз. 1, 4; whether Дт 443 is legal for the dividends is an open reading).
    pub fn account_for(self, kind: WithdrawalKind) -> engine::acc::AnyAccount {
        if self.equity_for(kind) {
            engine::acc::PROFIT_USED.any()
        } else {
            engine::acc::INCOME_TAX_ORDINARY.any()
        }
    }

    /// The policy says «за рахунок власного капіталу», but the operation is not the dividends: the
    /// entry is still Дт 981, and the document warns ([`EQUITY_NOT_DIVIDENDS`]).
    pub fn overridden_for(self, kind: WithdrawalKind) -> bool {
        self == CapitalTaxCharge::Equity && kind != WithdrawalKind::Dividends
    }

    fn equity_for(self, kind: WithdrawalKind) -> bool {
        self == CapitalTaxCharge::Equity && kind == WithdrawalKind::Dividends
    }
}

/// The warning of an operation other than the dividends under the policy «за рахунок власного
/// капіталу» ([`CapitalTaxCharge::overridden_for`]).
pub const EQUITY_NOT_DIVIDENDS: &str = "облікова політика відносить податок на виведений капітал на власний капітал (Дт 443), але ця операція — не розподіл прибутку: податок визнається витратами з податку на прибуток, Дт 981 Кт 641 (НП(С)БО 17 п. 4). За рахунок власного капіталу — лише податок з дивідендів";

/// Turnover of one kind for a period.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ClosingKindTotal")]
#[serde(rename_all = "camelCase")]
pub struct KindTotal {
    // The code of the kind ([`KindTotal::kind`]; no doc comment: the schema of the API).
    pub kind: String,
    #[serde(skip)]
    #[schemars(skip)]
    pub kind_value: WithdrawalKind,
    pub label: String,
    pub base: Amount,
    /// Tax on the income of a non-resident that reduces the tax (п. 141.4 ПКУ).
    pub credit: Amount,
    pub tax: Amount,
    /// The whole payment of the kinds with deductions (the total row of the appendix ДІЯ). Zero
    /// means that the operations hold their base only.
    pub payment: Amount,
    /// The deductions used by field ([`DEDUCTIONS`]), the non-zero ones.
    pub deductions: Vec<KindDeduction>,
    /// The amount by which the object of the period before the special conditions reduces the
    /// dividends (п. 60 підрозд. 4 розд. XX ПКУ): row 2 of the appendix is this much less than its
    /// formula gives.
    pub pre_transition_reduction: Amount,
}

impl KindTotal {
    /// The kind of operation.
    pub fn kind(&self) -> WithdrawalKind {
        self.kind_value
    }
}

/// A deduction of a kind for a period.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ClosingKindDeduction")]
#[serde(rename_all = "camelCase")]
pub struct KindDeduction {
    pub field: String,
    pub amount: Amount,
}

/// Turnovers of the register by kind for `from..=to`, in the order of the list of kinds.
pub fn kind_totals(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<Vec<KindTotal>> {
    let f = CapitalTaxRecord::F;
    let rows = ctx.turnovers(
        CAPITAL_TAX_REGISTER,
        org,
        from,
        to,
        &DimFilter::new(),
        &[f.kind.name()],
        Periodicity::None,
    )?;
    let mut out: Vec<KindTotal> = rows
        .iter()
        .map(|r| -> Result<KindTotal> {
            // saturate: `WithdrawalKind::of` rejects a blank kind
            let kind = WithdrawalKind::of(r.dim(f.kind.name()).unwrap_or_default())?;
            Ok(KindTotal {
                kind: kind.code().to_string(),
                kind_value: kind,
                label: kind.label().to_string(),
                base: r.net_amount(f.base.name())?,
                credit: r.net_amount(f.credit.name())?,
                tax: r.net_amount(f.tax.name())?,
                payment: Amount::ZERO,
                deductions: Vec::new(),
                pre_transition_reduction: Amount::ZERO,
            })
        })
        .collect::<Result<_>>()?;
    // Takes the whole payment and the deductions from the documents (a kind whose operations all
    // have the base 0 has no turnover of its own).
    for (kind, by) in payments_by_kind(ctx, org, from, to)? {
        let k = match out.iter_mut().position(|k| k.kind == kind.code()) {
            Some(i) => &mut out[i],
            None => {
                let i = out.len();
                out.push(KindTotal {
                    kind: kind.code().to_string(),
                    kind_value: kind,
                    label: kind.label().to_string(),
                    base: Amount::ZERO,
                    credit: Amount::ZERO,
                    tax: Amount::ZERO,
                    payment: Amount::ZERO,
                    deductions: Vec::new(),
                    pre_transition_reduction: Amount::ZERO,
                });
                &mut out[i]
            }
        };
        k.payment = by.payment;
        k.pre_transition_reduction = by.reduction;
        k.deductions = Deduction::ALL
            .iter()
            .filter_map(|d| {
                by.used
                    .iter()
                    .find(|(f, _)| f == d)
                    .map(|(_, a)| KindDeduction {
                        field: d.field().name().to_string(),
                        amount: *a,
                    })
            })
            .filter(|d| !d.amount.is_zero())
            .collect();
    }
    out.retain(|k| {
        !(k.base.is_zero() && k.tax.is_zero() && k.credit.is_zero() && k.payment.is_zero())
    });
    // Sorts in the order of the list of kinds.
    out.sort_by_key(KindTotal::kind);
    Ok(out)
}

/// The reporting period in force on a date; `YEAR` without the parameter.
pub fn tax_period(ctx: &dyn engine::BoundedReads, date: NaiveDate) -> Result<CapitalTaxPeriod> {
    Ok(
        match crate::model::norms::CAPITAL_TAX_PERIOD.version(ctx, date)? {
            Some((period, _)) => period,
            None => CapitalTaxPeriod::Year,
        },
    )
}

/// The tax on withdrawn capital of a year to date.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ClosingCapitalTaxSummary")]
#[serde(rename_all = "camelCase")]
pub struct CapitalTaxSummary {
    pub org: Id,
    pub year: i32,
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// The organization is a resident on the special conditions on `to`.
    pub special: bool,
    pub kinds: Vec<KindTotal>,
    pub base: Amount,
    pub credit: Amount,
    /// Liability cumulative from 1 January.
    pub tax: Amount,
    pub period: CapitalTaxPeriod,
    /// End of the reporting period that contains `to`.
    pub period_end: NaiveDate,
    pub filing_deadline: NaiveDate,
    pub payment_deadline: NaiveDate,
    /// The special conditions end before 31.12 by the loss of the status
    /// ([`loss_of_status_end`]): the period of the declaration ends on this day.
    pub loss_of_status_end: Option<NaiveDate>,
    /// The notes (the loss of the status, no special conditions, a change of the regime in the
    /// year) are notices from the catalogue of the module (`crate::rules::notices`).
    pub notes: Notices,
}

/// The liability from 1 January to `to`.
pub fn summary(ctx: &dyn PostingReads, org: &Id, to: NaiveDate) -> Result<CapitalTaxSummary> {
    let from = kernel::dates::first_day_of_year(to);
    let kinds = kind_totals(ctx, org, from, to)?;
    let period = tax_period(ctx, to)?;
    let period_end = match period {
        CapitalTaxPeriod::Year => kernel::dates::last_day_of_year(to),
        CapitalTaxPeriod::Quarter => {
            let q_last = (to.month() - 1) / 3 * 3 + 3;
            Period::new(to.year(), q_last)
                .map_err(|e| Error::internal(e.to_string()))?
                .last_day()
        }
    };
    let loss_end = loss_of_status_end(ctx, org, to)?;
    // The 10 days for payment count from the unmoved deadline unless the policy says otherwise.
    let count = engine::calendar::PaymentCount::of_policy(&ctx.policy(org, to)?)?;
    let cal = engine::calendar::NormCalendar::load(ctx)?;
    let (period_end, (filing_deadline, payment_deadline)) = match loss_end {
        Some(end) => (end, loss_of_status_deadlines(&cal, end, count)?),
        None => (period_end, deadlines(&cal, period_end, period, count)?),
    };
    let special = ctx.tax_regime(org, to)?.special_conditions();
    let mut notes = Notices::default();
    if let Some(end) = loss_end {
        notes.put(Notice::new(ClosingFormNotice::LossOfStatusDeadline, format!(
            "Статус резидента Дія Сіті втрачено: особливі умови діють до {end_text}, податок на виведений капітал {year} року декларується в річній декларації за період, що закінчується {end_text} (пп. 137.10.8 «б» ПКУ); подання — до {}, сплата — до {} (60 днів від останнього дня кварталу запису, пп. 49.18.3, п. 49.20, п. 57.1 ПКУ)",
            kernel::format_date_ua(filing_deadline),
            kernel::format_date_ua(payment_deadline),
            end_text = kernel::format_date_ua(end),
            year = to.year(),
        )));
    }
    if !special {
        notes.put(Notice::new(
            ClosingDeclarationNotice::CapitalTaxNotSpecial,
            format!(
                "На {} організація не є резидентом Дія Сіті на особливих умовах: податок на виведений капітал не нараховується (п. 141.10 ПКУ)",
                kernel::format_date_ua(to)
            ),
        ));
    }
    if let Some(text) = regime_year_text(ctx, org, to.year())? {
        notes.put(Notice::new(
            ClosingNotice::ProfitTaxDiiaCityRegimeChanged,
            text,
        ));
    }
    Ok(CapitalTaxSummary {
        org: *org,
        year: to.year(),
        from,
        to,
        special,
        base: kinds.iter().map(|k| k.base).sum(),
        credit: kinds.iter().map(|k| k.credit).sum(),
        tax: kinds.iter().map(|k| k.tax).sum(),
        kinds,
        period,
        period_end,
        filing_deadline,
        payment_deadline,
        loss_of_status_end: loss_end,
        notes,
    })
}

/// The rows of the appendix ДІЯ (J0115030) that receive a kind of operation: the total row (column
/// 3; `None` when the taxable row is the only one, rows 37–40), the «у тому числі» row that names
/// the kind (if any), and the taxable row with the rate of column 4 (columns 3, 5, 6; rows 39 and
/// 40 have no column 5 in the XSD).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiaRow {
    pub kind: WithdrawalKind,
    /// Row code of the form («1», «14», …).
    pub total: Option<&'static str>,
    pub detail: Option<&'static str>,
    /// Taxable row («2», «15», …).
    pub taxable: &'static str,
    /// The taxable row has column 5 (the tax on the income of a non-resident).
    pub credit_column: bool,
    /// The rows the form subtracts from the total row («позитивне значення (рядок 3 – рядок 3.1 –
    /// рядок 3.2 – рядок 4 – рядок 5)»), each with the field of the document and of the register
    /// that holds its amount ([`Deduction`]). Empty if the document holds the base only.
    pub deductions: &'static [(Deduction, &'static str)],
}

/// The rates of the tax on withdrawn capital on a date, for column 4 of the taxable rows of the
/// appendix ДІЯ and the decrease in row 41. They come from the norms
/// `closing.diia_capital_tax_rate` (п. 136.8 ПКУ, 9 %) and `closing.diia_capital_tax_rate_high`
/// (п. 136.1, 18 %), never from numbers of the form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiaRates {
    pub standard: Percent,
    pub high: Percent,
}

impl DiaRates {
    /// The rates in force on `date` (the end of the tax period).
    pub fn on(ctx: &dyn PostingReads, date: Date) -> Result<Self> {
        let not_yet = || crate::domain::withdrawal::before_capital_tax(date);
        Ok(DiaRates {
            standard: DIIA_CAPITAL_TAX_RATE.on(ctx, date)?.ok_or_else(not_yet)?,
            high: DIIA_CAPITAL_TAX_RATE_HIGH
                .on(ctx, date)?
                .ok_or_else(not_yet)?,
        })
    }

    /// The rate of `kind` ([`WithdrawalKind::high_rate`]).
    pub fn of(&self, kind: WithdrawalKind) -> Percent {
        if kind.high_rate() {
            self.high
        } else {
            self.standard
        }
    }

    /// The rate of row 41 (the decrease of the tax for returns of funds (property), пп. 137.10.5
    /// ПКУ) is that of п. 136.8 (form J0115030, примітка 3).
    pub fn of_returns(&self) -> Percent {
        self.standard
    }
}

impl DiaRow {
    /// The rate of column 4 of the taxable row on the date of `rates`.
    pub fn rate(&self, rates: &DiaRates) -> Percent {
        rates.of(self.kind)
    }

    /// XSD element of a row and column: `("14.4", 3)` → `R0144G3`.
    pub fn element(row: &str, column: u8) -> String {
        let mut parts = row.split('.');
        // saturate: the rows of the appendix are numbers (constants of the form)
        let head: u32 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
        let tail: String = parts.collect();
        format!("R{head:03}{tail}G{column}")
    }
}

/// The rows of the appendix ДІЯ by kind (the form J0115030, наказ Мінфіну № 897 у ред. 2024–2025;
/// the subparagraphs of п. 135.2.1 ПКУ are those printed in the form; rows 30–40 checked against
/// J0115030.pdf of the archive `j0100130.arj`). `CFC_ADJUSTED_PROFIT` has no row
/// (the form has none; its tax is line 06.1 КІК of the return — [`CFC_KIND`]) and `OTHER` has
/// none either: the declaration warns and the accountant chooses the row.
pub fn dia_rows() -> &'static [DiaRow] {
    &[
        // 1 «Сума виплачених у звітному періоді дивідендів, у тому числі»; 2 — оподатковувана
        // «позитивне значення (рядок 1 – рядок 1.1 – рядок 1.2 – рядок 1.3)» (пп. 135.2.1.1). The
        // total rows show every payment of the kind, the non-taxable ones in their «у тому числі»
        // rows; here and in rows 14, 16, 18, 24, 28 the total row is the taxable sum plus the rows
        // that the formula of the form subtracts. It is never «every payment of the kind» where the
        // formula would tax a non-taxable one (interest to an ordinary non-resident, aid within 12
        // months, royalty within the limit).
        DiaRow {
            kind: WithdrawalKind::Dividends,
            total: Some("1"),
            detail: None,
            taxable: "2",
            credit_column: true,
            deductions: &[
                (Deduction::Resident, "1.1"),
                (Deduction::DividendShares, "1.2"),
                (Deduction::DeemedDividends, "1.3"),
            ],
        },
        // Per the form of the appendix itself, the total row is the whole payment (field
        // `payment`), the deduction rows hold their amounts, and the taxable row is the difference
        // «позитивне значення (рядок 3 − 3.1 − 3.2 − 4 − 5)» etc. A document without `payment` has
        // its base in both rows. 3 — paid to an owner of corporate rights on exit, liquidation,
        // buyback; 6 — taxable (пп. 135.2.1.2, 141.9¹.2.2)
        DiaRow {
            kind: WithdrawalKind::ParticipantExit,
            total: Some("3"),
            detail: None,
            taxable: "6",
            credit_column: true,
            deductions: &[
                (Deduction::Resident, "3.1"),
                (Deduction::Person, "3.2"),
                (Deduction::Contribution, "4"),
                (Deduction::Acquisition, "5"),
            ],
        },
        // 7 — redemption of own securities other than shares; 10 — taxable (пп. 135.2.1.2¹,
        // 141.9¹.2.2¹)
        DiaRow {
            kind: WithdrawalKind::OwnSecuritiesRedemption,
            total: Some("7"),
            detail: None,
            taxable: "10",
            credit_column: true,
            deductions: &[
                (Deduction::Resident, "7.1"),
                (Deduction::Person, "7.2"),
                (Deduction::Acquisition, "8"),
                (Deduction::AcquisitionAbroad, "9"),
            ],
        },
        // 11 — paid within joint activity; 13 — taxable (пп. 135.2.1.3, 141.9¹.2.3)
        DiaRow {
            kind: WithdrawalKind::JointActivityPayment,
            total: Some("11"),
            detail: None,
            taxable: "13",
            credit_column: true,
            deductions: &[
                (Deduction::Resident, "11.1"),
                (Deduction::Contribution, "12"),
            ],
        },
        // 22 «кошти … сплачені нерезиденту», 22.1 «переказом … за кредитами (позиками), що не
        // зараховані на рахунки в українських банках»; 23 = 22.1 + 22.2 + … (пп. 135.2.1.9.1,
        // 141.9¹.2.7 «а»)
        DiaRow {
            kind: WithdrawalKind::LoanNotCreditedNonresident,
            total: Some("22"),
            detail: Some("22.1"),
            taxable: "23",
            credit_column: true,
            deductions: &[],
        },
        // 22.2 «погашенням визнаних штрафів, пені, неустойки … на користь нерезидентів» (пов'язані
        // особи, переліки КМУ; пп. 135.2.1.9.2, 141.9¹.2.7 «б»)
        DiaRow {
            kind: WithdrawalKind::PenaltiesNonresident,
            total: Some("22"),
            detail: Some("22.2"),
            taxable: "23",
            credit_column: true,
            deductions: &[],
        },
        // 22.4 «придбанням робіт (послуг)»; 23 = 22.1 + 22.2 + … + (22.4 − 22.4.1 − 22.4.2 − 22.4.3)
        // (пп. 135.2.1.9.4, 141.9¹.2.7 «г»). The document states the taxed purchases only, so the
        // rows of the exclusions 22.4.1–22.4.3 stay blank.
        DiaRow {
            kind: WithdrawalKind::ServicesNonresident,
            total: Some("22"),
            detail: Some("22.4"),
            taxable: "23",
            credit_column: true,
            deductions: &[],
        },
        // 26 — transferred to a non-resident under a commission or agency contract; 27 — taxable
        // «позитивне значення (рядок 26 − 26.1 − 26.2 − 26.3 − 26.4)» (пп. 135.2.1.11, 141.9¹.2.9)
        DiaRow {
            kind: WithdrawalKind::CommissionNonresident,
            total: Some("26"),
            detail: None,
            taxable: "27",
            credit_column: true,
            deductions: &[
                (Deduction::NonresidentFunds, "26.1"),
                (Deduction::Purchases, "26.2"),
                (Deduction::Sales, "26.3"),
                (Deduction::Securities, "26.4"),
            ],
        },
        // 14 «проценти … за борговими зобов'язаннями», 14.4 «на користь пов'язаної особи –
        // нерезидента»; 15 — оподатковувана «позитивне значення (рядок 14 – 14.1 – рядок 14.3)»
        // (пп. 135.2.1.4, 135.2.1.5); 14.1, 14.3 — the rows the formula subtracts
        DiaRow {
            kind: WithdrawalKind::InterestNonresidentRelated,
            total: Some("14"),
            detail: Some("14.4"),
            taxable: "15",
            credit_column: true,
            deductions: &[(Deduction::Resident, "14.1"), (Deduction::Banks, "14.3")],
        },
        // The interest of the same rows 14 and 15 without 14.4, which is for a related non-resident
        // only (пп. 135.2.1.4, 135.2.1.5 «б», «в»).
        DiaRow {
            kind: WithdrawalKind::InterestOther,
            total: Some("14"),
            detail: None,
            taxable: "15",
            credit_column: true,
            deductions: &[(Deduction::Resident, "14.1"), (Deduction::Banks, "14.3")],
        },
        // 18 «Сума наданої фінансової допомоги, у тому числі»; 19 — оподатковувана «позитивне
        // значення (рядок 18 – 18.1 – 18.4 – 18.5 – 18.6 – 18.7 – 18.8 – 18.9)» (пп. 135.2.1.7);
        // not 18.3 — the aid to an unrelated person within 12 months is not in the
        // base, and the formula would tax it
        DiaRow {
            kind: WithdrawalKind::FinAidNonresident,
            total: Some("18"),
            detail: None,
            taxable: "19",
            credit_column: true,
            deductions: &[
                (Deduction::Resident, "18.1"),
                (Deduction::Nonprofit, "18.4"),
                (Deduction::SpecialistLoan, "18.5"),
                (Deduction::PersonalIncome, "18.6"),
                (Deduction::ForgivenDebt, "18.7"),
                (Deduction::IrrevocableAid, "18.8"),
                (Deduction::Membership, "18.9"),
            ],
        },
        // 16 «вартість майна (робіт, послуг), наданого … без висування вимог щодо компенсації,
        // у тому числі»; 17 — оподатковувана «позитивне значення (рядок 16 — 16.1 — 16.2 — 16.3
        // — 16.4 — 16.5)» (пп. 135.2.1.6)
        DiaRow {
            kind: WithdrawalKind::FreeTransferNonresident,
            total: Some("16"),
            detail: None,
            taxable: "17",
            credit_column: true,
            deductions: &[
                (Deduction::Nonprofit, "16.1"),
                (Deduction::Advertising, "16.2"),
                (Deduction::PersonalIncome, "16.3"),
                (Deduction::FringeBenefits, "16.4"),
                (Deduction::Pension, "16.5"),
            ],
        },
        // 22 «кошти … сплачені нерезиденту», 22.3 «вкладенням в об'єкти інвестицій … за межами
        // території України»; 23 — оподатковувана (пп. 135.2.1.9)
        DiaRow {
            kind: WithdrawalKind::InvestmentAbroad,
            total: Some("22"),
            detail: Some("22.3"),
            taxable: "23",
            credit_column: true,
            deductions: &[],
        },
        // 24 «Вартість майна (робіт, послуг), наданого(их) у тому числі», 24.2 «… зарахування
        // коштів … після 365 календарних днів»; 25 — оподатковувана «позитивне значення (рядок 24
        // – 24.1 – 24.3 – 24.4)» (пп. 135.2.1.10); 24 = 24.1 + … + 24.4 (ЗІР № 41253)
        DiaRow {
            kind: WithdrawalKind::NonresidentOverdue365,
            total: Some("24"),
            detail: Some("24.2"),
            taxable: "25",
            credit_column: true,
            deductions: &[
                (Deduction::Resident, "24.1"),
                (Deduction::PaidWithin365, "24.3"),
                (Deduction::ProfitTaxPayers, "24.4"),
            ],
        },
        // 28 «Сума роялті, у тому числі», 28.1 «… в обсязі, що перевищує суму доходів від
        // роялті, збільшену на 4 відсотки чистого доходу»; 29 — оподатковувана «позитивне
        // значення (рядок 28 – 28.7 – 28.8 – 28.9)» (пп. 135.2.1.12, 135.2.1.13);
        // not the royalty within the limit — the formula would tax it
        DiaRow {
            kind: WithdrawalKind::RoyaltyExcess,
            total: Some("28"),
            detail: Some("28.1"),
            taxable: "29",
            credit_column: true,
            deductions: &[
                (Deduction::PermanentEstablishment, "28.7"),
                (Deduction::Person, "28.8"),
                (Deduction::Resident, "28.9"),
            ],
        },
        // 30–32 — contributions to the charter capital, joint activity, trust management (пп. 135.2.1.14, 141.9¹.2.11)
        DiaRow {
            kind: WithdrawalKind::CapitalContribution,
            total: None,
            detail: None,
            taxable: "30",
            credit_column: true,
            deductions: &[],
        },
        // 31
        DiaRow {
            kind: WithdrawalKind::JointActivityContribution,
            total: None,
            detail: None,
            taxable: "31",
            credit_column: true,
            deductions: &[],
        },
        // 32
        DiaRow {
            kind: WithdrawalKind::TrustManagement,
            total: None,
            detail: None,
            taxable: "32",
            credit_column: true,
            deductions: &[],
        },
        // 33 — payments to single tax payers above 20 % of the expenses (пп. 135.2.1.15, 141.9¹.2.12)
        DiaRow {
            kind: WithdrawalKind::SingleTaxPaymentsExcess,
            total: None,
            detail: None,
            taxable: "33",
            credit_column: true,
            deductions: &[],
        },
        // 34 — transfers to own accounts abroad (пп. 135.2.1.16, 141.9¹.2.13)
        DiaRow {
            kind: WithdrawalKind::OwnAccountsAbroad,
            total: None,
            detail: None,
            taxable: "34",
            credit_column: true,
            deductions: &[],
        },
        // 35 — penalties, damages to a related person (пп. 135.2.1.17, 141.9¹.2.14)
        DiaRow {
            kind: WithdrawalKind::PenaltiesRelated,
            total: None,
            detail: None,
            taxable: "35",
            credit_column: true,
            deductions: &[],
        },
        // 36 — finance lease payments for an object not imported within 365 days (пп. 137.10.6)
        DiaRow {
            kind: WithdrawalKind::FinanceLeaseNotImported,
            total: None,
            detail: None,
            taxable: "36",
            credit_column: true,
            deductions: &[],
        },
        // 37 — the excess of the arm's-length price over the contract value of what was sold
        // (пп. 141.9¹.2.15, 141.9¹.3; column 17 of the appendix ТЦ), rate 18
        DiaRow {
            kind: WithdrawalKind::ArmLengthSale,
            total: None,
            detail: None,
            taxable: "37",
            credit_column: true,
            deductions: &[],
        },
        // 38 — the excess of the contract value of what was purchased over the arm's-length price
        // (column 19 of ТЦ), rate 18
        DiaRow {
            kind: WithdrawalKind::ArmLengthPurchase,
            total: None,
            detail: None,
            taxable: "38",
            credit_column: true,
            deductions: &[],
        },
        // 39 — improper advantage to an official (пп. 141.9¹.2.16), rate 18, no column 5
        DiaRow {
            kind: WithdrawalKind::ImproperAdvantageOfficial,
            total: None,
            detail: None,
            taxable: "39",
            credit_column: false,
            deductions: &[],
        },
        // 40 — improper advantage in a criminal offence (пп. 141.9¹.2.17), rate 18, no column 5
        DiaRow {
            kind: WithdrawalKind::ImproperAdvantageCrime,
            total: None,
            detail: None,
            taxable: "40",
            credit_column: false,
            deductions: &[],
        },
    ]
}

/// The row of a kind, or `None` if the appendix has no row for it.
pub fn dia_row(kind: WithdrawalKind) -> Option<DiaRow> {
    dia_rows().iter().copied().find(|r| r.kind == kind)
}

/// The kinds whose document holds the whole payment and the deductions: those whose rows have
/// [`DiaRow::deductions`].
pub fn payment_kinds() -> Vec<WithdrawalKind> {
    dia_rows()
        .iter()
        .filter(|r| !r.deductions.is_empty())
        .map(|r| r.kind)
        .collect()
}

/// The kinds a deduction field applies to.
pub fn deduction_kinds(deduction: Deduction) -> Vec<WithdrawalKind> {
    dia_rows()
        .iter()
        .filter(|r| r.deductions.iter().any(|(d, _)| *d == deduction))
        .map(|r| r.kind)
        .collect()
}

/// The whole payment and the deductions of a document `closing.capital_withdrawal` of a kind with
/// deductions. `None` if the kind has none or no payment is entered: the base is then the one
/// entered.
pub fn payment_of(h: &WithdrawalHeaderDraft) -> Option<(Amount, Vec<(Deduction, Amount)>)> {
    let row = dia_row(h.kind?)?;
    if row.deductions.is_empty() {
        return None;
    }
    // saturate: an operation with the base entered and no payment has none
    let payment = h.payment.unwrap_or(Amount::ZERO);
    if !payment.is_positive() {
        return None;
    }
    let deductions = row
        .deductions
        .iter()
        .map(|(d, _)| (*d, d.amount_of(h)))
        .collect();
    Some((payment, deductions))
}

/// The whole payment, the deductions used (by field) and the reduction of п. 60 of a kind.
#[derive(Debug, Clone, Default)]
struct KindPayments {
    payment: Amount,
    used: Vec<(Deduction, Amount)>,
    reduction: Amount,
}

type PaymentsByKind = std::collections::BTreeMap<WithdrawalKind, KindPayments>;

/// The whole payment and the used deductions of the posted `closing.capital_withdrawal` documents
/// of `from..=to`, by kind (the total rows and the deduction rows of the appendix ДІЯ). A document
/// of a kind with deductions but no payment entered gives its base as the payment. The register
/// keeps only the base, the credit and the tax (four resources at most).
fn payments_by_kind(
    ctx: &dyn PostingReads,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<PaymentsByKind> {
    let mut out = PaymentsByKind::new();
    let kinds = payment_kinds();
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![CapitalWithdrawal::CODE.to_string()]),
        from: Some(from),
        to: Some(to),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ..Default::default()
    })?;
    for doc in &docs {
        let h = WithdrawalHeader::read_draft(&doc.header).strict()?;
        let Some(kind) = h.kind.filter(|k| kinds.contains(k)) else {
            continue;
        };
        let (payment, by) = match payment_of(&h) {
            Some((payment, deductions)) => (
                payment,
                base_of_payment(
                    payment,
                    &deductions,
                    // saturate: a document without the field reduces nothing (it is not dividends
                    // from the profit of a year before the special conditions)
                    h.pre_transition_reduction.unwrap_or(Amount::ZERO),
                ),
            ),
            None => (
                // saturate: an operation with no base yet counts as 0
                h.base.unwrap_or(Amount::ZERO),
                base_of_payment(Amount::ZERO, &[], Amount::ZERO),
            ),
        };
        let e = out.entry(kind).or_default();
        e.payment += payment;
        e.reduction += by.reduction;
        for (deduction, amount) in by.used {
            match e.used.iter_mut().find(|(d, _)| *d == deduction) {
                Some((_, a)) => *a += amount,
                None => e.used.push((deduction, amount)),
            }
        }
    }
    Ok(out)
}

/// The base of an operation with the whole payment, its deductions and the reduction by the
/// object of the period before the special conditions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentBase {
    pub base: CapitalTaxBase,
    /// The deductions used, by field.
    pub used: Vec<(Deduction, Amount)>,
    /// The reduction of п. 60 used (not above what the deductions leave).
    pub reduction: Amount,
}

/// The base of an operation from its whole payment and deductions: the «позитивне значення» of the
/// payment less the deductions (the formula of the taxable row of the form; пп. 135.2.1.2 ПКУ: the
/// sum «що перевищує» the contribution). The payment caps the deductions used, in the order of the
/// form, so that the rows of the appendix summed over the operations keep the formula (row 3 − 3.1
/// − … − 5 = row 6). Dividends from the profit of a period before the special conditions are also
/// reduced by the object of that period (ПКУ абз. 2 п. 60 підрозд. 4 розд. XX). The form has no row
/// for this: row 2 is then less than its formula gives by the reduction.
pub fn base_of_payment(
    payment: Amount,
    deductions: &[(Deduction, Amount)],
    reduction: Amount,
) -> PaymentBase {
    let mut left = CapitalTaxBase::excess(payment, Amount::ZERO);
    let mut used = Vec::new();
    for (field, amount) in deductions {
        let part = amount.max_of(Amount::ZERO).min_of(left.amount());
        left = left.less(CapitalTaxBase::excess(part, Amount::ZERO));
        used.push((*field, part));
    }
    let reduction = reduction.max_of(Amount::ZERO).min_of(left.amount());
    PaymentBase {
        base: CapitalTaxBase::excess(left.amount(), reduction),
        used,
        reduction,
    }
}

/// Dividends from the profit of a year with a part on the general conditions (ПКУ абз. 2 п. 60
/// підрозд. 4 розд. XX): every part of every payment (by payment, participant and decision) with
/// its reduction by the object of that year, as a running total over all the decisions on the
/// profit of the year and all the tax years of the payments.
#[derive(Debug, Clone, Default)]
pub struct PreTransition {
    pub parts: Vec<PreTransitionPart>,
    pub years: Vec<PreTransitionYear>,
}

/// A part of a dividend payment from the profit of a year with a part on the general conditions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreTransitionPart {
    pub payment: Id,
    pub date: Date,
    pub decision: Id,
    pub period: engine::ports::ProfitPeriod,
    /// The dividends of this part before the taxes withheld.
    pub gross: Amount,
    /// Of these, the dividends from the profit of the general-conditions part of the year (the
    /// whole part in a year wholly on the general conditions; likewise in the year of a change).
    pub before: Amount,
    /// The reduction by the object of the year (`gross − base`).
    pub reduction: Amount,
}

/// Facts about a profit year with a part on the general conditions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreTransitionYear {
    pub period: engine::ports::ProfitPeriod,
    /// The object of taxation of the year (of its part on the general conditions).
    pub object: Amount,
    pub paid_outside: Amount,
    /// The regime changed during the year: only the part of the profit earned under the general
    /// conditions is reduced.
    pub transition: bool,
}

impl PreTransition {
    /// The reduction of the dividends that `payment` pays (all its parts).
    pub fn reduction_of(&self, payment: &Id) -> Amount {
        self.parts
            .iter()
            .filter(|p| p.payment == *payment)
            .map(|p| p.reduction)
            .sum()
    }

    /// The facts of the year of profit `period`.
    pub fn year(&self, period: engine::ports::ProfitPeriod) -> Option<&PreTransitionYear> {
        self.years.iter().find(|y| y.period == period)
    }
}

/// The [`PreTransition`] of `org` (empty without the port `DividendPayments`). It takes the profit
/// years of posted decisions that have a part on the general conditions ([`regime_periods`]) and an
/// object entered, and the parts of the payments of each year in payment order (date, then the
/// order of posting). Within a decision the dividends from the profit of the general part come
/// first («спершу»): the decision does not say which payment pays which part.
pub fn pre_transition(ctx: &dyn engine::PostingReads, org: &Id) -> Result<PreTransition> {
    use crate::domain::pre_transition::{PeriodProfit, part_bases};
    let Some(port) = ctx.port::<dyn engine::ports::DividendPayments>() else {
        return Ok(PreTransition::default());
    };
    let profits = port.profits(ctx, org)?;
    let mut out = PreTransition::default();
    // Collects the profit years with a part on the general conditions and their facts (from the
    // first decision with the object: the decisions of a year say the same, and mod-finance rejects
    // others).
    for p in &profits {
        let (Some(period), Some(object)) = (p.period, p.object) else {
            continue;
        };
        if out.year(period).is_some() {
            continue;
        }
        let parts = regime_periods(ctx, org, period.number())?;
        if parts.iter().all(|r| r.special) {
            continue;
        }
        out.years.push(PreTransitionYear {
            period,
            object,
            paid_outside: p.paid_outside,
            transition: parts.iter().any(|r| r.special),
        });
    }
    if out.years.is_empty() {
        return Ok(out);
    }
    let mut payments = port.payments(
        ctx,
        org,
        kernel::dates::FIRST_ACCEPTED,
        kernel::dates::OPEN_END,
    )?;
    // The order of posting of the port within a day (stable): the running total follows it.
    payments.sort_by_key(|p| p.date);
    for year in &out.years {
        // What is left of the general-part dividends of each decision of the year.
        let mut left: std::collections::BTreeMap<Id, Amount> = profits
            .iter()
            .filter(|p| p.period == Some(year.period))
            .map(|p| {
                let before = if year.transition {
                    // saturate: a decision that does not state the part of the general conditions
                    // reduces nothing (this can only overpay, never underpay)
                    p.before_transition.unwrap_or(Amount::ZERO).min_of(p.amount)
                } else {
                    p.amount
                };
                (p.decision, before)
            })
            .collect();
        let mut parts = Vec::new();
        for pay in &payments {
            let Some(decision) = pay.decision else {
                continue;
            };
            let Some(rest) = left.get_mut(&decision) else {
                continue;
            };
            let before = pay.gross.max_of(Amount::ZERO).min_of(*rest);
            *rest -= before;
            parts.push(PreTransitionPart {
                payment: pay.payment,
                date: pay.date,
                decision,
                period: year.period,
                gross: pay.gross,
                before,
                reduction: Amount::ZERO,
            });
        }
        let profit = PeriodProfit {
            object: year.object,
            paid_outside: year.paid_outside,
        };
        let before: Vec<Amount> = parts.iter().map(|p| p.before).collect();
        for (part, base) in parts.iter_mut().zip(part_bases(profit, &before)) {
            part.reduction = base.reduction;
        }
        out.parts.extend(parts);
    }
    Ok(out)
}

/// The text of the supplement to the return (ПКУ п. 46.4) about the dividend rows of the appendix
/// ДІЯ, where row 2 is less than the formula of the form by `gap` (whole hryvnias). It explains the
/// gap by the profit years whose dividends the period `from..=to` reduced.
pub fn supplement_text(pre: &PreTransition, gap: Amount, from: Date, to: Date) -> String {
    let hryvnias = |a: Amount| whole_hryvnias(Amount::new(regforms::round_amount_uah(a)));
    let mut why = Vec::new();
    for y in &pre.years {
        let reduced: Amount = pre
            .parts
            .iter()
            .filter(|p| p.period == y.period && from <= p.date && p.date <= to)
            .map(|p| p.reduction)
            .sum();
        if !reduced.is_positive() {
            continue;
        }
        // The dividends of the general part paid to the end of the period, with those outside.
        let paid: Amount = pre
            .parts
            .iter()
            .filter(|p| p.period == y.period && p.date <= to)
            .map(|p| p.before)
            .sum::<Amount>()
            + y.paid_outside;
        let n = y.period.number();
        let (whose, object) = if y.transition {
            (
                format!(
                    "частини {n} року на загальних умовах, протягом якої платник не був резидентом Дія Сіті — платником податку на особливих умовах"
                ),
                format!("за частину {n} року на загальних умовах"),
            )
        } else {
            (
                format!(
                    "{n} року, протягом якого платник не був резидентом Дія Сіті — платником податку на особливих умовах"
                ),
                format!("за {n} рік"),
            )
        };
        why.push(format!(
            "дивіденди виплачено за результатами {whose}; відповідно до абз. 2 п. 60 підрозд. 4 розд. XX ПКУ оподатковується перевищення дивідендів ({} грн) над об'єктом оподаткування {object} ({} грн, рядок 04 декларації за {n} рік)",
            hryvnias(paid),
            hryvnias(y.object),
        ));
    }
    format!(
        "Рядок 2 додатка ДІЯ менший за різницю рядка 1 і рядків 1.1–1.3 на {} грн: {}",
        whole_hryvnias(gap),
        why.join("; ")
    )
}

/// Whole hryvnias with the groups of the thousands: 600 000,00 → «600 000».
fn whole_hryvnias(v: Amount) -> String {
    kernel::format_amount_ua(v)
        .trim_end_matches(",00")
        .to_string()
}

/// The kind for the adjusted profit of a controlled foreign company (пп. 141.9¹.4 ПКУ, 18 %). The
/// appendix ДІЯ has no row for it: the return declares its tax in line 06.1 КІК (`R0061G3`; the
/// appendix КІК J0114430 is «до рядка 06.1 КІК»), and line 17 = 06 + 06.1 КІК + 06.3 ДІЯ equals the
/// credit of 641. A provisional decision, awaits clarification. The program does not build the
/// appendix КІК itself (the computation of ст. 39² from the data of the foreign company): the
/// return warns ([`cfc_appendix_text`]).
pub const CFC_KIND: WithdrawalKind = WithdrawalKind::CfcAdjustedProfit;

/// The warning of a return with line 06.1 КІК.
pub fn cfc_appendix_text(amount: Amount) -> String {
    format!(
        "Рядок 06.1 КІК ({}) заповнено сумою податку на виведений капітал зі скоригованого прибутку контрольованої іноземної компанії (пп. 141.9¹.4 ПКУ) за обліком — тимчасове рішення, правило уточнюється. Додаток КІК (J0114430) з розрахунком прибутку контрольованої іноземної компанії (ст. 39² ПКУ) програма не формує: додайте його в програмі подання звітності",
        crate::domain::format::money(amount)
    )
}

/// Document type code of the return of the funds or property provided by an operation equated to
/// the withdrawal of capital (пп. 137.10.5 ПКУ).
pub const CAPITAL_WITHDRAWAL_RETURN: &str = CapitalWithdrawalReturn::CODE;

/// What came back to the resident under an operation (пп. 137.10.5 ПКУ, document
/// `closing.capital_withdrawal_return`): the row of the appendix ДІЯ (42–45) and the kinds of operations
/// whose tax it reduces.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ReturnKind {
    #[value(code = "FIN_AID", label = "Повернення фінансової допомоги")]
    FinAid,
    #[value(
        code = "GOODS_RECEIVED",
        label = "Отримання оплачених товарів (робіт, послуг)"
    )]
    GoodsReceived,
    #[value(
        code = "PAYMENT_RECEIVED",
        label = "Надходження оплати за поставлені товари (роботи, послуги)"
    )]
    PaymentReceived,
    #[value(
        code = "INVESTMENT_PROCEEDS",
        label = "Повернення коштів (майна) від об'єктів інвестицій за межами України"
    )]
    InvestmentProceeds,
}

impl ReturnKind {
    /// The row of the appendix ДІЯ.
    pub fn row(self) -> &'static str {
        match self {
            ReturnKind::FinAid => "42",
            ReturnKind::GoodsReceived => "43",
            ReturnKind::PaymentReceived => "44",
            ReturnKind::InvestmentProceeds => "45",
        }
    }

    /// The kinds of operations whose tax the return reduces.
    pub fn kinds(self) -> &'static [WithdrawalKind] {
        match self {
            ReturnKind::FinAid => &[WithdrawalKind::FinAidNonresident],
            ReturnKind::GoodsReceived | ReturnKind::InvestmentProceeds => {
                &[WithdrawalKind::InvestmentAbroad]
            }
            ReturnKind::PaymentReceived => &[WithdrawalKind::NonresidentOverdue365],
        }
    }
}

/// The codes and labels of [`ReturnKind`] (the dimension `returnKind`).
pub const RETURN_KIND_VALUES: &[(&str, &str)] = ReturnKind::OPTIONS;

/// The returns of a period by what came back: the returned amount and the decrease of the tax
/// (both positive), in the order of [`RETURN_KINDS`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReturnTotal {
    pub return_kind: ReturnKind,
    pub returned: Amount,
    pub tax: Amount,
}

/// Turnovers of the returns of the register for `from..=to` (the movements of the operations have
/// no `returnKind`).
pub fn return_totals(
    ctx: &dyn PostingReads,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<Vec<ReturnTotal>> {
    let f = CapitalTaxRecord::F;
    let rows = ctx.turnovers(
        CAPITAL_TAX_REGISTER,
        org,
        from,
        to,
        &DimFilter::new(),
        &[f.return_kind.name()],
        Periodicity::None,
    )?;
    let mut out: Vec<ReturnTotal> = Vec::new();
    for r in &rows {
        let Some(kind) = r.dim(f.return_kind.name()).and_then(ReturnKind::parse) else {
            continue;
        };
        let t = ReturnTotal {
            return_kind: kind,
            // The return is an expense of the register: net turnovers are negative.
            returned: -r.net_amount(f.returned.name())?,
            tax: -r.net_amount(f.tax.name())?,
        };
        if !(t.returned.is_zero() && t.tax.is_zero()) {
            out.push(t);
        }
    }
    // In the order of the rows 42–45.
    out.sort_by_key(|t| t.return_kind);
    Ok(out)
}

#[cfg(test)]
mod tests;
