//! The category of the enterprise for a year is made only by
//! `engine::year_frame::category::of_year` (the port `CategoryOfYear`): a reader that «looks at the
//! card itself» cannot make one.
use engine::year_frame::{CategoryAnswer, YearCategory};

fn forge() -> YearCategory {
    YearCategory(CategoryAnswer {
        category: None,
        source: None,
        framework: None,
    })
}

fn main() {
    let _ = forge;
}
