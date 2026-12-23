//! `Extension::after` gets the write context of a use case without the raw API of the books: it
//! writes its own tables, information records and cards, never a movement or an entry of another
//! module's document.
use engine::extension::{Draft, Event, Extension, Read};
use engine::prelude::*;
use engine::typed::{ByCap, NoFields, NoTables};

struct WritesTheBooks;

impl Extension for WritesTheBooks {
    type On = ByCap<engine::caps::refs::MoneyPaymentBankDoc>;
    type Fields = NoFields;
    type Tables = NoTables;

    fn after(tx: &mut WriteCtx<'_>, on: &Read<Self>, _ext: &Draft<Self>, _e: Event) -> Result<()> {
        let rec = Recorder::of(&on.doc);
        tx.insert_movement(&rec, "primary", &RegMovement::receipt("stock"))?;
        tx.write_movements(&rec, "primary", MovementSet::new())?;
        Ok(())
    }
}

fn main() {}
