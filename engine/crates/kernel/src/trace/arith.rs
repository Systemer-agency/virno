//! The arithmetic of the operations. One implementation serves the builder (the value of a
//! node is computed here by the call that makes the node) and the re-evaluation of a stored
//! tree, so the two cannot disagree. Every function is the checked form of the plain `Decimal`
//! expression the engine writes (`a * b` is `a.checked_mul(b)` or a panic).

use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;

use super::{Op, Rounding};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArithError {
    DivisionByZero,
    Overflow,
    ZeroWeights,
    /// A number of arguments the operation cannot take.
    Arity,
}

type Result<T> = std::result::Result<T, ArithError>;

pub(crate) fn add(a: Decimal, b: Decimal) -> Result<Decimal> {
    a.checked_add(b).ok_or(ArithError::Overflow)
}

pub(crate) fn sub(a: Decimal, b: Decimal) -> Result<Decimal> {
    a.checked_sub(b).ok_or(ArithError::Overflow)
}

pub(crate) fn mul(a: Decimal, b: Decimal) -> Result<Decimal> {
    a.checked_mul(b).ok_or(ArithError::Overflow)
}

pub(crate) fn div(a: Decimal, b: Decimal) -> Result<Decimal> {
    if b.is_zero() {
        return Err(ArithError::DivisionByZero);
    }
    a.checked_div(b).ok_or(ArithError::Overflow)
}

/// The smallest value, the first of equal ones (`Amount::min_of`).
pub(crate) fn min(mut values: impl Iterator<Item = Decimal>) -> Result<Decimal> {
    let first = values.next().ok_or(ArithError::Arity)?;
    Ok(values.fold(first, |acc, v| if v < acc { v } else { acc }))
}

/// The largest value, the first of equal ones (`Amount::max_of`).
pub(crate) fn max(mut values: impl Iterator<Item = Decimal>) -> Result<Decimal> {
    let first = values.next().ok_or(ArithError::Arity)?;
    Ok(values.fold(first, |acc, v| if v > acc { v } else { acc }))
}

/// The sum from left to right; zero for no values.
pub(crate) fn sum(mut values: impl Iterator<Item = Decimal>) -> Result<Decimal> {
    values.try_fold(Decimal::ZERO, add)
}

/// `value` rounded to exactly `scale` decimals; with [`Rounding::HalfUp`] this is the rounding
/// of `Amount::new`, `Qty::new` and the other fixed-scale values of the kernel.
pub(crate) fn round(value: Decimal, scale: u32, mode: Rounding) -> Decimal {
    let mut d = value.round_dp_with_strategy(scale, mode.strategy());
    if d.is_zero() {
        d = Decimal::ZERO;
    }
    d.rescale(scale);
    d
}

/// `total` rounded to `scale` decimals and distributed proportionally to `weights` by the method of
/// the largest remainder, the algorithm of `Amount::allocate` for any scale. Every share is its
/// exact proportional value cut to `scale` decimals (towards −∞), and the units left go one by one
/// to the largest cut-off remainders (equal remainders are served in order). So the shares add up
/// to the total, each is less than one unit from its exact value, and none is negative when the
/// total and the weights are not. A negative total gives the shares of its absolute value, negated:
/// `allocate(−x) = −allocate(x)`.
pub(crate) fn allocate(total: Decimal, weights: &[Decimal], scale: u32) -> Result<Vec<Decimal>> {
    let total = round(total, scale, Rounding::HalfUp);
    if weights.is_empty() {
        return if total.is_zero() {
            Ok(Vec::new())
        } else {
            Err(ArithError::ZeroWeights)
        };
    }
    let weight_sum = sum(weights.iter().copied())?;
    if weight_sum.is_zero() {
        return Err(ArithError::ZeroWeights);
    }
    if total.is_sign_negative() && !total.is_zero() {
        return Ok(allocate(-total, weights, scale)?
            .into_iter()
            .map(|s| round(-s, scale, Rounding::HalfUp))
            .collect());
    }
    let exact = weights
        .iter()
        .map(|w| div(mul(total, *w)?, weight_sum))
        .collect::<Result<Vec<Decimal>>>()?;
    let mut shares: Vec<Decimal> = exact
        .iter()
        .map(|q| round(*q, scale, Rounding::Floor))
        .collect();
    let unit = Decimal::new(1, scale);
    // 0 ≤ left < n units: every cut takes less than a unit off its share
    let units = div(sub(total, sum(shares.iter().copied())?)?, unit)?;
    let mut order: Vec<usize> = (0..shares.len()).collect();
    // stable: the first of equal remainders comes first
    order.sort_by(|&a, &b| (exact[b] - shares[b]).cmp(&(exact[a] - shares[a])));
    for &i in order
        .iter()
        .take(units.to_usize().ok_or(ArithError::Overflow)?)
    {
        shares[i] = add(shares[i], unit)?;
    }
    Ok(shares)
}

/// The value of an operation over the values of its arguments.
pub(crate) fn apply(op: &Op, args: &[Decimal]) -> Result<Decimal> {
    let all = || args.iter().copied();
    match (op, args) {
        (Op::Add, [a, b]) => add(*a, *b),
        (Op::Sub, [a, b]) => sub(*a, *b),
        (Op::Mul, [a, b]) => mul(*a, *b),
        (Op::Div, [a, b]) => div(*a, *b),
        (Op::Min, _) => min(all()),
        (Op::Max, _) => max(all()),
        (Op::Sum, _) => sum(all()),
        (Op::Neg, [a]) => Ok(-*a),
        (Op::Round { scale, mode }, [a]) => Ok(round(*a, *scale, *mode)),
        (Op::Allocate { index, scale }, [total, weights @ ..]) => {
            allocate(*total, weights, *scale)?
                .get(*index)
                .copied()
                .ok_or(ArithError::Arity)
        }
        _ => Err(ArithError::Arity),
    }
}
