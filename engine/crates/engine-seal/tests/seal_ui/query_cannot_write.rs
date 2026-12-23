//! A `Query` has no write context. Its `execute` gets the reads of its class, so a query that would
//! write (`WriteCtx`, a savepoint, a change) does not compile: the reads of a form give no access
//! to the writer.
use engine::prelude::*;
use engine::usecase::{Access, Query};

struct Peek;

impl Query for Peek {
    const NAME: &'static str = "shop.peek";
    const DESCRIPTION: &'static str = "Подивитися";
    const ACCESS: Access = Access::Public;
    type Speed = engine::usecase::Fast;
    type Input = NoInput;
    type Output = bool;

    fn execute<'c>(&self, _input: NoInput, ctx: &'c dyn engine::InteractiveReads) -> Result<bool> {
        ctx.notify(engine::audit::AuditEntity::Catalog, "x", "SAVED");
        Ok(true)
    }
}

fn main() {}
