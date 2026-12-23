//! A query whose speed depends on its params (`DependsOnParams`) defines that choice in
//! `SpeedOf::speed_of`. Without it, the query has no speed.
use engine::prelude::*;
use engine::usecase::{Access, DependsOnParams, Phase, Query};

struct Signals;

impl Query for Signals {
    const NAME: &'static str = "shop.signals";
    const DESCRIPTION: &'static str = "Показники";
    const ACCESS: Access = Access::Public;
    type Speed = DependsOnParams<Self>;
    type Input = NoInput;
    type Output = bool;

    fn execute<'c>(&self, _input: NoInput, _ctx: &'c Phase<'c>) -> Result<bool> {
        Ok(true)
    }
}

fn main() {}
