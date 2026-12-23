//! The parts of the demo templates that this module writes (`engine::demo`): the profit tax (the
//! previous year's payable on the opening date, with its payments left due for the cash module,
//! `TaxDue`) and the capital withdrawal tax on the dividends of `demo_it_diia`, entered «на
//! підставі» each payment of them (the accrual is a document of the finance module). The month
//! parts span several years: in a volume database the later years pay the profit tax that the
//! closing accrued, quarter by quarter.
//!
//! The volume layer adds the reserve for doubtful debts of the trading and production companies.
//! From the second year the policy estimates it by the absolute sum on every quarterly balance date
//! (a small enterprise compiles the interim balance: Закон № 996-XIV ст. 13 ч. 1, НП(С)БО 10 п. 7).
//! On the last day of every quarter of every later year an act «Оцінка сумнівної дебіторської
//! заборгованості» lists the debts overdue by more than 90 days, and the closing of the quarter
//! reserves them (step `closing.doubtful_debts_reserve`, Дт 944 Кт 38).

use engine::acc;
use engine::core_docs::AccountLine;
use engine::demo::{Demo, DemoPart, TaxDue};
use engine::kinds::{Counterparty, Tax};
use engine::prelude::*;
use engine::settlements::aging::aged_receivables;
use engine::typed::{Body, FieldSet, Kind, Ref, SubcontoValue, TableSet, Tables, TypedRow};
use serde::Serialize;

use crate::documents::CapitalWithdrawal;
use crate::documents::doubtful_debt_assessment::{
    AssessmentHeader, AssessmentTables, DOUBTFUL_ASSESSMENT, DebtRow,
};
use crate::model::policy::{ClosingPolicy, DoubtfulDebts, DoubtfulMethod, ReviewPeriod};

/// Builds the JSON of a header from its structure.
fn header_json<H: FieldSet>(h: &H) -> Value {
    let mut row = Row::new();
    h.write(&mut row);
    Value::Object(row)
}

/// Builds the JSON of the table parts from their structure.
fn tables_json<T: TableSet>(t: &T) -> Value {
    let mut tables = Tables::new();
    t.write(&mut tables);
    // saturate: the demo: tables of plain fields always serialize
    serde_json::to_value(tables).unwrap_or_default()
}

const PRODUCTION: &str = "demo_production";
const IT_DIIA: &str = "demo_it_diia";
const TRADE: [&str; 2] = ["demo_trade", "demo_trade_retail"];

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.demo(DemoPart::setup(
        PRODUCTION,
        80,
        "Податок на прибуток IV кварталу на початок року",
        |d| opening_row(d, 30_000),
    ))
    .demo(
        DemoPart::month(
            PRODUCTION,
            60,
            "Лютий: податок на прибуток IV кварталу до сплати",
            production_fourth_quarter,
        )
        .multi_year(),
    )
    .demo(
        DemoPart::month(
            PRODUCTION,
            80,
            "Податок на прибуток попереднього кварталу до сплати",
            production_quarter,
        )
        .multi_year(),
    )
    .demo(
        DemoPart::month(
            IT_DIIA,
            160,
            "Податок на виведений капітал",
            it_diia_capital_withdrawal,
        )
        .multi_year(),
    );
    // The parts of both trading templates: one per template, in the order of `TRADE`.
    for part in [
        DemoPart::setup(
            "",
            70,
            "Податок на прибуток попереднього року на початок року",
            |d| opening_row(d, 36_000),
        ),
        DemoPart::month(
            "",
            210,
            "Березень: податок на прибуток попереднього року до сплати",
            trade_annual_tax,
        )
        .multi_year(),
        DemoPart::month("", 545, "Резерв сумнівних боргів", doubtful_debts).volume(),
    ] {
        for template in TRADE {
            m.demo(DemoPart { template, ..part });
        }
    }
    m.demo(DemoPart::month(PRODUCTION, 235, "Резерв сумнівних боргів", doubtful_debts).volume());
}

/// `demo_trade`: the profit tax due, paid on the 10th of March for the year and on the 15th of the
/// second month after a quarter. In the story year the payer is annual and March pays the previous
/// year's opening amount. In the later years of a volume database the dues are the accruals of the
/// closing (`closing.profit_tax` posts Дт 981 Кт 641): in March the fourth quarter of the previous
/// year (an annual payer accrues the whole year in December), and in May, August and November the
/// quarter just ended. The latter are present only when the previous year's income makes the payer
/// quarterly (above 40 млн грн, ПКУ п. 137.5).
fn trade_annual_tax(demo: &mut Demo<'_, '_>) -> Result<()> {
    if demo.month == 3 {
        let due = if later_year(demo) {
            accrued_in_quarter(demo, december_before(demo)?)?
        } else {
            Amount::from_int(36_000)
        };
        // The purpose is composed by the document: «101;Податок на прибуток за <рік> рік» (наказ
        // Мінфіну № 148, розд. II п. 2).
        owe_profit_tax(demo, 10, due)?;
    }
    if later_year(demo) {
        quarter_due(demo)?;
    }
    Ok(())
}

/// Whether the running month is in a year after the story year (only in a volume database).
fn later_year(demo: &Demo<'_, '_>) -> bool {
    demo.year > demo.story_year()
}

/// December of the year before the running one.
fn december_before(demo: &Demo<'_, '_>) -> Result<Period> {
    Ok(demo
        .running_period()?
        // saturate: the demo: a month of the demo fits i32
        .add_months(-i32::try_from(demo.month).unwrap_or(0)))
}

/// Leaves the profit tax `due` for the cash part on day `day` of the running month. Does nothing if
/// it is not positive: a quarter with a loss or a reversal pays nothing.
fn owe_profit_tax(demo: &mut Demo<'_, '_>, day: u32, due: Amount) -> Result<()> {
    if due.is_positive() {
        let (date, bank) = (demo.day(day)?, demo.r("bank.current")?);
        let tax = demo.predefined(Tax::PROFIT_TAX)?;
        demo.owe(TaxDue::new(date, bank, tax, due)?);
    }
    Ok(())
}

/// The profit tax payable on the opening date (641 «Податок на прибуток»).
fn opening_row(demo: &mut Demo<'_, '_>, amount: i64) -> Result<()> {
    let profit = demo.by_code(Tax::CODE, Tax::PROFIT_TAX.code())?;
    let a = AccountLine::F;
    let row = Body::new()
        .set(a.account, acc::TAXES.account())
        .set(a.sub1, SubcontoValue::Ref(profit))
        .text(a.cr, Amount::from_int(amount));
    demo.push("opening.accounts", row.into_value())
}

/// `demo_production`, February: the profit tax of the fourth quarter of the previous year, paid on
/// the 10th. It is the opening balance in the story year and the October–December accrual in a
/// later year.
fn production_fourth_quarter(demo: &mut Demo<'_, '_>) -> Result<()> {
    if demo.month != 2 {
        return Ok(());
    }
    let due = if later_year(demo) {
        accrued_in_quarter(demo, december_before(demo)?)?
    } else {
        Amount::from_int(30_000)
    };
    owe_profit_tax(demo, 10, due)
}

/// `demo_production`: the profit tax of a quarter, every year, paid on the 15th of the second month
/// (the declaration is due within 40 days, the payment within 10 days after that deadline;
/// п. 49.18.2, 203.2 ПКУ).
fn production_quarter(demo: &mut Demo<'_, '_>) -> Result<()> {
    quarter_due(demo)
}

/// In May, August and November: the profit tax accrued over the quarter just ended, due on the
/// 15th.
fn quarter_due(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !matches!(demo.month, 5 | 8 | 11) {
        return Ok(());
    }
    let quarter_end = demo.running_period()?.add_months(-2);
    let due = accrued_in_quarter(demo, quarter_end)?;
    owe_profit_tax(demo, 15, due)
}

/// The profit tax accrued in the quarter ending with `quarter_end` (credit of 641 «Податок на
/// прибуток» over the quarter; a reversal is a negative credit).
fn accrued_in_quarter(demo: &mut Demo<'_, '_>, quarter_end: Period) -> Result<Amount> {
    let tax = demo.by_code(Tax::CODE, Tax::PROFIT_TAX.code())?;
    let rows = demo.ctx.read().account_turnovers(
        &demo.org,
        &AccountQuery::new(acc::TAXES.code()).sub(0, tax),
        quarter_end.add_months(-2).first_day(),
        quarter_end.last_day(),
    )?;
    Ok(rows.iter().map(|r| r.cr).sum())
}

/// `demo_it_diia`, the third month: the 9 % capital withdrawal tax on the dividends paid on the
/// 23rd (`payment.dividends`), entered «на підставі» each payment, on the date of the payment, from
/// the dividends before the taxes withheld (ПКУ пп. 135.2.1.1, 137.10.4.1, 170.5.4, п. 136.8).
/// Dividends from the profit of the year before the special conditions, whose object of taxation is
/// 450 000.00, are taxed only above it, once (п. 60 підрозд. 4 розд. XX ПКУ): the holding, paid
/// first, 420 000.00 has base 0.00; the founder 180 000.00 (paid 162 000.00) has 600 000 − 450 000
/// = 150 000.00 → 13 500.00 (Дт 981 Кт 641).
fn it_diia_capital_withdrawal(demo: &mut Demo<'_, '_>) -> Result<()> {
    for payment in demo.list("payment.dividends") {
        let id = engine::demo::id_in(&payment)?;
        let draft = demo.based_on(CapitalWithdrawal::CODE, id)?;
        demo.post_json(draft)?;
    }
    demo.take("payment.dividends");
    Ok(())
}

/// The receivable account the reserve is estimated on (settlements with buyers in hryvnias).
const DOUBTFUL_ACCOUNT: &str = acc::DOMESTIC_CUSTOMERS.code();
/// A debt overdue by more than this many days is doubtful.
const DOUBTFUL_DAYS: i64 = 90;

/// The volume layer of `demo_trade`, `demo_trade_retail` and `demo_production`: the reserve for
/// doubtful debts from the second year. In January of the second year a new version of the
/// accounting policy from 1 January adopts the absolute sum, reviewed on every quarterly balance
/// date (НП(С)БО 10 п. 7, 8; a change to an element of the policy takes effect from the beginning
/// of a year). On the last day of every quarter of every later year, the act of the commission
/// lists every buyer whose debt on 361 has a part unpaid for more than 90 days since the sale; that
/// part is doubtful. With no such debt the act names the largest debtor with a zero sum, because
/// the policy requires a reviewed act on every balance date. Nothing is done when nobody owes
/// anything.
fn doubtful_debts(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !later_year(demo) {
        return Ok(());
    }
    if demo.month == 1 && demo.year == demo.story_year() + 1 {
        adopt_doubtful_policy(demo)?;
    }
    if !demo.month.is_multiple_of(3) {
        return Ok(());
    }
    let on = demo.last_day(demo.month)?;
    let accounts = [DOUBTFUL_ACCOUNT.to_string()];
    let debts = aged_receivables(&demo.ctx.read(), &demo.org, &accounts, on)?;
    let row = |cp: Ref<Counterparty>,
               contract: Option<&String>,
               amount: Amount,
               reason: &str|
     -> Result<DebtRow> {
        Ok(DebtRow {
            account: acc::DOMESTIC_CUSTOMERS.account(),
            counterparty: cp,
            contract: contract.map(|c| Id::parse(c)).transpose()?.map(Ref::new),
            balance: None,
            amount,
            reason: Some(reason.to_string()),
        })
    };
    let mut rows = Vec::new();
    for r in &debts {
        let Some(cp) = r.debtor.counterparty() else {
            continue;
        };
        let doubtful: Amount = r
            .parts
            .iter()
            .filter(|p| p.days > DOUBTFUL_DAYS)
            .map(|p| p.amount)
            .sum();
        if !doubtful.is_positive() {
            continue;
        }
        let reason = if r.oldest_days() > 365 {
            "Прострочення понад рік, претензію не задоволено"
        } else {
            "Прострочення понад 90 днів, відповіді на претензію немає"
        };
        rows.push(row(
            cp,
            r.contract.as_ref(),
            doubtful.min_of(r.balance),
            reason,
        )?);
    }
    if rows.is_empty() {
        // For a quarter without doubtful debts, the act names the largest debtor with nothing
        // doubtful.
        let largest = debts
            .iter()
            .filter(|r| r.debtor.counterparty().is_some())
            .max_by_key(|r| r.balance);
        let Some((r, cp)) = largest.and_then(|r| Some((r, r.debtor.counterparty()?))) else {
            return Ok(());
        };
        rows.push(row(
            cp,
            r.contract.as_ref(),
            Amount::ZERO,
            "Заборгованість у межах строку оплати",
        )?);
    }
    let header = AssessmentHeader {
        basis: Some(format!(
            "Наказ про інвентаризацію розрахунків з дебіторами на {}",
            kernel::format_date_ua(on)
        )),
    };
    // The commission: the employee records of the organization working on the date.
    let commission =
        engine::people::working_commission(&demo.ctx.read(), &demo.org, &[], None, on, 3)?;
    demo.post(
        DOUBTFUL_ASSESSMENT,
        on,
        header_json(&header),
        tables_json(&AssessmentTables {
            debts: rows,
            commission,
        }),
    )?;
    Ok(())
}

/// Adds a new version of the accounting policy from 1 January of the running year with the reserve
/// for doubtful debts by the absolute sum, reviewed on every quarterly balance date. The closing
/// policy `closing.doubtfulDebts` (`crate::model::policy`) rejects «на річну дату балансу» for an
/// enterprise that compiles the interim balance. The rest of the policy stays as it was.
fn adopt_doubtful_policy(demo: &mut Demo<'_, '_>) -> Result<()> {
    let from = demo.policy_from()?;
    let org = demo.org;
    let mut policy = demo.call("policy.get", to_params(&PolicyGet { org, date: from })?)?;
    if let Some(p) = policy.as_object_mut() {
        p.remove("validFrom");
        p.remove("org");
    }
    // The options of the reserve the demo adopts (`closing.doubtfulDebts`): the method and the
    // balance dates, the other options by default.
    let mut options = Row::new();
    options.write(DoubtfulDebts::F.method, DoubtfulMethod::Absolute);
    options.write(DoubtfulDebts::F.period, ReviewPeriod::Quarter);
    let reserve = Value::Object(options);
    match policy.get_mut(crate::model::policy::POLICY_KEY) {
        Some(Value::Object(section)) => {
            section.insert(ClosingPolicy::F.doubtful_debts.name().into(), reserve);
        }
        _ => {
            policy[crate::model::policy::POLICY_KEY] = to_params(&DoubtfulSection {
                doubtful_debts: reserve,
            })?;
        }
    }
    let params = to_params(&PolicySet {
        org,
        valid_from: from,
        policy,
    })?;
    demo.call("policy.set", params)?;
    Ok(())
}

/// The parameters of `policy.get`.
#[derive(Serialize)]
struct PolicyGet {
    org: Id,
    date: Date,
}

/// The parameters of `policy.set`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PolicySet {
    org: Id,
    valid_from: Date,
    policy: Value,
}

/// The closing section of a policy with only the reserve of doubtful debts.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DoubtfulSection {
    doubtful_debts: Value,
}

fn to_params(params: &impl Serialize) -> Result<Value> {
    serde_json::to_value(params).map_err(|e| Error::internal(e.to_string()))
}
