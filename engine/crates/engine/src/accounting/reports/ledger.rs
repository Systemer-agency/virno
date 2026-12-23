//! Reports of the general ledger on the journal-order builder: «Журнал-ордер і відомість по
//! рахунку» (`journal_order`), «Регістри обліку (наказ № 356)» (`register_356`) and «Головна
//! книга» (`general_ledger`).

use crate::acc;
use crate::meta::Condition;
use chrono::Datelike;
use serde_json::{Value, json};

use super::base::{BY_SUBCONTO_HINT, DETAIL1_HINT, DETAIL2_HINT, DETAIL3_HINT};
use super::columns::{self as col, Cells};
use super::journal::{
    AccLevel, BalanceMode, JournalSpec, RowAxis, SideCols, SubcontoPos, build_journal,
};
use super::params::{PeriodParams, code_of, read};
use super::registers356::{FORMS_356, form_356, journal_of};
use super::{Drill, Report, ReportResult, std_params};
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::gl::SubcontoDetail;
use crate::meta::ReportMeta;
use crate::registers::Periodicity;
use crate::typed::{Account, FieldEnum, FieldSet, ReportParams, SubcontoValue};

/// «Кор. рахунки»: the level of the corresponding accounts of a register.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum CorrLevel {
    #[value(code = "SYNTHETIC", label = "Рахунки (2 знаки)")]
    Synthetic,
    #[value(code = "SUBACCOUNT", label = "Субрахунки")]
    Subaccount,
}

/// The hint of «Кор. рахунки».
const CORR_LEVEL_HINT: &str =
    "Наказ № 356, п. 5: регістри ведуться щонайменше за синтетичними рахунками";

/// Returns the level of the corresponding accounts given in `corrLevel` (synthetic if blank).
fn corr_level(field: &str, value: Option<&str>) -> Result<AccLevel> {
    let level = code_of::<CorrLevel>(field, value, |other| {
        format!("Невідомий рівень рахунків «{other}»: «SYNTHETIC» або «SUBACCOUNT»")
    })?;
    Ok(match level {
        None | Some(CorrLevel::Synthetic) => AccLevel::Synthetic,
        Some(CorrLevel::Subaccount) => AccLevel::Subaccount,
    })
}

// ---------------------------------------------------------------------------------------------
// journal_order

/// «Журнал-ордер і відомість за рахунком»: turnovers of one account against the corresponding
/// accounts grouped by sub-accounts, days, months, subconto or documents, with balances.
pub struct JournalOrder;

impl JournalOrder {
    /// Report code.
    pub const CODE: &'static str = "journal_order";
}

/// Cash accounts, whose journal-order is kept by days (наказ № 356, п. 20).
const CASH: &[&str] = &[
    acc::CASH.code(),
    acc::BANK_ACCOUNTS.code(),
    acc::OTHER_FUNDS.code(),
];

/// «Вид» of «Журнал-ордер і відомість за рахунком».
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum JournalSide {
    #[value(code = "CREDIT", label = "Журнал-ордер (за кредитом)")]
    Credit,
    #[value(code = "DEBIT", label = "Відомість (за дебетом)")]
    Debit,
    #[value(code = "BOTH", label = "Дебет і кредит")]
    Both,
}

/// «Рядки» of «Журнал-ордер і відомість за рахунком».
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum JournalRows {
    #[value(code = "NONE", label = "Без групування")]
    None,
    #[value(code = "SUBACCOUNT", label = "За субрахунками")]
    Subaccount,
    #[value(code = "DAY", label = "За днями")]
    Day,
    #[value(code = "MONTH", label = "За місяцями")]
    Month,
    #[value(code = "SUBCONTO", label = "За аналітикою")]
    Subconto,
    #[value(code = "DOCUMENT", label = "За документами")]
    Document,
}

/// The rows grouped by subconto: the detail levels and «З документами» are shown for them.
const BY_SUBCONTO: &[&str] = &[JournalRows::Subconto.code()];

/// The parameters of «Журнал-ордер і відомість за рахунком». «Вид», «Рядки» and «Кор. рахунки»
/// are texts with the options of their enums: an unknown code has the message of the report.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct JournalOrderParams {
    #[field(flatten)]
    pub period: PeriodParams,
    #[field(label = "Рахунок")]
    pub account: Account,
    #[field(
        label = "Вид",
        ctor = enumeration(JournalSide::OPTIONS),
        default_value(json!(JournalSide::Credit.code()))
    )]
    pub side: Option<String>,
    #[field(
        label = "Рядки",
        ctor = enumeration(JournalRows::OPTIONS),
        hint = "Порожньо — за днями для 30, 31, 33; за аналітикою для рахунків, що її мають"
    )]
    pub rows: Option<String>,
    #[field(
        label = "Деталізація 1",
        ctor = subconto_detail(Self::F.account.name()),
        hint = DETAIL1_HINT,
        visible_when(Condition::field_in(Self::F.rows, BY_SUBCONTO))
    )]
    pub detail1: Option<String>,
    #[field(
        label = "Деталізація 2",
        ctor = subconto_detail(Self::F.account.name()),
        hint = DETAIL2_HINT,
        visible_when(Condition::field_in(Self::F.rows, BY_SUBCONTO))
    )]
    pub detail2: Option<String>,
    #[field(
        label = "Деталізація 3",
        ctor = subconto_detail(Self::F.account.name()),
        hint = DETAIL3_HINT,
        visible_when(Condition::field_in(Self::F.rows, BY_SUBCONTO))
    )]
    pub detail3: Option<String>,
    #[field(label = "Рівнів аналітики (1–3)", hint = BY_SUBCONTO_HINT, hidden)]
    pub by_subconto: Option<i64>,
    #[field(
        label = "З документами",
        default_value(json!(false)),
        visible_when(Condition::field_in(Self::F.rows, BY_SUBCONTO))
    )]
    pub with_documents: bool,
    #[field(
        label = "Кор. рахунки",
        ctor = enumeration(CorrLevel::OPTIONS),
        default_value(json!(CorrLevel::Synthetic.code())),
        hint = CORR_LEVEL_HINT
    )]
    pub corr_level: Option<String>,
    /// If missing, the balance is shown.
    #[field(label = "Сальдо", default_value(json!(true)))]
    pub show_balance: Option<bool>,
    #[field(label = "Аналітика 1", ctor = subconto(Self::F.account, 1))]
    pub sub1: Option<SubcontoValue>,
    #[field(label = "Аналітика 2", ctor = subconto(Self::F.account, 2))]
    pub sub2: Option<SubcontoValue>,
    #[field(label = "Аналітика 3", ctor = subconto(Self::F.account, 3))]
    pub sub3: Option<SubcontoValue>,
}

impl Report for JournalOrder {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(JournalOrder::CODE, "Журнал-ордер і відомість за рахунком")
            .params(JournalOrderParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: JournalOrderParams = read(params)?;
        let f = JournalOrderParams::F;
        let org = p.period.org();
        let (from, to) = p.period.range()?;
        let account = p.account.code().to_string();
        let chart = ctx.chart()?;
        let acc = chart.require(&account)?.clone();
        let side = code_of::<JournalSide>(f.side.name(), p.side.as_deref(), |other| {
            format!("Невідомий вид «{other}»: «CREDIT», «DEBIT» або «BOTH»")
        })?
        // saturate: if no side is given, it is the credit (the journal's default)
        .unwrap_or(JournalSide::Credit);
        let (debit, credit, title) = match side {
            JournalSide::Credit => (SideCols::None, SideCols::ByCorr, "Журнал-ордер за рахунком"),
            JournalSide::Debit => (SideCols::ByCorr, SideCols::None, "Відомість за рахунком"),
            JournalSide::Both => (
                SideCols::ByCorr,
                SideCols::ByCorr,
                "Журнал-ордер і відомість за рахунком",
            ),
        };
        let rows = code_of::<JournalRows>(f.rows.name(), p.rows.as_deref(), |other| {
            format!("Невідоме групування рядків «{other}»")
        })?;
        let rows = match rows {
            Some(r) => r,
            None if CASH.contains(&chart.top_level(&account)) => JournalRows::Day,
            None if !acc.subconto.is_empty() => JournalRows::Subconto,
            None => JournalRows::None,
        };
        // «Деталізація 1–3», else the old «Рівнів субконто» 1–3 in the order of the
        // account
        let levels = [
            (f.detail1.name(), p.detail1.as_deref()),
            (f.detail2.name(), p.detail2.as_deref()),
            (f.detail3.name(), p.detail3.as_deref()),
        ];
        let detail = super::base::subconto_detail(
            ctx,
            levels,
            p.by_subconto,
            Some(&account),
            &chart,
            1,
            false,
        )?;
        let sub_axes: Vec<RowAxis> = match detail {
            SubcontoDetail::Kinds(kinds) => kinds.into_iter().map(RowAxis::SubcontoKind).collect(),
            SubcontoDetail::Levels(n) => {
                let n = n.clamp(1, 3).min(acc.subconto.len().max(1));
                SubcontoPos::ALL
                    .into_iter()
                    .take(n)
                    .map(RowAxis::Subconto)
                    .collect()
            }
        };
        let mut axes = match rows {
            JournalRows::None => Vec::new(),
            JournalRows::Subaccount => vec![RowAxis::OwnAccount {
                level: AccLevel::Subaccount,
            }],
            JournalRows::Day => vec![RowAxis::Period(Periodicity::Day)],
            JournalRows::Month => vec![RowAxis::Period(Periodicity::Month)],
            JournalRows::Subconto => sub_axes,
            JournalRows::Document => vec![RowAxis::Document],
        };
        if rows == JournalRows::Subconto && p.with_documents {
            axes.push(RowAxis::Document);
        }
        // saturate: if the parameter is not given, the balance is shown (the report's default)
        let show_balance = p.show_balance.unwrap_or(true);
        let balance = match (show_balance, rows) {
            (false, _) => BalanceMode::None,
            (true, JournalRows::Subconto | JournalRows::Document | JournalRows::Subaccount) => {
                BalanceMode::Columns
            }
            (true, JournalRows::None | JournalRows::Day | JournalRows::Month) => BalanceMode::Rows,
        };
        let mut spec = JournalSpec::new(
            format!("{title} {} «{}»", acc.code, acc.name),
            &[acc.code.as_str()],
        )
        .rows(axes)
        .debit(debit)
        .credit(credit)
        .corr_level(corr_level(f.corr_level.name(), p.corr_level.as_deref())?)
        .balance(balance);
        for (i, sub) in [&p.sub1, &p.sub2, &p.sub3].into_iter().enumerate() {
            spec = spec.sub(i, sub.as_ref().map(SubcontoValue::text));
        }
        build_journal(ctx, &org, from, to, &spec)
    }
}

// ---------------------------------------------------------------------------------------------
// register_356

/// «Регістри обліку (наказ № 356)»: the journals and statements of the journal-order form.
pub struct Register356;

impl Register356 {
    /// Report code.
    pub const CODE: &'static str = "register_356";
}

/// «Рядки» of a dated register of Наказ № 356.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegisterRows {
    #[value(code = "DAY", label = "За днями")]
    Day,
    #[value(code = "MONTH", label = "За місяцями")]
    Month,
}

/// The Наказ № 356 forms as `(code, label)` pairs.
fn form_options() -> Vec<(&'static str, &'static str)> {
    FORMS_356.iter().map(|f| (f.code, f.label)).collect()
}

/// The forms of Наказ № 356 kept by days or months.
fn dated_forms() -> Vec<&'static str> {
    FORMS_356
        .iter()
        .filter(|f| f.dated)
        .map(|f| f.code)
        .collect()
}

/// The parameters of «Регістри обліку (журнали й відомості, наказ № 356)»: the register is a text
/// with the options of [`FORMS_356`] (a list of the data, not an enum).
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct Register356Params {
    #[field(flatten)]
    pub period: PeriodParams,
    #[field(label = "Регістр", ctor = enumeration(&form_options()))]
    pub form: String,
    #[field(
        label = "Рядки",
        ctor = enumeration(RegisterRows::OPTIONS),
        default_value(json!(RegisterRows::Day.code())),
        visible_when(Condition::field_in(Self::F.form, &dated_forms()))
    )]
    pub rows: Option<String>,
    #[field(
        label = "Кор. рахунки",
        ctor = enumeration(CorrLevel::OPTIONS),
        default_value(json!(CorrLevel::Synthetic.code())),
        hint = CORR_LEVEL_HINT
    )]
    pub corr_level: Option<String>,
}

impl Report for Register356 {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            Register356::CODE,
            "Регістри обліку (журнали й відомості, наказ № 356)",
        )
        .params(Register356Params::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: Register356Params = read(params)?;
        let f = Register356Params::F;
        let org = p.period.org();
        let (from, to) = p.period.range()?;
        let code = p.form.clone();
        let form = form_356(&code).ok_or_else(|| {
            Error::field(
                f.form.name(),
                format!("Невідомий регістр наказу № 356 «{code}»"),
            )
        })?;
        let rows = code_of::<RegisterRows>(f.rows.name(), p.rows.as_deref(), |other| {
            format!("Невідоме групування рядків «{other}»: «DAY» або «MONTH»")
        })?;
        let by_month = match rows {
            None | Some(RegisterRows::Day) => false,
            Some(RegisterRows::Month) => true,
        };
        let level = corr_level(f.corr_level.name(), p.corr_level.as_deref())?;
        let mut spec = form.spec(by_month).corr_level(level);
        for axis in &mut spec.rows {
            if let RowAxis::CorrAccount { level: l } = axis {
                *l = level;
            }
        }
        let chart = ctx.chart()?;
        let present: Vec<String> = spec
            .own
            .iter()
            .filter(|a| chart.get(a).is_some())
            .cloned()
            .collect();
        let prefix = if spec.credit != SideCols::None && spec.debit == SideCols::None {
            "за кредитом рахунків"
        } else if spec.debit != SideCols::None && spec.credit == SideCols::None {
            "за дебетом рахунків"
        } else {
            "рахунки"
        };
        spec.norm = Some(format!(
            "{prefix} {}; Наказ Мінфіну № 356, {} (перелік рахунків — за ред. від 06.11.2023)",
            present.join(", "),
            form.norm
        ));
        build_journal(ctx, &org, from, to, &spec)
    }
}

// ---------------------------------------------------------------------------------------------
// general_ledger

/// «Головна книга»: a synthetic account month by month over a year, with the debit turnovers from
/// the credit of the corresponding accounts («за Журналом № N»), the credit turnover as one sum,
/// and the balance (наказ № 356, п. 10–12).
pub struct GeneralLedger;

impl GeneralLedger {
    /// Report code.
    pub const CODE: &'static str = "general_ledger";
}

/// The parameters of «Головна книга».
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct GeneralLedgerParams {
    #[field(flatten)]
    pub period: PeriodParams,
    #[field(
        label = "Рахунок",
        hint = "Синтетичний рахунок (субрахунок замінюється своїм рахунком); порожньо — зведення \
                за всіма рахунками, друк — по сторінці на рахунок"
    )]
    pub account: Option<Account>,
}

impl Report for GeneralLedger {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(GeneralLedger::CODE, "Головна книга")
            .params(GeneralLedgerParams::field_metas())
            .sortable(false)
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: GeneralLedgerParams = read(params)?;
        let org = p.period.org();
        let (from, to) = p.period.range()?;
        if from.year() != to.year() {
            return Err(Error::field(
                PeriodParams::F.to.name(),
                "Головна книга ведеться в межах календарного року (наказ № 356, п. 12)",
            ));
        }
        let Some(account) = p.account.as_ref().map(|a| a.code().to_string()) else {
            return ledger_summary(ctx, org, from, to);
        };
        let chart = ctx.chart()?;
        chart.require(&account)?;
        let syn = chart.top_level(&account).to_string();
        let acc = chart.require(&syn)?.clone();
        let spec = JournalSpec::new(
            format!("Головна книга за рахунком {} «{}»", acc.code, acc.name),
            &[syn.as_str()],
        )
        .rows(vec![RowAxis::Period(Periodicity::Month)])
        .debit(SideCols::ByCorr)
        .credit(SideCols::Total)
        .balance(BalanceMode::Running)
        .norm("Наказ Мінфіну № 356, п. 10–12");
        let mut result = build_journal(ctx, &org, from, to, &spec)?;
        for c in &mut result.columns {
            if let Some(code) = c.key.strip_prefix("dr_") {
                // saturate: an account the chart has not is named by its code alone
                let name = chart.get(code).map(|a| a.name.clone()).unwrap_or_default();
                c.group = Some("Обороти за дебетом".to_string());
                c.hint = Some(match journal_of(code) {
                    Some(j) => format!("З кредиту рахунку {code} «{name}» за Журналом № {j}"),
                    None => format!("З кредиту рахунку {code} «{name}»"),
                });
            }
            match c.key.as_str() {
                "drTotal" => {
                    c.label = "Разом".to_string();
                    c.group = Some("Обороти за дебетом".to_string());
                }
                "crTotal" => {
                    c.label = "Обороти за кредитом разом".to_string();
                    c.group = None;
                }
                "closeDr" | "closeCr" => c.group = Some("Залишок".to_string()),
                _ => {}
            }
        }
        // A month's credit turnover opens the account's journal-order for that month.
        for row in &mut result.rows {
            let Some(start) = row
                .cells
                .get("period")
                .and_then(Value::as_str)
                // saturate: a drill date that does not parse counts as not given
                .and_then(|s| kernel::parse_date(s).ok())
            else {
                continue;
            };
            if row.sum_of(&col::CR_TOTAL).is_zero() {
                continue;
            }
            let end = kernel::Period::of(start).last_day().min(to);
            row.drill.insert(
                "crTotal".to_string(),
                Drill::report(
                    JournalOrder::CODE,
                    std_params(
                        &org,
                        start.max(from),
                        end,
                        json!({"account": syn, "side": "CREDIT", "rows": "NONE"}),
                    ),
                ),
            );
        }
        Ok(result)
    }
}

/// «Головна книга» without an account: one line per synthetic balance-sheet account that has a
/// balance or turnovers in the year (the turnover sheet based on the general ledger data, наказ
/// № 356, п. 13–14). A line opens the page of its account.
fn ledger_summary(
    ctx: &ReadCtx<'_>,
    org: kernel::Id,
    from: chrono::NaiveDate,
    to: chrono::NaiveDate,
) -> Result<ReportResult> {
    use super::journal::register_period;
    use super::{Column, ReportRow};
    let tb = super::TrialBalance.run(
        ctx,
        &std_params(&org, from, to, json!({"showSubaccounts": false})),
    )?;
    let chart = ctx.chart()?;
    let group = |c: Column, g: &str| c.group(g);
    let mut result = ReportResult::new(
        "Головна книга",
        format!(
            "{}, {}; Наказ Мінфіну № 356, п. 10–14",
            ctx.repr(&org.to_string())?,
            register_period(from, to)
        ),
        vec![
            col::ROW.column("Рахунок"),
            col::ROW_NAME.column("Найменування"),
            group(col::OPEN_DR.column("Дт"), "Сальдо на початок").state(),
            group(col::OPEN_CR.column("Кт"), "Сальдо на початок").state(),
            group(col::DR_TOTAL.column("Дебет"), "Обороти"),
            group(col::CR_TOTAL.column("Кредит"), "Обороти"),
            group(col::CLOSE_DR.column("Дт"), "Сальдо на кінець").state(),
            group(col::CLOSE_CR.column("Кт"), "Сальдо на кінець").state(),
        ],
    );
    // Maps the columns of the trial balance to those of the summary.
    let keys = [
        (&col::OPEN_DR, &col::OPEN_DR),
        (&col::OPEN_CR, &col::OPEN_CR),
        (&col::TURN_DR, &col::DR_TOTAL),
        (&col::TURN_CR, &col::CR_TOTAL),
        (&col::CLOSE_DR, &col::CLOSE_DR),
        (&col::CLOSE_CR, &col::CLOSE_CR),
    ];
    for r in &tb.rows {
        let Some(code) = r.cells.get(col::ACCOUNT.key()).and_then(Value::as_str) else {
            continue;
        };
        if chart.get(code).is_none_or(|a| a.off_balance) {
            continue;
        }
        let drill = Drill::report(
            GeneralLedger::CODE,
            std_params(&org, from, to, json!({"account": code})),
        );
        let mut row = ReportRow::new(0)
            .text(&col::ROW, code)
            // The name as the trial balance has it (a JSON value of its cell).
            .cell(
                col::ROW_NAME.key(),
                // saturate: a missing name shows as blank in the row
                r.cells.get(col::NAME.key()).cloned().unwrap_or_default(),
            );
        // The balances are states, `0,00` when zero.
        row = row
            .pair(
                &col::OPEN_DR,
                &col::OPEN_CR,
                r.sum_of(&col::OPEN_DR),
                r.sum_of(&col::OPEN_CR),
            )
            .sum(&col::DR_TOTAL, r.sum_of(&col::TURN_DR))
            .sum(&col::CR_TOTAL, r.sum_of(&col::TURN_CR))
            .pair(
                &col::CLOSE_DR,
                &col::CLOSE_CR,
                r.sum_of(&col::CLOSE_DR),
                r.sum_of(&col::CLOSE_CR),
            );
        let all: Vec<&str> = std::iter::once(col::ROW.key())
            .chain(std::iter::once(col::ROW_NAME.key()))
            .chain(keys.iter().map(|(_, k)| k.key()))
            .collect();
        result.rows.push(row.drill_cells(&all, &drill));
    }
    for (from_key, to_key) in keys {
        if let Some(v) = tb.totals.get(from_key.key()) {
            result.totals.insert(to_key.key().to_string(), v.clone());
        }
    }
    Ok(result)
}
