//! The acts a payment pays: what other posted payments have paid by each act, the obvious duplicate
//! of an act paid in full and the payment beyond the rest of an act.

use std::collections::HashMap;

use crate::payroll::documents::gph_act::GphActHeader;
use engine::prelude::*;
use engine::typed::{AnyDocRef, TypedRow};

use super::due::{self, PaidBy};
use super::{GPH_ACT, PAYMENT_DOC, PaymentLine, T_PAYMENTS, pay, person_name, row_act};
use crate::domain::text::fmt_amount;

/// What posted payments have paid by an act: the net and the numbers of the payments.
#[derive(Default)]
pub(crate) struct Paid {
    pub(crate) amount: Amount,
    pub(crate) numbers: Vec<String>,
    /// The same by payment (the operands of the explanations).
    pub(crate) by: Vec<PaidBy>,
}

/// The posted payments of `org` of any date, except `exclude`, by the acts they pay (the rows of
/// [`Settled::paid`]). They are not cut by the date of the act, since a payment pays its act
/// whatever its date. Otherwise «на підставі» would offer the act again, the control of a second
/// payment and the overpayment warning would not see it, and the act would be paid twice.
pub(crate) fn paid_by_acts(
    ctx: &dyn PostingReads,
    org: &Id,
    exclude: Option<AnyDocRef>,
) -> Result<HashMap<Id, Paid>> {
    let filter = DocFilter {
        org: Some(*org),
        types: Some(vec![PAYMENT_DOC.into()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ..Default::default()
    };
    let payments = ctx.all_documents(&filter)?;
    let payments: Vec<Document> = payments
        .into_iter()
        .filter(|p| exclude.is_none_or(|x| x.id() != p.id))
        .collect();
    paid_by_acts_in(ctx, &payments)
}

/// What the posted payments `payments` paid of each act (their rows that pay an act, by its field
/// or by the base document of a one-row payment). This is the one count used by «Заповнити» for the
/// month ([`paid_by_acts`]) and by a payment «на підставі» an act (the payments that took from it,
/// `engine::typed::Taken`).
pub(crate) fn paid_by_acts_in(
    ctx: &dyn engine::BoundedReads,
    payments: &[Document],
) -> Result<HashMap<Id, Paid>> {
    let mut out: HashMap<Id, Paid> = HashMap::new();
    for p in payments.iter().filter(|p| p.doc_type == PAYMENT_DOC) {
        for (i, row) in p.rows(T_PAYMENTS).iter().enumerate() {
            let Some(act) = row_act(ctx, p, row)? else {
                continue;
            };
            let paid = out.entry(act).or_default();
            paid.amount += pay::amount(row, PaymentLine::F.amount)?;
            if !paid.numbers.contains(&p.number) {
                paid.numbers.push(p.number.clone());
            }
            due::add_paid(&mut paid.by, p, i, row)?;
        }
    }
    Ok(out)
}

/// The acts paid by the rows of `doc` (row index → act).
pub(super) fn acts_of(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Vec<(usize, Document)>> {
    let mut out = Vec::new();
    for (i, row) in doc.rows(T_PAYMENTS).iter().enumerate() {
        if let Some(id) = row_act(ctx, doc, row)?
            && let Some(act) = ctx.document_opt(&id)?
            && act.doc_type == GPH_ACT
        {
            out.push((i, act));
        }
    }
    Ok(out)
}

pub(super) fn act_title(act: &Document) -> String {
    format!(
        "акт {} від {}",
        act.number,
        kernel::format_date_ua(act.date)
    )
}

/// What is settled of a posted act: the one definition of «виплачено за актом», so the save of a
/// payment ([`act_overpaid`]) and the rule `payroll.act_paid_within_act` judge the same numbers. It
/// holds the act's «До виплати», the net of the advances paid before it that it takes
/// (`payroll.gph_act::advance`), and what the rows of the posted payments that pay it (`row_act`,
/// of any date) paid.
pub(crate) struct Settled {
    pub(crate) to_pay: Amount,
    pub(crate) advance: Amount,
    pub(crate) paid: Amount,
}

impl Settled {
    /// The act `act` with what the posted payments paid by it, according to `paid`.
    pub(crate) fn of(
        ctx: &dyn engine::PostingReads,
        act: &Document,
        paid: Option<&Paid>,
        advances: &mut crate::payroll::documents::gph_act::advance::Allocations,
    ) -> Result<Settled> {
        Ok(Settled {
            to_pay: act
                .header
                .read(GphActHeader::F.to_pay)
                .map(Option::unwrap_or_default)?,
            advance: advances.act(ctx, act)?.net(),
            // saturate: an optional value that was not entered means none (0 / empty), as the form
            // shows it
            paid: paid.map_or(Amount::ZERO, |p| p.amount),
        })
    }

    /// What is left to pay by the act: «До виплати» less the advance it takes and what is paid. A
    /// negative value means the act is overpaid.
    pub(crate) fn rest(&self) -> Amount {
        self.to_pay - self.advance - self.paid
    }

    /// How the rest is made up: «до виплати 63 000,00, зараховано аванс …, уже виплачено …
    /// документом …».
    fn breakdown(&self, numbers: &[String]) -> String {
        let mut parts = vec![format!("до виплати {}", fmt_amount(self.to_pay))];
        if self.advance.is_positive() {
            parts.push(format!(
                "зараховано аванс до акта {}",
                fmt_amount(self.advance)
            ));
        }
        if self.paid.is_positive() {
            parts.push(format!(
                "уже виплачено {} {} {}",
                fmt_amount(self.paid),
                if numbers.len() > 1 {
                    "документами"
                } else {
                    "документом"
                },
                numbers.join(", ")
            ));
        }
        parts.join(", ")
    }
}

/// An act the rows of a payment pay beyond its rest.
pub(super) struct Overpaid {
    /// The row where the rows of the act pass the rest.
    pub(super) row: usize,
    /// The first row of the act.
    pub(super) first: usize,
    pub(super) act: Document,
    pub(super) settled: Settled,
    /// The numbers of the other posted payments of the act.
    pub(super) numbers: Vec<String>,
    /// What the rows of the payment pay by the act.
    pub(super) this: Amount,
}

impl Overpaid {
    /// The act is paid in full by other posted payments: a second payment (an obvious
    /// duplicate).
    fn duplicate(&self) -> bool {
        let due = self.settled.to_pay - self.settled.advance;
        due.is_positive() && self.settled.paid >= due
    }

    /// The text under «Сума» of the row: what is left to pay by the act and what to do with the
    /// rest of the money («сума виплат за актом не більша за акт»).
    fn message(&self, ctx: &dyn engine::BoundedReads) -> Result<String> {
        let rest = self.settled.rest().max(Amount::ZERO);
        let fix = if rest.is_positive() {
            format!("зменште суму до {} грн", fmt_amount(rest))
        } else {
            "приберіть рядок".to_string()
        };
        Ok(format!(
            "Виплати, рядок {}: за {} ({}) лишилося виплатити {} грн ({}), а виплачується {} грн — переплата {} грн. Виплата за актом не може перевищувати суму акта до виплати: {fix}. Більшу суму (аванс за наступним актом, іншу виплату) введіть окремим рядком без акта або окремим документом без підстави",
            self.row + 1,
            act_title(&self.act),
            person_name(
                ctx,
                self.act
                    .header
                    .read(GphActHeader::F.employee)
                    .map(|e| e.map(|r| r.id()))?
            )?,
            fmt_amount(rest),
            self.settled.breakdown(&self.numbers),
            fmt_amount(self.this),
            fmt_amount(self.this - rest),
        ))
    }
}

/// The acts that the rows of `doc` pay beyond what is left to pay by them ([`Settled::rest`], which
/// counts the other posted payments of the act and the advance it takes).
pub(super) fn act_overpaid(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Overpaid>> {
    let acts = acts_of(ctx, doc)?;
    if acts.is_empty() {
        return Ok(Vec::new());
    }
    let paid = paid_by_acts(ctx, &doc.org, Some(AnyDocRef(doc.id)))?;
    let mut advances = crate::payroll::documents::gph_act::advance::Allocations::default();
    let mut out: Vec<Overpaid> = Vec::new();
    let mut seen: Vec<Id> = Vec::new();
    for (first, act) in &acts {
        if seen.contains(&act.id) {
            continue;
        }
        seen.push(act.id);
        let p = paid.get(&act.id);
        let settled = Settled::of(ctx, act, p, &mut advances)?;
        let rest = settled.rest();
        let mut this = Amount::ZERO;
        let mut over = None;
        for (i, _) in acts.iter().filter(|(_, a)| a.id == act.id) {
            this += pay::amount(&doc.rows(T_PAYMENTS)[*i], PaymentLine::F.amount)?;
            if over.is_none() && this > rest {
                over = Some(*i);
            }
        }
        if let Some(row) = over {
            out.push(Overpaid {
                row,
                first: *first,
                act: act.clone(),
                settled,
                // saturate: an optional value that was not entered means none (0 / empty), as the form
                // shows it
                numbers: p.map(|p| p.numbers.clone()).unwrap_or_default(),
                this,
            });
        }
    }
    Ok(out)
}

/// «Сума виплат за актом не більша за акт» (by design): posting rejects a payment that pays an act
/// beyond its remaining amount. The error goes under «Акт» of the row when other posted payments
/// have paid the act in full (a second payment), and under «Сума» otherwise. The rule
/// `payroll.act_paid_within_act` guards the same sum in the books.
pub(super) fn act_errors(
    ctx: &dyn engine::PostingReads,
    doc: &Document,
) -> Result<Vec<FieldError>> {
    let mut errors = Vec::new();
    for o in act_overpaid(ctx, doc)? {
        if o.duplicate() {
            errors.push(FieldError::new(
                format!("{T_PAYMENTS}[{}].act", o.first),
                format!(
                    "Виплати, рядок {}: {} ({}) уже виплачено документом {} — {} грн. Це повторна виплата: приберіть рядок",
                    o.first + 1,
                    act_title(&o.act),
                    person_name(ctx, o.act.header.read(GphActHeader::F.employee).map(|e| e.map(|r| r.id()))?)?,
                    o.numbers.join(", "),
                    fmt_amount(o.settled.paid)
                ),
            ));
        } else {
            errors.push(FieldError::new(
                format!("{T_PAYMENTS}[{}].amount", o.row),
                o.message(ctx)?,
            ));
        }
    }
    Ok(errors)
}
