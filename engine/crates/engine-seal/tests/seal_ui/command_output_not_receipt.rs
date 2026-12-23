//! The output of a `Command` is a receipt, one of a closed set of small types. A JSON value, a text
//! or a document is not one: `respond` builds the full response after the commit. For a composite
//! receipt, see `receipt_field_not_receipt`.
use engine::prelude::*;
use engine::usecase::{Access, Command, WriteEffect};

struct Save;

impl Command for Save {
    const NAME: &'static str = "shop.save";
    const DESCRIPTION: &'static str = "Записати";
    const ACCESS: Access = Access::Public;
    const EFFECT: WriteEffect = WriteEffect::Data;
    type Input = NoInput;
    type Output = String;

    fn execute(&self, _input: NoInput, _ctx: &mut WriteCtx<'_>) -> Result<String> {
        Ok(String::new())
    }
}

fn main() {}
