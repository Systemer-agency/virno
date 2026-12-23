//! Helpers shared by the reports of the statements: the parameters (`org`, `form`, `edition`,
//! `view`), the rows of a line form with the drill-down to the accounts and the GL reports, the
//! diagnostics rows, the placement in «Звітність» and the parameters of the annual forms 3–5.

use chrono::{Datelike, NaiveDate};
use engine::kinds::Organization;
use engine::prelude::*;
use engine::report::{ColumnKey, params_object};
use engine::sections::Visibility;
use engine::typed::{FieldEnum, FieldId, FieldSet, Kind, Ref, ReportParams};
use serde::Serialize;

use crate::model::edition::{self, ColumnDef, Edition, FormKind, Framework, LineKind};
use crate::queries::compute::{StatementColumn, needs_split};
use crate::queries::run::{FormRun, StatementPeriod};
use crate::queries::view::{self, view_lines};

/// «Код рядка»: the code of a line (or an account under it).
pub(crate) const LINE: ColumnKey<String> = ColumnKey::flow("line");
/// «Стаття»: the label of a line, a section, a diagnostic.
pub(crate) const LABEL: ColumnKey<String> = ColumnKey::flow("label");

pub(crate) fn organization_name(ctx: &ReadCtx<'_>, org: &Id) -> Result<String> {
    Ok(ctx.catalog_item_of(Organization::CODE, org)?.name)
}

// ---------------------------------------------------------------------------------------------
// The parameters shared by the reports

/// View of the values of a report: «Режим перегляду».
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    #[value(code = "EXACT", label = "Точні значення (грн, коп.) з розшифровкою")]
    Exact,
    #[value(code = "PRESENTED", label = "Подані значення (тис. грн)")]
    Presented,
}

/// The hint of «Видання форми».
pub(crate) const EDITION_HINT: &str =
    "Порожньо — видання, чинне на кінець періоду; наприклад 2027.1";

/// «Видання форми» of the line forms: an edition code (`2027.1`); if empty, the edition in force at
/// the end of the period.
#[derive(ReportParams, Debug, Clone, Default, PartialEq)]
pub struct EditionParam {
    #[field(label = "Видання форми", hint = EDITION_HINT)]
    pub edition: Option<String>,
}

impl EditionParam {
    /// The requested edition; a blank value gives `None`.
    pub fn edition(&self) -> Option<String> {
        self.edition.clone().filter(|s| !s.trim().is_empty())
    }
}

/// «Режим перегляду», the last parameter of every report of the statements. It is a text with the
/// options of [`ViewMode`], so an unknown code gets the message of the report.
#[derive(ReportParams, Debug, Clone, Default, PartialEq)]
pub struct ViewParam {
    #[field(
        label = "Режим перегляду",
        ctor = enumeration(ViewMode::OPTIONS),
        default_value(json!(ViewMode::Exact.code()))
    )]
    pub view: Option<String>,
}

impl ViewParam {
    /// The view mode; a blank value means [`ViewMode::Exact`].
    pub fn mode(&self) -> Result<ViewMode> {
        match self.view.as_deref() {
            None => Ok(ViewMode::Exact),
            Some(code) => ViewMode::parse(code).ok_or_else(|| {
                Error::field(
                    Self::F.view.name(),
                    format!(
                        "Невідомий режим перегляду «{code}»: оберіть EXACT (грн, коп.) або PRESENTED (тис. грн)"
                    ),
                )
            }),
        }
    }
}

/// The value of a typed parameter structure as the parameters of a report (a drill-down, a
/// link of a finding): the keys the structure writes, in its order.
pub(crate) fn params_value<P: FieldSet>(p: &P) -> Value {
    let mut row = Row::new();
    p.write(&mut row);
    Value::Object(row)
}

/// Drill-down from an account contribution: accounts whose balance is split by subconto (debtors
/// and creditors) open the trial balance by subconto, and the others open the account card.
pub(crate) fn account_drill(
    chart: &Chart,
    ed: &Edition,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
    account: &str,
) -> Result<Drill> {
    let typed = engine::typed::Account::parse(account, chart)?;
    Ok(match chart.get(account) {
        Some(a)
            if !a.subconto.is_empty()
                && (a.kind == AccountKind::ActivePassive
                    || needs_split(ed, chart, account).is_some()) =>
        {
            // «Деталізація 1–3» of the ОСВ: every subconto of the account in its order.
            super::drill::trial_balance(org, from, to, &typed, &a.subconto)
        }
        _ => super::drill::account_card(org, from, to, &typed),
    })
}

pub(crate) fn account_label(chart: &Chart, account: &str) -> String {
    match chart.get(account) {
        Some(a) => format!("{account} {}", a.name),
        None => account.to_string(),
    }
}

/// The form of the kind requested by the parameter `field` (`text`) or, if it is blank, chosen by
/// the reporting framework.
pub(crate) fn form_param(
    ctx: &ReadCtx<'_>,
    field: FieldId<String, impl Sized>,
    text: Option<&str>,
    org: &Id,
    year: i32,
    kind: FormKind,
) -> Result<&'static str> {
    if let Some(text) = text.filter(|t| !t.trim().is_empty()) {
        let code = edition::form_code(text).ok_or_else(|| {
            Error::field(
                field.name(),
                format!("Невідома форма фінансової звітності «{text}»"),
            )
        })?;
        let ok = edition::all()
            .iter()
            .any(|e| e.form == code && e.kind == kind);
        if !ok {
            return Err(Error::field(
                field.name(),
                format!("Форма № {code} не належить до цього звіту"),
            ));
        }
        return Ok(code);
    }
    let framework = crate::queries::run::framework_of(ctx, org, year)?;
    Ok(match kind {
        FormKind::Balance => framework.balance_form(),
        FormKind::Income => framework.income_form(),
        FormKind::CashFlow | FormKind::CashFlowIndirect => {
            let policy = crate::model::policy::StatementsPolicy::of(
                &ctx.policy(
                    org,
                    kernel::Year::new(year)
                        .map_err(|e| Error::field("year", e.to_string()))?
                        .last_day(),
                )?,
            )?;
            match policy.cash_flow_method {
                crate::model::policy::CashFlowMethod::Direct => "3",
                crate::model::policy::CashFlowMethod::Indirect => "3-н",
            }
        }
        FormKind::Equity => "4",
        FormKind::Notes => "5",
    })
}

/// A presented value as a report cell: `qty` (one decimal) for step 100, `int` for step 1000.
pub(crate) fn presented_cell(row: ReportRow, key: &str, units: i64, step: u32) -> ReportRow {
    if units == 0 {
        return row;
    }
    presented_state_cell(row, key, units, step)
}

/// [`presented_cell`] of a state column ([`is_balance_column`]): a zero is kept.
fn presented_state_cell(row: ReportRow, key: &str, units: i64, step: u32) -> ReportRow {
    let v = view::thousands(units, step);
    if step == 100 {
        row.cell(key, v.to_string())
    } else {
        row.cell(key, units * i64::from(step / 1000))
    }
}

/// Whether a column holds a balance at the start or the end of the year («Залишок на початок року
/// …», «Залишок на кінець року …» of form 5, the captions of the form). Such a column is a state,
/// so zero is shown on the screen too («Подання сум у звітах»); the printed form keeps the empty
/// cells of the form.
fn is_balance_column(c: &ColumnDef) -> bool {
    c.label.starts_with("Залишок на")
}

pub(crate) fn value_type(mode: ViewMode, step: u32) -> &'static str {
    match (mode, step) {
        (ViewMode::Exact, _) => "amount",
        (ViewMode::Presented, 100) => "qty",
        (ViewMode::Presented, _) => "int",
    }
}

/// Rows of a line form: line rows with the account children (exact view) and drill-down.
pub(crate) fn line_rows(
    ctx: &ReadCtx<'_>,
    run: &FormRun,
    mode: ViewMode,
    drill: &dyn Fn(&str, &str, NaiveDate, NaiveDate) -> Result<Drill>,
) -> Result<Vec<ReportRow>> {
    let chart = ctx.chart()?;
    let ed = run.edition;
    let mut rows = Vec::new();
    for v in view_lines(run) {
        let l = v.def;
        if l.kind == LineKind::Header {
            rows.push(
                ReportRow::new(0)
                    .style(RowStyle::Group)
                    .put(&LABEL, &l.label),
            );
            continue;
        }
        let computed = matches!(l.kind, LineKind::Formula | LineKind::Result);
        // Totals at level 0, the lines of accounts one level below them (as in the form).
        let level = u32::from(l.level) + u32::from(!computed);
        let mut row = ReportRow::new(level)
            .style(if computed {
                RowStyle::Total
            } else {
                RowStyle::Normal
            })
            .put(&LINE, &v.code)
            .put(&LABEL, &v.label);
        if l.section == "eps" {
            for (col, e) in &run.eps {
                row = row.cell(col, e.value_of(&v.code).to_string());
            }
            rows.push(row);
            continue;
        }
        for c in &run.columns {
            row = match mode {
                ViewMode::Exact => row.amount(c.key, v.exact(run, c.key)),
                ViewMode::Presented => presented_cell(row, c.key, v.units(run, c.key), ed.step),
            };
        }
        if mode == ViewMode::Exact && !computed && !v.loss {
            let mut accounts: Vec<String> = Vec::new();
            for c in &run.columns {
                for x in c.exact.accounts_of(&l.code) {
                    if !accounts.contains(&x.account) {
                        accounts.push(x.account.clone());
                    }
                }
            }
            accounts.sort();
            for a in accounts {
                let amount_of = |col: &StatementColumn| {
                    col.contributions
                        .get(&l.code)
                        .and_then(|v| v.iter().find(|c| c.account == a))
                        .map(|c| c.amount)
                        // saturate: an account with no contribution to the line is zero
                        .unwrap_or(Amount::ZERO)
                };
                let mut child = ReportRow::new(level + 1)
                    .put(&LINE, &a)
                    .put(&LABEL, &account_label(&chart, &a));
                for c in &run.columns {
                    child = child
                        .amount(c.key, amount_of(&c.exact))
                        .drill(c.key, drill(&a, c.key, c.from, c.to)?);
                }
                row = row.child(child);
            }
        }
        rows.push(row);
    }
    Ok(rows)
}

pub(crate) fn columns_of(run: &FormRun, mode: ViewMode) -> Vec<Column> {
    let mut cols = vec![LINE.column("Код рядка"), LABEL.column("Стаття")];
    for c in &run.columns {
        cols.push(Column::new(
            c.key,
            c.label,
            value_type(mode, run.edition.step),
        ));
    }
    cols
}

pub(crate) fn diagnostics_rows(run: &FormRun) -> Vec<ReportRow> {
    run.diagnostics
        .iter()
        .filter(|d| {
            d.severity() != Severity::Info
                || d.code()
                    == engine::notice::NoticeCatalog::code(
                        crate::rules::notices::StatementsNotice::RoundingAdjusted,
                    )
        })
        .map(|d| {
            let mut row = ReportRow::new(0).put(
                &LABEL,
                &format!(
                    "{}: {}",
                    match d.severity() {
                        Severity::Error => "Помилка",
                        Severity::Warning => "Увага",
                        Severity::Info => "Примітка",
                    },
                    d.message
                ),
            );
            match &d.link {
                Some(Link::Report { code, params }) => {
                    if let Some(c) = run.columns.last() {
                        row = row.drill(c.key, Drill::report(code, params.clone()));
                    }
                }
                Some(Link::Document { id }) => {
                    if let Some(c) = run.columns.last() {
                        row = row.drill(c.key, Drill::document(*id));
                    }
                }
                _ => {}
            }
            row
        })
        .collect()
}

/// The totals that every report of a form returns (`totals`): the form, its edition and mapping,
/// the presentation step, the number of errors.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub(crate) struct CommonTotals {
    pub form: String,
    pub edition: String,
    pub mapping: String,
    pub step: i64,
    pub errors: i64,
}

impl CommonTotals {
    pub fn of(run: &FormRun) -> Self {
        CommonTotals {
            form: run.edition.form.clone(),
            edition: run.edition.edition.clone(),
            mapping: run.edition.id(),
            step: i64::from(run.edition.step),
            // saturate: a count of errors fits i64
            errors: i64::try_from(run.errors().count()).unwrap_or(i64::MAX),
        }
    }
}

/// Puts the keys of the totals `t` (a structure) into the report totals, in its order.
pub(crate) fn put_totals<T: Serialize>(r: &mut ReportResult, t: &T) -> Result<()> {
    match serde_json::to_value(t).map_err(|e| Error::internal(e.to_string()))? {
        Value::Object(m) => {
            r.totals.extend(m);
            Ok(())
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            Err(Error::internal("підсумки звіту — не об'єкт"))
        }
    }
}

pub(crate) fn put_common_totals(r: &mut ReportResult, run: &FormRun) -> Result<()> {
    put_totals(r, &CommonTotals::of(run))
}

/// Parameters of a statements report: organization, form, edition, view.
pub struct FormParams {
    pub org: Id,
    pub form: &'static str,
    pub edition: Option<String>,
    pub view: ViewMode,
    pub period: StatementPeriod,
}

pub(crate) fn placement(order: u32, full_only: bool) -> Placement {
    let mut v = vec![Visibility::legal_entity()];
    if full_only {
        v.push(Visibility::flag(engine::ProfileFlag::FullStatements));
    }
    Placement::new("reporting", "reports", order).visible(Visibility::all(v))
}

/// The organization and the end of the reporting year of the annual forms 3–5: `to`, or the year
/// (`year`, not on the form; for the API and the drill-downs). Also the edition (`edition`, not on
/// the form either).
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct AnnualParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "Кінець звітного року", meta = |f: FieldMeta| f.required())]
    pub to: Option<NaiveDate>,
    #[field(label = "Рік", no_meta)]
    pub year: Option<String>,
    #[field(label = "Видання форми", no_meta)]
    pub edition: Option<String>,
}

impl AnnualParams {
    /// The end of the reporting year: `to`, otherwise 31 December of `year`.
    pub fn to(&self) -> Result<NaiveDate> {
        if let Some(d) = self.to {
            return Ok(d);
        }
        // saturate: when no year is asked for, the check below refuses it
        let year = self.year.as_deref().unwrap_or_default();
        let y: i32 = year.trim().parse().map_err(|_| {
            Error::field(
                Self::F.to.name(),
                "Вкажіть кінець звітного року (to) або рік (year)",
            )
        })?;
        kernel::dates::year_last_day(y)
            .ok_or_else(|| Error::field(Self::F.year.name(), format!("Некоректний рік {y}")))
    }

    /// The parameters of the form of `kind` requested by `form`; if it is blank, the policy
    /// chooses.
    pub(crate) fn form_params(
        &self,
        ctx: &ReadCtx<'_>,
        form: (FieldId<String, impl Sized>, Option<&str>),
        view: &ViewParam,
        kind: FormKind,
    ) -> Result<FormParams> {
        let org = self.org.id();
        let to = self.to()?;
        Ok(FormParams {
            org,
            form: form_param(ctx, form.0, form.1, &org, to.year(), kind)?,
            edition: self.edition.clone().filter(|s| !s.trim().is_empty()),
            view: view.mode()?,
            period: StatementPeriod::year_to(to),
        })
    }
}

/// The parameters of the annual forms 3–5 for the reports and their print forms, read as the
/// parameters of the report of `kind`.
pub fn annual_print_params(
    ctx: &ReadCtx<'_>,
    params: &Value,
    kind: FormKind,
) -> Result<FormParams> {
    annual_params(ctx, params, kind)
}

/// Parameters of the annual forms 3–5 (`org`, `to` (or `year`), `form?`, `view?`) in the structure
/// of the report of `kind`.
pub(crate) fn annual_params(
    ctx: &ReadCtx<'_>,
    params: &Value,
    kind: FormKind,
) -> Result<FormParams> {
    match kind {
        FormKind::CashFlow | FormKind::CashFlowIndirect => {
            let p: super::cash_flow_statement::CashFlowParams = read_params(params)?;
            let form = (
                super::cash_flow_statement::CashFlowParams::F.form,
                p.form.as_deref(),
            );
            p.annual.form_params(ctx, form, &p.view, kind)
        }
        FormKind::Equity => {
            let p: super::equity_statement::EquityParams = read_params(params)?;
            let form = (
                super::equity_statement::EquityParams::F.form,
                p.form.as_deref(),
            );
            p.annual.form_params(ctx, form, &p.view, kind)
        }
        FormKind::Notes => {
            let p: super::statement_notes::NotesParams = read_params(params)?;
            let form = (
                super::statement_notes::NotesParams::F.form,
                p.form.as_deref(),
            );
            p.annual.form_params(ctx, form, &p.view, kind)
        }
        FormKind::Balance | FormKind::Income => Err(Error::internal(
            "баланс і звіт про фінансові результати — не річні форми 3–5",
        )),
    }
}

/// Reads the parameters of a report call (an object or none) into the structure `P`.
pub(crate) fn read_params<P: ReportParams>(params: &Value) -> Result<P> {
    P::read(&params_object(params)?)
}

/// The metadata of an annual report with parameters of the structure `P`. Its place in the menu is
/// [`placement`] `(order, true)`, registered with it (`Menu::place`, C8).
pub(crate) fn annual_meta<P: FieldSet>(code: &str, title: &str) -> ReportMeta {
    ReportMeta::of(code, title).params(P::field_metas())
}

pub(crate) fn table_rows(
    run: &FormRun,
    code: &str,
    mode: ViewMode,
) -> (Vec<Column>, Vec<ReportRow>) {
    let ed = run.edition;
    let Some(def) = ed.table(code) else {
        return (Vec::new(), Vec::new());
    };
    let t = run.table(code);
    let mut cols = vec![LINE.column("Код рядка"), LABEL.column("Стаття")];
    for c in &def.columns {
        let col = Column::new(
            &format!("g{}", c.key),
            &format!("{} (гр. {})", c.label, c.key),
            value_type(mode, ed.step),
        );
        cols.push(if is_balance_column(c) {
            col.state()
        } else {
            col
        });
    }
    let mut rows = Vec::new();
    for l in &def.rows {
        if !l.has_value() {
            rows.push(
                ReportRow::new(0)
                    .style(RowStyle::Group)
                    .put(&LABEL, &l.label),
            );
            continue;
        }
        let mut row = ReportRow::new(u32::from(l.level))
            .style(if l.kind == LineKind::Formula {
                RowStyle::Total
            } else {
                RowStyle::Normal
            })
            .put(&LINE, &l.code)
            .put(&LABEL, &l.label);
        for c in &def.columns {
            let key = format!("g{}", c.key);
            let state = is_balance_column(c);
            row = match (mode, t) {
                (ViewMode::Exact, Some(t)) if state => {
                    row.state(&key, t.exact.get(&l.code, &c.key))
                }
                (ViewMode::Exact, Some(t)) => row.amount(&key, t.exact.get(&l.code, &c.key)),
                (ViewMode::Presented, Some(t)) if state => {
                    presented_state_cell(row, &key, t.units(&l.code, &c.key), ed.step)
                }
                (ViewMode::Presented, Some(t)) => {
                    presented_cell(row, &key, t.units(&l.code, &c.key), ed.step)
                }
                (_, None) => row,
            };
        }
        rows.push(row);
    }
    (cols, rows)
}

/// Framework-dependent label of the set for headers («Фінансова звітність малого підприємства»).
pub fn set_title(f: Framework) -> &'static str {
    match f {
        Framework::Micro => "Фінансова звітність мікропідприємства",
        Framework::Small => "Фінансова звітність малого підприємства",
        Framework::Full => "Фінансова звітність",
    }
}
