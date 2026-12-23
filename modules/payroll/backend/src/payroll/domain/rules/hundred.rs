//! The constant 100 of a trace, the divisor in every «… / 100» of the rules (a percent, an index).
//! It is a type, so that dividing by it needs no check at the call site: it neither divides by zero
//! nor overflows (the quotient is smaller than the dividend).

use kernel::trace::{Calc, Unit, Val};
use rust_decimal_macros::dec;

/// The operand 100 of a trace (see the module doc).
#[derive(Debug, Clone)]
pub struct Hundred(Val);

impl Hundred {
    /// The constant 100 named `code` in the trace, of the unit `unit`.
    pub fn new(c: &mut Calc, code: &'static str, unit: Unit) -> Self {
        Hundred(c.constant(code, dec!(100), unit))
    }

    /// The operand itself (for the operations other than the division by it).
    pub fn val(&self) -> &Val {
        &self.0
    }

    /// `v / 100`, unrounded.
    #[expect(
        clippy::expect_used,
        reason = "the divisor is the constant 100: no division by zero, and the quotient is \
                  smaller than the dividend, so no overflow"
    )]
    pub fn divide(&self, c: &mut Calc, v: &Val) -> Val {
        c.div(v, &self.0)
            .expect("a division by the constant 100 always succeeds")
    }
}
