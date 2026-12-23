//! Writes the taxes of a document into it: the tables `taxes`, `esv`, `deductions` and the totals
//! ([`write_taxes`]), the traces of their numbers ([`put_traces`]) and the trace of a row's net pay
//! ([`net_pay_trace`]).

use engine::explain::{Explain, Subject};
use engine::prelude::*;
use engine::typed::{Ref, TypedRow};
use kernel::Percent;
use kernel::trace::{Source, Trace};

use super::{EmployeeTaxes, TaxResult, tax_field};
use crate::payroll::calc::{T_ACCRUALS, T_DEDUCTIONS, T_ESV, T_TAXES};
use crate::payroll::documents::payroll_accrual::model::{
    EsvLine as EsvTableLine, PayrollAccrualTotals, TaxLine,
};
use crate::payroll::explain::taxes as rule;

/// The trace of a row's net pay (`payroll.net_pay`): `accrued − pdfo − militaryLevy − deductions`
/// (ПКУ пп. 168.1.1; пп. 1.4 п. 16¹ підрозд. 10 розд. XX; КЗпП ст. 127, 128). ESV is not withheld
/// from the employee (ст. 7, 8 Закону № 2464-VI). The number is the one
/// [`compute_taxes`](super::compute_taxes) got by the same subtractions.
pub(super) fn net_pay_trace(ex: Explain<'_>, i: usize, t: &EmployeeTaxes) -> Option<Trace> {
    let mut c = ex.calc();
    let accrued = c.amount("accrued", t.accrued, || tax_field(i, "accrued"));
    let pdfo = c.amount("pdfo", t.pdfo, || tax_field(i, "pdfo"));
    let ml = c.amount("militaryLevy", t.military_levy, || {
        tax_field(i, "militaryLevy")
    });
    let v = c.sub_nonzero(&accrued, &pdfo);
    let v = c.sub_nonzero(&v, &ml);
    let v = if t.deductions.is_zero() {
        v
    } else {
        let d = c.amount("deductions", t.deductions, || tax_field(i, "deductions"));
        c.sub(&v, &d)
    };
    // The storno debt above the 20 % is not withheld.
    let v = if t.storno_unwithheld.is_zero() {
        v
    } else {
        let u = c.amount("stornoUnwithheld", t.storno_unwithheld, || {
            Source::rows(T_ACCRUALS, 1).filter("employee", t.employee)
        });
        c.add(&v, &u)
    };
    debug_assert_eq!(v.amount(), t.to_pay, "the net of the trace");
    c.finish(rule::NET_PAY, &v)
}

/// Puts the traces of a computation at the addresses of their numbers: the fields `pdfoBase`,
/// `psp`, `pdfo`, `militaryLevy`, `toPay` of the `taxes` rows and `esv` of the `esv` rows
/// ([`write_taxes`] writes the rows in the same order). Does nothing while recording is off.
pub fn put_traces(ex: Explain<'_>, taxes: &TaxResult) {
    if !ex.is_on() {
        return;
    }
    for (i, e) in taxes.employees.iter().enumerate() {
        let t = &e.traces;
        for (field, trace) in [
            ("pdfoBase", &t.pdfo_base),
            ("psp", &t.psp),
            ("pdfo", &t.pdfo),
            ("militaryLevy", &t.military_levy),
            ("toPay", &t.to_pay),
        ] {
            ex.put(|| Subject::cell(T_TAXES, i, field), trace.clone());
        }
    }
    for (i, l) in taxes.esv.iter().enumerate() {
        ex.put(|| Subject::cell(T_ESV, i, "esv"), l.trace.clone());
    }
    crate::payroll::calc::deductions::put_traces(ex, &taxes.deductions);
}

/// A rate as the percent of the column «Ставка, %»: its digits without trailing zeros (`"22"`,
/// `"8.41"`), as the payroll always wrote them.
fn pct(rate: Percent) -> Percent {
    Percent::new(rate.value().normalize())
}

/// Writes the tax tables and totals of the document.
pub fn write_taxes(doc: &mut Document, taxes: &TaxResult) {
    let mut t = Vec::new();
    let mut totals = (
        Amount::ZERO,
        Amount::ZERO,
        Amount::ZERO,
        Amount::ZERO,
        Amount::ZERO,
        Amount::ZERO,
    );
    let mut benefit = Amount::ZERO;
    // Fresh rows: every amount is written, zeros included, as the payroll always writes them.
    let f = TaxLine::F;
    for e in &taxes.employees {
        let mut r = Row::new();
        r.write(f.employee, Ref::new(e.employee));
        r.write(f.accrued, e.accrued);
        r.write(f.other_accrued, e.other_accrued);
        r.write(f.benefit, e.benefit);
        r.write(f.pdfo_base, e.pdfo_base);
        r.write(f.psp, e.psp);
        r.write(f.other_pdfo, e.other_pdfo);
        r.write(f.other_military_levy, e.other_military_levy);
        if !e.psp_kind.is_empty() {
            r.write(f.psp_kind, e.psp_kind.clone());
        }
        r.write(f.pdfo, e.pdfo);
        r.write(f.military_levy, e.military_levy);
        r.write(f.esv, e.esv);
        if !e.deductions.is_zero() {
            r.write(f.deductions, e.deductions);
        }
        r.write(f.to_pay, e.to_pay);
        t.push(r);
        totals.0 += e.accrued;
        benefit += e.benefit;
        totals.1 += e.psp;
        totals.2 += e.pdfo;
        totals.3 += e.military_levy;
        totals.4 += e.esv;
        totals.5 += e.to_pay;
    }
    let mut esv = Vec::new();
    let f = EsvTableLine::F;
    for l in &taxes.esv {
        let mut r = Row::new();
        r.write(f.employee, Ref::new(l.employee));
        r.write(f.action_period, l.action);
        r.write(f.base, l.base);
        r.write(f.accrued, l.accrued);
        r.write(f.total_base, l.total_base);
        r.write(f.base_delta, l.base_delta);
        if !l.min_add.is_zero() {
            r.write(f.min_add, l.min_add);
        }
        r.write(f.rate_percent, pct(l.rate));
        r.write(f.esv, l.esv);
        let note = crate::payroll::explain::taxes::esv_note(l);
        if !note.is_empty() {
            r.write(f.note, note.to_string());
        }
        esv.push(r);
    }
    doc.tables.insert(T_TAXES.to_string(), t);
    doc.tables.insert(T_ESV.to_string(), esv);
    let deductions: Vec<Row> = taxes.deductions.iter().map(|d| d.to_row()).collect();
    let total_deductions: Amount = taxes.deductions.iter().map(|d| d.withheld).sum();
    doc.tables.insert(T_DEDUCTIONS.to_string(), deductions);
    let f = PayrollAccrualTotals::F;
    let t = &mut doc.totals;
    *t = Row::new();
    t.write(f.total, totals.0);
    t.write(f.accrued, totals.0);
    t.write(f.benefit, benefit);
    t.write(f.psp, totals.1);
    t.write(f.pdfo, totals.2);
    t.write(f.military_levy, totals.3);
    t.write(f.esv, totals.4);
    if !total_deductions.is_zero() {
        t.write(f.deductions, total_deductions);
    }
    t.write(f.to_pay, totals.5);
}
