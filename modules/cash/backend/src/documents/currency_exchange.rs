//! What «Купівля валюти» (`cash.currency_purchase`) and «Продаж валюти» (`cash.currency_sale`) share: the
//! figures of an exchange at the commercial rate of the bank against the НБУ rate on the
//! date the exchange is completed, and the hryvnia and currency accounts of the exchange.
//!
//! The bank may debit one account and credit the other on different days: every
//! event is booked on the date of the document of the bank (Закон № 996-XIV ст. 9 ч. 1, 5), what
//! left the first account waits on 333 / 334 ([`Settlement`]), and the commission is an expense
//! of the day the bank withheld it ([`Entered::commission_day`]).

use engine::cash::{BankAccountData, BankAccountKind};
use engine::cash::{Holder, HolderKind};
use engine::kinds::BankAccount;
use engine::prelude::*;
use engine::typed::{Currencies, CurrencyOf, FieldSet, Kind, Ref};
use kernel::{CurAmount, Exact, FxRate, Rounding};

use super::currency_purchase::model::CurrencyPurchaseHeader;
use super::currency_sale::model::CurrencySaleHeader;

/// Sets a side of an entry from a chart account with its analytics (`engine::acc`): the account
/// code and the subconto in the order of the chart come from the account constant and typed
/// references, not from a code and the names of subconto kinds.
pub(crate) trait ChartSides: Sized {
    /// The debit side.
    fn dr_side(self, side: &engine::acc::Side) -> Self;
    /// The credit side.
    fn cr_side(self, side: &engine::acc::Side) -> Self;
}

impl ChartSides for GlEntry {
    fn dr_side(mut self, side: &engine::acc::Side) -> Self {
        self.dr = side.account().clone();
        self.dr_sub = side.subs().clone();
        self
    }
    fn cr_side(mut self, side: &engine::acc::Side) -> Self {
        self.cr = side.account().clone();
        self.cr_sub = side.subs().clone();
        self
    }
}

/// When the second side of an exchange is booked: the currency of a purchase, the hryvnias of a
/// sale. The first side is always booked on the date of the document — the day of the debit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settlement {
    /// The bank debited and credited on one day.
    SameDay,
    /// The bank credited on a later day: between the two the money is on 333 (hryvnias, no
    /// exchange difference) or 334 (a monetary item in the currency, НП(С)БО 21 п. 4, 8).
    On(Date),
    /// The bank has not credited yet: only the debit is booked.
    InTransit,
}

impl Settlement {
    /// The settlement of a document of `date` with its two fields: the date of the credit entered
    /// and the mark «ще не зараховано».
    ///
    /// ```
    /// use kernel::Date;
    /// use mod_cash::documents::currency_exchange::Settlement;
    /// let d = |day| Date::from_ymd_opt(2026, 3, day).unwrap();
    /// assert_eq!(Settlement::of(d(10), Some(d(11)), false), Settlement::On(d(11)));
    /// assert_eq!(Settlement::of(d(10), Some(d(10)), false), Settlement::SameDay);
    /// assert_eq!(Settlement::of(d(10), None, false), Settlement::SameDay);
    /// assert_eq!(Settlement::of(d(10), None, true), Settlement::InTransit);
    /// ```
    pub fn of(date: Date, settled: Option<Date>, in_transit: bool) -> Settlement {
        match settled {
            _ if in_transit => Settlement::InTransit,
            Some(d) if d != date => Settlement::On(d),
            _ => Settlement::SameDay,
        }
    }

    /// The day the exchange is completed (`None`: it is not yet): the rate of the НБУ of this day
    /// values the currency of a purchase and gives the result of the exchange.
    pub fn completed_on(self, date: Date) -> Option<Date> {
        match self {
            Settlement::SameDay => Some(date),
            Settlement::On(d) => Some(d),
            Settlement::InTransit => None,
        }
    }
}

/// The moment of what an exchange of `doc` books on `day`: the moment of the document on its own
/// date, the same sequence on a later day.
pub(crate) fn day_moment(doc: &Document, day: Date) -> kernel::Moment {
    kernel::Moment::new(day, doc.seq)
}

/// Calculated amounts and rates of an exchange.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PurchaseFigures {
    /// In the currency of the currency account.
    pub currency_amount: CurAmount,
    /// The bank's commercial rate, as entered in the document; `None` if it is not positive, which
    /// validation rejects.
    pub commercial_rate: Option<FxRate>,
    pub uah_amount: Amount,
    /// The НБУ rate of the currency on the day the exchange is completed (of the document while
    /// it is not: the currency of a sale leaves the account at it).
    pub nbu_rate: FxRate,
    pub nbu_amount: Amount,
    /// `uah_amount − nbu_amount`. For a purchase, positive means a loss (Дт 949 / 942) and negative
    /// a gain (Кт 711); for a sale it is the other way round ([`ExchangeResult`]).
    pub difference: Amount,
    pub commission: Amount,
}

/// The direction of an exchange: the bank sells the currency to the organization or buys it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exchange {
    /// «Купівля валюти»: hryvnias paid at the commercial rate, the currency received.
    Purchase,
    /// «Продаж валюти»: the currency is given up at its book value and hryvnias are received.
    Sale,
}

/// The result of a purchase or a sale of currency — one rule for both: only the difference between
/// the price of the bank and the book value of the currency is income or an expense. The book value
/// itself is neither: НП(С)БО 15 «Дохід» п. 6.8 («Не визнаються доходами … Сума балансової вартості
/// валюти»), НП(С)БО 16 «Витрати» п. 9.6 («Балансова вартість валюти»); Інструкція № 291,
/// субрахунки 711 і 942 — «додатна (від'ємна) різниця між ціною купівлі-продажу іноземної валюти та
/// її балансовою вартістю». The book value is the currency at the НБУ rate of the date of the
/// operation (НП(С)БО 15 п. 4) — of the day the exchange is completed when the bank debits and
/// credits on different days ([`Settlement`]).
///
/// The result closes the transit account of the exchange (333 / 334): a gain Дт 333(4) Кт 711, a
/// loss Дт 942 Кт 333(4) — never both, and never a whole amount of the exchange on 711 or 942.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExchangeResult {
    /// Income: Кт 711.
    Gain(Amount),
    /// An expense: Дт 942 (for a purchase, the account set by the accounting policy, 942 or 949).
    Loss(Amount),
    /// The price equals the book value: no entry.
    Even,
}

impl ExchangeResult {
    /// The result of `exchange` at the bank's hryvnia `price` against the `book` value of the
    /// currency: a purchase gains when it pays less than the book value of what it receives, a sale
    /// when it receives more than the book value of what it gives.
    ///
    /// ```
    /// use kernel::Amount;
    /// use mod_cash::documents::currency_exchange::{Exchange, ExchangeResult};
    /// let a = |s: &str| s.parse::<Amount>().unwrap();
    /// // 5 000 USD sold at 41,80 (209 000,00), book value at the НБУ 41,75 — 208 750,00
    /// assert_eq!(ExchangeResult::of(Exchange::Sale, a("209000"), a("208750")), ExchangeResult::Gain(a("250")));
    /// // the same currency bought at 41,80: the 250,00 above the book value are an expense
    /// assert_eq!(ExchangeResult::of(Exchange::Purchase, a("209000"), a("208750")), ExchangeResult::Loss(a("250")));
    /// assert_eq!(ExchangeResult::of(Exchange::Sale, a("100"), a("100")), ExchangeResult::Even);
    /// ```
    pub fn of(exchange: Exchange, price: Amount, book: Amount) -> ExchangeResult {
        let gain = match exchange {
            Exchange::Purchase => book - price,
            Exchange::Sale => price - book,
        };
        if gain.is_positive() {
            ExchangeResult::Gain(gain)
        } else if gain.is_negative() {
            ExchangeResult::Loss(-gain)
        } else {
            ExchangeResult::Even
        }
    }

    /// The result of the calculated amounts of an exchange: the bank's hryvnias against the
    /// currency at the НБУ rate.
    pub fn of_figures(exchange: Exchange, f: &PurchaseFigures) -> ExchangeResult {
        ExchangeResult::of(exchange, f.uah_amount, f.nbu_amount)
    }

    /// The entry for the result that closes the `transit` account of the exchange: a gain on the
    /// `gain` side (711 with its income item), a loss on the `loss` side (942 or the account of the
    /// policy, with its expense item); `None` if there is no difference. The texts become the
    /// content of the entry. `currency` is the currency that the transit account carries (334 of a
    /// sale keeps the currency amount): the result is hryvnias only, booked in that currency with a
    /// zero currency amount, so the transit closes in its currency row and the month-end
    /// revaluation finds nothing on it.
    pub(crate) fn entry(
        self,
        transit: &engine::acc::Side,
        currency: Option<kernel::Currency>,
        gain: (engine::acc::Side, &str),
        loss: (engine::acc::Side, &str),
    ) -> Option<GlEntry> {
        let zero = currency.map(CurAmount::zero);
        match self {
            ExchangeResult::Gain(amount) => {
                let mut e = engine::acc::entry(transit.clone(), gain.0, amount).content(gain.1);
                if let Some(z) = zero {
                    e = e.dr_cur(z);
                }
                Some(e)
            }
            ExchangeResult::Loss(amount) => {
                let mut e = engine::acc::entry(loss.0, transit.clone(), amount).content(loss.1);
                if let Some(z) = zero {
                    e = e.cr_cur(z);
                }
                Some(e)
            }
            ExchangeResult::Even => None,
        }
    }
}

/// The amounts of an exchange as entered, read by the structure of its type (a purchase or a
/// sale): the currency amount in the currency of the currency account.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Entered {
    pub bank_account: Option<Ref<BankAccount>>,
    pub currency_account: Option<Ref<BankAccount>>,
    /// The currency amount as entered; if blank, zero in the currency of the account.
    pub cur: CurAmount,
    /// The commercial rate as entered; zero if blank.
    pub rate: Rate,
    /// The hryvnia amount as entered; zero if blank.
    pub uah: Amount,
    pub commission: Amount,
    /// The date of the document — the day the bank debited the first account.
    pub date: Date,
    /// The date of the credit entered.
    pub settlement_date: Option<Date>,
    /// The mark «ще не зараховано».
    pub in_transit: bool,
    /// The day the bank withheld the commission.
    pub commission_charge_date: Option<Date>,
}

/// The two dates of the bank and the mark of the transit of a header (both types).
type BankDates = (Option<Date>, bool, Option<Date>);

/// The labels of the errors of the dates of an exchange ([`Entered::check_dates`]).
pub(crate) struct DateWords {
    /// What the bank credits: «валюту» of a purchase, «гривню» of a sale.
    pub credited: &'static str,
    /// What the bank debits: «гривні» / «валюти» (the genitive).
    pub debited_of: &'static str,
}

impl Entered {
    /// The amounts of the exchange document `doc` (a purchase or a sale).
    pub(crate) fn of(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Entered> {
        let currencies = Currencies::of(ctx);
        let (bank_account, currency_account, cur, rate, uah, commission, dates): (
            _,
            _,
            _,
            _,
            _,
            _,
            BankDates,
        ) = if doc.doc_type == super::currency_sale::model::CurrencySale::CODE {
            let h = CurrencySaleHeader::read_draft_in(&doc.header, &currencies).strict()?;
            (
                h.bank_account,
                h.currency_account,
                h.currency_amount,
                h.commercial_rate,
                h.uah_amount,
                h.commission,
                (
                    h.settlement_date,
                    // saturate: a blank mark is not set
                    h.in_transit.unwrap_or(false),
                    h.commission_charge_date,
                ),
            )
        } else {
            let h = CurrencyPurchaseHeader::read_draft_in(&doc.header, &currencies).strict()?;
            (
                h.bank_account,
                h.currency_account,
                h.currency_amount,
                h.commercial_rate,
                h.uah_amount,
                h.commission,
                (
                    h.settlement_date,
                    // saturate: a blank mark is not set
                    h.in_transit.unwrap_or(false),
                    h.commission_charge_date,
                ),
            )
        };
        // A blank amount takes the currency of the currency account (the same field in both types).
        let currency = match cur {
            Some(c) => c.currency(),
            None => currencies.currency(
                &doc.header,
                CurrencySaleHeader::F.currency_account.currency_source(),
            )?,
        };
        Ok(Entered {
            bank_account,
            currency_account,
            // saturate: a blank field of a draft is zero here; the check reports the blank field
            // itself
            cur: cur.unwrap_or(CurAmount::zero(currency)),
            // saturate: a blank field of a draft is zero here; the check reports the blank field
            // itself
            rate: rate.unwrap_or(Rate::ZERO),
            // saturate: a blank field of a draft is zero here; the check reports the blank field
            // itself
            uah: uah.unwrap_or(Amount::ZERO),
            // saturate: a blank bank commission means no commission
            commission: commission.unwrap_or(Amount::ZERO),
            date: doc.date,
            settlement_date: dates.0,
            in_transit: dates.1,
            commission_charge_date: dates.2,
        })
    }

    /// When the bank credits the second side.
    pub(crate) fn settlement(&self) -> Settlement {
        Settlement::of(self.date, self.settlement_date, self.in_transit)
    }

    /// The day the commission is an expense of: the day of the debit (an exchange of one day, or
    /// the date of the commission is that of the debit) or the later day the bank withheld it out
    /// of the money in transit. The commission of an exchange not completed whose date is not
    /// known is in transit with the rest: the day of an expense is a fact of the document of the
    /// bank, the sum debited does not prove it (НП(С)БО 16 п. 5, 7).
    pub(crate) fn commission_day(&self) -> CommissionDay {
        match (self.settlement(), self.commission_charge_date) {
            (Settlement::SameDay, _) => CommissionDay::Debit,
            (_, Some(d)) if d == self.date => CommissionDay::Debit,
            (_, Some(d)) => CommissionDay::Transit(d),
            (_, None) => CommissionDay::Unknown,
        }
    }

    /// The errors of the dates of the bank: the credit is not before the debit, the mark and the
    /// date exclude each other, and the date of the commission of an exchange of two days is
    /// entered, between the two.
    pub(crate) fn check_dates(&self, words: &DateWords, errors: &mut Vec<FieldError>) {
        // The same fields of the two types.
        let h = CurrencyPurchaseHeader::F;
        if self.in_transit && self.settlement_date.is_some() {
            errors.push(FieldError::new(
                h.settlement_date.name(),
                "Приберіть позначку «Кошти ще не зараховано» або дату зарахування",
            ));
        }
        if let Some(d) = self.settlement_date
            && d < self.date
        {
            errors.push(FieldError::new(
                h.settlement_date.name(),
                format!(
                    "Банк не може зарахувати {} {} — раніше за списання {} {}",
                    words.credited,
                    kernel::format_date_ua(d),
                    words.debited_of,
                    kernel::format_date_ua(self.date)
                ),
            ));
        }
        let settlement = self.settlement();
        match self.commission_charge_date {
            Some(d) if settlement == Settlement::SameDay && d != self.date => {
                errors.push(FieldError::new(
                    h.commission_charge_date.name(),
                    "Списання й зарахування — одного дня: комісію, утриману іншого дня, проведіть «Списанням з банківського рахунку» її датою",
                ));
            }
            Some(d) if d < self.date => errors.push(FieldError::new(
                h.commission_charge_date.name(),
                format!(
                    "Комісію утримано не раніше за списання {} {}",
                    words.debited_of,
                    kernel::format_date_ua(self.date)
                ),
            )),
            Some(d) if settlement.completed_on(self.date).is_some_and(|c| d > c) => {
                errors.push(FieldError::new(
                    h.commission_charge_date.name(),
                    "Комісію, утриману після зарахування, проведіть «Списанням з банківського рахунку» її датою",
                ));
            }
            None if self.commission.is_positive() && matches!(settlement, Settlement::On(_)) => {
                errors.push(FieldError::new(
                    h.commission_charge_date.name(),
                    "Вкажіть дату утримання комісії за документом банку: загальна сума списання її не доводить (НП(С)БО 16 п. 5, 7)",
                ));
            }
            _ => {}
        }
    }

    /// The bank's commercial rate for the currency of the amount; `None` if it is not positive.
    fn commercial(&self) -> Option<FxRate> {
        // saturate: a rate that is not positive counts as no commercial rate (see the doc comment
        // above)
        FxRate::entered(self.cur.currency(), self.rate).ok()
    }

    /// The currency amount that the hryvnia amount corresponds to at the commercial rate, to the
    /// cent.
    fn of_uah(&self) -> Option<CurAmount> {
        if !self.uah.is_positive() || !self.rate.is_positive() {
            return None;
        }
        Some(match self.commercial() {
            Some(r) => r.to_currency(self.uah),
            // The currency account is in hryvnias (validation rejects it): calculates from the
            // entered rate anyway, so that the other form checks still report.
            None => CurAmount::new(
                Exact::from(self.uah)
                    .checked_div(Exact::from(self.rate))?
                    .round(Rounding::Kopeck),
                self.cur.currency(),
            ),
        })
    }

    /// Currency amount: entered, or derived from the hryvnia amount and the commercial rate.
    pub(crate) fn currency_amount(&self) -> CurAmount {
        if self.cur.is_positive() {
            return self.cur;
        }
        // saturate: with no commercial rate to derive it from, the currency amount stays as entered
        self.of_uah().unwrap_or(self.cur)
    }

    /// The hryvnia amount of the exchange for the currency amount `cur` at the header's commercial
    /// rate. It is the entered hryvnia amount while `cur` is what that amount gives at the rate, to
    /// the cent (either the currency was derived from it, [`Entered::currency_amount`], or both
    /// were entered from the bank's notice); otherwise it is `cur × rate`. The hryvnias that the
    /// bank debited (credited), the line of the statement, stay as entered: 41 000,00 at 41,30
    /// gives 992,74 USD, but 992,74 × 41,30 = 41 000,16 is not what left the account. The rounding
    /// cents go to the difference with the НБУ rate (Дт 942 / Кт 711). A rate that is not positive
    /// gives zero (validation rejects it).
    pub(crate) fn uah_amount(&self, cur: CurAmount) -> Result<Amount> {
        if !self.rate.is_positive() {
            return Ok(Amount::ZERO);
        }
        if self.of_uah() == Some(cur) {
            return Ok(self.uah);
        }
        Ok(match self.commercial() {
            Some(rate) => FxRate::convert(rate, cur)?,
            // The currency account in hryvnias (the validation refuses it): `cur × rate`.
            None => (Exact::from(cur.amount()) * Exact::from(self.rate)).round(Rounding::Kopeck),
        })
    }
}

/// What day the commission of an exchange is an expense of ([`Entered::commission_day`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CommissionDay {
    /// The day of the debit, from the hryvnia account: Дт 92 Кт 311.
    Debit,
    /// A later day, out of the money in transit: Дт 92 Кт 333 / 334.
    Transit(Date),
    /// Not known yet: no expense, the sum is in transit.
    Unknown,
}

impl CommissionDay {
    /// Whether the commission left the account together with the exchange, in transit.
    pub(crate) fn in_transit(self) -> bool {
        self != CommissionDay::Debit
    }
}

/// The calculated amounts of an exchange; `None` if the target currency or its НБУ rate is unknown.
pub fn figures(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<PurchaseFigures>> {
    let e = Entered::of(ctx, doc)?;
    let Some(account) = e.currency_account else {
        return Ok(None);
    };
    let Some(target) = engine::unless_refused(Holder::load(
        ctx,
        HolderKind::Bank,
        &doc.org,
        engine::cash::HolderRef::new(account.id()),
    ))?
    else {
        return Ok(None);
    };
    if !target.is_foreign() {
        return Ok(None);
    }
    // saturate: an exchange not completed is valued at the rate of the debit (a sale leaves the account at it)
    let day = e.settlement().completed_on(doc.date).unwrap_or(doc.date);
    let Some(nbu) = ctx.rate_opt(&target.currency, day)? else {
        return Ok(None);
    };
    let currency_amount = e.currency_amount();
    let nbu_rate = FxRate::entered(currency_amount.currency(), nbu)
        .map_err(|err| Error::validation(err.to_string()))?;
    let commercial_rate = e.commercial();
    let uah_amount = e.uah_amount(currency_amount)?;
    let nbu_amount = FxRate::convert(nbu_rate, currency_amount)?;
    Ok(Some(PurchaseFigures {
        currency_amount,
        commercial_rate,
        uah_amount,
        nbu_rate,
        nbu_amount,
        difference: uah_amount - nbu_amount,
        commission: e.commission,
    }))
}

/// The choice links of the hryvnia current account of a currency exchange: not a currency
/// account and not the VAT account (texts of `validate`); filled in when it is the only one.
pub(crate) fn uah_account_choices(f: FieldMeta) -> FieldMeta {
    f.choice(
        ChoiceParam::values("$currencyCode", &[kernel::Currency::UAH.as_str()])
            .message("Рахунок «{value}» не є поточним гривневим рахунком"),
    )
    .choice(
        ChoiceParam::values(
            BankAccountData::F.kind.name(),
            &[BankAccountKind::Vat.code()],
        )
        .negate()
        .message("Рахунок «{value}» не є поточним гривневим рахунком"),
    )
    .auto_fill()
}

/// The choice link of the currency account of a currency exchange (text of `validate`); filled
/// in when it is the only one.
pub(crate) fn currency_account_choices(f: FieldMeta) -> FieldMeta {
    f.choice(
        ChoiceParam::values("$currencyCode", &[kernel::Currency::UAH.as_str()])
            .negate()
            .message("Рахунок «{value}» гривневий; оберіть валютний рахунок"),
    )
    .auto_fill()
}
