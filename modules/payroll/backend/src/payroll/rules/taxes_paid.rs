//! `payroll.payout_taxes_paid` (`Cl·Warn`, template Т6 `CoverageByDeadline`): the PDFO and the
//! military levy withheld from the income a «Виплата зарплати» paid, and the ESV charged on it, are
//! transferred by the payout's deadline (a payout through the bank must not go out without the
//! taxes and without any notice).
//!
//! * The deadline: for a payout through the bank, its day (ПКУ пп. 168.1.2: «під час виплати
//!   оподатковуваного доходу», the bank accepts the payment of the income only with the payment of
//!   the tax); from the cash desk, the third operational day after the day of the payout
//!   (пп. 168.1.4; an operational day is taken to be a working day of the calendar
//!   **(unverified)**). The military levy follows the same procedure (пп. 1.4 п. 16¹ підрозд. 10
//!   розд. XX).
//! * What the payout withheld. No document links a payment to the tax transfer, so the rule matches
//!   amounts, not documents. A wage row pays a month's net: the tax the accruals of that month
//!   withheld for the employee and the settlement account (Дт 661 / 663 Кт 641 / 642 of the
//!   documents dated in the month) is attributed in proportion to the paid part of the net (accrued
//!   − withheld − deductions); the payment that completes the net takes the rest. A row of a
//!   civil-law or gig act pays the act's net: the tax the act withheld on its date (Дт 663 / 685 Кт
//!   641 / 642) is attributed the same way, in proportion to the paid part of `toPay`, cumulatively
//!   per act. A fee advance before its act (a row on 663 / 685 without an act) withholds its taxes
//!   itself (its fields «ПДФО / військовий збір, що утримується при виплаті», пп. 168.1.2).
//! * The tax on income accrued and not paid (ПКУ пп. 168.1.5; ВЗ: пп. 1.4 п. 16¹ підрозд. 10
//!   розд. XX): the part of the tax of an act, or of an employee's wages for a month, that no
//!   payout dated by the deadline of the monthly period took is due by that deadline
//!   ([`Due::unpaid_income`]: 20 days for the declaration, пп. 49.18.1, then 10 days for the
//!   payment, п. 57.1, its last day moved off a day off). By default the count starts from the
//!   unmoved 20th day, as the DPS counts it: «не пізніше 30 календарних днів, наступних за місяцем
//!   нарахування доходу», ЗІР 103.07 № 40637; with the policy option
//!   `tax.paymentDueFromMovedDeadline` it starts from the 20th day moved by п. 49.20 (the shared
//!   rule). The rule checks it only after the deadline has passed (the end of the area or today):
//!   before that the income may still be paid.
//! * What covers it. The transfers to the budget (Дт 641 (ПДФО) / 642 (військовий збір) against
//!   money (30, 31, 33)), in date order, pay the oldest liability first: the opening balance of the
//!   tax entered by «Введення залишків», then the payouts in the order of their dates
//!   (cumulatively: one transfer may cover several payouts, and a transfer made before the payout
//!   counts). A payout is covered by its deadline when the transfers up to the deadline reach the
//!   liabilities before it plus its own tax.
//! * ESV (абз. 2 ч. 8 ст. 9 Закону № 2464-VI): «під час кожної виплати заробітної плати … одночасно
//!   з видачею зазначених сум» the employer pays the contribution charged on these payments, on the
//!   day of the payout from the bank and from the cash desk alike. A payout's share of it is the
//!   same share of the net as for the tax. The ESV of a month is what the documents charged for the
//!   employee (`payroll.taxes`); for a month not computed yet, it is the rate on its ESV-able
//!   accruals ([`month_esv`]); for an act, it is the act's ESV on the part of the fee its payouts
//!   pay. A fee advance before its act carries no ESV. The law's exception («внесок, нарахований на
//!   ці виплати, вже сплачений у строки, встановлені абзацом першим») is the cumulative coverage:
//!   the ESV of a month transferred by the 20th covers a later payout of that month. The books do
//!   not know of a recognized overpayment (the same exception), hence a warning.
//! * A warning, never an error: the books record the fact; the finding names the amount and the
//!   deadline (and how much had been transferred by then). If it is paid late, the finding stays,
//!   as the late payment it is (ст. 126, 127 ПКУ).

use std::collections::{BTreeMap, HashMap, HashSet};

use engine::calendar::{FilingPeriod, NormCalendar, PaymentCount};
use engine::invariants::{CoverageByDeadline, Deadline, Event, Uncovered};
use engine::prelude::*;
use engine::{Area, Basis, CheckCtx, Cost, Finding, Gate, Level, Outcome, RuleMeta};
use kernel::{Exact, Rounding};
use serde_json::json;

use crate::payroll::calc::{Env, PayrollDocs, doc_period};
use crate::payroll::documents::gph_act::advance::Allocations;
use crate::payroll::documents::gph_act::{GPH_ACT, GphActHeader};
use crate::payroll::documents::salary_payment::{
    PAYMENT_DOC, PaymentLine, SalaryPaymentHeader, T_PAYMENTS, row_act,
};
use crate::payroll::model::catalogs::accrual_kind::Kinds;
use crate::payroll::model::rates::Rates;
use crate::payroll::registers::payroll_accruals::accrual_moves;
use crate::payroll::registers::payroll_taxes::{tax, tax_facts};
use crate::payroll::rules::{far_future, in_area};
use engine::format::money;
use engine::typed::TypedRow;

/// Code of `payroll.payout_taxes_paid`.
pub const PAYOUT_TAXES_PAID_CODE: &str = "payroll.payout_taxes_paid";

/// The number of taxes checked.
const N: usize = 3;

/// The index of ESV in [`TAXES`]. ESV is not withheld from the income but charged on it (Дт 23 / 91
/// / 92 / 93 Кт 651), is due on the day of the payout from the bank and from the cash desk alike,
/// and has no deadline for income accrued and not paid (its own deadline, the 20th day of the next
/// month, абз. 1 ч. 8 ст. 9 Закону № 2464-VI, is outside this rule).
const ESV: usize = 2;

/// An amount per tax judged, in the order of [`TAXES`].
type Taxes = [Decimal; N];

/// No tax.
const NO_TAXES: Taxes = [Decimal::ZERO; N];

/// Sums by (employee, month).
type Sums = HashMap<(String, Period), Decimal>;

/// The taxes checked: (event code, item of the «Податки» catalog, label); each one's account comes
/// from its card ([`TaxRefs`]).
const TAXES: [(&str, &str, &str); N] = [
    ("PDFO", tax::PDFO_ITEM, "ПДФО"),
    ("MILITARY_LEVY", tax::MILITARY_LEVY_ITEM, "військовий збір"),
    ("ESV", tax::ESV_ITEM, "єдиний внесок"),
];

/// The items of [`TAXES`] in the database and their settlement accounts
/// (`engine::core_catalogs::tax_settlement`); `None` if the database has no such item.
struct TaxRefs {
    items: [Option<String>; N],
    accounts: [Option<String>; N],
}

impl TaxRefs {
    fn load(ctx: &CheckCtx<'_>) -> Result<Self> {
        let mut out = TaxRefs {
            items: [None, None, None],
            accounts: [None, None, None],
        };
        for (k, (_, code, _)) in TAXES.iter().enumerate() {
            if let Some(s) = engine::core_catalogs::tax_settlement(&ctx.read, code)? {
                out.items[k] = Some(s.id().to_string());
                out.accounts[k] = Some(s.account().to_string());
            }
        }
        Ok(out)
    }
}

/// The wage settlement accounts whose net a payment pays.
const WAGE_ACCOUNTS: &[&str] = &[
    engine::acc::WAGES.code(),
    engine::acc::OTHER_EMPLOYEE_PAYMENTS.code(),
];

/// The core's opening balance document.
const OPENING_BALANCE: &str = "opening_balance";

/// Money accounts a transfer to the budget is made from.
fn is_money(account: &str) -> bool {
    engine::acc::MONEY
        .members()
        .iter()
        .any(|p| account.starts_with(p.code()))
}

/// The deadline of a payout: its day (bank) or, from the cash desk, the norm's number of
/// operational days after it (пп. 168.1.4 ПКУ: «протягом трьох операційних днів з дня, що настає за
/// днем … виплати»; `payroll.pdfo_cash_payment_days` in force on the day of the payout). ESV is due
/// on the day of the payout from the cash desk too: «одночасно з видачею зазначених сум»,
/// «одночасно з отриманням (перерахуванням) коштів на оплату праці» (абз. 2 ч. 8 ст. 9 Закону
/// № 2464-VI; the three operational days of пп. 168.1.4 ПКУ apply only to the PDFO).
fn deadline_of(ctx: &dyn PostingReads, date: Date, cash: bool, k: usize) -> Result<Date> {
    if !cash || k == ESV {
        return Ok(date);
    }
    let days = crate::payroll::model::norms::PDFO_CASH_PAYMENT_DAYS
        .on(ctx, date)?
        .get();
    Ok(working_days_after(&NormCalendar::load(ctx)?, date, days))
}

/// The `n`-th working day after `date` (an operational day is a working day in the core calendar).
fn working_days_after(cal: &NormCalendar, date: Date, n: i64) -> Date {
    let mut d = date;
    let mut counted = 0;
    while counted < n {
        // saturate: the next day of a date of the program (`kernel::MIN_YEAR…MAX_YEAR`) always exists; the fallback is never taken
        d = d.succ_opt().unwrap_or(d);
        if cal.is_working_day(d) {
            counted += 1;
        }
    }
    d
}

/// One payout: the tax it withheld (for ESV, the contribution charged on it), per tax code.
struct Payout {
    doc: Document,
    title: String,
    withheld: Taxes,
}

/// The deadline for the tax on income accrued in a month and not paid (ПКУ пп. 168.1.5: the
/// deadlines of the monthly period). The declaration is due within the days of пп. 49.18.1 after
/// the month (the core norm `tax_filing_days_month`), and the payment within the days of п. 57.1
/// абз. 1 after that deadline (`tax_payment_days`); a last day on a day off moves to the next
/// operational day while абз. 13 п. 57.1 is in force (Закон № 466-IX, from 23.05.2020). ПКУ ред.
/// від 01.11.2026, прочитано. The shared deadline rule of the core
/// ([`NormCalendar::declaration_deadlines`]) decides whether the days count from the 20th day or
/// from the 20th day moved off a day off by п. 49.20: by default (а) from the unmoved day, as the
/// DPS counts it («не пізніше 30 календарних днів, наступних за місяцем нарахування доходу», the
/// last day moved off a day off, ЗІР 103.07 № 40637); (б) from the moved day, with the policy
/// option `tax.paymentDueFromMovedDeadline`. November 2026: (а) 30.11 + 30 = 30.12.2026 (середа);
/// (б) 20.12 (неділя) → 21.12 + 10 = 31.12.2026 (четвер).
struct Due {
    cal: NormCalendar,
    count: PaymentCount,
}

impl Due {
    /// The deadline for unpaid income for the month of `date`.
    fn unpaid_income(&self, date: Date) -> Result<Date> {
        let end = Period::of(date).last_day();
        Ok(self
            .cal
            .declaration_deadlines(FilingPeriod::Month, end, self.count)?
            .pay)
    }
}

/// The part of the tax `withheld` from a net of `net` that the payouts reaching `paid` of it took:
/// proportional, to the kopeck by the program's money rounding, half away from zero
/// (`Rounding::Kopeck`; scenario `payroll/payout-taxes-share-half-kopeck-away-from-zero`). A net of
/// zero or less takes the whole tax.
fn attributed(withheld: Decimal, paid: Decimal, net: Decimal) -> Decimal {
    let share = if net <= Decimal::ZERO {
        Decimal::ONE
    } else {
        (paid / net).clamp(Decimal::ZERO, Decimal::ONE)
    };
    Exact::new(withheld * share)
        .round(Rounding::Kopeck)
        .decimal()
}

/// An act with the tax it withheld and what the payouts took of it.
struct ActTax {
    doc: Document,
    /// What the payouts of the act pay: `toPay` less the part an advance before it paid.
    to_pay: Decimal,
    /// The PDFO and the military levy the act withheld itself (less the advance before it);
    /// the ESV the act charged on the part of the fee its payouts pay.
    withheld: Taxes,
    /// The net paid by the payouts so far.
    paid: Decimal,
    /// The tax the payouts dated by [`Due::unpaid_income`] took.
    taken: Taxes,
}

impl ActTax {
    /// The tax that a payout of `amount` on `date` takes: its share of `toPay`, cumulative per act.
    /// No PDFO or military levy after the unpaid-income deadline, because that tax was due by it;
    /// ESV on every payout (that deadline does not apply to ESV).
    fn attribute(&mut self, amount: Decimal, date: Date, due: &Due) -> Result<Taxes> {
        let before = self.paid;
        let after = before + amount;
        self.paid = after;
        let late = date > due.unpaid_income(self.doc.date)?;
        let mut out = NO_TAXES;
        for (k, w) in out.iter_mut().enumerate() {
            if late && k != ESV {
                continue;
            }
            let att = |p: Decimal| attributed(self.withheld[k], p, self.to_pay);
            *w = att(after) - att(before);
            self.taken[k] += *w;
        }
        Ok(out)
    }
}

/// The posted acts of the organization with the tax each withheld.
fn act_taxes(ctx: &CheckCtx<'_>, org: &Id) -> Result<HashMap<Id, ActTax>> {
    let acts = ctx.read.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![GPH_ACT.to_string()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    let mut out = HashMap::new();
    let mut advances = Allocations::default();
    for a in acts {
        // An advance before the act paid its part of the fee and withheld its taxes: the payouts of
        // the act pay the rest of `toPay` and carry the rest of the tax.
        let taken = advances.act(&ctx.read, &a)?;
        let tax = |f: &str, adv: Amount| -> Result<Decimal> {
            Ok((a.header.get_amount(f)? - adv).decimal().max(Decimal::ZERO))
        };
        let full = a.header.get_amount("toPay")?.decimal();
        let to_pay = (full - taken.net().decimal()).max(Decimal::ZERO);
        // The act charged ESV on the whole fee (the advance before the act charged none). The
        // payouts of the act carry the part of the fee they pay (абз. 2 ч. 8 ст. 9 Закону
        // № 2464-VI); the part the advance paid is due by the deadline of абз. 1. An act without
        // its ЄСВ (not computed) has nothing to pay with the payouts.
        let esv = match a.header.read(GphActHeader::F.esv)? {
            Some(v) => v.decimal(),
            None => Decimal::ZERO,
        };
        let withheld = [
            tax("pdfo", taken.pdfo())?,
            tax("militaryLevy", taken.military_levy())?,
            attributed(esv, to_pay, full),
        ];
        out.insert(
            a.id,
            ActTax {
                to_pay,
                withheld,
                paid: Decimal::ZERO,
                taken: NO_TAXES,
                doc: a,
            },
        );
    }
    Ok(out)
}

/// An employee's net and withheld taxes for a month on a settlement account, with the accrued
/// amount (which sets the account's share of the employee's ESV for the month) and the ESV charged
/// on that net.
#[derive(Default, Clone, Copy)]
struct MonthNet {
    net: Decimal,
    accrued: Decimal,
    withheld: Taxes,
}

/// Monthly nets by (employee, account, month), from the entries of documents that are not payments
/// or acts (`skip`: an act is paid by its own rows, [`ActTax`]).
fn month_nets(
    ctx: &CheckCtx<'_>,
    org: &Id,
    skip: &HashSet<Id>,
    taxes: &TaxRefs,
) -> Result<HashMap<(String, String, Period), MonthNet>> {
    let items = &taxes.items;
    let mut out: HashMap<(String, String, Period), MonthNet> = HashMap::new();
    for account in WAGE_ACCOUNTS {
        for e in ctx.read.gl_entries(&EntryQuery {
            org: Some(*org),
            account: Some((*account).to_string()),
            ..Default::default()
        })? {
            if skip.contains(&e.recorder_id) {
                continue;
            }
            let g = &e.entry;
            let p = Period::of(e.moment.date);
            if g.cr.starts_with(account)
                && let Some(emp) = g.cr_sub[0].clone()
            {
                let m = out.entry((emp, (*account).to_string(), p)).or_default();
                m.net += g.amount.decimal();
                m.accrued += g.amount.decimal();
            }
            if g.dr.starts_with(account)
                && let Some(emp) = g.dr_sub[0].clone()
            {
                let m = out.entry((emp, (*account).to_string(), p)).or_default();
                m.net -= g.amount.decimal();
                for (k, (item, tax_account)) in items.iter().zip(&taxes.accounts).enumerate() {
                    if k != ESV
                        && tax_account.as_deref().is_some_and(|a| g.cr.starts_with(a))
                        && item.is_some()
                        && g.cr_sub[0] == *item
                    {
                        m.withheld[k] += g.amount.decimal();
                    }
                }
            }
        }
    }
    month_esv(ctx, org, skip, &mut out)?;
    Ok(out)
}

/// The ESV charged on the monthly nets (абз. 2 ч. 8 ст. 9 Закону № 2464-VI: «нарахований на ці
/// виплати єдиний внесок»). For a month whose monthly payroll is posted, it is the ESV the
/// documents charged for the employee and the month (`payroll.taxes`, the month of action; an act
/// carries its own, [`ActTax`]). For a month not computed yet (the first half of the month, a
/// vacation or a dismissal paid before the monthly payroll, which charges their ESV, ст. 8), it is
/// the employee's rate on the month's ESV-able accruals within the maximum base, as the payroll
/// will charge them (without the minimum base, since the month is not over; not estimated for a
/// specialist of a Дія Сіті resident). The ESV of an employee and a month is split between the
/// settlement accounts in proportion to the accrued amounts.
fn month_esv(
    ctx: &CheckCtx<'_>,
    org: &Id,
    skip: &HashSet<Id>,
    nets: &mut HashMap<(String, String, Period), MonthNet>,
) -> Result<()> {
    if nets.is_empty() {
        return Ok(());
    }
    let computed = PayrollDocs::load(&ctx.read, org, None)?.by_period;
    let nobody = None;
    let mut charged = Sums::new();
    for t in tax_facts(&ctx.read, org, None, far_future(), nobody)? {
        if t.tax == tax::ESV && !skip.contains(&t.recorder) {
            *charged
                .entry((t.employee.to_string(), t.action))
                .or_default() += t.amount.decimal();
        }
    }
    let kinds = Kinds::load(&ctx.read)?;
    let mut base = Sums::new();
    for f in accrual_moves(&ctx.read, org, None, far_future(), nobody)? {
        let month = f.esv_period();
        if skip.contains(&f.recorder) || computed.contains_key(&month) {
            continue;
        }
        if kinds.get(&f.kind).is_some_and(|k| k.esv) {
            *base.entry((f.employee.to_string(), month)).or_default() += f.amount.decimal();
        }
    }
    // Sums what was accrued to each employee and month across the settlement accounts.
    let mut accrued = Sums::new();
    for ((emp, _, p), m) in nets.iter() {
        *accrued.entry((emp.clone(), *p)).or_default() += m.accrued;
    }
    let mut esv = Sums::new();
    let mut env: Option<Env<'_>> = None;
    for (emp, p) in accrued.keys() {
        let key = (emp.clone(), *p);
        let v = if computed.contains_key(p) {
            // No ESV is charged for the employee and the month, so there is nothing to pay with the
            // payout.
            let Some(v) = charged.get(&key) else {
                continue;
            };
            *v
        } else {
            let Some(b) = base.get(&key).copied() else {
                continue;
            };
            if b <= Decimal::ZERO {
                continue;
            }
            // The records of the organization, loaded once for the first month to estimate.
            if env.is_none() {
                env = Some(Env::load(&ctx.read, *org)?);
            }
            let Some(emp) = env.as_ref().and_then(|e| {
                e.persons
                    .values()
                    .flatten()
                    .find(|r| r.id.to_string() == *emp)
            }) else {
                continue;
            };
            let rates = Rates::of_month(&ctx.read, org, *p)?;
            // A specialist of a Дія Сіті resident pays the minimum contribution on the preferential
            // income (ч. 14¹ ст. 8): not estimated before the payroll of the month.
            if rates.diia_percent_for(emp).is_some() {
                continue;
            }
            let b = b.min(rates.max_base.decimal());
            Exact::new(b * rates.esv_percent_for(emp.disabled).fraction())
                .round(Rounding::Kopeck)
                .decimal()
        };
        esv.insert(key, v);
    }
    for ((emp, _, p), m) in nets.iter_mut() {
        let key = (emp.clone(), *p);
        let (Some(v), Some(total)) = (esv.get(&key), accrued.get(&key)) else {
            continue;
        };
        m.withheld[ESV] = attributed(*v, m.accrued, *total);
    }
    Ok(())
}

/// The organization's posted payouts in date order, each with the tax it withheld, and the acts
/// with how much of their tax the payouts took.
fn payouts(ctx: &CheckCtx<'_>, org: &Id, taxes: &TaxRefs, due: &Due) -> Result<Payouts> {
    let docs = ctx.read.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![PAYMENT_DOC.to_string()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    let mut acts = act_taxes(ctx, org)?;
    let ids: HashSet<Id> = docs
        .iter()
        .map(|d| d.id)
        .chain(acts.keys().copied())
        .collect();
    let nets = month_nets(ctx, org, &ids, taxes)?;
    // What the payments before paid of a month: (employee, account, month) → paid.
    let mut paid: HashMap<(String, String, Period), Decimal> = HashMap::new();
    // The tax the payouts dated by the term of the unpaid income took of a month.
    let mut taken: HashMap<(String, String, Period), Taxes> = HashMap::new();
    let mut out = Vec::with_capacity(docs.len());
    // The tax that a paid amount of a month takes: its share of the net, cumulative per month. No
    // PDFO or military levy after the unpaid-income deadline (пп. 168.1.5), because that tax was
    // due by it; ESV on every payout.
    let attribute = |paid: &mut HashMap<(String, String, Period), Decimal>,
                     taken: &mut HashMap<(String, String, Period), Taxes>,
                     key: (String, String, Period),
                     amount: Decimal,
                     date: Date|
     -> Result<Taxes> {
        let mut out = NO_TAXES;
        let Some(m) = nets.get(&key).copied() else {
            return Ok(out);
        };
        // saturate: a net not paid out yet: 0 paid before this payment
        let before = paid.get(&key).copied().unwrap_or_default();
        let after = before + amount;
        paid.insert(key.clone(), after);
        let late = date > due.unpaid_income(key.2.last_day())?;
        let t = taken.entry(key).or_default();
        for (k, w) in out.iter_mut().enumerate() {
            if late && k != ESV {
                continue;
            }
            let att = |p: Decimal| attributed(m.withheld[k], p, m.net);
            *w = att(after) - att(before);
            t[k] += *w;
        }
        Ok(out)
    };
    for doc in docs {
        let month = doc_period(&doc)?;
        let mut withheld = NO_TAXES;
        let add_to = |withheld: &mut Taxes, w: Taxes| {
            for (s, v) in withheld.iter_mut().zip(w) {
                *s += v;
            }
        };
        for row in doc.rows(T_PAYMENTS) {
            // A row of an act pays the act's net, so it takes its share of the act's tax.
            if let Some(act) = row_act(&ctx.read, &doc, row)?
                && let Some(a) = acts.get_mut(&act)
            {
                let w = a.attribute(row.get_amount("amount")?.decimal(), doc.date, due)?;
                add_to(&mut withheld, w);
                continue;
            }
            let (pdfo, ml) = (row.get_amount("pdfo")?, row.get_amount("militaryLevy")?);
            if !pdfo.is_zero() || !ml.is_zero() {
                // A fee advance before its act: the payment withholds the taxes itself. There is no
                // ESV, because the act charges it (the row has its own warning,
                // `salary_payment::advance_esv`).
                withheld[0] += pdfo.decimal();
                withheld[1] += ml.decimal();
                continue;
            }
            let account = row.text_at(PaymentLine::F.account)?;
            let Some(emp) = row.get_id("employee")? else {
                continue;
            };
            if !WAGE_ACCOUNTS.contains(&account.as_str()) {
                continue;
            }
            let amount = row.get_amount("amount")?.decimal();
            let mut add = |w: Taxes| add_to(&mut withheld, w);
            match month {
                Some(m) => add(attribute(
                    &mut paid,
                    &mut taken,
                    (emp.to_string(), account.clone(), m),
                    amount,
                    doc.date,
                )?),
                None => {
                    // A payment without «За місяць» pays the employee's oldest unpaid nets first
                    // (including the opening balance of 661), and the rest goes to the month of its
                    // date.
                    let mut months: Vec<Period> = nets
                        .keys()
                        .filter(|(e, a, p)| {
                            *e == emp.to_string() && *a == account && *p <= Period::of(doc.date)
                        })
                        .map(|(_, _, p)| *p)
                        .collect();
                    months.sort();
                    let mut left = amount;
                    for p in months {
                        let key = (emp.to_string(), account.clone(), p);
                        // saturate: a month without the employee's net on the account: 0 to pay
                        let net = nets.get(&key).map_or(Decimal::ZERO, |m| m.net);
                        // saturate: a month without the employee's payments on the account: nothing
                        // paid
                        let rest = net - paid.get(&key).copied().unwrap_or_default();
                        if rest <= Decimal::ZERO || left <= Decimal::ZERO {
                            continue;
                        }
                        let take = rest.min(left);
                        add(attribute(&mut paid, &mut taken, key, take, doc.date)?);
                        left -= take;
                    }
                    if left > Decimal::ZERO {
                        let key = (emp.to_string(), account.clone(), Period::of(doc.date));
                        add(attribute(&mut paid, &mut taken, key, left, doc.date)?);
                    }
                }
            }
        }
        // saturate: a document without a title shows an empty one
        let title = ctx.read.document_title(&doc.id)?.unwrap_or_default();
        out.push(Payout {
            doc,
            title,
            withheld,
        });
    }
    out.sort_by_key(|p| p.doc.date);
    // The tax on a month's wages not paid out by the unpaid-income deadline.
    let mut wages: Vec<WageDue> = nets
        .iter()
        .filter(|(_, m)| m.withheld[..ESV].iter().any(|w| *w > Decimal::ZERO))
        .map(|(key, m)| {
            // saturate: a month whose taxes no payment has taken yet: 0 taken
            let t = taken.get(key).copied().unwrap_or_default();
            // ESV has no unpaid-income deadline here (its own deadline is the 20th, абз. 1 ч. 8
            // ст. 9).
            WageDue {
                employee: key.0.clone(),
                month: key.2,
                left: [m.withheld[0] - t[0], m.withheld[1] - t[1], Decimal::ZERO],
            }
        })
        .collect();
    wages.sort_by(|a, b| (a.month, &a.employee).cmp(&(b.month, &b.employee)));
    Ok((out, acts, wages))
}

/// The payouts, the acts with what the payouts took of their tax, and the tax of the wages not
/// paid out by the term of the unpaid income.
type Payouts = (Vec<Payout>, HashMap<Id, ActTax>, Vec<WageDue>);

/// The tax on an employee's wages for a month (the month's accrual documents, Дт 661 / 663 Кт 641 /
/// 642) that the payouts dated by the unpaid-income deadline did not take.
struct WageDue {
    employee: String,
    month: Period,
    left: Taxes,
}

/// One liability to the budget: a payout (the deadline of its payment) or the tax of an act
/// not paid out by the term of the unpaid income (пп. 168.1.5).
struct Liability<'a> {
    date: Date,
    deadline: Date,
    document: Option<Id>,
    title: std::borrow::Cow<'a, str>,
    amount: Decimal,
    /// The tax of an income accrued and not paid (an act, the wages of a month).
    unpaid: bool,
    /// The key of the event (without the tax).
    key: serde_json::Value,
}

/// The area's payouts with tax not transferred by the deadline: one event per payout and tax, with
/// the uncovered part as the amount. Coverage is computed here over the whole history (see the
/// module documentation).
fn uncovered_payouts(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Vec<Event>> {
    let taxes = TaxRefs::load(ctx)?;
    // The day of the check: the tax of an unpaid income is judged after its term only.
    let today = area.to.unwrap_or_else(|| ctx.read.today());
    // The 10 days of payment count from the unmoved deadline of the declaration (the DPS, ЗІР
    // 103.07 № 40637), or from the moved one by the policy option.
    let due = Due {
        cal: NormCalendar::load(&ctx.read)?,
        count: PaymentCount::of_policy(&ctx.read.policy(org, today)?)?,
    };
    let (list, acts, wages) = payouts(ctx, org, &taxes, &due)?;
    let mut titles: HashMap<Id, String> = HashMap::new();
    // The acts and the wages past the term of the unpaid income, each with its term.
    let mut overdue_acts: Vec<(&ActTax, Date)> = Vec::new();
    for a in acts.values() {
        let term = due.unpaid_income(a.doc.date)?;
        if term < today {
            overdue_acts.push((a, term));
        }
    }
    overdue_acts.sort_by_key(|(a, _)| (a.doc.date, a.doc.number.clone()));
    for (a, _) in &overdue_acts {
        // saturate: a document without a title shows an empty one
        let t = ctx.read.document_title(&a.doc.id)?.unwrap_or_default();
        titles.insert(a.doc.id, t);
    }
    let mut overdue_wages: Vec<(&WageDue, Date)> = Vec::new();
    for w in &wages {
        let term = due.unpaid_income(w.month.last_day())?;
        if term < today {
            overdue_wages.push((w, term));
        }
    }
    if !list.iter().any(|p| in_area(area, Period::of(p.doc.date)))
        && !overdue_acts
            .iter()
            .any(|(_, term)| in_area(area, Period::of(*term)))
        && !overdue_wages
            .iter()
            .any(|(_, term)| in_area(area, Period::of(*term)))
    {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for (k, (code, _, label)) in TAXES.iter().enumerate() {
        let (Some(item), Some(account)) = (taxes.items[k].clone(), taxes.accounts[k].clone())
        else {
            continue;
        };
        let account = account.as_str();
        // The opening liability and the transfers to the budget, by date.
        let mut opening = Decimal::ZERO;
        let mut transfers: BTreeMap<Date, Decimal> = BTreeMap::new();
        let mut kinds: HashMap<Id, bool> = HashMap::new();
        for e in ctx.read.gl_entries(&EntryQuery {
            org: Some(*org),
            account: Some((*account).to_string()),
            ..Default::default()
        })? {
            let g = &e.entry;
            if g.dr.starts_with(account)
                && g.dr_sub[0].as_deref() == Some(item.as_str())
                && is_money(&g.cr)
            {
                *transfers.entry(e.moment.date).or_default() += g.amount.decimal();
            } else if g.cr.starts_with(account) && g.cr_sub[0].as_deref() == Some(item.as_str()) {
                let opening_doc = match kinds.get(&e.recorder_id) {
                    Some(v) => *v,
                    None => {
                        let v = ctx
                            .read
                            .document(&e.recorder_id)
                            .is_ok_and(|d| d.doc_type == OPENING_BALANCE);
                        kinds.insert(e.recorder_id, v);
                        v
                    }
                };
                if opening_doc {
                    opening += g.amount.decimal();
                }
            }
        }
        // The liabilities in date order: the payouts, and the tax of an act not paid out by the
        // term of the unpaid income on that term.
        let mut liabilities: Vec<Liability<'_>> = list
            .iter()
            .map(|p| {
                Ok(Liability {
                    date: p.doc.date,
                    deadline: deadline_of(
                        &ctx.read,
                        p.doc.date,
                        p.doc.header.text_at(SalaryPaymentHeader::F.method)? == "CASH",
                        k,
                    )?,
                    document: Some(p.doc.id),
                    title: std::borrow::Cow::Borrowed(p.title.as_str()),
                    amount: p.withheld[k],
                    unpaid: false,
                    key: json!({"document": p.doc.id}),
                })
            })
            .collect::<Result<_>>()?;
        // The term of the unpaid income is the PDFO's and the military levy's (пп. 168.1.5 ПКУ).
        for (a, d) in overdue_acts.iter().filter(|_| k != ESV) {
            let d = *d;
            liabilities.push(Liability {
                date: d,
                deadline: d,
                document: Some(a.doc.id),
                // saturate: the act's title in the liability: an act without a title shows empty
                title: std::borrow::Cow::Borrowed(titles.get(&a.doc.id).map_or("", String::as_str)),
                amount: a.withheld[k] - a.taken[k],
                unpaid: true,
                key: json!({"act": a.doc.id}),
            });
        }
        // The wages of a month accrued and not paid out by the term (пп. 168.1.5).
        for (w, d) in overdue_wages.iter().filter(|_| k != ESV) {
            let d = *d;
            liabilities.push(Liability {
                date: d,
                deadline: d,
                document: None,
                title: std::borrow::Cow::Owned(format!(
                    "Зарплата за {}: {}",
                    w.month.label_ua(),
                    ctx.name(&w.employee)
                )),
                amount: w.left[k],
                unpaid: true,
                key: json!({"employee": w.employee, "month": w.month}),
            });
        }
        liabilities.sort_by_key(|l| l.date);
        let mut required = opening;
        for l in &liabilities {
            let w = l.amount;
            if w <= Decimal::ZERO {
                continue;
            }
            let deadline = l.deadline;
            let transferred: Decimal = transfers
                .range(..=deadline)
                .map(|(_, a)| *a)
                .sum::<Decimal>();
            let covered = (transferred - required).max(Decimal::ZERO).min(w);
            required += w;
            let missing = w - covered;
            if missing <= Decimal::ZERO || !in_area(area, Period::of(l.date)) {
                continue;
            }
            let label = if k == ESV {
                format!(
                    "{}: єдиний внесок {}, нарахований на цю виплату, не сплачено одночасно з виплатою (абз. 2 ч. 8 ст. 9 Закону № 2464-VI); перераховано на {} — {}",
                    l.title,
                    money(Amount::new(w)),
                    kernel::format_date_ua(deadline),
                    money(Amount::new(covered)),
                )
            } else if l.unpaid {
                format!(
                    "{}: {} з нарахованого й не виплаченого до {} доходу {} не перераховано до бюджету до {} (перераховано {})",
                    l.title,
                    label,
                    kernel::format_date_ua(deadline),
                    money(Amount::new(w)),
                    kernel::format_date_ua(deadline),
                    money(Amount::new(covered)),
                )
            } else {
                format!(
                    "{}: {} з виплаченого доходу {} не перераховано до бюджету до {} (перераховано {})",
                    l.title,
                    label,
                    money(Amount::new(w)),
                    kernel::format_date_ua(deadline),
                    money(Amount::new(covered)),
                )
            };
            let mut key = l.key.clone();
            key["tax"] = json!(code);
            out.push(Event {
                key,
                date: l.date,
                document: l.document,
                amount: kernel::Exact::new(missing),
                label,
                deadline: Some(deadline),
            });
        }
    }
    Ok(out)
}

/// The uncovered part is the amount of the event (computed in [`uncovered_payouts`]).
fn nothing_more(_: &CheckCtx<'_>, _: &Id, _: &Event, _: Date) -> Result<Decimal> {
    Ok(Decimal::ZERO)
}

fn message(u: &Uncovered<'_>) -> String {
    format!(
        "{}; не сплачено {}",
        u.event.label,
        money(Amount::new(u.missing.decimal()))
    )
}

/// Always a warning: the deadline the template puts on a finding before it would turn it into
/// an error after the deadline.
fn finish(mut f: Finding, _: &Uncovered<'_>) -> Finding {
    f.deadline = None;
    f
}

/// `payroll.payout_taxes_paid`.
pub const PAYOUT_TAXES_PAID: CoverageByDeadline = CoverageByDeadline::new(
    PAYOUT_TAXES_PAID_CODE,
    "ПДФО, військовий збір і єдиний внесок з виплаченої зарплати перераховано в строк виплати, а ПДФО і військовий збір з нарахованої й не виплаченої винагороди за актом — у місячний строк",
    "ПКУ пп. 168.1.2 (податок сплачується під час виплати оподатковуваного доходу; банк приймає платіжний документ на виплату лише разом із платіжною інструкцією на перерахування податку), пп. 168.1.4 (виплата готівкою з каси — протягом трьох операційних днів з дня, що настає за днем виплати), пп. 168.1.5 (податок з нарахованого, але не виплаченого доходу — у строки місячного податкового періоду: пп. 49.18.1, п. 57.1; типово, як рахує ДПС, — не пізніше 30 календарних днів після місяця нарахування, з перенесенням останнього дня з вихідного, ЗІР 103.07 № 40637), пп. 1.4 п. 16¹ підрозд. 10 розд. XX (військовий збір — у порядку розд. IV); Закон № 2464-VI, абз. 2 ч. 8 ст. 9 (під час кожної виплати заробітної плати єдиний внесок, нарахований на ці виплати, сплачується одночасно з видачею зазначених сум, і з каси теж; виняток — внесок на ці виплати вже сплачено в строк абз. 1 — до 20 числа наступного місяця)",
    uncovered_payouts,
    nothing_more,
    Deadline::Own,
)
.message(message)
.cause("Утриманий з виплаченого доходу податок перераховується до бюджету разом із виплатою (через банк) або протягом трьох операційних днів після виплати з каси; податок з винагороди за актом, не виплаченої до 30-го дня після місяця акта, — не пізніше цього дня (пп. 168.1.5 ПКУ); єдиний внесок, нарахований на виплачену зарплату, — одночасно з виплатою, і з каси теж, якщо внесок за цей місяць ще не сплачено (абз. 2 ч. 8 ст. 9 Закону № 2464-VI); у програмі немає списання з рахунку Дт 641 (ПДФО) / 642 (військовий збір) / 651 (ЄСВ) на цю суму до строку")
.fix("Перерахуйте податок або внесок документом «Списання з банківського рахунку» (Дт 641 / 642 / 651, податок в аналітиці) датою виплати; несвоєчасна сплата — підстава для штрафу (ст. 127 ПКУ, ст. 25 Закону № 2464-VI) і пені. Переплату ЄСВ, визнану звіркою з податковою, програма не враховує — тоді попередження про внесок можна не виконувати")
.finish(finish)
.meta(|m: RuleMeta| {
    m.norm(Basis::verified("ПКУ", "пп. 168.1.2", 2026, 11, 14))
        .also(Basis::verified("ПКУ", "пп. 168.1.4", 2026, 11, 14))
        .also(Basis::verified("ПКУ", "пп. 168.1.5", 2026, 11, 18))
        .also(Basis::verified(
            "ПКУ",
            "пп. 1.4 п. 16¹ підрозд. 10 розд. XX",
            2026,
            11,
            14,
        ))
        .also(Basis::verified(
            "Закон № 2464-VI",
            "абз. 2 ч. 8 ст. 9",
            2026,
            11,
            22,
        ))
        .area("payroll")
        .level(Level::L3)
        .gate(Gate::Close)
        .outcome(Outcome::Warn)
        .since("0.11.0")
        .cost(Cost::PerOrgPeriod)
        .legal_paths(&[PAYMENT_DOC])
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cash_deadline_is_the_third_working_day_after_the_payout() {
        let d = |s: &str| kernel::parse_date(s).unwrap();
        // The 3 operational days of пп. 168.1.4 ПКУ (the norm `payroll.pdfo_cash_payment_days`):
        // Friday 30.10.2026 → Monday 2, Tuesday 3, Wednesday 4 November.
        let cal = NormCalendar::builtin();
        assert_eq!(
            working_days_after(&cal, d("2026-10-30"), 3),
            d("2026-11-04")
        );
        // Monday 02.11.2026 → 3, 4, 5 November
        assert_eq!(
            working_days_after(&cal, d("2026-11-02"), 3),
            d("2026-11-05")
        );
    }

    #[test]
    fn the_term_of_the_unpaid_income_is_the_30th_day_after_the_month_by_default() {
        let d = |s: &str| kernel::parse_date(s).unwrap();
        let due = |count| Due {
            cal: NormCalendar::builtin(),
            count,
        };
        let (a, b) = (due(PaymentCount::FromUnmoved), due(PaymentCount::FromMoved));
        let unpaid_income_deadline = |date, due: &Due| due.unpaid_income(date).unwrap();
        // November 2026: the 20th day (20.12) is a Sunday. The DPS (ЗІР 103.07 № 40637) counts
        // 30.11 + 30 = 30.12.2026, Wednesday; from the moved day, 21.12 + 10 = 31.12.2026.
        assert_eq!(unpaid_income_deadline(d("2026-11-30"), &a), d("2026-12-30"));
        assert_eq!(unpaid_income_deadline(d("2026-11-15"), &b), d("2026-12-31"));
        // April 2026: 30.04 + 30 = 30.05, a Saturday, moved to Monday 01.06 under both variants.
        assert_eq!(unpaid_income_deadline(d("2026-04-30"), &a), d("2026-06-01"));
        assert_eq!(unpaid_income_deadline(d("2026-04-30"), &b), d("2026-06-01"));
        // September 2026: 30.09 + 30 = 30.10, Friday
        assert_eq!(unpaid_income_deadline(d("2026-09-30"), &a), d("2026-10-30"));
    }
}
