//! The VAT of a payment is made only by
//! `engine::vat::payment::resolve` (the goods paid for, the advance refunded, the debt of the
//! contract by its rates) — a money document of a module does not take «20 % of the amount» beside
//! the rule.
use engine::vat::payment::{PaidSource, PaidVat};

fn forge(rates: engine::vat::VatRates) -> PaidVat {
    PaidVat {
        source: PaidSource::Debt,
        lines: Vec::new(),
        debt: (engine::prelude::Amount::ZERO, engine::prelude::Amount::ZERO),
        unseen: engine::prelude::Amount::ZERO,
        rate: "20".to_string(),
        rates,
    }
}

fn main() {
    let _ = forge;
}
