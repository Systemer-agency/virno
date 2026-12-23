//! A `Command` says what it changes. `EFFECT` has
//! no default and `WriteEffect` has no variant «nothing»: a method that writes nothing is a
//! `Query`.
use engine::prelude::*;
use engine::usecase::{Access, Command};

struct Save;

impl Command for Save {
    const NAME: &'static str = "shop.save";
    const DESCRIPTION: &'static str = "Записати";
    const ACCESS: Access = Access::Public;
    type Input = NoInput;
    type Output = ();

    fn execute(&self, _input: NoInput, _ctx: &mut WriteCtx<'_>) -> Result<()> {
        Ok(())
    }
}

struct Nothing;

impl Command for Nothing {
    const NAME: &'static str = "shop.nothing";
    const DESCRIPTION: &'static str = "Нічого";
    const ACCESS: Access = Access::Public;
    const EFFECT: engine::usecase::WriteEffect = engine::usecase::WriteEffect::NoChange;
    type Input = NoInput;
    type Output = ();

    fn execute(&self, _input: NoInput, _ctx: &mut WriteCtx<'_>) -> Result<()> {
        Ok(())
    }
}

fn main() {}
