//! Lines of a statement already entered by hand. As BAS statement processing does, a line is
//! matched with a document already in the books, so the import does not create a second document
//! for the same money (Закон № 996-XIV, ст. 9: an operation is recorded once, on the basis of its
//! primary document).
//!
//! A line is in the books when
//! * a posted document moved the money of the statement's account on the line's booking date (or on
//!   the date of the payment document) in the same direction and for the same amount in the
//!   account's currency: one movement of that amount (a currency purchase writes off the hryvnias
//!   and the commission as two movements, two lines of the statement), or all the movements of one
//!   document on that date that add up to it (a salary payment pays every employee by one bank
//!   transfer);
//! * or, for a salary line of a known employee, a row of a posted «Виплата зарплати» of the date
//!   has that employee and amount (the payment moves the money by one movement for the whole
//!   register, while the bank shows a transfer to each employee's card; see the demo statement of
//!   February, a common bank file);
//! * or a draft «Надходження на банківський рахунок» / «Списання з банківського рахунку» of the
//!   account has the date and the amount.
//!
//! The matching is one to one: a movement (a draft) reflects one line at most, and the movements of
//! the documents found by the import key are taken first. A document of the same counterparty (or
//! with the number of the payment document) is taken before another one; a document of another
//! counterparty, identified by its card or by the ЄДРПОУ code of the line, is never taken.

use std::collections::HashSet;

use crate::documents::money_common::model::BankRequisites;
use engine::cash::MoneyDocView;
use engine::cash::{CashRecord, Holder, REGISTER};
use engine::core_catalogs::CounterpartyData;
use engine::kinds::Employee;
use engine::prelude::*;
use engine::typed::Ref;
use engine::typed::TypedRow;

use super::analysis::AnalyzedLine;
use crate::model::ops::Direction;

/// A movement of the account of the statement.
struct Moved {
    recorder: Id,
    date: Date,
    sign: i8,
    amount: Amount,
    /// The part of the amount already reflected by the salary lines of the employees
    /// ([`Matcher::take_salary_row`]).
    used: Amount,
    taken: bool,
}

/// What is known about a document that may reflect a line: its counterparty (with the ЄДРПОУ
/// code of the card) and the number of the payment document.
struct DocParty {
    counterparty: Option<Id>,
    code: String,
    ext_number: String,
}

/// How well a document fits a line.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    /// Another counterparty: never taken.
    No,
    /// Nothing contradicts.
    Loose,
    /// The same counterparty or the number of the payment document.
    Strong,
}

struct Matcher<'a, 'c> {
    ctx: &'a ReadCtx<'c>,
    moves: Vec<Moved>,
    drafts: Vec<Document>,
    taken_drafts: HashSet<Id>,
    parties: std::collections::HashMap<Id, DocParty>,
    /// The rows of the salary payments among the recorders: employee, amount, taken.
    salary_rows: std::collections::HashMap<Id, Vec<(Id, Amount, bool)>>,
}

fn sign_of(dir: Direction) -> i8 {
    match dir {
        Direction::In => 1,
        Direction::Out => -1,
    }
}

/// The dates a line may be recorded on: the booking date and the date of the payment document.
fn dates_of(line: &AnalyzedLine) -> [Date; 2] {
    [line.date, line.doc.date]
}

impl<'a, 'c> Matcher<'a, 'c> {
    fn load(
        ctx: &'a ReadCtx<'c>,
        org: &Id,
        holder: &Holder,
        lines: &[AnalyzedLine],
    ) -> Result<Option<Self>> {
        let dates: Vec<Date> = lines
            .iter()
            .filter(|l| l.direction.is_some() && l.skip_reason.is_none())
            .flat_map(dates_of)
            .collect();
        let (Some(from), Some(to)) = (dates.iter().min().copied(), dates.iter().max().copied())
        else {
            return Ok(None);
        };
        let moves = ctx
            .movements(
                &MovementQuery::new(REGISTER, *org)
                    .filter(holder.cash_filter())
                    .after(MomentBound::start_of_day(from))
                    .through(MomentBound::end_of_day(to)),
            )?
            .into_iter()
            .map(|m| {
                Ok(Moved {
                    recorder: m.recorder_id,
                    date: m.moment.date,
                    sign: m.sign,
                    amount: m.row.amount(CashRecord::F.cur_amount.name())?,
                    used: Amount::ZERO,
                    taken: false,
                })
            })
            .collect::<Result<_>>()?;
        let mut filter = DocFilter {
            org: Some(*org),
            types: Some(vec!["cash.bank_receipt".into(), "cash.bank_payment".into()]),
            from: Some(from),
            to: Some(to),
            status: Some(DocStatus::Draft),
            include_deleted: Some(false),
            ascending: true,
            ..Default::default()
        };
        filter.where_.push(
            crate::documents::bank_payment::model::BankPaymentHeader::K
                .bank_account
                .is(holder.id),
        );
        let drafts = ctx.all_documents(&filter)?;
        Ok(Some(Matcher {
            ctx,
            moves,
            drafts,
            taken_drafts: HashSet::new(),
            parties: Default::default(),
            salary_rows: Default::default(),
        }))
    }

    fn party(&mut self, doc: &Id) -> Result<&DocParty> {
        if !self.parties.contains_key(doc) {
            let d = self.ctx.document(doc)?;
            // The party of a money document of any module that moves `cash`.
            let counterparty = d.header.read(MoneyDocView::F.counterparty)?.map(|r| r.id());
            let code = match counterparty {
                Some(id) => match self.ctx.catalog_item_opt(&id)? {
                    Some(c) => c.data.read(CounterpartyData::F.edrpou)?,
                    None => None,
                },
                None => None,
            };
            let ext = BankRequisites::F.ext_number;
            // saturate: a document without a bank number (of another module, or not imported) has a
            // blank one
            let ext_number = d.header.read(ext)?.unwrap_or_default();
            let party = DocParty {
                counterparty,
                // saturate: a counterparty without its code shows blank
                code: code.unwrap_or_default(),
                ext_number,
            };
            self.parties.insert(*doc, party);
        }
        Ok(&self.parties[doc])
    }

    fn fit(&mut self, doc: &Id, line: &AnalyzedLine) -> Result<Fit> {
        let line_cp = line.matched.as_ref().and_then(|m| m.counterparty);
        let line_code = line.other().code.trim().to_string();
        let number = line.doc.number.trim().to_string();
        let p = self.party(doc)?;
        if let (Some(a), Some(b)) = (p.counterparty, line_cp) {
            return Ok(if a == b { Fit::Strong } else { Fit::No });
        }
        if !p.code.is_empty() && !line_code.is_empty() && p.code != line_code {
            return Ok(Fit::No);
        }
        if !number.is_empty() && p.ext_number.trim() == number {
            return Ok(Fit::Strong);
        }
        Ok(Fit::Loose)
    }

    /// Takes the movements of `recorder` that reflect a line: one movement of the amount, or
    /// all the open movements of the document on one date that add up to it.
    fn take_movements(&mut self, recorder: Id, dates: &[Date], sign: i8, amount: Amount) -> bool {
        let open = |m: &Moved| {
            !m.taken
                && m.used.is_zero()
                && m.recorder == recorder
                && m.sign == sign
                && dates.contains(&m.date)
        };
        if let Some(m) = self
            .moves
            .iter_mut()
            .find(|m| open(m) && m.amount == amount)
        {
            m.taken = true;
            return true;
        }
        for date in dates {
            let total: Amount = self
                .moves
                .iter()
                .filter(|m| open(m) && m.date == *date)
                .map(|m| m.amount)
                .sum();
            if total == amount {
                for m in self.moves.iter_mut().filter(|m| open(m) && m.date == *date) {
                    m.taken = true;
                }
                return true;
            }
        }
        false
    }

    /// Takes the row for a salary line of `employee`: an untaken row of the employee with that
    /// amount in the `payments` table of `recorder` (a salary payment), where `recorder` has an
    /// open movement on one of `dates` that still has the amount. The row is taken and the amount
    /// is deducted from the movement (a fully used movement counts as taken).
    fn take_salary_row(
        &mut self,
        recorder: Id,
        dates: &[Date],
        sign: i8,
        employee: Ref<Employee>,
        amount: Amount,
    ) -> Result<bool> {
        let rows = match self.salary_rows.entry(recorder) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                // The `payments` rows of employees with their sums: «Виплата зарплати» of the
                // payroll module is recognized by its table, not by its type (the cash module does
                // not name the documents of another module).
                let d = self.ctx.document(&recorder)?;
                let mut paid = Vec::new();
                for r in d.rows("payments") {
                    // A row without its employee pays none of them.
                    if let Some(employee) = r.get_id("employee")? {
                        paid.push((employee, r.get_amount("amount")?, false));
                    }
                }
                e.insert(paid)
            }
        };
        let Some(m) = self.moves.iter_mut().find(|m| {
            !m.taken
                && m.recorder == recorder
                && m.sign == sign
                && dates.contains(&m.date)
                && m.amount - m.used >= amount
        }) else {
            return Ok(false);
        };
        let Some(row) = rows
            .iter_mut()
            .find(|r| !r.2 && r.0 == employee.id() && r.1 == amount)
        else {
            return Ok(false);
        };
        row.2 = true;
        m.used += amount;
        if m.used == m.amount {
            m.taken = true;
        }
        Ok(true)
    }

    /// The documents whose open movements may reflect a line, in the order of the movements.
    fn candidates(&self, dates: &[Date], sign: i8) -> Vec<Id> {
        let mut out: Vec<Id> = Vec::new();
        for m in &self.moves {
            if !m.taken && m.sign == sign && dates.contains(&m.date) && !out.contains(&m.recorder) {
                out.push(m.recorder);
            }
        }
        out
    }

    /// The posted document (or the draft) that reflects a line with at least the fit `min`.
    fn find(&mut self, line: &AnalyzedLine, min: Fit) -> Result<Option<Id>> {
        let Some(dir) = line.direction else {
            return Ok(None);
        };
        let dates = dates_of(line);
        let sign = sign_of(dir);
        let amount = line.doc.amount;
        for recorder in self.candidates(&dates, sign) {
            if self.fit(&recorder, line)? < min {
                continue;
            }
            if self.take_movements(recorder, &dates, sign, amount) {
                return Ok(Some(recorder));
            }
        }
        if let Some(employee) = line
            .matched
            .as_ref()
            .filter(|m| m.kind == "salary")
            .and_then(|m| m.employee)
        {
            for recorder in self.candidates(&dates, sign) {
                if self.fit(&recorder, line)? < min {
                    continue;
                }
                if self.take_salary_row(recorder, &dates, sign, Ref::new(employee), amount)? {
                    return Ok(Some(recorder));
                }
            }
        }
        let doc_type = match dir {
            Direction::In => "cash.bank_receipt",
            Direction::Out => "cash.bank_payment",
        };
        let mut drafts: Vec<Id> = Vec::new();
        for d in &self.drafts {
            if d.doc_type == doc_type
                && !self.taken_drafts.contains(&d.id)
                && dates.contains(&d.date)
                && d.header.read(MoneyDocView::F.amount)? == Some(amount)
            {
                drafts.push(d.id);
            }
        }
        for id in drafts {
            if self.fit(&id, line)? >= min {
                self.taken_drafts.insert(id);
                return Ok(Some(id));
            }
        }
        Ok(None)
    }
}

/// Marks the lines already reflected by a document entered by hand (`duplicate_of`), after the
/// lines found by the import key and the own transfers.
pub(in crate::statement) fn match_entered(
    ctx: &ReadCtx<'_>,
    org: &Id,
    holder: &Holder,
    lines: &mut [AnalyzedLine],
) -> Result<()> {
    let Some(mut m) = Matcher::load(ctx, org, holder, lines)? else {
        return Ok(());
    };
    // The documents found by the import key (or as an own transfer) already reflect their lines, so
    // their movements (drafts) are not free for another line.
    for line in lines.iter() {
        let (Some(doc), Some(dir)) = (line.duplicate_of, line.direction) else {
            continue;
        };
        if !m.take_movements(doc, &dates_of(line), sign_of(dir), line.doc.amount) {
            m.taken_drafts.insert(doc);
        }
    }
    for min in [Fit::Strong, Fit::Loose] {
        for line in lines.iter_mut() {
            if line.duplicate_of.is_some() || line.skip_reason.is_some() {
                continue;
            }
            line.duplicate_of = m.find(line, min)?;
        }
    }
    Ok(())
}
