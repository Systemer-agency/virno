//! Pure arithmetic of the profit tax: the loss of previous years a payer deducts (п. 140.4.4 ПКУ)
//! and the label of a rate.

use kernel::{Amount, Percent, Rounding, Share};

/// The limits on the loss of previous years that a large taxpayer deducts (п. 140.4.4 абз. 3–5 ПКУ,
/// first applied to the periods of 2022: п. 4-2 підрозд. 4 розд. XX). They are norms read as of the
/// end of the period
/// (`crate::model::norms::{LARGE_PAYER_LOSS_SHARE, LARGE_PAYER_FULL_LOSS_LIMIT}`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LargePayerLimits {
    /// The share of the uncovered loss deducted (абз. 3–4: «не більше ніж на 50 відсотків»).
    pub share: Share,
    /// The loss is deducted in full when it is not above this share of the positive object of
    /// the period computed without the loss (абз. 5: «не більше 10 відсотків позитивного
    /// значення об'єкта оподаткування … обрахованого … без урахування непогашеного від'ємного
    /// значення»).
    pub full_limit: Share,
}

/// The part of the loss of previous years `prior` that reduces `result_before_losses` (the object
/// without the loss): all of it, or the share of a large taxpayer unless the loss is not above the
/// full limit of a positive object (п. 140.4.4 ПКУ). `large` holds the limits for a large taxpayer
/// in force (`None`: not a large taxpayer, or a period before 2022). The flag says that the limit
/// of the full deduction applied.
pub fn losses_deducted(
    prior: Amount,
    result_before_losses: Amount,
    large: Option<LargePayerLimits>,
) -> (Amount, bool) {
    let Some(limits) = large else {
        return (prior, false);
    };
    if result_before_losses.is_positive()
        && prior <= result_before_losses.part(limits.full_limit, Rounding::Kopeck)
    {
        return (prior, true);
    }
    (prior.part(limits.share, Rounding::Kopeck), false)
}

/// `#[serde(with = "crate::domain::profit_tax::as_fraction")]`: a rate written as the fraction
/// the parameters of legislation keep (`closing.profit_tax_rate` = `"0.18"`), as the computations wrote
/// the parameter itself before the rate became a [`Percent`].
pub mod as_fraction {
    use kernel::Percent;
    use serde::{Serialize, Serializer};

    pub fn serialize<S: Serializer>(rate: &Percent, serializer: S) -> Result<S::Ok, S::Error> {
        Serialize::serialize(&rate.fraction(), serializer)
    }
}

/// A rate as a percentage with a decimal comma: 18,5 % → `18,5%`.
pub fn percent(rate: Percent) -> String {
    format!("{}%", rate.value().normalize()).replace('.', ",")
}

/// Which edition of the profit tax differences for the reserve for doubtful debts (ПКУ пп. 139.2.1,
/// 139.2.2) applies on a date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoubtfulDebtDifferences {
    /// ред. Закону № 71-VIII (з 01.01.2015): + the write-off over the reserve of a debt that does
    /// not meet пп. 14.1.11; no decrease for a written-off debt.
    V2015,
    /// ред. Закону № 1797-VIII (з 01.01.2017): + every write-off over the reserve; − the written-off
    /// debt that meets пп. 14.1.11, «у тому числі за рахунок створеного резерву».
    V2017,
}

/// What a bad debt was written off against (НП(С)БО 10, п. 11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WrittenOffAgainst {
    /// Written off against the reserve for doubtful debts (Дт 38).
    Reserve,
    /// To the expenses, over the reserve (Дт 944).
    Expenses,
}

/// Whether a written-off debt meets the signs of a bad debt of пп. 14.1.11 ПКУ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaxBadDebt {
    Meets,
    DoesNot,
}

/// The differences of one written-off debt (ПКУ пп. 139.2.1 абз. 3, 139.2.2; rows РІ 2.1.3 and
/// 2.2.3): `(increase, decrease)` of the financial result.
pub fn bad_debt_difference(
    edition: DoubtfulDebtDifferences,
    against: WrittenOffAgainst,
    tax_bad: TaxBadDebt,
    amount: Amount,
) -> (Amount, Amount) {
    let over_reserve = against == WrittenOffAgainst::Expenses;
    let bad = tax_bad == TaxBadDebt::Meets;
    match edition {
        // ред. 2016: «на суму витрат від списання дебіторської заборгованості, яка не відповідає
        // ознакам … пп. 14.1.11 …, понад суму резерву»; пп. 139.2.2 — лише коригування резерву
        DoubtfulDebtDifferences::V2015 => (
            if over_reserve && !bad {
                amount
            } else {
                Amount::ZERO
            },
            Amount::ZERO,
        ),
        // ред. Закону № 1797-VIII: «на суму витрат від списання дебіторської заборгованості понад
        // суму резерву»; «на суму списаної дебіторської заборгованості (у тому числі за рахунок
        // створеного резерву …), що відповідає ознакам … пп. 14.1.11»
        DoubtfulDebtDifferences::V2017 => (
            if over_reserve { amount } else { Amount::ZERO },
            if bad { amount } else { Amount::ZERO },
        ),
    }
}

#[cfg(test)]
mod bad_debt_tests {
    use super::*;

    fn a(v: i64) -> Amount {
        Amount::from_int(v)
    }

    #[test]
    fn the_write_offs_of_the_example_of_the_gap() {
        // A 10 000 reserve «а», Б 4 000 reserve none, В 3 000 expense «з», Г 2 000 expense none
        use TaxBadDebt::{DoesNot, Meets};
        use WrittenOffAgainst::{Expenses, Reserve};
        let rows = [
            (Reserve, Meets, 10_000),
            (Reserve, DoesNot, 4_000),
            (Expenses, Meets, 3_000),
            (Expenses, DoesNot, 2_000),
        ];
        let sum = |e| {
            rows.iter().fold((a(0), a(0)), |(i, d), (against, bad, v)| {
                let (x, y) = bad_debt_difference(e, *against, *bad, a(*v));
                (i + x, d + y)
            })
        };
        // 2017+: 2.1.3 = 5 000, 2.2.3 = 13 000
        assert_eq!(sum(DoubtfulDebtDifferences::V2017), (a(5_000), a(13_000)));
        // 2016: only Г 2 000, no decrease
        assert_eq!(sum(DoubtfulDebtDifferences::V2015), (a(2_000), a(0)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn percent_label() {
        assert_eq!(percent(Percent::from_fraction(dec!(0.18))), "18%");
        assert_eq!(percent(Percent::from_fraction(dec!(0.185))), "18,5%");
    }

    /// The limits of 2022: 50 % and 10 % (п. 140.4.4 ПКУ, Закон № 1914-IX).
    const LIMITS_2022: Option<LargePayerLimits> = Some(LargePayerLimits {
        share: Share::fraction(5, 1),
        full_limit: Share::fraction(1, 1),
    });

    #[test]
    fn large_taxpayer_loss_ten_percent_rule() {
        let a = |s: &str| -> Amount { s.parse().unwrap() };
        // 1 000 ≤ 10 % × 20 000 → in full
        assert_eq!(
            losses_deducted(a("1000"), a("20000"), LIMITS_2022),
            (a("1000"), true)
        );
        // Exactly 10 % is «не більше», so it is deducted in full.
        assert_eq!(
            losses_deducted(a("2000"), a("20000"), LIMITS_2022),
            (a("2000"), true)
        );
        // Above 10 % → 50 %.
        assert_eq!(
            losses_deducted(a("15000"), a("35000"), LIMITS_2022),
            (a("7500"), false)
        );
        // No positive object → 50 % (the loss grows anyway).
        assert_eq!(
            losses_deducted(a("1000"), a("-500"), LIMITS_2022),
            (a("500"), false)
        );
        // Not a large taxpayer → in full.
        assert_eq!(
            losses_deducted(a("15000"), a("35000"), None),
            (a("15000"), false)
        );
    }
}
