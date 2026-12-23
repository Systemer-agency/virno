//! Recommendation 9 of the analysis of the new API (fu-extension): an extension writes and blocks
//! only on its own fields, and the compiler holds it — `Checks::error`, `Checks::error_in` and
//! `ExtRow::write` / `read` / `unset` / `blank_at` take the identifiers of `E::Fields` (the owner
//! `O` of `FieldId<T, O>`) and of the rows of `E::Tables`, so a field of the card of the core, of
//! another extension or of another structure does not compile (before: an internal error at the
//! call, when the hook ran).
use engine::core_catalogs::CounterpartyData;
use engine::extension::{Checks, Draft, ExtRow, Extension, Of, Phase, Read};
use engine::kinds::Counterparty;
use engine::prelude::*;
use engine::typed::{CatalogFields, DocFields, DocTables, NoTables};

#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct Own {
    #[field(label = "Своє")]
    pub own: Option<String>,
}

#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct Other {
    #[field(label = "Чуже")]
    pub other: Option<String>,
}

#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct Line {
    #[field(label = "Рядок")]
    pub text: Option<String>,
}

#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct OtherTables {
    #[table(label = "Чужі рядки")]
    pub lines: Vec<Line>,
}

struct OnCounterparty;

impl Extension for OnCounterparty {
    type On = Of<Counterparty>;
    type Fields = Own;
    type Tables = NoTables;

    fn fill(_r: &dyn PostingReads, _on: &Read<Self>, ext: &mut ExtRow<'_, Self>) -> Result<()> {
        // A field of the core's card: that calls for a derived field of the module, not a write.
        ext.write(CounterpartyData::F.address, "вул. Хрещатик, 1".to_string());
        // A field of another structure.
        ext.unset(Other::F.other);
        Ok(())
    }

    fn check(
        _r: &dyn engine::BoundedReads,
        _on: &Read<Self>,
        _ext: &Draft<Self>,
        _phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        // A field of another structure.
        out.error(Other::F.other, "помилка");
        // A table that is not of the extension.
        out.error_in(OtherTables::F.lines, 0, Line::F.text, "помилка");
        Ok(())
    }
}

fn main() {}
