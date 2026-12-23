//! The orchestrator runs only an `Applicable` closing step, and only
//! `engine::closing::applicability::decide` makes one, from the profile of the organization on the
//! last day of the month. A module cannot make a step applicable by itself: the fields are private
//! (the run itself, `run_step`, belongs to the engine and takes only an `Applicable`).
use engine::closing::applicability::Applicable;
use engine::prelude::*;

fn forged(step: &dyn ClosingStep) -> Applicable<'_> {
    Applicable {
        step,
        by_data: None,
    }
}

fn main() {}
