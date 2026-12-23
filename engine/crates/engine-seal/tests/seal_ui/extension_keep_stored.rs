//! A module's extension never overwrites a filled field of the owner. `ExtRow::keep_stored` puts
//! the stored value back over the value of the request (used for the tax status that the core
//! computes on the card of an organization), so a module with it would silently drop every change
//! the accountant makes to a field of a card of the core. It belongs to the core alone
//! (`pub(crate)`); a module writes no field of the owner (derived fields).
use engine::extension::{ExtRow, Extension, Of, Read, TargetField};
use engine::people::person::{Person, PersonData};
use engine::prelude::*;
use engine::typed::{NoFields, NoTables};

struct KeepsPhone;

impl Extension for KeepsPhone {
    type On = Of<Person>;
    type Fields = NoFields;
    type Tables = NoTables;
    const FILLS: &'static [TargetField<Of<Person>>] = &[TargetField::owner(PersonData::F.phone)];

    fn fill(r: &dyn PostingReads, _on: &Read<Self>, ext: &mut ExtRow<'_, Self>) -> Result<()> {
        ext.keep_stored(r, PersonData::F.phone)
    }
}

fn main() {}
