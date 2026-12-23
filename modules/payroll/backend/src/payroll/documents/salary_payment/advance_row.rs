//! A row of «Виплати» follows the employee chosen in it, and the PDFO and the military levy of an
//! advance of a civil-law or gig fee follow its amount.

use engine::prelude::*;
use engine::typed::{Ref, TypedRow};

use super::{PaymentLine, T_PAYMENTS, pay, row_act};
use crate::hr::Employee;
use crate::payroll::documents::gph_act::advance as gph_advance;

/// What follows a change of a row of «Виплати» in the form (`doc.recalculate {changed}`).
///
/// * **The employee** sets the settlement account of the row, as in BAS (the account of the
///   settlements with a person under a contract is that of the contract kind): for a performer
///   under a civil-law or gig contract, the account of the fee by the policy
///   (`gphSettlementAccount`, 663 or 685, the one the act credits); for an employee, 661.
/// * **The employee, the account, the amount, the contract or the act** of an advance row (a row to
///   a performer on 663 / 685 that pays no act) give its PDFO and military levy again
///   ([`gph_advance::advance_taxes`]). A row that pays an act, or wages on 661, carries none (the
///   act withheld them; for wages, the accrual did), so they are cleared.
pub(super) fn follow_changes(
    ctx: &dyn engine::BoundedReads,
    doc: &mut Document,
    changed: &[String],
) -> Result<()> {
    let mut rows = doc.rows(T_PAYMENTS).to_vec();
    let mut again: Vec<usize> = Vec::new();
    let mut fee_account: Option<String> = None;
    for (i, row) in rows.iter_mut().enumerate() {
        let is = |field: &str| {
            changed
                .iter()
                .any(|c| *c == format!("{T_PAYMENTS}[{i}].{field}"))
        };
        if is("employee")
            && let Some(emp) = pay::employee(row)?
            && ctx.catalog_item_opt(&emp)?.is_some()
        {
            let account = if Employee::load(ctx, &emp)?.employment.is_contractor() {
                match &fee_account {
                    Some(a) => a.clone(),
                    None => {
                        let a =
                            crate::model::policy::PayrollPolicy::for_org(ctx, &doc.org, doc.date)?
                                .gph_settlement_account
                                .code()
                                .to_string();
                        fee_account = Some(a.clone());
                        a
                    }
                }
            } else {
                engine::acc::WAGES.code().to_string()
            };
            pay::set_account(row, &account);
        }
        if ["employee", "account", "amount", "contract", "act"]
            .iter()
            .any(|f| is(f))
        {
            again.push(i);
        }
    }
    doc.tables.insert(T_PAYMENTS.to_string(), rows);
    fill_advance_taxes(ctx, doc, Some(&again))
}

/// The PDFO and military levy of the advance rows of `doc` ([`gph_advance::advance_taxes`]). With
/// `rows`, they are recomputed for these rows (and cleared on a row that is not an advance, see
/// [`follow_changes`]); with `None`, for every advance row whose PDFO and military levy are both
/// blank.
pub(super) fn fill_advance_taxes(
    ctx: &dyn engine::BoundedReads,
    doc: &mut Document,
    rows: Option<&[usize]>,
) -> Result<()> {
    let mut table = doc.rows(T_PAYMENTS).to_vec();
    let mut changed = false;
    for (i, row) in table.iter_mut().enumerate() {
        match rows {
            Some(list) if !list.contains(&i) => continue,
            None if !(row.is_blank("pdfo") && row.is_blank("militaryLevy")) => continue,
            _ => {}
        }
        let Some(emp) = pay::employee(row)? else {
            continue;
        };
        if ctx.catalog_item_opt(&emp)?.is_none()
            || (rows.is_none() && !pay::amount(row, PaymentLine::F.amount)?.is_positive())
        {
            continue;
        }
        if gph_advance::is_advance_row(ctx, doc, row)? {
            let (pdfo, levy) = gph_advance::advance_taxes(
                ctx,
                &doc.org,
                doc.date,
                Ref::new(emp),
                pay::contract(row)?.map(Ref::new),
                pay::amount(row, PaymentLine::F.amount)?,
            )?;
            row.write(PaymentLine::F.pdfo, pdfo);
            row.write(PaymentLine::F.military_levy, levy);
            changed = true;
        } else if rows.is_some()
            && (pay::account(row)? == engine::acc::WAGES.code()
                || row_act(ctx, doc, row)?.is_some())
        {
            row.remove("pdfo");
            row.remove("militaryLevy");
            changed = true;
        }
    }
    if changed {
        doc.tables.insert(T_PAYMENTS.to_string(), table);
    }
    Ok(())
}
