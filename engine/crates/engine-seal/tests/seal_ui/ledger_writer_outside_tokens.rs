//! The writer of the books opens only with a token from its closed list: the posting pipeline, the
//! derived writer, the trial of a closing step, the ledger's own writers. A module can neither mint
//! one nor bring its own, and the ways into the writer belong to the engine.
use engine::platform::ledger::writer::LedgerCap;

struct Mine;
impl LedgerCap for Mine {}

fn write(ctx: &mut engine::WriteCtx<'_>) {
    let _ = ctx.ledger(&engine::platform::ledger::derived::DerivedCap(()));
    let _ = ctx.ledger(&engine::platform::ledger::writer::BooksCap::new());
    let _ = ctx.ledger(&Mine);
}

fn main() {
    let _ = write;
}
