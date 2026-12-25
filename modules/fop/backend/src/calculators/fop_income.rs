//! The calculator `fop.income` that keeps the income book:
//! follows the register of the core `money_nature` (the nature of every movement of money its
//! module declared — the money of `cash` and the card sales of the fiscal checks
//! waiting on 333), the manual records and the status changes, and writes the registers
//! `fop.income` and `fop.expense`.
//!
//! * Дохід — кошти, отримані в грошовій формі; дата доходу — дата надходження (п. 292.1,
//!   п. 292.6 ПКУ: касовий метод). Валюта — за курсом НБУ на дату надходження (п. 292.5): рух
//!   регістру `cash` уже містить гривневу суму на дату документа.
//! * Не є доходом: позики, повернення від постачальника, власні кошти, внутрішні переміщення,
//!   обмін валюти; пасивні доходи ФОП (п. 292.1, абзаци про ФОП; п. 292.11 ПКУ).
//! * Платник ПДВ (3 %) — дохід без ПДВ (п. 292.1 ПКУ).
//! * Повернення передоплати покупцю (пп. 5 п. 292.11 ПКУ) зменшує дохід того податкового
//!   періоду, у якому аванс включено до доходу (ЗІР
//!   107.01.07 № 42109): повернення зіставляється з останніми надходженнями від того самого
//!   покупця (LIFO); частина, що припадає на надходження попереднього податкового періоду
//!   (квартал 3 групи і юрособи, рік 1–2 груп — п. 294.1 ПКУ), отримує дату того надходження
//!   (`incomeDate`) і йде в декларацію того періоду — уточнюючою; решта зменшує дохід періоду
//!   повернення.
//! * Продаж через комісіонера — уся виручка: утримана винагорода й зараховане взаємозаліком —
//!   записами `fop.commission_income`.
//! * Перевищення ліміту — частина понад ліміт за ставкою 15 % (п. 293.4 ПКУ).

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};

use chrono::Datelike;
use engine::cash::NatureRecord;
use engine::kinds::Counterparty;
use engine::prelude::*;
use engine::typed::{Ref, RegisterRecord};
use kernel::OnDate;
use kernel::Year;

use crate::domain::classify::{Class, classify};
use crate::domain::income_split::{
    Flow, IncomePart, SplitRules, YearState, income_parts, vat_part,
};
use crate::model::overrides;
use crate::model::policy::FopPolicy;
use crate::model::rates::YearRates;
use crate::model::status::{RateClass, Timeline};
use crate::queries::income::fact;
use crate::registers::fop_expense::{ExpenseKind, ExpenseRecord};
use crate::registers::fop_income::{IncomeKind, IncomeRecord};
use crate::registers::fop_income_src::IncomeSrcRecord;
use crate::registers::fop_status_marks::StatusMarkRecord;
use crate::registers::{EXPENSE, INCOME, INCOME_SRC};

/// Code (and `source`) of the calculator.
pub const CALC: &str = "fop.income";

/// A source of the income book in time order.
enum Source {
    Cash(StoredMovement),
    Manual(StoredMovement),
}

impl Source {
    fn key(&self) -> (Moment, Id, i64) {
        match self {
            Source::Cash(m) | Source::Manual(m) => (m.moment, m.recorder_id, m.line_no),
        }
    }

    /// The recorder of the source at its moment: the book rows it produces are booked on its
    /// document.
    fn recorder(&self) -> Recorder {
        match self {
            Source::Cash(m) | Source::Manual(m) => m.recorder(),
        }
    }
}

/// The calculator of the income book: follows the register of the core `money_nature`,
/// manual records and status changes.
pub struct IncomeCalculator;

fn year_start(year: Year) -> Moment {
    Moment::start_of(year.first_day())
}

/// State of the year before a moment, from the stored income book.
fn state_before(ctx: &ReadCtx<'_>, org: &Id, from: Moment) -> Result<YearState> {
    let year = from.date.year();
    let mut st = YearState {
        year,
        ..Default::default()
    };
    let q = MovementQuery::new(INCOME, *org)
        .after(MomentBound::Before(year_start(Year::of(from.date))))
        .through(MomentBound::Before(from))
        .source(CALC);
    for m in ctx.movements(&q)? {
        let r = IncomeRecord::from_reg_row(&m.row)?;
        // пп. 9-1.4.1 п. 9-1 підрозд. 8 розд. XX ПКУ: the income of the 2 % regime does not count
        // toward the limit (the full recalculation leaves it out the same way, `income_parts`).
        if r.rate_class == Some(RateClass::R2) {
            continue;
        }
        if r.kind == IncomeKind::Refund {
            // A refund of an advance of an earlier year does not reduce this year.
            if r.income_date.is_none_or(|d| d.year() == year) {
                st.cum -= r.amount;
            }
        } else if r.kind.is_income() {
            st.cum += r.amount;
            st.last_class = r.rate_class;
        }
    }
    Ok(st)
}

/// A receipt of a buyer not yet refunded: its date, its income and its rate class.
#[derive(Debug, Clone)]
struct Lot {
    date: Date,
    amount: Amount,
    class: Option<RateClass>,
}

/// Receipts from buyers not yet refunded, by buyer: loaded from the stored book before the
/// recalculation and updated as the sources are processed. A refund takes the latest receipts first
/// (LIFO: an advance not yet shipped is the latest one).
struct Lots {
    from: Moment,
    by_buyer: HashMap<Ref<Counterparty>, Vec<Lot>>,
}

impl Lots {
    fn new(from: Moment) -> Self {
        Lots {
            from,
            by_buyer: HashMap::new(),
        }
    }

    fn of(
        &mut self,
        ctx: &ReadCtx<'_>,
        org: &Id,
        buyer: Ref<Counterparty>,
    ) -> Result<&mut Vec<Lot>> {
        let entry = match self.by_buyer.entry(buyer) {
            Entry::Occupied(e) => return Ok(e.into_mut()),
            Entry::Vacant(e) => e,
        };
        let mut lots = Vec::new();
        let q = MovementQuery::new(INCOME, *org)
            .filter(DimFilter::new().dim(IncomeRecord::F.counterparty, &buyer))
            .through(MomentBound::Before(self.from))
            .source(CALC);
        for m in ctx.movements(&q)? {
            let r = IncomeRecord::from_reg_row(&m.row)?;
            if r.kind == IncomeKind::Refund {
                // Replays a stored refund: its parts were booked when it was recalculated, so here
                // it only takes its receipts out of the lots.
                #[expect(unused_must_use, reason = "a replayed refund only moves the lots")]
                take(&mut lots, r.amount);
            } else if r.kind.is_income() {
                lots.push(Lot {
                    date: m.moment.date,
                    amount: r.amount,
                    class: r.rate_class,
                });
            }
        }
        Ok(entry.insert(lots))
    }
}

/// Takes `amount` from the latest receipts. Returns the parts `(date, class, amount)` and the
/// amount that no receipt covers.
fn take(lots: &mut Vec<Lot>, amount: Amount) -> (Vec<(Date, Option<RateClass>, Amount)>, Amount) {
    let mut left = amount;
    let mut parts = Vec::new();
    while left.is_positive() {
        let Some(top) = lots.last_mut() else {
            break;
        };
        let t = top.amount.min_of(left);
        parts.push((top.date, top.class, t));
        top.amount -= t;
        left -= t;
        if !top.amount.is_positive() {
            lots.pop();
        }
    }
    (parts, left)
}

/// Whether the receipt is in an earlier single tax period than the refund: a quarter for the 3rd
/// group or a legal entity, a year for groups 1–2 (п. 294.1 ПКУ).
fn earlier_period(timeline: &Timeline, receipt: Date, refund: Date) -> bool {
    let Some(s) = timeline.on(receipt).map(OnDate::into_value) else {
        return false;
    };
    if !s.is_single() {
        return false;
    }
    if s.group.is_some_and(crate::model::status::Group::is_fixed) {
        receipt.year() != refund.year()
    } else {
        (receipt.year(), receipt.month0() / 3) != (refund.year(), refund.month0() / 3)
    }
}

/// Splits a refund to a buyer. A part that falls on receipts of an earlier tax period keeps the
/// class and date of that receipt (`incomeDate`) and does not reduce this year's limit when the
/// receipt is of another year. The rest reduces the income of the refund's period (`income_parts`).
/// `refund` is the whole refund (the net amount, VAT, the buyer and the activity).
fn refund_parts(
    state: &mut YearState,
    matched: Vec<(Date, Option<RateClass>, Amount)>,
    unmatched: Amount,
    timeline: &Timeline,
    refund_date: Date,
    rules: SplitRules,
    refund: Flow,
) -> Vec<(IncomePart, Option<Date>)> {
    let class = rules.class;
    let Flow {
        net,
        vat,
        counterparty,
        kved,
        ..
    } = refund;
    let mut current = unmatched;
    let mut prior = Vec::new();
    for (d, c, a) in matched {
        if earlier_period(timeline, d, refund_date) {
            prior.push((d, c, a));
        } else {
            current += a;
        }
    }
    let share = |a: Amount| vat_part(vat, a, net);
    let mut out = Vec::new();
    let mut vat_left = vat;
    for (i, (d, c, a)) in prior.iter().enumerate() {
        let last = i + 1 == prior.len() && current.is_zero();
        let v = if last { vat_left } else { share(*a) };
        vat_left -= v;
        if d.year() == state.year {
            state.cum -= *a;
        }
        out.push((
            IncomePart {
                kind: IncomeKind::Refund,
                class: c.or(Some(class)),
                sign: -1,
                amount: *a,
                gross: *a + v,
                vat: v,
                counterparty,
                kved,
            },
            Some(*d),
        ));
    }
    if !current.is_zero() || out.is_empty() {
        for p in income_parts(
            state,
            rules,
            Flow {
                kind: IncomeKind::Refund,
                refund: true,
                net: current,
                vat: vat_left,
                counterparty,
                kved,
            },
        ) {
            out.push((p, None));
        }
    }
    out
}

impl Calculator for IncomeCalculator {
    fn code(&self) -> &str {
        CALC
    }

    /// What it reads besides the books (`Calculator::reads`): the classes that its runs read; every
    /// run is checked against them.
    fn reads(&self) -> engine::Reads {
        engine::Reads {
            info: &["accounting_policy", "fop.tax_status"],
            cards: &["organization", "tax"],
            posted_cards: &[],
            tables: &[],
            // The manual classification of a receipt (`fop.receipt.classify`), read at the step of
            // the receipt (its movement of `money_nature`).
            document_tables: const { &[overrides::RECEIPT_OVERRIDES.name()] },
        }
    }
    fn label(&self) -> Option<&str> {
        Some("Дохід ФОП")
    }

    fn watches(&self) -> &[&str] {
        &[
            NatureRecord::CODE,
            IncomeSrcRecord::CODE,
            StatusMarkRecord::CODE,
        ]
    }

    // It reads primary data — `money_nature`, manual records, status marks — and the records of
    // `fop.commission_income` of the same round; the split 36x ↔ 68x / 63x ↔ 37x that
    // `settlement_split` may rebuild does not change the classification of a receipt.
    fn after(&self) -> &[&'static str] {
        &[super::commission_income::CALC]
    }

    /// The income book and the paid expenses. The organization card (`taxSystem` / `vatPayer` on
    /// today) is not written here, so a recalculation does not depend on the day it runs
    /// (`engine.calculator_reads_no_today`).
    fn writes(&self) -> Writes {
        Writes {
            registers: &[IncomeRecord::CODE, ExpenseRecord::CODE],
            ..Writes::NOTHING
        }
    }

    fn recalc(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        _keys: &[DimKey],
        from: Moment,
    ) -> Result<()> {
        // 1. Removes the calculator's own rows from the moment on.
        let after = MomentBound::Before(from);
        let mut recorders: Vec<Id> = Vec::new();
        for reg in [INCOME, EXPENSE] {
            for m in tx.movements(&MovementQuery::new(reg, *org).after(after).source(CALC))? {
                if !recorders.contains(&m.recorder_id) {
                    recorders.push(m.recorder_id);
                }
            }
        }
        for r in &recorders {
            tx.delete_movements(r, None)?;
        }
        let timeline = Timeline::load(&tx.read(), org)?;
        if timeline.is_empty() {
            return Ok(());
        }
        let kind = crate::model::status::org_kind(&tx.read(), org)?;
        let legal = kind == engine::core_catalogs::OrgKind::Legal;
        // 2. sources from the moment, in time order
        let mut sources: Vec<Source> = tx
            .movements(&MovementQuery::new(NatureRecord::CODE, *org).after(after))?
            .into_iter()
            .map(Source::Cash)
            .collect();
        sources.extend(
            tx.movements(&MovementQuery::new(INCOME_SRC, *org).after(after))?
                .into_iter()
                .map(Source::Manual),
        );
        sources.sort_by_key(|s| s.key());
        let mut state = state_before(&tx.read(), org, from)?;
        let mut rates: BTreeMap<i32, YearRates> = BTreeMap::new();
        // The income limit of a year and a group (proportional in 2023, пп. 9-1.4.3).
        let mut limits: BTreeMap<(i32, u8), Option<Amount>> = BTreeMap::new();
        // The tax codes of budget payments, read once.
        let mut taxes: HashMap<Id, String> = HashMap::new();
        let mut lines: HashMap<Id, i64> = HashMap::new();
        let mut writes: Vec<(Recorder, RegMovement)> = Vec::new();
        let mut lots = Lots::new(from);
        for s in &sources {
            let (moment, recorder) = (s.key().0, s.key().1);
            let date = moment.date;
            if date.year() != state.year {
                state = YearState {
                    year: date.year(),
                    ..Default::default()
                };
            }
            let Some(status) = timeline.on(date).map(OnDate::into_value).cloned() else {
                continue;
            };
            // п. 25 підрозд. 10 розд. XX ПКУ: the income of the months of service is not charged
            // (and not split at the limit for the 15 % either). It still counts toward the annual
            // limit of п. 291.4, because the exemption is from charging and paying the tax, not
            // from the status of a single tax payer (LAW; ДПС, ЗІР № 44389, вимагає 15 % із суми
            // перевищення — про це кажуть повідомлення про перевищення, `queries::limit`).
            let mobilized = status.mobilized_month(date);
            let class = if mobilized {
                RateClass::Mobilized
            } else {
                status.normal_class()
            };
            let limit = if mobilized {
                None
            } else if status.is_single() {
                let year = match rates.entry(date.year()) {
                    std::collections::btree_map::Entry::Occupied(o) => o.into_mut(),
                    std::collections::btree_map::Entry::Vacant(v) => {
                        v.insert(YearRates::load(&tx.read(), kernel::Year::of(date))?)
                    }
                };
                // Loads the limit of the year; in 2023, after the 2 % regime, it is proportional
                // (пп. 9-1.4.3 п. 9-1 підрозд. 8 розд. XX ПКУ).
                match status.group {
                    Some(g) => match limits.entry((date.year(), g.number())) {
                        std::collections::btree_map::Entry::Occupied(o) => *o.get(),
                        std::collections::btree_map::Entry::Vacant(v) => {
                            *v.insert(crate::queries::limit::group_limit(
                                &tx.read(),
                                org,
                                &timeline,
                                year,
                                g,
                                kernel::Year::of(date),
                            )?)
                        }
                    },
                    None => None,
                }
            } else {
                None
            };
            let policy = FopPolicy::of(&tx.read(), org, date)?;
            let rules = SplitRules {
                class,
                limit,
                legal,
            };
            let mut out: Vec<(String, RegMovement)> = Vec::new();
            let mut received: Vec<IncomePart> = Vec::new();
            match s {
                Source::Cash(m) => {
                    let f = fact(&tx.read(), &mut taxes, m)?;
                    let over = overrides::get(&tx.read(), &m.recorder_id)?;
                    let c = classify(&f, kind, &policy, over.as_ref().map(|o| o.kind.as_str()));
                    // The VAT the money contains by its document (п. 292.1 ПКУ: a VAT payer keeps
                    // the income without VAT).
                    let vat = if status.vat_payer {
                        f.vat.min_of(f.amount)
                    } else {
                        Amount::ZERO
                    };
                    match c {
                        Class::Income(k) => {
                            // ФОП — 15 % (п. 293.4 ПКУ); юрособа — подвійна ставка (п. 293.5);
                            // пп. 2 п. 293.4: ФОП 1–2 груп — і за вид діяльності, не зазначений
                            // у реєстрі платників ЄП (КВЕД надходження; як у ручному
                            // записі); 3 група — за своєю ставкою
                            let unregistered = !legal && status.outside_register_at_15(f.kved);
                            let class =
                                if (k == IncomeKind::Violation || unregistered) && !mobilized {
                                    class.excess_for(legal)
                                } else {
                                    class
                                };
                            for p in income_parts(
                                &mut state,
                                SplitRules { class, ..rules },
                                Flow {
                                    kind: k,
                                    refund: false,
                                    net: f.amount - vat,
                                    vat,
                                    counterparty: f.counterparty,
                                    // A receipt without an activity is counted under the main
                                    // activity of the status on its date, not of the status at the
                                    // end of the declaration period.
                                    kved: f.kved.or(status.main_kved()),
                                },
                            ) {
                                out.push((INCOME.into(), income_movement(&p)));
                                received.push(p);
                            }
                        }
                        Class::Refund => {
                            // The part of the refund that falls on receipts of an earlier tax
                            // period reduces the income of that period.
                            let net = f.amount - vat;
                            let (matched, unmatched) = match f.counterparty {
                                Some(cp) => take(lots.of(&tx.read(), org, cp)?, net),
                                None => (Vec::new(), net),
                            };
                            for (p, d) in refund_parts(
                                &mut state,
                                matched,
                                unmatched,
                                &timeline,
                                date,
                                rules,
                                Flow {
                                    kind: IncomeKind::Refund,
                                    refund: true,
                                    net,
                                    vat,
                                    counterparty: f.counterparty,
                                    kved: None,
                                },
                            ) {
                                out.push((INCOME.into(), refund_movement(&p, d)));
                            }
                        }
                        Class::Passive => out.push((
                            INCOME.into(),
                            income_movement(&IncomePart {
                                kind: IncomeKind::Passive,
                                class: None,
                                sign: 1,
                                amount: f.amount,
                                gross: f.amount,
                                vat: Amount::ZERO,
                                counterparty: f.counterparty,
                                kved: None,
                            }),
                        )),
                        Class::Expense(k) => {
                            // ПДВ є лише в оплаті постачальнику (операція з контрагентом, де
                            // документ показує ставку); у зарплаті, податках, комісії банку й
                            // інших видатках ставки ПДВ документ не має — типове «20 %» прихованого
                            // поля не означає ПДВ (наказ № 405, розд. I п. 10: витрати без ПДВ —
                            // лише там, де ПДВ є)
                            let vat = if (status.vat_payer || !status.is_single())
                                && k == ExpenseKind::Goods
                            {
                                f.vat.min_of(f.amount)
                            } else {
                                Amount::ZERO
                            };
                            out.push((
                                EXPENSE.into(),
                                ExpenseRecord {
                                    kind: k,
                                    counterparty: f.counterparty,
                                    // The employee paid wages (the payee that is no counterparty).
                                    employee: f.employee,
                                    // The tax of a budget payment determines its column in the form
                                    // of наказ Мінфіну № 405.
                                    tax: f.tax.filter(|_| k == ExpenseKind::Taxes),
                                    amount: f.amount - vat,
                                    gross: f.amount,
                                    vat,
                                    asset: None,
                                }
                                .receipt(),
                            ));
                        }
                        // An unclassified receipt is no income until the accountant decides (the
                        // closing step `fop.income_check` does not pass it).
                        Class::NotIncome(_) | Class::Ignore | Class::NeedsDecision => {}
                    }
                }
                Source::Manual(m) => {
                    let src = IncomeSrcRecord::from_reg_row(&m.row)?;
                    let k = src.kind;
                    // The withheld fee and the offset of a commission agent: the answer is about an
                    // entrepreneur on the single tax.
                    if m.source == super::commission_income::CALC && !status.commission_income(kind)
                    {
                        continue;
                    }
                    let kved = src.kved.or(status.main_kved());
                    // пп. 2 п. 293.4 ПКУ: 15 % ФОП 1–2 груп — і за вид діяльності, не
                    // зазначений у реєстрі; 3 групі — її ставка; п. 293.5 (юрособа)
                    // незареєстрованого виду діяльності не називає, тож юрособі він окремої
                    // ставки не дає
                    let unregistered = !legal && status.outside_register_at_15(kved);
                    let violation = src.violation.is_some() || unregistered;
                    let class = if violation && !mobilized {
                        class.excess_for(legal)
                    } else {
                        class
                    };
                    let rules = SplitRules { class, ..rules };
                    let vat = if status.vat_payer {
                        src.vat
                    } else {
                        Amount::ZERO
                    };
                    // The report was made by a VAT payer, the income falls on a date when it is one
                    // no more: the whole sum, like the money of the same sale on that date
                    // (unverified: пп. 1 п. 292.11 ПКУ names no such change of the status).
                    let amount = if m.source == super::commission_income::CALC {
                        src.amount + src.vat - vat
                    } else {
                        src.amount
                    };
                    let refund = m.sign < 0;
                    // юрособа: порушення умов, крім негрошової форми (ряд. 03 J0103509), — дохід
                    // від видів діяльності, що не дають права на спрощену систему (ряд. 04,
                    // п. 293.5 ПКУ)
                    let kind_code = if refund {
                        IncomeKind::Refund
                    } else if legal && violation && manual_kind(k) != IncomeKind::NonMonetary {
                        IncomeKind::Violation
                    } else {
                        manual_kind(k)
                    };
                    let counterparty = src.counterparty;
                    if refund && let Some(cp) = counterparty {
                        let (matched, unmatched) = take(lots.of(&tx.read(), org, cp)?, amount);
                        // A refund entered by hand takes receipts like a bank refund does; a
                        // negative correction fixes a book error in its own period.
                        let (matched, unmatched) = if k == IncomeKind::Refund {
                            (matched, unmatched)
                        } else {
                            (Vec::new(), amount)
                        };
                        for (p, d) in refund_parts(
                            &mut state,
                            matched,
                            unmatched,
                            &timeline,
                            date,
                            rules,
                            Flow {
                                kind: IncomeKind::Refund,
                                refund: true,
                                net: amount,
                                vat,
                                counterparty,
                                kved,
                            },
                        ) {
                            out.push((INCOME.into(), refund_movement(&p, d)));
                        }
                    } else {
                        for p in income_parts(
                            &mut state,
                            rules,
                            Flow {
                                kind: kind_code,
                                refund,
                                net: amount,
                                vat,
                                counterparty,
                                kved,
                            },
                        ) {
                            out.push((INCOME.into(), income_movement(&p)));
                            received.push(p);
                        }
                    }
                }
            }
            // Remembers the buyers' receipts that a later refund can take.
            for p in received {
                if p.sign > 0
                    && p.kind.is_income()
                    && let Some(cp) = p.counterparty
                {
                    lots.of(&tx.read(), org, cp)?.push(Lot {
                        date,
                        amount: p.amount,
                        class: p.class,
                    });
                }
            }
            for (_, mv) in out {
                let line = lines.entry(recorder).or_insert(0);
                *line += 1;
                writes.push((s.recorder(), mv.line(*line)));
            }
        }
        for (rec, mv) in writes {
            tx.insert_movement(&rec, &mv)?;
        }
        Ok(())
    }
}

/// The kind of a manual record in the book: free goods and a non-monetary income keep theirs,
/// the rest is a manual record.
fn manual_kind(k: IncomeKind) -> IncomeKind {
    match k {
        IncomeKind::FreeGoods => IncomeKind::FreeGoods,
        IncomeKind::NonMonetary => IncomeKind::NonMonetary,
        IncomeKind::AgentFee => IncomeKind::AgentFee,
        IncomeKind::Sale
        | IncomeKind::Other
        | IncomeKind::Manual
        | IncomeKind::Violation
        | IncomeKind::Refund
        | IncomeKind::Passive => IncomeKind::Manual,
    }
}

/// A refund record; `income_date` is the receipt of an earlier tax period whose income it reduces.
fn refund_movement(p: &IncomePart, income_date: Option<Date>) -> RegMovement {
    movement(p, income_date)
}

fn income_movement(p: &IncomePart) -> RegMovement {
    movement(p, None)
}

fn movement(p: &IncomePart, income_date: Option<Date>) -> RegMovement {
    let record = IncomeRecord {
        kind: p.kind,
        rate_class: p.class,
        counterparty: p.counterparty,
        kved: p.kved,
        income_date,
        amount: p.amount,
        gross: p.gross,
        vat: p.vat,
    };
    if p.sign < 0 {
        record.expense()
    } else {
        record.receipt()
    }
}
