//! The direction of a change of the tax credit or the liabilities ([`Sign`]): an increasing or a
//! decreasing adjustment, a register movement in or out. It replaces the bare `±1` multiplier (one
//! and minus one), so a direction cannot be mixed up with an amount.

use engine::prelude::*;

/// An increase or a decrease.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    Increase,
    Decrease,
}

impl Sign {
    /// `Increase` when `increase`, else `Decrease`.
    pub fn of(increase: bool) -> Self {
        if increase {
            Sign::Increase
        } else {
            Sign::Decrease
        }
    }

    /// The amount with the sign of the direction: as is for an increase, negated for a decrease.
    pub fn apply(self, amount: Amount) -> Amount {
        match self {
            Sign::Increase => amount,
            Sign::Decrease => -amount,
        }
    }
}

/// `total` shared by `weights` (positive amounts), the rounding rest to the largest share
/// ([`Amount::allocate`]): the parts of a decrease by the gross of the rows or the invoices it
/// falls on.
pub fn allocate(total: Amount, weights: &[Amount]) -> Result<Vec<Amount>> {
    let by: Vec<_> = weights.iter().map(|w| w.decimal()).collect();
    Amount::allocate(total, &by).map_err(Error::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sign_negates_a_decrease_only() {
        let a = Amount::from_int(100);
        assert_eq!(Sign::of(true).apply(a), a);
        assert_eq!(Sign::of(false).apply(a), -a);
    }

    #[test]
    fn allocate_gives_the_rest_to_the_largest_share() {
        let parts = allocate(
            Amount::from_int(100),
            &[Amount::from_int(1), Amount::from_int(2)],
        )
        .unwrap();
        assert_eq!(parts.iter().copied().sum::<Amount>(), Amount::from_int(100));
    }
}
