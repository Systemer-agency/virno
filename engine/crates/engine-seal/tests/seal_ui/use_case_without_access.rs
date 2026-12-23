//! Every method says who may call it. `ACCESS` of a
//! use case has no default — neither a command nor a query compiles without it — and the
//! transitional `Access::Unset` (only «Адміністратор») is gone with the default: no `Default` of
//! `Access` either.
use engine::prelude::*;
use engine::usecase::Access;

struct Save;

impl Command for Save {
    const NAME: &'static str = "shop.save";
    const DESCRIPTION: &'static str = "Записати";
    const EFFECT: WriteEffect = WriteEffect::Data;
    type Input = NoInput;
    type Output = bool;

    fn execute(&self, _input: NoInput, _ctx: &mut WriteCtx<'_>) -> Result<bool> {
        Ok(true)
    }
}

struct Get;

impl Query for Get {
    const NAME: &'static str = "shop.get";
    const DESCRIPTION: &'static str = "Прочитати";
    type Speed = engine::usecase::Fast;
    type Input = NoInput;
    type Output = bool;

    fn execute(&self, _input: NoInput, _ctx: &dyn engine::InteractiveReads) -> Result<bool> {
        Ok(true)
    }
}

struct Transitional;

impl Query for Transitional {
    const NAME: &'static str = "shop.transitional";
    const DESCRIPTION: &'static str = "Право не оголошено";
    const ACCESS: Access = Access::Unset;
    type Speed = engine::usecase::Fast;
    type Input = NoInput;
    type Output = bool;

    fn execute(&self, _input: NoInput, _ctx: &dyn engine::InteractiveReads) -> Result<bool> {
        Ok(true)
    }
}

fn main() {
    let _ = Access::default();
}
