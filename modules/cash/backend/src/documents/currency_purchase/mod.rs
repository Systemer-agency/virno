//! «Купівля валюти» (`cash.currency_purchase`).
//!
//! The bank debits hryvnias at its commercial rate and credits the currency account; the currency
//! is recorded at the official (НБУ) rate:
//! * Дт 333 Кт 311: hryvnias transferred for the purchase (currency amount × commercial rate);
//! * Дт 312 Кт 333: currency credited at the НБУ rate on the document date;
//! * the difference when commercial > НБУ: Дт 942 Кт 333 (loss: Інструкція № 291, субрахунок 942
//!   «зокрема від'ємна різниця між ціною купівлі-продажу іноземної валюти та її балансовою
//!   вартістю»; a stored 949 of `cash.currencyPurchaseLossAccount` reads as 942); when commercial <
//!   НБУ: Дт 333 Кт 711 (gain), so that 333 is closed;
//! * bank commission: Дт 92 Кт 311.
//!
//! The difference between the purchase rate and the НБУ rate is not an exchange difference under
//! П(С)БО 21 (that one comes from recalculating the same monetary item at different rates):
//! Інструкція до Плану рахунків (наказ Мінфіну № 291) keeps «Дохід від купівлі-продажу іноземної
//! валюти» on 711, and 714 is reserved for operating exchange differences. The entries on 333 carry
//! the cash-flow item `currency_exchange`: the parts that move between money accounts are internal
//! movements in the cash flow statement, while the difference is a real flow (3095 / 3190).

pub mod model;

pub mod print {
    pub mod currency_application;
}

use ::print::format;
use engine::cash::{BankAccountData, BankAccountKind};
use engine::prelude::*;

use engine::acc;
use engine::cash::{Holder, HolderKind, MoneyNature};
use engine::kinds::{BankAccount, CashFlowItem, ExpenseItem};
use engine::typed::{DocDraft, DocInvariants, FieldSet, Kind, Ref, TypedRow};
use kernel::Valued;

use crate::documents::common::{check_available, clear_statement_line_fields, seeded, seeded_ref};
use crate::documents::currency_exchange::{ChartSides, Entered, Exchange, ExchangeResult, figures};
use crate::model::policy::CashPolicy;
use model::CurrencyPurchaseHeader;

/// Купівля валюти.
pub struct CurrencyPurchase;

/// The first current account in hryvnias and the first one in a foreign currency (`None` if there
/// is none).
pub(crate) type CurrentAccounts = (Option<Ref<BankAccount>>, Option<Ref<BankAccount>>);

/// The organization's current bank accounts for a new exchange: the first in hryvnias and the first
/// in a foreign currency.
///
/// The organization's bank accounts are read as a bounded page (the whole catalog of the
/// organization or an error) and sorted by name.
pub(crate) fn current_accounts(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
) -> Result<CurrentAccounts> {
    let mut uah_account = None;
    let mut cur_account = None;
    let mut items = ctx.catalog_items_page(BankAccount::CODE, Some(org))?;
    items.sort_by_cached_key(|a| (engine::catalog::uk_sort_key(&a.name), a.id));
    for item in items {
        if item.data.read(BankAccountData::F.kind)? != Some(BankAccountKind::Current) {
            continue;
        }
        let h = Holder::from_item(ctx, HolderKind::Bank, &item)?;
        if h.is_foreign() {
            cur_account.get_or_insert(Ref::new(h.id));
        } else {
            uah_account.get_or_insert(Ref::new(h.id));
        }
    }
    Ok((uah_account, cur_account))
}

/// The bank account of the field `field` of an exchange, with the errors of its organization and
/// of its activity on the date in `errors`.
pub(crate) fn load_account(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    account: Option<Ref<BankAccount>>,
    field: &str,
    errors: &mut Vec<FieldError>,
) -> Result<Option<Holder>> {
    let Some(account) = account else {
        return Ok(None);
    };
    match Holder::load(
        ctx,
        HolderKind::Bank,
        &doc.org,
        engine::cash::HolderRef::new(account.id()),
    ) {
        Ok(h) => {
            if let Some(msg) = h.inactive_on(doc.date) {
                errors.push(FieldError::new(field, msg));
            }
            Ok(Some(h))
        }
        Err(Error::Validation { messages }) => {
            errors.extend(
                messages
                    .into_iter()
                    .map(|m| FieldError::new(field, m.message)),
            );
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

/// Writes the calculated amounts of an exchange to its header and totals (both types). `total` is
/// what leaves the hryvnia account of a purchase or arrives on that of a sale; `with_commission`
/// adds the commission to it.
pub(crate) fn write_figures(
    ctx: &dyn engine::BoundedReads,
    doc: &mut Document,
    with_commission: bool,
) -> Result<()> {
    let e = Entered::of(ctx, doc)?;
    let cur = e.currency_amount();
    // Both types use the same keys (`currency_sale::model::CurrencySaleHeader`).
    let h = CurrencyPurchaseHeader::F;
    if cur.is_positive() {
        doc.header.write_cur(h.currency_amount, cur);
    }
    if cur.is_positive() && e.rate.is_positive() {
        doc.header.write(h.uah_amount, e.uah_amount(cur)?);
    }
    doc.totals = Row::new();
    match figures(ctx, doc)? {
        Some(f) => {
            doc.header.write(h.nbu_rate, f.nbu_rate.rate());
            doc.header.write(h.nbu_amount, f.nbu_amount);
            doc.header.write(h.difference, f.difference);
            let t = ExchangeTotals::F;
            doc.totals
                .write(t.currency_amount, f.currency_amount.amount());
            doc.totals.write(t.nbu_amount, f.nbu_amount);
            doc.totals.write(t.difference, f.difference);
            let commission = if with_commission {
                f.commission
            } else {
                Amount::ZERO
            };
            doc.totals.write(t.total, f.uah_amount + commission);
        }
        None => {
            doc.header.unset(h.nbu_rate);
            doc.header.unset(h.nbu_amount);
            doc.header.unset(h.difference);
            let e = Entered::of(ctx, doc)?;
            let commission = if with_commission {
                e.commission
            } else {
                Amount::ZERO
            };
            doc.totals
                .write(ExchangeTotals::F.total, e.uah + commission);
        }
    }
    Ok(())
}

/// The totals of an exchange (both types).
#[derive(engine::typed::DocTotals, Debug, Clone, PartialEq)]
pub(crate) struct ExchangeTotals {
    /// In the currency of the currency account.
    #[field(no_meta)]
    pub currency_amount: Option<Amount>,
    #[field(no_meta)]
    pub nbu_amount: Option<Amount>,
    #[field(no_meta)]
    pub difference: Option<Amount>,
    /// In hryvnias.
    #[field(no_meta, default)]
    pub total: Amount,
}

impl DocumentType for CurrencyPurchase {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of("cash.currency_purchase", "Купівля валюти", "Купівля валюти")
            .total_labels(&[
                ("currencyAmount", "Сума у валюті"),
                ("nbuAmount", "За курсом НБУ"),
                ("difference", "Курсова різниця"),
                ("total", "Сума, грн"),
            ])
            .moves(&["cash"])
            .capability(Cap::CurrencyExchange)
            .number_prefix("КВ-")
            .printable()
            .header_of::<CurrencyPurchaseHeader>()
    }

    fn new_draft(
        &self,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        _based_on: Option<&Document>,
    ) -> Result<()> {
        let (uah_account, cur_account) = current_accounts(ctx, &doc.org)?;
        let h = CurrencyPurchaseHeader::F;
        if let Some(a) = uah_account {
            doc.header.write(h.bank_account, a);
        }
        if let Some(a) = cur_account {
            doc.header.write(h.currency_account, a);
        }
        if let Some(i) = seeded_ref::<ExpenseItem>(ctx, "currency_purchase")? {
            doc.header.write(h.expense_item, i);
        }
        if let Some(i) = seeded_ref(ctx, "currency_sale")? {
            doc.header.write(h.income_item, i);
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
        clear_statement_line_fields(doc);
        Ok(())
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        write_figures(ctx, doc, true)
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let chart = ctx.chart()?;
        let h = CurrencyPurchaseHeader::read_in(&doc.header, &engine::typed::Currencies::of(ctx))?;
        let source = Holder::load(
            ctx,
            HolderKind::Bank,
            &doc.org,
            engine::cash::HolderRef::new(h.bank_account.id()),
        )?;
        let target = Holder::load(
            ctx,
            HolderKind::Bank,
            &doc.org,
            engine::cash::HolderRef::new(h.currency_account.id()),
        )?;
        let f = figures(ctx, doc)?.ok_or_else(|| {
            Error::business(format!(
                "Курс НБУ {} на {} не встановлено",
                target.currency,
                kernel::format_date_ua(doc.date)
            ))
        })?;
        let commercial = f.commercial_rate.ok_or_else(|| {
            Error::field(
                CurrencyPurchaseHeader::F.commercial_rate.name(),
                "Курс купівлі має бути більшим за нуль",
            )
        })?;
        check_available(ctx, &source, f.uah_amount + f.commission)?;
        let cfi = seeded_ref::<CashFlowItem>(ctx, "currency_exchange")?;
        // saturate: a blank cash-flow item stays blank in the entry
        let cfi_s = cfi.map(|c| c.to_string()).unwrap_or_default();
        let transit = acc::CASH_IN_TRANSIT_UAH.with(cfi);
        let policy = CashPolicy::for_org(ctx, &doc.org, doc.date)?;
        let cur = f.currency_amount;
        let mut set = MovementSet::new();
        set.entry(
            GlEntry::credit_only(&source.gl, f.uah_amount)
                .dr_side(&transit)
                .cr_subs([source.id.to_string(), cfi_s.clone()])
                .content(format!(
                    "Перераховано на купівлю {} {} за курсом {}",
                    format::amount(cur.amount()),
                    cur.currency(),
                    format::rate(commercial.rate())
                )),
        );
        set.entry(
            GlEntry::debit_only(&target.gl, f.nbu_amount)
                .dr_subs([target.id.to_string(), cfi_s.clone()])
                .cr_side(&transit)
                .dr_cur(cur)
                .content(format!(
                    "Зараховано {} {} за курсом НБУ {}",
                    format::amount(cur.amount()),
                    cur.currency(),
                    format::rate(f.nbu_rate.rate())
                )),
        );
        // The result of the purchase is only the difference with the book value (the same rule as
        // for the sale, `ExchangeResult`).
        let result = ExchangeResult::of_figures(Exchange::Purchase, &f);
        if result != ExchangeResult::Even {
            let loss_item = match h.expense_item {
                Some(i) => Some(i.id()),
                None => seeded(ctx, ExpenseItem::CODE, "currency_purchase")?,
            };
            let income_item = match h.income_item {
                Some(i) => Some(i),
                None => seeded_ref::<engine::core_catalogs::IncomeItem>(ctx, "currency_sale")?,
            };
            let loss = engine::typed::Account::parse(
                policy.currency_purchase_loss_account.code(),
                &chart,
            )?;
            let loss_subs: Vec<(&str, String)> = loss_item
                .map(|i| ("expense_item", i.to_string()))
                .into_iter()
                .collect();
            // 711 «Дохід від купівлі-продажу іноземної валюти» (Інструкція 291)
            if let Some(e) = result.entry(
                &transit,
                None,
                (
                    acc::CURRENCY_TRADING_INCOME.with(income_item),
                    "Різниця між курсом НБУ і курсом купівлі (дохід від купівлі валюти)",
                ),
                (
                    acc::Side::by_kind(&chart, &loss, &loss_subs),
                    "Різниця між курсом купівлі і курсом НБУ (витрати)",
                ),
            ) {
                set.entry(e);
            }
        }
        if f.commission.is_positive() {
            let item = match h.fee_expense_item {
                Some(i) => Some(i),
                None => seeded_ref::<ExpenseItem>(ctx, "bank_fees")?,
            };
            let fee_cfi = seeded_ref::<CashFlowItem>(ctx, "bank_fees")?;
            set.entry(
                GlEntry::credit_only(&source.gl, f.commission)
                    .dr_side(&acc::ADMINISTRATIVE_EXPENSES.with(item))
                    .cr_subs([
                        source.id.to_string(),
                        // saturate: a blank cash-flow item stays blank in the entry
                        fee_cfi.map(|c| c.to_string()).unwrap_or_default(),
                    ])
                    .content("Комісія банку за купівлю валюти"),
            );
            set.regs.extend(source.valued_movement(
                -1,
                Valued::in_uah(f.commission),
                MoneyNature::BankFee,
            )?);
        }
        // A purchase of currency is an exchange (ПКУ п. 292.11).
        set.regs.extend(source.valued_movement(
            -1,
            Valued::in_uah(f.uah_amount),
            MoneyNature::Exchange,
        )?);
        set.regs.extend(target.valued_movement(
            1,
            Valued::new(cur, f.nbu_amount).ok_or_else(|| {
                Error::internal("the currency of a purchase is the hryvnia".to_string())
            })?,
            MoneyNature::Exchange,
        )?);
        Ok(set)
    }
}

/// Invariants of «Купівля валюти» on its structure read as a draft (the pipeline runs them on
/// posting along with the generic checks): the accounts of the exchange, the rate of the date, the
/// amount, the bank's rate and the commission. The entered amounts are read by the same code that
/// the calculations and posting use ([`Entered`]).
impl DocInvariants for model::CurrencyPurchase {
    type Reading = DocDraft<model::CurrencyPurchase>;

    fn check_reads(
        draft: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let doc = &draft.doc;
        let e = Entered::of(ctx, doc)?;
        let h = CurrencyPurchaseHeader::F;
        let source = load_account(ctx, doc, e.bank_account, h.bank_account.name(), errors)?;
        let target = load_account(
            ctx,
            doc,
            e.currency_account,
            h.currency_account.name(),
            errors,
        )?;
        if let Some(s) = &source
            && (s.is_foreign() || s.is_vat_account())
        {
            errors.push(FieldError::new(
                h.bank_account.name(),
                format!("Рахунок «{}» не є поточним гривневим рахунком", s.name),
            ));
        }
        if let Some(t) = &target {
            if !t.is_foreign() {
                errors.push(FieldError::new(
                    h.currency_account.name(),
                    format!("Рахунок «{}» гривневий; оберіть валютний рахунок", t.name),
                ));
            } else if ctx.rate_opt(&t.currency, doc.date)?.is_none() {
                errors.push(FieldError::new(
                    "date",
                    format!(
                        "Курс НБУ {} на {} не встановлено; задайте курс у розділі «Курси валют»",
                        t.currency,
                        kernel::format_date_ua(doc.date)
                    ),
                ));
            }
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
                "Курс купівлі має бути більшим за нуль",
            ));
        }
        if e.commission.is_negative() {
            errors.push(FieldError::new(
                h.commission.name(),
                "Комісія не може бути від'ємною",
            ));
        }
        Ok(())
    }
}
