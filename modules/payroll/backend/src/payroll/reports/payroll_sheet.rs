//! Report `payroll.sheet` «Розрахункова відомість»: the accruals and withholdings of a period by
//! employee, the rows drill to the documents; printed by the form `payroll.sheet`.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::kinds::{Employee, Organization};
use engine::prelude::*;
use engine::report::period_subtitle;
use engine::typed::{
    FieldId, FieldSet, Ref, ReportParams, ReportRow, ReportRowValues, ReportTotals, TypedRow,
};

use crate::payroll::calc::{T_ACCRUALS, T_TAXES};
use crate::payroll::documents::payroll_accrual::model::{AccrualLine, TaxLine};
use crate::payroll::model::catalogs::accrual_kind::Kinds;
use crate::payroll::reports::common::{payslip_drill, posted_payrolls, read_params};

/// The parameters of the sheet: the period and, optionally, one employee.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct SheetParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "Початок періоду")]
    pub from: NaiveDate,
    #[field(label = "Кінець періоду")]
    pub to: NaiveDate,
    #[field(label = "Працівник", choice(crate::hr::worked_in_range()))]
    pub employee: Option<Ref<Employee>>,
}

/// A row of the sheet: an employee (the sums of the period) or an accrual of a document; a zero
/// amount is a blank cell.
#[derive(ReportRow, Debug, Clone, PartialEq)]
pub struct SheetRow {
    #[column(label = "Працівник / вид нарахування")]
    pub name: String,
    #[column(label = "Період дії", kind = "period")]
    pub action_period: Option<String>,
    #[column(label = "Дні")]
    pub days: Option<i64>,
    #[column(label = "Нараховано")]
    pub accrued: Option<Amount>,
    #[column(label = "Дохід без виплати")]
    pub benefit: Option<Amount>,
    #[column(label = "ПДФО")]
    pub pdfo: Option<Amount>,
    #[column(label = "Військовий збір")]
    pub military_levy: Option<Amount>,
    #[column(label = "До виплати")]
    pub to_pay: Option<Amount>,
    #[column(label = "ЄСВ")]
    pub esv: Option<Amount>,
}

/// The totals of the sheet: every amount, zeros included.
#[derive(ReportTotals, Debug, Clone, Copy, Default, PartialEq)]
#[totals(of = SheetRow)]
struct Sums {
    accrued: Amount,
    benefit: Amount,
    pdfo: Amount,
    military_levy: Amount,
    to_pay: Amount,
    esv: Amount,
}

impl Sums {
    fn add(&mut self, o: &Sums) {
        self.accrued += o.accrued;
        self.benefit += o.benefit;
        self.pdfo += o.pdfo;
        self.military_levy += o.military_levy;
        self.to_pay += o.to_pay;
        self.esv += o.esv;
    }

    /// The amount cells of a row (a zero is blank), in the order of the sheet.
    fn cells(&self, row: ReportRow) -> ReportRow {
        let c = SheetRow::F;
        row.amount(c.accrued.name(), self.accrued)
            .amount(c.benefit.name(), self.benefit)
            .amount(c.pdfo.name(), self.pdfo)
            .amount(c.military_levy.name(), self.military_levy)
            .amount(c.to_pay.name(), self.to_pay)
            .amount(c.esv.name(), self.esv)
    }
}

/// «Розрахункова відомість»: accruals and withholdings by employee, rows drill to documents.
pub struct PayrollSheet;

impl Report for PayrollSheet {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("payroll.sheet", "Розрахункова відомість").params(SheetParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: SheetParams = read_params(params)?;
        if p.from > p.to {
            return Err(Error::field("from", "Початок періоду пізніший за кінець"));
        }
        let (org, from, to) = (p.org.id(), p.from, p.to);
        let only = p.employee.map(|e| e.id());
        let names = ctx.names();
        let kinds = Kinds::load(ctx)?;
        let mut result = ReportResult::new(
            "Розрахункова відомість",
            period_subtitle(from, to),
            SheetRow::columns(),
        );
        // Employee (by the name in the order of the Ukrainian alphabet, then by the id) → (sums,
        // children).
        let mut by_emp: BTreeMap<(String, String), (Sums, Vec<ReportRow>, String)> =
            BTreeMap::new();
        for doc in posted_payrolls(ctx, &org, from, to)? {
            let (af, tf) = (AccrualLine::F, TaxLine::F);
            let id_text = |r: &Row, f: FieldId<Ref<Employee>>| -> Result<String> {
                Ok(match r.read(f)? {
                    Some(e) => e.id().to_string(),
                    // A row without an employee shows a blank employee.
                    None => String::new(),
                })
            };
            for r in doc.rows(T_ACCRUALS) {
                let emp = id_text(r, af.employee.any())?;
                if only.is_some_and(|o| o.to_string() != emp) {
                    continue;
                }
                let amount = r.read_or_default(af.amount)?;
                let kind = r.read(af.kind)?.map(|k| k.id());
                let tax_only = kind.and_then(|k| kinds.get(&k)).is_some_and(|k| k.tax_only);
                let column = if tax_only {
                    SheetRow::F.benefit.name()
                } else {
                    SheetRow::F.accrued.name()
                };
                let entry = by_emp
                    .entry((names.sort_key(&emp), emp.clone()))
                    .or_insert_with(|| (Sums::default(), Vec::new(), emp.clone()));
                if tax_only {
                    entry.0.benefit += amount;
                } else {
                    entry.0.accrued += amount;
                }
                let c = SheetRow::F;
                let action = match r.read(af.action_period)? {
                    Some(p) => p.to_string(),
                    // A row without an action period shows it blank.
                    None => String::new(),
                };
                let mut row = ReportRow::new(1)
                    .cell(
                        c.name.name(),
                        // saturate: text for the user: a missing value shows as empty text
                        names.get(&kind.map(|k| k.to_string()).unwrap_or_default()),
                    )
                    .cell(c.action_period.name(), action)
                    .amount(column, amount)
                    // The row of an accrual leads to its document; only its name looks as a link.
                    .drill_row(c.name.name(), &[column], &Drill::document(doc.id));
                let days = r.read_or_default(af.days)?;
                if days != 0 {
                    row = row.cell(c.days.name(), days);
                }
                entry.1.push(row);
            }
            for t in doc.rows(T_TAXES) {
                let emp = id_text(t, tf.employee.any())?;
                if only.is_some_and(|o| o.to_string() != emp) {
                    continue;
                }
                let entry = by_emp
                    .entry((names.sort_key(&emp), emp.clone()))
                    .or_insert_with(|| (Sums::default(), Vec::new(), emp.clone()));
                let amount = |f: FieldId<Amount, _>| t.read_or_default(f);
                entry.0.pdfo += amount(tf.pdfo)?;
                entry.0.military_levy += amount(tf.military_levy)?;
                entry.0.to_pay += amount(tf.to_pay)?;
                entry.0.esv += amount(tf.esv)?;
            }
        }
        let mut total = Sums::default();
        let first_period = Period::of(from);
        for (_, (sums, children, emp)) in by_emp {
            total.add(&sums);
            let c = SheetRow::F;
            let mut row = sums
                .cells(ReportRow::new(0).style(RowStyle::Group))
                .cell(c.name.name(), names.get(&emp))
                .drill(c.name.name(), payslip_drill(&org, first_period, &emp));
            row.children = children;
            result.rows.push(row);
        }
        result.set_totals(&total);
        Ok(result)
    }
}
