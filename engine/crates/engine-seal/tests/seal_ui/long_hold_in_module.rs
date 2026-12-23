//! The long holds of the writer are a closed list of the core: a month of the closing, the setup of
//! an organization, a part of the demo data. Module code cannot name one: not through the constants
//! of the core, not by making one, not by taking one out of the list of the classes (a long write
//! is a `Job`), not through the class of the demo data (its jobs declare a step, and the engine
//! widens a step that ran a part of a template), and not by its code at run time.
use engine::prelude::*;
use engine::usecase::{Access, Command, Hold, LongHold, WriteEffect};

struct Recount;

impl Command for Recount {
    const NAME: &'static str = "shop.recount";
    const DESCRIPTION: &'static str = "Перерахувати все";
    const ACCESS: Access = Access::Public;
    const EFFECT: WriteEffect = WriteEffect::Data;
    const HOLD: Hold = Hold::Long(LongHold::MONTH_CLOSING);
    type Input = NoInput;
    type Output = bool;

    fn execute(&self, _input: NoInput, _ctx: &mut WriteCtx<'_>) -> Result<bool> {
        Ok(true)
    }
}

fn made() -> Hold {
    Hold::Long(LongHold(Default::default()))
}

/// The list of the classes is the engine's too (`Hold::ALL[2]` was a month of
/// the closing).
const LISTED: Hold = Hold::ALL[2];

/// The engine exposes no public constant for the class of the demo data steps: with one, any module
/// could declare that class.
const DEMO: Hold = engine::platform::demo::STEP_HOLD;

/// The class by its code is a helper of the tests only (`engine/test-stubs`).
fn coded() -> Option<Hold> {
    Hold::of_code("LONG_DEMO_PART")
}

fn main() {
    let _ = (made, LISTED, DEMO, coded);
}
