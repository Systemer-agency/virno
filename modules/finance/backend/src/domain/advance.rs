//! The hryvnia value of the part of a currency advance that a recognition takes (closing step 14
//! `finance.lease_straight_line`, a currency operating lease). By НП(С)БО 21 п. 6, services paid
//! ahead in a foreign currency cost the hryvnias of the advance at the rate of the date it was
//! paid, and for an advance paid in parts, at the rates of the parts **in the sequence of the
//! advances** (абз. 1: an advance issued; абз. 2: an advance received, the income of the lessor).
//! The oldest units of the advance are taken first, so the newest ones remain: the value of the
//! part taken is the hryvnias of the advance less the value of its newest units left (`layers`,
//! newest first), and the advance left keeps exactly the hryvnias of the parts it is made of.

use kernel::{Amount, CurAmount, KernelError, Valued};

use super::book_value::share;

/// The hryvnia value of `take` units of the advance `(owed, book)` (positive) made of the `layers`
/// it was paid by (newest first; each is what one payment added, in the currency with its
/// hryvnias). `take` is at most the advance. If the layers do not cover the units left (an advance
/// entered without its payments), the rest is valued at the average of the advance.
pub fn take_oldest(
    owed: CurAmount,
    book: Amount,
    layers: &[Valued],
    take: CurAmount,
) -> Result<Amount, KernelError> {
    let take = take.min_of(owed)?;
    let mut left = owed.checked_sub(take)?;
    if left.is_zero() {
        return Ok(book);
    }
    let mut newest = Amount::ZERO;
    for layer in layers {
        if !left.is_positive() {
            break;
        }
        let cur = layer.cur();
        if !cur.is_positive() {
            continue;
        }
        let part = cur.min_of(left)?;
        newest += share(layer.uah(), cur, part);
        left = left.checked_sub(part)?;
    }
    if left.is_positive() {
        newest += share(book, owed, left);
    }
    Ok(book - newest)
}

#[cfg(test)]
mod tests {
    use kernel::Currency;

    use super::*;
    use crate::domain::test_util::a;

    fn usd(s: &str) -> CurAmount {
        CurAmount::new(a(s), Currency::USD)
    }

    fn layer(cur: &str, uah: &str) -> Valued {
        Valued::new(usd(cur), a(uah)).unwrap()
    }

    #[test]
    fn the_whole_advance_is_its_hryvnias() {
        // 1 000 USD paid at 41,00 gives 41 000,00 (НП(С)БО 21 п. 6 абз. 1).
        let layers = [layer("1000", "41000")];
        assert_eq!(
            take_oldest(usd("1000"), a("41000"), &layers, usd("1000")).unwrap(),
            a("41000")
        );
        // More than the advance: the advance only.
        assert_eq!(
            take_oldest(usd("1000"), a("41000"), &layers, usd("1500")).unwrap(),
            a("41000")
        );
    }

    #[test]
    fn the_oldest_advance_goes_first() {
        // 01.01: 500 USD × 41,00 = 20 500,00; 15.01: 1 000 USD × 41,20 = 41 200,00; the advance is
        // 1 500 USD / 61 700,00. January takes 1 000 USD: 500 × 41,00 + 500 × 41,20 = 20 500,00 +
        // 20 600,00 = 41 100,00 (not the average 41 133,33), leaving 500 USD × 41,20.
        let layers = [layer("1000", "41200"), layer("500", "20500")];
        assert_eq!(
            take_oldest(usd("1500"), a("61700"), &layers, usd("1000")).unwrap(),
            a("41100")
        );
    }

    #[test]
    fn units_without_their_payments_at_the_average() {
        // An opening advance of 1 000 USD / 41 000,00 without its payments: half of it is
        // 20 500,00.
        assert_eq!(
            take_oldest(usd("1000"), a("41000"), &[], usd("500")).unwrap(),
            a("20500")
        );
    }
}
