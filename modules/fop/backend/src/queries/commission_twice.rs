//! The income of a commission agent's sale recorded twice: the calculator `fop.commission_income`
//! books the fee the agent withheld and the proceeds settled by an offset, and a base kept
//! before it may already hold the same income in a record made by hand (`fop.income_entry`). The
//! program deletes no record of the accountant: it names the record, its amount and what to do.
//!
//! And the opposite: a base of an earlier release whose periods were closed or declared before the
//! update. The program does not change them, so the income that nobody entered by hand is named
//! ([`missed`]).

use engine::format;
use engine::kinds::Counterparty;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{FieldSet, Kind, Ref, RegisterRecord};

use crate::calculators::commission_income::{self, CALC};
use crate::documents::fop_income_entry::{IncomeEntry, IncomeEntryHeader, IncomeEntryKind};
use crate::domain::commission_income::Part;
use crate::model::status::Timeline;
use crate::registers::fop_income::IncomeKind;
use crate::registers::fop_income_src::{INCOME_SRC, IncomeSrcRecord};
use crate::rules::notices::FopNotice;

/// The income the calculator booked on one document, VAT included.
struct Booked {
    document: Id,
    date: Date,
    agent: Option<Ref<Counterparty>>,
    fee: Amount,
    offset: Amount,
    vat: Amount,
}

impl Booked {
    fn total(&self) -> Amount {
        self.fee + self.offset
    }

    /// Whether `amount` is the fee, the offset or both, with VAT or without it.
    fn is(&self, amount: Amount) -> bool {
        [self.fee, self.offset, self.total(), self.total() - self.vat].contains(&amount)
    }
}

/// A record made by hand.
struct ByHand {
    document: Id,
    date: Date,
    agent: Option<Ref<Counterparty>>,
    amount: Amount,
}

/// The quarter of a date, the shortest period of a declaration of the single tax.
fn quarter(d: Date) -> (i32, u32) {
    use chrono::Datelike;
    (d.year(), d.month0() / 3)
}

/// Whether the record may be the income `b`: the same agent in the same quarter, or the same amount
/// in the year (the agent of the record is the same one or not named).
fn same_income(r: &ByHand, b: &Booked) -> bool {
    let same_agent = r.agent.is_some() && r.agent == b.agent;
    (same_agent && quarter(r.date) == quarter(b.date))
        || ((same_agent || r.agent.is_none()) && b.is(r.amount))
}

/// The warnings of the records made by hand dated `from..=to` that may repeat the income the
/// calculator booked in their years. A record taken back by «Коригування» of the same amount says
/// nothing any more.
pub fn notices(ctx: &ReadCtx<'_>, org: &Id, from: Date, to: Date) -> Result<Vec<Notice>> {
    let (first, last) = (
        kernel::Year::of(from).first_day(),
        kernel::Year::of(to).last_day(),
    );
    let mut out = missed(ctx, org, from, to)?;
    let booked = booked(ctx, org, first, last)?;
    if booked.is_empty() {
        return Ok(out);
    }
    let (records, mut corrections) = by_hand(ctx, org, first, last)?;
    for r in records {
        let year = kernel::Year::of(r.date);
        let mut same: Vec<&Booked> = booked
            .iter()
            .filter(|b| kernel::Year::of(b.date) == year && same_income(&r, b))
            .collect();
        // The document of the same amount alone, when there is one.
        if same.iter().any(|b| b.is(r.amount)) {
            same.retain(|b| b.is(r.amount));
        }
        if same.is_empty() {
            continue;
        }
        if let Some(i) = corrections
            .iter()
            .position(|c| c.amount == r.amount && (c.agent.is_none() || c.agent == r.agent))
        {
            corrections.remove(i);
            continue;
        }
        if r.date < from || r.date > to {
            continue;
        }
        let mut by_program = Vec::with_capacity(same.len());
        for b in same {
            by_program.push(format!(
                "{} грн за документом «{}»",
                format::amount(b.total()),
                title(ctx, &b.document)?
            ));
        }
        out.push(
            Notice::new(
                FopNotice::CommissionIncomeTwice,
                format!(
                    "Дохід може бути враховано двічі: «{}» на {} грн, а програма вже внесла до книги доходів {}",
                    title(ctx, &r.document)?,
                    format::amount(r.amount),
                    by_program.join(", ")
                ),
            )
            .cause("Утриману комісіонером винагороду й виручку, зараховану взаємозаліком, програма вносить до книги доходів сама за розрахунками договору комісії (п. 292.1, 292.6 ПКУ)")
            .link(Link::Document { id: r.document }),
        );
    }
    Ok(out)
}

fn title(ctx: &ReadCtx<'_>, document: &Id) -> Result<String> {
    // saturate: a document without a title (deleted) shows blank
    Ok(ctx.document_title(document)?.unwrap_or_default())
}

/// The income of the periods closed or declared before the update that neither the program booked nor
/// the accountant entered by hand, dated `from..=to`: its document, its amount and what to do.
fn missed(ctx: &ReadCtx<'_>, org: &Id, from: Date, to: Date) -> Result<Vec<Notice>> {
    let Some(kept) = commission_income::former_rule_through(ctx, org)? else {
        return Ok(Vec::new());
    };
    if from > kept {
        return Ok(Vec::new());
    }
    let until = to.min(kept);
    let (t, kind) = (
        Timeline::load(ctx, org)?,
        crate::model::status::org_kind(ctx, org)?,
    );
    let mut income: Vec<Booked> = Vec::new();
    for (agent, contract) in commission_income::deals(ctx, org, until)? {
        for row in commission_income::deal_income(ctx, org, agent, contract)? {
            let date = row.at.moment.date;
            if date < from
                || date > until
                || !t
                    .on(date)
                    .is_some_and(|s| s.value().commission_income(kind))
            {
                continue;
            }
            add(
                &mut income,
                (row.at.recorder_id, date, Some(agent)),
                row.part,
                row.gross,
                row.vat,
            );
        }
    }
    if income.is_empty() {
        return Ok(Vec::new());
    }
    let (records, _) = by_hand(
        ctx,
        org,
        kernel::Year::of(from).first_day(),
        kernel::Year::of(until).last_day(),
    )?;
    let mut out = Vec::new();
    for b in income {
        if records
            .iter()
            .any(|r| kernel::Year::of(r.date) == kernel::Year::of(b.date) && same_income(r, &b))
        {
            continue;
        }
        out.push(
            Notice::new(
                FopNotice::CommissionIncomeBeforeUpdate,
                format!(
                    "У книзі доходів немає {} грн за документом «{}» ({}): період закрито чи задекларовано до оновлення програми, тож вона його не змінила",
                    format::amount(b.total()),
                    title(ctx, &b.document)?,
                    b.date.format("%d.%m.%Y")
                ),
            )
            .cause("Винагорода, яку комісіонер утримав з виручки, і виручка, зарахована взаємозаліком, — теж дохід платника єдиного податку (п. 292.1, 292.6 ПКУ). До оновлення програма не вносила її до книги сама")
            .link(Link::Document { id: b.document }),
        );
    }
    Ok(out)
}

/// Adds an income to the sums of its document and agent.
fn add(
    out: &mut Vec<Booked>,
    (document, date, agent): (Id, Date, Option<Ref<Counterparty>>),
    part: Part,
    gross: Amount,
    vat: Amount,
) {
    let i = match out
        .iter()
        .position(|b| b.document == document && b.agent == agent)
    {
        Some(i) => i,
        None => {
            out.push(Booked {
                document,
                date,
                agent,
                fee: Amount::ZERO,
                offset: Amount::ZERO,
                vat: Amount::ZERO,
            });
            out.len() - 1
        }
    };
    let b = &mut out[i];
    match part {
        Part::Fee => b.fee += gross,
        Part::Offset => b.offset += gross,
    }
    b.vat += vat;
}

/// What the calculator booked from `from` to `to`, by document: the rows the income book takes
/// (outside the single tax it takes none, [`Timeline`]).
fn booked(ctx: &ReadCtx<'_>, org: &Id, from: Date, to: Date) -> Result<Vec<Booked>> {
    let (t, kind) = (
        Timeline::load(ctx, org)?,
        crate::model::status::org_kind(ctx, org)?,
    );
    let mut out: Vec<Booked> = Vec::new();
    let q = MovementQuery::new(INCOME_SRC, *org)
        .after(MomentBound::start_of_day(from))
        .through(MomentBound::end_of_day(to))
        .source(CALC);
    for m in ctx.movements(&q)? {
        let date = m.moment.date;
        if !t
            .on(date)
            .is_some_and(|s| s.value().commission_income(kind))
        {
            continue;
        }
        let r = IncomeSrcRecord::from_reg_row(&m.row)?;
        let part = if r.kind == IncomeKind::AgentFee {
            Part::Fee
        } else {
            Part::Offset
        };
        add(
            &mut out,
            (m.recorder_id, date, r.counterparty),
            part,
            r.amount + r.vat,
            r.vat,
        );
    }
    Ok(out)
}

/// The posted records of an income made by hand, and the corrections that take an income back.
fn by_hand(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<(Vec<ByHand>, Vec<ByHand>)> {
    let (mut records, mut corrections) = (Vec::new(), Vec::new());
    for d in ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![IncomeEntry::CODE.to_string()]),
        from: Some(from),
        to: Some(to),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ..Default::default()
    })? {
        let h = IncomeEntryHeader::read(&d.header)?;
        let entry = ByHand {
            document: d.id,
            date: d.date,
            agent: h.counterparty,
            // The VAT of a correction has no sign of its own.
            amount: h.amount.abs() + h.vat_amount,
        };
        match h.kind {
            IncomeEntryKind::Correction if h.amount.is_negative() => corrections.push(entry),
            IncomeEntryKind::ManualIncome
            | IncomeEntryKind::NonMonetary
            | IncomeEntryKind::Correction => records.push(entry),
            // Goods got for free and a refund are other events.
            IncomeEntryKind::FreeGoods | IncomeEntryKind::ManualRefund => {}
        }
    }
    Ok((records, corrections))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Amount {
        s.parse().expect("an amount")
    }

    fn day(m: u32, d: u32) -> Date {
        Date::from_ymd_opt(2027, m, d).expect("a date")
    }

    /// The example of the expert: 1 000,00 withheld and 9 000,00 offset on 31.03.2027.
    #[test]
    fn a_record_of_the_same_agent_or_the_same_amount_may_be_the_same_income() {
        let (agent, other) = (Ref::new(Id::new()), Ref::new(Id::new()));
        let b = Booked {
            document: Id::new(),
            date: day(3, 31),
            agent: Some(agent),
            fee: a("1000"),
            offset: a("9000"),
            vat: Amount::ZERO,
        };
        let r = |date, agent, amount: &str| ByHand {
            document: Id::new(),
            date,
            agent,
            amount: a(amount),
        };
        for amount in ["1000", "9000", "10000", "123"] {
            assert!(same_income(&r(day(1, 10), Some(agent), amount), &b));
        }
        // Another quarter: the amount decides.
        assert!(same_income(&r(day(4, 1), Some(agent), "9000"), &b));
        assert!(!same_income(&r(day(4, 1), Some(agent), "123"), &b));
        // Nobody is named: the amount decides; another counterparty is another income.
        assert!(same_income(&r(day(3, 31), None, "1000"), &b));
        assert!(!same_income(&r(day(3, 31), None, "123"), &b));
        assert!(!same_income(&r(day(3, 31), Some(other), "9000"), &b));
    }
}
