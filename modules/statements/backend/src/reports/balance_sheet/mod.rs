//! `statements.balance_sheet` — «Баланс (Звіт про фінансовий стан)», form 1 / 1-м / 1-мс by the reporting
//! framework or the `form` parameter, with its print form `statements.balance_1m`.

pub mod print {
    pub mod balance_1m;
}

use chrono::{Datelike, NaiveDate};
use engine::app::{ItemRef, Menu};
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::{FieldSet, Ref, ReportParams};
use serde::Serialize;

use crate::model::edition::FormKind;
use crate::model::forms::bs;
use crate::queries::run::{Builder, StatementPeriod};
use engine::format::money;

use super::common::*;

/// The options of the «Форма» parameter of the balance sheet.
const BALANCE_FORMS: &[(&str, &str)] = &[
    ("", "За складом звітності організації"),
    ("1-м", "1-м (мале підприємство)"),
    ("1-мс", "1-мс (мікропідприємство)"),
    ("1", "Форма № 1 (повна)"),
];

/// Parameters of `statements.balance_sheet`: the organization and the date of the balance sheet
/// (`date`, or `to` as in the period reports; `to` is not on the form), the form, the edition and
/// the view.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct BalanceSheetParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "Дата балансу", meta = |f: FieldMeta| f.required())]
    pub date: Option<NaiveDate>,
    #[field(label = "Дата балансу", no_meta)]
    pub to: Option<NaiveDate>,
    #[field(label = "Форма", ctor = enumeration(BALANCE_FORMS))]
    pub form: Option<String>,
    #[field(flatten)]
    pub edition: EditionParam,
    #[field(flatten)]
    pub view: ViewParam,
}

impl BalanceSheetParams {
    /// Balance sheet parameters of `org` on `date`, for a link or a drill-down.
    pub fn on(org: &Id, date: NaiveDate) -> Self {
        BalanceSheetParams {
            org: Ref::new(*org),
            date: Some(date),
            to: None,
            form: None,
            edition: EditionParam::default(),
            view: ViewParam::default(),
        }
    }

    /// The parameters as the value of a link.
    pub fn value(&self) -> Value {
        params_value(self)
    }

    /// The date of the balance sheet: `date`, otherwise `to`.
    pub fn date(&self) -> Result<NaiveDate> {
        self.date.or(self.to).ok_or_else(|| {
            Error::field(
                Self::F.to.name(),
                format!("Не заповнено поле «{}»", Self::F.to.label()),
            )
        })
    }
}

/// Parameters of `statements.balance_sheet`: the organization and the date of the balance sheet.
pub fn balance_sheet_params(params: &Value) -> Result<(Id, NaiveDate)> {
    let p: BalanceSheetParams = read_params(params)?;
    Ok((p.org.id(), p.date()?))
}

/// Parses the parameters of `statements.balance_sheet` (`org`, `date`/`to`, `form?`, `edition?`, `view?`).
pub fn balance_form_params(ctx: &ReadCtx<'_>, params: &Value) -> Result<FormParams> {
    let p: BalanceSheetParams = read_params(params)?;
    let (org, date) = (p.org.id(), p.date()?);
    Ok(FormParams {
        org,
        form: form_param(
            ctx,
            BalanceSheetParams::F.form,
            p.form.as_deref(),
            &org,
            date.year(),
            FormKind::Balance,
        )?,
        edition: p.edition.edition(),
        view: p.view.mode()?,
        period: StatementPeriod::year_to(date),
    })
}

/// The totals of `statements.balance_sheet`.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct BalanceTotals {
    assets_begin: Amount,
    assets_end: Amount,
    liabilities_begin: Amount,
    liabilities_end: Amount,
    balanced: bool,
}

/// Report code.
pub const CODE: &str = "statements.balance_sheet";

/// The link to the balance sheet of `org` on `date` (a finding, a diagnostic, the closing).
pub fn link(org: &Id, date: NaiveDate) -> Link {
    Link::Report {
        code: CODE.into(),
        params: BalanceSheetParams::on(org, date).value(),
    }
}

pub struct BalanceSheetReport;

impl Report for BalanceSheetReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            CODE,
            "Баланс (Звіт про фінансовий стан), форми № 1, 1-м, 1-мс",
        )
        .params(BalanceSheetParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let fp = balance_form_params(ctx, params)?;
        let mut b = Builder::new(ctx, &fp.org)?;
        let run = b.form(fp.form, fp.period.to, fp.edition.as_deref())?;
        let chart = ctx.chart()?;
        let ed = run.edition;
        let mut r = ReportResult::new(
            format!("{}, форма № {} (видання {})", ed.title, ed.form, ed.edition),
            format!(
                "{} на {}{}",
                organization_name(ctx, &fp.org)?,
                kernel::format_date_ua(fp.period.to),
                if fp.view == ViewMode::Presented {
                    format!(", {}", ed.unit)
                } else {
                    String::new()
                }
            ),
            columns_of(&run, fp.view),
        );
        let org = fp.org;
        let drill = |a: &str, _key: &str, from: NaiveDate, to: NaiveDate| {
            // saturate: 1 January of a year of the books exists
            let start = NaiveDate::from_ymd_opt(to.year(), 1, 1).unwrap_or(from);
            account_drill(&chart, ed, &org, start, to, a)
        };
        r.rows = line_rows(ctx, &run, fp.view, &drill)?;
        // Control B1: assets = equity and liabilities.
        let check =
            |key: &str| run.line(key, &bs::ASSETS) - run.line(key, &bs::EQUITY_AND_LIABILITIES);
        let ok = check("begin").is_zero() && check("end").is_zero();
        r.rows.push(
            ReportRow::new(0)
                .style(RowStyle::Total)
                .put(
                    &LABEL,
                    &if ok {
                        "Контроль: актив = пасив (виконано)".to_string()
                    } else {
                        format!(
                            "Контроль: актив ≠ пасив, різниця на кінець періоду {}",
                            money(check("end"))
                        )
                    },
                )
                .amount("begin", check("begin"))
                .amount("end", check("end")),
        );
        let opening = |key: &str| {
            run.column(key)
                .map(|c| c.exact.opening_account)
                // saturate: a column that the run does not have has no opening account
                .unwrap_or_default()
        };
        if !opening("begin").is_zero() || !opening("end").is_zero() {
            r.rows.push(
                ReportRow::new(0)
                    .put(&LINE, &engine::acc::OPENING_BALANCES.code().to_string())
                    .put(
                        &LABEL,
                        &"Сальдо допоміжного рахунку 00 (незбалансоване введення залишків)"
                            .to_string(),
                    )
                    .amount("begin", opening("begin"))
                    .amount("end", opening("end"))
                    .drill(
                        "end",
                        super::drill::account_card(
                            &fp.org,
                            fp.period.from,
                            fp.period.to,
                            &engine::acc::OPENING_BALANCES.account(),
                        ),
                    ),
            );
        }
        r.rows.extend(diagnostics_rows(&run));
        put_totals(
            &mut r,
            &BalanceTotals {
                assets_begin: run.line("begin", &bs::ASSETS),
                assets_end: run.line("end", &bs::ASSETS),
                liabilities_begin: run.line("begin", &bs::EQUITY_AND_LIABILITIES),
                liabilities_end: run.line("end", &bs::EQUITY_AND_LIABILITIES),
                balanced: ok,
            },
        )?;
        put_common_totals(&mut r, &run)?;
        Ok(r)
    }
}

/// Registers the report and its print form.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.report(BalanceSheetReport)
        .print(print::balance_1m::Balance1m);
    m.menu(Menu::place(ItemRef::report(CODE), placement(70, false)));
}
