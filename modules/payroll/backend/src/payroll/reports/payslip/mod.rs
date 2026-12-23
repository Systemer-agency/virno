//! Report `payroll.payslip` «Розрахунковий листок»: one employee, one month (ст. 110 КЗпП), printed
//! by the form [`print::payslip`]. An accrual, tax or contribution made by one document row carries
//! the subject of its stored explanation (`ReportRow::explain`), so the client can open the
//! calculation of the cell.

pub mod print {
    pub mod payslip;
}

use std::collections::BTreeSet;

use engine::kinds::Organization;
use engine::prelude::*;
use engine::report::std_params;
use engine::typed::{FieldId, FieldSet, Ref, ReportParams, ReportRow, ReportRowValues, TypedRow};
use serde::Serialize;

use crate::hr::Employee;
use crate::payroll::calc::{T_ACCRUALS, T_DEDUCTIONS, T_ESV, T_TAXES};
use crate::payroll::documents::payroll_accrual::model::{AccrualLine, EsvLine, TaxLine};
use crate::payroll::model::catalogs::accrual_kind::Kinds;
use crate::payroll::reports::common::{card_params, employee_param, posted_payrolls, read_params};

/// The parameters of the payslip (and of `payroll.payslip.get`, the print form).
#[derive(ReportParams, Serialize, Debug, Clone, PartialEq)]
pub struct PayslipParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "Місяць")]
    pub period: Period,
    #[field(label = "Працівник", choice(crate::hr::worked_in_month()))]
    pub employee: Ref<engine::kinds::Employee>,
}

impl PayslipParams {
    /// The parameters of a call: an organization, a month, an employee.
    pub fn of(org: Id, period: Period, employee: Ref<engine::kinds::Employee>) -> Self {
        PayslipParams {
            org: Ref::new(org),
            period,
            employee,
        }
    }

    /// As the JSON parameters of the report.
    pub fn to_value(&self) -> Value {
        // saturate: the JSON of a plain struct of strings, numbers and ids: serializing it cannot fail
        serde_json::to_value(self).unwrap_or_default()
    }
}

/// The columns of the payslip: a line (a group, an accrual, a withholding) and its amount.
#[derive(ReportRow, Debug, Clone, PartialEq)]
pub struct SlipRow {
    #[column(label = "Показник")]
    pub name: String,
    #[column(label = "Період дії", kind = "period")]
    pub action_period: Option<String>,
    #[column(label = "Дні")]
    pub days: Option<i64>,
    #[column(label = "Сума")]
    pub amount: Option<Amount>,
}

/// The accounts of the settlements with the employee (wages, other operations).
const SETTLEMENT_ACCOUNTS: [&str; 2] = [
    engine::acc::WAGES.code(),
    engine::acc::OTHER_EMPLOYEE_PAYMENTS.code(),
];

/// «Розрахунковий листок» of one employee for one month.
pub struct Payslip;

impl Payslip {
    pub fn params() -> Vec<FieldMeta> {
        PayslipParams::field_metas()
    }
}

/// What is owed to the employee at `at` on the accounts of the settlements: the balance of the
/// employee (the first subconto) of each account, a bounded read.
pub(crate) fn owed(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    emp: Ref<engine::kinds::Employee>,
    at: MomentBound,
) -> Result<Amount> {
    let mut owed = Amount::ZERO;
    for account in SETTLEMENT_ACCOUNTS {
        owed -= ctx.account_net_of(org, &SubcontoKey::new(account, emp), at)?;
    }
    Ok(owed)
}

impl Report for Payslip {
    fn meta(&self) -> ReportMeta {
        // The sections of the slip (accrued, withheld, paid, owed) keep their order.
        ReportMeta::of("payroll.payslip", "Розрахунковий листок")
            .params(Self::params())
            .sortable(false)
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: PayslipParams = read_params(params)?;
        let (org, period, emp_id) = (p.org.id(), p.period, p.employee.id());
        let emp = Employee::load(ctx, &emp_id)?;
        if emp.org != Some(org) {
            return Err(Error::field(
                "employee",
                format!("Працівник «{}» належить іншій організації", emp.name),
            ));
        }
        let (from, to) = (period.first_day(), period.last_day());
        let names = ctx.names();
        let kinds = Kinds::load(ctx)?;
        let mut result = ReportResult::new(
            format!("Розрахунковий листок: {}", emp.name),
            format!(
                "{} (з {} по {})",
                period.label_ua(),
                kernel::format_date_ua(from),
                kernel::format_date_ua(to)
            ),
            SlipRow::columns(),
        );
        let c = SlipRow::F;
        let (af, tf, ef) = (AccrualLine::F, TaxLine::F, EsvLine::F);
        let of_employee = |r: &Row, f: FieldId<Ref<engine::kinds::Employee>>| -> Result<bool> {
            Ok(r.read(f)?.map(|e| e.id()) == Some(emp_id))
        };
        let emp_s = emp_id.to_string();
        let card = |account: &str| {
            Drill::report(
                "account_card",
                std_params(&org, from, to, card_params(account, &emp_s)),
            )
        };
        let salary_card = || card(SETTLEMENT_ACCOUNTS[0]);
        let opening = owed(ctx, &org, p.employee, MomentBound::start_of_day(from))?;
        let closing = owed(ctx, &org, p.employee, MomentBound::end_of_day(to))?;
        result.rows.push(
            ReportRow::new(0)
                .style(RowStyle::Total)
                .cell(c.name.name(), "Заборгованість на початок місяця")
                .amount(c.amount.name(), opening)
                .drill(c.amount.name(), salary_card()),
        );
        let mut accrued_rows = Vec::new();
        let mut accrued = Amount::ZERO;
        let (mut pdfo, mut ml, mut psp, mut esv) =
            (Amount::ZERO, Amount::ZERO, Amount::ZERO, Amount::ZERO);
        let mut payroll_ids = BTreeSet::new();
        let mut benefit = Amount::ZERO;
        // The `taxes` and `esv` rows of the employee, each with its document and its row number: a
        // tax cell is explained when one row makes it.
        let (mut tax_rows, mut esv_rows) = (Vec::new(), Vec::new());
        // Deductions under writs and employer's orders, trade union dues and loans (Dt 661), each
        // with its basis (ст. 110 КЗпП «розміри і підстави відрахувань»).
        let mut deduction_rows = Vec::new();
        let mut deductions = Amount::ZERO;
        for doc in posted_payrolls(ctx, &org, from, to)? {
            payroll_ids.insert(doc.id);
            for (i, r) in doc.rows(T_ACCRUALS).iter().enumerate() {
                if !of_employee(r, af.employee.any())? {
                    continue;
                }
                let amount = r.read_or_default(af.amount)?;
                let kind = r.read(af.kind)?.map(|k| k.id());
                if kind.and_then(|k| kinds.get(&k)).is_some_and(|k| k.tax_only) {
                    benefit += amount;
                    continue;
                }
                accrued += amount;
                let name = kind
                    .and_then(|k| kinds.get(&k).map(|k| k.name.clone()))
                    // saturate: text for the user: a missing value shows as empty text
                    .unwrap_or_else(|| names.get(&kind.map(|k| k.to_string()).unwrap_or_default()));
                let action = match r.read(af.action_period)? {
                    Some(p) => p.to_string(),
                    // A row without an action period shows it blank.
                    None => String::new(),
                };
                let mut row = ReportRow::new(1)
                    .cell(c.name.name(), name)
                    .cell(c.action_period.name(), action)
                    .amount(c.amount.name(), amount)
                    .drill(c.amount.name(), Drill::document(doc.id));
                row = explained(ctx, row, &doc, T_ACCRUALS, i, af.amount)?;
                let days = r.read_or_default(af.days)?;
                if days != 0 {
                    row = row.cell(c.days.name(), days);
                }
                accrued_rows.push(row);
            }
            for (i, t) in doc.rows(T_TAXES).iter().enumerate() {
                if !of_employee(t, tf.employee.any())? {
                    continue;
                }
                tax_rows.push((doc.clone(), i));
                let amount = |f: FieldId<Amount, _>| t.read_or_default(f);
                pdfo += amount(tf.pdfo)?;
                ml += amount(tf.military_levy)?;
                psp += amount(tf.psp)?;
                esv += amount(tf.esv)?;
            }
            for (i, r) in doc.rows(T_DEDUCTIONS).iter().enumerate() {
                let Some(l) = crate::payroll::calc::deductions::DeductionLine::from_row(r)? else {
                    continue;
                };
                if l.employee != emp_id || l.withheld.is_zero() {
                    continue;
                }
                deductions += l.withheld;
                let title = crate::print::common::deduction_title(ctx, &l.kind, &l.order)?;
                let row = ReportRow::new(1)
                    .cell(c.name.name(), title)
                    .amount(c.amount.name(), l.withheld)
                    .drill(c.amount.name(), Drill::document(doc.id))
                    .drill(c.name.name(), Drill::document(l.order));
                deduction_rows.push(explained(
                    ctx,
                    row,
                    &doc,
                    T_DEDUCTIONS,
                    i,
                    crate::payroll::documents::payroll_accrual::model::DeductionLineRow::F.withheld,
                )?);
            }
            for (i, r) in doc.rows(T_ESV).iter().enumerate() {
                if !of_employee(r, ef.employee.any())? {
                    continue;
                }
                esv_rows.push((doc.clone(), i));
            }
        }
        let withheld = pdfo + ml + deductions;
        let mut withheld_group = ReportRow::new(0)
            .style(RowStyle::Group)
            .cell(c.name.name(), "Утримано")
            .amount(c.amount.name(), withheld)
            .child(only_row(
                ctx,
                ReportRow::new(1)
                    .cell(c.name.name(), "ПДФО")
                    .amount(c.amount.name(), pdfo)
                    .drill(c.amount.name(), salary_card()),
                &tax_rows,
                T_TAXES,
                tf.pdfo,
            )?)
            .child(only_row(
                ctx,
                ReportRow::new(1)
                    .cell(c.name.name(), "Військовий збір")
                    .amount(c.amount.name(), ml)
                    .drill(c.amount.name(), salary_card()),
                &tax_rows,
                T_TAXES,
                tf.military_levy,
            )?);
        withheld_group.children.extend(deduction_rows);
        // The employee's 661 card shows the withholdings (Dt 661 Ct 641/642); ESV is the employer's
        // expense and appears in the payroll sheet.
        // Payments and other debits of 661/663 not made by the payroll documents.
        let mut paid = Amount::ZERO;
        let mut paid_rows = Vec::new();
        for account in SETTLEMENT_ACCOUNTS {
            let entries = ctx.gl_entries(&EntryQuery {
                org: Some(org),
                from: Some(from),
                to: Some(to),
                dr: Some(account.into()),
                ..Default::default()
            })?;
            for e in entries {
                if e.entry.dr_sub[0].as_deref() != Some(emp_s.as_str())
                    || payroll_ids.contains(&e.recorder_id)
                {
                    continue;
                }
                paid += e.entry.amount;
                // saturate: a report or a read method shows a missing value as empty (0 / blank);
                // it writes nothing to the books
                let title = ctx.document_title(&e.recorder_id)?.unwrap_or_default();
                paid_rows.push(
                    ReportRow::new(1)
                        .cell(c.name.name(), title)
                        .amount(c.amount.name(), e.entry.amount)
                        // A payment row links to the payment; only its name looks like a link.
                        .drill_row(
                            c.name.name(),
                            &[c.amount.name()],
                            &Drill::document(e.recorder_id),
                        ),
                );
            }
        }
        // Credits of 661 / 663 by other documents (manual operations, opening balances in the
        // month) get their own row, so the slip adds up: opening + accrued − withheld − paid =
        // closing, as on the printed payslip.
        let other = closing - (opening + accrued - withheld - paid);
        if !other.is_zero() {
            accrued_rows.push(
                ReportRow::new(1)
                    .cell(
                        c.name.name(),
                        "Розрахунки за іншими документами (рахунки 661, 663)",
                    )
                    .amount(c.amount.name(), other)
                    .drill(c.amount.name(), salary_card()),
            );
        }
        let mut group = ReportRow::new(0)
            .style(RowStyle::Group)
            .cell(c.name.name(), "Нараховано")
            .amount(c.amount.name(), accrued + other);
        group.children = accrued_rows;
        result.rows.push(group);
        result.rows.push(withheld_group);
        let mut paid_group = ReportRow::new(0)
            .style(RowStyle::Group)
            .cell(c.name.name(), "Виплачено")
            .amount(c.amount.name(), paid);
        paid_group.children = paid_rows;
        result.rows.push(paid_group);
        result.rows.push(
            ReportRow::new(0)
                .style(RowStyle::Total)
                .cell(c.name.name(), "Заборгованість на кінець місяця")
                .amount(c.amount.name(), closing)
                .drill(c.amount.name(), salary_card()),
        );
        result.rows.push(only_row(
            ctx,
            ReportRow::new(0)
                .cell(c.name.name(), "Довідково: податкова соціальна пільга")
                .amount(c.amount.name(), psp),
            &tax_rows,
            T_TAXES,
            tf.psp,
        )?);
        if !benefit.is_zero() {
            result.rows.push(
                ReportRow::new(0)
                    .cell(
                        c.name.name(),
                        "Довідково: оподатковуваний дохід без виплати (добові понад норму тощо)",
                    )
                    .amount(c.amount.name(), benefit),
            );
        }
        result.rows.push(only_row(
            ctx,
            ReportRow::new(0)
                .cell(c.name.name(), "Довідково: ЄСВ, нарахований роботодавцем")
                .amount(c.amount.name(), esv)
                .drill(
                    c.amount.name(),
                    Drill::report(
                        "payroll.sheet",
                        std_params(&org, from, to, employee_param(&emp_s)),
                    ),
                ),
            &esv_rows,
            T_ESV,
            ef.esv,
        )?);
        result.totals.put("opening", opening);
        result.totals.put("accrued", accrued + other);
        result.totals.put("withheld", withheld);
        result.totals.put("paid", paid);
        result.totals.put("closing", closing);
        Ok(result)
    }
}

/// The cell `amount` of a row explained by the cell `table/<row>/field` of a document, when the
/// stored set of its version explains it (`doc.explanation.get`).
fn explained(
    ctx: &ReadCtx<'_>,
    row: ReportRow,
    doc: &Document,
    table: &str,
    i: usize,
    field: FieldId<Amount, impl Sized>,
) -> Result<ReportRow> {
    let subject = engine::explain::Subject::cell(table, i, field.name()).to_string();
    Ok(match ctx.explanation(&doc.id, doc.version, &subject)? {
        engine::explain::Lookup::Explained { .. } => {
            row.explain(SlipRow::F.amount.name(), doc.id, subject)
        }
        engine::explain::Lookup::NoSet
        | engine::explain::Lookup::NotCalculated { .. }
        | engine::explain::Lookup::NotReproduced { .. } => row,
    })
}

/// [`explained`] by the only row of `rows` whose `field` is not zero (a sum of several rows has
/// no single explanation).
fn only_row(
    ctx: &ReadCtx<'_>,
    row: ReportRow,
    rows: &[(Document, usize)],
    table: &str,
    field: FieldId<Amount, impl Sized>,
) -> Result<ReportRow> {
    let mut used = Vec::new();
    for (doc, i) in rows {
        let zero = doc
            .rows(table)
            .get(*i)
            .map(|r| r.read(field).map(|a| a.is_none_or(|a| a.is_zero())))
            .transpose()?
            .is_none_or(|b| b);
        if !zero {
            used.push((doc, *i));
        }
    }
    match used.as_slice() {
        [(doc, i)] => explained(ctx, row, doc, table, *i, field),
        _ => Ok(row),
    }
}

/// Registers the report and its print forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.report(Payslip);
    // The payslip prints the report and the accrual: a form of two targets, by the verb.
    m.print_form(print::payslip::PayslipForm);
}
