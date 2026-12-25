//! The deductions withheld from a separate payment of income before the monthly payroll (the
//! vacation pay, the sums of a dismissal, the compensation of a vacation): [`compute_interim`]. The
//! monthly payroll and the shared steps are in the parent module.

use super::*;

/// The deductions withheld from a separate payment of the income before the monthly payroll: the
/// vacation pay paid before the vacation, the compensation of a vacation, the amounts of a
/// dismissal (Закон № 1404-VIII ст. 69 ч. 1: the deductions are transferred «у строк, встановлений
/// для здійснення зазначених виплат боржнику»; ст. 70 ч. 3, КЗпП ст. 128 ч. 1: the limits apply
/// «під час кожної виплати»).
///
/// The orders are those of [`per_payment`] and [`per_payment_sum`] in force on the date of the
/// payment. The base is the income of the payment after its PDFO and military levy (ст. 70 ч. 1);
/// for alimony it is the income of Перелік № 146 after the taxes attributable to it. For an order
/// [`per_payment`] the amount due is the share or the percent of the base, without the guaranteed
/// minimum of the children (the minimum is monthly: the monthly payroll raises the month's amount
/// to it). The limits are those of [`rules::limit_deductions`] on the payment's net. `rows` and
/// `taxes` are the accruals and the withholdings of the payment (the tables `accruals` and `taxes`
/// of `doc`, in their order).
pub fn compute_interim(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    kinds: &Kinds,
    rates: &Rates,
    rows: &[AccrualRow],
    taxes: &[crate::payroll::documents::interim::InterimTaxes],
) -> Result<Vec<DeductionLine>> {
    let day = doc.date;
    let employees: Vec<Id> = taxes.iter().map(|t| t.employee).collect();
    let orders: Vec<DeductionOrder> = active_orders(ctx, &doc.org, &employees, Period::of(day))?
        .into_iter()
        .filter(|o| {
            o.from <= day && o.to.is_none_or(|t| day <= t) && (per_payment(o) || per_payment_sum(o))
        })
        .collect();
    if orders.is_empty() {
        return Ok(Vec::new());
    }
    let ex = ctx.explain();
    // ст. 128 КЗпП, ст. 70 ч. 3: the shares in force on the day of the payment
    let limits = crate::payroll::model::rates::deduction_limits(ctx, day)?;
    // The calendar and the employment for the salary from the date «Утримувати з» (`from_date`),
    // read for the first order that needs them.
    let mut env: Option<Env<'_>> = None;
    let mut out = Vec::new();
    for (k, t) in taxes.iter().enumerate() {
        let emp = t.employee;
        let mine: Vec<&DeductionOrder> = orders.iter().filter(|o| o.employee == emp).collect();
        if mine.is_empty() {
            continue;
        }
        let sums = IncomeSums::of(kinds, rates, rows, &emp)?;
        let alimony_rows = rows
            .iter()
            .filter(|r| r.employee == emp && in_alimony_base_of(kinds, r))
            .count();
        let field = |name: &'static str| move || tax_field(k, name);
        let taxes_of = |c: &mut Calc| {
            vec![
                c.amount("pdfo", t.pdfo, field("pdfo")),
                c.amount("militaryLevy", t.military_levy, field("militaryLevy")),
            ]
        };
        // Computes the net of the payment, the base of the limits (`payroll.deduction_base`).
        let mut cn = ex.calc();
        let net_v = {
            let accrued = cn.amount("accrued", t.accrued, field("accrued"));
            let parts = taxes_of(&mut cn);
            rules::net_t(&mut cn, &accrued, &parts)
        };
        let net = net_v.amount();
        let net_trace = cn.finish(rule::DEDUCTION_BASE, &net_v);
        // Computes the alimony base of the payment after the taxes attributable to it.
        let mut ca = ex.calc();
        let alimony_net_v = {
            let base = ca.amount("alimonyBase", sums.alimony_base, || {
                Source::rows(T_ACCRUALS, alimony_rows)
                    .filter("employee", emp)
                    .filter("alimonyBase", "true")
            });
            let parts = taxes_of(&mut ca);
            let taxes_v = rules::taxes_sum_t(&mut ca, &parts);
            let acc = ca.amount("accrued", t.accrued, field("accrued"));
            let taxable_v = if sums.pdfo_base.is_positive() {
                let pb = ca.amount("pdfoBase", sums.pdfo_base, field("pdfoBase"));
                if acc.decimal() < pb.decimal() {
                    ca.min(&pb, &acc)
                } else {
                    pb
                }
            } else {
                acc
            };
            rules::alimony_net_t(&mut ca, &base, &taxes_v, &taxable_v)
        };
        let alimony_net = alimony_net_v.amount();
        let alimony_trace = ca.finish(rule::DEDUCTION_BASE, &alimony_net_v);
        let groups: [from_date::RowsOn<'_>; 1] = [(rows, day)];
        let inputs = PaymentInputs {
            ex,
            emp,
            rows: rows.iter().filter(|r| r.employee == emp).count(),
            alimony_rows,
        };
        let mut claims = Vec::new();
        let mut lines: Vec<LineDue<'_>> = Vec::new();
        for o in mine {
            let mut due_trace = None;
            let mut due_percent = None;
            // Takes the earnings of the payment for the time from the date «Утримувати з» when it
            // has earnings before it (`from_date`).
            let from: Option<FromBases> = if from_date::of_earnings(o)
                && from_date::starts_before(&groups, emp, o.from)
            {
                if env.is_none() {
                    env = Some(Env::load(ctx, doc.org)?);
                }
                match &env {
                    Some(env) => {
                        let part_rows = from_date::rows_from(env, emp, o.from, &groups)?;
                        let part = IncomeSums::of(kinds, rates, &part_rows, &emp)?;
                        (part.alimony_base != sums.alimony_base || part.accrued != sums.accrued)
                            .then(|| {
                                inputs.bases(
                                    &part,
                                    o.from,
                                    taxes_of,
                                    |c| c.amount("accrued", t.accrued, field("accrued")),
                                    |c| {
                                        let acc = c.amount("accrued", t.accrued, field("accrued"));
                                        if sums.pdfo_base.is_positive() {
                                            let pb = c.amount(
                                                "pdfoBase",
                                                sums.pdfo_base,
                                                field("pdfoBase"),
                                            );
                                            if acc.decimal() < pb.decimal() {
                                                c.min(&pb, &acc)
                                            } else {
                                                pb
                                            }
                                        } else {
                                            acc
                                        }
                                    },
                                )
                            })
                    }
                    None => None,
                }
            } else {
                None
            };
            let (base, base_trace, due, note) = match (o.kind, o.method) {
                (DeductionKind::AlimonyShare, _) | (_, DeductionMethod::Share) => {
                    let share = super::share_of(o)?;
                    // Uses the alimony base from the date «Утримувати з» when the payment has
                    // earnings before it.
                    let (alimony_net, alimony_trace) = match &from {
                        Some(f) => f.alimony.clone(),
                        None => (alimony_net, alimony_trace.clone()),
                    };
                    let mut cd = ex.calc();
                    let base_c = cd.child("base", alimony_trace.clone(), alimony_net);
                    // The guaranteed minimum is a monthly one: the monthly payroll applies it.
                    let (due_v, _) = share.alimony_t(&mut cd, o, &base_c, None)?;
                    if o.kind.is_alimony() {
                        due_trace = cd.finish(rule::ALIMONY, &due_v).map(|t| ("due", t));
                    }
                    (
                        alimony_net,
                        alimony_trace.clone(),
                        due_v.amount(),
                        rule::alimony_share_note(&share.text(), alimony_net),
                    )
                }
                (_, DeductionMethod::Percent) => {
                    // A percentage writ without a percentage withholds nothing from the payment.
                    let Some(pct) = o.percent else {
                        continue;
                    };
                    match &from {
                        // The per cent of the earnings from the date «Утримувати з».
                        Some(f) => {
                            let (due, t) = from_date::percent_due_t(
                                ex,
                                o,
                                kernel::Percent::new(pct.value()),
                                &f.net,
                            );
                            due_trace = t.map(|t| ("due", t));
                            (f.net.0, f.net.1.clone(), due, String::new())
                        }
                        None => {
                            due_percent = Some(pct);
                            (
                                net,
                                net_trace.clone(),
                                Amount::new(net.decimal() * pct.value() / dec!(100)),
                                String::new(),
                            )
                        }
                    }
                }
                // `per_payment_sum`: for a writ as a sum, the month's amount of the order (the
                // payroll's claim) less what the earlier payments of the month withheld (below). A
                // fixed sum of alimony is taken for the days the order is in force in the month, as
                // the payroll claims it.
                (DeductionKind::AlimonyFixed, DeductionMethod::Fixed) => (
                    net,
                    net_trace.clone(),
                    super::part_month::part_of(o.amount, o, Period::of(day)),
                    String::new(),
                ),
                (_, DeductionMethod::Fixed | DeductionMethod::Total) => {
                    (net, net_trace.clone(), o.amount, String::new())
                }
            };
            if per_payment_sum(o) {
                let (before, in_month) = history_of_month(
                    ctx,
                    doc,
                    Ref::new(o.employee),
                    Ref::new(o.id),
                    Period::of(day),
                )?;
                let debt = o.kind.is_debt(o.method);
                // Computes the claim of the month as the payroll does: a fixed sum; a fixed part of
                // a debt or the whole debt, not more than what was left of it at the start of the
                // month.
                let (claim, remaining_before) = if debt {
                    let left = (o.debt_total - before).max_of(Amount::ZERO);
                    let monthly = if o.amount.is_positive() && o.method != DeductionMethod::Total {
                        o.amount.min_of(left)
                    } else {
                        left
                    };
                    (monthly, left)
                } else {
                    (due, Amount::ZERO)
                };
                // Nothing is left due for the month from this payment.
                if (claim - in_month).max_of(Amount::ZERO).is_zero() {
                    continue;
                }
                claims.push(DeductionClaim {
                    group: o.kind.group(),
                    due: claim,
                });
                lines.push(LineDue {
                    order: o,
                    base,
                    base_trace,
                    due,
                    due_trace: None,
                    due_percent: None,
                    income_due: None,
                    carried: Amount::ZERO,
                    remaining_before,
                    prev_due: Amount::ZERO,
                    prev_withheld: before,
                    balance: None,
                    interim_withheld: in_month,
                    note,
                    waits: None,
                });
                continue;
            }
            // Nothing is due from this payment (an income outside the alimony base).
            if due.is_zero() {
                continue;
            }
            // The arrears in a share or a per cent: not more than what is left of the debt.
            let (claim, income_due, remaining_before, prev_withheld) = if o.kind.is_debt(o.method) {
                let (_, before) = history(
                    ctx,
                    &doc.org,
                    Ref::new(o.employee),
                    Ref::new(o.id),
                    history_bound(doc),
                    Some(AnyDocRef(doc.id)),
                    &[],
                )?;
                let left = (o.debt_total - before).max_of(Amount::ZERO);
                if left.is_zero() {
                    continue;
                }
                let traced = due_trace.as_ref().map(|(_, t): &(&str, Trace)| t.clone());
                (due.min_of(left), Some((due, traced)), left, before)
            } else {
                (due, None, Amount::ZERO, Amount::ZERO)
            };
            claims.push(DeductionClaim {
                group: o.kind.group(),
                due: claim,
            });
            lines.push(LineDue {
                order: o,
                base,
                base_trace,
                due: claim,
                due_trace: if income_due.is_some() {
                    None
                } else {
                    due_trace
                },
                due_percent: due_percent.map(Percent::value),
                income_due,
                carried: Amount::ZERO,
                remaining_before,
                prev_due: Amount::ZERO,
                prev_withheld,
                balance: None,
                interim_withheld: Amount::ZERO,
                note,
                waits: None,
            });
        }
        // A sum is withheld as the rest of the month after the payments before this one
        // (`interim_withheld`; zero for the writs in a share or a per cent).
        let limited: Vec<DeductionClaim> = claims
            .iter()
            .zip(&lines)
            .map(|(c, l)| DeductionClaim {
                group: c.group,
                due: (c.due - l.interim_withheld).max_of(Amount::ZERO),
            })
            .collect();
        let res = rules::limit_deductions(net, &limited, &limits);
        let orders_of: Vec<Id> = lines.iter().map(|l| l.order.id).collect();
        let alimony = rules::has_alimony(&claims);
        let n_lines = lines.len();
        for (i, line) in lines.into_iter().enumerate() {
            let o = line.order;
            let withheld = res.withheld[i];
            let group = o.kind.group();
            let mut note = line.note.clone();
            if !line.interim_withheld.is_zero() {
                let text = rule::interim_rest_note(line.interim_withheld, limited[i].due);
                note = if note.is_empty() {
                    text
                } else {
                    format!("{note}; {text}")
                };
            }
            if withheld < limited[i].due {
                // What the limits of this payment cut is not lost: the monthly payroll computes the
                // month's amount and withholds the rest within the month's limits.
                let text = rule::interim_cut_note(limited[i].due - withheld);
                note = if note.is_empty() {
                    text
                } else {
                    format!("{note}; {text}")
                };
            }
            let mut traces = Vec::new();
            if ex.is_on() {
                if let Some(t) = &line.base_trace {
                    traces.push(("base", t.clone()));
                }
                if let Some((f, t)) = &line.due_trace {
                    traces.push((*f, t.clone()));
                }
                // A debt in a share or a per cent of the income: its amount due.
                if let Some(t) = debt_due_trace(ex, &line, &net_v, &net_trace) {
                    traces.push(("due", t));
                }
                // For a writ as a sum, traces the rest of the month's amount.
                if per_payment_sum(o)
                    && let Some(t) = rest_due_trace(ex, &line, &net_v, &net_trace)
                {
                    traces.push(("due", t));
                }
                let w = withheld_trace(
                    ctx,
                    day,
                    emp,
                    &line,
                    group,
                    (&net_v, net_trace.clone()),
                    (&net_v, net_trace.clone(), true),
                    &limits,
                    alimony,
                    &res.used[i],
                    n_lines,
                    claims[i].due,
                    res.shared[i].as_ref().map(|sh| {
                        sh.members
                            .iter()
                            .map(|j| (orders_of[*j], limited[*j].due))
                            .collect::<Vec<_>>()
                    }),
                );
                if let Some((v, t)) = w {
                    debug_assert_eq!(v, withheld, "the withheld amount of the trace");
                    traces.push(("withheld", t));
                }
            }
            out.push(DeductionLine {
                employee: emp,
                order: o.id,
                kind: o.kind.code().to_string(),
                recipient: o.recipient,
                contract: o.contract,
                account: o.kind.account().account(),
                base: line.base,
                // What is due from this payment (for a sum, the rest of the month).
                due: limited[i].due,
                carried: Amount::ZERO,
                interim_withheld: Amount::ZERO,
                withheld,
                // The table of a separate payment has no column of the debt left: the monthly
                // payroll shows it.
                remaining: Amount::ZERO,
                note,
                traces,
            });
        }
    }
    Ok(out)
}

/// What was withheld for an order before a document: before its month and within it (the payments
/// of the month before the document: the first half of the month, a vacation pay). A separate
/// payment withholds a sum as the rest of what is due for the month.
fn history_of_month(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    employee: Ref<kinds::Employee>,
    order: Ref<DeductionOrder>,
    month: Period,
) -> Result<(Amount, Amount)> {
    let list = super::order_movements(ctx, &doc.org, employee, order, history_bound(doc))?;
    let (mut before, mut in_month) = (Amount::ZERO, Amount::ZERO);
    for m in list.iter().filter(|m| m.recorder_id != doc.id) {
        let r = DeductionMove::from_reg_row(&m.row)?;
        let w = if m.sign < 0 { -r.withheld } else { r.withheld };
        if r.action_period == month {
            in_month += w;
        } else {
            before += w;
        }
    }
    Ok((before, in_month))
}
