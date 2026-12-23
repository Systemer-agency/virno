//! A module tries to reach the raw write API of the books, or to make up a recorder from its parts,
//! through the test harness. `engine::testing::raw` and `engine::testing::recorder` exist only with
//! the test features: the tests use them to set up and break the books on purpose.
use engine::prelude::*;

fn escape(ctx: &mut WriteCtx<'_>, doc: &Document, m: &RegMovement) -> Result<()> {
    let rec = engine::testing::recorder(doc.id, doc.org, doc.moment());
    engine::testing::raw(ctx).insert_movement(&rec, "primary", m)?;
    Ok(())
}

fn main() {
    let _ = escape;
}
