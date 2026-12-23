//! «Продаж валюти» (`cash.currency_sale`).
//!
//! The currency leaves the currency account at its book value (the НБУ rate on the document date),
//! and the bank credits hryvnias at its commercial rate. Only the difference between the two is
//! income or an expense (the same rule as for the purchase, [`ExchangeResult`]): under НП(С)БО 15
//! п. 6.8 and НП(С)БО 16 п. 9.6 the book value of currency is neither income nor an expense, and
//! Інструкція № 291, субрахунки 711 і 942, speaks of «додатна (від'ємна) різниця між ціною
//! купівлі-продажу іноземної валюти та її балансовою вартістю»:
//! * Дт 334 Кт 312: currency transferred for sale (currency amount × НБУ rate, the book value);
//! * Дт 311 Кт 334: hryvnias credited by the bank (currency amount × commercial rate);
//! * the result closes 334: a gain Дт 334 Кт 711, a loss Дт 942 Кт 334, never both;
//! * bank commission: Дт 92 Кт 311 (НП(С)БО 16 п. 18: «витрати, пов'язані з купівлею-продажем
//!   валюти» are administrative).
//!
//! Before it leaves, the sold currency is brought from its book value (its share of the account's
//! hryvnia balance) to the НБУ rate of the sale date. This is the exchange difference of a monetary
//! item on the date of the operation, Дт 312 Кт 714 / Дт 945 Кт 312 (НП(С)БО 21 п. 8), written by
//! the calculator `fx_money` (`engine::fx::money`) in the final chronology of the account. The
//! month-end revaluation `fx_revaluation` then revalues only the change of the rate after the sale.

pub mod model;

use engine::prelude::*;
use print::format;

use engine::acc;
use engine::cash::{Holder, HolderKind, MoneyNature};
use engine::core_catalogs::IncomeItem;
use engine::kinds::{CashFlowItem, ExpenseItem};
use engine::typed::{DocDraft, DocInvariants, FieldSet, Kind, Ref, TypedRow};
use kernel::Valued;

use crate::documents::common::{check_available, seeded_ref};
use crate::documents::currency_exchange::{ChartSides, Entered, Exchange, ExchangeResult, figures};
use crate::documents::currency_purchase::{current_accounts, load_account, write_figures};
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
        let f = figures(ctx, doc)?.ok_or_else(|| {
            Error::business(format!(
                "Курс НБУ {} на {} не встановлено",
                source.currency,
                kernel::format_date_ua(doc.date)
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
        // The currency sold at its value at the НБУ rate of the date.
        let sold = Valued::new(cur, f.nbu_amount)
            .ok_or_else(|| Error::internal("the currency of a sale is the hryvnia".to_string()))?;
        // НП(С)БО 21 п. 8: the sold part of the balance is brought to the НБУ rate of the date by
        // the calculator `fx_money`
        let mut set = MovementSet::new();
        let cfi = seeded_ref::<CashFlowItem>(ctx, "currency_exchange")?;
        // saturate: a blank cash-flow item stays blank in the entry
        let cfi_s = cfi.map(|c| c.to_string()).unwrap_or_default();
        // 334 carries the cash-flow item.
        let transit = acc::CASH_IN_TRANSIT_FOREIGN.with(cfi);
        let income = item_or_seeded(ctx, h.income_item, "currency_sale")?;
        let cost = item_or_seeded(ctx, h.expense_item, COST_ITEM)?;
        let code = cur.currency();
        set.entry(
            GlEntry::credit_only(&source.gl, f.nbu_amount)
                .dr_side(&transit)
                .cr_subs([source.id.to_string(), cfi_s.clone()])
                .dr_cur(cur)
                .cr_cur(cur)
                .content(format!(
                    "Перераховано на продаж {} {code} за курсом НБУ {}",
                    format::amount(cur.amount()),
                    format::rate(f.nbu_rate.rate())
                )),
        );
        set.entry(
            GlEntry::debit_only(&target.gl, f.uah_amount)
                .dr_subs([target.id.to_string(), cfi_s])
                .cr_side(&transit)
                // The currency leaves 334 with the hryvnias that the bank paid for it.
                .cr_cur(cur)
                .content(format!(
                    "Зараховано від продажу {} {code} за курсом {}",
                    format::amount(cur.amount()),
                    format::rate(commercial.rate())
                )),
        );
        // The result of the sale is only the difference with the book value.
        if let Some(e) = ExchangeResult::of_figures(Exchange::Sale, &f).entry(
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
            set.entry(e);
        }
        // A sale of currency is an exchange, no income (ПКУ п. 292.11).
        set.regs
            .extend(source.valued_movement(-1, sold, MoneyNature::Exchange)?);
        set.regs.extend(target.valued_movement(
            1,
            Valued::in_uah(f.uah_amount),
            MoneyNature::Exchange,
        )?);
        if f.commission.is_positive() {
            let item = item_or_seeded(ctx, h.fee_expense_item, "bank_fees")?;
            let fee_cfi = seeded_ref::<CashFlowItem>(ctx, "bank_fees")?;
            set.entry(
                GlEntry::credit_only(&target.gl, f.commission)
                    .dr_side(&acc::ADMINISTRATIVE_EXPENSES.with(item))
                    .cr_subs([
                        target.id.to_string(),
                        // saturate: a blank cash-flow item stays blank in the entry
                        fee_cfi.map(|c| c.to_string()).unwrap_or_default(),
                    ])
                    .content("Комісія банку за продаж валюти"),
            );
            set.regs.extend(target.valued_movement(
                -1,
                Valued::in_uah(f.commission),
                MoneyNature::BankFee,
            )?);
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
            } else if ctx.rate_opt(&s.currency, doc.date)?.is_none() {
                errors.push(FieldError::new(
                    "date",
                    format!(
                        "Курс НБУ {} на {} не встановлено; задайте курс у розділі «Курси валют»",
                        s.currency,
                        kernel::format_date_ua(doc.date)
                    ),
                ));
            }
        }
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
