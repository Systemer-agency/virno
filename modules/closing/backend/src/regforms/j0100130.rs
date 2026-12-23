//! The profit tax return J0100130 («Податкова декларація з податку на прибуток підприємств», наказ
//! Мінфіну від 20.10.2015 № 897 у ред. наказу від 20.02.2023 № 101 зі змінами 2023–2026 — XSD
//! `engine/crates/regforms/xsd/J0100130`) with the appendix РІ (J0111830) as DPS XML through
//! `regforms`.
//!
//! The figures come from the closing step `closing.profit_tax` ([`compute_profit_tax`]), rounded to
//! whole hryvnias line by line (ПКУ п. 46.3; `DGdecimal0`), and the derived lines are computed from
//! the rounded ones:
//! * 01 `R001G3` — income by the accounting rules without indirect taxes (form 2-м line 2280);
//! * 02 `R002G3` — the financial result before taxation (line 2290, a loss is negative);
//! * 03 `R003G3` — the differences of appendix РІ (`R003G3` of РІ = increases − decreases): 1.1.1
//!   accounting depreciation (+), 1.1.2 accounting residual value of disposed fixed assets (+),
//!   1.2.1 АМ tax depreciation (−), 1.2.2 tax residual value (−) — ПКУ пп. 138.1, 138.2; 2.1.1
//!   provisions formed (+, пп. 139.1.1), 2.2.1 expenses covered from them (−, пп. 139.1.2), 2.1.2
//!   the reserve for doubtful debts formed (+, пп. 139.2.1), 2.2.2 its release (−, пп. 139.2.2);
//!   3.2.4 the negative object of taxation of previous years (−, п. 140.4.4);
//! * 04 `R004G3` = 02 + 03 — the object of taxation;
//! * 06 `R006G1` = 18.00, `R006G3` = max(0, 04 − 05) × 18 % (п. 136.1);
//! * 17 `R017G3` = 06; 18 `R018G3` is line 17 of the previous period of the year (quarterly payers,
//!   п. 137.4) if that period was on the same conditions. Line 17 of a period on the special
//!   conditions of a Дія Сіті resident is the tax on withdrawn capital, not the tax of ст. 134, so
//!   after such a period line 18 is 0 (and the other way round); 19 `R019G3` = 17 − 18.
//!
//! A Дія Сіті resident on the special conditions files the return with the flag `H0105` and the
//! appendix ДІЯ (J0115030, `HD15`). The year's operations equated to the withdrawal of capital go
//! by kind to the rows of [`crate::queries::capital_tax::dia_rows`] (total, «у тому числі», taxable
//! with the rate 9, or 18 in rows 37–40: columns 3, 5 (the used tax on the income of a non-resident
//! of п. 141.4) and 6 = positive (column 3 × column 4 / 100 − column 5)). The returns of the funds
//! (property) of earlier operations go to rows 42–45 with the sign «–» and their sum to row 41
//! (column 6 = column 3 × 9 / 100, negative; пп. 137.10.5 ПКУ, document
//! `closing.capital_withdrawal_return`). Row 46 column 6 is the sum, and line 06.3 ДІЯ `R0063G3` =
//! row 46. The tax on the adjusted profit of a CFC (no row in ДІЯ) is line 06.1 КІК `R0061G3` (a
//! provisional decision, awaits clarification); 17 = 06.1 КІК + 06.3 ДІЯ. Line 01 is the income by
//! the accounting rules from 1 January to the end of the period ([`year_income`], «рядок 01
//! заповнюється обов'язково»: the form gives line 01 without exceptions; the income «протягом
//! усього календарного року»). Lines 02–06 of ст. 134 stay empty (пп. 137.10.1: the resident «не
//! визначають окремо об'єкт оподаткування»; line 04 is that object, the rest awaits clarification).
//! The period is the year (parameter `closing.diia_capital_tax_period`).
//!
//! Period: an annual payer files for the year (`H02`), a quarterly one for the quarter, the
//! half-year, nine months and the year (`H01`), as [`crate::queries::profit_tax_regime`] decides.
//! The flags of the financial statements follow the reporting framework of the organization
//! (`HF6`/`HF7` — small enterprise J0901107, `HF8`/`HF9` — micro J0901205, `HF1`…`HF5` — full
//! forms). The return links the statements of the same framework (`LINKED_DOCS`, п. 46.2 ПКУ) when
//! the statements module registers them: J0901107, J0901205, or J0900108 + J0900207 (and for the
//! year J0900904 or J0901602 by the policy option `statements.cashFlowMethod`, J0901005 and the
//! notes J0901301).
//!
//! The appendix АМ (J0110630, [`crate::regforms::j0110630`]) goes with the appendix РІ when the
//! differences are applied and the assets module gives the tax depreciation by tax group: the line
//! 1.2.1 АМ of РІ is its line 1.2.1 (flag `HD8`).

use crate::rules::notices::{ClosingFormNotice, ClosingNotice};
use chrono::Datelike;
use engine::core_catalogs::{OrganizationData, ReportingFramework};
use engine::kinds::Organization;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::Kind;
use kernel::Percent;
use regforms::forms::{self as form, Dec0, Fixed};
use regforms::{Check, FieldSpec, FillRequest, Filled, FormData, FormPackage, TaxPeriodKind};
use serde::Serialize;

use crate::closing::{ProfitTaxComputation, compute_profit_tax, reserve_remark, reserve_warnings};
use crate::queries::profit_tax_regime::regime;
use crate::regforms::j0100130_dia::apply_supplement;
pub use crate::regforms::j0100130_dia::{
    DiaCell, DiaValues, SUPPLEMENT_REFUSED, SUPPLEMENT_REFUSED_LABEL, SUPPLEMENT_TEXT,
    SUPPLEMENT_TEXT_LABEL, dia_field_specs, dia_values, proposed_supplement,
};
use crate::regforms::j0110630::{AmValues, J0110630, am_form, am_values};
use crate::regforms::j0111630::{
    AvValues, ZpValues, dividend_advance_values, with_advance_annexes, with_advance_package,
};

/// Code of the return.
pub const J0100130: &str = "J0100130";
/// Code of the appendix РІ.
pub const J0111830: &str = "J0111830";
/// Code of the appendix ДІЯ (the tax of a Дія Сіті resident on the special conditions, line
/// 06.3 ДІЯ).
pub const J0115030: &str = "J0115030";

/// Financial statements of a small enterprise (forms 1-м, 2-м), filed with the return.
pub const J0901107: &str = "J0901107";
/// Financial statements of a micro enterprise (forms 1-мс, 2-мс).
pub const J0901205: &str = "J0901205";
/// Full statements: the balance sheet (form 1), the income statement (form 2), the cash flow
/// statement (form 3) and the statement of changes in equity (form 4).
pub const FULL_STATEMENTS: [&str; 4] = ["J0900108", "J0900207", "J0900904", "J0901005"];
/// The cash flow statement by the indirect method (form 3-н), filed instead of form 3 when the
/// accounting policy says so (`statements.cashFlowMethod = INDIRECT`).
pub const J0901602: &str = "J0901602";
/// The notes to the annual statements (form 5), filed with the full annual statements.
pub const J0901301: &str = "J0901301";

/// Whole-hryvnia values of the return and its appendix.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReturnValues {
    pub r001: Dec0,
    pub r002: Dec0,
    pub r003: Dec0,
    pub r004: Dec0,
    pub r006: Dec0,
    pub r017: Dec0,
    pub r018: Dec0,
    pub r019: Dec0,
    /// Appendix РІ is filed.
    pub ri: bool,
    pub ri_0111: Dec0,
    pub ri_0112: Dec0,
    pub ri_0121: Dec0,
    pub ri_0122: Dec0,
    /// 1.1.1.1 the write-down and the impairment losses (п. 138.1 абз. 3).
    pub ri_01111: Dec0,
    /// 1.2.1.1 the revaluation within the earlier write-down (п. 138.2 абз. 4).
    pub ri_01211: Dec0,
    /// 1.2.1.2 the reversal of the impairment (п. 138.2 абз. 5).
    pub ri_01212: Dec0,
    /// 3.1.15 the purchases from single tax payers above the share of the expenses of the
    /// previous year (пп. 140.5.17).
    pub ri_03115: Dec0,
    /// 2.1.1 provisions formed (пп. 139.1.1).
    pub ri_0211: Dec0,
    /// 2.1.2 reserve for doubtful debts formed (пп. 139.2.1).
    pub ri_0212: Dec0,
    /// 2.2.1 expenses covered from provisions (пп. 139.1.2).
    pub ri_0221: Dec0,
    /// 2.2.2 release of the reserve for doubtful debts (пп. 139.2.2).
    pub ri_0222: Dec0,
    /// 2.1.3 write-off of receivables over the reserve (пп. 139.2.1 абз. 3; gap А2).
    pub ri_0213: Dec0,
    /// 2.2.3 written-off receivables that meet пп. 14.1.11, also at the expense of the reserve
    /// (пп. 139.2.2; gap А2).
    pub ri_0223: Dec0,
    pub ri_0324: Dec0,
    pub ri_001: Dec0,
    pub ri_002: Dec0,
    pub ri_003: Dec0,
    /// The return of a Дія Сіті resident on the special conditions (H0105).
    pub special: bool,
    /// 06.1 КІК — the tax on the adjusted profit of a controlled foreign company of a resident on
    /// the special conditions (пп. 141.9¹.4 ПКУ; a provisional decision, awaits clarification).
    pub r0061: Dec0,
    /// 06.3 ДІЯ — row 46 of the appendix ДІЯ.
    pub r0063: Dec0,
    /// The appendix ДІЯ (special conditions only).
    pub dia: Option<DiaValues>,
    /// The appendix АМ, built when the differences are applied and the assets module gives the
    /// figures by tax group ([`crate::regforms::j0110630`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub am: Option<AmValues>,
    /// The annual return of the special conditions also carries the lines 01–06 of the general
    /// part of the year before the transition
    /// ([`crate::queries::capital_tax::ANNUAL_RETURN_COMBINES_PARTS`]).
    pub combined: bool,
    /// The appendix АВ (dividends paid in the period; gap А3).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub av: Option<AvValues>,
    /// The appendix ЗП (advance payments to credit; gap А3).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zp: Option<ZpValues>,
    /// 16 ЗП — the decrease of the tax (= 16.4.1 ЗП).
    pub r016: Dec0,
    /// 20 АВ — the advance of the period (line 6 АВ); 21 — that of the previous period of the
    /// year (quarterly payers); 22 = 20 АВ − 21.
    pub r020: Dec0,
    pub r021: Dec0,
    pub r022: Dec0,
}

/// The values of the return from a computation; `previous_r017` — line 17 of the previous
/// reporting period of the year (zero for the first period and for annual payers).
pub fn return_values(c: &ProfitTaxComputation, previous_r017: Dec0, rate: Percent) -> ReturnValues {
    let mut v = ReturnValues {
        r001: Dec0::round_uah(c.income.decimal()),
        r002: Dec0::round_uah(c.accounting_profit.decimal()),
        ..Default::default()
    };
    v.ri = c.tax_differences || !c.losses_deducted.is_zero();
    if v.ri {
        if c.tax_differences {
            v.ri_0111 = Dec0::round_uah(c.assets.accounting_depreciation.decimal());
            v.ri_0112 = Dec0::round_uah(c.assets.disposed_book_value.decimal());
            v.ri_0121 = Dec0::round_uah(c.assets.tax_depreciation.decimal());
            // Line 1.2.1 АМ is line 1.2.1 of the appendix АМ (its примітка 1): the sum of the rows,
            // each rounded separately. The groups 10, 11 take no part in the differences at all
            // (ПКУ пп. 14.1.138). The tax depreciation of a group that has no row but is still a
            // fixed asset (13 — natural resources, «Х» in А13, unverified) stays in the line,
            // rounded separately.
            let am = am_values(&c.assets.groups);
            if am.is_filled() {
                v.ri_0121 = am.r00121
                    + Dec0::round_uah(
                        (c.assets.tax_depreciation - am.depreciation_exact).decimal(),
                    );
            }
            // The groups without a row are kept for the warning of the package even when the
            // appendix has no row to file.
            if am.is_filled() || !am.without_row.is_empty() {
                v.am = Some(am);
            }
            v.ri_0122 = Dec0::round_uah(c.assets.disposed_tax_book_value.decimal());
            v.ri_01111 = Dec0::round_uah(c.assets.impairment.decimal());
            v.ri_01211 = Dec0::round_uah(c.assets.revaluation_gain.decimal());
            v.ri_01212 = Dec0::round_uah(c.assets.impairment_reversal.decimal());
            v.ri_03115 = Dec0::round_uah(c.single_tax_purchases.excess.decimal());
            v.ri_0211 = Dec0::round_uah(c.reserves.provisions_formed.decimal());
            v.ri_0212 = Dec0::round_uah(c.reserves.doubtful_formed.decimal());
            // пп. 139.1.2 абз. 2, 3: expenses covered from provisions and their decrease to income
            v.ri_0221 = Dec0::round_uah(c.reserves.provisions_decrease().decimal());
            v.ri_0222 = Dec0::round_uah(c.reserves.doubtful_released.decimal());
            v.ri_0213 = Dec0::round_uah(c.reserves.written_off_over_reserve.decimal());
            v.ri_0223 = Dec0::round_uah(c.reserves.written_off_bad.decimal());
        }
        v.ri_0324 = Dec0::round_uah(c.losses_deducted.decimal());
        v.ri_001 =
            v.ri_0111 + v.ri_01111 + v.ri_0112 + v.ri_0211 + v.ri_0212 + v.ri_0213 + v.ri_03115;
        v.ri_002 = v.ri_0121
            + v.ri_01211
            + v.ri_01212
            + v.ri_0122
            + v.ri_0221
            + v.ri_0222
            + v.ri_0223
            + v.ri_0324;
        v.ri_003 = v.ri_001 - v.ri_002;
        v.r003 = v.ri_003;
    }
    v.r004 = v.r002 + v.r003;
    v.r006 = Dec0::round_uah(v.r004.max(Dec0::ZERO).decimal() * rate.fraction());
    v.r017 = v.r006;
    v.r018 = previous_r017;
    v.r019 = v.r017 - v.r018;
    v
}

/// The month that ends the previous reporting period of the year for a quarterly payer.
fn previous_period(period: Period) -> Option<Period> {
    match period.month() {
        6 | 9 | 12 => Some(period.prev_quarter()),
        _ => None,
    }
}

/// The previous reporting period of the year on the same conditions as the period ending with
/// `period` (`special` — the special conditions of a Дія Сіті resident): line 18 takes line 17 of
/// the same tax only. A previous period on other conditions declared another tax (the tax on
/// withdrawn capital vs. the tax of ст. 134 — п. 141.10 ПКУ), so it gives 0.
fn previous_same_regime(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<Option<Period>> {
    let part = crate::queries::capital_tax::regime_period_of(ctx, org, period.last_day())?;
    Ok(previous_period(period).filter(|p| p.last_day() >= part.from))
}

/// Values of the return of a Дія Сіті resident on the special conditions for the period ending with
/// `period`: the appendix ДІЯ from the register of the year to date, 06.3 ДІЯ = row 46, 06.1 КІК is
/// the tax of the kind [`crate::queries::capital_tax::CFC_KIND`] (the appendix ДІЯ has no row for
/// it; a provisional decision), 17 = 06.1 КІК + 06.3 ДІЯ (= the credit of 641). Line 18 is line 17
/// of the previous period of the year if the tax period is a quarter and that period was on the
/// special conditions too.
fn special_values(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<ReturnValues> {
    let to = period.last_day();
    // The first tax period of a resident that passes to the special conditions within the year
    // starts on the first day of that part (пп. 137.10.3 ПКУ).
    let from = crate::queries::capital_tax::regime_period_of(ctx, org, to)?.from;
    let kinds = crate::queries::capital_tax::kind_totals(ctx, org, from, to)?;
    let returns = crate::queries::capital_tax::return_totals(ctx, org, from, to)?;
    let rates = crate::queries::capital_tax::DiaRates::on(ctx, to)?;
    let dia = dia_values(&kinds, &returns, &rates);
    let previous = match crate::queries::capital_tax::tax_period(ctx, to)? {
        crate::queries::capital_tax::CapitalTaxPeriod::Year => Dec0::ZERO,
        crate::queries::capital_tax::CapitalTaxPeriod::Quarter => {
            match previous_same_regime(ctx, org, period)? {
                Some(p) => special_values(ctx, org, p)?.r017,
                None => Dec0::ZERO,
            }
        }
    };
    let r0061 = kinds
        .iter()
        .filter(|k| k.kind() == crate::queries::capital_tax::CFC_KIND)
        .map(|k| Dec0::round_uah(k.tax.decimal()))
        .sum();
    let mut v = ReturnValues {
        special: true,
        r0061,
        r0063: dia.r046,
        dia: Some(dia),
        ..Default::default()
    };
    // Line 17 = 06 + 06.1 КІК + 06.2 МПЗ + 06.3 ДІЯ + … (форма декларації); 06 is not filled.
    v.r017 = v.r0061 + v.r0063;
    v.r018 = previous;
    v.r019 = v.r017 - v.r018;
    Ok(v)
}

/// Line 01 of a resident's return on the special conditions: the income by the accounting rules
/// (the income statement, without the indirect taxes) from 1 January to the end of `period`, in
/// whole hryvnias. In the year of the transition it is the income of the whole calendar year; when
/// the status is lost, it is the year's income to the last day of the quarter in which the status
/// is lost.
fn year_income(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<Dec0> {
    let from = period.year_start().first_day();
    let is = crate::ports::income_statement::totals(ctx, org, from, period.last_day())?;
    Ok(Dec0::round_uah(is.income.decimal()))
}

/// Values of the return for the period ending with `period` (3, 6, 9 or 12).
pub fn values_for(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
) -> Result<(ProfitTaxComputation, ReturnValues)> {
    let mut c = compute_profit_tax(ctx, org, period)?;
    if c.part.special {
        // As ст. 134 does not apply, the computation stays for information only, without the tax.
        c.declared_object = Amount::ZERO;
        c.tax = Amount::ZERO;
        c.delta = Amount::ZERO;
        let mut v = special_values(ctx, org, period)?;
        // Line 01 is the income from 1 January.
        let r001 = year_income(ctx, org, period)?;
        v.r001 = r001;
        // An annual payer declares the general part before the transition in the same annual
        // return: lines 02–06 of that part, 17 = 06 + 06.1 КІК + 06.3 ДІЯ (unverified). Line 01 is
        // the income of the whole year («дохід, отриманий протягом усього календарного року»; ЗІР
        // 102.24).
        if let Some(general) = combined_general_part(ctx, org, period)? {
            let to = Period::new(period.year(), general.to.month())
                .map_err(|e| Error::internal(e.to_string()))?;
            let g = compute_profit_tax(ctx, org, to)?;
            let gv = return_values(&g, Dec0::ZERO, g.rate);
            v = ReturnValues {
                special: true,
                combined: true,
                r001,
                r0061: v.r0061,
                r0063: v.r0063,
                dia: v.dia,
                ..gv
            };
            v.r017 = v.r006 + v.r0061 + v.r0063;
            v.r018 = Dec0::ZERO;
            v.r019 = v.r017;
            return Ok((g, v));
        }
        return Ok((c, v));
    }
    let previous = if c.regime.yearly() {
        None
    } else {
        match previous_same_regime(ctx, org, period)? {
            Some(p) => Some(values_for(ctx, org, p)?.1),
            None => None,
        }
    };
    // Line 17 and line 20 АВ of the previous period of the year (a quarterly payer).
    let (previous_r017, previous_r020) = match &previous {
        Some(p) => (p.r017, p.r020),
        None => Default::default(),
    };
    let mut v = return_values(&c, previous_r017, c.rate);
    // The advance payment on the dividends (gap А3): the appendices АВ and ЗП, lines 16, 20–22.
    let (av, zp) = dividend_advance_values(ctx, org, period, v.r006 + v.r0061, c.rate)?;
    if let Some(a) = &av {
        v.r020 = a.r6;
    }
    v.r021 = previous_r020;
    v.r022 = v.r020 - v.r021;
    if let Some(z) = &zp {
        v.r016 = z.r016;
    }
    v.r017 -= v.r016;
    v.r019 = v.r017 - v.r018;
    v.av = av;
    v.zp = zp;
    Ok((c, v))
}

/// The general part of the year that the annual return ending with `period` combines with the
/// special one: an annual payer, the annual return, a transition within the year.
pub fn combined_general_part(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
) -> Result<Option<crate::queries::capital_tax::RegimePeriod>> {
    if !crate::queries::capital_tax::ANNUAL_RETURN_COMBINES_PARTS
        || !period.is_year_end()
        || !regime(ctx, org, period.year())?.yearly()
    {
        return Ok(None);
    }
    crate::queries::capital_tax::general_part_before_special(ctx, org, period.year())
}

/// A return of a year whose books started after 1 January is cumulative from 1 January (п. 137.1
/// ПКУ) and takes the income and the expenses of the months before the start from the document
/// «Обороти до початку обліку» through the frame of the year. Without that document it shows only
/// the months in the program, and this warning says so and names the document that adds them.
/// `None` if the books cover the period or the turnovers are entered.
fn pre_start_missing(ctx: &ReadCtx<'_>, req: &FillRequest) -> Result<Option<String>> {
    let end = req.period.last_day();
    let frame = engine::year_frame::YearFrame::of_date(ctx, &req.org, end)?;
    let Some((from, before)) = frame.pre_start_range() else {
        return Ok(None);
    };
    let start = frame.books_from();
    if end < start
        || frame
            .pre_start(ctx)?
            .has(&engine::year_frame::PreStartPart::Turnovers)
    {
        return Ok(None);
    }
    Ok(Some(format!(
        "Облік у програмі ведеться з {start}: декларація за {period} складається з початку року, а доходів і витрат з {from} до {before} програма не має — вона показує лише {start}–{end}. Якщо підприємство працювало до {start}, внесіть їх документом «Обороти до початку обліку» (розділ «Головне»)",
        start = kernel::format_date_ua(start),
        end = kernel::format_date_ua(end),
        from = kernel::format_date_ua(from),
        before = kernel::format_date_ua(before),
        period = req.period.label(),
    )))
}

/// The form package of the return.
pub fn package() -> FormPackage {
    // The appendices АВ and ЗП of the advance payment on the dividends (gap А3).
    with_advance_package(FormPackage::new(J0100130)
        .title("Податкова декларація з податку на прибуток підприємств")
        .norm(
            "ПКУ розд. III; наказ Мінфіну від 20.10.2015 № 897 у ред. наказу від 20.02.2023 № 101",
        )
        .from_year_start(&[
            TaxPeriodKind::Quarter,
            TaxPeriodKind::HalfYear,
            TaxPeriodKind::NineMonths,
            TaxPeriodKind::Year,
        ], regforms::PreStart::Include /* the income statement of the year takes the turnovers «до початку обліку» through the frame (IncomeStatementTotals, `profit_tax::pre_start_tax`); without them the fill says so (`pre_start_missing`) */)
        .valid_from(kernel::period!(2023, 12))
        // The calendar of the reporting: the periods filed, the tax by п. 57.1 ПКУ, whole UAH.
        .filed_for(super::j0100130_periods::files_period)
        .pays_in_whole_hryvnias(engine::kinds::Tax::PROFIT_TAX, regforms::PayTerm::AfterFiling)
        .annex(J0111830)
        .annex(J0110630)
        .annex(J0115030)
        .linked(J0901107)
        .linked(J0901205)
        .linked(FULL_STATEMENTS[0])
        .linked(FULL_STATEMENTS[1])
        .linked(FULL_STATEMENTS[2])
        .linked(J0901602)
        .linked(FULL_STATEMENTS[3])
        .linked(J0901301)
        .field(
            FieldSpec::new("R001G3", "01", "Дохід від будь-якої діяльності")
                .keep_zero(),
        )
        .field(
            FieldSpec::new("R002G3", "02", "Фінансовий результат до оподаткування")
                .keep_zero(),
        )
        .field(FieldSpec::new("R003G3", "03 РІ", "Різниці"))
        .field(
            FieldSpec::new("R004G3", "04", "Об'єкт оподаткування")
                .keep_zero(),
        )
        .field(
            FieldSpec::new("R006G3", "06", "Податок на прибуток")
                .keep_zero(),
        )
        .field(
            FieldSpec::new("R0061G3", "06.1 КІК", "Податок на прибуток контрольованої іноземної компанії (додаток КІК)"),
        )
        .field(
            FieldSpec::new("R0063G3", "06.3 ДІЯ", "Податок на прибуток резидента Дія Сіті — платника податку на особливих умовах")
                .keep_zero(),
        )
        .field_of(
            J0115030,
            FieldSpec::new("R046G6", "46", "Усього (переноситься до рядка 06.3 ДІЯ)")
                .keep_zero(),
        )
        .field(
            FieldSpec::new("R017G3", "17", "Податок за звітний період")
                .keep_zero(),
        )
        .field(
            FieldSpec::new("R018G3", "18", "Податок попереднього звітного періоду"),
        )
        .field(
            FieldSpec::new("R019G3", "19", "Зміна податку")
                .keep_zero(),
        )
        .check(Check::new(
            "R004G3 = R002G3 + R0021G3 + R003G3",
            "Рядок 04 = рядок 02 + рядок 02.1 ЄП + рядок 03 РІ (ред. наказу № 249)",
        ))
        // The rate is the one of the return (`R006G1`, the dated norm `closing.profit_tax_rate`,
        // п. 136.1 ПКУ), not a constant: a change of the rate by law must not fail the check.
        .check(Check::new(
            "R006G3 = round(max(0, R004G3 - R005G3) * R006G1 / 100, 0)",
            "Рядок 06 = (рядок 04 − рядок 05) × ставка (графа 1 рядка 06)",
        ))
        .check(Check::new(
            "R019G3 = R017G3 - R018G3",
            "Рядок 19 = рядок 17 − рядок 18",
        ))
        .check(Check::new(
            "R017G3 = R006G3 + R0061G3 + R0063G3 - R016G3",
            "Рядок 17 = рядок 06 + рядок 06.1 КІК + рядок 06.3 ДІЯ − рядок 16 ЗП",
        ))
        .check(Check::new(
            "R0063G3 = J0115030.R046G6",
            "Рядок 06.3 ДІЯ = рядок 46 графи 6 додатка ДІЯ",
        ))
        .fields_from(J0115030, dia_field_specs())
        // ПКУ п. 46.4: «Наявність доповнення» (HJ1) and its text (T1RXXXXG2S, a row
        // per line)
        .field(FieldSpec::new("HJ1", "Доповнення", "Наявність доповнення"))
        .table(
            regforms::TableSpec::new("Доповнення", "Доповнення (п. 46.4 ПКУ)")
                .column(FieldSpec::column("T1RXXXXG2S", "2", "Зміст")),
        )
        // The decision of пп. 134.1.1: flag HJ2 and its text T2RXXXXG2S after HPAGES.
        .field(FieldSpec::new("HJ2", "Рішення", DECISION_LABEL))
        .table(
            regforms::TableSpec::new("Рішення", "Наявність рішення (пп. 134.1.1 ПКУ)")
                .column(FieldSpec::column("T2RXXXXG2S", "2", "Реквізити рішення")),
        )
        .param(
            engine::FieldMeta::text(SUPPLEMENT_TEXT, SUPPLEMENT_TEXT_LABEL)
                .hint("Порожнє — текст програми"),
        )
        .param(engine::FieldMeta::boolean(
            SUPPLEMENT_REFUSED,
            SUPPLEMENT_REFUSED_LABEL,
        ))
        .check(Check::new(
            "J0115030.R041G3 = J0115030.R042G3 + J0115030.R043G3 + J0115030.R044G3 + J0115030.R045G3",
            "Додаток ДІЯ: рядок 41 = рядок 42 + 43 + 44 + 45",
        ))
        .check(Check::new(
            "J0115030.R041G6 = round(J0115030.R041G3 * 9 / 100, 0)",
            "Додаток ДІЯ: графа 6 рядка 41 = графа 3 × 9 / 100",
        ))
        .check(Check::new(
            "J0110630.R0117G3 = J0110630.R0102G3 + J0110630.R0103G3 + J0110630.R0104G3 + J0110630.R0105G3 + J0110630.R0106G3 + J0110630.R0107G3 + J0110630.R0108G3 + J0110630.R0109G3 + J0110630.R0112G3 + J0110630.R0114G3 + J0110630.R0115G3 + J0110630.R0116G3",
            "Додаток АМ: рядок А17 = сума рядків А1–А16 (графа 3)",
        ))
        .check(Check::new(
            "J0110630.R0207G3 = J0110630.R0201G3 + J0110630.R0202G3 + J0110630.R0203G3 + J0110630.R0204G3 + J0110630.R0205G3 + J0110630.R0206G3",
            "Додаток АМ: рядок Н7 = сума рядків Н1–Н6 (графа 3)",
        ))
        .check(Check::new(
            "J0110630.R0117G4 = J0110630.R0102G4 + J0110630.R0103G4 + J0110630.R0104G4 + J0110630.R0105G4 + J0110630.R0106G4 + J0110630.R0107G4 + J0110630.R0108G4 + J0110630.R0109G4 + J0110630.R0112G4 + J0110630.R0114G4 + J0110630.R0115G4 + J0110630.R0116G4",
            "Додаток АМ: рядок А17 = сума рядків А1–А16 (графа 4)",
        ))
        .check(Check::new(
            "J0110630.R0207G4 = J0110630.R0201G4 + J0110630.R0202G4 + J0110630.R0203G4 + J0110630.R0204G4 + J0110630.R0205G4 + J0110630.R0206G4",
            "Додаток АМ: рядок Н7 = сума рядків Н1–Н6 (графа 4)",
        ))
        .check(Check::new(
            "J0110630.R0117G5 = J0110630.R0102G5 + J0110630.R0103G5 + J0110630.R0104G5 + J0110630.R0105G5 + J0110630.R0106G5 + J0110630.R0107G5 + J0110630.R0108G5 + J0110630.R0109G5 + J0110630.R0112G5 + J0110630.R0114G5 + J0110630.R0115G5 + J0110630.R0116G5",
            "Додаток АМ: рядок А17 = сума рядків А1–А16 (графа 5)",
        ))
        .check(Check::new(
            "J0110630.R0207G5 = J0110630.R0201G5 + J0110630.R0202G5 + J0110630.R0203G5 + J0110630.R0204G5 + J0110630.R0205G5 + J0110630.R0206G5",
            "Додаток АМ: рядок Н7 = сума рядків Н1–Н6 (графа 5)",
        ))
        .check(Check::new(
            "J0110630.R00121G3 = J0110630.R0117G5 + J0110630.R0207G5",
            "Додаток АМ: рядок 1.2.1 = рядок А17 + рядок Н7 (графа 5)",
        ))
        .field_of(
            J0110630,
            FieldSpec::new("R00121G3", "1.2.1", "Усього амортизації (рядок А17 + рядок Н7, графа 5; переноситься до рядка 1.2.1 АМ додатка РІ)"),
        )
        .check(Check::new(
            "R003G3 = J0111830.R003G3",
            "Рядок 03 РІ = рядок 3 додатка РІ",
        ))
        .check(Check::new(
            "J0111830.R003G3 = J0111830.R001G3 - J0111830.R002G3",
            "Додаток РІ: різниці = збільшення − зменшення",
        )))
}

/// The rate as the percentage of `R006G1` with two decimals: 0.18 → 18.00.
pub(crate) fn rate_percent(rate: Percent) -> Decimal {
    let mut p = rate.value().round_dp_with_strategy(2, kernel::ROUNDING);
    p.rescale(2);
    p
}

fn period_month(req: &FillRequest) -> Result<Period> {
    Ok(req.period.end())
}

/// The field «Наявність рішення» of the return (наказ № 897, примітка 19): the text of the decision
/// not to apply the differences (`T2RXXXXG2S`, flag `HJ2`; the tags follow `HPAGES` in the XSD, and
/// they are mapped to the field of the form by the order of the elements; unverified, check with a
/// trial file), or the reason it cannot be filled.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DifferencesDecision {
    /// «Наказ № 5 від 05.01.2026» — filled in the returns of the first year of the decision.
    pub text: Option<String>,
    /// Why the field is not filled although the payer does not apply the differences.
    pub warning: Option<String>,
}

/// The label of the field «Наявність рішення» on the form.
pub const DECISION_LABEL: &str = "Прийнято рішення про незастосування коригувань фінансового результату до оподаткування на усі різниці";

/// The field «Наявність рішення» for the return of the period ending with `period`. ПКУ пп. 134.1.1
/// абз. 8: «Про прийняте рішення платник податку зазначає у податковій звітності з цього податку,
/// що подається за перший рік такої безперервної сукупності років». So the field is filled only in
/// the returns of the first year of the decision (the year of the policy option
/// `closing.noDifferencesFromYear`), and only when the payer really does not apply the differences
/// (income of the previous year ≤ 40 млн грн; `c.tax_differences` is the effective choice). It is
/// not filled for a Дія Сіті resident on the special conditions (ст. 134 does not apply).
pub fn differences_decision(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
    c: &ProfitTaxComputation,
) -> Result<DifferencesDecision> {
    if c.tax_differences || c.part.special {
        return Ok(DifferencesDecision::default());
    }
    let policy = crate::model::policy::ClosingPolicy::for_org(ctx, org, period.last_day())?;
    let year = period.year();
    let section = "в обліковій політиці (розділ «Закриття періоду»)";
    let Some(from) = policy.no_differences_from_year else {
        return Ok(DifferencesDecision {
            text: None,
            warning: Some(format!(
                "Поле «Наявність рішення» не заповнено: {section} не вказано рік, з якого не застосовуються податкові різниці. Якщо {year} — перший рік рішення, вкажіть рік, номер і дату наказу — у декларації за перший рік рішення його зазначають (пп. 134.1.1 ПКУ)"
            )),
        });
    };
    if from != i64::from(year) {
        return Ok(DifferencesDecision::default());
    }
    let number = policy
        .no_differences_order_number
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty());
    match (number, policy.no_differences_order_date) {
        (Some(n), Some(date)) => Ok(DifferencesDecision {
            text: Some(format!("Наказ № {n} від {}", kernel::format_date_ua(date))),
            warning: None,
        }),
        _ => Ok(DifferencesDecision {
            text: None,
            warning: Some(format!(
                "Поле «Наявність рішення» не заповнено: {year} — перший рік рішення не застосовувати податкові різниці, а {section} немає номера або дати наказу про це рішення (пп. 134.1.1 ПКУ)"
            )),
        }),
    }
}

/// The last day of the first reporting period of the edition of the form that the program fills
/// (накази Мінфіну від 11.05.2026 № 249 і від 02.06.2026 № 293, published in the first half of
/// 2026, so it is nine months of 2026). ПКУ п. 46.6 абз. 2: a new form applies from the reporting
/// period after its publication, so an original return of an earlier period was due on the previous
/// edition. п. 50.1: a clarifying return is filed on the form in force on the day of filing
/// (unverified: the publication dates of the orders).
pub const EDITION_FIRST_PERIOD_END: chrono::NaiveDate = kernel::date!(2026, 9, 30);

/// The warning of an original («звітна», «звітна нова») return of a period before the edition of
/// the form; `None` for a clarifying return and for the periods of the edition.
pub fn edition_warning(state: regforms::DocState, period: Period) -> Option<String> {
    let first = EDITION_FIRST_PERIOD_END;
    if state == regforms::DocState::Clarifying || period.last_day() >= first {
        return None;
    }
    Some(
        "Для цього періоду діяла попередня редакція форми декларації; ДПС може не прийняти J0100130 (п. 46.6 ПКУ). Після граничного строку подавайте уточнюючу декларацію — вона складається за формою, чинною на день подання (п. 50.1 ПКУ); код попередньої версії е-форми — перевірити".to_string(),
    )
}

/// The fill function of the return.
pub fn fill(ctx: &ReadCtx<'_>, req: &FillRequest) -> Result<Filled> {
    let organization = ctx.catalog_item_of(Organization::CODE, &req.org)?;
    if engine::core_catalogs::OrgKind::of(&organization)? == engine::core_catalogs::OrgKind::Fop {
        return Err(Error::business(
            "Фізична особа — підприємець не подає декларацію з податку на прибуток підприємств (п. 133.1 ПКУ)",
        ));
    }
    let period = period_month(req)?;
    // The tax system at the end of the reporting period (the dated tax profile).
    if !ctx
        .tax_profile(&req.org, period.last_day())?
        .tax_system
        .is_general()
    {
        return Err(Error::business(
            "Організація на спрощеній системі оподаткування не подає декларацію з податку на прибуток підприємств",
        ));
    }
    let part = crate::queries::capital_tax::regime_period_of(ctx, &req.org, period.last_day())?;
    if part.special {
        return fill_special(ctx, req, &organization, period, part);
    }
    let r = regime(ctx, &req.org, period.year())?;
    // The general part of the year before the special conditions (пп. 141.10.2 ПКУ): a quarterly
    // payer files its quarterly returns as usual; an annual payer declares it in the annual return
    // of the year together with the special part (`capital_tax::ANNUAL_RETURN_COMBINES_PARTS` —
    // unverified), so it has no return of its own.
    if r.yearly() && req.period.kind() != TaxPeriodKind::Year {
        let combined = if crate::queries::capital_tax::ANNUAL_RETURN_COMBINES_PARTS
            && !part.to_year_end()
        {
            format!(
                ": частину року на загальних умовах {} декларують у річній декларації за {} рік разом з додатком ДІЯ (рядки 02–06 — за цю частину, рядок 01 — дохід усього року, рядок 17 = 06 + 06.3 ДІЯ; п. 137.5 «в», пп. 137.10.3 ПКУ — перевірити)",
                crate::queries::capital_tax::period_text(part.from, part.to),
                period.year()
            )
        } else {
            String::new()
        };
        return Err(Error::field(
            "period",
            format!(
                "Податок на прибуток за {} рік визначається за рік (п. 137.5 ПКУ, облікова політика): декларація подається за рік{combined}",
                period.year()
            ),
        ));
    }
    let (c, v) = values_for(ctx, &req.org, period)?;
    let mut d = form::J0100130::new();
    if r.yearly() {
        d.H02 = true;
    } else {
        d.H01 = true;
    }
    set_general_lines(&mut d, &v, c.rate);
    d.R017G3 = uah(v.r017);
    d.R019G3 = uah(v.r019);
    if !v.r018.is_zero() {
        d.R018G3 = uah(v.r018);
    }
    if v.zp.is_some() {
        d.R016G3 = uah(v.r016);
        d.HD2 = true;
    }
    if v.av.is_some() {
        d.R020G3 = uah(v.r020);
        d.R021G3 = uah(v.r021);
        d.R022G3 = uah(v.r022);
        d.HD1 = true;
    }
    // НП(С)БО are the reporting standards of the organization.
    d.HD11 = true;
    let decision = differences_decision(ctx, &req.org, period, &c)?;
    if let Some(text) = &decision.text {
        d.HJ2 = true;
        d.T2RXXXXG2S.set(1, text.as_str());
    }
    // Only the accountant's own supplement (ПКУ п. 46.4): the program proposes none on these lines.
    let (supplement_warnings, supplement_confirm) = apply_supplement(&mut d, req, None)?;
    let linked = statement_flags(ctx, &mut d, &organization, period, req.period.kind())?;
    let mut filled = Filled::new(d).linked(&linked);
    for text in supplement_warnings {
        filled = filled.notice(Notice::new(ClosingFormNotice::SupplementRefused, text));
    }
    for text in supplement_confirm {
        filled = filled.notice(Notice::new(ClosingFormNotice::SupplementToConfirm, text));
    }
    filled = with_ri_annex(filled, &v);
    filled = with_advance_annexes(filled, &v, c.rate);
    if let Some(text) = decision.warning {
        filled = filled.notice(Notice::new(
            ClosingFormNotice::DifferencesDecisionMissing,
            text,
        ));
    }
    if let Some(text) = edition_warning(req.state, period) {
        filled = filled.notice(Notice::new(ClosingFormNotice::EditionPreviousForm, text));
    }
    if let Some(text) = pre_start_missing(ctx, req)? {
        filled = filled.notice(Notice::new(ClosingFormNotice::PreStartMissing, text));
    }
    for text in &r.overrides {
        filled = filled.notice(Notice::new(
            ClosingNotice::ProfitTaxRegimeByLaw,
            text.clone(),
        ));
    }
    if c.tax_differences_unavailable {
        filled = filled.notice(Notice::new(ClosingNotice::TaxDepreciationMissing, "Податкові різниці за необоротними активами не враховано: модуль обліку необоротних активів не підключено",));
    }
    for (code, text) in reserve_warnings(&c) {
        filled = filled.notice(Notice::new(code, reserve_remark(code, &text)));
    }
    if !part.whole_year() {
        filled = filled.notice(Notice::new(
            ClosingFormNotice::GeneralPart,
            general_part_text(&part, period.last_day(), r.yearly()),
        ));
    }
    if let Some(text) = crate::queries::capital_tax::regime_year_text(ctx, &req.org, period.year())?
    {
        filled = filled.notice(Notice::new(
            ClosingNotice::ProfitTaxDiiaCityRegimeChanged,
            text,
        ));
    }
    Ok(filled)
}

/// Explains a return on the general conditions for a part of the year of a Дія Сіті resident that
/// changes the regime ([`crate::queries::capital_tax::RegimePeriod`]).
pub fn general_part_text(
    part: &crate::queries::capital_tax::RegimePeriod,
    to: chrono::NaiveDate,
    yearly: bool,
) -> String {
    let period = crate::queries::capital_tax::period_text(part.from, to);
    // saturate: the text of the day after the part of the year
    let next = kernel::format_date_ua(part.to.succ_opt().unwrap_or(part.to));
    if part.from_year_start() && yearly && crate::queries::capital_tax::ANNUAL_RETURN_COMBINES_PARTS
    {
        format!(
            "Частина року на загальних умовах {period} до переходу на особливі умови резидента Дія Сіті з {next} (пп. 141.10.2 ПКУ): окремо до ДПС не подається — її рядки 02–06 входять до річної декларації за {} рік, яка поєднує обидві частини (рядок 01 — дохід усього року, рядок 17 = 06 + 06.3 ДІЯ; п. 137.5 «в», пп. 137.10.3 ПКУ — перевірити)",
            part.to.year()
        )
    } else if part.from_year_start() {
        format!(
            "Декларація на загальних умовах за період {period} — частина року до переходу на особливі умови резидента Дія Сіті з {next} (пп. 141.10.2 ПКУ): рядки 01–06 — за цей період; річна декларація — на особливих умовах"
        )
    } else {
        format!(
            "Декларація на загальних умовах за період {period}: загальні умови діють з {} (пп. 137.10.8 «б» ПКУ), рядки 01–06 — за фінансовий результат цього періоду, без місяців на особливих умовах (пп. 137.10.1 ПКУ — перевірити); рядок 18 — лише податок попередніх періодів на загальних умовах",
            kernel::format_date_ua(part.from)
        )
    }
}

/// A line of the return in whole hryvnias (`DGdecimal0`): the values are already whole hryvnias
/// ([`round_amount_uah`]), so the rule of the form keeps them unchanged.
fn uah(v: Dec0) -> Option<Dec0> {
    Some(v)
}

/// Lines 01–06 of the return on the general conditions (also of the general part of a combined
/// annual return) and the flag of the appendix РІ.
fn set_general_lines(d: &mut form::J0100130, v: &ReturnValues, rate: Percent) {
    d.R001G3 = uah(v.r001);
    d.R002G3 = uah(v.r002);
    d.R004G3 = uah(v.r004);
    d.R006G1 = Fixed::exact(rate_percent(rate));
    d.R006G3 = uah(v.r006);
    if !v.r003.is_zero() || v.ri {
        d.R003G3 = uah(v.r003);
    }
    d.HD6 = v.ri;
    d.HD8 = v.am.as_ref().is_some_and(AmValues::is_filled);
}

/// The appendix РІ (J0111830) when the return has differences.
fn with_ri_annex(mut filled: Filled, v: &ReturnValues) -> Filled {
    if !v.ri {
        return filled;
    }
    let ri = form::J0111830 {
        R0111G3: uah(v.ri_0111),
        R0112G3: uah(v.ri_0112),
        R0121G3: uah(v.ri_0121),
        R0122G3: uah(v.ri_0122),
        R01111G3: uah(v.ri_01111),
        R01211G3: uah(v.ri_01211),
        R01212G3: uah(v.ri_01212),
        R03115G3: uah(v.ri_03115),
        R0211G3: uah(v.ri_0211),
        R0221G3: uah(v.ri_0221),
        R0212G3: uah(v.ri_0212),
        R0222G3: uah(v.ri_0222),
        R0213G3: uah(v.ri_0213),
        R0223G3: uah(v.ri_0223),
        R0324G3: uah(v.ri_0324),
        R001G3: uah(v.ri_001),
        R002G3: uah(v.ri_002),
        R003G3: uah(v.ri_003),
        ..Default::default()
    };
    filled = filled.annex(ri);
    let am = v.am.as_ref();
    let r00121 = match am.filter(|am| am.is_filled()) {
        Some(am) => {
            filled = filled.annex(am_form(am));
            am.r00121
        }
        None => Dec0::ZERO,
    };
    // The tax depreciation of the groups that have no row in the appendix АМ («Х» in А13) is in the
    // line 1.2.1 АМ of the appendix РІ, not in the line 1.2.1 of АМ (примітка 1 до додатка АМ). A
    // group without a row whose tax depreciation is zero (natural resources on 114, not depreciated
    // — НП(С)БО 7 п. 22) leaves the lines equal: nothing to warn of. Without such depreciation the
    // lines are equal by construction, as the line of РІ is the sum of the rounded rows of АМ plus
    // that depreciation ([`return_values`]), and the assets module gives the depreciation by group
    // from the same rows as its total (`mod-assets` `queries::tax_groups::by_tax_group`, the groups
    // 10, 11 left out of both). So the package has no check of its own for a missing breakdown or
    // for lines that differ otherwise. Without the appendix АМ there is no group without a row.
    let depreciated: Vec<_> = am
        .into_iter()
        .flat_map(|am| am.without_row.iter())
        .filter(|(_, _, dep)| !dep.is_zero())
        .collect();
    if !depreciated.is_empty() {
        let groups: Vec<String> = depreciated
            .iter()
            .map(|(_, label, dep)| {
                format!(
                    "{label} — {}",
                    crate::domain::format::money(Amount::new(*dep))
                )
            })
            .collect();
        filled = filled.notice(Notice::new(ClosingFormNotice::AmGroupsWithoutRow, format!(
            "Рядок 1.2.1 АМ додатка РІ ({}) не дорівнює рядку 1.2.1 додатка АМ ({}): податкова амортизація груп, для яких у додатку АМ рядка немає («Х» у рядку А13), — {}. ДПС звіряє ці рядки (примітка 1 до додатка АМ); пп. 14.1.138 ПКУ відносить запаси корисних копалин до основних засобів, а бланк рядка для них не має (норму ще звіряємо). Перевірте рядки 1.1.1 і 1.2.1 АМ додатка РІ перед поданням",
            v.ri_0121,
            r00121,
            groups.join("; "),
        )));
    }
    filled
}

/// The flags of the financial statements filed with the return (п. 46.2 ПКУ) and their forms.
fn statement_flags(
    ctx: &ReadCtx<'_>,
    d: &mut form::J0100130,
    organization: &CatalogItem,
    period: Period,
    kind: TaxPeriodKind,
) -> Result<Vec<&'static str>> {
    let framework = organization
        .data_draft::<OrganizationData>()
        .strict()?
        .reporting_framework;
    Ok(match framework {
        Some(ReportingFramework::Micro) => {
            (d.HF8, d.HF9) = (true, true);
            vec![J0901205]
        }
        Some(ReportingFramework::Full) => {
            (d.HF1, d.HF2) = (true, true);
            if kind == TaxPeriodKind::Year {
                // The annual full statements are forms 1, 2, 3 or 3-н (the method chosen by the
                // enterprise, НП(С)БО 1 розд. II п. 9), 4 and the notes, form 5 (HF5; розд. II п. 1
                // абз. 1). The interim ones are forms 1 and 2 only (п. 1 абз. 3).
                (d.HF3, d.HF4, d.HF5) = (true, true, true);
                vec![
                    FULL_STATEMENTS[0],
                    FULL_STATEMENTS[1],
                    cash_flow_form(ctx, &organization.id, period.last_day())?,
                    FULL_STATEMENTS[3],
                    J0901301,
                ]
            } else {
                FULL_STATEMENTS[..2].to_vec()
            }
        }
        // The small statements, also when the card does not say or has any other code.
        Some(ReportingFramework::Small) | None => {
            (d.HF6, d.HF7) = (true, true);
            vec![J0901107]
        }
    })
}

/// The cash flow statement of the full annual statements: form 3 (J0900904) or, when the financial
/// statements report it by the indirect method (the port [`engine::ports::CashFlowMethod`], the
/// same choice as in their package), form 3-н (J0901602). If the build has no statements, there is
/// no option of the method, so it is form 3.
fn cash_flow_form(ctx: &ReadCtx<'_>, org: &Id, date: chrono::NaiveDate) -> Result<&'static str> {
    let indirect = match ctx.port::<dyn engine::ports::CashFlowMethod>() {
        Some(method) => method.indirect(ctx, org, date)?,
        None => false,
    };
    Ok(if indirect {
        J0901602
    } else {
        FULL_STATEMENTS[2]
    })
}

/// The return of a Дія Сіті resident on the special conditions (H0105) with the appendix ДІЯ.
fn fill_special(
    ctx: &ReadCtx<'_>,
    req: &FillRequest,
    organization: &CatalogItem,
    period: Period,
    part: crate::queries::capital_tax::RegimePeriod,
) -> Result<Filled> {
    use crate::queries::capital_tax::{
        CapitalTaxPeriod, WithdrawalKind, loss_of_status_deadlines, period_text, regime_year_text,
        tax_period,
    };
    let yearly = tax_period(ctx, period.last_day())? == CapitalTaxPeriod::Year;
    // After the loss of the status the special conditions end with the quarter of the record, and
    // the resident files «річну декларацію … за податковий (звітний) період, що закінчується
    // останнім днем кварталу» of the record (пп. 137.10.8 «б» ПКУ). The XML has the calendar
    // periods only: the return is the one of the period that ends on that day (I квартал, півріччя,
    // три квартали) with the flag of the base period «рік» (H02, пп. 137.10.3) — unverified: «три
    // квартали» or «рік» in the header; the deadline is the annual one, 60 days (пп. 49.18.3).
    let loss_end = (part.to == period.last_day() && !part.to_year_end()).then_some(part.to);
    if yearly && req.period.kind() != TaxPeriodKind::Year && loss_end.is_none() {
        return Err(Error::field(
            "period",
            format!(
                "Резидент Дія Сіті на особливих умовах подає декларацію з податку на прибуток за {} рік: звітний період — рік (п. 137.10 ПКУ; норму ще звіряємо)",
                period.year()
            ),
        ));
    }
    // The combined annual return of the year of the transition carries lines 01–06 of the general
    // part too.
    let (c, v) = values_for(ctx, &req.org, period)?;
    let mut d = form::J0100130::new();
    // The flag of the period follows the tax period of the resident (unverified); the return after
    // the loss of the status is annual (пп. 137.10.8 «б»).
    if yearly || loss_end.is_some() {
        d.H02 = true;
    } else {
        d.H01 = true;
    }
    d.H0105 = true;
    if v.combined {
        set_general_lines(&mut d, &v, c.rate);
    } else {
        // Line 01 is the income from 1 January; 02–06 stay empty (пп. 137.10.1 ПКУ).
        d.R001G3 = uah(v.r001);
    }
    if !v.r0061.is_zero() {
        d.R0061G3 = uah(v.r0061);
    }
    d.R0063G3 = uah(v.r0063);
    d.R017G3 = uah(v.r017);
    d.R019G3 = uah(v.r019);
    if !v.r018.is_zero() {
        d.R018G3 = uah(v.r018);
    }
    (d.HD15, d.HD11) = (true, true);
    // When row 2 of the appendix ДІЯ does not follow its formula (п. 60), the supplement of п. 46.4
    // explains it.
    let dia_ref = v.dia.clone().ok_or_else(|| {
        Error::internal("the return on the special conditions has no appendix ДІЯ")
    })?;
    let proposed = proposed_supplement(ctx, &req.org, period, &dia_ref)?;
    let (supplement_warnings, supplement_confirm) = apply_supplement(&mut d, req, proposed)?;
    let linked = statement_flags(ctx, &mut d, organization, period, req.period.kind())?;
    let mut filled = Filled::new(d).linked(&linked);
    for text in supplement_warnings {
        filled = filled.notice(Notice::new(ClosingFormNotice::SupplementRefused, text));
    }
    for text in supplement_confirm {
        filled = filled.notice(Notice::new(ClosingFormNotice::SupplementToConfirm, text));
    }
    if v.combined {
        filled = with_ri_annex(filled, &v);
        for (code, text) in reserve_warnings(&c) {
            filled = filled.notice(Notice::new(code, reserve_remark(code, &text)));
        }
        filled = filled.notice(Notice::new(ClosingFormNotice::CombinedYear, format!(
            "Річна декларація за {} рік поєднує обидві частини року: рядок 01 — дохід усього року, рядки 02–06 — загальні умови {}, рядок 06.3 ДІЯ — особливі умови з {}; рядок 17 = 06 + 06.1 КІК + 06.3 ДІЯ (тимчасове рішення, правило уточнюється)",
            period.year(),
            period_text(c.part.from, c.part.to),
            kernel::format_date_ua(part.from),
        )));
    }
    // saturate: a return on the general conditions has no appendix ДІЯ, so it is empty
    let dia = v.dia.unwrap_or_default();
    let mut annex = FormData::new(J0115030);
    annex.put(form::J0115030::R046G6, dia.r046);
    // The rows of the kinds are elements by the row of each kind (`DiaRow::element`): the data of
    // the mapping of the kinds to the rows of the form.
    for c in &dia.cells {
        annex.set(&c.element, c.amount.decimal());
    }
    filled = filled.annex(annex);
    if !v.r0061.is_zero() {
        filled = filled.notice(Notice::new(
            ClosingFormNotice::CfcLine,
            crate::queries::capital_tax::cfc_appendix_text(Amount::new(v.r0061.decimal())),
        ));
    }
    for kind in &dia.unmapped {
        filled = filled.notice(Notice::new(ClosingFormNotice::DiaKindUnmapped, format!(
            "Операції виду «{}» не мають окремого рядка в додатку ДІЯ: їх податок не включено до рядка 46 — внесіть їх у відповідний рядок у програмі подання звітності (звірте з п. 135.2 ПКУ)",
            WithdrawalKind::of(kind)?.label()
        )));
    }
    if let Some(end) = loss_end {
        let count = engine::calendar::PaymentCount::of_policy(&ctx.policy(&req.org, end)?)?;
        let cal = engine::calendar::NormCalendar::load(ctx)?;
        let (filing, payment) = loss_of_status_deadlines(&cal, end, count)?;
        filled = filled.deadline(filing).notice(Notice::new(ClosingFormNotice::LossOfStatusDeadline, format!(
            "Втрата статусу: річна декларація резидента Дія Сіті на особливих умовах за період {} (пп. 137.10.8 «б» ПКУ); подання — до {}, сплата — до {} (60 днів від останнього дня кварталу запису, пп. 49.18.3, п. 49.20, п. 57.1 ПКУ). У заголовку XML — календарний період, що закінчується {} («базовий звітний період рік»; перевірити)",
            period_text(part.from, end),
            kernel::format_date_ua(filing),
            kernel::format_date_ua(payment),
            kernel::format_date_ua(end),
        )));
    }
    if let Some(text) = regime_year_text(ctx, &req.org, period.year())? {
        filled = filled.notice(Notice::new(
            ClosingNotice::ProfitTaxDiiaCityRegimeChanged,
            text,
        ));
    }
    if let Some(text) = edition_warning(req.state, period) {
        filled = filled.notice(Notice::new(ClosingFormNotice::EditionPreviousForm, text));
    }
    Ok(filled)
}

/// Registers the return in `regforms`: a legal entity on the general system files it (ПКУ
/// розд. III; a ФОП never does), and this is declared for `regforms` ([`regforms::audience`]).
pub fn register(m: &mut ModuleBuilder<'_>) {
    let package = package().filed_when(
        engine::Visibility::all([
            engine::Visibility::legal_entity(),
            regforms::audience::general_system(),
        ]),
        "Декларацію з податку на прибуток подає юридична особа на загальній системі оподаткування (розд. III ПКУ)",
    );
    m.contribute::<regforms::RegForms>(regforms::registry::form(package, fill));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::closing::{AssetTaxDifferences, ReserveTaxDifferences};
    use crate::queries::profit_tax_regime::{IncomeSource, ProfitTaxRegime};
    use crate::queries::tax_losses::LossSource;
    use engine::testing::amount;
    use rust_decimal_macros::dec;

    fn computation(income: &str, profit: &str) -> ProfitTaxComputation {
        ProfitTaxComputation {
            income: amount(income),
            expenses: amount(income) - amount(profit),
            accounting_profit: amount(profit),
            tax_differences: false,
            tax_differences_unavailable: false,
            assets: AssetTaxDifferences::default(),
            reserves: ReserveTaxDifferences::default(),
            single_tax_purchases: Default::default(),
            result_before_losses: amount(profit),
            prior_losses: Amount::ZERO,
            prior_losses_source: LossSource::None,
            large: crate::closing::LargePayerLoss {
                large_taxpayer: false,
                loss_within_ten_percent: false,
                limits: None,
            },
            losses_deducted: Amount::ZERO,
            taxable_profit: amount(profit),
            rate: Percent::from_int(18),
            declared_object: amount(profit),
            tax: amount(profit).percent(Percent::from_int(18), kernel::Rounding::Kopeck),
            accrued: Amount::ZERO,
            delta: Amount::ZERO,
            loss_carried_forward: Amount::ZERO,
            regime: ProfitTaxRegime {
                org: Id::new(),
                year: 2026,
                prior_year_income: None,
                income_source: IncomeSource::None,
                entered: None,
                limit: Some(Amount::from_int(40_000_000)),
                over_limit: false,
                policy_period: crate::model::policy::ProfitTaxPeriod::Year,
                policy_differences: false,
                period: crate::model::policy::ProfitTaxPeriod::Year,
                apply_differences: false,
                overrides: Vec::new(),
            },
            part: crate::queries::capital_tax::RegimePeriod {
                from: chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
                to: chrono::NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
                special: false,
            },
        }
    }

    #[test]
    fn xml6_values_of_the_annual_return() {
        // Income 5 000 000, result 400 000, no differences, no losses.
        let v = return_values(
            &computation("5000000", "400000"),
            Dec0::ZERO,
            Percent::from_int(18),
        );
        assert_eq!(v.r001.decimal(), dec!(5000000));
        assert_eq!(v.r002.decimal(), dec!(400000));
        assert_eq!(v.r004.decimal(), dec!(400000));
        assert_eq!(v.r006.decimal(), dec!(72000));
        assert_eq!(v.r017.decimal(), dec!(72000));
        assert_eq!(v.r019.decimal(), dec!(72000));
        assert!(!v.ri);
    }

    #[test]
    fn differences_and_losses_go_through_the_appendix() {
        let mut c = computation("1000000.40", "100000.60");
        c.tax_differences = true;
        c.assets = AssetTaxDifferences {
            accounting_depreciation: amount("3000.49"),
            tax_depreciation: amount("1800.50"),
            disposed_book_value: Amount::ZERO,
            disposed_tax_book_value: Amount::ZERO,
            ..Default::default()
        };
        c.losses_deducted = amount("20000");
        let v = return_values(&c, Dec0::from(5000i64), Percent::from_int(18));
        // Rounding line by line: 100 001; РІ: + 3 000; − 1 801 − 20 000.
        assert_eq!(v.r002, Dec0::from(100001i64));
        assert_eq!(v.ri_001, Dec0::from(3000i64));
        assert_eq!(v.ri_002, Dec0::from(21801i64));
        assert_eq!(v.r003.decimal(), dec!(-18801));
        assert_eq!(v.r004, Dec0::from(81200i64));
        // 81 200 × 18 % = 14 616
        assert_eq!(v.r006, Dec0::from(14616i64));
        assert_eq!(v.r019, Dec0::from(9616i64));
        // ст. 139: reserve 7 400,40 formed, 1 000,50 released; provisions 2 000 formed, 500,49 used
        let mut c = computation("27000", "19600");
        c.tax_differences = true;
        c.reserves = ReserveTaxDifferences {
            doubtful_formed: amount("7400.40"),
            doubtful_released: amount("1000.50"),
            provisions_formed: amount("2000"),
            provisions_used: amount("500.49"),
            ..Default::default()
        };
        let v = return_values(&c, Dec0::ZERO, Percent::from_int(18));
        assert_eq!(
            (v.ri_0212, v.ri_0222),
            (Dec0::from(7400i64), Dec0::from(1001i64))
        );
        assert_eq!(
            (v.ri_0211, v.ri_0221),
            (Dec0::from(2000i64), Dec0::from(500i64))
        );
        // РІ 1 = 7 400 + 2 000 = 9 400; РІ 2 = 1 001 + 500 = 1 501; 03 = 7 899
        assert_eq!(
            (v.ri_001, v.ri_002, v.r003),
            (
                Dec0::from(9400i64),
                Dec0::from(1501i64),
                Dec0::from(7899i64)
            )
        );
        // 04 = 19 600 + 7 899 = 27 499 × 18 % = 4 949,82 → 4 950
        assert_eq!(
            (v.r004, v.r006),
            (Dec0::from(27499i64), Dec0::from(4950i64))
        );
        // Without the policy flag the reserves give no difference.
        c.tax_differences = false;
        let v = return_values(&c, Dec0::ZERO, Percent::from_int(18));
        assert!(!v.ri);
        assert_eq!(v.r004, Dec0::from(19600i64));
        // A loss: no tax, the object is negative.
        let v = return_values(
            &computation("10", "-500"),
            Dec0::ZERO,
            Percent::from_int(18),
        );
        assert_eq!(v.r004.decimal(), dec!(-500));
        assert_eq!(v.r006, Dec0::ZERO);
    }

    #[test]
    fn package_definition_is_valid() {
        assert_eq!(package().problems(), Vec::<String>::new());
        assert_eq!(
            previous_period("2026-06".parse().unwrap()),
            Some("2026-03".parse().unwrap())
        );
        assert_eq!(previous_period("2026-03".parse().unwrap()), None);
        assert_eq!(rate_percent(Percent::from_int(18)).to_string(), "18.00");
    }
}
