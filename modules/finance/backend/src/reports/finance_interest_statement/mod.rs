//! «Довідка-розрахунок відсотків» (`finance.interest_statement`) of a contract (or of every
//! interest-bearing one) for a period: the primary document of the accrual (951/732), by interest
//! periods — the accruals of the closing, so that the rows add up to its entries — and, within a
//! period, by segments of equal balance and rate (a contract of the constant periodic rate has one
//! basis for the whole period: the balance at its start); its print form is in `print/`.

/// Print forms of the report.
pub mod print {
    pub mod finance_interest_statement_print;
}

use ::print::totals::CurrencyTotals;
use engine::kinds::{Contract, Organization};
use engine::notice::Notice;
use engine::prelude::*;
use engine::report::period_subtitle;
use engine::typed::{FieldSet, Ref, ReportParams, ReportRow, ReportRowValues, ReportTotals};
use kernel::{Currency, Percent};

use super::read_params;
use crate::documents::finance_schedule::financial_contract;
use crate::domain::interest::BaseDays;
use crate::model::SECTION;
use crate::model::contract::{self, FinContract};
use crate::queries::interest_calc::{InterestCalc, InterestSegment, interest_calc};
use crate::rules::notices::FinanceNotice;

/// Code of the report.
pub const INTEREST_STATEMENT: &str = "finance.interest_statement";

/// Registers the report with its print form.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.report(InterestStatement)
        .place(SECTION, 220)
        .print(print::finance_interest_statement_print::InterestStatementPrint);
}

fn contract_param(f: FieldMeta) -> FieldMeta {
    financial_contract(f, "У договорі «{value}» не обрано вид фінансового договору")
}

/// The statement parameters: the organization, a contract (blank means every one with interest) and
/// the period.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct StatementParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(
        label = "Договір",
        hint = "Порожньо — усі договори з відсотками",
        meta = contract_param
    )]
    pub contract: Option<Ref<Contract>>,
    #[field(label = "Початок періоду")]
    pub from: Date,
    #[field(label = "Кінець періоду")]
    pub to: Date,
}

impl StatementParams {
    /// The parameters of a call (`report.run`, the print form): the period in order.
    pub fn of(params: &Value) -> Result<StatementParams> {
        let p: StatementParams = read_params(params)?;
        if p.from > p.to {
            return Err(Error::field(
                StatementParams::F.from.name(),
                "Початок періоду пізніший за кінець",
            ));
        }
        Ok(p)
    }
}

/// The statement columns: a row is an interest period (the accrual of the closing for its days) or
/// a segment of equal balance, rate and year base within it.
#[derive(ReportRow, Debug, Clone, PartialEq)]
pub struct StatementRow {
    #[column(label = "Договір")]
    pub contract: String,
    #[column(label = "З")]
    pub from: Date,
    #[column(label = "По")]
    pub to: Date,
    #[column(label = "Днів")]
    pub days: BaseDays,
    /// The principal outstanding over the segment: a state, shown at zero too.
    #[column(label = "Залишок тіла", state)]
    pub base: Amount,
    #[column(label = "Ставка, % річних")]
    pub rate: Percent,
    #[column(label = "Днів у році")]
    pub year_days: BaseDays,
    #[column(label = "Тіло")]
    pub kind: String,
    #[column(label = "Відсотки")]
    pub amount: Amount,
}

/// The statement total in hryvnias; interest of contracts in a currency is not added to it.
#[derive(ReportTotals, Debug, Clone, PartialEq)]
#[totals(of = StatementRow)]
pub struct StatementTotals {
    pub amount: Amount,
}

pub struct InterestStatement;

impl Report for InterestStatement {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(INTEREST_STATEMENT, "Довідка-розрахунок відсотків")
            .sortable(false)
            .params(StatementParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = StatementParams::of(params)?;
        let (from, to) = (p.from, p.to);
        let contracts = interest_contracts(ctx, &p)?;
        let subtitle = match contracts.as_slice() {
            [one] => format!("{} за {}", one.name, period_subtitle(from, to)),
            _ => format!("за {}", period_subtitle(from, to)),
        };
        let mut r = ReportResult::new(
            "Довідка-розрахунок відсотків",
            subtitle,
            StatementRow::columns(),
        );
        let f = StatementRow::F;
        let mut totals = CurrencyTotals::new();
        let mut basis = Basis::default();
        for c in &contracts {
            let calc = interest_calc(ctx, c, from, to)?;
            if calc.periods.is_empty() {
                continue;
            }
            basis.see(&calc);
            let mut group = ReportRow::new(0)
                .style(RowStyle::Group)
                .cell(f.contract.name(), &c.name)
                .cell(f.kind.name(), c.currency())
                .amount(f.amount.name(), calc.total);
            // Each interest period gets a row with the accrual of the closing for its days. Several
            // segments of equal balance and rate are listed under it; a single segment is the row
            // itself.
            for p in &calc.periods {
                let segments: Vec<&InterestSegment> = calc.segments_of(p).collect();
                let mut row = ReportRow::new(1)
                    .cell(f.contract.name(), &c.name)
                    .cell(f.from.name(), p.from)
                    .cell(f.to.name(), p.to)
                    .cell(f.days.name(), p.days.to_string())
                    .amount(f.amount.name(), p.amount);
                match segments.as_slice() {
                    [one] => row = segment_cells(row, one),
                    many => {
                        for s in many {
                            row = row.child(segment_cells(
                                ReportRow::new(2)
                                    .cell(f.contract.name(), &c.name)
                                    .cell(f.from.name(), s.from)
                                    .cell(f.to.name(), s.to)
                                    .cell(f.days.name(), s.days.to_string())
                                    .amount(f.amount.name(), s.amount),
                                s,
                            ));
                        }
                    }
                }
                group = group.child(row);
            }
            totals.add(c.cur(calc.total));
            r.rows.push(group);
        }
        // The total only of hryvnias (interest of different currencies is not one total, В6).
        if totals.is_empty() || totals.only_uah() {
            r.set_totals(&StatementTotals {
                amount: totals.get(Currency::UAH).amount(),
            });
        }
        // How a row is computed: only when there is a row to explain.
        if let Some(note) = basis.note() {
            r.notice(Notice::new(FinanceNotice::InterestStatementRounding, note));
        }
        Ok(r)
    }
}

/// The cells of a segment: the principal, the rate, the year base (blank for the constant periodic
/// rate — no days are counted) and what the principal is.
fn segment_cells(row: ReportRow, s: &InterestSegment) -> ReportRow {
    let f = StatementRow::F;
    let row = row
        .state(f.base.name(), s.base)
        .cell(f.rate.name(), s.rate.value().normalize().to_string())
        .cell(f.kind.name(), principal_label(s));
    match s.year_days {
        Some(year) => row.cell(f.year_days.name(), year.to_string()),
        None => row,
    }
}

/// What the principal of a segment is: not yet due or overdue on its days, or the liability at
/// the start of the interest period — with the share of the period a part of it accrues.
fn principal_label(s: &InterestSegment) -> String {
    match s.period_days {
        Some(all) if all != s.days => format!("на початок періоду; {} з {all} дн.", s.days),
        Some(_) => "на початок періоду".to_string(),
        None if s.overdue => "прострочене".to_string(),
        None => "строкове".to_string(),
    }
}

/// How the interest of the contracts of a statement is computed: the note of the report and of
/// its print form says only what its rows are.
#[derive(Debug, Clone, Copy, Default)]
pub struct Basis {
    daily: bool,
    periodic: bool,
}

/// The interest of days (`DAILY`).
const DAILY_NOTE: &str = "Відсотки за день — залишок тіла на кінець дня × ставка / 100 / днів у році бази; день видачі враховується, день погашення — ні. Рядок — процентний період: його сума — нарахування закриття за ці дні, округлене до копійки один раз. Якщо в періоді змінювався залишок чи ставка, під ним — відрізки, кожен округлено окремо, тож їхня сума може відрізнятися від суми періоду на копійку.";

/// The constant periodic rate (`PERIODIC`): НП(С)БО 14 розд. II п. 1 — «із застосуванням незмінної
/// ставки відсотка в оренді на залишок зобов'язань на початок звітного періоду».
const PERIODIC_NOTE: &str = "Незмінна періодична ставка: відсотки процентного періоду — залишок зобов'язання на початок періоду × ставка / 100 / 12, дні в році не застосовуються; останній період — різниця між платежем і залишком. Платіж зменшує залишок наступного періоду. Відсотки першого періоду повні, навіть якщо днів у ньому менше за місяць: перший платіж дисконтовано на один період. Частина періоду — його відсотки пропорційно дням (рядок показує, скільки днів із скількох).";

impl Basis {
    /// Takes in the rows of a contract.
    pub fn see(&mut self, calc: &InterestCalc) {
        for s in &calc.segments {
            match s.period_days {
                Some(_) => self.periodic = true,
                None => self.daily = true,
            }
        }
    }

    /// The note of the statement (`None`: no rows to explain).
    pub fn note(self) -> Option<String> {
        let parts: Vec<&str> = [
            self.daily.then_some(DAILY_NOTE),
            self.periodic.then_some(PERIODIC_NOTE),
        ]
        .into_iter()
        .flatten()
        .collect();
        (!parts.is_empty()).then(|| parts.join(" "))
    }
}

/// Contracts of the interest statement: the chosen one, otherwise every interest-bearing one.
pub fn interest_contracts(ctx: &ReadCtx<'_>, p: &StatementParams) -> Result<Vec<FinContract>> {
    Ok(match p.contract {
        Some(r) => vec![contract::required(ctx, &r.id())?],
        None => contract::of_org(ctx, &p.org.id())?
            .into_iter()
            .filter(|c| c.bears_interest())
            .collect(),
    })
}
