//! A form of the statements for a period (`StatementRun`): exact values of every column from the
//! ledger (or from the comparatives), presented values by algorithm R with the step of the edition,
//! manual rounding corrections, the diagnostics of the computation and the control relations of the
//! form.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use chrono::{Datelike, NaiveDate};
use engine::core_catalogs::OrgKind;
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::Kind;
use engine::year_frame::{PreStartData, PreStartPart, YearFrame};
use kernel::{FormLine, Period, TaxPeriod, Year};
use rust_decimal::Decimal;
use serde::Serialize;

use crate::domain::eps::{self, EarningsPerShare};
use crate::domain::round::{self, RoundSpec, Rounded};
use crate::domain::table::{TableUnits, TableValues, round_table};
use crate::model::edition::{
    self, ControlSeverity, Edition, FormKind, Framework, LineFill, LineKind, Op, parse_control,
    parse_formula,
};
use crate::model::forms::StatementForm;
use crate::model::forms::{bs, eq, is};
use crate::model::policy::StatementsPolicy;
use crate::queries::cash_flow::{self, IndirectInputs};
use crate::queries::compute::{self, StatementColumn};
use crate::queries::equity::{self, COLUMN_LINES, EquityInputs};
use crate::queries::notes::{self, NotesInputs};
use crate::queries::store;
use engine::format::money;
use engine::notice::Notice;

use crate::rules::notices::StatementsNotice as N;

mod helpers;
use helpers::*;
pub use helpers::{round_spec, tax_period_of};

/// Period of the statements: from the beginning of the year (cumulative, НП(С)БО 1) to `to`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsStatementPeriod")]
#[serde(rename_all = "camelCase")]
pub struct StatementPeriod {
    pub from: NaiveDate,
    pub to: NaiveDate,
}

impl StatementPeriod {
    /// From 1 January of the year of `to`.
    pub fn year_to(to: NaiveDate) -> StatementPeriod {
        StatementPeriod {
            from: kernel::dates::first_day_of_year(to),
            to,
        }
    }

    /// The balance sheet date of the column «на початок звітного року»: 31.12 of the
    /// previous year.
    pub fn begin_date(&self) -> NaiveDate {
        kernel::dates::prev_day(kernel::dates::first_day_of_year(self.to))
    }

    /// The same period one year earlier (29.02 → 28.02).
    pub fn previous(&self) -> StatementPeriod {
        StatementPeriod {
            from: year_earlier(self.from),
            to: year_earlier(self.to),
        }
    }

    pub fn year(&self) -> i32 {
        self.to.year()
    }

    pub fn month(&self) -> u32 {
        self.to.month()
    }
}

/// The same date one year earlier (29.02 → 28.02). The last day of a month becomes the last day
/// of the same month a year earlier (28.02.2029 → 29.02.2028): the comparative column covers the
/// same period of the previous year (НП(С)БО 1, form № 2).
pub fn year_earlier(d: NaiveDate) -> NaiveDate {
    use kernel::dates::{add_years, last_day_of_month};
    // The day is cut to the end of a shorter month: 29.02 → 28.02.
    let earlier = add_years(d, -1);
    if d == last_day_of_month(d) {
        last_day_of_month(earlier)
    } else {
        earlier
    }
}

/// Where the values of a column come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ColumnSource {
    /// Computed from the general ledger.
    Ledger,
    /// Comparatives entered by hand.
    Manual,
    /// Comparatives imported from the XML of filed statements.
    Import,
    /// Presented values of the approved statements of the previous year (the exact ones from
    /// the ledger).
    Snapshot,
    /// The opening balances on the day before the start of the books, used in the first year when
    /// the books do not start on 1 January and there are no comparatives of the balance sheet at 1
    /// January; the forms say so (`year_start_from_opening`).
    Opening,
}

/// A value column of a line form.
#[derive(Debug, Clone)]
pub struct RunColumn {
    /// `begin` / `end` (balance sheet), `current` / `previous` (other forms).
    pub key: &'static str,
    pub label: &'static str,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub exact: StatementColumn,
    /// Presented values fixed before algorithm R (the comparatives entered or imported, the
    /// snapshot of the filed statement of the previous year), that is, its `preset`, in units of
    /// the step of the edition.
    pub preset: BTreeMap<String, i64>,
    /// Presented values: algorithm R over the exact values with the preset ones, then the
    /// manual ±1 corrections (the only maker of a presented value).
    pub presented: Rounded,
    pub source: ColumnSource,
}

impl RunColumn {
    pub fn units(&self, line: &str) -> i64 {
        self.presented.get(line)
    }
}

/// A table of a table form.
#[derive(Debug, Clone)]
pub struct RunTable {
    pub code: String,
    pub exact: TableValues,
    pub presented: TableUnits,
}

impl RunTable {
    pub fn units(&self, row: &str, col: &str) -> i64 {
        self.presented
            .get(row)
            .and_then(|c| c.get(col))
            .copied()
            // saturate: a cell that the run does not present has no units
            .unwrap_or(0)
    }
}

/// Result of a control relation on one column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsControlResult")]
#[serde(rename_all = "camelCase")]
pub struct ControlResult {
    pub id: String,
    pub severity: ControlSeverity,
    pub label: String,
    pub column: String,
    pub exact_ok: bool,
    pub presented_ok: bool,
    pub left: Amount,
    pub right: Amount,
}

/// The code of the annual balance sheet warning that «Середня кількість працівників» on the
/// organization card differs from the personnel records.
pub const EMPLOYEES_CARD_DIFFERS: &str = "statements.employees_card_differs";

/// A form of the statements for a period.
#[derive(Debug, Clone)]
pub struct FormRun {
    pub org: Id,
    pub edition: &'static Edition,
    pub period: StatementPeriod,
    pub columns: Vec<RunColumn>,
    pub tables: Vec<RunTable>,
    /// Section IV of form 2 by column (`current`, `previous`).
    pub eps: BTreeMap<String, EarningsPerShare>,
    pub diagnostics: Vec<Diagnostic>,
    pub controls: Vec<ControlResult>,
}

impl FormRun {
    pub fn column(&self, key: &str) -> Option<&RunColumn> {
        self.columns.iter().find(|c| c.key == key)
    }

    pub fn table(&self, code: &str) -> Option<&RunTable> {
        self.tables.iter().find(|t| t.code == code)
    }

    /// Exact value of a line in a column.
    pub fn exact(&self, column: &str, line: &str) -> Amount {
        self.column(column)
            .map(|c| c.exact.value(line))
            // saturate: a column that the run does not have has no value
            .unwrap_or_default()
    }

    /// Presented units of a line in a column.
    pub fn units(&self, column: &str, line: &str) -> i64 {
        // saturate: a column that the run does not have has no units
        self.column(column).map(|c| c.units(line)).unwrap_or(0)
    }

    /// Presented value in thousands of hryvnias (`42.5`, `204`).
    pub fn presented(&self, column: &str, line: &str) -> Thousands {
        self.column(column)
            .map(|c| c.presented.presented(line))
            // saturate: a column that the run does not have is zero thousands
            .unwrap_or(Thousands::ZERO)
    }

    /// Asserts that the edition's kind is one of the kinds of the form of `line`: a line of one
    /// statement is not looked up in another (that would be a mistake in the code, not in the
    /// data).
    fn check_form<F: StatementForm>(&self, line: &FormLine<F>) {
        debug_assert!(
            F::KINDS.contains(&self.edition.kind),
            "the line {line:?} is not a line of the form {}",
            self.edition.form
        );
    }

    /// Exact value of a line of the form in a column.
    pub fn line<F: StatementForm>(&self, column: &str, line: &FormLine<F>) -> Amount {
        self.check_form(line);
        self.exact(column, line.as_str())
    }

    /// Presented units of a line of the form in a column.
    pub fn line_units<F: StatementForm>(&self, column: &str, line: &FormLine<F>) -> i64 {
        self.check_form(line);
        self.units(column, line.as_str())
    }

    /// Presented value of a line of the form in thousands of hryvnias.
    pub fn line_presented<F: StatementForm>(&self, column: &str, line: &FormLine<F>) -> Thousands {
        self.check_form(line);
        self.presented(column, line.as_str())
    }

    /// Diagnostics of error severity (they block the approval).
    pub fn errors(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics
            .iter()
            .filter(|d| d.severity() == Severity::Error)
    }

    /// Header warnings that the XML carries as well (the average number of employees on the card
    /// differs from the personnel records).
    pub fn header_warnings(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics
            .iter()
            .filter(|d| d.code() == EMPLOYEES_CARD_DIFFERS)
    }
}

/// A presented value of a form, the single type of the kernel: it is computed only by algorithm R,
/// and an entered or imported comparative uses [`Thousands::as_filed`].
pub use kernel::Thousands;

/// The number of thousands that presented units print as: step 100 → one decimal (`1200.5`), step
/// 1000 → whole thousands. It is a number for a text or a cell of the XML, not a presented value.
pub use kernel::thousands::units_decimal;

/// Thousands of hryvnias as units of the step (`42.5` → 425 for step 100).
pub fn thousands_to_units(value: Thousands, step: u32) -> i64 {
    // not-a-norm: form: the units of the form, «тис. грн» (÷ 1000), are part of the form's
    // structure, not a value set by law
    let units = value.decimal() * Decimal::from(1000) / Decimal::from(step);
    units
        .round_dp_with_strategy(0, rust_decimal::RoundingStrategy::MidpointAwayFromZero)
        .to_string()
        .parse()
        // saturate: whole units of thousands of a statement fit i64
        .unwrap_or(0)
}

/// The organization's set of statements for `year`, from the single provider of the category of a
/// year ([`crate::ports::category_of_year`]: the card's `reportingFramework`, otherwise the
/// simplest set for the category of the year, whether recorded, computed or taken from the card),
/// and otherwise «мале» (a new enterprise is small by default).
pub fn framework_of(ctx: &ReadCtx<'_>, org: &Id, year: i32) -> Result<Framework> {
    let year = Year::new(year).map_err(|e| Error::field("year", e.to_string()))?;
    Ok(
        match crate::ports::category_of_year::framework_of_year(ctx, org, year)? {
            Some(f) => Framework::of(f),
            // «нове підприємство … за замовчуванням мале»
            None => Framework::Small,
        },
    )
}

/// Statements are not compiled by an individual entrepreneur (Закон № 996-XIV, ст. 2).
pub fn ensure_legal_entity(ctx: &ReadCtx<'_>, org: &Id) -> Result<()> {
    let item = ctx.catalog_item_of(Organization::CODE, org)?;
    if OrgKind::of(&item)? == OrgKind::Fop {
        return Err(Error::business(
            "Фізична особа — підприємець не складає фінансову звітність за НП(С)БО (Закон № 996-XIV, ст. 2): для ФОП є книга обліку доходів і декларація платника єдиного податку",
        ));
    }
    Ok(())
}

/// Builds forms of one organization with caches of the ledger queries.
pub struct Builder<'a, 'c> {
    pub ctx: &'a ReadCtx<'c>,
    pub org: Id,
    entries: HashMap<(NaiveDate, NaiveDate), Rc<Vec<StoredGlEntry>>>,
    balances: HashMap<(String, NaiveDate), StatementColumn>,
    incomes: HashMap<(String, NaiveDate, NaiveDate), StatementColumn>,
    runs: HashMap<(String, NaiveDate), Rc<FormRun>>,
}

impl<'a, 'c> Builder<'a, 'c> {
    pub fn new(ctx: &'a ReadCtx<'c>, org: &Id) -> Result<Self> {
        ensure_legal_entity(ctx, org)?;
        Ok(Builder {
            ctx,
            org: *org,
            entries: HashMap::new(),
            balances: HashMap::new(),
            incomes: HashMap::new(),
            runs: HashMap::new(),
        })
    }

    pub fn policy(&self, date: NaiveDate) -> Result<StatementsPolicy> {
        StatementsPolicy::of(&self.ctx.policy(&self.org, date)?)
    }

    pub fn framework(&self, year: i32) -> Result<Framework> {
        framework_of(self.ctx, &self.org, year)
    }

    /// The edition of a form for a period: the explicit one, the policy override, or the one in
    /// force at the end of the period.
    pub fn edition(
        &self,
        form: &str,
        to: NaiveDate,
        explicit: Option<&str>,
    ) -> Result<&'static Edition> {
        let policy = self.policy(to)?;
        let chosen = explicit
            .filter(|s| !s.trim().is_empty())
            .or_else(|| policy.edition_for(form));
        edition::select(form, to, chosen).map_err(|e| Error::field("edition", e))
    }

    pub fn entries(&mut self, from: NaiveDate, to: NaiveDate) -> Result<Rc<Vec<StoredGlEntry>>> {
        if let Some(e) = self.entries.get(&(from, to)) {
            return Ok(e.clone());
        }
        let e = Rc::new(cash_flow::period_entries(self.ctx, &self.org, from, to)?);
        self.entries.insert((from, to), e.clone());
        Ok(e)
    }

    pub fn balance(&mut self, ed: &Edition, date: NaiveDate) -> Result<StatementColumn> {
        let key = (ed.id(), date);
        if let Some(c) = self.balances.get(&key) {
            return Ok(c.clone());
        }
        let c = compute::balance(self.ctx, &self.org, date, ed)?;
        self.balances.insert(key, c.clone());
        Ok(c)
    }

    pub fn income(
        &mut self,
        ed: &Edition,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<StatementColumn> {
        let key = (ed.id(), from, to);
        if let Some(c) = self.incomes.get(&key) {
            return Ok(c.clone());
        }
        let policy = self.policy(to)?;
        let mut c = compute::income(self.ctx, &self.org, from, to, ed, &policy)?;
        self.manual_lines(ed, from, to, &mut c)?;
        self.incomes.insert(key, c.clone());
        Ok(c)
    }

    /// Lines of the edition entered by hand (`manual: true`; line 2310 of form 2-мс, НП(С)БО 25
    /// розд. III п. 2.7) for a period from 1 January: takes the entered amount, recomputes the
    /// formulas and adds a note with the reason. Zero without an entry.
    fn manual_lines(
        &self,
        ed: &Edition,
        from: NaiveDate,
        to: NaiveDate,
        c: &mut StatementColumn,
    ) -> Result<()> {
        let year_start = kernel::dates::first_day_of_year(to);
        if from != year_start || !ed.lines.iter().any(|l| l.fill == LineFill::Manual) {
            return Ok(());
        }
        let entered = store::manual_lines(self.ctx, &self.org, &ed.form, to.year(), to.month())?;
        let mut any = false;
        for m in entered {
            if !ed.line(&m.line).is_some_and(|l| l.fill == LineFill::Manual) {
                continue;
            }
            c.values.insert(m.line.clone(), m.amount);
            c.diagnostics.push(
                Notice::new(
                    N::ManualLine,
                    format!(
                        "Рядок {} введено вручну: {} ({})",
                        m.line,
                        money(m.amount),
                        m.reason
                    ),
                )
                .into(),
            );
            any = true;
        }
        if any {
            compute::apply_formulas(&ed.lines, &mut c.values);
        }
        Ok(())
    }

    /// Form `form` for the period ending `to` (cumulative from 1 January), edition by
    /// [`Builder::edition`].
    pub fn form(
        &mut self,
        form: &str,
        to: NaiveDate,
        explicit_edition: Option<&str>,
    ) -> Result<Rc<FormRun>> {
        let period = StatementPeriod::year_to(to);
        self.form_for(form, period, explicit_edition)
    }

    /// Form `form` for an explicit period (the income statement report accepts any range).
    pub fn form_for(
        &mut self,
        form: &str,
        period: StatementPeriod,
        explicit_edition: Option<&str>,
    ) -> Result<Rc<FormRun>> {
        let ed = self.edition(form, period.to, explicit_edition)?;
        let key = (format!("{}#{}", ed.id(), period.from), period.to);
        if let Some(r) = self.runs.get(&key) {
            return Ok(r.clone());
        }
        let run = Rc::new(self.build(ed, period)?);
        self.runs.insert(key, run.clone());
        Ok(run)
    }

    fn build(&mut self, ed: &'static Edition, period: StatementPeriod) -> Result<FormRun> {
        let mut run = FormRun {
            org: self.org,
            edition: ed,
            period,
            columns: Vec::new(),
            tables: Vec::new(),
            eps: BTreeMap::new(),
            diagnostics: Vec::new(),
            controls: Vec::new(),
        };
        match ed.kind {
            FormKind::Balance => {
                // In the first year when the books do not start on 1 January, the state at the
                // beginning of the year is not in the books. The opening balances on the day before
                // the start stand in for it, marked as such, unless the comparatives replace them.
                let frame = YearFrame::of_date(self.ctx, &self.org, period.to)?;
                let opening_day = frame
                    .pre_start_range()
                    .map(|(_, last)| last)
                    .filter(|d| *d <= period.to);
                // saturate: when the frame has no opening day for the period, the column begins
                // with the period
                let begin = opening_day.unwrap_or_else(|| period.begin_date());
                let b = self.balance(ed, begin)?;
                let e = self.balance(ed, period.to)?;
                let mut col = self.column(
                    ed.step,
                    "begin",
                    "На початок звітного року",
                    begin,
                    begin,
                    b,
                );
                if opening_day.is_some() {
                    col.source = ColumnSource::Opening;
                }
                run.columns.push(col);
                run.columns.push(self.column(
                    ed.step,
                    "end",
                    "На кінець звітного періоду",
                    period.from,
                    period.to,
                    e,
                ));
                self.unclosed_result_warning(&mut run)?;
                cash_credit_warning(&mut run);
                self.employees_warning(&mut run)?;
            }
            FormKind::Income => {
                let prev = period.previous();
                let c = self.income(ed, period.from, period.to)?;
                let p = self.income(ed, prev.from, prev.to)?;
                run.columns.push(self.column(
                    ed.step,
                    "current",
                    "За звітний період",
                    period.from,
                    period.to,
                    c,
                ));
                run.columns.push(self.column(
                    ed.step,
                    "previous",
                    "За аналогічний період попереднього року",
                    prev.from,
                    prev.to,
                    p,
                ));
                if ed.lines.iter().any(|l| l.section == "eps") {
                    self.earnings_per_share(&mut run)?;
                }
            }
            FormKind::CashFlow | FormKind::CashFlowIndirect => {
                for (key, label, p) in [
                    ("current", "За звітний період", period),
                    (
                        "previous",
                        "За аналогічний період попереднього року",
                        period.previous(),
                    ),
                ] {
                    let col = self.cash_flow(ed, p)?;
                    run.columns
                        .push(self.column(ed.step, key, label, p.from, p.to, col));
                }
            }
            FormKind::Equity => {
                let ed1 = self.edition("1", period.to, None)?;
                let f1 = self.form("1", period.to, Some(&ed1.edition))?;
                let f2 = self.form("2", period.to, None)?;
                let entries = self.entries(period.from, period.to)?;
                let begin = f1
                    .column("begin")
                    .map(|c| c.exact.clone())
                    // saturate: without a column «на початок» (a form of one column) there are no
                    // values
                    .unwrap_or_default();
                let end = f1
                    .column("end")
                    .map(|c| c.exact.clone())
                    // saturate: without a column «на кінець» there are no values
                    .unwrap_or_default();
                let (values, diags) = equity::equity(
                    self.ctx,
                    &EquityInputs {
                        entries: &entries,
                        begin: &begin,
                        end: &end,
                        net_result: f2.line("current", &is::NET_RESULT),
                        adjust: &self.pre_start_equity(&f1, period)?,
                    },
                    ed,
                )?;
                run.diagnostics.extend(diags);
                let def = ed
                    .table("4")
                    .ok_or_else(|| Error::internal(format!("{}: немає таблиці 4", ed.display())))?;
                // 4000 and 4300 are the presented lines of form 1 (X5, X6); 4095 follows 4000
                let mut preset: BTreeMap<(String, String), i64> = BTreeMap::new();
                // Column 3 = 1400 + 1401 (404 stays in column 3).
                for (col, lines) in COLUMN_LINES {
                    let b: i64 = lines.iter().map(|l| f1.units("begin", l)).sum();
                    let e: i64 = lines.iter().map(|l| f1.units("end", l)).sum();
                    preset.insert((eq::BEGIN.to_string(), (*col).into()), b);
                    preset.insert((eq::END.to_string(), (*col).into()), e);
                    // Corrections of the beginning: each line gets its own R(exact).
                    let corrections: BTreeMap<String, Amount> = ["4005", "4010", "4090"]
                        .iter()
                        .map(|r| ((*r).to_string(), values.get(r, col)))
                        .collect();
                    let corr: i64 = round::round(&corrections, &RoundSpec::default(), ed.step)
                        .units()
                        .values()
                        .sum();
                    preset.insert(("4095".into(), (*col).into()), b + corr);
                }
                let (presented, residuals) = round_table(def, &values, ed.step, &preset);
                self.residual_diagnostics(&mut run, residuals);
                run.tables.push(RunTable {
                    code: "4".into(),
                    exact: values,
                    presented,
                });
            }
            FormKind::Notes => {
                let ed1 = self.edition("1", period.to, None)?;
                let end = self.balance(ed1, period.to)?;
                // The «на початок року» of form 5 is column 3 of form 1 (X8), that is, the day of
                // the opening balances when form 1 takes them for the beginning.
                let f1 = self.form("1", period.to, Some(&ed1.edition))?;
                let begin = match f1.column("begin") {
                    Some(c) if c.source == ColumnSource::Opening => c.to,
                    _ => period.begin_date(),
                };
                let entries = self.entries(period.from, period.to)?;
                let (tables, diags) = notes::notes(
                    self.ctx,
                    &self.org,
                    &NotesInputs {
                        entries: &entries,
                        period: (period.from, period.to),
                        end: &end,
                        balance: ed1,
                        begin,
                    },
                    ed,
                )?;
                run.diagnostics.extend(diags);
                // When the exact values agree, the cells that are lines of forms 1 and 2 take their
                // presented values (наказ № 476, [`notes::LINKS`]); otherwise X8 / X9 report the
                // difference in the books.
                let f2 = self.form("2", period.to, None)?;
                for def in &ed.tables {
                    // saturate: a table of form 5 with no values in the run is an empty table
                    let values = tables.get(&def.code).cloned().unwrap_or_default();
                    let mut preset: BTreeMap<(String, String), i64> = BTreeMap::new();
                    for l in notes::LINKS.iter().filter(|l| l.table == def.code) {
                        let other = if l.form == "1" { &f1 } else { &f2 };
                        let exact: Amount = l.lines.iter().map(|x| other.exact(l.column, x)).sum();
                        if exact == values.get(l.row, l.col) {
                            let units = l.lines.iter().map(|x| other.units(l.column, x)).sum();
                            preset.insert((l.row.to_string(), l.col.to_string()), units);
                        }
                    }
                    let (presented, residuals) = round_table(def, &values, ed.step, &preset);
                    self.residual_diagnostics(&mut run, residuals);
                    run.tables.push(RunTable {
                        code: def.code.clone(),
                        exact: values,
                        presented,
                    });
                }
            }
        }
        if !run.columns.is_empty() {
            self.comparatives(&mut run)?;
            year_start_from_opening(&mut run);
            self.round_columns(&mut run)?;
            self.adjust(&mut run)?;
            self.controls(&mut run);
        }
        for c in &run.columns {
            for d in &c.exact.diagnostics {
                let mut d = d.clone();
                d.message = format!(
                    "{} ({}): {}",
                    ed.display(),
                    c.label.to_lowercase(),
                    d.message
                );
                run.diagnostics.push(d);
            }
        }
        Ok(run)
    }

    /// Puts the changes of equity of the months before the start of the books on form № 4 of the
    /// year: the rows of «Обороти до початку обліку» go to their lines. When the beginning of the
    /// year is the opening balances ([`ColumnSource::Opening`]), which already hold the result and
    /// the changes of those months, line 4090 takes them back, so line 4095 is the state at 1
    /// January and line 4100 is the result of the whole year (= 2350, X3) (**(unverified)**).
    fn pre_start_equity(
        &self,
        f1: &FormRun,
        period: StatementPeriod,
    ) -> Result<Vec<(String, String, Amount)>> {
        let frame = YearFrame::of_date(self.ctx, &self.org, period.to)?;
        let Some((first, last)) = frame.pre_start_range() else {
            return Ok(Vec::new());
        };
        if period.from != first || period.to < last {
            return Ok(Vec::new());
        }
        let pre = frame.pre_start(self.ctx)?;
        let mut out: Vec<(String, String, Amount)> = pre
            .equity
            .iter()
            .map(|e| (e.line.clone(), e.column.clone(), e.amount))
            .collect();
        let from_opening = f1
            .column("begin")
            .is_some_and(|c| c.source == ColumnSource::Opening);
        if from_opening {
            let back: Vec<(String, String, Amount)> = out
                .iter()
                .map(|(_, col, v)| ("4090".to_string(), col.clone(), -*v))
                .collect();
            out.extend(back);
            if pre.has(&PreStartPart::Turnovers) {
                let result = pre_start_result(&pre);
                out.push(("4090".into(), "7".into(), -result));
            }
        }
        Ok(out)
    }

    fn column(
        &self,
        step: u32,
        key: &'static str,
        label: &'static str,
        from: NaiveDate,
        to: NaiveDate,
        exact: StatementColumn,
    ) -> RunColumn {
        RunColumn {
            key,
            label,
            from,
            to,
            exact,
            preset: BTreeMap::new(),
            presented: Rounded::empty(step),
            source: ColumnSource::Ledger,
        }
    }

    /// Form 3 (direct) or 3-н (indirect) for one period.
    fn cash_flow(&mut self, ed: &'static Edition, p: StatementPeriod) -> Result<StatementColumn> {
        let ed1 = self.edition("1", p.to, None)?;
        let before = p
            .from
            .pred_opt()
            .ok_or_else(|| Error::internal(format!("немає дня перед {}", p.from)))?;
        let cash_begin = self.balance(ed1, before)?.line(&bs::CASH);
        let cash_end = self.balance(ed1, p.to)?.line(&bs::CASH);
        let entries = self.entries(p.from, p.to)?;
        let ed3 = edition::select("3", p.to, None).map_err(Error::business)?;
        // Cash flows before the start of the books go to the lines of the direct method. The
        // indirect method takes its section I from the changes of the balances, which the months
        // before the start do not have (form № 3-н of such a year warns, `mid_year`).
        let pre = if ed.kind == FormKind::CashFlow {
            compute::pre_start_covering(
                self.ctx,
                &self.org,
                p.from,
                p.to,
                &PreStartPart::CashFlows,
            )?
        } else {
            None
        };
        let direct = cash_flow::direct(
            self.ctx,
            &self.org,
            &entries,
            (p.from, p.to),
            (cash_begin, cash_end),
            ed3,
            pre.as_ref(),
        )?;
        if ed.kind == FormKind::CashFlow {
            return Ok(direct);
        }
        let ed2 = self.edition("2", p.to, None)?;
        let f2 = self.income(ed2, p.from, p.to)?;
        let policy = self.policy(p.to)?;
        let mut col = cash_flow::indirect(
            self.ctx,
            &self.org,
            &IndirectInputs {
                entries: &entries,
                period: (p.from, p.to),
                balance: ed1,
                result_before_tax: f2.line(&is::RESULT_BEFORE_TAX),
                finance_costs: f2.line(&is::FINANCE_COSTS),
                direct: &direct,
                policy: &policy,
                cash_end,
            },
            ed,
        )?;
        // The diagnostics of the direct method concern the same entries.
        col.diagnostics.extend(
            direct.diagnostics.into_iter().filter(|d| {
                d.code() != engine::notice::NoticeCatalog::code(N::CashFlowItemInferred)
            }),
        );
        Ok(col)
    }

    /// Section IV of form 2 from the share events of the organization (П(С)БО 24).
    fn earnings_per_share(&mut self, run: &mut FormRun) -> Result<()> {
        let events: Vec<eps::ShareEvent> = store::share_events(self.ctx, &self.org)?
            .into_iter()
            .map(|e| e.event)
            .collect();
        if events.is_empty() {
            return Ok(());
        }
        let restate_to = self.eps_restate_to(run)?;
        for c in run.columns.clone() {
            let settings = store::share_settings(self.ctx, &self.org, c.to.year())?;
            // Dividends on ordinary shares declared in the period: Дт 44 Кт 671.
            let entries = self.entries(c.from, c.to)?;
            let dividends: Vec<(NaiveDate, Amount)> = entries
                .iter()
                .filter(|e| {
                    e.entry
                        .dr
                        .starts_with(engine::acc::RETAINED_EARNINGS.code())
                        && e.entry
                            .cr
                            .starts_with(engine::acc::DIVIDENDS_PAYABLE.code())
                })
                .map(|e| (e.moment.date, e.entry.amount))
                .collect();
            if let Some(v) = eps::compute(&eps::EpsInputs {
                events: &events,
                from: c.from,
                to: c.to,
                restate_to,
                net_result: c.exact.line(&is::NET_RESULT),
                dividends: &dividends,
                potential: eps::Shares::of(settings.potential),
                preferred: settings.preferred,
            }) {
                run.eps.insert(c.key.to_string(), v);
            }
        }
        Ok(())
    }

    /// The latest date of the share splits and consolidations that restate section IV of form 2.
    /// П(С)БО 24 п. 15: «Якщо зазначені в цьому пункті операції відбулися після дати балансу, то
    /// чистий прибуток (збиток) на одну просту акцію та скоригований чистий прибуток (збиток) на
    /// одну просту акцію визначаються з урахуванням зміни кількості простих і потенційних простих
    /// акцій в обігу після дати балансу». Events after the balance date count up to the approval of
    /// the statements (after that they do not change); statements not yet approved count them up to
    /// the date of forming, with a warning.
    fn eps_restate_to(&self, run: &mut FormRun) -> Result<NaiveDate> {
        let to = run.period.to;
        if let Some(snap) = store::current_run(self.ctx, &self.org, tax_period_of(to))? {
            let approved = snap
                .data
                .get("approvedOn")
                .and_then(Value::as_str)
                .or_else(|| snap.created_at.get(..10))
                .map(|s| {
                    NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|e| {
                        Error::internal(format!("дата затвердження знімка «{s}»: {e}"))
                    })
                })
                .transpose()?;
            if let Some(d) = approved {
                return Ok(d.max(to));
            }
        }
        let today = self.ctx.today();
        if today > to {
            run.diagnostics.push(
                Notice::new(
                    N::EpsEventsUntilApproval,
                    format!(
                        "Звітність за період до {} ще не затверджено: прибуток на акцію (рядки 2600–2615) враховує дроблення й консолідацію акцій до {}; події після цієї дати до затвердження звітності його змінять (НП(С)БО 24 п. 15)",
                        kernel::format_date_ua(to),
                        kernel::format_date_ua(today)
                    ),
                )
                .into(),
            );
        }
        Ok(today.max(to))
    }

    /// The header of the annual balance sheet shows «Середня кількість працівників» from the
    /// organization card: adds a warning when the personnel records give another number for the
    /// year (the header itself is not changed).
    fn employees_warning(&self, run: &mut FormRun) -> Result<()> {
        let to = run.period.to;
        if to.month() != 12 || to.day() != 31 {
            return Ok(());
        }
        let year = Year::new(to.year()).map_err(|e| Error::field("year", e.to_string()))?;
        if let Some(text) =
            crate::queries::category::card_employees_warning(self.ctx, &self.org, year)?
        {
            run.diagnostics
                .push(Notice::new(N::EmployeesCardDiffers, text).into());
        }
        Ok(())
    }

    /// Warns that the year is not closed, so line 1420 includes the open accounts of classes 7–9.
    fn unclosed_result_warning(&self, run: &mut FormRun) -> Result<()> {
        let to = run.period.to;
        if to.month() != 12 || to.day() != 31 {
            return Ok(());
        }
        let open: Amount = self
            .ctx
            .account_balance(
                &self.org,
                &AccountQuery::new(""),
                MomentBound::end_of_day(to),
            )?
            .iter()
            .filter(|r| matches!(r.account.chars().next(), Some('7' | '8' | '9')))
            .map(|r| r.cr - r.dr)
            .sum();
        if !open.is_zero() {
            run.diagnostics.push(
                Notice::new(
                    N::YearNotClosed,
                    format!(
                        "Рік не закрито: рядок 1420 на {} включає незакритий результат рахунків класів 7–9 ({})",
                        kernel::format_date_ua(to),
                        money(open)
                    ),
                )
                .into(),
            );
        }
        Ok(())
    }

    /// Comparative columns from the comparatives entered or imported (priority), or
    /// the presented values of the approved statements of the previous year.
    fn comparatives(&mut self, run: &mut FormRun) -> Result<()> {
        let ed = run.edition;
        let year = run.period.year();
        let month = run.period.month();
        let all = store::comparatives(self.ctx, &self.org, Some(&ed.form), year)?;
        for c in run.columns.iter_mut() {
            let (col_key, cmp_month) = match c.key {
                "begin" => ("begin", 0),
                "previous" => ("previous", month),
                _ => continue,
            };
            let lines: Vec<&store::Comparative> = all
                .iter()
                .filter(|x| x.column == col_key && x.month == cmp_month)
                .collect();
            if lines.is_empty() {
                continue;
            }
            let ledger_has_data = c.exact.values.values().any(|v| !v.is_zero());
            let mut exact = StatementColumn::default();
            let mut preset = BTreeMap::new();
            for x in &lines {
                let v = x
                    .exact
                    .or_else(|| {
                        x.presented
                            .map(|p| p.hryvnias().round(kernel::Rounding::Kopeck))
                    })
                    // saturate: a stored comparative has the exact or the presented value
                    // (`comparatives_set` refuses a line with neither)
                    .unwrap_or_default();
                exact.values.insert(x.line.clone(), v);
                if let Some(p) = x.presented {
                    preset.insert(x.line.clone(), thousands_to_units(p, ed.step));
                }
            }
            for l in ed.value_lines() {
                exact.values.entry(l.code.clone()).or_default();
            }
            compute::apply_formulas(&ed.lines, &mut exact.values);
            let edition_of = lines[0].edition.clone();
            if edition_of != ed.edition {
                run.diagnostics.push(
                    Notice::new(
                        N::ComparativesSplitRequired,
                        format!(
                            "Порівняльні показники форми № {} введено за виданням {edition_of}, а звітність складається за виданням {}: розкладіть рядки за новим виданням (1410 → 1405 + 1410, 1595 → 1500 + 1520 + 1525, 2180 → 2130 + 2180)",
                            ed.form, ed.edition
                        ),
                    )
                    .into(),
                );
            }
            if ledger_has_data {
                let diff: Vec<String> = lines
                    .iter()
                    .filter_map(|x| {
                        let g = c.exact.value(&x.line);
                        let m = exact.value(&x.line);
                        (x.exact.is_some() && g != m)
                            .then(|| format!("{} ({} ≠ {})", x.line, money(m), money(g)))
                    })
                    .take(5)
                    .collect();
                if !diff.is_empty() {
                    run.diagnostics.push(
                        Notice::new(
                            N::ComparativesDifferFromLedger,
                            format!(
                                "{}: введені порівняльні показники відрізняються від даних обліку: {}. Пріоритет мають введені показники",
                                c.label,
                                diff.join("; ")
                            ),
                        )
                        .into(),
                    );
                }
            }
            c.exact = exact;
            c.preset = preset;
            c.source = if lines
                .iter()
                .all(|x| x.source == store::ComparativeSource::Import)
            {
                ColumnSource::Import
            } else {
                ColumnSource::Manual
            };
        }
        // The presented values of the approved statements of the previous year (same edition).
        if let Some(col) = run
            .columns
            .iter_mut()
            .find(|c| matches!(c.key, "begin" | "previous") && c.source == ColumnSource::Ledger)
        {
            // The year before, or the same period of that year.
            let before = match col.key {
                // saturate: a year before the first one the program keeps has no snapshot to
                // compare with
                "begin" => Year::new(year - 1).ok().map(TaxPeriod::year),
                _ => Period::new(year - 1, month)
                    // saturate: a month before the first one the program keeps has no snapshot to
                    // compare with
                    .ok()
                    .and_then(|end| TaxPeriod::ending(tax_period_of(run.period.to).kind(), end)),
            };
            if let Some(before) = before
                && let Some(snap) = store::current_run(self.ctx, &self.org, before)?
                && let Some((snap_edition, presented)) = store::snapshot_presented(&snap, &ed.form)
            {
                let source_col = if col.key == "begin" { "end" } else { "current" };
                if let Some(values) = presented.get(source_col) {
                    if snap_edition == ed.edition {
                        col.preset = values.clone();
                        col.source = ColumnSource::Snapshot;
                    } else {
                        // A new edition: recomputed from the ledger, the snapshot controls the
                        // totals.
                        let mut ok = true;
                        // The totals of the ledger column as algorithm R presents them.
                        let now = round::round(&col.exact.values, &round_spec(ed), ed.step);
                        for line in ["1300", "1900", "2350"] {
                            if let Some(v) = values.get(line) {
                                let snap_th = Rounded::filed(
                                    BTreeMap::from([(line.to_string(), *v)]),
                                    snap_step(&snap_edition, &ed.form),
                                )
                                .presented(line);
                                ok &= snap_th.within_one(now.presented(line));
                            }
                        }
                        if !ok {
                            run.diagnostics.push(
                                Notice::new(
                                    N::ComparativesChanged,
                                    "Підсумки порівняльної колонки, перераховані за новим виданням форми, відрізняються від затвердженої звітності попереднього року: перевірте виправлення помилок (НП(С)БО 6)",
                                )
                                .into(),
                            );
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn round_columns(&mut self, run: &mut FormRun) -> Result<()> {
        let ed = run.edition;
        let spec = round_spec(ed);
        let mut residuals = Vec::new();
        let mut moved = Vec::new();
        for c in run.columns.iter_mut() {
            let exact: BTreeMap<String, Amount> = c
                .exact
                .values
                .iter()
                .filter(|(k, _)| ed.line(k).is_some_and(|l| l.section != "eps"))
                .map(|(k, v)| (k.clone(), *v))
                .collect();
            let fixed = std::mem::take(&mut c.preset);
            if c.source == ColumnSource::Snapshot {
                // The snapshot of the previous year keeps its presented values; a line that
                // appeared since is rounded from the ledger.
                let mut s = spec.clone();
                s.preset = fixed
                    .iter()
                    .filter(|(k, _)| exact.contains_key(*k))
                    .map(|(k, v)| (k.clone(), *v))
                    .collect();
                let rounded = round::round(&exact, &s, ed.step);
                // differences against the ledger
                let fresh = round::round(&exact, &spec, ed.step);
                let changed: Vec<String> = fixed
                    .iter()
                    .filter(|(l, v)| fresh.units().get(*l).is_some_and(|f| f != *v))
                    .map(|(l, _)| l.clone())
                    .take(5)
                    .collect();
                if !changed.is_empty() {
                    run.diagnostics.push(
                        Notice::new(
                            N::ComparativeChangedAfterFiling,
                            format!(
                                "Показники попереднього року змінено після затвердження звітності: рядки {}. Перевірте виправлення помилок (НП(С)БО 6)",
                                changed.join(", ")
                            ),
                        )
                        .into(),
                    );
                }
                c.presented = rounded;
                continue;
            }
            let mut s = spec.clone();
            s.preset = fixed;
            let rounded = round::round(&exact, &s, ed.step);
            moved.extend(
                rounded
                    .moved()
                    .iter()
                    .map(|m| (c.label.to_string(), m.clone())),
            );
            residuals.extend(rounded.residuals().iter().cloned());
            c.presented = rounded;
        }
        self.residual_diagnostics(run, residuals);
        moved_diagnostics(run, moved);
        Ok(())
    }

    fn residual_diagnostics(&self, run: &mut FormRun, residuals: Vec<round::Residual>) {
        for r in residuals {
            run.diagnostics.push(
                Notice::new(
                    N::RoundingResidual,
                    format!(
                        "{}: різницю округлення рядка {} ({} од.) не вдалося розподілити між його складовими",
                        run.edition.display(),
                        r.line,
                        r.missing
                    ),
                )
                .into(),
            );
        }
    }

    /// Manual ±1 corrections of the rounding.
    fn adjust(&mut self, run: &mut FormRun) -> Result<()> {
        let ed = run.edition;
        let adj = store::adjustments(
            self.ctx,
            &self.org,
            &ed.form,
            run.period.year(),
            run.period.month(),
        )?;
        for a in adj {
            if let Some(c) = run.columns.iter_mut().find(|c| c.key == a.column) {
                c.presented.adjust(&a.line, a.delta > 0);
                run.diagnostics.push(
                    Notice::new(
                        N::RoundingAdjusted,
                        format!(
                            "Округлення рядка {} ({}) скориговано на {} вручну: {}",
                            a.line,
                            c.label.to_lowercase(),
                            if a.delta > 0 { "+1" } else { "−1" },
                            a.reason
                        ),
                    )
                    .into(),
                );
            }
        }
        Ok(())
    }

    /// Checks the control relations of the edition on the exact and the presented values.
    fn controls(&mut self, run: &mut FormRun) {
        let ed = run.edition;
        let mut results = Vec::new();
        let mut diags = Vec::new();
        for def in &ed.controls {
            let Ok((left, op, right)) = parse_control(&def.expr) else {
                continue;
            };
            for c in &run.columns {
                // Comparatives entered by hand are checked on the values that were entered.
                let sum_exact = |terms: &[(i64, String)]| -> Amount {
                    terms
                        .iter()
                        .map(|(k, l)| {
                            if *k < 0 {
                                -c.exact.value(l)
                            } else {
                                c.exact.value(l)
                            }
                        })
                        .sum()
                };
                let sum_units = |terms: &[(i64, String)]| -> i64 {
                    terms.iter().map(|(k, l)| k * c.units(l)).sum()
                };
                let cmp_a = |a: Amount, b: Amount| match op {
                    Op::Eq => a == b,
                    Op::Ge => a >= b,
                    Op::Le => a <= b,
                };
                let cmp_u = |a: i64, b: i64| match op {
                    Op::Eq => a == b,
                    Op::Ge => a >= b,
                    Op::Le => a <= b,
                };
                let (le, re) = (sum_exact(&left), sum_exact(&right));
                let exact_ok = cmp_a(le, re);
                let presented_ok = cmp_u(sum_units(&left), sum_units(&right));
                if !exact_ok || !presented_ok {
                    let sign = match op {
                        Op::Eq => "≠",
                        Op::Ge => "<",
                        Op::Le => ">",
                    };
                    // The relation is broken only after the rounding: the accountant sees the
                    // presented values (НП(С)БО 1, п. 3 розд. I — тис. грн), not the exact ones,
                    // which are equal.
                    let values = if exact_ok {
                        format!(
                            "{} {sign} {} {} (порушено лише на поданих значеннях після округлення; точні суми {} і {})",
                            presented_sum_text(sum_units(&left), ed.step),
                            presented_sum_text(sum_units(&right), ed.step),
                            if ed.step == 100 {
                                "тис. грн з одним десятковим знаком"
                            } else {
                                "тис. грн"
                            },
                            money(le),
                            money(re),
                        )
                    } else {
                        format!("{} {sign} {}", money(le), money(re))
                    };
                    let text = format!(
                        "Контроль {} ({}, {}): {} — не виконується: {values}",
                        def.id,
                        ed.display(),
                        c.label.to_lowercase(),
                        def.label,
                    );
                    let code = match def.severity {
                        ControlSeverity::Error
                            if matches!(c.source, ColumnSource::Ledger | ColumnSource::Opening) =>
                        {
                            N::ControlFailed
                        }
                        // An error in a column that does not come from the ledger (entered,
                        // imported, a snapshot) does not block and is only a warning; the same
                        // applies to a control that only warns or informs (the editions have none,
                        // every control is an error).
                        ControlSeverity::Error
                        | ControlSeverity::Warning
                        | ControlSeverity::Info => N::ControlFailedEntered,
                    };
                    diags.push(Notice::new(code, text).into());
                }
                results.push(ControlResult {
                    id: def.id.clone(),
                    severity: def.severity,
                    label: def.label.clone(),
                    column: c.key.to_string(),
                    exact_ok,
                    presented_ok,
                    left: le,
                    right: re,
                });
            }
        }
        // Asset lines that came out negative (38 more than the receivables …)
        for c in &run.columns {
            if c.source != ColumnSource::Ledger || ed.kind != FormKind::Balance {
                continue;
            }
            for l in ed.value_lines() {
                if l.section == "assets"
                    && l.kind == LineKind::Accounts
                    && !l.any_sign
                    && l.fill != LineFill::Hidden
                    && c.exact.value(&l.code).is_negative()
                {
                    let n = Notice::new(
                        N::NegativeLine,
                        format!(
                            "{} ({}): рядок {} «{}» від'ємний: {}",
                            ed.display(),
                            c.label.to_lowercase(),
                            l.code,
                            l.label,
                            money(c.exact.value(&l.code))
                        ),
                    );
                    diags.push(
                        if l.code == "1125" {
                            n.cause("Резерв сумнівних боргів (38) більший за дебіторську заборгованість покупців")
                        } else {
                            n
                        }
                        .into(),
                    );
                }
            }
        }
        run.controls = results;
        run.diagnostics.extend(diags);
    }
}

#[cfg(test)]
mod tests;
