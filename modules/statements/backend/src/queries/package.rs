//! The set of statements of an enterprise for a period: the forms of its reporting framework
//! (micro: 1-мс, 2-мс; small: 1-м, 2-м; full: 1, 2 and, for the year, 3 or 3-н by the accounting
//! policy, 4, 5), the control relations between the forms, and the approval with a snapshot.

use std::collections::BTreeMap;
use std::rc::Rc;

use chrono::{Datelike, NaiveDate};
use engine::core_catalogs::OrganizationData;
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::Kind;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::domain::category::Category;
use crate::domain::round;
use crate::model::edition::{ControlSeverity, FormKind, Framework};
use crate::model::forms::{bs, cf, eq, is, notes};
use crate::model::policy::CashFlowMethod;
use crate::queries::run::{
    Builder, ColumnSource, FormRun, StatementPeriod, Thousands, tax_period_of,
};
use crate::queries::store::{self, StoredRun};
use crate::queries::{cash_flow, compute};
use engine::closing::{MonthStatus, status};
use engine::format::money;
use engine::notice::Notice;

use crate::rules::notices::StatementsNotice as N;
use engine::ports::ProfitTaxReturn;
use engine::year_frame::PreStartPart;

/// The forms of a framework for a period ending `to` (the cash flow, equity and notes forms are
/// annual).
pub fn forms_of(framework: Framework, to: NaiveDate, method: CashFlowMethod) -> Vec<&'static str> {
    let annual = to.month() == 12 && to.day() == 31;
    match framework {
        Framework::Micro => vec!["1-мс", "2-мс"],
        Framework::Small => vec!["1-м", "2-м"],
        Framework::Full if annual => vec![
            "1",
            "2",
            match method {
                CashFlowMethod::Direct => "3",
                CashFlowMethod::Indirect => "3-н",
            },
            "4",
            "5",
        ],
        Framework::Full => vec!["1", "2"],
    }
}

/// A control relation between the forms.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsCrossControl")]
#[serde(rename_all = "camelCase")]
pub struct CrossControl {
    pub id: &'static str,
    pub label: String,
    pub ok: bool,
    pub severity: ControlSeverity,
    pub message: String,
}

/// The set of statements.
pub struct Package {
    pub org: Id,
    pub period: StatementPeriod,
    pub framework: Framework,
    pub forms: Vec<Rc<FormRun>>,
    pub controls: Vec<CrossControl>,
    pub diagnostics: Vec<Diagnostic>,
}

impl Package {
    pub fn form(&self, code: &str) -> Option<&FormRun> {
        self.forms
            .iter()
            .find(|f| f.edition.form == code)
            .map(|f| f.as_ref())
    }

    /// Errors that block the approval.
    pub fn blocking(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .forms
            .iter()
            .flat_map(|f| f.errors().map(|d| d.message.clone()))
            .collect();
        out.extend(
            self.diagnostics
                .iter()
                .filter(|d| d.severity() == Severity::Error)
                .map(|d| d.message.clone()),
        );
        out.extend(
            self.controls
                .iter()
                .filter(|c| !c.ok && c.severity == ControlSeverity::Error)
                .map(|c| c.message.clone()),
        );
        out
    }
}

/// Builds the set of statements for the period ending `to`.
pub fn package(
    ctx: &ReadCtx<'_>,
    org: &Id,
    to: NaiveDate,
    framework: Option<Framework>,
) -> Result<Package> {
    let mut b = Builder::new(ctx, org)?;
    let framework = match framework {
        Some(f) => f,
        None => b.framework(to.year())?,
    };
    let method = b.policy(to)?.cash_flow_method;
    let mut forms = Vec::new();
    for code in forms_of(framework, to, method) {
        forms.push(b.form(code, to, None)?);
    }
    let period = StatementPeriod::year_to(to);
    let mut p = Package {
        org: *org,
        period,
        framework,
        forms,
        controls: Vec::new(),
        diagnostics: Vec::new(),
    };
    cross_controls(ctx, &mut b, &mut p)?;
    framework_check(ctx, &mut p)?;
    Ok(p)
}

fn control(
    p: &mut Package,
    id: &'static str,
    label: impl Into<String>,
    ok: bool,
    severity: ControlSeverity,
    detail: String,
) {
    let label = label.into();
    let message = if ok {
        format!("Контроль {id}: {label} — виконано")
    } else {
        format!("Контроль {id}: {label} — не виконується: {detail}")
    };
    p.controls.push(CrossControl {
        id,
        label,
        ok,
        severity,
        message,
    });
}

/// The cells of form 5 that are lines of `form` ([`crate::queries::notes::LINKS`]) whose presented
/// value differs from the presented lines of that form: «080 гр. 15 / 1002 на кінець: подано 17 ≠
/// 16».
fn presented_links(f5: &FormRun, other: &FormRun, form: &str) -> Vec<String> {
    let step = f5.edition.step;
    crate::queries::notes::LINKS
        .iter()
        .filter(|l| l.form == form)
        .filter_map(|l| {
            let t = f5.table(l.table)?;
            let a = t.units(l.row, l.col);
            let b: i64 = l.lines.iter().map(|x| other.units(l.column, x)).sum();
            (a != b).then(|| {
                let when = match l.column {
                    "begin" => "на початок року",
                    "end" => "на кінець року",
                    _ => "за звітний період",
                };
                format!(
                    "{} гр. {} / {} {when}: подано {} ≠ {} тис. грн",
                    l.row,
                    l.col,
                    l.lines.join(" + "),
                    crate::queries::view::thousands(a, step),
                    crate::queries::view::thousands(b, step)
                )
            })
        })
        .collect()
}

/// The profit distributed from 44, which a control compares with the change of the retained
/// earnings. It is not a line of a form, so algorithm R rounds it on its own.
const DISTRIBUTED: &str = "44";

/// The key of the cash flows before the start that are rounded separately (algorithm R over one
/// value).
const PRE_START: &str = "pre_start";

/// Whether two presented values in thousands differ by at most 1 thousand.
fn within_one(a: Thousands, b: Thousands) -> bool {
    a.within_one(b)
}

/// Presented value in thousands of hryvnias for a control message: `135`, `−0,4`.
fn thousands(v: Thousands, step: u32) -> String {
    let text =
        crate::queries::view::number_text(v.abs().decimal(), if step == 100 { 1 } else { 0 });
    if v.is_negative() {
        format!("−{text}")
    } else {
        text
    }
}

/// Explains a control that holds on the exact values but not on the presented ones: gives the
/// presented values and says why they differ when the balance column «на початок року» comes from
/// the approved statements of the previous year changed afterwards.
fn presented_detail(bs: &FormRun, pairs: &[(&str, Thousands, Thousands)]) -> String {
    let step = bs.edition.step;
    let values: Vec<String> = pairs
        .iter()
        .filter(|(_, a, b)| a != b)
        .map(|(what, a, b)| format!("{what} {} ≠ {}", thousands(*a, step), thousands(*b, step)))
        .collect();
    let mut text = format!("; подані значення, тис. грн: {}", values.join("; "));
    if bs
        .column("begin")
        .is_some_and(|c| c.source == ColumnSource::Snapshot)
    {
        text.push_str(
            " — графа балансу «на початок року» взята із затвердженої звітності попереднього року, а облік того року змінено після затвердження: затвердьте звітність попереднього року повторно або замість зміни обліку того року відобразіть виправлення помилки в поточному році через нерозподілений прибуток — рядок 4010 форми № 4 (НП(С)БО 6)",
        );
    }
    text
}

fn cross_controls(ctx: &ReadCtx<'_>, b: &mut Builder<'_, '_>, p: &mut Package) -> Result<()> {
    let to = p.period.to;
    let balance = p
        .forms
        .iter()
        .find(|f| f.edition.kind == FormKind::Balance)
        .cloned();
    let income = p
        .forms
        .iter()
        .find(|f| f.edition.kind == FormKind::Income)
        .cloned();
    // X2: 2350 = Δ1420 + distributions of the profit (Дт 44 against other accounts than 44, 79)
    if let (Some(bs), Some(is)) = (&balance, &income) {
        // Line 2310 of form 2-мс is entered by hand and is not in the ledger, so the change of 1420
        // gives the result before it, 2350 + 2310.
        let profit = is.line("current", &is::NET_RESULT) + is.line("current", &is::MICRO_2310);
        let delta =
            bs.line("end", &bs::RETAINED_EARNINGS) - bs.line("begin", &bs::RETAINED_EARNINGS);
        // Movements only: the opening balance of 44 (its correspondence with 00) is the beginning
        // of the year, not a distribution.
        let distributed: Amount = if ctx
            .account(engine::acc::RETAINED_EARNINGS.code())?
            .is_some()
        {
            ctx.movement_turnovers(
                &p.org,
                &engine::acc::RETAINED_EARNINGS.account(),
                p.period.from,
                to,
            )?
            .iter()
            .filter(|r| {
                !r.corr().starts_with(engine::acc::RETAINED_EARNINGS.code())
                    && !r.corr().starts_with(engine::acc::FINANCIAL_RESULTS.code())
            })
            .map(|r| r.dr() - r.cr())
            .sum()
        } else {
            Amount::ZERO
        };
        let exact_ok = profit == delta + distributed;
        let presented_profit = is.line_presented("current", &is::NET_RESULT)
            + is.line_presented("current", &is::MICRO_2310);
        let presented_change = bs.line_presented("end", &bs::RETAINED_EARNINGS)
            - bs.line_presented("begin", &bs::RETAINED_EARNINGS)
            + crate::domain::round::round(
                &BTreeMap::from([(DISTRIBUTED.to_string(), distributed)]),
                &crate::domain::round::RoundSpec::default(),
                bs.edition.step,
            )
            .presented(DISTRIBUTED);
        let presented_ok = within_one(presented_profit, presented_change);
        let mut detail = format!(
            "2350 = {}, Δ1420 = {}, розподіл прибутку {}",
            money(profit),
            money(delta),
            money(distributed)
        );
        if exact_ok && !presented_ok {
            detail.push_str(&presented_detail(
                bs,
                &[(
                    "2350 і Δ1420 з розподілом",
                    presented_profit,
                    presented_change,
                )],
            ));
        }
        control(
            p,
            "X2",
            "рядок 2350 дорівнює зміні рядка 1420 з урахуванням розподілу прибутку",
            exact_ok && presented_ok,
            ControlSeverity::Warning,
            detail,
        );
    }
    // X1: form 3 / 3-н 3405 and 3415 = form 1 line 1165 at the beginning and the end
    if let (Some(bs), Some(cf)) = (
        &balance,
        p.forms
            .iter()
            .find(|f| {
                matches!(
                    f.edition.kind,
                    FormKind::CashFlow | FormKind::CashFlowIndirect
                )
            })
            .cloned(),
    ) {
        // The «На початок» column of the balance sheet is the opening balances on the day before
        // the start, and form № 3 took the cash flows before the start. So 3405 is the cash at 1
        // January, that is, the opening balances less those flows, and the control is 3405 + the
        // flows = 1165 «на початок».
        let pre_net = match (bs.column("begin"), cf.column("current")) {
            (Some(begin), Some(current))
                if begin.source == ColumnSource::Opening
                    && cf.edition.kind == FormKind::CashFlow =>
            {
                // If no cash flows before the start are entered, the beginning is the opening
                // balances.
                match compute::pre_start_covering(
                    ctx,
                    &p.org,
                    current.from,
                    current.to,
                    &PreStartPart::CashFlows,
                )? {
                    Some(pre) => cash_flow::pre_start_net(ctx, &p.org, current.to, &pre)?,
                    None => Amount::ZERO,
                }
            }
            _ => Amount::ZERO,
        };
        let exact_ok = cf.line("current", &cf::CASH_BEGIN) + pre_net == bs.line("begin", &bs::CASH)
            && cf.line("current", &cf::CASH_END) == bs.line("end", &bs::CASH);
        // In presented units the flows before the start are rounded separately, so the sum of two
        // rounded values may differ from the rounded balance by one unit. They are rounded by
        // algorithm R of the presented values (kernel), like the lines of the form.
        let pre_units = round::round(
            &BTreeMap::from([(PRE_START.to_string(), pre_net)]),
            &round::RoundSpec::default(),
            cf.edition.step,
        )
        .units()[PRE_START];
        let begin_diff = cf.line_units("current", &cf::CASH_BEGIN) + pre_units
            - bs.line_units("begin", &bs::CASH);
        let begin_units_ok = begin_diff.abs() <= i64::from(!pre_net.is_zero());
        let units_ok = begin_units_ok
            && cf.line_units("current", &cf::CASH_END) == bs.line_units("end", &bs::CASH);
        let mut detail = format!(
            "3405 = {}, 1165 на початок = {}; 3415 = {}, 1165 на кінець = {}",
            money(cf.line("current", &cf::CASH_BEGIN)),
            money(bs.line("begin", &bs::CASH)),
            money(cf.line("current", &cf::CASH_END)),
            money(bs.line("end", &bs::CASH))
        );
        if !pre_net.is_zero() {
            detail.push_str(&format!(
                "; 3405 — залишок коштів на початок року: вступні залишки (графа «На початок» балансу) мінус рух коштів до початку обліку {}",
                money(pre_net)
            ));
        }
        if exact_ok && !units_ok {
            detail.push_str(&presented_detail(
                bs,
                &[
                    (
                        "3405 і 1165 на початок",
                        cf.line_presented("current", &cf::CASH_BEGIN),
                        bs.line_presented("begin", &bs::CASH),
                    ),
                    (
                        "3415 і 1165 на кінець",
                        cf.line_presented("current", &cf::CASH_END),
                        bs.line_presented("end", &bs::CASH),
                    ),
                ],
            ));
        }
        control(
            p,
            "X1",
            "рядки 3405 і 3415 звіту про рух грошових коштів дорівнюють рядку 1165 балансу на початок і кінець року",
            exact_ok && units_ok,
            ControlSeverity::Error,
            detail,
        );
        if cf.edition.kind == FormKind::CashFlowIndirect
            && let Some(is) = &income
        {
            // X7: 3500 = 2290 − 2295; 3540 = 2250
            let ok = cf.line("current", &cf::RESULT_BEFORE_TAX)
                == is.line("current", &is::RESULT_BEFORE_TAX)
                && cf.line("current", &cf::FINANCE_COSTS) == is.line("current", &is::FINANCE_COSTS);
            control(
                p,
                "X7",
                "рядок 3500 = 2290 − 2295 і рядок 3540 = 2250 звіту про фінансові результати",
                ok,
                ControlSeverity::Error,
                format!(
                    "3500 = {}, 2290 = {}; 3540 = {}, 2250 = {}",
                    money(cf.line("current", &cf::RESULT_BEFORE_TAX)),
                    money(is.line("current", &is::RESULT_BEFORE_TAX)),
                    money(cf.line("current", &cf::FINANCE_COSTS)),
                    money(is.line("current", &is::FINANCE_COSTS))
                ),
            );
        }
    }
    // X3, X4: form 4 against form 2
    if let (Some(f4), Some(is)) = (p.form("4").map(|f| f.table("4").cloned()), &income)
        && let Some(t) = f4
    {
        let ok = t.exact.line(&eq::NET_RESULT, "7") == is.line("current", &is::NET_RESULT);
        control(
            p,
            "X3",
            "рядок 4100 графа 7 звіту про власний капітал дорівнює чистому результату (2350 − 2355)",
            ok,
            ControlSeverity::Error,
            format!(
                "4100 = {}, 2350 = {}",
                money(t.exact.line(&eq::NET_RESULT, "7")),
                money(is.line("current", &is::NET_RESULT))
            ),
        );
        let oci = is.line("current", &is::OCI);
        let f4_oci = t.exact.line(&eq::OCI, "10");
        control(
            p,
            "X4",
            "рядок 4110 графа 10 звіту про власний капітал дорівнює іншому сукупному доходу (2460)",
            oci == f4_oci,
            ControlSeverity::Warning,
            format!("4110 = {}, 2460 = {}", money(f4_oci), money(oci)),
        );
    }
    // X8, X9: form 5 against forms 1 and 2
    if let (Some(f5), Some(bs)) = (p.form("5").cloned(), &balance) {
        let t = |code: &str| f5.table(code).cloned();
        // (section, row, column, the same amount of form 1 at the end of the year)
        let mut pairs: Vec<(String, Amount, Amount)> = Vec::new();
        // Column 3/4 «на початок року» against column 3 of form 1 (the first year of books not from
        // 1 January: the opening balances).
        if let Some(i) = t(notes::Section::Intangible.code()) {
            pairs.push((
                "080 гр. 3 / 1001 на початок".into(),
                i.exact.get("080", "3"),
                bs.line("begin", &bs::INTANGIBLE_COST),
            ));
            pairs.push((
                "080 гр. 4 / 1002 на початок".into(),
                i.exact.get("080", "4"),
                bs.line("begin", &bs::INTANGIBLE_WEAR),
            ));
        }
        if let Some(ii) = t(notes::Section::FixedAssets.code()) {
            pairs.push((
                "260 − 105 гр. 3 / 1011 на початок".into(),
                ii.exact.get("260", "3") - ii.exact.get("105", "3"),
                bs.line("begin", &bs::FIXED_COST),
            ));
            pairs.push((
                "260 − 105 гр. 4 / 1012 на початок".into(),
                ii.exact.get("260", "4") - ii.exact.get("105", "4"),
                bs.line("begin", &bs::FIXED_WEAR),
            ));
        }
        if let Some(i) = t(notes::Section::Intangible.code()) {
            pairs.push((
                "080 гр. 14 / 1001".into(),
                i.exact.get("080", "14"),
                bs.line("end", &bs::INTANGIBLE_COST),
            ));
            pairs.push((
                "080 гр. 15 / 1002".into(),
                i.exact.get("080", "15"),
                bs.line("end", &bs::INTANGIBLE_WEAR),
            ));
        }
        if let Some(ii) = t(notes::Section::FixedAssets.code()) {
            let cost = ii.exact.get("260", "14") - ii.exact.get("105", "14");
            let wear = ii.exact.get("260", "15") - ii.exact.get("105", "15");
            pairs.push((
                "260 − 105 гр. 14 / 1011".into(),
                cost,
                bs.line("end", &bs::FIXED_COST),
            ));
            pairs.push((
                "260 − 105 гр. 15 / 1012".into(),
                wear,
                bs.line("end", &bs::FIXED_WEAR),
            ));
            pairs.push((
                "105 гр. 14 / 1016".into(),
                ii.exact.get("105", "14"),
                bs.line("end", &bs::INVESTMENT_PROPERTY_COST),
            ));
            pairs.push((
                "105 гр. 15 / 1017".into(),
                ii.exact.get("105", "15"),
                bs.line("end", &bs::INVESTMENT_PROPERTY_WEAR),
            ));
        }
        if let Some(iii) = t(notes::Section::CapitalInvestments.code()) {
            pairs.push((
                "340 гр. 4 / 1005".into(),
                iii.exact.get("340", "4"),
                bs.line("end", &bs::CAPITAL_INVESTMENTS),
            ));
        }
        if let Some(vi) = t(notes::Section::Cash.code()) {
            pairs.push((
                "690 / 1165".into(),
                vi.exact.get("690", "3"),
                bs.line("end", &bs::CASH),
            ));
        }
        if let Some(viii) = t(notes::Section::Inventories.code()) {
            // 870 (current biological assets) is line 1110 of the balance sheet
            pairs.push((
                "920 − 870 / 1100".into(),
                viii.exact.get("920", "3") - viii.exact.get("870", "3"),
                bs.line("end", &bs::INVENTORIES),
            ));
            pairs.push((
                "870 / 1110".into(),
                viii.exact.get("870", "3"),
                bs.line("end", &bs::BIOLOGICAL),
            ));
        }
        if !pairs.is_empty() {
            let mut wrong: Vec<String> = pairs
                .iter()
                .filter(|(_, a, b)| a != b)
                .map(|(what, a, b)| format!("{what}: {} ≠ {}", money(*a), money(*b)))
                .collect();
            // Check the presented values too, without a tolerance: the cell takes the presented
            // value of the line (наказ № 476, `crate::queries::notes::LINKS`).
            wrong.extend(presented_links(&f5, bs, "1"));
            control(
                p,
                "X8",
                "розділи I–III, VI і VIII приміток відповідають рядкам 1001–1017, 1005, 1100, 1110 і 1165 балансу (розділи I–II — і на початок року)",
                wrong.is_empty(),
                ControlSeverity::Warning,
                wrong.join("; "),
            );
        }
        if let Some(is) = &income {
            let mut pairs: Vec<(String, Amount, Amount)> = Vec::new();
            if let Some(xii) = t(notes::Section::ProfitTax.code()) {
                pairs.push((
                    "1240 / 2300".into(),
                    xii.exact.line(&notes::PROFIT_TAX_TOTAL, "3"),
                    is.line("current", &is::PROFIT_TAX),
                ));
            }
            if let Some(v) = t(notes::Section::IncomeAndExpenses.code()) {
                let sum = |rows: &[&str], col: &str| -> Amount {
                    rows.iter().map(|r| v.exact.get(r, col)).sum()
                };
                const A: &[&str] = &["440", "450", "460", "470", "480", "490"];
                const B: &[&str] = &["500", "510", "520"];
                const C: &[&str] = &["530", "540", "550", "560"];
                const D: &[&str] = &["570", "580", "590", "600", "610", "620", "630"];
                for (what, rows, col, line) in [
                    (
                        "розд. V А доходи / 2120",
                        A,
                        "3",
                        is::OTHER_OPERATING_INCOME,
                    ),
                    (
                        "розд. V А витрати / 2180",
                        A,
                        "4",
                        is::OTHER_OPERATING_EXPENSES,
                    ),
                    ("розд. V Б доходи / 2200", B, "3", is::EQUITY_INCOME),
                    ("розд. V Б витрати / 2255", B, "4", is::EQUITY_LOSSES),
                    ("розд. V В доходи / 2220", C, "3", is::OTHER_FINANCE_INCOME),
                    ("розд. V В витрати / 2250", C, "4", is::FINANCE_COSTS),
                    ("розд. V Г доходи / 2240", D, "3", is::OTHER_INCOME),
                    ("розд. V Г витрати / 2270", D, "4", is::OTHER_EXPENSES),
                ] {
                    pairs.push((what.into(), sum(rows, col), is.line("current", &line)));
                }
            }
            if !pairs.is_empty() {
                let mut wrong: Vec<String> = pairs
                    .iter()
                    .filter(|(_, a, b)| a != b)
                    .map(|(what, a, b)| format!("{what}: {} ≠ {}", money(*a), money(*b)))
                    .collect();
                wrong.extend(presented_links(&f5, is, "2"));
                control(
                    p,
                    "X9",
                    "рядок 1240 і розділ V приміток відповідають рядкам 2300 і 2120–2270 звіту про фінансові результати",
                    wrong.is_empty(),
                    ControlSeverity::Warning,
                    wrong.join("; "),
                );
            }
        }
    }
    // X11: the profit tax return (lines 01, 02) and the income statement
    if let Some(is) = &income
        && matches!(to.month(), 3 | 6 | 9 | 12)
        && to
            == NaiveDate::from_ymd_opt(to.year(), to.month(), 1)
                .and_then(|d| d.checked_add_months(chrono::Months::new(1)))
                .and_then(|d| d.pred_opt())
                // saturate: the end of the month of a date in the books always exists
                .unwrap_or(to)
    {
        // The tax system at the end of the reporting period (the dated tax profile).
        let general = ctx.tax_profile(&p.org, to)?.tax_system.is_general();
        if general {
            // Takes the return of the profit tax module (through the port of the core; without it
            // there is no control) for the year to date: I квартал, півріччя, 9 місяців, рік.
            let period = engine::ports::year_to_date(Period::of(to));
            let decl = ctx
                .port::<dyn ProfitTaxReturn>()
                .zip(period)
                .map(|(r, period)| r.lines(ctx, &p.org, period));
            // The income of form 2: lines 2000 + 2120 + 2200 + 2220 + 2240 (2280 of the small
            // forms).
            let income_total: Amount = if is.edition.form == "2" {
                [
                    is::REVENUE,
                    is::OTHER_OPERATING_INCOME,
                    is::EQUITY_INCOME,
                    is::OTHER_FINANCE_INCOME,
                    is::OTHER_INCOME,
                ]
                .iter()
                .map(|l| is.line("current", l))
                .sum()
            } else {
                is.line("current", &is::TOTAL_INCOME)
            };
            let whole = |a: Amount| regforms::round_amount_uah(a);
            if let Some(Ok(decl)) = &decl
                && decl.special
            {
                // A Дія Сіті resident on the special conditions: line 01 is the income by the
                // accounting rules from 1 January (for the whole year in the combined return for
                // the transition year); lines 02–06 are empty (пп. 137.10.1 ПКУ) or cover only the
                // general part, so line 02 is not compared with form 2.
                let ok = whole(income_total) == decl.line_01.decimal();
                control(
                    p,
                    "X11",
                    "рядок 01 декларації з податку на прибуток резидента Дія Сіті на особливих умовах відповідає доходам звіту про фінансові результати",
                    ok,
                    ControlSeverity::Error,
                    format!(
                        "р. 01 = {}, доходи = {}",
                        money(decl.line_01),
                        money(income_total)
                    ),
                );
            } else if let Some(Ok(decl)) = &decl
                && (decl.from.month(), decl.from.day()) != (1, 1)
            {
                // The general conditions of a Дія Сіті resident start within the year (after the
                // loss of the status, пп. 137.10.8 «б» ПКУ): lines 01–02 cover only that part,
                // while the statements cover the year from 1 January (unverified).
                let label = "рядки 01 і 02 декларації з податку на прибуток відповідають доходам і фінансовому результату до оподаткування";
                p.controls.push(CrossControl {
                    id: "X11",
                    label: label.to_string(),
                    ok: true,
                    severity: ControlSeverity::Error,
                    message: format!(
                        "Контроль X11: {label} — не застосовується: декларація на загальних умовах охоплює період з {} (до цього — особливі умови резидента Дія Сіті), а звітність — з 1 січня",
                        kernel::format_date_ua(decl.from)
                    ),
                });
            } else if let Some(Ok(decl)) = decl {
                let ok = whole(income_total) == decl.line_01.decimal()
                    && whole(is.line("current", &is::RESULT_BEFORE_TAX)) == decl.line_02.decimal();
                control(
                    p,
                    "X11",
                    "рядки 01 і 02 декларації з податку на прибуток відповідають доходам і фінансовому результату до оподаткування",
                    ok,
                    ControlSeverity::Error,
                    format!(
                        "р. 01 = {}, доходи = {}; р. 02 = {}, 2290 = {}",
                        money(decl.line_01),
                        money(income_total),
                        money(decl.line_02),
                        money(is.line("current", &is::RESULT_BEFORE_TAX))
                    ),
                );
            }
        }
    }
    let _ = b;
    Ok(())
}

/// X12: the category of the year allows the framework (not simpler, ст. 11 Закону № 996-XIV).
fn framework_check(ctx: &ReadCtx<'_>, p: &mut Package) -> Result<()> {
    let year = p.period.year();
    let item = ctx.catalog_item_of(Organization::CODE, &p.org)?;
    let category = item
        .data_draft::<OrganizationData>()
        .strict()?
        .enterprise_category
        .map(Category::of)
        .or(store::category_record(ctx, &p.org, year)?.map(|r| r.category));
    if let Some(c) = category {
        let simplest = c.simplest_framework();
        let ok = p.framework >= simplest;
        control(
            p,
            "X12",
            format!(
                "склад звітності ({}) не простіший, ніж дозволяє категорія ({})",
                p.framework.label(),
                c.label()
            ),
            ok,
            ControlSeverity::Error,
            format!(
                "для категорії «{}» потрібна {}",
                c.label(),
                simplest.label()
            ),
        );
        // Being a public-interest entity (ст. 12-1 Закону № 996-XIV) is not a field of the card:
        // only the category indicates it (the card never had a `pie` key, so none is read).
        if matches!(c, Category::Large) {
            p.diagnostics.push(
                Notice::new(
                    N::IfrsRequired,
                    "Підприємство має складати фінансову звітність за МСФЗ (ст. 12-1 Закону № 996-XIV): форми НП(С)БО формуються лише для довідки",
                )
                .into(),
            );
        }
    }
    Ok(())
}

/// Fingerprint of the ledger for the months of the period (the closing fingerprint of every month
/// from January to the end of the period).
pub fn fingerprint(ctx: &ReadCtx<'_>, org: &Id, period: StatementPeriod) -> Result<String> {
    let mut h = Sha256::new();
    let first = Period::of(period.from);
    let months: Vec<Period> = first.through(Period::of(period.to)).collect();
    // The months in one reading of the ledger.
    for fingerprint in engine::closing::fingerprints(ctx, org, &months)? {
        h.update(fingerprint.as_bytes());
        h.update(b";");
    }
    Ok(hex::encode(h.finalize()))
}

/// Whether every month of the period is closed. A month that «потребує перезакриття» only because
/// of its analytics keeps its regulated figures (`ANALYTICS_ONLY`) and counts as closed, because
/// the statements read only the regulated figures.
pub fn months_closed(ctx: &ReadCtx<'_>, org: &Id, period: StatementPeriod) -> Result<bool> {
    let st = status(ctx, org, period.to.year())?;
    let mut to_judge = Vec::new();
    for m in st
        .months
        .iter()
        .filter(|m| m.period.month() <= period.to.month())
    {
        match m.status {
            MonthStatus::Closed | MonthStatus::BeforeStart => {}
            MonthStatus::NeedsReclose => to_judge.push(m.period),
            _ => return Ok(false),
        }
    }
    engine::closing::regulated_current(ctx, org, &to_judge)
}

/// The snapshot data: exact and presented values of every form.
pub fn snapshot_data(p: &Package) -> Value {
    let forms: Vec<SnapshotForm<'_>> = p
        .forms
        .iter()
        .map(|f| {
            let mut exact = serde_json::Map::new();
            let mut presented = serde_json::Map::new();
            for c in &f.columns {
                exact.insert(
                    c.key.to_string(),
                    json!(
                        c.exact
                            .values
                            .iter()
                            .map(|(k, v)| (k.clone(), v.to_scaled()))
                            .collect::<std::collections::BTreeMap<_, _>>()
                    ),
                );
                presented.insert(c.key.to_string(), json!(c.presented.units()));
            }
            SnapshotForm {
                form: &f.edition.form,
                edition: &f.edition.edition,
                exact,
                presented,
                tables: f
                    .tables
                    .iter()
                    .map(|t| SnapshotTable {
                        code: &t.code,
                        presented: &t.presented,
                    })
                    .collect(),
                sources: f.columns.iter().map(|c| (c.key, c.source)).collect(),
            }
        })
        .collect();
    serde_json::to_value(Snapshot {
        forms,
        controls: &p.controls,
    })
    // saturate: a view of plain fields always serializes
    .unwrap_or_default()
}

/// The data of a snapshot of the approved statements (`pri_statements_runs.data`): the forms with
/// their exact and presented values, the controls between them.
#[derive(Serialize)]
struct Snapshot<'a> {
    forms: Vec<SnapshotForm<'a>>,
    controls: &'a [CrossControl],
}

/// A form of a snapshot: the values by column key, the tables, the sources of the columns.
#[derive(Serialize)]
struct SnapshotForm<'a> {
    form: &'a str,
    edition: &'a str,
    exact: serde_json::Map<String, Value>,
    presented: serde_json::Map<String, Value>,
    tables: Vec<SnapshotTable<'a>>,
    sources: std::collections::BTreeMap<&'a str, ColumnSource>,
}

/// A table of a snapshot form, with its presented values.
#[derive(Serialize)]
struct SnapshotTable<'a> {
    code: &'a str,
    presented: &'a crate::domain::table::TableUnits,
}

/// Approves the statements of the period: refuses with the list of errors, otherwise stores a
/// snapshot (status `APPROVED`). The errors are those of the reporting rules (gate `Approve`;
/// `crate::rules::invariants`). The registry runs them for the month of `to` and records their
/// findings, the same set that [`Package::blocking`] lists.
pub fn approve(ctx: &mut WriteCtx<'_>, org: &Id, to: NaiveDate, reason: &str) -> Result<StoredRun> {
    let mut diagnostics = ctx.check_rules(
        org,
        Period::of(to),
        &engine::RuleScope::area(crate::rules::invariants::REPORTING),
        engine::Gate::Approve,
    )?;
    // A closed month of the period that changed after its closing has to be re-closed first,
    // because the figures of the statements rest on it (`engine.closed_month_is_current`, Ap·Bus).
    diagnostics.extend(ctx.check_rules(
        org,
        Period::of(to),
        &engine::RuleScope::rules(&[engine::closing::CLOSED_MONTH_IS_CURRENT]),
        engine::Gate::Approve,
    )?);
    let blocking: Vec<String> = diagnostics
        .into_iter()
        .filter(|d| d.severity() == Severity::Error)
        .map(|d| d.message)
        .collect();
    let read = ctx.read();
    let p = package(&read, org, to, None)?;
    if !blocking.is_empty() {
        let shown: Vec<String> = blocking.iter().take(10).cloned().collect();
        return Err(Error::business(format!(
            "Звітність не можна затвердити, доки є помилки ({}): {}",
            blocking.len(),
            shown.join("; ")
        )));
    }
    let mut data = snapshot_data(&p);
    data[MONTHS_CLOSED] = json!(months_closed(&read, org, p.period)?);
    // The business date of the approval: the splits and consolidations of shares up to it are in
    // section IV of form 2 (П(С)БО 24 п. 15).
    data["approvedOn"] = json!(read.today());
    let period = tax_period_of(to);
    let run = StoredRun {
        id: Id::new(),
        period_type: period.kind().code(),
        period_month: period.end().month(),
        period_year: period.end().year(),
        framework: p.framework.code().to_string(),
        status: store::RunStatus::Approved,
        fingerprint: fingerprint(&read, org, p.period)?,
        data,
        reason: reason.trim().to_string(),
        created_at: store::run_created_now(ctx.app()),
    };
    store::insert_run(ctx, org, &run)?;
    Ok(run)
}

/// The current status of an approved snapshot of the statements, as `statements.approval.list` and
/// `statements.package.get` show it: the stored status ([`store::RunStatus`]), or `STALE` when the
/// period changed after the approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum RunState {
    #[value(code = "APPROVED", label = "Затверджено")]
    Approved,
    #[value(code = "FILED", label = "Подано")]
    Filed,
    /// The ledger of the period changed or a month of it was reopened after the approval.
    #[value(code = "STALE", label = "Дані змінилися після затвердження")]
    Stale,
    /// A later approval of the same period replaced it.
    #[value(code = "SUPERSEDED", label = "Замінено пізнішим затвердженням")]
    Superseded,
}

engine::labelled_codes!(RunState, "StatementsRunState");

impl RunState {
    /// Approved or filed, and the period unchanged since: the statements are in force.
    pub fn in_force(self) -> bool {
        matches!(self, RunState::Approved | RunState::Filed)
    }
}

/// The snapshot key of approved statements that records whether every month of the period was
/// closed when they were approved ([`months_closed`]; a reopened month makes them `STALE`).
const MONTHS_CLOSED: &str = "monthsClosed";
/// The name of [`MONTHS_CLOSED`] in the error about a damaged snapshot.
const MONTHS_CLOSED_LABEL: &str = "Місяці періоду закрито на дату затвердження";

/// The current status of a stored snapshot: `STALE` when the ledger of the period changed after the
/// approval or a month of the period was reopened.
pub fn effective_status(ctx: &ReadCtx<'_>, org: &Id, run: &StoredRun) -> Result<RunState> {
    if run.status == store::RunStatus::Superseded {
        return Ok(RunState::Superseded);
    }
    let Some(to) = NaiveDate::from_ymd_opt(run.period_year, run.period_month, 1)
        .and_then(|d| d.checked_add_months(chrono::Months::new(1)))
        .and_then(|d| d.pred_opt())
    else {
        return Ok(RunState::Approved);
    };
    let period = StatementPeriod::year_to(to);
    let changed = fingerprint(ctx, org, period)? != run.fingerprint;
    // The flag that the approval wrote (empty if the snapshot has none); a damaged one is an error
    // that names it, not «not closed».
    let closed_then = engine::fields::value::boolean(
        MONTHS_CLOSED,
        MONTHS_CLOSED_LABEL,
        run.data.get(MONTHS_CLOSED),
    )?;
    let reopened = closed_then == Some(true) && !months_closed(ctx, org, period)?;
    if changed || reopened {
        return Ok(RunState::Stale);
    }
    Ok(if run.status == store::RunStatus::Filed {
        RunState::Filed
    } else {
        RunState::Approved
    })
}

/// The label of where a column comes from (for the views).
pub fn source_label(s: ColumnSource) -> &'static str {
    match s {
        ColumnSource::Ledger => "дані обліку",
        ColumnSource::Manual => "введені порівняльні показники",
        ColumnSource::Import => "імпортовані порівняльні показники",
        ColumnSource::Snapshot => "затверджена звітність попереднього року",
        ColumnSource::Opening => "вступні залишки на день перед початком обліку",
    }
}
