//! The module's pure rules: no context, no database, unit tests next to the code. The document and
//! the print form call them.
//!
//! * [`Operation`]: whether, in a safekeeping operation, the custodian accepts the values (Дт 023,
//!   ЦКУ ст. 936) or gives them back to the owner (Кт 023, ЦКУ ст. 949);
//! * [`line_amount`]: the value of a line at the price of the act (Інструкція № 291, рах. 02: the
//!   values are kept at the prices of the contracts and of the acceptance acts).

use engine::typed::FieldEnum;
use kernel::{Amount, Price, Qty};

/// The kind of safekeeping operation, the value of the field `kind` (codes in `UPPER_SNAKE`).
/// `#[derive(FieldEnum)]` derives the codes, the labels, `parse`, `ALL` and `OPTIONS` (the choices
/// on the form) from one declaration. A `match` on it lists every kind, with no `_ =>`, so a new
/// kind does not compile until every match handles it.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    /// «Прийняття на зберігання» (ЦКУ ст. 936).
    #[value(code = "RECEIPT", label = "Прийняття на зберігання")]
    Receipt,
    /// «Повернення поклажодавцю» (ЦКУ ст. 949).
    #[value(code = "RETURN", label = "Повернення поклажодавцю")]
    Return,
}

impl Operation {
    /// The sign of the register movement: `+1` when the values come in, `-1` when they leave.
    pub fn sign(self) -> i8 {
        match self {
            Operation::Receipt => 1,
            Operation::Return => -1,
        }
    }
}

/// The value of a line: quantity × the price in the act, rounded to kopecks (half away from zero,
/// like every amount in the kernel).
pub fn line_amount(qty: Qty, price: Price) -> Amount {
    price * qty
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(s: &str) -> Qty {
        s.parse().unwrap()
    }

    fn p(s: &str) -> Price {
        s.parse().unwrap()
    }

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn a_line_is_quantity_times_price_in_kopecks() {
        // 12 000 × 8,50 = 102 000,00
        assert_eq!(line_amount(q("12000"), p("8.50")), a("102000.00"));
        // 400 × 6,25 = 2 500,00
        assert_eq!(line_amount(q("400"), p("6.25")), a("2500.00"));
        // 0,333 × 1,5 = 0,4995 → 0,50 (half away from zero)
        assert_eq!(line_amount(q("0.333"), p("1.5")), a("0.50"));
    }

    #[test]
    fn the_kinds_have_codes_labels_and_signs() {
        for o in Operation::ALL {
            assert_eq!(Operation::parse(o.code()), Some(*o));
        }
        assert_eq!(Operation::parse(""), None);
        assert_eq!(Operation::Receipt.sign(), 1);
        assert_eq!(Operation::Return.sign(), -1);
        assert_eq!(
            Operation::OPTIONS,
            [
                ("RECEIPT", "Прийняття на зберігання"),
                ("RETURN", "Повернення поклажодавцю")
            ]
        );
    }
}
