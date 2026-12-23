//! Arithmetic of the exchange difference on a currency debt settled by a payment, a refund or a
//! return: the settled part against its book value. One implementation serves the calculator that
//! books the difference (`crate::accounting::fx::debt`, source `fx_settlement`) and the forms that
//! show it before the posting (`totals.fxDifference` of a payment); a document never books it
//! itself.
//!
//! П(С)БО 21 «Вплив змін валютних курсів», п. 7–8: monetary items in a foreign currency are
//! recalculated on the date of the business operation within the period and on the balance sheet
//! date; the exchange difference is recognized in the period it arises. A debt that a payment
//! settles has no hryvnia balance left after the settlement, so the difference between its book
//! value and the hryvnia amount of the payment is booked on the date of the payment (not by the
//! month-end revaluation, which would leave a hryvnia «debt» at 0 USD on the settlement account
//! until the end of the month):
//!
//! * supplier (632): if more hryvnias were paid than the book value, a loss Дт 945 Кт 632; if
//!   fewer, a gain Дт 632 Кт 714;
//! * customer (362): if more was received, a gain Дт 362 Кт 714; if less, a loss Дт 945 Кт 362.
//!
//! 714 / 945 are the accounts of a contract of operating activity; under a contract of investing or
//! financing activity the difference goes to 744 / 974 (НП(С)БО 21 п. 8 абз. 3). The core has one
//! rule for this, [`crate::accounting::fx::activity`], the same as at the balance date.
//!
//! For a partial payment the book value of the settled part is the proportional share of the
//! hryvnia balance of the debt (`book × settled / debt` in currency). Advances (371, 681) are
//! non-monetary items (П(С)БО 21 п. 6) and are never recalculated: their refund leaves them at the
//! historical value.

use kernel::{Amount, CurAmount, Currency, Date, Id, MomentBound, Valued};

use super::Side;
use super::accounts::SideAccounts;
use super::queries::Position;
use super::service::Balance;
use crate::error::Result;
use crate::kinds::{Contract, Counterparty};
use crate::typed::Ref;

/// Returns the hryvnia difference of a settled part of a currency debt: the hryvnia amount of the
/// payment minus the book value of the settled part. `debt_uah` / `debt_cur` are the ledger balance
/// of the debt before the payment (positive: the counterparty owes us / we owe it), and `paid_uah`
/// / `paid_cur` are the part of the payment that settles the debt.
///
/// The debt and the payment must be in one currency, otherwise it is an error.
///
/// ```
/// use kernel::{Amount, CurAmount, Currency};
/// use engine::settlements::fx::settled_difference;
/// let a = |s: &str| s.parse::<Amount>().unwrap();
/// let usd = |s: &str| CurAmount::new(a(s), Currency::USD);
/// // 2 500 USD booked at 41.30 (103 250.00) paid at 41.40 (103 500.00)
/// assert_eq!(settled_difference(a("103250"), usd("2500"), a("103500"), usd("2500")).unwrap(), a("250"));
/// // half of it: book 51 625.00, paid 51 750.00
/// assert_eq!(settled_difference(a("103250"), usd("2500"), a("51750"), usd("1250")).unwrap(), a("125"));
/// ```
pub fn settled_difference(
    debt_uah: Amount,
    debt_cur: CurAmount,
    paid_uah: Amount,
    paid_cur: CurAmount,
) -> Result<Amount> {
    debt_cur.checked_cmp(paid_cur)?;
    if !debt_cur.is_positive() || !paid_cur.is_positive() || !debt_uah.is_positive() {
        return Ok(Amount::ZERO);
    }
    Ok(paid_uah - settled_book(debt_uah, debt_cur, paid_cur)?)
}

/// The exchange difference of a payment or a refund (the form of the document shows it before
/// the posting; the calculator `fx_settlement` books it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FxDifference {
    /// Settlement account of the debt (362, 632 or the trade policy override).
    pub account: String,
    pub currency: String,
    /// Positive is a gain (Кт 714), negative a loss (Дт 945).
    pub amount: Amount,
    /// How the settled part was valued, written into the content of the entry rather than left to
    /// the help: a partial settlement takes the average book value of the contract's debt.
    pub note: Option<String>,
}

impl FxDifference {
    pub fn is_gain(&self) -> bool {
        self.amount.is_positive()
    }
}

/// Returns the difference of a payment that settles `paid` (hryvnias and currency) of the debt of a
/// currency contract, by the ledger balance just before `at`.
#[expect(
    clippy::too_many_arguments,
    reason = "the separate inputs of one step; grouping them is a separate refactor"
)]
pub fn difference(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    date: Date,
    at: MomentBound,
    side: Side,
    counterparty: Ref<Counterparty>,
    contract: Ref<Contract>,
    paid_uah: Amount,
    paid_cur: CurAmount,
) -> Result<Option<FxDifference>> {
    if !paid_cur.is_positive() {
        return Ok(None);
    }
    let accounts = SideAccounts::resolve(ctx, org, date, side, true)?;
    let chart = ctx.chart()?;
    if !chart.get(&accounts.debt).is_some_and(|a| a.currency) {
        return Ok(None);
    }
    let p = Position::at(ctx, org, &accounts, side, counterparty, contract, at)?;
    let diff = settled_difference(p.debt_uah, p.debt_cur, paid_uah, paid_cur)?;
    let currency = paid_cur.currency();
    if diff.is_zero() {
        return Ok(None);
    }
    // For a customer, receiving more hryvnias than booked is a gain; for a supplier, paying more is
    // a loss.
    let amount = match side {
        Side::Customer => diff,
        Side::Supplier => -diff,
    };
    // A partial settlement: the settled part at the average book value of the debt.
    let note = paid_cur.checked_cmp(p.debt_cur)?.is_lt().then(|| {
        format!(
            "погашено {} {currency} з {} {currency} боргу; балансова оцінка погашеної частини {} = {} × {} / {} (середня оцінка боргу за договором), за курсом дня {}",
            kernel::format_amount_ua(paid_cur.amount()),
            kernel::format_amount_ua(p.debt_cur.amount()),
            kernel::format_amount_ua(paid_uah - diff),
            kernel::format_amount_ua(p.debt_uah),
            kernel::format_amount_ua(paid_cur.amount()),
            kernel::format_amount_ua(p.debt_cur.amount()),
            kernel::format_amount_ua(paid_uah),
        )
    });
    Ok(Some(FxDifference {
        account: accounts.debt,
        currency: currency.to_string(),
        amount,
        note,
    }))
}

/// Exchange difference of a refund of a currency advance (`customer_refund` refunds the advance
/// received on 681, `supplier_refund` the advance issued on 371).
///
/// An advance is a non-monetary item kept at the rate of the day it was received or paid (П(С)БО 21
/// п. 6: абз. 1 for issued, абз. 2 for received) and never revalued. Its refunded part leaves the
/// advance account at that historical value (the proportional share
/// `advance_uah × refunded / advance_cur`), while the money moves at the NBU rate of the refund
/// date; the difference is an exchange difference of operating activity (П(С)БО 21 п. 8: 714 / 945)
/// booked by the refund. Without it the advance account keeps the difference, and the advance left
/// after a partial refund is offset against the next sale at a rate that is neither the rate of the
/// advance nor that of the sale (П(С)БО 15 п. 8). The difference is an exchange difference by
/// definition: two valuations of the same currency units at different rates (НП(С)БО 21 п. 4).
///
/// `advance_uah` / `advance_cur` are the advance of the contract just before the refund (positive
/// numbers, from the `settlements` register), and `covered` is the part of the refund that returns
/// that advance (at the rate of the refund). A positive result is a gain (the customer got back
/// fewer hryvnias than the advance is booked at, or the supplier returned more), a negative one a
/// loss.
///
/// The advance and the refund must be in one currency, otherwise it is an error.
///
/// ```
/// use kernel::{Amount, CurAmount, Currency};
/// use engine::settlements::fx::advance_refund_book;
/// let a = |s: &str| s.parse::<Amount>().unwrap();
/// let usd = |s: &str| CurAmount::new(a(s), Currency::USD);
/// // 1 200 USD received at 41.90 (50 280.00); 200 USD refunded → book 8 380.00
/// assert_eq!(advance_refund_book(a("50280"), usd("1200"), usd("200")).unwrap(), Some(a("8380")));
/// ```
pub fn advance_refund_difference(
    side: Side,
    advance_account: &str,
    advance_uah: Amount,
    advance_cur: CurAmount,
    covered: Valued,
) -> Result<Option<FxDifference>> {
    let Some(book) = advance_refund_book(advance_uah, advance_cur, covered.cur())? else {
        return Ok(None);
    };
    // For a customer we pay `covered.uah` for an advance booked at `book`, so paying more is a
    // loss; a supplier pays us `covered.uah` for an advance booked at `book`, so receiving more is
    // a gain.
    let amount = match side {
        Side::Customer => book - covered.uah(),
        Side::Supplier => covered.uah() - book,
    };
    if amount.is_zero() {
        return Ok(None);
    }
    Ok(Some(FxDifference {
        account: advance_account.to_string(),
        currency: advance_cur.currency().to_string(),
        amount,
        note: None,
    }))
}

/// Returns the hryvnia book value of the advance of a currency contract just before `at`: the
/// balance of the advance accounts (681 received, 371 issued) by the counterparty and the contract.
///
/// It is read from the ledger, not from the `settlements` register: the register keeps one balance
/// per contract and nets the advance against the hryvnias left on the settlement account (362 /
/// 632) at 0 currency. Such hryvnias (an exchange difference of a monetary item not yet recognized,
/// П(С)БО 21 п. 7; left, for example, by an opening balance or a manual operation, or in a database
/// that ran with the option `cash.fxAtSettlement = false`) must not change the historical value of
/// the advance (non-monetary, П(С)БО 21 п. 6). Example: 1 200 USD advance = 50 280.00 on 681 while
/// 362 has −1 900.00 at 0 USD; the register says −52 180.00.
pub fn advance_book_value(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    date: Date,
    side: Side,
    counterparty: Ref<Counterparty>,
    contract: Ref<Contract>,
    at: MomentBound,
) -> Result<Amount> {
    let accounts = SideAccounts::resolve(ctx, org, date, side, true)?;
    Ok(Position::at(ctx, org, &accounts, side, counterparty, contract, at)?.advance_uah)
}

/// Returns a buyer's overpayment under a currency contract that the parties agreed to return in
/// money, just before `at`: the credit balance of 685 «Розрахунки з іншими кредиторами» by the
/// counterparty and the contract in `currency` (the amount in the currency and its hryvnias), or
/// `None` if there is none. From the date of the document by which the parties determined that the
/// overpayment is returned in money, not settled by a supply («Вимога про повернення переплати» of
/// trade moves it Дт 681 Кт 685), it is a monetary item: an obligation to pay a fixed sum of the
/// currency (НП(С)БО 21 п. 4, 7). It is revalued at the balance date (the step `fx_revaluation`)
/// and on the date of the refund (п. 8), and the refund settles it here rather than the advance on
/// 681.
pub fn demanded_overpayment(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    counterparty: Ref<Counterparty>,
    contract: Ref<Contract>,
    currency: Currency,
    at: MomentBound,
) -> Result<Option<Valued>> {
    // The counterparty is the first subconto of 685: one object (bounded).
    let key = crate::gl::SubcontoKey::new(
        crate::accounting::chart::acc::OTHER_CREDITORS.code(),
        counterparty,
    )
    .sub2(contract);
    let rows: Vec<crate::gl::AccBalanceRow> = ctx
        .account_balance_of(org, &key, true, at)?
        .into_iter()
        .filter(|r| r.cur().is_some_and(|c| c.currency() == currency))
        .collect();
    // A credit balance (we owe the buyer): debit-positive net, so its negation.
    let uah: Amount = -rows
        .iter()
        .map(crate::gl::AccBalanceRow::net)
        .sum::<Amount>();
    let cur: Amount = -rows
        .iter()
        .filter_map(crate::gl::AccBalanceRow::cur)
        .map(|c| c.amount())
        .sum::<Amount>();
    if !cur.is_positive() {
        return Ok(None);
    }
    Ok(Valued::new(CurAmount::new(cur, currency), uah))
}

/// Returns the historical hryvnia value of a part `refunded` (in the currency) of the overpayment
/// of a buyer demanded back on 685 under a contract, just before `at`. This is the value of the
/// first event the overpayment came with, not the book value after the revaluations of 685: the
/// refund of an advance decreases the liabilities of its first event by that event's hryvnias
/// (п. 187.1 «а», 192.1 ПКУ; Порядок № 1307 п. 23). The entries of 685 by the counterparty and the
/// contract in `currency` are replayed in their order: a credit with an amount in the currency (the
/// demand moves the advance at its historical value, Дт 681 Кт 685) adds its hryvnias, and a debit
/// (a refund) takes the proportional share of the historical hryvnias left. The exchange
/// differences (an amount in the currency of zero) are not the value of the first event. `None` if
/// nothing is demanded back.
pub fn demanded_overpayment_historical(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    counterparty: Ref<Counterparty>,
    contract: Ref<Contract>,
    currency: Currency,
    at: MomentBound,
    refunded: CurAmount,
) -> Result<Option<Amount>> {
    let account = crate::accounting::chart::acc::OTHER_CREDITORS;
    let (cp, ct) = (counterparty.to_string(), contract.to_string());
    let ours = |subs: &[Option<String>; 3]| {
        subs[0].as_deref() == Some(cp.as_str()) && subs[1].as_deref() == Some(ct.as_str())
    };
    // An entry in another currency or without one (an exchange difference) is no value of the
    // overpayment.
    let in_currency = |c: &Option<CurAmount>| match c {
        Some(c) if c.currency() == currency => c.amount(),
        Some(_) | None => Amount::ZERO,
    };
    let mut entries: Vec<crate::gl::StoredGlEntry> = ctx
        .key_entries(
            org,
            &crate::gl::SubcontoKey::new(account.code(), &cp).sub2(&ct),
            None,
            None,
        )?
        .into_iter()
        .filter(|e| at.includes(e.moment))
        .collect();
    entries.sort_by_key(|e| (e.moment, e.recorder_id, e.line_no));
    // The historical hryvnias and the currency of the overpayment demanded back.
    let (mut uah, mut cur) = (Amount::ZERO, Amount::ZERO);
    for e in &entries {
        if account.covers(&e.entry.cr) && ours(&e.entry.cr_sub) {
            let c = in_currency(&e.entry.cr_cur);
            if c.is_positive() {
                uah += e.entry.amount;
                cur += c;
            }
        }
        if account.covers(&e.entry.dr) && ours(&e.entry.dr_sub) {
            let c = in_currency(&e.entry.dr_cur);
            if c.is_positive() {
                let in_cur = |n: Amount| CurAmount::new(n, currency);
                if let Some(part) = advance_refund_book(uah, in_cur(cur), in_cur(c))? {
                    uah -= part;
                }
                cur -= c;
            }
        }
    }
    advance_refund_book(uah, CurAmount::new(cur, currency), refunded)
}

/// Returns the hryvnia book value of `refunded_cur` of an advance of `advance_cur` booked at
/// `advance_uah`, or `None` if there is no advance to refund. The advance and the refund must be in
/// one currency, otherwise it is an error.
pub fn advance_refund_book(
    advance_uah: Amount,
    advance_cur: CurAmount,
    refunded_cur: CurAmount,
) -> Result<Option<Amount>> {
    let all = refunded_cur.checked_cmp(advance_cur)?.is_ge();
    if !advance_uah.is_positive() || !advance_cur.is_positive() || !refunded_cur.is_positive() {
        return Ok(None);
    }
    Ok(Some(if all {
        advance_uah
    } else {
        advance_uah.mul_dec(refunded_cur.amount().decimal() / advance_cur.amount().decimal())
    }))
}

/// Returns the hryvnia book value of `settled_cur` of a debt of `debt_cur` carried at `debt_uah`
/// (positive: the counterparty owes us / we owe it): the proportional share
/// `debt_uah × settled / debt_cur`, or the whole debt when all of it is settled; zero if there is
/// no debt in the currency. The debt and the settled part must be in one currency, otherwise it is
/// an error.
pub fn settled_book(
    debt_uah: Amount,
    debt_cur: CurAmount,
    settled_cur: CurAmount,
) -> Result<Amount> {
    let all = settled_cur.checked_cmp(debt_cur)?.is_ge();
    if !settled_cur.is_positive() || !debt_cur.is_positive() || !debt_uah.is_positive() {
        return Ok(Amount::ZERO);
    }
    Ok(if all {
        debt_uah
    } else {
        debt_uah.mul_dec(settled_cur.amount().decimal() / debt_cur.amount().decimal())
    })
}

/// Returns the exchange difference of a return (or a price decrease) under a currency contract, as
/// the change of the debt's hryvnias (the contract's register) still to be made. Positive means the
/// debt was booked lower than the document reverses it (for a customer a gain, Дт 362 Кт 714; for a
/// supplier a loss, Дт 945 Кт 632); negative is the reverse.
///
/// `moved` is what the document moves the register by: the amount in the currency of the contract
/// with the hryvnias by which the debt account changes. For a customer they are at the rate of the
/// document; for a supplier they are the return price at the rate of the receipt (the goods are a
/// non-monetary item kept at their historical rate, НП(С)БО 21 п. 7 «б») with the VAT. `excess` is
/// its part over the debt, an advance (a claim) at the rate of the document
/// ([`super::return_excess_in`]), without a difference. The rest settles the debt and must leave it
/// at its book value ([`settled_book`]), as a payment does (П(С)БО 21 п. 4, 7–8: a monetary item is
/// recalculated on the date of an operation with it). The result is zero for a hryvnia contract.
///
/// ```
/// use kernel::{Amount, CurAmount, Currency, Valued};
/// use engine::settlements::{Balance, fx::return_difference};
/// let a = |s: &str| s.parse::<Amount>().unwrap();
/// let usd = |cur: &str, uah: &str| Valued::new(CurAmount::new(a(cur), Currency::USD), a(uah)).unwrap();
/// // 500 USD owed at 20 600,00 (revalued at 41,20); 100 USD returned at the receipt rate 41,00
/// let debt = Balance::of_register(a("20600"), CurAmount::new(a("500"), Currency::USD));
/// assert_eq!(return_difference(debt, usd("100", "4100"), Valued::zero(Currency::USD)).unwrap(), a("-20"));
/// ```
///
/// The balance, the movement and its excess must be in one currency, otherwise it is an error.
pub fn return_difference(balance: Balance, moved: Valued, excess: Valued) -> Result<Amount> {
    if !moved.currency().is_foreign() {
        return Ok(Amount::ZERO);
    }
    let settled_cur = moved.cur().checked_sub(excess.cur())?;
    let book = settled_book(balance.amount, balance.cur, settled_cur)?;
    Ok((moved.uah() - excess.uah()) - book)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn u(s: &str) -> CurAmount {
        CurAmount::new(a(s), Currency::USD)
    }

    #[test]
    fn advance_refund_keeps_the_historical_rate() {
        let money = |uah: &str, cur: &str| {
            Valued::new(CurAmount::new(a(cur), Currency::USD), a(uah)).unwrap()
        };
        // customer: 200 of 1 200 USD (50 280.00) refunded at 42.20 = 8 440.00 → loss 60.00
        let d = advance_refund_difference(
            Side::Customer,
            "681",
            a("50280"),
            CurAmount::new(a("1200"), Currency::USD),
            money("8440", "200"),
        )
        .unwrap()
        .unwrap();
        assert_eq!((d.account.as_str(), d.amount), ("681", a("-60")));
        // Supplier returns the whole 1 000 EUR advance (47 000.00) at 47.50 → gain 500.00.
        let d = advance_refund_difference(
            Side::Supplier,
            "371",
            a("47000"),
            CurAmount::new(a("1000"), Currency::EUR),
            Valued::new(CurAmount::new(a("1000"), Currency::EUR), a("47500")).unwrap(),
        )
        .unwrap()
        .unwrap();
        assert_eq!(d.amount, a("500"));
        // At the same rate there is no difference, and without an advance there is nothing to
        // value.
        assert!(
            advance_refund_difference(
                Side::Customer,
                "681",
                a("4120"),
                CurAmount::new(a("100"), Currency::USD),
                money("4120", "100")
            )
            .unwrap()
            .is_none()
        );
        assert_eq!(
            advance_refund_book(Amount::ZERO, u("0"), u("5")).unwrap(),
            None
        );
    }

    /// A debt or an advance in one currency settled by an amount in another is an error, never a
    /// difference computed from two currencies.
    #[test]
    fn the_difference_of_two_currencies_is_an_error() {
        let eur = |s: &str| CurAmount::new(a(s), Currency::EUR);
        assert!(settled_difference(a("103250"), u("2500"), a("112500"), eur("2500")).is_err());
        assert!(settled_book(a("103250"), u("2500"), eur("1250")).is_err());
        assert!(advance_refund_book(a("50280"), u("1200"), eur("200")).is_err());
        let refund = Valued::new(eur("200"), a("9000")).unwrap();
        assert!(
            advance_refund_difference(Side::Customer, "681", a("50280"), u("1200"), refund)
                .is_err()
        );
        let debt = Balance::of_register(a("20500"), u("500"));
        let none = Valued::zero(Currency::EUR);
        let back = Valued::new(eur("100"), a("4500")).unwrap();
        assert!(return_difference(debt, back, none).is_err());
    }

    #[test]
    fn full_and_partial_settlement() {
        // Demo May: 2 500 USD at 41.30 paid at 41.40.
        assert_eq!(
            settled_difference(a("103250"), u("2500"), a("103500"), u("2500")).unwrap(),
            a("250")
        );
        // The rate fell: paid less than booked.
        assert_eq!(
            settled_difference(a("103250"), u("2500"), a("103000"), u("2500")).unwrap(),
            a("-250")
        );
        // A third of 1 000 USD booked at 41 000.00, paid at 41.50: book 13 666.67.
        assert_eq!(
            settled_difference(a("41000"), u("1000"), a("13833.33"), u("333.33")).unwrap(),
            a("13833.33") - a("41000").mul_dec(a("333.33").decimal() / a("1000").decimal())
        );
        // A payment above the debt settles only the debt: the caller passes the settled part.
        assert_eq!(
            settled_difference(a("41000"), u("1000"), a("41200"), u("1000")).unwrap(),
            a("200")
        );
    }

    #[test]
    fn the_exchange_difference_of_a_currency_return() {
        let usd = |cur: &str, uah: &str| {
            Valued::new(CurAmount::new(a(cur), Currency::USD), a(uah)).unwrap()
        };
        let none = Valued::zero(Currency::USD);
        // 500 USD booked at 41.00 (20 500.00) and 100 USD returned at the receipt rate 41.00: the
        // book value of 100 USD is 4 100.00, so there is no exchange difference.
        assert_eq!(
            settled_book(a("20500"), u("500"), u("100")).unwrap(),
            a("4100")
        );
        let debt = Balance::of_register(a("20500"), u("500"));
        assert_eq!(
            return_difference(debt, usd("100", "4100"), none).unwrap(),
            Amount::ZERO
        );
        // With the debt revalued at 41.20 (20 600.00), the 100 USD returned carry 4 120.00: the
        // supplier's debt drops by 20.00 more than the goods, a gain of 20.00.
        let debt = Balance::of_register(a("20600"), u("500"));
        assert_eq!(
            return_difference(debt, usd("100", "4100"), none).unwrap(),
            a("-20")
        );
        // The goods were paid in advance, so there is no debt: 100 USD become a claim at 41.50
        // (4 150.00) while the goods came at 40.80 (4 080.00), a gain of 70.00.
        assert_eq!(
            return_difference(
                Balance::zero(Currency::USD),
                usd("100", "4080"),
                usd("100", "4150")
            )
            .unwrap(),
            a("-70")
        );
        // Without a debt in the currency there is no book value.
        assert_eq!(
            settled_book(Amount::ZERO, u("0"), u("5")).unwrap(),
            Amount::ZERO
        );
        // the hryvnia: none
        assert_eq!(
            return_difference(
                Balance::uah(a("100")),
                Valued::in_uah(a("90")),
                Valued::zero(Currency::UAH)
            )
            .unwrap(),
            Amount::ZERO
        );
    }

    #[test]
    fn nothing_to_settle() {
        assert_eq!(
            settled_difference(Amount::ZERO, u("0"), a("100"), u("2")).unwrap(),
            Amount::ZERO
        );
        assert_eq!(
            settled_difference(a("4100"), u("100"), Amount::ZERO, u("0")).unwrap(),
            Amount::ZERO
        );
        // A wrong-sided balance (advance on the debt account) is not a debt.
        assert_eq!(
            settled_difference(a("-4100"), u("-100"), a("4120"), u("100")).unwrap(),
            Amount::ZERO
        );
    }
}
