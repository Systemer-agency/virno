//! «Виплата зарплати» на підставі an accrual document or an act: the typed factories
//! (`engine::typed::FromBasis`), registered in [`super::register`].

use engine::prelude::*;
use engine::typed::{DocDraft, FromBasis, Kind, Remainder, Taken, TypedRow};

use super::acts::Paid;
use super::due::{self, Filled, Net, Owed, PaidBy};
use super::{
    PAYMENTS_FILLED, SalaryPayment, SalaryPaymentHeader, T_PAYMENTS, accrual_nets, acts, generated,
    pay,
};
use crate::hr::Dismissal;
use crate::hr::Vacation;
use crate::payroll::calc::doc_period;
use crate::payroll::documents::gph_act::GPH_ACT;
use crate::payroll::documents::gph_act::{GphAct, GphActHeader};
use crate::payroll::documents::payroll_accrual::PayrollAccrual;
use crate::payroll::documents::salary_advance::SalaryAdvance;
use crate::payroll::model::catalogs::accrual_kind::Kinds;
use engine::document::fill::{self, Generated};
use engine::explain::Explain;

/// A payment «на підставі» a civil-law or gig act: the unpaid remainder of the act for its
/// performer (a payment for the month of the act).
impl FromBasis<GphAct> for SalaryPayment {
    fn from_basis(
        basis: &DocDraft<GphAct>,
        taken: &Taken,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let f = GphActHeader::F.employee;
        // A malformed or blank performer gives the error of the strict read.
        let employee = basis.required(&basis.header.employee, f)?;
        // The traces of a draft «на підставі» are not kept: its save explains its rows.
        let rows = act_rows(Explain::OFF, ctx, &basis.doc, employee.id(), taken)?;
        let p = Period::of(basis.doc.date);
        rows.try_map(|rows| fill_based_on(doc, p, &rows))
    }
}

/// A payment «на підставі» the monthly payroll: its net payments for its month.
impl FromBasis<PayrollAccrual> for SalaryPayment {
    fn from_basis(
        basis: &DocDraft<PayrollAccrual>,
        taken: &Taken,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let p = basis
            .header
            .period
            .unwrap_or_else(|| Period::of(basis.doc.date));
        let rows = accrual_based_rows(
            ctx,
            doc,
            &basis.doc,
            p,
            taken,
            // The traces of a draft «на підставі» are not kept: its save explains its rows.
            Explain::OFF,
            &mut Owed::new(Explain::OFF),
        )?;
        rows.try_map(|rows| fill_based_on(doc, p, &rows))
    }
}

/// A payment «на підставі» the accrual of the first half of a month: its net payments.
impl FromBasis<SalaryAdvance> for SalaryPayment {
    fn from_basis(
        basis: &DocDraft<SalaryAdvance>,
        taken: &Taken,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let p = basis
            .header
            .period
            .unwrap_or_else(|| Period::of(basis.doc.date));
        let rows = accrual_based_rows(
            ctx,
            doc,
            &basis.doc,
            p,
            taken,
            // The traces of a draft «на підставі» are not kept: its save explains its rows.
            Explain::OFF,
            &mut Owed::new(Explain::OFF),
        )?;
        rows.try_map(|rows| fill_based_on(doc, p, &rows))
    }
}

/// A payment «на підставі» a vacation: the vacation pay of the month of its date.
impl FromBasis<Vacation> for SalaryPayment {
    fn from_basis(
        basis: &DocDraft<Vacation>,
        taken: &Taken,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let p = Period::of(basis.doc.date);
        let rows = accrual_based_rows(
            ctx,
            doc,
            &basis.doc,
            p,
            taken,
            // The traces of a draft «на підставі» are not kept: its save explains its rows.
            Explain::OFF,
            &mut Owed::new(Explain::OFF),
        )?;
        rows.try_map(|rows| fill_based_on(doc, p, &rows))
    }
}

/// A payment «на підставі» a dismissal: the compensation and the final pay of the month of its
/// date.
impl FromBasis<Dismissal> for SalaryPayment {
    fn from_basis(
        basis: &DocDraft<Dismissal>,
        taken: &Taken,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let p = Period::of(basis.doc.date);
        let rows = accrual_based_rows(
            ctx,
            doc,
            &basis.doc,
            p,
            taken,
            // The traces of a draft «на підставі» are not kept: its save explains its rows.
            Explain::OFF,
            &mut Owed::new(Explain::OFF),
        )?;
        rows.try_map(|rows| fill_based_on(doc, p, &rows))
    }
}

/// The rows of a payment entered «на підставі» `src`: the unpaid remainder of a civil-law or gig
/// act (what other posted payments of the act have not paid yet; the act withheld the taxes
/// itself), or the net payments of an accrual document.
pub(super) fn based_on_rows(
    ctx: &ReadCtx<'_>,
    doc: &Document,
    src: &Document,
    owed: &mut Owed,
) -> Result<Vec<Filled>> {
    // The same remainder that the factory filled: what the posted payments referring to the source
    // took of it.
    let taken = Taken::of(ctx, engine::typed::AnyDocRef(src.id), &doc.id)?;
    if src.doc_type == GPH_ACT {
        let employee = src
            .header
            .read_req(GphActHeader::F.employee)
            .map(|e| e.id())?;
        return Ok(act_rows(ctx.explain(), ctx, src, employee, &taken)?.into_inner());
    }
    // The monthly payroll and the first-half accrual have a period; a vacation and a dismissal
    // belong to the month of their date.
    let p = doc_period(src)?.unwrap_or_else(|| Period::of(src.date));
    Ok(accrual_based_rows(ctx, doc, src, p, &taken, ctx.explain(), owed)?.into_inner())
}

/// The row of a payment «на підставі» the act `src` of the performer `employee`: the unpaid
/// remainder of the act (what other posted payments of it have not paid yet; the act withheld the
/// taxes itself).
fn act_rows(
    ex: Explain<'_>,
    ctx: &dyn engine::BoundedReads,
    src: &Document,
    employee: Id,
    taken: &Taken,
) -> Result<Remainder<Vec<Filled>>> {
    let account = crate::model::policy::PayrollPolicy::for_org(ctx, &src.org, src.date)?
        .gph_settlement_account
        .code()
        .to_string();
    let advance = crate::payroll::documents::gph_act::advance::taken_by(ctx, src)?;
    taken.rest(|payments| {
        let paid = acts::paid_by_acts_in(ctx, payments)?;
        let none = Paid::default();
        // saturate: an act that no posted payment paid has nothing paid
        let done = paid.get(&src.id).unwrap_or(&none);
        Ok(vec![due::act_row(
            ex, src, employee, account, done, &advance,
        )?])
    })
}

/// The rows of a payment «на підставі» the accrual document `src` of the month `p`: the unpaid
/// remainder of its net payments, that is, the nets less what the posted payments entered on it
/// paid (of any date), by the same function as «Заповнити» ([`due::month_row`]). A net paid in full
/// gives no row.
fn accrual_based_rows(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    src: &Document,
    p: Period,
    taken: &Taken,
    ex: Explain<'_>,
    owed: &mut Owed,
) -> Result<Remainder<Vec<Filled>>> {
    let nets = accrual_nets(ctx, &Kinds::load(ctx)?, src, p, false)?;
    // The nets by employee and settlement account, in their order.
    let mut groups: Vec<Vec<Net>> = Vec::new();
    for n in nets {
        match groups
            .iter_mut()
            .find(|g| g[0].employee == n.employee && g[0].account == n.account)
        {
            Some(g) => g.push(n),
            None => groups.push(vec![n]),
        }
    }
    taken.rest(|payments| {
        let mut out = Vec::new();
        for nets in &groups {
            let (employee, account) = (nets[0].employee, nets[0].account.as_str());
            let mut paid: Vec<PaidBy> = Vec::new();
            for pay in payments
                .iter()
                .filter(|d| d.doc_type == SalaryPayment::CODE)
            {
                for (i, r) in pay.rows(T_PAYMENTS).iter().enumerate() {
                    if pay::employee(r)? == Some(employee)
                        && pay::account(r)? == account
                        && pay::act(r)?.is_none()
                    {
                        due::add_paid(&mut paid, pay, i, r)?;
                    }
                }
            }
            let row = due::month_row(ex, ctx, doc, nets, &paid, owed)?;
            if row.due {
                out.push(row);
            }
        }
        Ok(out)
    })
}

/// Fills a payment «на підставі»: the month it pays and the rows.
fn fill_based_on(doc: &mut Document, p: Period, rows: &[Filled]) -> Result<()> {
    doc.header.write(SalaryPaymentHeader::F.period, p);
    let generated: Vec<Generated> = rows.iter().map(generated).collect();
    fill::merge_into(doc, &PAYMENTS_FILLED, generated)
}
