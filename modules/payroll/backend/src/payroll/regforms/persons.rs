//! What the data of 4ДФ attribute to each person by month, the 4ДФ side of the rule
//! `payroll.df4_persons_match_ledger` ([`crate::payroll::rules::df4_persons`]): the PDFO and the
//! military levy withheld from the person and the sums paid to the person, as the 4ДФ builders read
//! them ([`super::tax_calc::TaxCalc::build`], [`super::paid::spread_payments`]):
//!
//! * **withheld at the accrual**: the taxes rows of the month's accrual documents (the monthly
//!   payroll, the separate accruals, the civil-law and gig acts:
//!   [`super::tax_calc::month_documents`]), the source of графа 4а (ПКУ пп. 168.1.1; in the books,
//!   Дт 661 / 663 / 685 Кт 641 / 642 of the same document). An act withholds its taxes on its date
//!   (пп. 168.1.5), less what an earlier advance withheld and the act takes
//!   ([`crate::payroll::documents::gph_act::advance`]; the books post it back on behalf of the act,
//!   calculator `payroll.gph_advance`);
//! * **withheld at the payment**: an advance of a civil-law or gig fee before its act (ПКУ
//!   пп. 168.1.2: paid before accrued), that is, the taxes of a row without an act of its employee
//!   ([`PaidPiece::Fee`]), by the employee of the piece;
//! * **paid**: the net that every payment gave the person, by the pieces of the spread (графа 3 and
//!   what 4ДФ warns about: a payment beyond the accruals, of the opening balances).
//!
//! The months are those of the documents (an accrual document's date, a payment's date), as the
//! books date their entries; the rule compares them by quarter.

use std::collections::BTreeMap;

use engine::prelude::*;
use kernel::Exact;

use crate::payroll::calc::T_TAXES;
use crate::payroll::documents::gph_act::GPH_ACT;
use crate::payroll::documents::gph_act::advance::Allocations;
use crate::payroll::documents::payroll_accrual::model::TaxLine;
use crate::payroll::model::catalogs::accrual_kind::Kinds;
use crate::payroll::regforms::paid::{PaidPiece, spread_payments};
use crate::payroll::regforms::tax_calc::{amount_of, month_documents};

/// Unrounded sums of a person in a month as 4ДФ attributes them.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct PersonSums {
    /// ПДФО withheld (at the accrual and at the payment).
    pub pdfo: Exact,
    /// Військовий збір withheld.
    pub ml: Exact,
    /// Paid to the person (net of the taxes and the deductions).
    pub net: Exact,
}

/// The sums 4ДФ attributes to each employee record by month, from `from` to `to` (both
/// inclusive; the payments are spread from `from`, so `from` is the first month of the payroll).
pub fn df4_by_person(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: Period,
    to: Period,
) -> Result<BTreeMap<(Id, Period), PersonSums>> {
    let kinds = Kinds::load(ctx)?;
    let mut out: BTreeMap<(Id, Period), PersonSums> = BTreeMap::new();
    let mut advances = Allocations::default();
    for m in from.through(to) {
        for d in month_documents(ctx, org, m)? {
            // An act withholds its taxes on its date, less the advance before it.
            let (adv_pdfo, adv_ml) = if d.doc_type == GPH_ACT {
                let taken = advances.act(ctx, &d)?;
                (taken.pdfo().decimal(), taken.military_levy().decimal())
            } else {
                (Decimal::ZERO, Decimal::ZERO)
            };
            for t in d.rows(T_TAXES) {
                let Some(emp) = t.get_id("employee")? else {
                    continue;
                };
                let e = out.entry((emp, m)).or_default();
                e.pdfo += Exact::new(amount_of(t, TaxLine::F.pdfo)?.decimal() - adv_pdfo);
                e.ml += Exact::new(amount_of(t, TaxLine::F.military_levy)?.decimal() - adv_ml);
            }
        }
    }
    let within = |d: &Document| {
        let m = Period::of(d.date);
        (from <= m && m <= to).then_some(m)
    };
    spread_payments(ctx, org, &kinds, from, to, &mut |piece| {
        match piece {
            PaidPiece::Part {
                pay,
                employee,
                part,
                share,
                ..
            } => {
                if let Some(m) = within(pay) {
                    out.entry((employee, m)).or_default().net += Exact::new(part.net_paid(share));
                }
            }
            PaidPiece::Fee {
                pay,
                employee,
                amount,
                pdfo,
                ml,
                ..
            } => {
                if let Some(m) = within(pay) {
                    let e = out.entry((employee, m)).or_default();
                    e.net += Exact::new(amount.decimal());
                    e.pdfo += Exact::new(pdfo.decimal());
                    e.ml += Exact::new(ml.decimal());
                }
            }
            PaidPiece::Unsourced {
                pay,
                employee,
                amount,
                ..
            }
            | PaidPiece::BankRest {
                pay,
                employee,
                amount,
            } => {
                if let Some(m) = within(pay) {
                    out.entry((employee, m)).or_default().net += Exact::new(amount.decimal());
                }
            }
            PaidPiece::Excess {
                pay,
                employee,
                rest,
                ..
            } => {
                if let Some(m) = within(pay) {
                    out.entry((employee, m)).or_default().net += Exact::new(rest.decimal());
                }
            }
        }
        Ok(())
    })?;
    Ok(out)
}
