//! What a payment fills, with the trace of every number (rule `payroll.payment_due`,
//! [`crate::payroll::explain::payments`]). The rows of «Заповнити» ([`super::fill`]) and of a
//! payment entered «на підставі» ([`super::SalaryPayment`]'s `new_draft`) are built here, and the
//! same functions explain them again on saving ([`explain_filled`], origin `FILL`). One arithmetic
//! gives both the row and its trace: outside saving, the plain fill runs with the recording off
//! ([`Explain::OFF`]), and the numbers are the same (`amount = due − paid`,
//! `rest of an act = max(toPay − paid, 0)`).
//!
//! * The net of an accrual document for an employee and a settlement account (accrued − PDFO −
//!   military levy − deductions (on 661)) is a nested trace of `payroll.net_pay` under the key
//!   `due`; its operands are the fields of that document ([`Net`]).
//! * An act's net less the advance paid before it and taken by it: operands `advancePaid` with the
//!   reason `PAYMENT_ADVANCE_OFFSET`.
//! * What other posted payments paid: one operand `paidBefore` per payment (pointing at its row, if
//!   there is just one) with the reason `PAYMENT_PAID_BEFORE` ([`PaidBy`]).
//! * What the organization still owes the employee on 661 / 663 before the payment (the register
//!   `payroll.settlements`, the mirror of the account), less what the rows filled before took of it
//!   ([`Owed`]), does **not** cap the row: a smaller balance means a payment without a month or a
//!   debt of the employee for other months, and a debt is withheld only by an order of the
//!   employer, within 20 % and within a month (КЗпП ст. 127 ч. 1, ч. 2 п. 1, ст. 128 ч. 1). The row
//!   gets the warning reason `PAYMENT_BALANCE_SHORT`, and the document gets a warning.
//! * Nothing to pay (`PAYMENT_NOTHING_DUE`): «Заповнити» leaves the row out; the trace explains a
//!   row typed by hand as «не відтворюється» with 0,00.

use std::collections::{HashMap, HashSet};

use crate::payroll::documents::gph_act::GphActHeader;
use engine::explain::{Explain, Subject};
use engine::prelude::*;
use engine::typed::{AnyDocRef, Ref, TypedRow};
use kernel::trace::{Calc, DocRef, Reason, Source, Trace, Val};

use super::{Paid, PaymentLine, T_PAYMENTS, before, pay};
use crate::payroll::domain::rules;
use crate::payroll::explain::payments::{PAYMENT_DUE, reasons as r};
use crate::payroll::explain::taxes::NET_PAY;
use crate::payroll::registers::payroll_settlements::SETTLEMENTS;

/// A document as the source of an operand: the stored version that was read.
pub(super) fn doc_ref(d: &Document) -> DocRef {
    DocRef::new(d.id, d.doc_type.clone(), d.number.clone(), d.date).version(d.version)
}

/// The net of one employee and settlement account in an accrual document (the monthly payroll,
/// a separate accrual of the month): accrued − PDFO − military levy − deductions (on 661 only).
#[derive(Debug, Clone)]
pub(super) struct Net {
    pub employee: Id,
    pub account: String,
    pub net: Amount,
    gross: Amount,
    pdfo: Amount,
    military_levy: Amount,
    deductions: Amount,
    doc: DocRef,
    /// The row of the document's `taxes` table.
    row: usize,
    /// Which of the four amounts is the field of that row (the source then names the field). The
    /// split by settlement account gives only a part of a field, so the source is then the document
    /// as a whole.
    fields: [bool; 4],
}

/// The fields of the `taxes` row that the four amounts of a [`Net`] come from.
const NET_FIELDS: [&str; 4] = ["accrued", "pdfo", "militaryLevy", "deductions"];

impl Net {
    #[expect(
        clippy::too_many_arguments,
        reason = "the separate inputs of one step, kept from before X1; grouping them is a separate refactor"
    )]
    pub fn new(
        src: &Document,
        row: usize,
        t: &Row,
        employee: Id,
        account: String,
        gross: Amount,
        pdfo: Amount,
        military_levy: Amount,
        deductions: Amount,
    ) -> Result<Net> {
        let amounts = [gross, pdfo, military_levy, deductions];
        let mut fields = [false; 4];
        for ((field, name), amount) in fields.iter_mut().zip(NET_FIELDS).zip(amounts) {
            *field = t.get_amount(name)? == amount;
        }
        Ok(Net {
            employee,
            account,
            net: gross - pdfo - military_levy - deductions,
            gross,
            pdfo,
            military_levy,
            deductions,
            doc: doc_ref(src),
            row,
            fields,
        })
    }

    /// The net as a calculation (rule `payroll.net_pay`): the amounts that are zero are left out,
    /// the order is that of [`Net::new`].
    fn net_t(&self, c: &mut Calc) -> Val {
        let codes = ["accrued", "pdfo", "militaryLevy", "deductions"];
        let amounts = [self.gross, self.pdfo, self.military_levy, self.deductions];
        let mut v: Option<Val> = None;
        for k in 0..4 {
            let source = || {
                if self.fields[k] {
                    Source::document_field(
                        self.doc.clone(),
                        format!("taxes/{}/{}", self.row, NET_FIELDS[k]),
                    )
                } else {
                    Source::document(self.doc.clone())
                }
            };
            let x = c.amount(codes[k], amounts[k], source);
            v = Some(match v {
                None => x,
                Some(acc) => c.sub_nonzero(&acc, &x),
            });
        }
        v.unwrap_or_else(|| rules::zero_t(c))
    }

    /// The net as the nested trace `due` of a calculation.
    fn child_t(&self, c: &mut Calc) -> Val {
        let mut n = c.nested();
        let v = self.net_t(&mut n);
        c.child("due", n.finish(NET_PAY, &v), &v)
    }
}

/// What one posted payment paid: the net and its rows.
#[derive(Debug, Clone)]
pub(crate) struct PaidBy {
    pub doc: DocRef,
    pub amount: Amount,
    pub rows: Vec<usize>,
}

/// Adds the row `i` of the payment `p` to the payments of `by`.
pub(super) fn add_paid(by: &mut Vec<PaidBy>, p: &Document, i: usize, row: &Row) -> Result<()> {
    let amount = pay::amount(row, PaymentLine::F.amount)?;
    match by.iter_mut().find(|b| b.doc.id == p.id) {
        Some(b) => {
            b.amount += amount;
            b.rows.push(i);
        }
        None => by.push(PaidBy {
            doc: doc_ref(p),
            amount,
            rows: vec![i],
        }),
    }
    Ok(())
}

/// What the payments of `by` paid of `field`, as operands `code` (one per payment, pointing at its
/// row if there is just one; zero ones are left out), and their sum; `None` means nothing was paid.
fn paid_t(
    c: &mut Calc,
    code: &'static str,
    by: &[PaidBy],
    field: &'static str,
    value: impl Fn(&PaidBy) -> Amount,
) -> Option<Val> {
    let items: Vec<Val> = by
        .iter()
        .filter(|b| !value(b).is_zero())
        .map(|b| {
            c.amount(code, value(b), || match b.rows.as_slice() {
                [i] => Source::document_field(b.doc.clone(), format!("{T_PAYMENTS}/{i}/{field}")),
                _ => Source::document(b.doc.clone()),
            })
        })
        .collect();
    match items.len() {
        0 => None,
        1 => items.into_iter().next(),
        _ => Some(c.sum(&items)),
    }
}

/// `due − paid` with the reason `reason`; `due` when nothing was paid.
fn rest_t(c: &mut Calc, due: &Val, paid: Option<Val>, reason: Reason) -> Val {
    match paid {
        None => due.clone(),
        Some(p) => {
            let v = c.sub(due, &p);
            c.because(v, reason)
        }
    }
}

/// `v`, or 0 with the reason `PAYMENT_NOTHING_DUE` when there is nothing to pay (`max(v, 0)`, added
/// as a node only if it changes the value).
fn nothing_due_t(c: &mut Calc, v: Val) -> Val {
    if v.is_positive() {
        return v;
    }
    let reason = Reason::new(r::PAYMENT_NOTHING_DUE).param("rest", v.amount());
    let v = rules::non_negative_t(c, &v);
    c.because(v, reason)
}

/// What the organization still owes the employees on the settlement accounts before the payment
/// (the credit balance of 661 / 663 by employee), less what the rows filled before took of it. It
/// only explains a row (the note `PAYMENT_BALANCE_SHORT`; the row is not cut, its number stays the
/// remaining amount), so it is read only while the explanation is recorded.
pub(super) struct Owed {
    /// Whether the explanation is recorded ([`Explain::is_on`]).
    on: bool,
    /// (employee, account) → the balance before the payment, what is left of it, the rows that
    /// took of it.
    cache: HashMap<(Id, String), (Amount, Amount, usize)>,
}

impl Owed {
    pub fn new(ex: Explain<'_>) -> Owed {
        Owed {
            on: ex.is_on(),
            cache: HashMap::new(),
        }
    }

    /// What is still owed to `emp` on `account`. `None` means the explanation is not recorded, so
    /// nothing is read.
    pub fn left(
        &mut self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        emp: Id,
        account: &str,
    ) -> Result<Option<Amount>> {
        if !self.on {
            return Ok(None);
        }
        if let Some((_, left, _)) = self.cache.get(&(emp, account.to_string())) {
            return Ok(Some(*left));
        }
        // Reads one object of the account by its key.
        let v = -ctx.account_net_of(&doc.org, &SubcontoKey::new(account, emp), before(doc))?;
        self.cache.insert((emp, account.to_string()), (v, v, 0));
        Ok(Some(v))
    }

    /// A row took of what is owed: `left` is left.
    pub fn set(&mut self, emp: Id, account: &str, left: Amount) {
        if let Some(e) = self.cache.get_mut(&(emp, account.to_string())) {
            e.1 = left;
            e.2 += 1;
        }
    }

    /// Adds the warning reason `PAYMENT_BALANCE_SHORT` when less is owed on the account than
    /// `rest`. The row is not cut: the number stays `rest`.
    fn short_note(&self, c: &mut Calc, rest: &Val, emp: Id, account: &str) {
        // No balance was read (the explanation of «на підставі» rows), so there is nothing to
        // compare with.
        let Some(&(_, left, _)) = self.cache.get(&(emp, account.to_string())) else {
            return;
        };
        if !rest.is_positive() || left >= rest.amount() {
            return;
        }
        c.note(|| {
            Reason::new(r::PAYMENT_BALANCE_SHORT)
                .param("rest", rest.amount())
                .param("balance", left)
                .param("short", rest.amount() - left)
        });
    }
}

/// A row a payment fills, with the traces of its numbers.
#[derive(Debug, Clone)]
pub(super) struct Filled {
    pub employee: Id,
    pub account: String,
    pub act: Option<Id>,
    pub amount: Amount,
    /// Whether there is something to pay: «Заповнити» leaves out a row with nothing to pay.
    pub due: bool,
    /// The trace of `amount` (while the recording is on). A row of an act carries no taxes: the
    /// act withheld them on its date.
    trace: Option<Trace>,
}

impl Filled {
    /// The row of the table `payments`.
    pub fn row(&self) -> Row {
        let f = PaymentLine::F;
        let mut r = Row::new();
        r.write(f.employee, Ref::new(self.employee));
        pay::set_account(&mut r, &self.account);
        r.write(f.amount, self.amount);
        r.write_opt(f.act, self.act.map(engine::typed::Link::new));
        r
    }

    fn is(&self, emp: Ref<engine::kinds::Employee>, account: &str, act: Option<AnyDocRef>) -> bool {
        self.employee == emp.id() && self.account == account && self.act == act.map(|a| a.id())
    }
}

/// The unpaid remainder of a posted act (`account` is the settlement account of the policy): the
/// net `toPay − paid`. The act withheld the PDFO and the military levy of the fee itself on its
/// date (ПКУ пп. 168.1.1, 168.1.5), so the row pays only the net.
pub(super) fn act_row(
    ex: Explain<'_>,
    act: &Document,
    employee: Id,
    account: String,
    done: &Paid,
    advance: &crate::payroll::documents::gph_act::advance::Taken,
) -> Result<Filled> {
    let to_pay = act
        .header
        .read(GphActHeader::F.to_pay)
        .map(Option::unwrap_or_default)?;
    let raw = to_pay - advance.net() - done.amount;
    let mut c = ex.calc();
    let due = c.amount("actToPay", to_pay, || {
        Source::document_field(doc_ref(act), "toPay")
    });
    // The advance paid to the performer before the act and taken by it.
    let due = if advance.net().is_zero() {
        due
    } else {
        let items: Vec<Val> = advance
            .from
            .iter()
            .filter(|(_, _, parts)| !parts[0].is_zero())
            .map(|(p, row, parts)| {
                c.amount("advancePaid", parts[0], || {
                    Source::document_field(doc_ref(p), format!("{T_PAYMENTS}/{row}/amount"))
                })
            })
            .collect();
        let a = match items.len() {
            1 => items[0].clone(),
            _ => c.sum(&items),
        };
        let v = c.sub(&due, &a);
        c.because(
            v,
            Reason::new(r::PAYMENT_ADVANCE_OFFSET).param("advance", advance.net()),
        )
    };
    let paid = paid_t(&mut c, "paidBefore", &done.by, "amount", |b| b.amount);
    let reason = Reason::new(r::PAYMENT_PAID_BEFORE)
        .param("due", to_pay)
        .param("paid", done.amount);
    let v = rest_t(&mut c, &due, paid, reason);
    let v = nothing_due_t(&mut c, v);
    let amount = v.amount();
    debug_assert_eq!(amount, raw.max(Amount::ZERO));
    Ok(Filled {
        employee,
        account,
        act: Some(act.id),
        amount,
        due: raw.is_positive(),
        trace: c.finish(PAYMENT_DUE, &v),
    })
}

/// The row of the month for an employee and a settlement account: the net to pay from the accrual
/// documents of the month, less what the other posted payments for the month paid. What is still
/// owed on the account (`owed`, which the row then takes) does not cap it; if less is owed, the row
/// gets the warning reason `PAYMENT_BALANCE_SHORT`.
pub(super) fn month_row(
    ex: Explain<'_>,
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    nets: &[Net],
    paid_by: &[PaidBy],
    owed: &mut Owed,
) -> Result<Filled> {
    let (employee, account) = (nets[0].employee, nets[0].account.clone());
    let due: Amount = nets.iter().map(|n| n.net).sum();
    let paid: Amount = paid_by.iter().map(|b| b.amount).sum();
    let left = owed.left(ctx, doc, employee, &account)?;
    let raw = due - paid;
    let mut c = ex.calc();
    let dues: Vec<Val> = nets.iter().map(|n| n.child_t(&mut c)).collect();
    let due_v = match dues.len() {
        1 => dues[0].clone(),
        _ => c.sum(&dues),
    };
    let paid_v = paid_t(&mut c, "paidBefore", paid_by, "amount", |b| b.amount);
    let reason = Reason::new(r::PAYMENT_PAID_BEFORE)
        .param("due", due)
        .param("paid", paid);
    let rest = rest_t(&mut c, &due_v, paid_v, reason);
    owed.short_note(&mut c, &rest, employee, &account);
    let v = nothing_due_t(&mut c, rest);
    debug_assert_eq!(v.amount(), raw.max(Amount::ZERO));
    let due_now = raw.is_positive();
    if due_now && let Some(left) = left {
        owed.set(employee, &account, left - raw);
    }
    Ok(Filled {
        employee,
        account,
        act: None,
        amount: v.amount(),
        due: due_now,
        trace: c.finish(PAYMENT_DUE, &v),
    })
}

/// The salary for a month before the start of accounting that is still to be paid to one employee:
/// the credit balance of 661 on the eve of the start (the opening balance) less the 661 rows of the
/// other posted payments for the months before the start.
pub(super) struct Opening {
    pub employee: Id,
    pub balance: Amount,
    pub paid: Vec<PaidBy>,
    /// The start of accounting.
    pub start: Date,
}

/// The row of an employee's opening salary. If less is still owed on 661, it gets the warning
/// reason `PAYMENT_BALANCE_SHORT`; the row is not cut.
pub(super) fn opening_row(
    ex: Explain<'_>,
    ctx: &dyn PostingReads,
    doc: &Document,
    o: &Opening,
    owed: &mut Owed,
) -> Result<Filled> {
    let paid: Amount = o.paid.iter().map(|b| b.amount).sum();
    let rest = o.balance - paid;
    let left = if rest.is_positive() {
        owed.left(ctx, doc, o.employee, engine::acc::WAGES.code())?
    } else {
        None
    };
    let raw = rest;
    let mut c = ex.calc();
    // saturate: calendar arithmetic on a date the program accepts (kernel::MIN_YEAR…MAX_YEAR)
    // cannot fail; the fallback is never taken
    let eve = o.start.pred_opt().unwrap_or(o.start);
    let b = c.amount("openingBalance", o.balance, || {
        Source::register(SETTLEMENTS)
            .filter("employee", o.employee)
            .filter("account", engine::acc::WAGES.code())
            .through(eve)
    });
    c.note(Reason::new(r::PAYMENT_OPENING_BALANCE).param("start", o.start));
    let paid_v = paid_t(&mut c, "paidBefore", &o.paid, "amount", |b| b.amount);
    let reason = Reason::new(r::PAYMENT_PAID_BEFORE)
        .param("due", o.balance)
        .param("paid", paid);
    let v = rest_t(&mut c, &b, paid_v, reason);
    if left.is_some() {
        owed.short_note(&mut c, &v, o.employee, engine::acc::WAGES.code());
    }
    let v = nothing_due_t(&mut c, v);
    debug_assert_eq!(v.amount(), raw.max(Amount::ZERO));
    let due_now = raw.is_positive();
    if let Some(l) = left
        && due_now
    {
        owed.set(o.employee, engine::acc::WAGES.code(), l - raw);
    }
    Ok(Filled {
        employee: o.employee,
        account: engine::acc::WAGES.code().into(),
        act: None,
        amount: v.amount(),
        due: due_now,
        trace: c.finish(PAYMENT_DUE, &v),
    })
}

/// The filled values of a payment (`DocumentType::explain_filled`, origin `FILL`). The rows of the
/// source it was entered «на підставі» and of «Заповнити» for its month (`sets`, in this order)
/// produce the document's rows again, by employee, settlement account and act. A value takes the
/// trace of the first set that gives it, or else of the first set that has the row: a value changed
/// by hand is stored as «не відтворюється» with the number from the filling. Rows that nobody fills
/// (typed by hand) are not explained, and neither is a second row with the same key.
pub(super) fn put_traces(ex: Explain<'_>, doc: &Document, sets: &[Vec<Filled>]) -> Result<()> {
    let mut seen = HashSet::new();
    for (i, row) in doc.rows(T_PAYMENTS).iter().enumerate() {
        let Some(emp) = pay::employee(row)? else {
            continue;
        };
        let account = pay::account(row)?;
        let act = pay::act(row)?;
        if !seen.insert((emp, account.clone(), act)) {
            continue;
        }
        let found: Vec<&Filled> = sets
            .iter()
            .filter_map(|s| {
                s.iter()
                    .find(|f| f.is(Ref::new(emp), &account, act.map(AnyDocRef)))
            })
            .collect();
        let value = pay::amount(row, PaymentLine::F.amount)?;
        let pick = found
            .iter()
            .find(|f| f.amount == value)
            .or_else(|| found.first());
        if let Some(f) = pick {
            ex.put(|| Subject::cell(T_PAYMENTS, i, "amount"), f.trace.clone());
        }
    }
    Ok(())
}
