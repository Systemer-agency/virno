//! 4ДФ графи 3, 4, 5: what a month's payments paid of the accrual documents, that is, the income,
//! the PDFO and the military levy by person and income code ([`paid_columns`]).
//! [`super::transferred`] computes графи 4, 5 from the actual transfer to the budget.
//! [`super::tax_calc::TaxCalc::build`] builds the 4ДФ rows. The average pay of Дія Сіті by payments
//! (`diia::compliance`) ties payments to accrual documents the same way ([`spread_payments`]).

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{AnyDocRef, Ref, TypedRow};

use crate::hr::Employee;
use crate::payroll::calc::taxes::{PartRates, row_term};
use crate::payroll::calc::{ACCRUAL_DOC, AccrualRow, T_TAXES, accrual_rows, doc_period};
use crate::payroll::documents::gph_act::{GPH_ACT, GphActHeader};
use crate::payroll::documents::interim::INTERIM_TYPES;
use crate::payroll::documents::payroll_accrual::model::TaxLine;
use crate::payroll::documents::salary_payment::{PAYMENT_DOC, PaymentLine, T_PAYMENTS};
use crate::payroll::model::catalogs::accrual_kind::Kinds;
use crate::payroll::model::income_feature::IncomeFeature;
use crate::payroll::regforms::tax_calc::{DfRow, amount_of, df_parts, posted};
use crate::payroll::rules::notices::PayrollFormNotice;

/// Whether `paid_on` pays the salary of month `m` within the term set for the next month: КЗпП ч. 1
/// ст. 115 says «не пізніше семи днів після закінчення періоду, за який здійснюється виплата» (a
/// collective agreement may set an earlier day, not a later one). The number of days is the norm
/// `payroll.salary_term_days` in force on the last day of the month; before the law that set the
/// term there was none, so no payment is within it.
pub fn paid_in_term(ctx: &dyn PostingReads, m: Period, paid_on: NaiveDate) -> Result<bool> {
    if Period::of(paid_on) != m.next() {
        return Ok(false);
    }
    let end = m.last_day();
    Ok(crate::payroll::model::norms::SALARY_TERM_DAYS
        .on(ctx, end)?
        .is_some_and(|days| paid_on <= kernel::dates::add_days(end, days.get())))
}

/// The month whose 4ДФ shows a payment. Порядок заповнення (наказ МФУ № 4 у ред. № 243), 4ДФ графа
/// 3: «Заробітну плату, що виплачується у встановлені терміни в наступному місяці, має бути
/// відображено в додатку 4ДФ за той період, у який входить попередній місяць, за який заробітну
/// плату було нараховано». The salary of month M's monthly payroll paid in M+1 within the term of
/// ст. 115 КЗпП goes to M's 4ДФ; any other payment goes to the month of the payment.
pub fn df_payment_month(
    ctx: &dyn PostingReads,
    source: &Document,
    source_month: Period,
    paid_on: NaiveDate,
) -> Result<Period> {
    Ok(
        if source.doc_type == ACCRUAL_DOC && paid_in_term(ctx, source_month, paid_on)? {
            source_month
        } else {
            Period::of(paid_on)
        },
    )
}

/// The share of `emp`'s accruals in a source document that a payment of `net` covers: `net / toPay`
/// from the employee's row of the taxes table (at most 1), returned with that row. `None` if the
/// employee has no row or nothing to pay.
fn paid_share(src: &Document, emp: Id, net: Amount) -> Result<Option<(&Row, Decimal)>> {
    let Some(t) = act_row(src, emp)? else {
        return Ok(None);
    };
    let due = amount_of(t, TaxLine::F.to_pay)?;
    if !due.is_positive() {
        return Ok(None);
    }
    Ok(Some((t, (net.decimal() / due.decimal()).min(Decimal::ONE))))
}

/// The row of `emp` in the taxes table of an accrual document (of an act: its performer).
fn act_row(src: &Document, emp: Id) -> Result<Option<&Row>> {
    for t in src.rows(T_TAXES) {
        if t.read(TaxLine::F.employee)?.map(|e| e.id()) == Some(emp) {
            return Ok(Some(t));
        }
    }
    Ok(None)
}

/// Posted salary payments dated in a month.
pub(crate) fn month_payments(ctx: &ReadCtx<'_>, org: &Id, p: Period) -> Result<Vec<Document>> {
    posted(ctx, org, &[PAYMENT_DOC], p)
}

/// A part of an accrual document that an employee is paid from: one settlement account (661 / 663)
/// of the employee in the document, its net to pay and, by income code, the income and the PDFO and
/// military levy withheld from it. `left` is the share of the part not yet paid (1 → 0).
#[derive(Debug, Clone)]
pub(crate) struct SourcePart {
    /// The index of the document in [`PaidSources::docs`].
    doc: usize,
    pub(crate) employee: Id,
    account: String,
    net: Amount,
    /// Income code → (income, PDFO, military levy).
    pub(crate) codes: BTreeMap<IncomeFeature, (Amount, Amount, Amount)>,
    /// The accrual rows of the part: the employee's rows credited to its account, or for an act all
    /// the employee's rows. They show what the part pays by kind (for the preferential pay of Дія
    /// Сіті).
    pub(crate) rows: Vec<AccrualRow>,
    left: Decimal,
}

impl SourcePart {
    /// The net a share `share` of the part pays.
    pub(crate) fn net_paid(&self, share: Decimal) -> Decimal {
        self.net.decimal() * share
    }
}

/// The accrual documents that the months' payments pay: a month's monthly payroll (by its header
/// `period`) and the separate accruals dated in the month (first half, vacation, dismissal), the
/// same documents that «Заповнити» of a payment for the month pays
/// (`payroll.salary_payment::fill`).
#[derive(Default)]
struct PaidSources {
    docs: Vec<(Document, Period)>,
    parts: Vec<SourcePart>,
    /// The months loaded, with whether they have any accrual document.
    months: BTreeMap<Period, bool>,
}

impl PaidSources {
    fn load_month(&mut self, ctx: &ReadCtx<'_>, org: &Id, kinds: &Kinds, m: Period) -> Result<()> {
        if self.months.contains_key(&m) {
            return Ok(());
        }
        let mut filter = DocFilter {
            org: Some(*org),
            types: Some(vec![ACCRUAL_DOC.into()]),
            status: Some(DocStatus::Posted),
            include_deleted: Some(false),
            ascending: true,
            ..Default::default()
        };
        filter.where_.push(
            crate::payroll::documents::payroll_accrual::model::PayrollAccrualHeader::K
                .period
                .eq(&m),
        );
        let mut docs = ctx.all_documents(&filter)?;
        docs.extend(posted(ctx, org, INTERIM_TYPES, m)?);
        self.months.insert(m, !docs.is_empty());
        for d in docs {
            self.add_doc(ctx, kinds, d, m)?;
        }
        Ok(())
    }

    /// The index of a loaded document.
    fn doc_index(&self, id: &Id) -> Option<usize> {
        self.docs.iter().position(|(d, _)| d.id == *id)
    }

    /// Adds the parts of an accrual document of month `m`, one per employee of its taxes table and
    /// settlement account. Each has the payable income, the PDFO and the military levy of the
    /// account ([`crate::payroll::calc::taxes::settlement_split`], the same split as the net a
    /// payment fills) less the deductions on 661. The income by code comes from the 4ДФ rows of the
    /// account's kinds ([`df_parts`]; non-cash income is not paid), the taxes by code from their
    /// taxable feature at its own base and rate ([`tax_parts`]).
    fn add_doc(&mut self, ctx: &ReadCtx<'_>, kinds: &Kinds, d: Document, m: Period) -> Result<()> {
        if self.doc_index(&d.id).is_some() {
            return Ok(());
        }
        let i = self.docs.len();
        let rows = accrual_rows(&d, m)?;
        let rates = crate::payroll::model::rates::Rates::of_month(ctx, &d.org, m)?;
        // The tax parts that the document posted, by income feature.
        let posted =
            crate::payroll::registers::payroll_taxes::posted_parts(ctx, &d.org, AnyDocRef(d.id))?;
        for t in d.rows(T_TAXES) {
            let tf = TaxLine::F;
            let Some(emp) = t.read(tf.employee)?.map(|e| e.id()) else {
                continue;
            };
            let (pdfo, ml) = (amount_of(t, tf.pdfo)?, amount_of(t, tf.military_levy)?);
            let mut deductions = amount_of(t, tf.deductions)?;
            let emp_v = Employee::load(ctx, &emp)?;
            let diia = crate::payroll::calc::taxes::diia_split_rates(&rates, &emp_v);
            let part_rates = PartRates::of(&rates, &emp_v);
            let parts = posted
                .get(&emp)
                .cloned()
                .unwrap_or_else(|| crate::payroll::domain::rules::pdfo_by_code(&[], pdfo, ml));
            let split =
                crate::payroll::calc::taxes::settlement_split(kinds, &rows, &emp, pdfo, ml, diia);
            let accounts: Vec<String> = split.iter().map(|(a, ..)| a.clone()).collect();
            let by_account = account_parts(kinds, &part_rates, &rows, &emp, &accounts, &parts);
            for (account, gross, pdfo, ml) in split {
                let withheld = if account == engine::acc::WAGES.code() {
                    std::mem::replace(&mut deductions, Amount::ZERO)
                } else {
                    Amount::ZERO
                };
                let of_account: Vec<AccrualRow> = rows
                    .iter()
                    .filter(|a| {
                        a.employee == emp
                            && kinds
                                .get(&a.kind)
                                .is_some_and(|k| k.credit_account == account)
                    })
                    .cloned()
                    .collect();
                let mut codes: BTreeMap<IncomeFeature, (Amount, Amount, Amount)> = BTreeMap::new();
                for a in &of_account {
                    if let Some(k) = kinds.get(&a.kind)
                        && !k.tax_only
                    {
                        for (code, amount) in df_parts(k, a) {
                            codes.entry(code).or_default().0 += amount;
                        }
                    }
                }
                for (code, (p, m)) in by_account.get(&account).into_iter().flatten() {
                    let e = codes.entry(*code).or_default();
                    e.1 += *p;
                    e.2 += *m;
                }
                codes.retain(|_, (g, p, m)| !(g.is_zero() && p.is_zero() && m.is_zero()));
                self.parts.push(SourcePart {
                    doc: i,
                    employee: emp,
                    account,
                    net: gross - pdfo - ml - withheld,
                    codes,
                    rows: of_account,
                    left: Decimal::ONE,
                });
            }
        }
        self.docs.push((d, m));
        Ok(())
    }
}

/// Splits an employee's posted tax parts (`parts`) between a document's settlement accounts
/// (`accounts`, in the order of [`crate::payroll::calc::taxes::settlement_split`]). A feature goes
/// to the accounts of its rows in proportion to their tax ([`row_term`]: base × rate; for the levy,
/// its base), with the rounding kopecks going to the largest. A feature without rows (a correction)
/// goes to 661, or else to the first account.
fn account_parts(
    kinds: &Kinds,
    rates: &PartRates,
    rows: &[AccrualRow],
    emp: &Id,
    accounts: &[String],
    parts: &crate::payroll::domain::rules::PdfoByFeature,
) -> BTreeMap<String, BTreeMap<IncomeFeature, (Amount, Amount)>> {
    let mut out: BTreeMap<String, BTreeMap<IncomeFeature, (Amount, Amount)>> = BTreeMap::new();
    if accounts.is_empty() {
        return out;
    }
    for (f, part) in parts.iter() {
        let mut pw = vec![Amount::ZERO; accounts.len()];
        let mut mw = vec![Amount::ZERO; accounts.len()];
        for r in rows.iter().filter(|r| &r.employee == emp) {
            let Some(k) = kinds.get(&r.kind) else {
                continue;
            };
            if k.income_feature != f {
                continue;
            }
            let Some(i) = accounts.iter().position(|a| *a == k.credit_account) else {
                continue;
            };
            let term = row_term(k, r, rates);
            pw[i] += term.pdfo_base.mul_dec(term.pdfo_rate.fraction());
            mw[i] += term.ml_base;
        }
        let fallback = |w: &mut Vec<Amount>| {
            if w.iter().all(|x| x.is_zero()) {
                let i = accounts
                    .iter()
                    .position(|a| engine::acc::WAGES.is(a))
                    // saturate: the part goes to 661, or to the employee's first account if the
                    // employee has none on 661 (`accounts` is not empty)
                    .unwrap_or(0);
                w[i] = Amount::from_int(1);
            }
        };
        fallback(&mut pw);
        fallback(&mut mw);
        let ps = crate::payroll::domain::rules::split_by_weights(part.pdfo, &pw);
        let ms = crate::payroll::domain::rules::split_by_weights(part.military_levy, &mw);
        for (i, a) in accounts.iter().enumerate() {
            let e = out.entry(a.clone()).or_default().entry(f).or_default();
            e.0 += ps[i];
            e.1 += ms[i];
        }
    }
    out
}

/// What the payments give the 4ДФ of a month besides its rows: the warnings of «Перевірити».
#[derive(Debug, Default)]
pub(super) struct PaidOutcome {
    pub(super) warnings: Vec<Notice>,
}

/// Unrounded paid income, PDFO and military levy of a 4ДФ row.
type PaidAcc = BTreeMap<(Id, IncomeFeature), (Decimal, Decimal, Decimal)>;

/// Adds a share `f` of a part to the paid sums of its employee.
fn add_share(acc: &mut PaidAcc, part: &SourcePart, f: Decimal) {
    for (code, (g, p, m)) in &part.codes {
        let e = acc.entry((part.employee, *code)).or_insert((
            Decimal::ZERO,
            Decimal::ZERO,
            Decimal::ZERO,
        ));
        e.0 += g.decimal() * f;
        e.1 += p.decimal() * f;
        e.2 += m.decimal() * f;
    }
}

/// 4ДФ columns 3, 4, 5: the income paid and the PDFO and military levy withheld from it (ПКУ
/// пп. 168.1.2: the tax goes to the budget when the income is paid; Порядок № 4 у ред. № 243,
/// розд. II, підрозд. 2, п. 4: графа 3 is «сума фактично виплаченого доходу», графи 4, 5 «фактична
/// сума перерахованого податку / збору до бюджету у звітному періоді»).
///
/// A payment pays the net of every accrual document of its month, not only of the monthly payroll:
/// «Заповнити» of a payment for month M pays M's monthly payroll and the separate accruals dated in
/// M (the first half, the vacation pay, the compensation on dismissal) in one row per employee and
/// settlement account. So every payment row is spread over the parts of the documents it pays
/// ([`SourcePart`]). A payment entered «на підставі» a document pays that document only. A payment
/// for a month pays the unpaid parts of all documents of the month by the same share (the net paid
/// / the net still due), after the month's earlier payments have taken theirs (in the order of the
/// documents). Each part gives its income, PDFO and military levy by income code in that share. So
/// a full payment gives графа 3 = 3а, 4 = 4а, 5 = 5а to the kopeck, a part of the month storned by
/// a later document (the first half of an employee who went on maternity leave) nets out, and a
/// partial payment gives that share of the income (for the flat rates, the gross whose net after
/// the taxes is the sum paid). An act row (civil-law, gig) pays the act. Each part has its own
/// month ([`df_payment_month`]): the monthly payroll's salary paid in term in the next month
/// belongs to the accrual month, a separate accrual paid with it to the month of the payment.
///
/// A sum paid beyond what the documents of its month still owe the employee is not income of any
/// accrual: графа 3 leaves it out, and the outcome warns about the difference.
pub(super) fn paid_columns(
    ctx: &ReadCtx<'_>,
    org: &Id,
    p: Period,
    kinds: &Kinds,
    df: &mut BTreeMap<(Id, IncomeFeature), DfRow>,
) -> Result<PaidOutcome> {
    let mut out = PaidOutcome::default();
    // The payments that can reach the 4ДФ of `p`: dated in `p`, and dated in the next month for the
    // month `p` (the salary paid in term).
    let mut candidates: Vec<Document> = month_payments(ctx, org, p)?;
    for d in month_payments(ctx, org, p.next())? {
        if d.based_on.is_some() || doc_period(&d)? == Some(p) {
            candidates.push(d);
        }
    }
    let first = first_paid_month(ctx, &candidates, p)?;
    let mut acc: PaidAcc = BTreeMap::new();
    // Opening-balance salary paid this month, after its term.
    let mut unsourced = Amount::ZERO;
    let mut excess: Vec<Notice> = Vec::new();
    let mut fees: Vec<Notice> = Vec::new();
    let mut advances = crate::payroll::documents::gph_act::advance::Allocations::default();
    spread_payments(ctx, org, kinds, first, p.next(), &mut |piece| {
        match piece {
            PaidPiece::Part {
                pay,
                part,
                src,
                src_month,
                share,
                ..
            } => {
                let dest = df_payment_month(ctx, src, src_month, pay.date)?;
                if dest == p {
                    add_share(&mut acc, part, share);
                }
            }
            PaidPiece::Unsourced {
                pay, amount, month, ..
            } => {
                // No month and no document means the salary of an opening balance; a month with no
                // accrual document, the salary of a month before the start of accounting. If paid
                // in term in the next month (ст. 115 КЗпП), it belongs to the 4ДФ of its month,
                // which the previous program filed. If paid later, it belongs to this month, but
                // the database does not have its income before taxes.
                let pay_month = Period::of(pay.date);
                let in_term = match month {
                    Some(m) => paid_in_term(ctx, m, pay.date)?,
                    None => false,
                };
                if pay_month == p && !in_term {
                    unsourced += amount;
                }
            }
            PaidPiece::Fee {
                pay,
                row,
                employee,
                amount,
                pdfo,
                ml,
                account,
                foreign_act,
            } => {
                if Period::of(pay.date) == p {
                    let e = acc.entry((employee, FEE_CODE)).or_insert((
                        Decimal::ZERO,
                        Decimal::ZERO,
                        Decimal::ZERO,
                    ));
                    e.0 += (amount + pdfo + ml).decimal();
                    e.1 += pdfo.decimal();
                    e.2 += ml.decimal();
                    // An advance paid before the act and taken by an act of the person is income
                    // paid before it is accrued, not a fee without an act.
                    let taken = foreign_act.is_none()
                        && advances
                            .of(ctx, &pay.org, Ref::new(employee))?
                            .rows
                            .get(&(pay.id, row))
                            .copied()
                            .is_some_and(|b| b);
                    if taken {
                        return Ok(());
                    }
                    fees.push(fee_warning(
                        ctx,
                        p,
                        pay,
                        employee,
                        amount,
                        pdfo,
                        ml,
                        account,
                        foreign_act,
                    )?);
                }
            }
            PaidPiece::BankRest { .. } => {}
            PaidPiece::Excess {
                pay,
                employee,
                amount,
                account,
                month,
                due,
                rest,
            } => {
                if Period::of(pay.date) == p {
                    let name = Employee::load(ctx, &employee)?.name;
                    excess.push(Notice::new(PayrollFormNotice::DfPaymentUnlinked, format!(
                        "4ДФ за {}: {name} {} виплачено {} грн ({} {}, рахунок {account}, за {}), а до виплати за нарахуваннями лишалося {} грн — {} грн не пов'язано з жодним нарахуванням, тож у графі 3 (виплачений дохід) і в графах 4, 5 їх немає. Перевірте суму виплати (переплата — борг працівника, ст. 127 КЗпП) або проведіть нарахування",
                        p.label_ua(),
                        kernel::format_date_ua(pay.date),
                        kernel::format_amount_ua(amount),
                        pay.number,
                        kernel::format_date_ua(pay.date),
                        month.label_ua(),
                        kernel::format_amount_ua(due),
                        kernel::format_amount_ua(rest),
                    )));
                }
            }
        }
        Ok(())
    })?;
    for ((emp, code), (paid, pdfo, ml)) in acc {
        let (paid, pdfo, ml) = (Amount::new(paid), Amount::new(pdfo), Amount::new(ml));
        if paid.is_zero() && pdfo.is_zero() && ml.is_zero() {
            continue;
        }
        let e = df
            .entry((emp, code))
            .or_insert_with(|| DfRow::new(emp, "", code));
        if e.rnokpp.is_empty() {
            e.rnokpp = Employee::load(ctx, &emp)?.rnokpp;
        }
        e.paid += paid;
        e.pdfo_paid += pdfo;
        e.ml_paid += ml;
    }
    if unsourced.is_positive() {
        out.warnings.push(Notice::new(PayrollFormNotice::OpeningWagesPaid, format!(
            "4ДФ, графи 3, 4, 5: за {} виплачено {} грн (до видачі) за вступними залишками розрахунків з оплати праці (рахунок 661) — без документа нарахування в програмі. Суми доходу до утримання податків і утриманих ПДФО та військового збору програма не знає, тому цих виплат у графах 3, 4, 5 немає. Зарплату, виплачену в строк (до 7-го числа наступного місяця), показує 4ДФ місяця нарахування (Порядок № 4, розд. II, підрозд. 2, п. 4); виплачену пізніше доповніть у графах 3, 4, 5 вручну за даними попередньої програми",
            p.label_ua(),
            kernel::format_amount_ua(unsourced)
        )));
    }
    out.warnings.extend(excess);
    out.warnings.extend(fees);
    Ok(out)
}

/// Ознака доходу 102 — the fee under a civil-law contract (дод. 2 Порядку № 4; the kinds of the
/// civil-law and gig acts): the code of a fee paid with its taxes withheld but without an act of
/// the person ([`PaidPiece::Fee`]).
pub const FEE_CODE: IncomeFeature = IncomeFeature::CIVIL_FEE;

/// The warning of 4ДФ about a fee paid without an act of the person ([`PaidPiece::Fee`]).
#[expect(
    clippy::too_many_arguments,
    reason = "the separate inputs of one step, kept from before X1; grouping them is a separate refactor"
)]
fn fee_warning(
    ctx: &ReadCtx<'_>,
    p: Period,
    pay: &Document,
    employee: Id,
    amount: Amount,
    pdfo: Amount,
    ml: Amount,
    account: &str,
    foreign_act: Option<&Document>,
) -> Result<Notice> {
    let name = Employee::load(ctx, &employee)?.name;
    let act = match foreign_act {
        Some(a) => {
            let performer = match act_performer(a)? {
                Some(e) => Employee::load(ctx, &e)?.name,
                None => String::new(),
            };
            format!(
                ": виплату введено за актом {} від {} (виконавець — {performer}), і цей акт нею не виплачено",
                a.number,
                kernel::format_date_ua(a.date)
            )
        }
        None => String::new(),
    };
    Ok(Notice::new(
        PayrollFormNotice::DfFeeWithoutAct,
        format!(
            "4ДФ за {}: {} {name} виплачено {} грн ({}) з утриманням ПДФО {} грн і військового збору {} грн, але акта, складеного з цією особою, немає{act}. Розрахунки за виплатою проведено з цією особою (Дт {account}), тож у 4ДФ виплачений дохід {} грн (графа 3, ознака {FEE_CODE}) і утримані податки показано за нею, а нарахованого доходу (графа 3а) немає. Якщо виплату записано не тому працівникові, скасуйте її проведення і введіть виплату виконавцю акта; винагороду без акта оформіть актом",
            p.label_ua(),
            kernel::format_date_ua(pay.date),
            kernel::format_amount_ua(amount),
            pay.number,
            kernel::format_amount_ua(pdfo),
            kernel::format_amount_ua(ml),
            kernel::format_amount_ua(amount + pdfo + ml),
        ),
    ))
}

/// The performer of an act (its header).
fn act_performer(act: &Document) -> Result<Option<Id>> {
    Ok(act.header.read(GphActHeader::F.employee)?.map(|e| e.id()))
}

/// What a row of a salary payment paid, as [`spread_payments`] hands it over.
pub(crate) enum PaidPiece<'a> {
    /// The share `share` of a part of an accrual document (for an act, the whole act) that a row of
    /// `pay` pays. `src` is the part's document, `src_month` its month.
    Part {
        pay: &'a Document,
        employee: Id,
        part: &'a SourcePart,
        src: &'a Document,
        src_month: Period,
        share: Decimal,
    },
    /// A row without an accrual document: it has no month and no document «на підставі» (the salary
    /// of an opening balance), or its month `month` has no accrual document at all (a month before
    /// the start of accounting).
    Unsourced {
        pay: &'a Document,
        employee: Id,
        amount: Amount,
        month: Option<Period>,
    },
    /// A row that itself withheld the PDFO `pdfo` and the military levy `ml` (a civil-law or gig
    /// fee, 663 / 685) without an act of its employee: there is no act at all, or `foreign_act` is
    /// the other performer's act that the row was entered on. The income paid and the taxes
    /// withheld are the employee's (ПКУ пп. 168.1.2; п. 176.2 «б»), with no accrual.
    Fee {
        pay: &'a Document,
        /// The row of `pay`.
        row: usize,
        employee: Id,
        amount: Amount,
        pdfo: Amount,
        ml: Amount,
        account: &'a str,
        foreign_act: Option<&'a Document>,
    },
    /// What a bank or cash salary payment without «Виплата зарплати» paid beyond the debt of the
    /// months it pays (the salary of the opening balances, an advance). It is not reported.
    BankRest {
        pay: &'a Document,
        employee: Id,
        amount: Amount,
    },
    /// A row paid `rest` beyond `due`, what the documents of its month still owed the employee
    /// on its account: not income of any accrual.
    Excess {
        pay: &'a Document,
        employee: Id,
        amount: Amount,
        account: &'a str,
        month: Period,
        due: Amount,
        rest: Amount,
    },
}

/// The first month whose accrual documents the payments `candidates` (or the month `p`) pay: the
/// month of the document a payment was entered «на підставі», otherwise its header month.
/// [`spread_payments`] starts from it, so that what earlier payments paid is no longer due (a
/// vacation paid on its basis before the month's payment).
pub(crate) fn first_paid_month(
    ctx: &ReadCtx<'_>,
    candidates: &[Document],
    p: Period,
) -> Result<Period> {
    let mut first = p;
    for pay in candidates {
        let m = match pay.based_on {
            Some(id) => match ctx.document_opt(&id)? {
                Some(src) => Some(doc_period(&src)?.unwrap_or_else(|| Period::of(src.date))),
                None => None,
            },
            None => doc_period(pay)?,
        };
        if let Some(m) = m
            && m < first
        {
            first = m;
        }
    }
    Ok(first)
}

/// Spreads every posted salary payment dated from `from` to `to` (in the order of their moments)
/// over the accrual documents it pays and passes each piece to `visit`. This is the only place that
/// ties a payment to the accruals, both for 4ДФ графи 3, 4, 5 ([`paid_columns`]) and for the
/// average pay of Дія Сіті by payments (`diia::compliance`).
///
/// «Заповнити» of a payment for month M pays the monthly payroll of M and the separate accruals
/// dated in M (the first half, the vacation pay, the compensation on dismissal) in one row per
/// employee and settlement account (`payroll.salary_payment::fill`). So a row of a payment entered
/// «на підставі» a document pays that document only. A row of a payment for a month pays the unpaid
/// parts of all documents of the month ([`SourcePart`]) by the same share (the net paid / the net
/// still due), after the earlier payments; a part of the month storned by a later document (the
/// first half of an employee who went on maternity leave) nets out. A row of an act (civil-law,
/// gig) pays the act.
pub(crate) fn spread_payments(
    ctx: &ReadCtx<'_>,
    org: &Id,
    kinds: &Kinds,
    from: Period,
    to: Period,
    visit: &mut dyn FnMut(PaidPiece<'_>) -> Result<()>,
) -> Result<()> {
    let mut sources = PaidSources::default();
    let mut payments: Vec<(Document, Option<(Id, Amount)>)> = Vec::new();
    // Salary paid to an employee by a bank or cash document without «Виплата зарплати» (an imported
    // statement, a cash order: Дт 661 Кт 30, 31, 33) is paid income too (Порядок № 4, розд. II,
    // підрозд. 2, п. 4, пп. 2: графа 3 — «сума фактично виплаченого доходу»; which document of the
    // program paid it does not matter). It pays the debt of up to two months before it, so the
    // payments of those months are processed first (each visitor takes the pieces of the payments
    // of its own months).
    let bank = bank_salary_payments(ctx, org, from.prev().prev(), to)?;
    let from = if bank.iter().any(|(d, _, _)| Period::of(d.date) >= from) {
        from.prev().prev()
    } else {
        from
    };
    for (doc, emp, amount) in bank {
        if Period::of(doc.date) >= from {
            payments.push((doc, Some((emp, amount))));
        }
    }
    let mut m = from;
    while m <= to {
        payments.extend(month_payments(ctx, org, m)?.into_iter().map(|d| (d, None)));
        m = m.next();
    }
    payments.sort_by_key(|(d, _)| d.moment());
    for (pay, bank) in &payments {
        if let Some((emp, amount)) = bank {
            spread_bank_payment(
                ctx,
                org,
                kinds,
                &mut sources,
                pay,
                Ref::new(*emp),
                *amount,
                visit,
            )?;
            continue;
        }
        let based = match pay.based_on {
            Some(id) => ctx.document_opt(&id)?,
            None => None,
        };
        let header_month = doc_period(pay)?;
        for (row, r) in pay.rows(T_PAYMENTS).iter().enumerate() {
            let pf = PaymentLine::F;
            let Some(emp) = r.read(pf.employee)?.map(|e| e.id()) else {
                continue;
            };
            let amount = amount_of(r, pf.amount)?;
            // saturate: a payment row without an account of its own pays the wages (661)
            let account = r
                .opt_text_at(pf.account)?
                .unwrap_or_else(|| engine::acc::WAGES.code().into());
            // A row of a gig or civil-law act pays that act: the row's own act, or else the act the
            // payment was entered on, and only an act made out to the row's employee. Another
            // performer's act does not tie the row: what the row paid and withheld belongs to its
            // employee, with whom the settlement is booked (Дт 663 / 685 by the employee;
            // Інструкція № 291, рах. 66: analytics by every employee), and 4ДФ reports it under
            // that employee (ПКУ п. 176.2 «б»).
            let act = match r.read(pf.act)?.map(|a| a.id()) {
                Some(id) => ctx.document_opt(&id)?,
                None => based.clone().filter(|d| d.doc_type == GPH_ACT),
            };
            let (act, foreign) = match act {
                Some(a) if act_row(&a, emp)?.is_some() => (Some(a), None),
                Some(a) => (None, Some(a)),
                None => (None, None),
            };
            if let Some(act) = act {
                let month = doc_period(&act)?.unwrap_or_else(|| Period::of(act.date));
                let Some((t, share)) = paid_share(&act, emp, amount)? else {
                    continue;
                };
                let rows = accrual_rows(&act, month)?;
                let parts = crate::payroll::registers::payroll_taxes::posted_parts(
                    ctx,
                    &act.org,
                    AnyDocRef(act.id),
                )?
                .remove(&emp);
                let parts = match parts {
                    Some(parts) => parts,
                    None => crate::payroll::domain::rules::pdfo_by_code(
                        &[],
                        amount_of(t, TaxLine::F.pdfo)?,
                        amount_of(t, TaxLine::F.military_levy)?,
                    ),
                };
                let part = act_part(kinds, &parts, &rows, emp, t)?;
                visit(PaidPiece::Part {
                    pay,
                    employee: emp,
                    part: &part,
                    src: &act,
                    src_month: month,
                    share,
                })?;
                // Paid beyond the act: not income of the act (the share is at most 1).
                let due = amount_of(t, TaxLine::F.to_pay)?;
                if amount > due {
                    visit(PaidPiece::Excess {
                        pay,
                        employee: emp,
                        amount,
                        account: &account,
                        month,
                        due,
                        rest: amount - due,
                    })?;
                }
                continue;
            }
            // Taxes withheld by the payment itself, on a civil-law or gig fee (the payment rejects
            // them on 661), here without an act of the employee.
            let (pdfo, ml) = (amount_of(r, pf.pdfo)?, amount_of(r, pf.military_levy)?);
            if pdfo.is_positive() || ml.is_positive() {
                visit(PaidPiece::Fee {
                    pay,
                    row,
                    employee: emp,
                    amount,
                    pdfo,
                    ml,
                    account: &account,
                    foreign_act: foreign.as_ref(),
                })?;
                continue;
            }
            // The row pays the parts of the document it is entered on (another performer's act
            // leaves the row to its month), or those of its month.
            let (month, only) = match based.as_ref().filter(|d| d.doc_type != GPH_ACT) {
                Some(src) => {
                    let month = doc_period(src)?.unwrap_or_else(|| Period::of(src.date));
                    sources.load_month(ctx, org, kinds, month)?;
                    if sources.doc_index(&src.id).is_none() {
                        sources.add_doc(ctx, kinds, src.clone(), month)?;
                    }
                    (Some(month), sources.doc_index(&src.id))
                }
                None => (header_month, None),
            };
            let Some(month) = month else {
                visit(PaidPiece::Unsourced {
                    pay,
                    employee: emp,
                    amount,
                    month: None,
                })?;
                continue;
            };
            sources.load_month(ctx, org, kinds, month)?;
            if only.is_none() && !sources.months[&month] {
                visit(PaidPiece::Unsourced {
                    pay,
                    employee: emp,
                    amount,
                    month: Some(month),
                })?;
                continue;
            }
            let idx: Vec<usize> = (0..sources.parts.len())
                .filter(|i| {
                    let s = &sources.parts[*i];
                    s.employee == emp
                        && s.account == account
                        && match only {
                            Some(d) => s.doc == d,
                            None => sources.docs[s.doc].1 == month,
                        }
                })
                .collect();
            let due: Decimal = idx
                .iter()
                .map(|i| sources.parts[*i].net.decimal() * sources.parts[*i].left)
                .sum();
            let share = if due > Decimal::ZERO {
                (amount.decimal() / due).min(Decimal::ONE)
            } else {
                Decimal::ZERO
            };
            for i in &idx {
                let f = share * sources.parts[*i].left;
                if f.is_zero() {
                    continue;
                }
                sources.parts[*i].left -= f;
                let part = &sources.parts[*i];
                let (src, src_month) = &sources.docs[part.doc];
                visit(PaidPiece::Part {
                    pay,
                    employee: emp,
                    part,
                    src,
                    src_month: *src_month,
                    share: f,
                })?;
            }
            let rest = amount - Amount::new(due.max(Decimal::ZERO) * share);
            if rest.is_positive() {
                visit(PaidPiece::Excess {
                    pay,
                    employee: emp,
                    amount,
                    account: &account,
                    month,
                    due: Amount::new(due.max(Decimal::ZERO)),
                    rest,
                })?;
            }
        }
    }
    Ok(())
}

/// The salary payments to employees by the bank and cash documents other than «Виплата зарплати»
/// dated from `from` to `to`: Дт 661 (subconto «Працівник») Кт 30, 31, 33, by document and employee.
fn bank_salary_payments(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: Period,
    to: Period,
) -> Result<Vec<(Document, Id, Amount)>> {
    let chart = ctx.chart()?;
    let mut sums: BTreeMap<(Id, Id), Amount> = BTreeMap::new();
    for e in ctx.gl_entries(&EntryQuery {
        org: Some(*org),
        from: Some(from.first_day()),
        to: Some(to.last_day()),
        dr: Some(engine::acc::WAGES.code().into()),
        ..Default::default()
    })? {
        let g = &e.entry;
        if !engine::acc::MONEY
            .members()
            .iter()
            .any(|m| chart.is_under(&g.cr, m.code()))
        {
            continue;
        }
        let Some(emp) = chart
            .get(&g.dr)
            .and_then(|a| a.subconto_index("employee"))
            .and_then(|i| g.dr_sub[i].clone())
            // A subconto that is not an id means a damaged database; the error names it by its
            // analytics, so a payment never silently drops out of 4ДФ.
            .map(|s| engine::stored_subconto(ctx.app(), "employee", Some(&g.dr), Some(&s)))
            .transpose()?
            .flatten()
        else {
            continue;
        };
        *sums.entry((e.recorder_id, emp)).or_insert(Amount::ZERO) += g.amount;
    }
    let mut out = Vec::new();
    let mut docs: BTreeMap<Id, Option<Document>> = BTreeMap::new();
    for ((rec, emp), amount) in sums {
        if !amount.is_positive() {
            continue;
        }
        let doc = match docs.get(&rec) {
            Some(d) => d.clone(),
            None => {
                let d = ctx.document_opt(&rec)?;
                docs.insert(rec, d.clone());
                d
            }
        };
        if let Some(d) = doc
            && d.doc_type != PAYMENT_DOC
            && d.status == DocStatus::Posted
        {
            out.push((d, emp, amount));
        }
    }
    Ok(out)
}

/// A bank or cash salary payment without «Виплата зарплати» names no month and no document, so it
/// pays the employee's unpaid parts on 661 from the earliest month (two months before the payment)
/// to the payment's month, each month by the same share. Anything beyond the debt of those months
/// (the salary of the opening balances, an advance) is not reported: the program does not know its
/// income before taxes.
#[expect(
    clippy::too_many_arguments,
    reason = "the separate inputs of one step, kept from before X1; grouping them is a separate refactor"
)]
fn spread_bank_payment(
    ctx: &ReadCtx<'_>,
    org: &Id,
    kinds: &Kinds,
    sources: &mut PaidSources,
    pay: &Document,
    emp: Ref<engine::kinds::Employee>,
    amount: Amount,
    visit: &mut dyn FnMut(PaidPiece<'_>) -> Result<()>,
) -> Result<()> {
    let emp = emp.id();
    let last = Period::of(pay.date);
    let mut left = amount.decimal();
    for month in last.prev().prev().through(last) {
        if left <= Decimal::ZERO {
            break;
        }
        sources.load_month(ctx, org, kinds, month)?;
        let idx: Vec<usize> = (0..sources.parts.len())
            .filter(|i| {
                let s = &sources.parts[*i];
                s.employee == emp
                    && s.account == engine::acc::WAGES.code()
                    && sources.docs[s.doc].1 == month
            })
            .collect();
        let due: Decimal = idx
            .iter()
            .map(|i| sources.parts[*i].net.decimal() * sources.parts[*i].left)
            .sum();
        if due <= Decimal::ZERO {
            continue;
        }
        let take = left.min(due);
        let share = take / due;
        left -= take;
        for i in &idx {
            let f = share * sources.parts[*i].left;
            if f.is_zero() {
                continue;
            }
            sources.parts[*i].left -= f;
            let part = &sources.parts[*i];
            let (src, src_month) = &sources.docs[part.doc];
            visit(PaidPiece::Part {
                pay,
                employee: emp,
                part,
                src,
                src_month: *src_month,
                share: f,
            })?;
        }
    }
    if left > Decimal::ZERO {
        visit(PaidPiece::BankRest {
            pay,
            employee: emp,
            amount: Amount::new(left),
        })?;
    }
    Ok(())
}

/// The part of a civil-law or gig act an employee is paid from (one account, the whole act):
/// the income by code and the PDFO and military levy of the act's taxes row.
fn act_part(
    kinds: &Kinds,
    parts: &crate::payroll::domain::rules::PdfoByFeature,
    rows: &[AccrualRow],
    emp: Id,
    t: &Row,
) -> Result<SourcePart> {
    let mut codes: BTreeMap<IncomeFeature, (Amount, Amount, Amount)> = BTreeMap::new();
    for a in rows.iter().filter(|a| a.employee == emp) {
        if let Some(k) = kinds.get(&a.kind)
            && !k.tax_only
        {
            for (code, amount) in df_parts(k, a) {
                codes.entry(code).or_default().0 += amount;
            }
        }
    }
    // The parts the act posted by income feature.
    for (code, part) in parts.iter() {
        let e = codes.entry(code).or_default();
        e.1 += part.pdfo;
        e.2 += part.military_levy;
    }
    Ok(SourcePart {
        doc: 0,
        employee: emp,
        account: String::new(),
        net: amount_of(t, TaxLine::F.to_pay)?,
        codes,
        rows: rows.iter().filter(|a| a.employee == emp).cloned().collect(),
        left: Decimal::ONE,
    })
}
