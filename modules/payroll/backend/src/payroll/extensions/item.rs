//! The Дія Сіті kind of activity on the core items (ч. 4 ст. 5 Закону № 1667-IX; the share of the
//! qualified income, `crate::payroll::queries::diia::qualified`): the field and, in a database with
//! a resident organization, the warning about a saved item that lacks it
//! (`crate::payroll::model::catalogs::item_diia`).

use engine::extension::{Checks, Draft, Extension, Of, Phase, Read, States};
use engine::kinds::Item;
use engine::prelude::*;
use engine::typed::NoTables;

use crate::payroll::model::catalogs::item_diia;
use crate::payroll::queries::diia::qualified::DiiaActivityOfItem;

/// «Дія Сіті: вид діяльності» at the end of an item card.
impl Extension for DiiaActivityOfItem {
    type On = Of<Item>;
    type Fields = Self;
    type Tables = NoTables;

    /// The warning about an item without the kind of activity when the database has a resident (the
    /// organizations of the database are a bounded read).
    fn check(
        r: &dyn engine::BoundedReads,
        on: &Read<Self>,
        _ext: &Draft<Self>,
        phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        match phase {
            Phase::Edit => item_diia::warnings(r, &on.item, out),
            Phase::Commit | Phase::Withdraw => Ok(()),
        }
    }

    fn states(
        r: &dyn engine::BoundedReads,
        on: &Read<Self>,
        _ext: &Draft<Self>,
        out: &mut States<Self>,
    ) -> Result<()> {
        item_diia::field_states(r, &on.item, out)
    }
}
