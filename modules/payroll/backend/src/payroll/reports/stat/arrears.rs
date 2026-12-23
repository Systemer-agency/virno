//! Overdue wages for № 3-борг (місячна) (наказ Держстату від 15.04.2024 № 115; Роз'яснення щодо
//! показників форми від 01.08.2022 № 19.1.2-12/12-22; Методологічні положення ДСС «Стан виплати
//! заробітної плати», наказ від 26.12.2022 № 370):
//!
//! * the debt is the unpaid part of the wage fund accruals after «обов'язкових для всіх працівників
//!   відрахувань» (PDFO, the military levy: Роз'яснення розд. ІІ п. 6) and, by PAY-Q (3-борг П-4
//!   (а)), after the other deductions too, that is, what is left on 661 / 663 for the person
//!   (Кт-сальдо), since a deduction already belongs to a third person;
//! * the timing (3-борг П-1 (а), Роз'яснення розд. І п. 4, 5; розд. II п. 2, 3: «якщо звіт …
//!   складений на 01 травня, то показники … про суму … не виплачених нарахувань … за
//!   січень-березень»): an accrual of month A that is unpaid on the reporting date appears in the
//!   reports on the 1st of A+2 and later, so the report on the 1st of month M+1 covers the accruals
//!   of months up to M−1;
//! * the order of payments: the indicators rest on the primary documents and the personal accounts
//!   (Роз'яснення розд. І п. 3; Закон № 996-XIV ст. 9 ч. 1). So a payment that names what it pays
//!   («За місяць» of «Виплата зарплати», the document it was entered «на підставі», the act of its
//!   row) pays that month or document first ([`named_payments`]). A payment without a month (a bank
//!   statement, a payment without «За місяць») and whatever a named payment paid beyond the debt it
//!   names pay the oldest month first. So a person's balance on the account at the end of M is laid
//!   over what the named payments left of the accrual documents, from the newest back;
//! * the payable of an accrual document (its lots) is what the document posted on 661 / 663 for the
//!   person (Кт − Дт of its entries: Інструкція № 291 рах. 66, the personal account of the
//!   employee), shared among the categories of its lines ([`to_posted`]). So a person's lots add up
//!   to the balance of the account to the kopeck, and a fully paid month has no debt (per-line
//!   rounded shares of the withholdings would move 0,01 from one month to another, paid one);
//! * ряд. 2010 takes the kinds of the wage fund (Інструкція № 5) of every person (staff, combined
//!   jobs, civil-law and gig contracts, the dismissed: розд. II п. 4); ряд. 2040 takes the first
//!   five days of sick pay at the employer's expense (method `SICK_EMPLOYER`). Sick pay of the
//!   Fund, maternity, one-off material aid and severance pay are in neither;
//! * a civil-law (gig) fee: the act withholds the PDFO and the military levy on its date (ПКУ
//!   пп. 168.1.1, 168.1.5), so it leaves the net on 663 like any accrual document;
//! * a civil-law fee that the policy keeps on 685 (`gphSettlementAccount`) is the same debt: the
//!   form counts the kind of the payment and the person, not the account (Інструкція № 5 п. 2.1.8:
//!   оплата за договорами ЦПХ у фонді основної заробітної плати). 685 is also the account of every
//!   other creditor and has no employee in its analytics. So the personal account of the fee is
//!   what the acts posted on 685 and the rows on 685 of «Виплата зарплати» paid (as
//!   `payroll.df4_persons_match_ledger` reads it), lot account «685» ([`Fees685`]), and at most the
//!   credit balance of 685 of the acts' counterparty in the ledger. Money paid to the counterparty
//!   past «Виплата зарплати» (a bank statement or a cash order «Інше списання» on 685) pays the fee
//!   the way «Інше списання» on 663 pays the register: without a month, the oldest first (the form
//!   counts the kind of the payment, not the document). Another credit of the same person on 685 (a
//!   rent) does not raise it;
//! * the opening debt to an employee («Введення залишків», Кт 661 / 663 by the employee) is a lot
//!   of its own, accrued in the month of the balance date, the month before the start of
//!   accounting: the balances do not hold the accrual month, and that is the latest it can be.
//!   Treating it as older (overdue at once) would make the salary of the last month before the
//!   start, paid in time, a debt to Держстат in the reports on the start of accounting and a
//!   deviation of ряд. 2010 in the next one ([`opening_lots`]).

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, NaiveDate};
use engine::core_docs::opening_contributor::OPENING_BALANCE;
use engine::prelude::*;
use engine::typed::{RegisterRecord, TypedRow};

use crate::payroll::calc::doc_period;
use crate::payroll::documents::gph_act::{GPH_ACT, GphActHeader};
use crate::payroll::documents::salary_payment::{
    PAYMENT_DOC, PaymentLine, T_PAYMENTS, pay, row_act,
};
use crate::payroll::model::catalogs::accrual_kind::{Method, WageFund};
use crate::payroll::registers::ledger_rules::GPH_OTHER;
use crate::payroll::registers::payroll_deductions::{DEDUCTIONS_REGISTER, DeductionMove};
use crate::payroll::registers::payroll_settlements::{EmployeeSettlementMove, SETTLEMENTS};
use crate::payroll::reports::stat::fund::{FundLine, MonthBy, lines};
use crate::payroll::reports::stat::staff::StatList;

/// What a debt is in 3-борг.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Category {
    /// Ряд. 2010: the wage fund.
    Wage,
    /// Ряд. 2040: the first five days of sick pay at the employer's expense.
    SickEmployer,
    /// Not in the form.
    Outside,
}

impl Category {
    pub fn of(line: &FundLine) -> Self {
        if line.method == Method::SickEmployer {
            Category::SickEmployer
        } else if line.fund != WageFund::Outside && !line.tax_only {
            Category::Wage
        } else {
            Category::Outside
        }
    }
}

/// The unpaid part of the accruals of one document, person, account and category.
#[derive(Debug, Clone)]
pub struct Lot {
    pub employee: Id,
    pub person: String,
    pub name: String,
    pub account: String,
    pub doc: Option<Id>,
    pub doc_date: Option<NaiveDate>,
    /// The accrual month; for an opening balance, the month of its date ([`Lot::opening`]). `None`
    /// for a balance without an accrual document (a manual operation).
    pub month: Option<Period>,
    pub category: Category,
    /// Payable by the document after the withholdings.
    pub net: Amount,
    /// Unpaid at the end of the reporting month.
    pub debt: Amount,
    /// The debt of the opening balances («Введення залишків»): `doc` is the opening document,
    /// `month` the month of its date.
    pub opening: bool,
}

/// The state of the settlements for the report on the 1st of the month after `month`.
#[derive(Debug, Clone)]
pub struct Arrears {
    pub month: Period,
    /// The reporting date: the 1st of the next month.
    pub date: NaiveDate,
    /// Every lot with an unpaid part.
    pub lots: Vec<Lot>,
}

impl Arrears {
    /// The lot is overdue on the reporting date (П-1 (а): accrued not later than the month
    /// before the reporting one; a balance without a document or a month is taken as overdue).
    pub fn overdue(&self, l: &Lot) -> bool {
        l.debt.is_positive() && l.month.is_none_or(|m| m < self.month)
    }

    /// The overdue lots of a category.
    pub fn of(&self, c: Category) -> impl Iterator<Item = &Lot> {
        self.lots
            .iter()
            .filter(move |l| l.category == c && self.overdue(l))
    }

    /// Ряд. 2010.
    pub fn wages(&self) -> Amount {
        self.of(Category::Wage).map(|l| l.debt).sum()
    }

    /// Ряд. 2020: of them accrued in the previous years.
    pub fn wages_previous_years(&self) -> Amount {
        let year = self.date.year();
        self.of(Category::Wage)
            .filter(|l| l.month.is_none_or(|m| m.year() < year))
            .map(|l| l.debt)
            .sum()
    }

    /// Ряд. 2030: persons with an overdue wage.
    pub fn persons(&self) -> usize {
        self.of(Category::Wage)
            .map(|l| l.person.as_str())
            .collect::<BTreeSet<_>>()
            .len()
    }

    /// Ряд. 2040.
    pub fn sick_employer(&self) -> Amount {
        self.of(Category::SickEmployer).map(|l| l.debt).sum()
    }

    /// Unpaid accruals of the reporting month itself: not in the report yet.
    pub fn not_yet_due(&self) -> impl Iterator<Item = &Lot> {
        self.lots.iter().filter(move |l| {
            l.debt.is_positive()
                && l.category != Category::Outside
                && l.month.is_some_and(|m| m >= self.month)
        })
    }
}

/// The overdue wages for the report on the 1st of the month after `month`.
pub fn arrears(ctx: &ReadCtx<'_>, org: &Id, month: Period) -> Result<Arrears> {
    Ok(Arrears {
        month,
        date: month.next().first_day(),
        lots: lots_at(ctx, org, month.last_day())?,
    })
}

/// Every lot with an unpaid part at the end of the day `end`. What payments naming a month or a
/// document paid is taken off the lots they name; then a person's balance on 661 / 663 is laid over
/// what is left, from the newest back. So a payment without a month pays the oldest accrual first
/// (by the month of the accrual, then the date of the document). The report 3-борг reads it on the
/// last day of the month, where only the month matters.
pub fn lots_at(ctx: &ReadCtx<'_>, org: &Id, end: NaiveDate) -> Result<Vec<Lot>> {
    lots_at_by(ctx, org, end, |l| Ok((l.month, l.doc_date, l.doc)))
}

/// [`lots_at`] with «the oldest» given by `key`: the lot with the least key is the oldest. Both
/// steps of the rule use it. A named payment pays the oldest of the lots it names first (the named
/// month or document still decides), and the balance left after the named payments is laid over the
/// lots from the greatest key back, so a payment without a month pays the least key first. The
/// indicators of «Зарплата» order by the latest day of the payment
/// ([`crate::payroll::queries::pay_terms`]): a payment pays the earliest term first, whatever the
/// date of the document; a payment «за травень» still pays the salary of May first, and within May
/// the earliest term (the first half before the month).
pub fn lots_at_by<K: Ord>(
    ctx: &ReadCtx<'_>,
    org: &Id,
    end: NaiveDate,
    mut key: impl FnMut(&Lot) -> Result<K>,
) -> Result<Vec<Lot>> {
    let month = Period::of(end);
    let bound = MomentBound::end_of_day(end);
    let list = StatList::load(ctx, org)?;
    // not-a-norm: technical: the earliest month for the query of all months (01.2000)
    let first = Period::new(2000, 1).map_err(|e| Error::business(e.to_string()))?;
    let all = lines(ctx, org, &list, first, month, MonthBy::Registered)?;
    // The recorders that moved the settlements (an act on 685 by the policy does not).
    let movements = ctx.movements(&MovementQuery::new(SETTLEMENTS, *org).through(bound))?;
    let movers: BTreeSet<Id> = movements.iter().map(|m| m.recorder_id).collect();
    let mut posted = posted_by_doc(&movements)?;
    // A civil-law fee on 685 by the policy: what its acts posted there is the payable of the act.
    let fees = Fees685::load(ctx, org, end)?;
    for (act, (emp, net)) in &fees.acts {
        posted.insert((*act, *emp, GPH_OTHER.to_string()), *net);
    }
    // Deductions that a document withheld from a person.
    let mut deductions: BTreeMap<(Id, Id), Amount> = BTreeMap::new();
    for m in ctx.movements(&MovementQuery::new(DEDUCTIONS_REGISTER, *org).through(bound))? {
        if let Some(e) = m.row.ref_id(DeductionMove::F.employee)? {
            let a = m.row.amount(DeductionMove::F.withheld.name())?;
            *deductions.entry((m.recorder_id, e)).or_insert(Amount::ZERO) +=
                if m.sign < 0 { -a } else { a };
        }
    }
    // lots: (employee, account) → (doc, category) → net
    type Key = (Id, String);
    let mut lots: BTreeMap<Key, Vec<Lot>> = BTreeMap::new();
    let mut by_doc: BTreeMap<(Id, Id), Vec<&FundLine>> = BTreeMap::new();
    for l in &all {
        if l.tax_only || !(movers.contains(&l.doc) || fees.acts.contains_key(&l.doc)) {
            continue;
        }
        by_doc.entry((l.doc, l.employee)).or_default().push(l);
    }
    for ((doc, emp), group) in by_doc {
        // The document's deductions go to its wages on 661 in proportion to the amounts.
        // saturate: an absent key or an empty list adds nothing: zero is the total of nothing
        let ded = deductions.get(&(doc, emp)).copied().unwrap_or(Amount::ZERO);
        let on_661: Vec<Amount> = group
            .iter()
            .map(|l| {
                if l.account == engine::acc::WAGES.code() {
                    l.amount
                } else {
                    Amount::ZERO
                }
            })
            .collect();
        let ded_parts = if ded.is_zero() || on_661.iter().all(|a| a.is_zero()) {
            vec![Amount::ZERO; group.len()]
        } else {
            crate::payroll::domain::rules::split_by_weights(ded, &on_661)
        };
        // The lines of an act on 685 carry the account of their kind (663): the act settles on 685.
        let on_685 = fees.acts.contains_key(&doc);
        let mut nets: BTreeMap<(String, Category), Amount> = BTreeMap::new();
        for (i, l) in group.iter().enumerate() {
            let account = if on_685 {
                GPH_OTHER.to_string()
            } else {
                l.account.clone()
            };
            *nets
                .entry((account, Category::of(l)))
                .or_insert(Amount::ZERO) += l.amount - l.pdfo - l.military_levy - ded_parts[i];
        }
        let l0 = group[0];
        for ((account, category), net) in to_posted(nets, |account| {
            // The document has no movement on the account for this person, so it posted nothing
            // there.
            match posted.get(&(doc, emp, account.to_string())) {
                Some(a) => *a,
                None => Amount::ZERO,
            }
        }) {
            lots.entry((emp, account.clone())).or_default().push(Lot {
                employee: emp,
                person: l0.person.clone(),
                name: l0.name.clone(),
                account,
                doc: Some(doc),
                doc_date: Some(l0.doc_date),
                month: Some(l0.registered),
                category,
                net,
                debt: Amount::ZERO,
                opening: false,
            });
        }
    }
    for lot in opening_lots(ctx, org, &list, &posted)? {
        lots.entry((lot.employee, lot.account.clone()))
            .or_default()
            .push(lot);
    }
    let mut named = named_payments(ctx, org, &movements, &fees.payments)?;
    // The balances at the end of the month, laid over the lots from the newest: 661 / 663 of the
    // register, 685 of the fees.
    let mut balances: Vec<(Id, String, Amount)> = Vec::new();
    for row in ctx.balance(
        SETTLEMENTS,
        org,
        bound,
        &DimFilter::new(),
        &["employee", "account"],
    )? {
        let s = EmployeeSettlementMove::F;
        let (Some(emp), Some(account)) = (row.ref_id(s.employee)?, row.dim(s.account.name()))
        else {
            continue;
        };
        balances.push((
            emp,
            account.to_string(),
            row.amount(EmployeeSettlementMove::F.amount.name())?,
        ));
    }
    for (emp, balance) in fees.balances() {
        balances.push((emp, GPH_OTHER.to_string(), balance));
    }
    let mut out = Vec::new();
    for (emp, account, mut remaining) in balances {
        let lot_key = (emp, account.clone());
        // The oldest first by `key`: a named payment pays the oldest lot it names first.
        let mut keyed = Vec::new();
        // saturate: a report or a read method shows a missing value as empty (0 / blank); it writes
        // nothing to the books
        for l in lots.remove(&lot_key).unwrap_or_default() {
            keyed.push((key(&l)?, l));
        }
        keyed.sort_by(|a, b| a.0.cmp(&b.0));
        let mut person_lots: Vec<Lot> = keyed.into_iter().map(|(_, l)| l).collect();
        // What payments naming a month or a document left unpaid in every lot.
        let mut left: Vec<Amount> = person_lots
            .iter()
            .map(|l| l.net.max_of(Amount::ZERO))
            .collect();
        for (target, mut paid) in named.remove(&lot_key).into_iter().flatten() {
            for (i, l) in person_lots.iter().enumerate() {
                if !paid.is_positive() {
                    break;
                }
                if l.doc.is_some() && target.names(l) {
                    let take = paid.min_of(left[i]);
                    left[i] -= take;
                    paid -= take;
                }
            }
        }
        // The balance over the rest, from the newest: the payments without a month and what the
        // named ones paid beyond their month paid the oldest.
        for (i, l) in person_lots.iter_mut().enumerate().rev() {
            if !remaining.is_positive() || !left[i].is_positive() {
                continue;
            }
            l.debt = remaining.min_of(left[i]);
            remaining -= l.debt;
        }
        if remaining.is_positive() {
            let (person, name) = who(&list, emp);
            person_lots.push(Lot {
                employee: emp,
                person,
                name,
                account: account.clone(),
                doc: None,
                doc_date: None,
                month: None,
                // A debt without an accrual document (a manual operation) on 661 is a wage; on 663
                // the kind is not known.
                category: if account == engine::acc::WAGES.code() {
                    Category::Wage
                } else {
                    Category::Outside
                },
                net: remaining,
                debt: remaining,
                opening: false,
            });
        }
        out.extend(person_lots.into_iter().filter(|l| l.debt.is_positive()));
    }
    out.sort_by_cached_key(|l| (engine::catalog::uk_sort_key(&l.name), l.month, l.doc_date));
    Ok(out)
}

/// The person key and the name of an employee of the list (empty for one not in it).
fn who(list: &StatList, emp: Id) -> (String, String) {
    let rec = list.records.iter().find(|r| r.emp.id == emp);
    (
        // saturate: a report or a read method shows a missing value as empty (0 / blank); it writes
        // nothing to the books
        rec.map(|r| r.person.clone()).unwrap_or_default(),
        // saturate: text for the user: a missing value shows as empty text
        rec.map(|r| r.name.clone()).unwrap_or_default(),
    )
}

/// The opening debts to the employees: what every posted «Введення залишків» put on 661 / 663 for a
/// person (Кт − Дт, positive), as a lot accrued in the month of the balance date. The balances do
/// not say the accrual month; the latest it can be is the month of their date, the month before the
/// start of accounting ([`engine::closing::accounting_start`]), and usually the salary of that
/// month is what is left to pay. So it is a debt in the reports on the 1st of the month after next,
/// like any accrual of that month. The report names an older debt in the balances in its notice
/// (`reports::stat_3borg`). On 663 the kind of the payment is not known, so it is not in the form.
fn opening_lots(
    ctx: &ReadCtx<'_>,
    org: &Id,
    list: &StatList,
    posted: &BTreeMap<(Id, Id, String), Amount>,
) -> Result<Vec<Lot>> {
    let dates: BTreeMap<Id, NaiveDate> = ctx
        .all_documents(&DocFilter {
            org: Some(*org),
            types: Some(vec![OPENING_BALANCE.into()]),
            status: Some(DocStatus::Posted),
            ..Default::default()
        })?
        .into_iter()
        .map(|d| (d.id, d.date))
        .collect();
    let mut out = Vec::new();
    for ((doc, emp, account), amount) in posted {
        let Some(date) = dates.get(doc).copied() else {
            continue;
        };
        if !amount.is_positive() {
            continue;
        }
        let (person, name) = who(list, *emp);
        out.push(Lot {
            employee: *emp,
            person,
            name,
            account: account.clone(),
            doc: Some(*doc),
            doc_date: Some(date),
            month: Some(Period::of(date)),
            category: if account == engine::acc::WAGES.code() {
                Category::Wage
            } else {
                Category::Outside
            },
            net: *amount,
            debt: Amount::ZERO,
            opening: true,
        });
    }
    Ok(out)
}

/// The civil-law fees that the policy keeps on 685 (`gphSettlementAccount`), up to a day: what each
/// act posted there (Кт − Дт of its own entries on 685, with the counterparty of its contract) and
/// what each row on 685 of «Виплата зарплати» paid (its amount and the taxes it withheld itself,
/// the advance of a fee before the act, as [`named_payments`] counts it). 685 has no employee in
/// its analytics, so the employee is the one of the act or of the row. The ledger says what is
/// still owed to the counterparty of the acts ([`Fees685::balances`]; money documents on 685 pay it
/// too).
#[derive(Debug, Default)]
struct Fees685 {
    /// act → (employee, what it posted on 685).
    acts: BTreeMap<Id, (Id, Amount)>,
    /// The «Виплата зарплати» with a row on 685.
    payments: BTreeSet<Id>,
    /// employee → paid by the rows on 685.
    paid: BTreeMap<Id, Amount>,
    /// employee → the counterparties (subconto of 685) on the entries of the employee's acts.
    counterparties: BTreeMap<Id, BTreeSet<String>>,
    /// counterparty → Кт − Дт of all its entries on 685 (balances included): what the ledger still
    /// owes the person on 685, a fee or not.
    credit: BTreeMap<String, Amount>,
}

impl Fees685 {
    fn load(ctx: &ReadCtx<'_>, org: &Id, end: NaiveDate) -> Result<Self> {
        let entries = ctx.gl_entries(&EntryQuery {
            org: Some(*org),
            to: Some(end),
            account: Some(GPH_OTHER.into()),
            ..Default::default()
        })?;
        let mut out = Fees685::default();
        if entries.is_empty() {
            return Ok(out);
        }
        let recorders: std::collections::HashSet<Id> =
            entries.iter().map(|e| e.recorder_id).collect();
        let docs = ctx.all_documents(&DocFilter {
            ids: Some(recorders),
            types: Some(vec![GPH_ACT.to_string(), PAYMENT_DOC.to_string()]),
            status: Some(DocStatus::Posted),
            ..Default::default()
        })?;
        let cp_at = ctx
            .chart()?
            .get(GPH_OTHER)
            .and_then(|a| a.subconto_index("counterparty"));
        let cp_of = |sub: &[Option<String>; 3]| {
            cp_at.and_then(|i| sub[i].clone()).filter(|s| !s.is_empty())
        };
        let mut on_685: BTreeMap<Id, Amount> = BTreeMap::new();
        // Recorder → the counterparties of its entries on 685.
        let mut cps: BTreeMap<Id, BTreeSet<String>> = BTreeMap::new();
        for e in &entries {
            let net = on_685.entry(e.recorder_id).or_insert(Amount::ZERO);
            for (account, sub, credit) in [
                (&e.entry.cr, &e.entry.cr_sub, true),
                (&e.entry.dr, &e.entry.dr_sub, false),
            ] {
                if &**account != GPH_OTHER {
                    continue;
                }
                let amount = if credit {
                    e.entry.amount
                } else {
                    Amount::ZERO - e.entry.amount
                };
                *net += amount;
                if let Some(cp) = cp_of(sub) {
                    *out.credit.entry(cp.clone()).or_insert(Amount::ZERO) += amount;
                    cps.entry(e.recorder_id).or_default().insert(cp);
                }
            }
        }
        for d in docs {
            if d.doc_type == GPH_ACT {
                let Some(emp) = d.header.read(GphActHeader::F.employee)?.map(|e| e.id()) else {
                    continue;
                };
                // saturate: an act with no entry on 685 is not here (`docs` are the recorders)
                let net = on_685.get(&d.id).copied().unwrap_or(Amount::ZERO);
                out.acts.insert(d.id, (emp, net));
                out.counterparties
                    .entry(emp)
                    .or_default()
                    .extend(cps.remove(&d.id).into_iter().flatten());
                continue;
            }
            for row in d.rows(T_PAYMENTS) {
                let (Some(emp), Some(account)) = (pay::employee(row)?, pay::account_opt(row)?)
                else {
                    continue;
                };
                if account != GPH_OTHER {
                    continue;
                }
                let debit = pay::amount(row, PaymentLine::F.amount)?
                    + pay::amount(row, PaymentLine::F.pdfo)?
                    + pay::amount(row, PaymentLine::F.military_levy)?;
                *out.paid.entry(emp).or_insert(Amount::ZERO) += debit;
                out.payments.insert(d.id);
            }
        }
        Ok(out)
    }

    /// Each employee's fee balance: what the acts posted less what the rows paid, and at most what
    /// the ledger still owes the counterparty of the employee's acts on 685. A bank statement or a
    /// cash order «Інше списання» on 685 pays the fee just as «Виплата зарплати» does (the form
    /// counts the kind of the payment, Інструкція № 5 п. 2.1.8; the same payment on 663 pays the
    /// register). Taking the lesser of the two, money paid by another document lowers the debt, and
    /// another credit of the person on 685 (a rent, a loan) does not raise it. Employees of one
    /// counterparty share its balance in the order of their ids.
    fn balances(&self) -> BTreeMap<Id, Amount> {
        let mut out: BTreeMap<Id, Amount> = BTreeMap::new();
        for (emp, net) in self.acts.values() {
            *out.entry(*emp).or_insert(Amount::ZERO) += *net;
        }
        for (emp, paid) in &self.paid {
            *out.entry(*emp).or_insert(Amount::ZERO) -= *paid;
        }
        let mut credit: BTreeMap<&str, Amount> = self
            .credit
            .iter()
            .map(|(cp, a)| (cp.as_str(), a.max_of(Amount::ZERO)))
            .collect();
        for (emp, balance) in out.iter_mut() {
            if !balance.is_positive() {
                continue;
            }
            let Some(cps) = self.counterparties.get(emp) else {
                continue;
            };
            let mut owed = Amount::ZERO;
            for cp in cps {
                let left = credit.entry(cp.as_str()).or_insert(Amount::ZERO);
                let take = (*balance - owed).min_of(*left);
                *left -= take;
                owed += take;
            }
            *balance = owed;
        }
        out
    }
}

/// What each document put on the settlements of a person: Кт − Дт of its own entries on 661 / 663
/// by (document, employee, account). The register mirrors the ledger
/// (`payroll.settlements_match_ledger`).
fn posted_by_doc(movements: &[StoredMovement]) -> Result<BTreeMap<(Id, Id, String), Amount>> {
    let mut out: BTreeMap<(Id, Id, String), Amount> = BTreeMap::new();
    for m in movements {
        let mv = EmployeeSettlementMove::from_reg_row(&m.row)?;
        let key = (
            m.recorder_id,
            mv.employee.id(),
            mv.account.code().to_string(),
        );
        *out.entry(key).or_insert(Amount::ZERO) += if m.sign < 0 { -mv.amount } else { mv.amount };
    }
    Ok(out)
}

/// The nets of the lots of one document and person by (account, category), adjusted so that per
/// account they add up to what the document posted there (`posted`): the net of a lot is the
/// payable of the primary document, not a sum of shares of the withholdings rounded line by line.
/// The lines split the person's PDFO and military levy by their amounts, rounding each share, and
/// the withholdings from income the person already received (per diem above the norm, only taxed)
/// have no lot at all, so the sum may miss the entry by a kopeck or more, and that kopeck would
/// move to another month of the balance (an overdue 0,01 on a fully paid month). A single category
/// takes the posted sum; several share it by their own nets (the rounding rest goes to the
/// largest), or, when a net is not positive, the largest takes the difference.
fn to_posted(
    nets: BTreeMap<(String, Category), Amount>,
    posted: impl Fn(&str) -> Amount,
) -> Vec<((String, Category), Amount)> {
    let mut by_account: BTreeMap<String, Vec<(Category, Amount)>> = BTreeMap::new();
    for ((account, category), net) in nets {
        by_account.entry(account).or_default().push((category, net));
    }
    let mut out = Vec::new();
    for (account, parts) in by_account {
        let total = posted(&account);
        let nets: Vec<Amount> = parts.iter().map(|(_, n)| *n).collect();
        let shares = if nets.len() == 1 {
            vec![total]
        } else if nets.iter().all(|n| n.is_positive()) {
            crate::payroll::domain::rules::split_by_weights(total, &nets)
        } else {
            let mut shares = nets.clone();
            // The largest by the amount, the first of equal ones.
            let mut largest = 0;
            for (i, n) in nets.iter().enumerate() {
                if n.abs() > nets[largest].abs() {
                    largest = i;
                }
            }
            shares[largest] += total - nets.iter().copied().sum::<Amount>();
            shares
        };
        for ((category, _), share) in parts.into_iter().zip(shares) {
            out.push(((account.clone(), category), share));
        }
    }
    out
}

/// What a payment row names as paid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Named {
    /// The document it pays: the act of the row, the document the payment was entered «на
    /// підставі».
    Doc(Id),
    /// «За місяць» of the payment.
    Month(Period),
}

impl Named {
    fn names(self, l: &Lot) -> bool {
        match self {
            Named::Doc(d) => l.doc == Some(d),
            Named::Month(m) => l.month == Some(m),
        }
    }
}

/// What the rows of the payments named as paid, per employee and settlement account.
type NamedPaid = BTreeMap<(Id, String), Vec<(Named, Amount)>>;

/// The posted «Виплата зарплати» documents that moved the settlements by `movements` or paid a fee
/// on 685 (`on_685`): per employee and settlement account, what each row named as paid ([`Named`])
/// and its debit of the account (the amount and the taxes it withheld itself), in the order of the
/// payments. A row that names nothing (no month, no base) is not here: it pays the oldest month by
/// the balance.
fn named_payments(
    ctx: &ReadCtx<'_>,
    org: &Id,
    movements: &[StoredMovement],
    on_685: &BTreeSet<Id>,
) -> Result<NamedPaid> {
    // Reads the payments and the documents they are based on with one statement each, not one per
    // document (that took 485 reads by id for a signal of «Зарплата» on the manufacturing demo
    // database). The payments of a fee on 685 do not move the register.
    let recorders: std::collections::HashSet<Id> = movements
        .iter()
        .filter(|m| m.sign < 0)
        .map(|m| m.recorder_id)
        .chain(on_685.iter().copied())
        .collect();
    let mut payments: Vec<Document> = if recorders.is_empty() {
        Vec::new()
    } else {
        // The payments of the organization (its movements, its fees): read so, a remembered read of
        // a signal is of its organization (M3 Memo).
        ctx.all_documents(&DocFilter {
            ids: Some(recorders),
            types: Some(vec![PAYMENT_DOC.to_string()]),
            org: Some(*org),
            ascending: true,
            ..Default::default()
        })?
    };
    payments.sort_by_key(|d| d.moment());
    let bases: std::collections::HashSet<Id> = payments.iter().filter_map(|d| d.based_on).collect();
    let base_types: BTreeMap<Id, String> = if bases.is_empty() {
        BTreeMap::new()
    } else {
        // The organization's base documents first: read this way, a remembered read of a signal
        // belongs to its organization (Memo). A base document of another organization (which «на
        // підставі» does not reject) is read among all documents.
        let mut types: BTreeMap<Id, String> = ctx
            .all_document_heads(&DocFilter {
                ids: Some(bases.clone()),
                org: Some(*org),
                ..Default::default()
            })?
            .into_iter()
            .map(|d| (d.id, d.doc_type))
            .collect();
        let elsewhere: std::collections::HashSet<Id> = bases
            .into_iter()
            .filter(|id| !types.contains_key(id))
            .collect();
        if !elsewhere.is_empty() {
            types.extend(
                ctx.all_document_heads(&DocFilter {
                    ids: Some(elsewhere),
                    ..Default::default()
                })?
                .into_iter()
                .map(|d| (d.id, d.doc_type)),
            );
        }
        types
    };
    let mut out = NamedPaid::new();
    for pay_doc in &payments {
        // A payment «на підставі» an accrual, a vacation or a dismissal pays that document; one
        // based on an act pays the act of its row (`row_act`).
        let base = match pay_doc.based_on {
            Some(id) => base_types
                .get(&id)
                .filter(|t| t.as_str() != GPH_ACT)
                .map(|_| Named::Doc(id)),
            None => None,
        };
        let month = doc_period(pay_doc)?.map(Named::Month);
        for row in pay_doc.rows(T_PAYMENTS) {
            let Some(emp) = pay::employee(row)? else {
                continue;
            };
            // saturate: a payment row without an account of its own pays the wages (661, the
            // typical account of the field)
            let account =
                pay::account_opt(row)?.unwrap_or_else(|| engine::acc::WAGES.code().into());
            let target = match row_act(ctx, pay_doc, row)? {
                Some(act) => Some(Named::Doc(act)),
                None => base.or(month),
            };
            let Some(target) = target else {
                continue;
            };
            let debit = pay::amount(row, PaymentLine::F.amount)?
                + pay::amount(row, PaymentLine::F.pdfo)?
                + pay::amount(row, PaymentLine::F.military_levy)?;
            if debit.is_positive() {
                out.entry((emp, account)).or_default().push((target, debit));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn nets(rows: &[(&str, Category, &str)]) -> BTreeMap<(String, Category), Amount> {
        rows.iter()
            .map(|(acc, c, n)| ((acc.to_string(), *c), a(n)))
            .collect()
    }

    #[test]
    fn one_category_takes_what_the_document_posted() {
        // The demo database: November on 661 is 9 653,88 by the lines and 9 653,89 as posted.
        let out = to_posted(nets(&[("661", Category::Wage, "9653.88")]), |_| {
            a("9653.89")
        });
        assert_eq!(
            out,
            vec![(("661".to_string(), Category::Wage), a("9653.89"))]
        );
    }

    #[test]
    fn categories_of_one_account_share_the_posted_sum() {
        // 663: the employer's days of sick pay and the Fund's, 2 538,88 + 2 538,88 by the lines,
        // posted 5 077,77: the shares add up to it
        let out = to_posted(
            nets(&[
                ("663", Category::SickEmployer, "2538.88"),
                ("663", Category::Outside, "2538.88"),
            ]),
            |_| a("5077.77"),
        );
        let sum: Amount = out.iter().map(|(_, n)| *n).sum();
        assert_eq!(sum, a("5077.77"));
    }

    #[test]
    fn a_net_not_positive_leaves_the_difference_to_the_largest() {
        let out = to_posted(
            nets(&[
                ("661", Category::Wage, "7700.01"),
                ("661", Category::Outside, "-100.00"),
            ]),
            |_| a("7600.00"),
        );
        assert_eq!(
            out,
            vec![
                (("661".to_string(), Category::Wage), a("7700.00")),
                (("661".to_string(), Category::Outside), a("-100.00")),
            ]
        );
    }

    #[test]
    fn an_account_the_document_did_not_post_has_nothing_to_pay() {
        let out = to_posted(nets(&[("663", Category::Outside, "19.24")]), |_| {
            Amount::ZERO
        });
        assert_eq!(
            out,
            vec![(("663".to_string(), Category::Outside), Amount::ZERO)]
        );
    }
}
