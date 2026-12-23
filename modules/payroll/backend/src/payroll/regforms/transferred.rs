//! 4ДФ графи 4, 5 by the actual transfer to the budget: salary follows the special rule below, the
//! other cases the literal rule «за фактом перерахування».
//!
//! Порядок № 4 (наказ Мінфіну від 13.01.2015 № 4 у ред. № 243), розд. II, підрозд. 2, п. 4, пп. 2:
//! графа 4 is «фактична сума перерахованого податку на доходи фізичних осіб до бюджету у звітному
//! періоді», графа 5 «фактична сума перерахованого збору до бюджету»; графа 3: «Заробітну плату, що
//! виплачується у встановлені терміни в наступному місяці, має бути відображено в додатку 4ДФ за
//! той період, у який входить попередній місяць» (the special rule; its tax is in the 4ДФ of the
//! accrual month).
//!
//! The budget gets one tax payment for many persons, so a person's columns are built in two steps,
//! month by month from the first month with taxes in the books:
//!
//! 1. **The tax withheld from the income paid** in the month by «Виплата зарплати» (ПКУ
//!    пп. 168.1.2: the tax goes to the budget when the income is paid); a salary paid in term in
//!    the next month counts in the accrual month ([`super::paid::df_payment_month`]).
//! 2. **The difference with the budget.** The taxes that bank and cash documents paid in the month
//!    (Дт 641 / 642 «ПДФО» / «Військовий збір» Кт 30, 31, 33, less the refunds), less the taxes of
//!    the other 4ДФ income (ознаки 157, 109, with their own columns), less the taxes of the
//!    previous month's salary paid in term in this one (shown in its month) and the tax owed by the
//!    opening balances (filed by the previous program), plus the taxes of this month's salary paid
//!    in term in the next one, are compared with step 1:
//!    * if more was paid, it goes first to the persons whose accrued tax (графа 4а, the surcharge
//!      of Дія Сіті included) is not yet shown in графа 4 of any month (the tax paid before the
//!      income, case 2; the surcharge paid later, case 4), in proportion to it; the rest is an
//!      overpayment, split between the persons in proportion to графа 4а of the month (case 3);
//!    * if less was paid, the shortfall comes first from the persons whose графа 4 of earlier
//!      months already showed the tax of the income paid now (case 2, the month the income is
//!      paid), in proportion to it; the rest is an underpayment, taken from step 1 in proportion.
//!
//! This module decides what the Порядок does not define: how one payment is split between persons
//! (above), an overpayment that belongs to no person (a warning), графа 3 (unchanged: the income
//! paid) and the term «у строк» (ст. 115 КЗпП, seven days).

use std::collections::{BTreeMap, BTreeSet};

use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::AnyDocRef;

use crate::hr::Employee;
use crate::payroll::calc::{AccrualRow, T_TAXES, accrual_rows, doc_period};
use crate::payroll::model::catalogs::accrual_kind::Kinds;
use crate::payroll::model::income_feature::IncomeFeature;
use crate::payroll::regforms::paid::{
    PaidPiece, df_payment_month, first_paid_month, spread_payments,
};
use crate::payroll::regforms::tax_calc::{DfRow, month_documents, other_income_rows};
use crate::payroll::rules::notices::PayrollFormNotice;

/// A (PDFO, military levy) pair.
type Pair = (Amount, Amount);

/// The record and the income code of a 4ДФ row.
type Key = (Id, IncomeFeature);

/// What the books give a month of the simulation.
#[derive(Debug, Default, Clone)]
struct MonthData {
    /// Step 1: the taxes withheld from the income paid that belong to the 4ДФ of the month.
    withheld: BTreeMap<Key, (Decimal, Decimal)>,
    /// The taxes of the salary of the previous month paid in term in this month.
    before: (Decimal, Decimal),
    /// The taxes of the salary of this month paid in term in the next one.
    after: (Decimal, Decimal),
    /// Графа 4а / 5а by record and code (the surcharge of Дія Сіті included).
    accrued: BTreeMap<Key, Pair>,
    /// The Дія Сіті PDFO surcharge in the month's графа 4а: the PDFO withheld at 5 % on the rows
    /// that carry it, and the surcharge.
    diia_surcharge: Option<Surcharge4a>,
    /// Paid to the budget: Дт 641 / 642 Кт 30, 31, 33 less the refunds.
    to_budget: Pair,
    /// Графи 4, 5 of the rows outside the payroll (ознаки 157, 109).
    other: Pair,
}

/// The графа 4а of a Дія Сіті month that does not comply with п. 2, 3 ч. 1 ст. 5 Закону № 1667-IX.
/// The program shows the PDFO surcharge in it next to the withheld 5 %, while ЗІР № 44759
/// (категорія 103.25) names only the PDFO «нарахованого та утриманого за ставкою 5 відс.», so the
/// warning names both sums.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Surcharge4a {
    /// The PDFO accrued and withheld on the rows of the persons with the surcharge (5 % of the
    /// preferential income, with the tax of their other income of the same code).
    withheld: Amount,
    /// The surcharge of пп. 170.14¹.5 ПКУ (18 % − 5 %).
    added: Amount,
}

impl Surcharge4a {
    /// The notice of «Перевірити» for month `p` (the position of the ДПС).
    fn notice(self, p: Period) -> Notice {
        Notice::new(
            PayrollFormNotice::DfDiiaSurchargeColumn4a,
            format!(
                "4ДФ за {}, графа 4а (ознаки 101, 102): за місяць невідповідності вимогам п. 2, 3 ч. 1 ст. 5 Закону № 1667-IX програма показує ПДФО {} грн — нарахований і утриманий {} грн і донарахований за рахунок резидента {} грн (пп. 170.14¹.5 ПКУ). Позиція ДПС (ЗІР, категорія 103.25, № 44759): у графі 4а — лише податок, нарахований і утриманий за ставкою 5 %, тобто {} грн; де показати донарахування, вона не каже. Перевірте перед поданням, якої позиції дотримуєтеся",
                p.label_ua(),
                kernel::format_amount_ua(self.withheld + self.added),
                kernel::format_amount_ua(self.withheld),
                kernel::format_amount_ua(self.added),
                kernel::format_amount_ua(self.withheld),
            ),
        )
    }
}

/// Графи 4, 5 of month `p` by record and income code, and the warnings of «Перевірити».
#[derive(Debug, Default)]
pub(super) struct Transferred {
    pub(super) columns: BTreeMap<Key, Pair>,
    pub(super) warnings: Vec<Notice>,
}

/// The opening liability of the taxes (Кт 641 / 642 of «Введення залишків»): the tax of the
/// salary before the start of accounting, reported by the previous program.
#[derive(Debug, Default, Clone, Copy)]
struct Opening {
    left: (Decimal, Decimal),
}

/// Графи 4, 5 of 4ДФ of month `p` (see the module).
pub(super) fn transferred_columns(
    ctx: &ReadCtx<'_>,
    org: &Id,
    p: Period,
    kinds: &Kinds,
) -> Result<Transferred> {
    let (budget, opening, start) = budget_by_month(ctx, org, p)?;
    // From the first month with the taxes in the books or with an accrual document (a civil-law act
    // withholds its tax only on the payment).
    let start = match (start, first_accrual_month(ctx, org, p)?) {
        (Some(a), Some(b)) => a.min(b),
        // saturate: a document that names no period of its own applies to the month of the form or
        // of the document (the register's rule)
        (a, b) => a.or(b).unwrap_or(p),
    }
    .min(p);
    let mut months: BTreeMap<Period, MonthData> = start
        .through(p)
        .map(|m| (m, MonthData::default()))
        .collect();
    for (m, data) in months.iter_mut() {
        // saturate: the books have nothing for this key, so its cell in the form is 0
        data.to_budget = budget.get(m).copied().unwrap_or_default();
        (data.accrued, data.diia_surcharge) = accrued_taxes(ctx, org, *m, kinds)?;
        let other = other_income_rows(ctx, org, *m)?;
        data.other = (
            other.rows.iter().map(|r| r.pdfo_paid).sum(),
            other.rows.iter().map(|r| r.ml_paid).sum(),
        );
    }
    withheld_by_month(ctx, org, start, p, kinds, &mut months)?;

    let mut opening = Opening {
        left: (opening.0.decimal(), opening.1.decimal()),
    };
    // The cumulative графа 4 / 5 shown and графа 4а / 5а accrued by record and code.
    let mut shown: BTreeMap<Key, (Decimal, Decimal)> = BTreeMap::new();
    let mut accrued: BTreeMap<Key, (Decimal, Decimal)> = BTreeMap::new();
    let mut out = Transferred::default();
    for (m, data) in &months {
        for (k, (a, b)) in &data.accrued {
            let e = accrued.entry(*k).or_default();
            e.0 += a.decimal();
            e.1 += b.decimal();
        }
        let mut month_cols: BTreeMap<Key, (Amount, Amount)> = BTreeMap::new();
        let mut notes: Vec<String> = Vec::new();
        for tax in [Tax::Pdfo, Tax::MilitaryLevy] {
            let pick = |x: (Decimal, Decimal)| match tax {
                Tax::Pdfo => x.0,
                Tax::MilitaryLevy => x.1,
            };
            let pick_a = |x: Pair| match tax {
                Tax::Pdfo => x.0,
                Tax::MilitaryLevy => x.1,
            };
            // The month's budget side for the payroll rows.
            let paid = pick_a(data.to_budget).decimal() - pick_a(data.other).decimal();
            let before = pick(data.before);
            let left = match tax {
                Tax::Pdfo => &mut opening.left.0,
                Tax::MilitaryLevy => &mut opening.left.1,
            };
            let from_opening = (*left).min((paid - before).max(Decimal::ZERO));
            *left -= from_opening;
            let budget = Amount::new(paid - before - from_opening + pick(data.after));
            // step 1
            let keys: BTreeSet<Key> = data
                .withheld
                .keys()
                .chain(data.accrued.keys())
                .chain(shown.keys())
                .cloned()
                .collect();
            let keys: Vec<Key> = keys.into_iter().collect();
            let base: Vec<Amount> = keys
                .iter()
                // saturate: the books have nothing for this key, so its cell in the form is 0
                .map(|k| Amount::new(data.withheld.get(k).map(|x| pick(*x)).unwrap_or_default()))
                .collect();
            let sum_base: Amount = base.iter().copied().sum();
            let diff = budget - sum_base;
            let mut cols = base.clone();
            let cum_shown =
                // saturate: the books have nothing for this key, so its cell in the form is 0
                |i: usize| Amount::new(shown.get(&keys[i]).map(|x| pick(*x)).unwrap_or_default());
            let cum_accrued =
                // saturate: the books have nothing for this key, so its cell in the form is 0
                |i: usize| Amount::new(accrued.get(&keys[i]).map(|x| pick(*x)).unwrap_or_default());
            let label = tax.label();
            if diff.is_positive() {
                // The tax accrued and not shown yet: paid before the income or a surcharge.
                let outstanding: Vec<Amount> = (0..keys.len())
                    .map(|i| (cum_accrued(i) - cum_shown(i) - base[i]).max_of(Amount::ZERO))
                    .collect();
                let total: Amount = outstanding.iter().copied().sum();
                let first = diff.min_of(total);
                add(&mut cols, &split(first, &outstanding));
                let rest = diff - first;
                if rest.is_positive() {
                    // An overpayment: by графа 4а of the month, else by step 1.
                    let month_accrued: Vec<Amount> = keys
                        .iter()
                        // saturate: the books have nothing for this key, so its cell in the form is 0
                        .map(|k| data.accrued.get(k).map(|x| pick_a(*x)).unwrap_or_default())
                        .collect();
                    let weights = if month_accrued.iter().any(|w| w.is_positive()) {
                        month_accrued
                    } else {
                        base.clone()
                    };
                    if weights.iter().any(|w| w.is_positive()) {
                        add(&mut cols, &split(rest, &weights));
                        notes.push(format!(
                            "до бюджету перераховано {label} на {} грн більше, ніж утримано з виплаченого доходу й нараховано до сплати (переплата) — за Порядком № 4 графа {} показує фактично перераховане, тож ця сума розподілена між особами пропорційно графі {}а. Якщо це помилка платежу, поверніть або зарахуйте переплату — наступний розрахунок покаже менше",
                            kernel::format_amount_ua(rest),
                            tax.column(),
                            tax.column()
                        ));
                    } else {
                        notes.push(format!(
                            "до бюджету перераховано {label} {} грн, а осіб з нарахованим чи утриманим податком за місяць немає — у графі {} цієї суми немає. Перевірте платіж (податок за інший місяць, штраф чи пеня на тій самій аналітиці)",
                            kernel::format_amount_ua(rest),
                            tax.column()
                        ));
                    }
                }
            } else if diff.is_negative() {
                let want = -diff;
                // Shown ahead: графа 4 of earlier months already had the tax of the income paid
                // now.
                let ahead: Vec<Amount> = (0..keys.len())
                    .map(|i| {
                        (cum_shown(i) + base[i] - cum_accrued(i))
                            .max_of(Amount::ZERO)
                            .min_of(base[i])
                    })
                    .collect();
                let total: Amount = ahead.iter().copied().sum();
                let first = want.min_of(total);
                sub(&mut cols, &split(first, &ahead));
                let rest = want - first;
                if rest.is_positive() {
                    let available: Vec<Amount> =
                        cols.iter().map(|c| c.max_of(Amount::ZERO)).collect();
                    let total: Amount = available.iter().copied().sum();
                    let take = rest.min_of(total);
                    sub(&mut cols, &split(take, &available));
                    notes.push(format!(
                        "з виплаченого доходу утримано {label} {} грн, а до бюджету перераховано {} грн (Дт {} з рахунків у банку і каси за {}) — за Порядком № 4 графа {} показує фактично перераховане, тож у ній на {} грн менше утриманого. Перерахуйте податок до бюджету або введіть платіж, якщо його сплачено",
                        kernel::format_amount_ua(sum_base),
                        kernel::format_amount_ua(budget.max_of(Amount::ZERO)),
                        tax.account(),
                        m.label_ua(),
                        tax.column(),
                        kernel::format_amount_ua(take)
                    ));
                    if rest > take {
                        notes.push(format!(
                            "повернення {label} з бюджету на {} грн більше, ніж показано в графі {} за місяць, — їх у розрахунку немає. Перевірте платежі",
                            kernel::format_amount_ua(rest - take),
                            tax.column()
                        ));
                    }
                }
            }
            for (i, k) in keys.iter().enumerate() {
                let e = month_cols.entry(*k).or_default();
                match tax {
                    Tax::Pdfo => e.0 = cols[i],
                    Tax::MilitaryLevy => e.1 = cols[i],
                }
                let s = shown.entry(*k).or_default();
                match tax {
                    Tax::Pdfo => s.0 += cols[i].decimal(),
                    Tax::MilitaryLevy => s.1 += cols[i].decimal(),
                }
            }
        }
        if *m == p {
            month_cols.retain(|_, (a, b)| !a.is_zero() || !b.is_zero());
            out.columns = month_cols;
            out.warnings = notes
                .into_iter()
                .map(|n| {
                    Notice::new(
                        PayrollFormNotice::DfTaxTransferMismatch,
                        format!("4ДФ за {}, графи 4, 5: {n}", p.label_ua()),
                    )
                })
                .collect();
            // Warns with the ДПС position on графа 4а of a month that does not comply.
            if let Some(s) = data.diia_surcharge {
                out.warnings.push(s.notice(p));
            }
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Copy)]
enum Tax {
    Pdfo,
    MilitaryLevy,
}

impl Tax {
    fn label(self) -> &'static str {
        match self {
            Tax::Pdfo => "ПДФО",
            Tax::MilitaryLevy => "військового збору",
        }
    }

    fn column(self) -> &'static str {
        match self {
            Tax::Pdfo => "4",
            Tax::MilitaryLevy => "5",
        }
    }

    fn account(self) -> &'static str {
        match self {
            Tax::Pdfo => "641 «ПДФО»",
            Tax::MilitaryLevy => "642 «Військовий збір»",
        }
    }
}

fn split(total: Amount, weights: &[Amount]) -> Vec<Amount> {
    if total.is_zero() || !weights.iter().any(|w| w.is_positive()) {
        return vec![Amount::ZERO; weights.len()];
    }
    crate::payroll::domain::rules::split_by_weights(total, weights)
}

fn add(cols: &mut [Amount], parts: &[Amount]) {
    for (c, x) in cols.iter_mut().zip(parts) {
        *c += *x;
    }
}

fn sub(cols: &mut [Amount], parts: &[Amount]) {
    for (c, x) in cols.iter_mut().zip(parts) {
        *c -= *x;
    }
}

/// Step 1 for every month from `start` to `p`: the taxes of the accrual document parts that the
/// payments paid, by their 4ДФ month ([`df_payment_month`]), and the taxes of the salary paid in
/// term in the next month (`before` of the payment month, `after` of the accrual month), spread the
/// same way as графа 3 ([`super::paid::paid_columns`]).
fn withheld_by_month(
    ctx: &ReadCtx<'_>,
    org: &Id,
    start: Period,
    p: Period,
    kinds: &Kinds,
    months: &mut BTreeMap<Period, MonthData>,
) -> Result<()> {
    let mut candidates = Vec::new();
    for m in start.through(p.next()) {
        candidates.extend(super::paid::month_payments(ctx, org, m)?);
    }
    let first = first_paid_month(ctx, &candidates, start)?;
    spread_payments(ctx, org, kinds, first, p.next(), &mut |piece| {
        // A fee whose taxes the payment withheld without an act of the person: they count for the
        // person in the month of the payment.
        if let PaidPiece::Fee {
            pay,
            employee,
            pdfo,
            ml,
            ..
        } = &piece
        {
            if let Some(data) = months.get_mut(&Period::of(pay.date)) {
                let e = data
                    .withheld
                    .entry((*employee, super::paid::FEE_CODE))
                    .or_default();
                e.0 += pdfo.decimal();
                e.1 += ml.decimal();
            }
            return Ok(());
        }
        if let PaidPiece::Part {
            pay,
            part,
            src,
            src_month,
            share,
            ..
        } = piece
        {
            let pay_month = Period::of(pay.date);
            let dest = df_payment_month(ctx, src, src_month, pay.date)?;
            let (mut pdfo, mut ml) = (Decimal::ZERO, Decimal::ZERO);
            if let Some(data) = months.get_mut(&dest) {
                for (code, (_, tp, tm)) in &part.codes {
                    let e = data.withheld.entry((part.employee, *code)).or_default();
                    e.0 += tp.decimal() * share;
                    e.1 += tm.decimal() * share;
                    pdfo += tp.decimal() * share;
                    ml += tm.decimal() * share;
                }
                if pay_month != dest {
                    data.after.0 += pdfo;
                    data.after.1 += ml;
                }
            } else {
                for (_, tp, tm) in part.codes.values() {
                    pdfo += tp.decimal() * share;
                    ml += tm.decimal() * share;
                }
            }
            if pay_month != dest
                && let Some(data) = months.get_mut(&pay_month)
            {
                data.before.0 += pdfo;
                data.before.1 += ml;
            }
        }
        Ok(())
    })?;
    // The withheld taxes are rounded by row, as графа 3.
    for data in months.values_mut() {
        for v in data.withheld.values_mut() {
            *v = (Amount::new(v.0).decimal(), Amount::new(v.1).decimal());
        }
    }
    Ok(())
}

/// Графа 4а / 5а of month `m` by record and income code: the taxes of the month's accrual documents
/// spread over the income codes (as [`super::tax_calc::TaxCalc::build`] does) plus the PDFO
/// surcharge of a Дія Сіті month that does not comply (пп. 170.14¹.5 ПКУ), by the preferential
/// income of the person's codes. Also returns the two графа 4а sums of the surcharge
/// ([`Surcharge4a`]) if the month has one.
fn accrued_taxes(
    ctx: &ReadCtx<'_>,
    org: &Id,
    m: Period,
    kinds: &Kinds,
) -> Result<(BTreeMap<Key, Pair>, Option<Surcharge4a>)> {
    let mut out: BTreeMap<Key, Pair> = BTreeMap::new();
    let mut employees: BTreeMap<Id, Employee> = BTreeMap::new();
    let mut pref: BTreeMap<(String, Id, IncomeFeature), Amount> = BTreeMap::new();
    for d in month_documents(ctx, org, m)? {
        // saturate: a document that names no period of its own applies to the month of the form or
        // of the document (the register's rule)
        let month = doc_period(&d)?.unwrap_or(m);
        let rows: Vec<AccrualRow> = accrual_rows(&d, month)?;
        for r in &rows {
            let Some(k) = kinds.get(&r.kind) else {
                continue;
            };
            if !k.diia_preferential || !(k.pdfo || k.military_levy) {
                continue;
            }
            if let std::collections::btree_map::Entry::Vacant(e) = employees.entry(r.employee) {
                e.insert(Employee::load(ctx, &r.employee)?);
            }
            let emp = &employees[&r.employee];
            if crate::payroll::queries::diia::is_specialist(emp) {
                *pref
                    .entry((emp.person_key(), r.employee, k.income_feature))
                    .or_insert(Amount::ZERO) += r.amount;
            }
        }
        let posted =
            crate::payroll::registers::payroll_taxes::posted_parts(ctx, org, AnyDocRef(d.id))?;
        for t in d.rows(T_TAXES) {
            let Some(emp) = t.get_id("employee")? else {
                continue;
            };
            // Reads the taxes of a stored payroll document (blank is zero). A damaged amount is an
            // error that names it, so a tax never drops out of the form.
            let pdfo = t.get_amount("pdfo")?;
            let ml = t.get_amount("militaryLevy")?;
            // The parts the document posted by income feature.
            let parts = posted
                .get(&emp)
                .cloned()
                .unwrap_or_else(|| crate::payroll::domain::rules::pdfo_by_code(&[], pdfo, ml));
            for (code, part) in parts.iter() {
                let e = out.entry((emp, code)).or_default();
                e.0 += part.pdfo;
                e.1 += part.military_levy;
            }
        }
    }
    let mut surcharge: Option<Surcharge4a> = None;
    for (person, (pdfo_add, _, _)) in
        crate::payroll::queries::diia::compliance::month_surcharges(ctx, org, m)?
    {
        if !pdfo_add.is_positive() {
            continue;
        }
        let parts: Vec<(&(String, Id, IncomeFeature), &Amount)> =
            pref.iter().filter(|((k, _, _), _)| *k == person).collect();
        if parts.is_empty() {
            continue;
        }
        let shares = split(
            pdfo_add,
            &parts.iter().map(|(_, a)| **a).collect::<Vec<_>>(),
        );
        let s = surcharge.get_or_insert_with(Surcharge4a::default);
        for (((_, emp, code), _), x) in parts.iter().zip(shares) {
            let e = out.entry((*emp, *code)).or_default();
            // The withheld 5 % of the row, before the surcharge joins it.
            s.withheld += e.0;
            s.added += x;
            e.0 += x;
        }
    }
    Ok((out, surcharge))
}

/// The PDFO and the military levy paid to the budget by month up to `p` (Дт the accounts on their
/// cards, 641 / 642 as seeded, subconto «Податок» = ПДФО / військовий збір, Кт 30, 31, 33, less a
/// refund Дт 30 / 31 / 33 Кт 641 / 642), the tax owed by the opening balances (Кт 641 / 642 of
/// «Введення залишків») and the first month with any tax entry.
fn budget_by_month(
    ctx: &ReadCtx<'_>,
    org: &Id,
    p: Period,
) -> Result<(BTreeMap<Period, Pair>, Pair, Option<Period>)> {
    use crate::payroll::registers::payroll_taxes::tax;
    let chart = ctx.chart()?;
    let money = engine::acc::MONEY.members();
    let mut by_month: BTreeMap<Period, Pair> = BTreeMap::new();
    let mut opening: Pair = (Amount::ZERO, Amount::ZERO);
    let mut start: Option<Period> = None;
    let mut types: BTreeMap<Id, String> = BTreeMap::new();
    for code in [tax::PDFO_ITEM, tax::MILITARY_LEVY_ITEM] {
        // The tax and the account of its settlements from its card.
        let Some(settlement) = engine::core_catalogs::tax_settlement(ctx, code)? else {
            continue;
        };
        let pdfo = code == tax::PDFO_ITEM;
        let account = settlement.account();
        let item = settlement.id().to_string();
        for e in ctx.gl_entries(&EntryQuery {
            org: Some(*org),
            to: Some(p.last_day()),
            account: Some(account.into()),
            ..Default::default()
        })? {
            let month = Period::of(e.moment.date);
            let g = &e.entry;
            let of = |acc: &str, subs: &[Option<String>; 3]| {
                chart
                    .get(acc)
                    .and_then(|a| a.subconto_index("tax"))
                    .and_then(|i| subs[i].clone())
            };
            let dr_tax = chart.is_under(&g.dr, account)
                && of(&g.dr, &g.dr_sub).as_deref() == Some(item.as_str());
            let cr_tax = chart.is_under(&g.cr, account)
                && of(&g.cr, &g.cr_sub).as_deref() == Some(item.as_str());
            if !dr_tax && !cr_tax {
                continue;
            }
            // saturate: a document that names no period of its own applies to the month of the form or
            // of the document (the register's rule)
            start = Some(start.map_or(month, |s: Period| s.min(month)));
            let signed = if dr_tax && money.iter().any(|m| chart.is_under(&g.cr, m.code())) {
                g.amount
            } else if cr_tax && money.iter().any(|m| chart.is_under(&g.dr, m.code())) {
                -g.amount
            } else {
                Amount::ZERO
            };
            if !signed.is_zero() {
                let x = by_month.entry(month).or_default();
                if pdfo {
                    x.0 += signed;
                } else {
                    x.1 += signed;
                }
            }
            if cr_tax {
                let t = match types.get(&e.recorder_id) {
                    Some(t) => t.clone(),
                    None => {
                        let t = ctx
                            .document_opt(&e.recorder_id)?
                            .map(|d| d.doc_type)
                            // saturate: the books have nothing for this key, so its cell in the form is 0
                            .unwrap_or_default();
                        types.insert(e.recorder_id, t.clone());
                        t
                    }
                };
                if t.starts_with("opening") {
                    if pdfo {
                        opening.0 += g.amount;
                    } else {
                        opening.1 += g.amount;
                    }
                }
            }
        }
    }
    Ok((by_month, opening, start))
}

/// The month of the first posted accrual document up to `p` (the monthly payroll, a separate
/// accrual, a civil-law or gig act).
fn first_accrual_month(ctx: &ReadCtx<'_>, org: &Id, p: Period) -> Result<Option<Period>> {
    let mut types: Vec<String> = vec![
        crate::payroll::calc::ACCRUAL_DOC.to_string(),
        crate::payroll::documents::gph_act::GPH_ACT.to_string(),
    ];
    types.extend(
        crate::payroll::documents::interim::INTERIM_TYPES
            .iter()
            .map(|t| t.to_string()),
    );
    types.retain(|t| ctx.app().document_meta(t).is_some());
    let first = ctx.first_document(&DocFilter {
        org: Some(*org),
        types: Some(types),
        to: Some(p.last_day()),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    let Some(d) = first else {
        return Ok(None);
    };
    Ok(Some(
        doc_period(&d)?
            .unwrap_or_else(|| Period::of(d.date))
            .min(Period::of(d.date)),
    ))
}

/// Puts графи 4, 5 of month `p` into its 4ДФ rows. A person with transferred tax but no row for the
/// month gets a row with only графи 2, 4, 5 (Порядок № 4 requires only графу 2; in XSD J0510411
/// every sum column is optional).
pub(super) fn apply(
    ctx: &ReadCtx<'_>,
    df: &mut BTreeMap<Key, DfRow>,
    t: &Transferred,
) -> Result<()> {
    for r in df.values_mut() {
        r.pdfo_paid = Amount::ZERO;
        r.ml_paid = Amount::ZERO;
    }
    for ((emp, code), (pdfo, ml)) in &t.columns {
        let e = df
            .entry((*emp, *code))
            .or_insert_with(|| DfRow::new(*emp, "", *code));
        if e.rnokpp.is_empty() {
            e.rnokpp = Employee::load(ctx, emp)?.rnokpp;
        }
        e.pdfo_paid = *pdfo;
        e.ml_paid = *ml;
    }
    Ok(())
}
