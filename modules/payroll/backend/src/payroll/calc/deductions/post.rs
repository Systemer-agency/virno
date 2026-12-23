//! Movements and entries of the deductions of a payroll document and of a separate payment:
//! the register `payroll.deductions` (due and withheld by order) and the entries
//! Dt 661 — Ct 685 / 377 / 372 / 375 of the amounts withheld.

use super::*;

/// Movements and entries of the deductions of a payroll document.
pub fn post(
    ctx: &PostingCtx<'_>,
    chart: &Chart,
    doc: &Document,
    p: Period,
    set: &mut MovementSet,
) -> Result<()> {
    post_lines(ctx, chart, doc, p, set, false)
}

/// Movements and entries of the deductions withheld from a separate payment: the register gets what
/// was withheld as both due and withheld. The monthly payroll computes the month's amount and
/// records the rest of it, so the shortfall of a payment is not carried twice.
pub fn post_interim(
    ctx: &PostingCtx<'_>,
    chart: &Chart,
    doc: &Document,
    p: Period,
    set: &mut MovementSet,
) -> Result<()> {
    post_lines(ctx, chart, doc, p, set, true)
}

fn post_lines(
    ctx: &PostingCtx<'_>,
    chart: &Chart,
    doc: &Document,
    p: Period,
    set: &mut MovementSet,
    interim: bool,
) -> Result<()> {
    for (i, r) in doc
        .rows(crate::payroll::calc::T_DEDUCTIONS)
        .iter()
        .enumerate()
    {
        let Some(l) = DeductionLine::from_row(r)? else {
            continue;
        };
        // The month's amount of the order is the separate payments' part plus the payroll's rest.
        let due = if interim {
            l.withheld
        } else {
            l.due - l.interim_withheld
        };
        set.movement(
            DeductionMove {
                employee: Ref::new(l.employee),
                order: Ref::new(l.order),
                action_period: p,
                due,
                withheld: l.withheld,
            }
            .receipt(),
        );
        // For overpaid wages the debt is already the debit of 661, so there is no entry.
        if l.withheld.is_zero() || engine::acc::WAGES.is(l.account.code()) {
            continue;
        }
        let emp = Employee::load(ctx, &l.employee)?;
        let label = DEDUCTION_KINDS
            .iter()
            .find(|(c, _)| *c == l.kind)
            .map(|(_, n)| *n)
            // saturate: only the text of the entry is affected: a code of no kind is named by the
            // general word; the amount and the accounts of the entry do not depend on it
            .unwrap_or("Утримання");
        let cr = crate::payroll::documents::posting::SubValues {
            employee: Some(l.employee),
            counterparty: l.recipient,
            contract: l.contract,
            ..Default::default()
        };
        // Дт 661 lowers the debt to the employee in `payroll.settlements` too; the entry is the
        // amount withheld of the row (`deductions/<i>/withheld`)
        let cell = crate::payroll::documents::posting::cell_of(
            doc,
            crate::payroll::calc::T_DEDUCTIONS,
            i,
            "withheld",
            l.withheld,
        )?;
        crate::payroll::registers::payroll_settlements::push(
            set,
            chart,
            crate::payroll::documents::posting::explained(
                crate::payroll::documents::posting::entry(
                    chart,
                    engine::acc::WAGES.code(),
                    &crate::payroll::documents::posting::SubValues {
                        employee: Some(l.employee),
                        ..Default::default()
                    },
                    l.account.code(),
                    &cr,
                    l.withheld,
                    format!("{label}: {} за {}", emp.name, p.label_ua()),
                )?,
                cell.as_ref(),
            ),
        );
        // Ct 372 also lowers the debt of the accountable person in the register, which keeps the
        // analytics of 372 by employee and so stays equal to the account (Закон № 996-XIV ст. 9
        // ч. 3 абз. 2; Інструкція № 291, рах. 37 — «за кожним дебітором»).
        if engine::acc::ACCOUNTABLE_PERSONS.is(l.account.code()) {
            set.movement(engine::accountable::movement(-1, l.employee, l.withheld));
        }
    }
    Ok(())
}
