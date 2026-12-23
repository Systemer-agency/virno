//! The base of the limits of the monthly payroll: the wages it pays itself ([`payment_base`]),
//! without the first half of the month, the separate payments and the wages of the month paid ahead
//! without an accrual ([`paid_ahead`]). The monthly payroll and the shared steps are in the parent
//! module.

use super::*;

/// The base of the limits of the monthly payroll for an employee, and its trace
/// (`payroll.deduction_base`). Under (а) it is the wages the payroll pays itself after the taxes:
/// the net of the month less the net of the salary of the first half of the month and of each
/// separate payment of the month (the vacation pay, the sums of a dismissal, the compensation of a
/// vacation, from their fields `accrued`, `pdfo`, `militaryLevy` of the table `taxes`), not less
/// than zero. Under (б) it is the net of the month ([`rules::PAYROLL_LIMIT_BASE`]).
///
/// The wages of the month paid to the employee before the payroll beyond what the separate payments
/// of the month pay (`ahead`: the rows of the payments for the month on 661 before the payroll,
/// [`paid_ahead`]) are also a payment of wages: an advance entered by hand, without its own
/// accrual, so the payroll does not pay it again. A separate payment not paid yet keeps its whole
/// net in the base of the advance, so the advance is not overstated.
pub(super) fn payment_base(
    ex: Explain<'_>,
    t: &EmployeeTaxes,
    emp: Id,
    interim: &[InterimDoc],
    ahead: &[(DocRef, usize, Amount)],
    net_v: &Val,
    net_trace: &Option<Trace>,
) -> (Val, Option<Trace>) {
    // The first half of the month is a separate payment of wages (ст. 115 КЗпП) made before the
    // payroll, so the payroll does not pay it again.
    let separate: Vec<(&InterimDoc, usize, &InterimTaxes)> = interim
        .iter()
        .flat_map(|d| {
            d.taxes
                .iter()
                .enumerate()
                .filter(|(_, x)| x.employee == emp)
                .map(move |(k, x)| (d, k, x))
        })
        .collect();
    let paid: Amount = ahead.iter().map(|a| a.2).sum();
    let separate_to_pay: Amount = separate.iter().map(|(_, _, x)| x.to_pay).sum();
    let advance = (paid - separate_to_pay).max_of(Amount::ZERO);
    if rules::PAYROLL_LIMIT_BASE == rules::PayrollLimitBase::Month
        || (separate.is_empty() && advance.is_zero())
    {
        return (net_v.clone(), net_trace.clone());
    }
    let mut c = ex.calc();
    let month = employee_net_t(&mut c, t);
    let at = |d: &InterimDoc, k: usize, field: &'static str| {
        let doc = DocRef::new(d.id, d.doc_type.clone(), d.number.clone(), d.date);
        move || Source::document_field(doc.clone(), format!("{T_TAXES}/{k}/{field}"))
    };
    let v = if separate.is_empty() {
        month
    } else {
        let nets: Vec<Val> = separate
            .iter()
            .map(|(d, k, x)| {
                let accrued = c.amount("separateAccrued", x.accrued, at(d, *k, "accrued"));
                let taxes = vec![
                    c.amount("separatePdfo", x.pdfo, at(d, *k, "pdfo")),
                    c.amount(
                        "separateMilitaryLevy",
                        x.military_levy,
                        at(d, *k, "militaryLevy"),
                    ),
                ];
                rules::net_t(&mut c, &accrued, &taxes)
            })
            .collect();
        let separate_v = sum_t(&mut c, &nets);
        c.sub(&month, &separate_v)
    };
    let v = if advance.is_zero() {
        v
    } else {
        // Collects the wages of the month paid ahead of the payroll without their own accrual.
        let paid_vals: Vec<Val> = ahead
            .iter()
            .map(|(doc, i, amount)| {
                c.amount("paidAhead", *amount, || {
                    Source::document_field(doc.clone(), format!("{T_PAYMENTS}/{i}/amount"))
                })
            })
            .collect();
        let paid_v = sum_t(&mut c, &paid_vals);
        let advance_v = if separate.is_empty() {
            paid_v
        } else {
            let to_pay: Vec<Val> = separate
                .iter()
                .map(|(d, k, x)| c.amount("separateToPay", x.to_pay, at(d, *k, "toPay")))
                .collect();
            let to_pay_v = sum_t(&mut c, &to_pay);
            let a = c.sub(&paid_v, &to_pay_v);
            non_negative_t(&mut c, &a)
        };
        let advance_v = c.because(advance_v, r::DEDUCTION_PAID_AHEAD);
        c.sub(&v, &advance_v)
    };
    let v = non_negative_t(&mut c, &v);
    let v = c.because(v, r::DEDUCTION_BASE_OF_PAYMENT);
    let trace = c.finish(rule::DEDUCTION_BASE, &v);
    (v, trace)
}

/// One value or the sum of several, in money.
fn sum_t(c: &mut Calc, vals: &[Val]) -> Val {
    match vals {
        [one] => one.clone(),
        many => {
            let s = c.sum(many);
            c.as_unit(s, Unit::Money)
        }
    }
}

/// A row of a payment of wages: the payment, the row number, the amount.
pub(super) type PaidRow = (DocRef, usize, Amount);

/// The rows of the wage payments for month `p` on 661 posted before the payroll `doc` (excluding
/// those entered on its basis), by employee: the wages of the month already paid
/// ([`payment_base`]).
pub(super) fn paid_ahead(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    p: Period,
) -> Result<HashMap<Id, Vec<PaidRow>>> {
    use crate::payroll::documents::salary_payment::{PAYMENT_DOC, PaymentLine, pay};
    let mut out: HashMap<Id, Vec<PaidRow>> = HashMap::new();
    if ctx.app().document_meta(PAYMENT_DOC).is_none() {
        return Ok(out);
    }
    // The payments of the month `p` (the header field `period`) dated up to the document, by the
    // index of the accounting months.
    let bound = history_bound(doc);
    for pay_doc in crate::queries::page::posted_of_months(ctx, &doc.org, &[PAYMENT_DOC], p, p)?
        .into_iter()
        .filter(|d| d.date <= doc.date)
    {
        if pay_doc.id == doc.id
            || pay_doc.based_on == Some(doc.id)
            || !bound.includes(pay_doc.moment())
        {
            continue;
        }
        for (i, row) in pay_doc.rows(T_PAYMENTS).iter().enumerate() {
            let Some(emp) = pay::employee(row)? else {
                continue;
            };
            if pay::account(row)? != acc::WAGES.code() {
                continue;
            }
            let amount = pay::amount(row, PaymentLine::F.amount)?;
            if amount.is_zero() {
                continue;
            }
            out.entry(emp).or_default().push((
                DocRef::new(
                    pay_doc.id,
                    PAYMENT_DOC,
                    pay_doc.number.clone(),
                    pay_doc.date,
                )
                .version(pay_doc.version),
                i,
                amount,
            ));
        }
    }
    Ok(out)
}
