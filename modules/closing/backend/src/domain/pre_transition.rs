//! The dividends from the profit of a period before the special conditions of Дія Сіті: ПКУ абз. 2
//! п. 60 підрозд. 4 розд. XX — «операції з виплати дивідендів за результатами податкового
//! (звітного) періоду, протягом якого такий емітент … не був резидентом Дія Сіті - платником
//! податку на особливих умовах, … підлягає оподаткуванню … в сумі перевищення дивідендів, що
//! виплачуються, над значенням об'єкта оподаткування податком на прибуток підприємств за такий
//! податковий (звітний) період».
//!
//! The object of the period reduces the base **once** for all the payments of its profit, as a
//! running total over every payment of the period, whatever the decision and the tax year of the
//! payment. The running total starts with the dividends of the period paid outside the books of the
//! program (before the start of the books, before the transition). The base of a part of a payment
//! is the excess of the running total after it over the object, less the excess before it:
//! `base = max(0, paid_after − object) − max(0, paid_before − object)`, the formula of the concept
//! «(виплачено з прибутку періоду разом з цією виплатою − об'єкт періоду) − база, вже оподаткована,
//! не менше нуля». The parts paid before the transition (there was no tax on withdrawn capital
//! then) count in the running total too: the object has already reduced their base of the advance
//! payment (пп. 57.1-1.2 ПКУ).
//!
//! Example: object 600 000,00; payments 400 000,00, 400 000,00, 200 000,00 → bases 0,00,
//! 200 000,00, 200 000,00; reductions 400 000,00, 200 000,00, 0,00.

use kernel::Amount;

use super::capital_tax::CapitalTaxBase;

/// What the decisions record about the profit of one period before the transition: the period's
/// object of taxation (line 04 of its return) and the dividends from its profit paid outside the
/// books of the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeriodProfit {
    pub object: Amount,
    pub paid_outside: Amount,
}

/// The base and the reduction of one part of a payment from the period's profit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartBase {
    /// The dividends of the part before the taxes withheld (row 1 of the appendix ДІЯ).
    pub gross: Amount,
    /// The reduction by the object of the period (`gross − base`).
    pub reduction: Amount,
    pub base: CapitalTaxBase,
}

/// The bases of the parts of the payments from the profit of one period, in the order they were
/// paid (`gross` of each part is before the taxes withheld).
pub fn part_bases(profit: PeriodProfit, gross: &[Amount]) -> Vec<PartBase> {
    let object = profit.object.max_of(Amount::ZERO);
    let excess = |paid: Amount| CapitalTaxBase::excess(paid, object);
    let mut paid = profit.paid_outside.max_of(Amount::ZERO);
    gross
        .iter()
        .map(|g| {
            let before = excess(paid);
            paid += *g;
            let base = excess(paid).less(before);
            PartBase {
                gross: *g,
                reduction: *g - base.amount(),
                base,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn bases(profit: PeriodProfit, gross: &[&str]) -> Vec<(Amount, Amount)> {
        let gross: Vec<Amount> = gross.iter().map(|g| a(g)).collect();
        part_bases(profit, &gross)
            .into_iter()
            .map(|p| (p.base.amount(), p.reduction))
            .collect()
    }

    #[test]
    fn the_object_reduces_once_over_all_the_payments() {
        // The object is 600 000: 400 000 → 0; 800 000 − 600 000 = 200 000; then 200 000.
        let p = PeriodProfit {
            object: a("600000"),
            paid_outside: Amount::ZERO,
        };
        assert_eq!(
            bases(p, &["400000", "400000", "200000"]),
            vec![
                (a("0"), a("400000")),
                (a("200000"), a("200000")),
                (a("200000"), a("0")),
            ]
        );
    }

    #[test]
    fn the_payments_outside_the_books_use_the_object_first() {
        // 500 000 was paid before the books, so 100 000 of the object is left for the 400 000 paid
        // now.
        let p = PeriodProfit {
            object: a("600000"),
            paid_outside: a("500000"),
        };
        assert_eq!(bases(p, &["400000"]), vec![(a("300000"), a("100000"))]);
        // Paid outside the books above the object: no reduction at all.
        let p = PeriodProfit {
            object: a("600000"),
            paid_outside: a("700000"),
        };
        assert_eq!(bases(p, &["100000"]), vec![(a("100000"), a("0"))]);
    }

    #[test]
    fn a_loss_of_the_period_reduces_nothing() {
        // A negative object (a loss) gives nothing to reduce by, so the whole payment is the base.
        let p = PeriodProfit {
            object: a("-50000"),
            paid_outside: Amount::ZERO,
        };
        assert_eq!(bases(p, &["100000"]), vec![(a("100000"), a("0"))]);
    }

    #[test]
    fn the_sum_of_the_bases_is_the_excess_of_the_total() {
        // The invariant: Σ bases = max(0, Σ payments + outside − object).
        let p = PeriodProfit {
            object: a("1234567.89"),
            paid_outside: a("10000.01"),
        };
        let gross = [a("333333.33"), a("0.01"), a("900000"), a("77.77")];
        let sum: Amount = part_bases(p, &gross).iter().map(|b| b.base.amount()).sum();
        let total: Amount = gross.iter().copied().sum::<Amount>() + p.paid_outside;
        assert_eq!(sum, (total - p.object).max_of(Amount::ZERO));
    }
}
