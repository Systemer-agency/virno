//! «Продаж валюти» (`cash.currency_sale`).
//!
//! The currency leaves the currency account at its book value (the НБУ rate on the document
//! date) and the bank credits hryvnias at its commercial rate. Only the difference between the
//! two is income or an expense (the same rule as the purchase,
//! [`ExchangeResult`]): НП(С)БО 15 п. 6.8 and НП(С)БО 16 п. 9.6 — the book value of currency is
//! neither income nor an expense; Інструкція № 291, субрахунки 711 і 942 — «додатна (від'ємна)
//! різниця між ціною купівлі-продажу іноземної валюти та її балансовою вартістю»:
//! * Дт 334 Кт 312 — currency transferred for sale (currency amount × НБУ rate, the book value);
//! * Дт 311 Кт 334 — hryvnias credited by the bank (currency amount × commercial rate);
//! * the result closes 334: a gain Дт 334 Кт 711, a loss Дт 942 Кт 334 — never both;
//! * bank commission — Дт 92 Кт 311 (НП(С)БО 16 п. 18: «витрати, пов'язані з купівлею-продажем
//!   валюти» are administrative).
//!
//! The bank may credit the hryvnias on a later day (`settlementDate`; the mark `inTransit` until it
//! does): the currency waits on 334, a monetary item in the currency (НП(С)БО 21 п. 4), so on the
//! day the exchange is completed it is brought to the НБУ rate of that day — Дт 334 Кт 714 /
//! Дт 945 Кт 334 (п. 8) — and the result of the sale is counted from this book value. A balance
//! sheet date between the two days revalues 334 with the other monetary items (`fx_revaluation`),
//! so the document books the change after the last of them ([`transit_difference`]). The
//! commission withheld out of the proceeds — Дт 92 Кт 334 on the day the bank withheld it
//! (`commissionChargeDate`).
//!
//! Before it leaves, the sold currency is brought from its book value (the share of the hryvnia
//! balance of the account) to the НБУ rate of the sale date — the exchange difference of a
//! monetary item on the date of the operation, Дт 312 Кт 714 / Дт 945 Кт 312 (НП(С)БО 21 п. 8),
//! written by the calculator `fx_money` (`engine::fx::money`) by the final
//! chronology of the account; the month-end revaluation `fx_revaluation` then revalues only the
//! change of the rate after the sale.

pub mod model;

use engine::prelude::*;
use print::format;

use engine::acc;
use engine::cash::{Holder, HolderKind, MoneyNature};
use engine::core_catalogs::IncomeItem;
use engine::kinds::{CashFlowItem, ExpenseItem};
use engine::typed::{DocDraft, DocInvariants, FieldSet, Kind, Ref, TypedRow};
use kernel::{CurAmount, FxRate, Valued};

use crate::documents::common::{check_available, seeded_ref};
use crate::documents::currency_exchange::{
    ChartSides, CommissionDay, DateWords, Entered, Exchange, ExchangeResult, day_moment, figures,
};
use crate::documents::currency_purchase::{
    Commission, Transit, check_rate, clear_bank_dates, commission_entry, current_accounts,
    load_account, write_figures,
};
use model::CurrencySaleHeader;

/// Seeded expense item of the negative difference of a sale of currency (Дт 942).
pub const COST_ITEM: &str = "currency_sale_cost";

/// Продаж валюти.
pub struct CurrencySale;

/// The item chosen, otherwise the seeded one.
fn item_or_seeded<K: Kind>(
    ctx: &dyn PostingReads,
    chosen: Option<Ref<K>>,
    code: &str,
) -> Result<Option<Ref<K>>> {
    match chosen {
        Some(i) => Ok(Some(i)),
        None => seeded_ref::<K>(ctx, code),
    }
}

/// `cur` in hryvnias at the НБУ rate of `day`.
fn at_nbu_rate(ctx: &dyn PostingReads, cur: CurAmount, day: Date) -> Result<Amount> {
    let rate = ctx.rate(cur.currency().as_str(), day)?;
    let rate =
        FxRate::entered(cur.currency(), rate).map_err(|e| Error::validation(e.to_string()))?;
    Ok(FxRate::convert(rate, cur)?)
}

/// The exchange difference of the currency `cur` in transit since `sent`, on the day `day` the
/// exchange is completed: its value `book` at the НБУ rate of the day minus the value the books
/// have for it — of the last balance sheet date passed in transit (the closing of the month has
/// revalued 334 to it, НП(С)БО 21 п. 7 «а»), otherwise of the day it left the account.
fn transit_difference(
    ctx: &dyn PostingReads,
    cur: CurAmount,
    sent: Date,
    day: Date,
    book: Amount,
) -> Result<Amount> {
    let month_end = kernel::Period::of(day).first_day().pred_opt();
    // saturate: no balance sheet date has passed in transit, so the books hold the value of the day
    // it left the account
    let valued = month_end.filter(|m| *m >= sent).unwrap_or(sent);
    Ok(book - at_nbu_rate(ctx, cur, valued)?)
}

/// The entry of [`transit_difference`] on 334 (always operating — 714 / 945, НП(С)БО 21 п. 8
/// абз. 2: money), hryvnias only in the currency, with the item «Вплив зміни валютних курсів» of
/// the cash flow (line 3410), as the difference of the money written off (`fx_money`).
fn transit_fx(
    ctx: &dyn PostingReads,
    set: &mut MovementSet,
    cur: CurAmount,
    [sent, day]: [Date; 2],
    book: Amount,
    at: kernel::Moment,
) -> Result<()> {
    let diff = transit_difference(ctx, cur, sent, day, book)?;
    let transit =
        acc::CASH_IN_TRANSIT_FOREIGN.with(seeded_ref::<CashFlowItem>(ctx, "fx_revaluation")?);
    let zero = CurAmount::zero(cur.currency());
    let content = format!(
        "Курсова різниця валюти в дорозі: {} {} на {}",
        format::amount(cur.amount()),
        cur.currency(),
        kernel::format_date_ua(day)
    );
    if diff.is_positive() {
        let gain = seeded_ref::<IncomeItem>(ctx, engine::fx::activity::GAIN_ITEM)?;
        set.entry(
            acc::entry(transit, acc::OPERATING_EXCHANGE_GAINS.with(gain), diff)
                .dr_cur(zero)
                .at(at)
                .content(content),
        );
    } else if diff.is_negative() {
        let loss = seeded_ref::<ExpenseItem>(ctx, engine::fx::activity::LOSS_ITEM)?;
        set.entry(
            acc::entry(acc::OPERATING_EXCHANGE_LOSSES.with(loss), transit, -diff)
                .cr_cur(zero)
                .at(at)
                .content(content),
        );
    }
    Ok(())
}

impl DocumentType for CurrencySale {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of("cash.currency_sale", "Продаж валюти", "Продаж валюти")
            .total_labels(&[
                ("currencyAmount", "Сума у валюті"),
                ("nbuAmount", "За курсом НБУ"),
                ("difference", "Різниця"),
                engine::meta::total_labels::TOTAL,
            ])
            .moves(&["cash"])
            .capability(Cap::CurrencyExchange)
            .number_prefix("ПРВ-")
            .printable()
            .header_of::<CurrencySaleHeader>()
    }

    fn new_draft(
        &self,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        _based_on: Option<&Document>,
    ) -> Result<()> {
        let (uah_account, cur_account) = current_accounts(ctx, &doc.org)?;
        let h = CurrencySaleHeader::F;
        if let Some(a) = cur_account {
            doc.header.write(h.currency_account, a);
        }
        if let Some(a) = uah_account {
            doc.header.write(h.bank_account, a);
        }
        if let Some(i) = seeded_ref::<IncomeItem>(ctx, "currency_sale")? {
            doc.header.write(h.income_item, i);
        }
        if let Some(i) = seeded_ref::<ExpenseItem>(ctx, COST_ITEM)? {
            doc.header.write(h.expense_item, i);
        }
        if let Some(i) = seeded_ref::<ExpenseItem>(ctx, "bank_fees")? {
            doc.header.write(h.fee_expense_item, i);
        }
        Ok(())
    }

    fn on_copy(
        &self,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        _source: &Document,
    ) -> Result<()> {
        clear_bank_dates(doc);
        Ok(())
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        write_figures(ctx, doc, false)
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = CurrencySaleHeader::read_in(&doc.header, &engine::typed::Currencies::of(ctx))?;
        let source = Holder::load(
            ctx,
            HolderKind::Bank,
            &doc.org,
            engine::cash::HolderRef::new(h.currency_account.id()),
        )?;
        let target = Holder::load(
            ctx,
            HolderKind::Bank,
            &doc.org,
            engine::cash::HolderRef::new(h.bank_account.id()),
        )?;
        let e = Entered::of(ctx, doc)?;
        let done = e.settlement().completed_on(doc.date);
        let f = figures(ctx, doc)?.ok_or_else(|| {
            Error::business(format!(
                "Курс НБУ {} на {} не встановлено",
                source.currency,
                // saturate: an exchange not completed is of the day of the debit
                kernel::format_date_ua(done.unwrap_or(doc.date))
            ))
        })?;
        let commercial = f.commercial_rate.ok_or_else(|| {
            Error::field(
                CurrencySaleHeader::F.commercial_rate.name(),
                "Курс продажу має бути більшим за нуль",
            )
        })?;
        let cur = f.currency_amount;
        check_available(ctx, &source, cur.amount())?;
        // The currency sold at its value at the НБУ rate of the day it leaves the account.
        let sent_amount = at_nbu_rate(ctx, cur, doc.date)?;
        let sold = Valued::new(cur, sent_amount)
            .ok_or_else(|| Error::internal("the currency of a sale is the hryvnia".to_string()))?;
        // НП(С)БО 21 п. 8: the sold part of the balance is brought to the НБУ rate of the date by
        // the calculator `fx_money`
        let mut set = MovementSet::new();
        let cfi = seeded_ref::<CashFlowItem>(ctx, "currency_exchange")?;
        // saturate: a blank cash-flow item stays blank in the entry
        let cfi_s = cfi.map(|c| c.to_string()).unwrap_or_default();
        // 334 carries the cash-flow item.
        let transit = acc::CASH_IN_TRANSIT_FOREIGN.with(cfi);
        let code = cur.currency();
        set.entry(
            GlEntry::credit_only(&source.gl, sent_amount)
                .dr_side(&transit)
                .cr_subs([source.id.to_string(), cfi_s.clone()])
                .dr_cur(cur)
                .cr_cur(cur)
                .content(format!(
                    "Перераховано на продаж {} {code} за курсом НБУ {}",
                    format::amount(cur.amount()),
                    format::rate(ctx.rate(code.as_str())?)
                )),
        );
        // A sale of currency is an exchange, no income (ПКУ п. 292.11).
        set.regs
            .extend(source.valued_movement(-1, sold, MoneyNature::Exchange)?);
        let commission_day = e.commission_day();
        let commission_apart = match commission_day {
            CommissionDay::Transit(day) => {
                done.is_none_or(|c| kernel::Period::of(c) != kernel::Period::of(day))
            }
            CommissionDay::Debit | CommissionDay::Unknown => false,
        };
        if let Some(day) = done {
            let at = day_moment(doc, day);
            if day != doc.date {
                transit_fx(ctx, &mut set, cur, [doc.date, day], f.nbu_amount, at)?;
            }
            // The bank credits the proceeds less the commission it withholds out of them.
            let credited = if commission_day.in_transit() {
                f.uah_amount - f.commission
            } else {
                f.uah_amount
            };
            set.entry(
                GlEntry::debit_only(&target.gl, credited)
                    .dr_subs([target.id.to_string(), cfi_s])
                    .cr_side(&transit)
                    // The currency leaves 334 with the hryvnias that the bank paid for it.
                    .cr_cur(cur)
                    .at(at)
                    .content(format!(
                        "Зараховано від продажу {} {code} за курсом {}",
                        format::amount(cur.amount()),
                        format::rate(commercial.rate())
                    )),
            );
            let income = item_or_seeded(ctx, h.income_item, "currency_sale")?;
            let cost = item_or_seeded(ctx, h.expense_item, COST_ITEM)?;
            // The result of the sale is only the difference with the book value.
            if let Some(entry) = ExchangeResult::of_figures(Exchange::Sale, &f).entry(
                &transit,
                Some(code),
                (
                    acc::CURRENCY_TRADING_INCOME.with(income),
                    "Різниця між курсом продажу і курсом НБУ (дохід від продажу валюти)",
                ),
                (
                    acc::CURRENCY_TRADING_EXPENSES.with(cost),
                    "Різниця між курсом НБУ і курсом продажу (витрати на продаж валюти)",
                ),
            ) {
                set.entry(entry.at(at));
            }
            if commission_apart && f.commission.is_positive() {
                // The hryvnias of the commission of the earlier month close against the proceeds.
                let fee = acc::CASH_IN_TRANSIT_FOREIGN
                    .with(seeded_ref::<CashFlowItem>(ctx, "bank_fees")?);
                set.entry(
                    acc::entry(fee.clone(), fee, f.commission)
                        .cr_cur(CurAmount::zero(code))
                        .at(at)
                        .content("Комісію банку, утриману минулого місяця, зараховано з виручки"),
                );
            }
            set.regs.extend(
                target
                    .valued_movement(1, Valued::in_uah(credited), MoneyNature::Exchange)?
                    .at(at),
            );
        }
        if f.commission.is_positive() {
            commission_entry(
                ctx,
                doc,
                &mut set,
                Commission {
                    amount: f.commission,
                    day: commission_day,
                    item: h.fee_expense_item,
                    account: &target,
                    transit: if commission_apart {
                        Transit::Apart
                    } else {
                        Transit::Currency(code)
                    },
                    content: "Комісія банку за продаж валюти",
                },
            )?;
            // Withheld out of the proceeds, the commission is no movement of the account.
            if !commission_day.in_transit() {
                set.regs.extend(target.valued_movement(
                    -1,
                    Valued::in_uah(f.commission),
                    MoneyNature::BankFee,
                )?);
            }
        }
        Ok(set)
    }
}

/// Invariants of «Продаж валюти» on its structure read as a draft (the pipeline runs them on
/// posting along with the generic checks): the accounts of the exchange, the rate of the date, the
/// amount, the bank's rate and the commission. The entered amounts are read by the same code that
/// the calculations and posting use ([`Entered`]).
impl DocInvariants for model::CurrencySale {
    type Reading = DocDraft<model::CurrencySale>;

    fn check_reads(
        draft: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let doc = &draft.doc;
        let e = Entered::of(ctx, doc)?;
        let h = CurrencySaleHeader::F;
        let source = load_account(
            ctx,
            doc,
            e.currency_account,
            h.currency_account.name(),
            errors,
        )?;
        let target = load_account(ctx, doc, e.bank_account, h.bank_account.name(), errors)?;
        if let Some(s) = &source {
            if !s.is_foreign() {
                errors.push(FieldError::new(
                    h.currency_account.name(),
                    format!("Рахунок «{}» гривневий; оберіть валютний рахунок", s.name),
                ));
            } else {
                check_rate(ctx, &e, Exchange::Sale, &s.currency, errors)?;
            }
        }
        e.check_dates(
            &DateWords {
                credited: "гривню",
                debited_of: "валюти",
            },
            errors,
        );
        if let Some(t) = &target
            && (t.is_foreign() || t.is_vat_account())
        {
            errors.push(FieldError::new(
                h.bank_account.name(),
                format!("Рахунок «{}» не є поточним гривневим рахунком", t.name),
            ));
        }
        if !e.currency_amount().is_positive() {
            errors.push(FieldError::new(
                h.currency_amount.name(),
                "Сума валюти має бути більшою за нуль",
            ));
        }
        if !e.rate.is_positive() {
            errors.push(FieldError::new(
                h.commercial_rate.name(),
                "Курс продажу має бути більшим за нуль",
            ));
        }
        let commission = e.commission;
        if commission.is_negative() {
            errors.push(FieldError::new(
                h.commission.name(),
                "Комісія не може бути від'ємною",
            ));
        } else {
            let uah = e.uah;
            if uah.is_positive() && commission > uah {
                errors.push(FieldError::new(
                    h.commission.name(),
                    format!("Комісія {commission} перевищує суму зарахування {uah}"),
                ));
            }
        }
        Ok(())
    }
}
