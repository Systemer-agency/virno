//! The traces of the amounts due and withheld on the deduction lines of a month (the explanations
//! of `payroll.deduction_limits`). They are apart from [`super`] to keep the file of the
//! calculation within the limit of the layout.

use super::*;

/// The trace of what a writ as a sum leaves due from a separate payment (the `due` field of its
/// row, rule `payroll.deduction_limits`): the claim of the month ([`claim_t`]) less what the
/// payments of the month before it withheld.
pub(super) fn rest_due_trace(
    ex: Explain<'_>,
    line: &LineDue<'_>,
    net: &Val,
    net_trace: &Option<Trace>,
) -> Option<Trace> {
    if !ex.is_on() {
        return None;
    }
    let mut c = Calc::on();
    let v = claim_t(&mut c, line, net, net_trace);
    let v = if line.interim_withheld.is_zero() {
        v
    } else {
        less_interim_t(&mut c, line, &v)
    };
    c.finish(rule::DEDUCTION_LIMITS, &v)
}

/// The trace of the amount due of a debt in a share or a percentage of the income (the `due` field
/// of its row, rule `payroll.deduction_limits`): the share or percentage of the base, not more than
/// what is left of the debt ([`claim_t`]); `None` for the other lines and while recording is off.
pub(super) fn debt_due_trace(
    ex: Explain<'_>,
    line: &LineDue<'_>,
    net: &Val,
    net_trace: &Option<Trace>,
) -> Option<Trace> {
    let o = line.order;
    if !ex.is_on() || line.income_due.is_none() || !o.kind.is_debt(o.method) {
        return None;
    }
    let mut c = Calc::on();
    let v = claim_t(&mut c, line, net, net_trace);
    debug_assert_eq!(v.amount(), line.due, "the amount due of the trace");
    c.finish(rule::DEDUCTION_LIMITS, &v)
}

/// The trace of the amount withheld for a line (`payroll.deduction_limits`): the claim of the month
/// (the amount due plus the shortfall carried from earlier months, or the monthly part of a debt
/// not more than what is left of it), limited by [`rules::withheld_t`] with the base of the limits
/// as the nested trace `net`. `net` is the net that the amount due in percent is taken from (the
/// month's for the payroll); `base` is the base of the limits and whether the claim within them is
/// the rest after the separate payments of the month ([`rules::PAYROLL_LIMIT_BASE`]). Returns
/// `(the amount, the trace)`.
#[expect(
    clippy::too_many_arguments,
    reason = "the separate inputs of one step, grouping them is a separate refactor"
)]
pub(super) fn withheld_trace(
    ctx: &dyn engine::BoundedReads,
    limits_on: chrono::NaiveDate,
    emp: Id,
    line: &LineDue<'_>,
    group: DeductionGroup,
    net: (&Val, Option<Trace>),
    base: (&Val, Option<Trace>, bool),
    limits: &rules::DeductionLimits,
    alimony: bool,
    used: &rules::Used,
    n_lines: usize,
    claim: Amount,
    // The writs of the queue sharing the limit with this one: (order, claim within the limits) in
    // their order.
    queue: Option<Vec<(Id, Amount)>>,
) -> Option<(Amount, Trace)> {
    let o = line.order;
    let (net, net_trace) = net;
    let (base, base_trace, rest_of_month) = base;
    let mut c = Calc::on();
    let claim_v = claim_t(&mut c, line, net, &net_trace);
    debug_assert_eq!(claim_v.amount(), claim, "the claim of the trace");
    let less_interim = |c: &mut Calc, v: &Val| less_interim_t(c, line, v);
    // The rest of the month's amount is the claim of this payment.
    let claim_v = if rest_of_month && !line.interim_withheld.is_zero() {
        less_interim(&mut c, &claim_v)
    } else {
        claim_v
    };
    let limit_claim = claim_v.amount();
    let net_c = c.child("net", base_trace, base.amount());
    let lim = limit_vals(&mut c, ctx, limits, limits_on, alimony);
    let rows = |code: &'static str, amount: Amount, c: &mut Calc| {
        c.amount(code, amount, || {
            Source::rows(T_DEDUCTIONS, n_lines).filter("employee", emp)
        })
    };
    let used_v = rules::UsedVals {
        all: rows("usedBefore", used.all, &mut c),
        writs: rows("usedByWrits", used.writs, &mut c),
    };
    // The claims of the other writs of the queue: operands of the share (WRITS_LIMIT).
    let queue_vals: Option<(Vec<Val>, usize)> = queue.map(|q| {
        // saturate: the writ is in its own queue (built from the orders of the employee), so the
        // fallback to the first place is never used
        let index = q.iter().position(|(id, _)| *id == o.id).unwrap_or(0);
        let vals = q
            .iter()
            .enumerate()
            .map(|(k, (id, amount))| {
                if k == index {
                    claim_v.clone()
                } else {
                    c.amount("otherClaim", *amount, || {
                        Source::rows(T_DEDUCTIONS, 1)
                            .filter("employee", emp)
                            .filter("order", *id)
                    })
                }
            })
            .collect();
        (vals, index)
    });
    let group_claims = queue_vals
        .as_ref()
        .map(|(claims, index)| rules::GroupClaims {
            claims,
            index: *index,
            variant: rules::WRITS_LIMIT,
        });
    let v = rules::withheld_t(
        &mut c,
        &net_c,
        &claim_v,
        group,
        &lim,
        &used_v,
        group_claims.as_ref(),
    );
    let took = v.amount();
    if took < limit_claim && group != DeductionGroup::Voluntary {
        c.note(|| {
            Reason::new(r::DEDUCTION_CARRIED)
                .param("claim", limit_claim)
                .param("carried", limit_claim - took)
        });
    }
    // (б): the month's amount within the limits less what the separate payments withheld
    let v = if rest_of_month || line.interim_withheld.is_zero() {
        v
    } else {
        less_interim(&mut c, &v)
    };
    c.finish(rule::DEDUCTION_LIMITS, &v)
        .map(|t| (v.amount(), t))
}

/// Puts the traces of the deduction lines at the addresses of their numbers: the fields `base`,
/// `due` and `withheld` of the rows of `deductions` (written in the same order). Does nothing while
/// recording is off.
pub fn put_traces(ex: Explain<'_>, lines: &[DeductionLine]) {
    if !ex.is_on() {
        return;
    }
    for (i, l) in lines.iter().enumerate() {
        for (field, trace) in &l.traces {
            ex.put(
                || Subject::cell(T_DEDUCTIONS, i, field),
                Some(trace.clone()),
            );
        }
    }
}
