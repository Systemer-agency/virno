//! The consumption of a trip against its norm (the accounting policy `fuel.writeoffMethod`):
//!
//! * `ACTUAL` — the driver enters the fuel left on return; the consumption is the fuel on
//!   departure + refuelled − left;
//! * `NORM` — the consumption is the norm; the fuel left is computed (the real balance is found by
//!   measuring the tank, an inventory count).
//!
//! The part above the norm or the saving is shown only with a norm in force and a consumption that
//! is not negative (more fuel left than there was is an error of the form).

use engine::prelude::*;

use crate::model::policy::WriteoffMethod;

/// What a waybill consumed against its norm.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Consumption {
    /// The fuel left on return: entered (`ACTUAL`) or computed (`NORM`).
    pub fuel_in: Option<Qty>,
    /// The consumption; `None` while the fuel left is not entered.
    pub actual: Option<Qty>,
    /// Above the norm.
    pub over: Qty,
    /// The saving against the norm.
    pub economy: Qty,
}

/// The consumption by `method`. `available` is the fuel on departure + refuelled, `norm` is the
/// norm of the trip (`has_norm`: a norm order is in force), `entered` is the fuel left that the
/// driver entered (`ACTUAL` only).
pub fn of(
    method: WriteoffMethod,
    available: Qty,
    norm: Qty,
    has_norm: bool,
    entered: Option<Qty>,
) -> Consumption {
    let (fuel_in, actual) = match method {
        WriteoffMethod::Basis => (Some(available - norm), Some(norm)),
        WriteoffMethod::Actual => (entered, entered.map(|f| available - f)),
    };
    let mut out = Consumption {
        fuel_in,
        actual,
        ..Default::default()
    };
    if let Some(a) = actual
        && has_norm
        && !a.is_negative()
    {
        if a > norm {
            out.over = a - norm;
        } else {
            out.economy = norm - a;
        }
    }
    out
}

/// The part of a consumption written off within the norm: the consumption, at most the norm.
pub fn within_norm(actual: Qty, norm: Qty) -> Qty {
    if actual > norm { norm } else { actual }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(s: &str) -> Qty {
        s.parse().unwrap()
    }

    #[test]
    fn actual_consumption_above_the_norm_and_the_saving() {
        // Departure 20 + refuelled 50 = 70; left 40,5 → consumption 29,5; norm 25,44 → above 4,06.
        let k = of(
            WriteoffMethod::Actual,
            q("70"),
            q("25.44"),
            true,
            Some(q("40.5")),
        );
        assert_eq!(k.fuel_in, Some(q("40.5")));
        assert_eq!(k.actual, Some(q("29.5")));
        assert_eq!((k.over, k.economy), (q("4.06"), Qty::ZERO));
        // Left 50 → consumption 20; the saving 5,44.
        let k = of(
            WriteoffMethod::Actual,
            q("70"),
            q("25.44"),
            true,
            Some(q("50")),
        );
        assert_eq!((k.over, k.economy), (Qty::ZERO, q("5.44")));
        // The fuel left is not entered yet, so there is no consumption and nothing above the norm.
        let k = of(WriteoffMethod::Actual, q("70"), q("25.44"), true, None);
        assert_eq!(k, Consumption::default());
    }

    #[test]
    fn norm_method_computes_the_fuel_left() {
        let k = of(
            WriteoffMethod::Basis,
            q("70"),
            q("25.44"),
            true,
            Some(q("1")),
        );
        assert_eq!(k.fuel_in, Some(q("44.56")));
        assert_eq!(k.actual, Some(q("25.44")));
        assert_eq!((k.over, k.economy), (Qty::ZERO, Qty::ZERO));
    }

    #[test]
    fn negative_consumption_or_no_norm_shows_neither_part() {
        // More fuel left than there was.
        let k = of(
            WriteoffMethod::Actual,
            q("70"),
            q("25.44"),
            true,
            Some(q("80")),
        );
        assert_eq!(k.actual, Some(q("-10")));
        assert_eq!((k.over, k.economy), (Qty::ZERO, Qty::ZERO));
        // No norm order in force.
        let k = of(
            WriteoffMethod::Actual,
            q("70"),
            Qty::ZERO,
            false,
            Some(q("40")),
        );
        assert_eq!(k.actual, Some(q("30")));
        assert_eq!((k.over, k.economy), (Qty::ZERO, Qty::ZERO));
    }

    #[test]
    fn within_the_norm_is_at_most_the_norm() {
        assert_eq!(within_norm(q("29.5"), q("25.44")), q("25.44"));
        assert_eq!(within_norm(q("20"), q("25.44")), q("20"));
    }
}
