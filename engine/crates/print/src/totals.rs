//! A form's totals by currency: an amount is added only to amounts in its own currency, and every
//! currency gets its own total line and its own line in words.
//!
//! **Law.** A primary document states the measure of the operation in its unit (Закон № 996-XIV
//! ст. 9 ч. 2), and a foreign amount turns into hryvnias only at a rate (НП(С)БО 21 п. 4). So
//! amounts in several currencies are never added into one total: a statement of interest that
//! prints «1 000,00 UAH + 50,00 USD» as «Нараховано 1 050,00, Одна тисяча п'ятдесят гривень» is
//! wrong.
//!
//! ```
//! use kernel::{CurAmount, Currency};
//! use print::totals::CurrencyTotals;
//!
//! let a = |s: &str| s.parse().unwrap();
//! let mut totals = CurrencyTotals::new();
//! totals.add(CurAmount::uah(a("1000")));
//! totals.add(CurAmount::new(a("50"), Currency::USD));
//! totals.add(CurAmount::new(a("40"), Currency::USD));
//! assert_eq!(
//!     totals.lines("Нараховано відсотків"),
//!     vec![
//!         ["Нараховано відсотків, UAH".to_string(), "1 000,00".to_string()],
//!         ["Нараховано відсотків, USD".to_string(), "90,00".to_string()],
//!     ]
//! );
//! assert_eq!(
//!     totals.words(),
//!     vec!["Одна тисяча гривень 00 копійок", "Дев'яносто доларів США 00 центів"]
//! );
//! ```

use std::collections::BTreeMap;

use kernel::{Amount, CurAmount, Currency};

use crate::{format, words};

/// The totals of a form by currency, in the order of the currency codes (`EUR`, `UAH`, `USD`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CurrencyTotals {
    by: BTreeMap<Currency, Amount>,
}

impl CurrencyTotals {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds an amount to the total of its currency.
    pub fn add(&mut self, amount: CurAmount) {
        *self.by.entry(amount.currency()).or_insert(Amount::ZERO) += amount.amount();
    }

    /// Adds hryvnias.
    pub fn add_uah(&mut self, amount: Amount) {
        self.add(CurAmount::uah(amount));
    }

    /// The total in a currency (zero if nothing was added in it).
    pub fn get(&self, currency: Currency) -> CurAmount {
        CurAmount::new(
            // saturate: a currency with nothing added totals zero, as the function documents
            self.by.get(&currency).copied().unwrap_or(Amount::ZERO),
            currency,
        )
    }

    /// Whether nothing was added.
    pub fn is_empty(&self) -> bool {
        self.by.is_empty()
    }

    /// The number of currencies.
    pub fn len(&self) -> usize {
        self.by.len()
    }

    /// The totals, one per currency, in the order of the codes.
    pub fn iter(&self) -> impl Iterator<Item = CurAmount> + '_ {
        self.by.iter().map(|(c, a)| CurAmount::new(*a, *c))
    }

    /// The total when all the amounts are of one currency; `None` for none or several.
    pub fn single(&self) -> Option<CurAmount> {
        match self.by.len() {
            1 => self.iter().next(),
            _ => None,
        }
    }

    /// All the amounts are hryvnias (and there is at least one).
    pub fn only_uah(&self) -> bool {
        self.single().is_some_and(|t| t.currency().is_uah())
    }

    /// Adds a zero total of `currency` if nothing was added, so that a form without rows prints
    /// «0,00» in the currency it is kept in.
    pub fn or_zero(mut self, currency: Currency) -> Self {
        if self.by.is_empty() {
            self.by.insert(currency, Amount::ZERO);
        }
        self
    }

    /// The label of the total of `currency`: the label itself when the form is in hryvnias only,
    /// «label, USD» (also «label, UAH») when it has other currencies.
    pub fn label(&self, label: &str, currency: Currency) -> String {
        if self.only_uah() {
            label.to_string()
        } else {
            format!("{label}, {currency}")
        }
    }

    /// The lines of totals for `totals` of `lib.typ`: `[label, amount]` per currency.
    pub fn lines(&self, label: &str) -> Vec<[String; 2]> {
        self.iter()
            .map(|t| [self.label(label, t.currency()), format::amount(t.amount())])
            .collect()
    }

    /// The totals in words, a line per currency, each in its own currency.
    pub fn words(&self) -> Vec<String> {
        self.iter().map(words::words).collect()
    }

    /// The totals in English words, a line per currency.
    pub fn words_en(&self) -> Vec<String> {
        self.iter().map(words::words_en).collect()
    }
}

impl Extend<CurAmount> for CurrencyTotals {
    fn extend<I: IntoIterator<Item = CurAmount>>(&mut self, iter: I) {
        for a in iter {
            self.add(a);
        }
    }
}

impl FromIterator<CurAmount> for CurrencyTotals {
    fn from_iter<I: IntoIterator<Item = CurAmount>>(iter: I) -> Self {
        let mut t = Self::new();
        t.extend(iter);
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    /// Interest in several currencies for 01.03–10.03.2026, actual/365: А 365 000 грн × 10 % × 10 /
    /// 365 = 1 000,00 грн; Б 36 500 USD × 5 % × 10 / 365 = 50,00 USD; В 73 000 USD × 2 % × 10 / 365
    /// = 40,00 USD. Adding them into «1 090,00», «Одна тисяча дев'яносто гривень» would be wrong;
    /// the expected totals are UAH 1 000,00 and USD 90,00, each in words in its own currency.
    #[test]
    fn amounts_of_several_currencies_are_never_one_total() {
        let t: CurrencyTotals = [
            CurAmount::uah(a("1000")),
            CurAmount::new(a("50"), Currency::USD),
            CurAmount::new(a("40"), Currency::USD),
        ]
        .into_iter()
        .collect();
        assert_eq!(t.len(), 2);
        assert_eq!(t.single(), None);
        assert!(!t.only_uah());
        assert_eq!(t.get(Currency::USD), CurAmount::new(a("90"), Currency::USD));
        assert_eq!(t.get(Currency::EUR), CurAmount::zero(Currency::EUR));
        assert_eq!(
            t.lines("Нараховано відсотків"),
            vec![
                [
                    "Нараховано відсотків, UAH".to_string(),
                    "1 000,00".to_string()
                ],
                ["Нараховано відсотків, USD".to_string(), "90,00".to_string()],
            ]
        );
        assert_eq!(
            t.words(),
            vec![
                "Одна тисяча гривень 00 копійок".to_string(),
                "Дев'яносто доларів США 00 центів".to_string(),
            ]
        );
        assert_eq!(
            t.words_en(),
            vec![
                "One thousand hryvnias and 00 kopiykas".to_string(),
                "Ninety US dollars and 00 cents".to_string(),
            ]
        );
    }

    #[test]
    fn hryvnias_only_keep_the_plain_label() {
        let mut t = CurrencyTotals::new();
        t.add_uah(a("100"));
        t.add_uah(a("0.50"));
        assert!(t.only_uah());
        assert_eq!(t.single(), Some(CurAmount::uah(a("100.50"))));
        assert_eq!(
            t.lines("Всього"),
            vec![["Всього".to_string(), "100,50".to_string()]]
        );
        // One foreign currency is named in the label.
        let usd: CurrencyTotals = [CurAmount::new(a("5"), Currency::USD)]
            .into_iter()
            .collect();
        assert_eq!(
            usd.lines("Всього"),
            vec![["Всього, USD".to_string(), "5,00".to_string()]]
        );
        // The currencies in the order of their codes.
        let mixed: CurrencyTotals = [
            CurAmount::new(a("1"), Currency::USD),
            CurAmount::new(a("2"), Currency::EUR),
            CurAmount::uah(a("3")),
        ]
        .into_iter()
        .collect();
        let order: Vec<String> = mixed.iter().map(|t| t.currency().to_string()).collect();
        assert_eq!(order, ["EUR", "UAH", "USD"]);
    }

    #[test]
    fn nothing_added_prints_a_zero_of_the_currency_given() {
        let t = CurrencyTotals::new();
        assert!(t.is_empty());
        assert_eq!(t.lines("Разом"), Vec::<[String; 2]>::new());
        let t = t.or_zero(Currency::UAH);
        assert_eq!(
            t.lines("Разом"),
            vec![["Разом".to_string(), "0,00".to_string()]]
        );
        assert_eq!(t.words(), vec!["Нуль гривень 00 копійок".to_string()]);
        // An existing total is kept.
        let usd: CurrencyTotals = [CurAmount::new(a("5"), Currency::USD)]
            .into_iter()
            .collect();
        assert_eq!(usd.clone().or_zero(Currency::UAH), usd);
    }
}
