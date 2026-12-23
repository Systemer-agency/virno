//! «Only its own fields» of an extension rests on the owner `O` of
//! `FieldId<T, O>`, and the owner was whatever the caller named — `FieldId::<T, Own>::new` made a
//! field of the card of the core («address») an identifier of the extension's own structure, so
//! `ExtRow::write` wrote the owner's field past `FILLS`. A field made by hand has no owner
//! (`FieldId::new` → `AnyOwner`); only the derives give one (`of_derive`, which the xtask
//! `module-api` forbids in a module).
use engine::extension::{ExtRow, Extension, Of, Read};
use engine::kinds::Counterparty;
use engine::prelude::*;
use engine::typed::{CatalogFields, FieldId, NoTables, TableId};

#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct Own {
    #[field(label = "Своє")]
    pub own: Option<String>,
}

struct OnCounterparty;

impl Extension for OnCounterparty {
    type On = Of<Counterparty>;
    type Fields = Own;
    type Tables = NoTables;

    fn fill(_r: &dyn PostingReads, _on: &Read<Self>, ext: &mut ExtRow<'_, Self>) -> Result<()> {
        // The owner's field «address» as a field of `Own`.
        let forged: FieldId<String, Own> = FieldId::new("address", || "Адреса");
        ext.write(forged, "вул. Хрещатик, 1".to_string());
        // A table part of the extension's own, made by hand.
        let lines: TableId<Row, NoTables> = TableId::new("lines", || "Рядки");
        let _rows = ext.rows(lines);
        Ok(())
    }
}

fn main() {}
