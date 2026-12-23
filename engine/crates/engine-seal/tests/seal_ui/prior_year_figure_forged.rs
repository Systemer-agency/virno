//! Only the port `PriorYear` (`engine::year_frame::prior_year::figure`) makes a figure of the
//! previous year with its source: a step that «looks the previous year up itself» cannot make one
//! with a source of its choice.
use engine::year_frame::PriorYearFigure;
use kernel::{Amount, Sourced};

fn forge() -> PriorYearFigure {
    PriorYearFigure(Sourced::from_ledger(Amount::ZERO))
}

fn main() {
    let _ = forge;
}
