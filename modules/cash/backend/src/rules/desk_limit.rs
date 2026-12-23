//! `cash.desk_limit` (template Т4 `Bounded`): at the end of a day the cash desk balance in hryvnias
//! is not above the cash limit («ліміт каси») that the enterprise set itself; the key is (каса,
//! день).
//!
//! **Basis** (Положення НБУ № 148, ред. від 29.08.2024): the enterprise «ліміт каси … установлює»
//! and keeps cash «у межах … самостійно встановленого ними ліміту каси», handing in the rest
//! (розд. II п. 14–15); «Банкам і фізичним особам-підприємцям ліміт каси … не встановлюються»
//! (п. 14 абз. 3); the cash received from the bank for salaries is kept above the limit for 5
//! working days, including the day of the receipt (п. 18, the parameter [`SALARY_CASH_DAYS`]); a
//! limit that is not set is zero (розд. V п. 53, provisional: a desk without a limit in its card is
//! judged against 0,00); «Готівка не вважається понадлімітною в день її надходження, якщо вона
//! здана в сумі, що перевищує встановлений ліміт каси, до обслуговуючих банків не пізніше
//! наступного робочого дня банку або видана для використання … наступного дня на потреби, пов'язані
//! з діяльністю» (розд. V п. 54 абз. 1; for a receipt on a day off, the next working day of the
//! bank and of the enterprise, абз. 2). The balance is judged at the end of every day (п. 15: the
//! cash above the limit is handed in). The program computes no sanction (the act that set one lost
//! its force on 23.06.2019). It does not know the days without collection through the fault of the
//! bank (п. 49 абз. 4).
//!
//! **What is judged.** For every hryvnia cash desk of an organization that is not a FOP, the
//! balance of the register `cash` at the end of every calendar day of the area (the days without a
//! movement too, up to the later of today and the last movement), less the salary cash of that day
//! ([`salary_reserve`]), is judged against the limit of the card (0,00 when there is none). The
//! days up to the opening balances of the desk (kept before the accounting in the program) are not
//! judged. The window of a receipt is the day of the receipt and the bank's days off after it, up
//! to its next working day ([`OperationalDay`]; Saturday's cash lies in the desk on Sunday too, and
//! the bank takes it on Monday). A day of the window is not over the limit if its excess left the
//! desk on that next working day, that is, if all the expenses of that day (deposits to the bank
//! and payments for the needs of the enterprise) are at least the excess ([`next_day_exempt`]); a
//! smaller expense leaves the whole excess a finding (the letter of п. 54, unverified). There is
//! one finding per desk and day. It is a warning (`Cl·Warn`): the operations of the day post
//! anyway, and the fact is recorded (Закон № 996-XIV ст. 9 ч. 1). The closing step `cash.control`
//! shows the findings of its month.

use std::collections::BTreeMap;
use std::rc::Rc;

use crate::reports::CashBookParams;
use chrono::NaiveDate;
use engine::calendar::NormCalendar;
use engine::cash::{CashRecord, Holder, HolderKind};
use engine::invariants::templates::bounded::{Key, Scope};
use engine::invariants::{Aggregate, Area, Bound, BoundBreach, Bounded, CheckCtx, SignMoment};
use engine::kinds::{CashDesk, Organization};
use engine::norms::NormSource;
use engine::prelude::*;
use engine::typed::Kind;
use engine::typed::{FieldSet, Ref};
use engine::{Basis, Cost, Finding, Gate, Level, Outcome, RuleMeta};

use super::{NBU148, SINCE};
use crate::documents::cash_receipt::model::CashPurpose as EnteredPurpose;
use crate::model::ops::Op;
use crate::setup::norms::SALARY_CASH_DAYS;

/// Code of the rule.
pub const CODE: &str = "cash.desk_limit";

/// The documents that open the accounting: the days of their balances are not judged.
const OPENING: &str = <engine::core_docs::OpeningBalance as engine::typed::Kind>::CODE;

/// The last day a receipt of `from` may be kept as salary cash: the `days`-th working day
/// counting the day of the receipt (п. 18 розд. II Положення НБУ № 148).
fn salary_window_end(cal: &NormCalendar, from: Date, days: u32) -> Date {
    let mut d = from;
    let mut n = u32::from(cal.is_working_day(d));
    while n < days {
        d = kernel::dates::next_day(d);
        if cal.is_working_day(d) {
            n += 1;
        }
    }
    d
}

/// The earliest day of a receipt whose salary window ([`salary_window_end`] of `days` working
/// days) still reaches `day`: the day after the `days`-th working day before `day`.
fn salary_window_start(cal: &NormCalendar, day: Date, days: u32) -> Date {
    let mut start = day;
    let mut n = 0;
    loop {
        let before = kernel::dates::prev_day(start);
        let with = n + u32::from(cal.is_working_day(before));
        // The start of chrono's calendar: there is nothing earlier to read.
        if with >= days.max(1) || before == start {
            return start;
        }
        start = before;
        n = with;
    }
}

/// What a receipt of cash from the bank was received for (field `cashPurpose` of the cash
/// receipt, [`crate::documents::cash_receipt::model::CashPurpose`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CashPurpose {
    /// Not stated: the cash counts as salary cash up to the salaries the desk paid from it within
    /// the window (the former rule).
    Unstated,
    /// «Виплати, що належать до фонду оплати праці, … пенсій, стипендій, дивідендів (доходу)»
    /// (п. 18 розд. II): the whole unspent remainder within the window.
    Payroll,
    /// Other payments: «видається … у той самий день» (п. 18 абз. 1), so nothing is reserved.
    Other,
}

/// A payment from a cash desk that spends the cash received from the bank.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Spend {
    /// «Виплата заробітної плати».
    Salary,
    /// «Виплата дивідендів»: п. 18 names the dividends (income) too.
    Dividends,
    /// «Внесення готівки на рахунок»: the remainder returned to the bank (п. 18 абз. 3).
    Deposit,
}

/// What a movement of a cash desk is for the salary cash of п. 18 розд. II Положення НБУ № 148,
/// by the document that made it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeskMove {
    /// Cash received from the bank, with the purpose of the receipt.
    BankReceipt(CashPurpose),
    /// A payment that spends the cash received from the bank.
    Spend(Spend),
    /// A document that is neither a money document of this module nor another module's payout of
    /// wages (above all a manual operation): what it paid out is read from its entries
    /// ([`entry_spend`]).
    ByEntries,
    /// Neither.
    Neither,
}

impl DeskMove {
    /// Classifies the movement of the document `doc`. For a money document of this module it takes
    /// the operation (from the document's structure) and the purpose of the cash it received from
    /// the bank. A payout of wages by another module's document (`Cap::SalaryPayout`: «Виплата
    /// зарплати» from the cash desk, `mod-payroll`) counts as a salary payment, just as the cash
    /// expense order «Виплата заробітної плати» does (п. 18 абз. 1: the cash received for the wages
    /// is paid out from the desk). The modules do not depend on each other, so the capability, not
    /// the type, marks the payout. Any other document is classified by its entries
    /// ([`DeskMove::ByEntries`]), because for the norm the fact of the payout matters, not the type
    /// of the document.
    fn of(read: &ReadCtx<'_>, doc: Option<&Document>) -> Result<DeskMove> {
        let Some(d) = doc else {
            return Ok(DeskMove::Neither);
        };
        if let Some(spec) = crate::documents::money_spec(&d.doc_type) {
            let Some(op) = spec.op_of(d)? else {
                return Ok(DeskMove::Neither);
            };
            return Ok(match op_move(op) {
                OpMove::BankReceipt => DeskMove::BankReceipt(
                    match crate::documents::money_common::shared::MoneyShared::of(d)?.cash_purpose {
                        Some(EnteredPurpose::Payroll) => CashPurpose::Payroll,
                        Some(EnteredPurpose::Other) => CashPurpose::Other,
                        None => CashPurpose::Unstated,
                    },
                ),
                OpMove::Spend(kind) => DeskMove::Spend(kind),
                OpMove::Neither => DeskMove::Neither,
            });
        }
        if read.app().document_has(&d.doc_type, Cap::SalaryPayout) {
            return Ok(DeskMove::Spend(Spend::Salary));
        }
        Ok(DeskMove::ByEntries)
    }
}

/// What an entry of a document pays from the cash desk `h`, judged by its debit account (Інструкція
/// № 291). An entry that credits the account of the desk, with the desk as its subconto, against
/// 661 «Розрахунки за заробітною платою» («за дебетом — виплата основної та додаткової заробітної
/// плати»), 662 «Розрахунки з депонентами» (the deposited wages) or 663 «Розрахунки за іншими
/// виплатами» is a payout of wages; against 671 «Розрахунки за нарахованими дивідендами» it is a
/// payout of dividends (п. 18 абз. 1 розд. II Положення НБУ № 148 names «виплат, що належать до
/// фонду оплати праці, а також … дивідендів (доходу)»). 663 counts as the document «Виплата
/// зарплати» does, which spends the salary cash whole: the program also keeps the civil contracts
/// on 663, and they belong to the wage fund (Інструкція № 5 п. 2.1.8). The strict division of the
/// payments of 663 is (unverified), low materiality.
fn entry_spend(e: &engine::gl::GlEntry, h: &Holder) -> Option<Spend> {
    let holder_id = h.id.to_string();
    if e.cr != h.gl || e.cr_sub[0].as_deref() != Some(holder_id.as_str()) {
        return None;
    }
    if engine::acc::WAGES.is(&e.dr)
        || engine::acc::DEPOSITED_WAGES.is(&e.dr)
        || engine::acc::OTHER_EMPLOYEE_PAYMENTS.is(&e.dr)
    {
        Some(Spend::Salary)
    } else if engine::acc::DIVIDENDS_PAYABLE.is(&e.dr) {
        Some(Spend::Dividends)
    } else {
        None
    }
}

/// What an operation of a money document is for the salary cash ([`DeskMove`]).
enum OpMove {
    BankReceipt,
    Spend(Spend),
    Neither,
}

/// What the operation `op` means for the salary cash: a withdrawal from the bank brings it in; a
/// salary, dividends and the return to the bank spend it; other operations neither keep cash above
/// the limit nor spend the kept cash.
fn op_move(op: Op) -> OpMove {
    match op {
        Op::BankWithdrawal => OpMove::BankReceipt,
        Op::SalaryPayment => OpMove::Spend(Spend::Salary),
        Op::DividendPayment => OpMove::Spend(Spend::Dividends),
        Op::BankDeposit => OpMove::Spend(Spend::Deposit),
        Op::CustomerPayment
        | Op::SupplierRefund
        | Op::Loan
        | Op::CashDeposit
        | Op::AccountableReturn
        | Op::AcquiringSettlement
        | Op::LoanCollection
        | Op::InterestReceived
        | Op::LeaseReceipt
        | Op::DepositReturn
        | Op::OtherIncome
        | Op::SupplierPayment
        | Op::CustomerRefund
        | Op::TaxPayment
        | Op::BankFee
        | Op::VatAccountTopup
        | Op::OwnTransfer
        | Op::AccountableIssue
        | Op::LoanRepayment
        | Op::CashWithdrawal
        | Op::LoanFee
        | Op::LoanIssue
        | Op::LeasePayment
        | Op::DepositPlacement
        | Op::OtherExpense => OpMove::Neither,
    }
}

/// A bank receipt of a cash desk as salary cash: its day, the last day of its window, its
/// purpose, the amount and what was taken from it by day.
struct SalaryCash {
    from: Date,
    to: Date,
    purpose: CashPurpose,
    amount: Amount,
    left: Amount,
    taken: Vec<(Date, Amount)>,
}

/// The cash from a cash desk's bank receipts that is kept above the limit on each day (п. 18
/// розд. II Положення НБУ № 148: «зберігати у своїй касі готівку, одержану в банку для виплат, що
/// належать до фонду оплати праці, а також пенсій, стипендій, дивідендів (доходу) понад
/// установлений ліміт каси протягом п'яти робочих днів, уключаючи день одержання готівки в банку»).
/// By the direct norm, a receipt for these payments ([`CashPurpose::Payroll`]) is kept as a whole
/// while its window lasts, less what was paid from it for its purpose and returned to the bank. So
/// what is kept is the **unspent remainder** (received − paid − returned), not the whole receipt,
/// and other cash received meanwhile is still judged. For a receipt with no stated purpose, the
/// salary cash is the part the desk paid as salaries within the window, until paid. Other payments
/// have no window. `receipts` are (day, amount, window end, purpose) and `spends` are the payments
/// of the desk (day, amount, kind); both are taken by the oldest receipt first.
pub(crate) fn salary_reserve(
    receipts: &[(Date, Amount, Date, CashPurpose)],
    spends: &[(Date, Amount, Spend)],
) -> BTreeMap<Date, Amount> {
    let mut parts: Vec<SalaryCash> = receipts
        .iter()
        .filter(|r| r.3 != CashPurpose::Other)
        .map(|(d, a, to, p)| SalaryCash {
            from: *d,
            to: *to,
            purpose: *p,
            amount: *a,
            left: *a,
            taken: Vec::new(),
        })
        .collect();
    let takes = |part: &SalaryCash, day: Date, kind: Spend| {
        let by_purpose = match part.purpose {
            CashPurpose::Payroll => true,
            CashPurpose::Unstated => kind == Spend::Salary,
            CashPurpose::Other => false,
        };
        by_purpose && part.from <= day && day <= part.to
    };
    for (day, amount, kind) in spends {
        if amount.is_negative() {
            // A storno of a payout (a negative entry of a manual operation) returns the cash to the
            // receipts it was taken from, the latest first, up to what was taken.
            let mut back = -*amount;
            for part in parts.iter_mut().rev() {
                if back.is_zero() {
                    break;
                }
                let taken = part.taken.iter().fold(Amount::ZERO, |a, (_, v)| a + *v);
                if takes(part, *day, *kind) && taken.is_positive() {
                    let give = back.min_of(taken);
                    part.left += give;
                    back -= give;
                    part.taken.push((*day, -give));
                }
            }
            continue;
        }
        let mut rest = *amount;
        for part in parts.iter_mut() {
            if rest.is_zero() {
                break;
            }
            if takes(part, *day, *kind) && part.left.is_positive() {
                let take = rest.min_of(part.left);
                part.left -= take;
                rest -= take;
                part.taken.push((*day, take));
            }
        }
    }
    let mut out: BTreeMap<Date, Amount> = BTreeMap::new();
    for part in &parts {
        let taken = part.taken.iter().fold(Amount::ZERO, |a, (_, v)| a + *v);
        // The whole receipt (stated purpose) or the salaries paid from it (not stated).
        let kept_from = match part.purpose {
            CashPurpose::Payroll => part.amount,
            CashPurpose::Unstated | CashPurpose::Other => taken,
        };
        for d in kernel::dates::days_through(part.from, part.to) {
            let spent = part
                .taken
                .iter()
                .filter(|(p, _)| *p <= d)
                .fold(Amount::ZERO, |a, (_, v)| a + *v);
            let kept = kept_from - spent;
            if kept.is_positive() {
                *out.entry(d).or_default() += kept;
            }
        }
    }
    out
}

/// The number of salary days on a date: the norm (5 working days of п. 18 Положення НБУ № 148 from
/// 05.01.2018, 3 of п. 2.10 Положення № 637 before), read through the check, about the receipt
/// `doc` when given. `None` if there is no version on the date: the check gives the finding «Норму
/// «…» на … не задано», and the desk is not judged (a guessed window would make a false excess).
fn salary_days(ctx: &CheckCtx<'_>, date: Date, doc: Option<Id>) -> Result<Option<u32>> {
    let n = match doc {
        Some(d) => ctx.about(d).norm_on(SALARY_CASH_DAYS, date)?,
        None => ctx.norm(SALARY_CASH_DAYS, date)?,
    };
    Ok(n.in_force_value())
}

/// One desk over its limit at the end of a day.
#[derive(Debug, Clone)]
pub(crate) struct Excess {
    pub desk: Id,
    /// The name of the desk (its card).
    pub name: String,
    pub counted: Amount,
    pub limit: Amount,
    /// The bank's working day by which the excess may still be handed in so that the day is not
    /// over the limit: the next working day of the bank if the window of the day had a receipt
    /// (п. 54 розд. V Положення НБУ № 148), `None` if it had none (the excess is final).
    pub deposit_by: Option<OperationalDay>,
}

/// An organization's excesses by day within `from..=to`; `None` means every day of its data.
pub(crate) type Excesses = BTreeMap<NaiveDate, Vec<Excess>>;

/// One day of a desk: the counted balance at its end (less the salary cash) and the cash received
/// in its window. The window is that day and, for a day off, the days back to the last working day
/// of the bank before it, that working day included ([`OperationalDay::after`] is the same for all
/// of them).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Day {
    date: Date,
    counted: Amount,
    received: Amount,
}

/// A working day of the bank (the working days of the core's calendar). Under п. 54 розд. V
/// Положення НБУ № 148 this is the only kind of day on which the cash above the limit is handed in:
/// «не пізніше наступного робочого дня банку» (абз. 1), and for the cash of the days off
/// «наступного робочого дня банку та підприємства» (абз. 2). It is made only from the calendar, so
/// a deposit day of the rule is never a Sunday or a holiday by mistake.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(transparent)]
pub(crate) struct OperationalDay(Date);

impl OperationalDay {
    /// The first working day of the bank after `day`. Every day from a working day up to the
    /// next one shares it: the cash of Friday, Saturday and Sunday is handed in on Monday.
    pub(crate) fn after(cal: &NormCalendar, day: Date) -> OperationalDay {
        OperationalDay(cal.next_working_day(kernel::dates::next_day(day)))
    }

    pub(crate) fn date(self) -> Date {
        self.0
    }
}

/// Whether a day's excess is not over the limit by п. 54 розд. V Положення НБУ № 148: its window
/// had a receipt (on the day itself, or on the bank's days off before it back to a working day, as
/// that cash cannot be handed in before the next working day of the bank), and on that next working
/// day at least the excess left the desk (handed in to the bank or paid for the needs of the
/// enterprise).
fn next_day_exempt(
    cal: &NormCalendar,
    day: &Day,
    excess: Amount,
    spent_on: impl Fn(OperationalDay) -> Amount,
) -> bool {
    day.received.is_positive() && spent_on(OperationalDay::after(cal, day.date)) >= excess
}

/// The days of a desk and what it paid out on each date ([`desk_days`]).
type DeskDays = (Vec<Day>, BTreeMap<Date, Amount>);

/// The days of one desk from `from` (without it, from the desk's first movement) to `to`: every
/// calendar day, with the movements of the days after `to` up to the next working day (for п. 54).
/// `None` if a day needs a number of salary days that the norms do not give ([`salary_days`]).
fn desk_days(
    ctx: &CheckCtx<'_>,
    cal: &NormCalendar,
    org: &Id,
    h: &Holder,
    from: Option<Date>,
    to: Option<Date>,
) -> Result<Option<DeskDays>> {
    let read = &ctx.read;
    // Receipts of the last days before the area may still be salary cash: those whose window under
    // the norm reaches the area's first day, and the older ones whose windows overlap theirs
    // (payments are taken by the oldest receipt first).
    let start = match from {
        Some(f) => {
            let Some(days) = salary_days(ctx, f, None)? else {
                return Ok(None);
            };
            Some(salary_window_start(
                cal,
                salary_window_start(cal, f, days),
                days,
            ))
        }
        None => None,
    };
    let mut q = MovementQuery::new(engine::cash::REGISTER, *org).filter(h.cash_filter());
    let mut balance = Amount::ZERO;
    if let Some(s) = start {
        q = q.after(MomentBound::start_of_day(s));
        balance = read
            .balance_total(
                engine::cash::REGISTER,
                org,
                MomentBound::start_of_day(s),
                &h.cash_filter(),
            )?
            .amount(CashRecord::F.cur_amount.name())?;
    }
    if let Some(t) = to {
        q = q.through(MomentBound::end_of_day(
            OperationalDay::after(cal, t).date(),
        ));
    }
    let mut delta: BTreeMap<Date, Amount> = BTreeMap::new();
    let mut received: BTreeMap<Date, Amount> = BTreeMap::new();
    let mut spent: BTreeMap<Date, Amount> = BTreeMap::new();
    let mut receipts: Vec<(Date, Amount, Date, CashPurpose)> = Vec::new();
    let mut spends: Vec<(Date, Amount, Spend)> = Vec::new();
    // The documents whose payouts were read from their entries.
    let mut by_entries: std::collections::BTreeSet<Id> = std::collections::BTreeSet::new();
    // The last day of the opening balances of the desk: the cash of the days up to it was kept
    // before the accounting in the program began.
    let mut opened: Option<Date> = None;
    for m in read.movements(&q)? {
        let v = m.row.amount(CashRecord::F.cur_amount.name())?;
        let day = m.moment.date;
        if m.sign > 0 {
            *delta.entry(day).or_default() += v;
            *received.entry(day).or_default() += v;
        } else {
            *delta.entry(day).or_default() -= v;
            *spent.entry(day).or_default() += v;
        }
        let doc = read.document_opt(&m.recorder_id)?;
        if doc.as_ref().is_some_and(|d| d.doc_type == OPENING) {
            // saturate: the first day seen opens the desk
            opened = Some(opened.map_or(day, |o: Date| o.max(day)));
        }
        match DeskMove::of(read, doc.as_ref())? {
            DeskMove::BankReceipt(purpose) if m.sign > 0 => {
                let Some(days) = salary_days(ctx, day, Some(m.recorder_id))? else {
                    return Ok(None);
                };
                receipts.push((day, v, salary_window_end(cal, day, days), purpose));
            }
            DeskMove::Spend(kind) if m.sign < 0 => spends.push((day, v, kind)),
            // A manual operation (or another document) with Дт 661 / 662 / 663 / 671 Кт 30х pays
            // out the salary or the dividends as the cash expense order does, by the amount of
            // these entries (a storno, a negative entry, returns what it had paid); each document
            // is counted once.
            DeskMove::ByEntries => {
                if by_entries.insert(m.recorder_id) {
                    for e in read.recorder_entries(&m.recorder_id)? {
                        if let Some(kind) = entry_spend(&e.entry, h) {
                            spends.push((e.moment.date, e.entry.amount, kind));
                        }
                    }
                }
            }
            // The other movements neither keep cash above the limit nor spend the kept cash.
            DeskMove::BankReceipt(_) | DeskMove::Spend(_) | DeskMove::Neither => {}
        }
    }
    let reserve = salary_reserve(&receipts, &spends);
    let Some(first) = start.or_else(|| delta.keys().next().copied()) else {
        return Ok(Some((Vec::new(), spent)));
    };
    // The last day: the end of the area, otherwise the later of today and the last movement
    // saturate: a desk without movements: its first day.
    let last_movement = delta.keys().next_back().copied().unwrap_or(first);
    let end = match to {
        Some(t) => t,
        None => read.today().max(last_movement),
    };
    let mut out = Vec::new();
    // The cash received in the window of the day: a working day of the bank opens a new window, and
    // the days off after it add to it (п. 54 абз. 2 розд. V).
    let mut window = Amount::ZERO;
    for d in kernel::dates::days_through(first, end) {
        // saturate: a key without movements has a zero balance
        balance += delta.get(&d).copied().unwrap_or_default();
        if cal.is_working_day(d) {
            window = Amount::ZERO;
        }
        // saturate: a key without movements has a zero balance
        window += received.get(&d).copied().unwrap_or_default();
        if from.is_none_or(|f| d >= f) && opened.is_none_or(|o| d > o) {
            out.push(Day {
                date: d,
                // saturate: a key without movements has a zero balance
                counted: balance - reserve.get(&d).copied().unwrap_or_default(),
                received: window,
            });
        }
    }
    Ok(Some((out, spent)))
}

/// What [`excesses`] keeps for a check. A database error is kept as it was, not turned into an
/// internal error with its text.
pub(crate) type Found = Result<Excesses>;

/// Nothing over the limit.
static NONE: Excesses = BTreeMap::new();

/// Every excess of an organization in the area, computed once per check. The closing (the template
/// of the rule) and the live indicator «Залишок у касі понад ліміт» of the workplace
/// ([`crate::review`]) read the same days through this one function.
pub(crate) fn excesses(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Rc<Found>> {
    let key = format!("{CODE}:{org}:{:?}:{:?}", area.from, area.to);
    let found = ctx.shared_typed(&key, || compute(ctx, org, area.from, area.to));
    if let Err(e) = found.as_ref() {
        return Err(e.clone());
    }
    Ok(found)
}

fn compute(ctx: &CheckCtx<'_>, org: &Id, from: Option<Date>, to: Option<Date>) -> Result<Excesses> {
    let read = &ctx.read;
    let cal = NormCalendar::load(read)?;
    let mut out = Excesses::new();
    let org_item = read.catalog_item_of(Organization::CODE, org)?;
    if engine::core_catalogs::OrgKind::of(&org_item)? == engine::core_catalogs::OrgKind::Fop {
        return Ok(out);
    }
    for item in read.catalog_items("cash_desk", Some(org))? {
        if item.deletion_mark {
            continue;
        }
        let h = Holder::from_item(read, HolderKind::Cash, &item)?;
        // Положення № 148 governs cash in the national currency.
        if h.is_foreign() {
            continue;
        }
        // A limit that is not set is zero (п. 53 розд. V Положення НБУ № 148).
        let limit = if h.limit.is_positive() {
            h.limit
        } else {
            Amount::ZERO
        };
        let Some((days, spent)) = desk_days(ctx, &cal, org, &h, from, to)? else {
            continue;
        };
        // saturate: a key without movements has a zero balance
        let spent_on = |d: OperationalDay| spent.get(&d.date()).copied().unwrap_or_default();
        for day in &days {
            if day.counted <= limit || next_day_exempt(&cal, day, day.counted - limit, spent_on) {
                continue;
            }
            out.entry(day.date).or_default().push(Excess {
                desk: h.id,
                name: h.name.clone(),
                counted: day.counted,
                limit,
                deposit_by: day
                    .received
                    .is_positive()
                    .then(|| OperationalDay::after(&cal, day.date)),
            });
        }
    }
    Ok(out)
}

/// The moments: the days with an excess of any desk.
fn moments(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Vec<SignMoment>> {
    let found = excesses(ctx, org, area)?;
    Ok(found
        .as_ref()
        .as_ref()
        // saturate: no limit found — none
        .unwrap_or(&NONE)
        .keys()
        .map(|d| SignMoment {
            date: *d,
            document: None,
            label: kernel::format_date_ua(*d),
        })
        .collect())
}

/// The desks over their limit at the end of the day of the scope, each with the value that `value`
/// picks (the counted balance or the limit).
fn of_day(
    ctx: &CheckCtx<'_>,
    scope: &Scope<'_>,
    value: fn(&Excess) -> Amount,
) -> Result<BTreeMap<Key, Decimal>> {
    let Scope::Moment { org, area, moment } = scope else {
        return Ok(BTreeMap::new());
    };
    let found = excesses(ctx, org, area)?;
    Ok(found
        .as_ref()
        .as_ref()
        // saturate: no limit found — none
        .unwrap_or(&NONE)
        .get(&moment.date)
        .into_iter()
        .flatten()
        .map(|e| (vec![e.desk.to_string()], value(e).decimal()))
        .collect())
}

fn counted(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    of_day(ctx, scope, |e| e.counted)
}

fn limits(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    of_day(ctx, scope, |e| e.limit)
}

fn message(b: &BoundBreach<'_>) -> String {
    // saturate: a part of the key that the breakdown does not have is blank
    let desk = b.key.first().map(|k| k.name.clone()).unwrap_or_default();
    if b.limit.is_zero() {
        return format!(
            "Каса «{desk}»: ліміт каси не встановлено — вважається нульовим (п. 53 розд. V Положення НБУ № 148); залишок готівки на кінець дня {} — {} понад нульовий ліміт",
            kernel::format_date_ua(b.scope.date()),
            engine::format::money(Amount::new(b.subject.decimal())),
        );
    }
    format!(
        "Каса «{desk}»: залишок готівки на кінець дня {} — {} перевищує ліміт каси {} на {}",
        kernel::format_date_ua(b.scope.date()),
        engine::format::money(Amount::new(b.subject.decimal())),
        engine::format::money(Amount::new(b.limit.decimal())),
        engine::format::money(Amount::new(b.excess.decimal()))
    )
}

/// The link of a finding to «Касова книга» of the desk `desk` from `from` to `to`.
fn book_link(org: Ref<Organization>, desk: Ref<CashDesk>, from: Date, to: Date) -> Link {
    let mut params = Row::new();
    CashBookParams {
        org,
        cash_desk: desk,
        from,
        to,
    }
    .write(&mut params);
    Link::Report {
        code: "cash.book".into(),
        params: Value::Object(params),
    }
}

/// The desk in a breach's key: the rule writes its id there (see the aggregates below).
fn desk_of(b: &BoundBreach<'_>) -> String {
    // saturate: a part of the key that the breakdown does not have is blank
    b.key.first().map(|k| k.value.clone()).unwrap_or_default()
}

fn link(b: &BoundBreach<'_>) -> Link {
    // saturate: the key is the rule's own; a desk that cannot be read links to the book of no desk
    let desk = Id::parse(&desk_of(b)).unwrap_or_else(|_| Id::new());
    let (org, desk) = (Ref::new(b.scope.org()), Ref::new(desk));
    book_link(org, desk, b.scope.date(), b.scope.date())
}

/// Adds the key (каса, день) and the figures under their names to the finding.
fn finish(f: Finding, b: &BoundBreach<'_>) -> Finding {
    let key = json!({"cashDesk": desk_of(b), "date": b.scope.date()});
    f.key(key.clone()).details(json!({
        "key": key,
        "balance": Amount::new(b.subject.decimal()),
        "limit": Amount::new(b.limit.decimal()),
        "excess": Amount::new(b.excess.decimal()),
    }))
}

fn meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified(
        "Положення НБУ № 148",
        "розд. II п. 14, 15, 18; розд. V п. 53, 54",
        NBU148.0,
        NBU148.1,
        NBU148.2,
    ))
    .area("cash")
    .reads_norms(&[SALARY_CASH_DAYS.code()])
    .level(Level::L3)
    .gate(Gate::Close)
    .outcome(Outcome::Warn)
    .since(SINCE)
    .cost(Cost::PerOrgPeriod)
    .registers(&["cash"])
    .legal_paths(&[
        crate::documents::CASH_RECEIPT.code,
        crate::documents::CASH_EXPENSE.code,
        // «Виплата зарплати» from the cash desk (`mod-payroll`, `Cap::SalaryPayout`) spends the
        // salary cash too ([`DeskMove::of`]). A module does not name a type of another module
        // (`xtask check-deps`, coupling), so that path is not listed here.
    ])
}

/// «1 день», «2 дні», «5 днів», «21 день».
fn days_word(n: usize) -> &'static str {
    kernel::words::plural(n, ["день", "дні", "днів"])
}

/// Groups the diagnostics of the rule in the closing step «Контроль банку і каси»: a run of
/// consecutive days of one cash desk with the same balance and limit becomes one diagnostic, so
/// that a desk with 5 000,00 and no limit does not give 31 equal warnings a month. The findings of
/// the registry stay one per desk and day, because the balance is judged at the end of every day.
/// Other diagnostics pass unchanged, in their order; a group takes the place of its first day.
pub fn group_step_diagnostics(diagnostics: Vec<Diagnostic>) -> Vec<Diagnostic> {
    // Extracts the day of a diagnostic of the rule and its message without the day.
    let parts = |d: &Diagnostic| -> Option<(String, Date, String)> {
        if d.code() != CODE {
            return None;
        }
        let Some(Link::Report { params, .. }) = &d.link else {
            return None;
        };
        let desk = params.get("cashDesk")?.as_str()?.to_string();
        let day: Date = params.get("from")?.as_str()?.parse().ok()?;
        let shown = format!("на кінець дня {}", kernel::format_date_ua(day));
        d.message
            .contains(&shown)
            .then(|| (desk, day, d.message.replacen(&shown, "\u{0}", 1)))
    };
    let mut out: Vec<Diagnostic> = Vec::new();
    // The open group: its index in `out`, the desk, the template, the first and last day, days.
    let mut open: Option<(usize, String, String, Date, Date, usize)> = None;
    let close = |out: &mut Vec<Diagnostic>, g: (usize, String, String, Date, Date, usize)| {
        let (i, _, template, first, last, n) = g;
        if n < 2 {
            return;
        }
        let when = format!(
            "на кінець кожного дня з {} по {} ({n} {})",
            kernel::format_date_ua(first),
            kernel::format_date_ua(last),
            days_word(n)
        );
        let d = &mut out[i];
        d.message = template.replacen('\u{0}', &when, 1);
        if let Some(Link::Report { params, .. }) = &mut d.link {
            params["to"] = json!(last);
        }
    };
    for d in diagnostics {
        match parts(&d) {
            Some((desk, day, template)) => {
                if let Some(g) = open.as_mut()
                    && g.1 == desk
                    && g.2 == template
                    && g.4.succ_opt() == Some(day)
                {
                    g.4 = day;
                    g.5 += 1;
                    continue;
                }
                if let Some(g) = open.take() {
                    close(&mut out, g);
                }
                open = Some((out.len(), desk, template, day, day, 1));
                out.push(d);
            }
            None => out.push(d),
        }
    }
    if let Some(g) = open.take() {
        close(&mut out, g);
    }
    out
}

/// The rule declaration (see the module documentation).
pub const DESK_LIMIT: Bounded = Bounded::state(
    CODE,
    "Залишок готівки в касі на кінець дня не перевищує ліміту каси",
    "Положення НБУ № 148 розд. II п. 14 (ліміт каси встановлює підприємство; банкам і ФОП не встановлюється), п. 15 (готівка понад ліміт здається в банк), п. 18 (готівка на виплати з оплати праці — 5 робочих днів); розд. V п. 53 (невстановлений ліміт — нульовий), п. 54 (готівка не понадлімітна в день надходження, якщо понадлімітну суму здано в банк чи видано на потреби підприємства наступного робочого дня банку)",
    moments,
)
.bounds(&[Bound::at_most(Aggregate::Custom(counted), Aggregate::Custom(limits))
    .named("залишок каси", "ліміт каси")])
.message(message)
.cause("Підприємство зберігає готівку в касі в межах самостійно встановленого ліміту каси, понадлімітну — здає в банк (п. 14–15 розд. II Положення НБУ № 148); невстановлений ліміт — нульовий (п. 53 розд. V). Готівку, отриману в банку на виплати з оплати праці, не враховано протягом 5 робочих днів (п. 18); готівка дня надходження, понадлімітну частину якої здано в банк чи видано на потреби підприємства наступного робочого дня банку, не понадлімітна (п. 54 розд. V)")
.fix("Здайте понадлімітну готівку в банк не пізніше наступного робочого дня (ВКО «Здача готівки в банк») або перевірте ліміт каси в довіднику кас (його встановлює розпорядчий документ підприємства). Якщо інкасації не було з вини банку (п. 49 розд. V), це не порушення")
.link(link)
.finish(finish)
.meta(meta);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_in_ukrainian() {
        let w: Vec<&str> = [1, 2, 4, 5, 11, 14, 21, 22, 25, 31]
            .into_iter()
            .map(days_word)
            .collect();
        assert_eq!(
            w,
            [
                "день", "дні", "дні", "днів", "днів", "днів", "день", "дні", "днів", "день"
            ]
        );
    }

    fn limit_diag(desk: &str, day: &str, balance: &str) -> Diagnostic {
        let day: Date = day.parse().expect("date");
        engine::testing::diagnostic(
            engine::Severity::Warning,
            CODE,
            format!(
                "Каса «{desk}»: залишок готівки на кінець дня {} — {balance} понад нульовий ліміт",
                kernel::format_date_ua(day)
            ),
        )
        // One organization and one desk, so the run of days is grouped by the same link.
        .link(book_link(
            Ref::new(Id::from_u128(1)),
            Ref::new(Id::from_u128(2)),
            day,
            day,
        ))
    }

    #[test]
    fn a_run_of_equal_days_is_one_diagnostic() {
        let other = engine::testing::diagnostic(engine::Severity::Info, "x", "інше");
        let out = group_step_diagnostics(vec![
            limit_diag("К1", "2026-10-01", "5 000,00"),
            limit_diag("К1", "2026-10-02", "5 000,00"),
            limit_diag("К1", "2026-10-03", "5 000,00"),
            // A different balance starts a new group.
            limit_diag("К1", "2026-10-04", "6 000,00"),
            // A gap starts a new group.
            limit_diag("К1", "2026-10-06", "6 000,00"),
            other.clone(),
        ]);
        let messages: Vec<&str> = out.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(
            messages,
            [
                "Каса «К1»: залишок готівки на кінець кожного дня з 01.10.2026 по 03.10.2026 (3 дні) — 5 000,00 понад нульовий ліміт",
                "Каса «К1»: залишок готівки на кінець дня 04.10.2026 — 6 000,00 понад нульовий ліміт",
                "Каса «К1»: залишок готівки на кінець дня 06.10.2026 — 6 000,00 понад нульовий ліміт",
                "інше",
            ]
        );
        let Some(Link::Report { params, .. }) = &out[0].link else {
            panic!("link");
        };
        assert_eq!(params["to"], json!("2026-10-03"));
    }

    fn d(s: &str) -> Date {
        s.parse().expect("date")
    }

    fn a(s: &str) -> Amount {
        s.parse().expect("amount")
    }

    /// п. 54 розд. V Положення НБУ № 148: the excess of a day of receipt handed in on the next
    /// working day of the bank is not over the limit; a smaller deposit leaves the whole excess.
    #[test]
    fn the_excess_handed_in_the_next_working_day_is_not_over_the_limit() {
        let cal = NormCalendar::builtin();
        // Friday 06.03.2026, Saturday and Sunday → Monday 09.03
        for day in ["2026-03-06", "2026-03-07", "2026-03-08"] {
            assert_eq!(OperationalDay::after(&cal, d(day)).date(), d("2026-03-09"));
        }
        let day = Day {
            date: d("2026-03-03"),
            counted: a("7000"),
            received: a("3000"),
        };
        let spent = |v: &'static str| {
            move |on: OperationalDay| {
                if on.date() == d("2026-03-04") {
                    a(v)
                } else {
                    Amount::ZERO
                }
            }
        };
        assert!(next_day_exempt(&cal, &day, a("2000"), spent("2500")));
        assert!(next_day_exempt(&cal, &day, a("2000"), spent("2000")));
        assert!(!next_day_exempt(&cal, &day, a("2000"), spent("1999.99")));
        // A day without a receipt is not protected.
        let quiet = Day {
            received: Amount::ZERO,
            ..day
        };
        assert!(!next_day_exempt(&cal, &quiet, a("2000"), spent("2500")));
    }

    /// п. 18 розд. II Положення НБУ № 148: 5 working days, the day of the receipt included.
    #[test]
    fn salary_cash_is_kept_five_working_days() {
        let cal = NormCalendar::builtin();
        // Monday 02.03.2026 → Friday 06.03; Friday 06.03 → Thursday 12.03
        assert_eq!(salary_window_end(&cal, d("2026-03-02"), 5), d("2026-03-06"));
        assert_eq!(salary_window_end(&cal, d("2026-03-06"), 5), d("2026-03-12"));
        // The inverse: the earliest receipt whose window reaches the day.
        assert_eq!(
            salary_window_start(&cal, d("2026-03-12"), 5),
            d("2026-03-06")
        );
        // A receipt on the weekend before counts from Monday.
        assert_eq!(
            salary_window_start(&cal, d("2026-03-06"), 5),
            d("2026-02-28")
        );
        assert_eq!(
            salary_window_start(&cal, d("2026-03-09"), 5),
            d("2026-03-03")
        );
        let spends = [
            (d("2026-03-03"), a("30000"), Spend::Salary),
            (d("2026-03-05"), a("6000"), Spend::Salary),
            // Paid after the window, so it is not salary cash of the receipt.
            (d("2026-03-09"), a("1000"), Spend::Salary),
        ];
        let r = salary_reserve(
            &[(
                d("2026-03-02"),
                a("40000"),
                d("2026-03-06"),
                CashPurpose::Unstated,
            )],
            &spends,
        );
        assert_eq!(r.get(&d("2026-03-02")), Some(&a("36000")));
        assert_eq!(r.get(&d("2026-03-03")), Some(&a("6000")));
        assert_eq!(r.get(&d("2026-03-05")), None);
        assert_eq!(r.get(&d("2026-03-09")), None);
        // With the purpose stated, the unspent remainder of the whole receipt is kept.
        let r = salary_reserve(
            &[(
                d("2026-03-02"),
                a("40000"),
                d("2026-03-06"),
                CashPurpose::Payroll,
            )],
            &spends,
        );
        assert_eq!(r.get(&d("2026-03-02")), Some(&a("40000")));
        assert_eq!(r.get(&d("2026-03-03")), Some(&a("10000")));
        assert_eq!(r.get(&d("2026-03-06")), Some(&a("4000")));
        assert_eq!(r.get(&d("2026-03-09")), None);
        // A storno of a payout (a negative entry of a manual operation) returns what it paid.
        let storno = [
            (d("2026-03-03"), a("30000"), Spend::Salary),
            (d("2026-03-04"), a("-10000"), Spend::Salary),
        ];
        let r = salary_reserve(
            &[(
                d("2026-03-02"),
                a("40000"),
                d("2026-03-06"),
                CashPurpose::Payroll,
            )],
            &storno,
        );
        assert_eq!(r.get(&d("2026-03-03")), Some(&a("10000")));
        assert_eq!(r.get(&d("2026-03-04")), Some(&a("20000")));
        // No more comes back than was taken.
        let r = salary_reserve(
            &[(
                d("2026-03-02"),
                a("40000"),
                d("2026-03-06"),
                CashPurpose::Payroll,
            )],
            &[(d("2026-03-04"), a("-10000"), Spend::Salary)],
        );
        assert_eq!(r.get(&d("2026-03-04")), Some(&a("40000")));
        // other payments: no window
        let r = salary_reserve(
            &[(
                d("2026-03-02"),
                a("40000"),
                d("2026-03-06"),
                CashPurpose::Other,
            )],
            &spends,
        );
        assert!(r.is_empty());
    }
}
