//! The invariants of a document (`DocInvariants::check_reads`) and a factory «на підставі»
//! (`FromBasis::from_basis`) read through `&dyn PostingReads`. It has no connection to write with,
//! and the read context behind it is the engine's (`posting::read_ctx` is private), so a write from
//! these hooks does not compile.
use engine::prelude::*;
use engine::typed::*;

engine::document_kind!(Act = "seal_act");

#[derive(DocFields, Debug, Clone, PartialEq)]
struct ActHeader {
    #[field(label = "Примітка")]
    note: Option<String>,
}

#[derive(DocTables, Debug, Clone, PartialEq)]
struct ActTables {}

engine::typed_document!(Act => header = ActHeader, tables = ActTables);

impl DocInvariants for Act {
    type Reading = DocDraft<Act>;
    fn check_reads(
        _doc: &DocDraft<Act>,
        r: &dyn PostingReads,
        _errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        r.conn().execute("INSERT INTO seal_data (v) VALUES ('x')", [])?;
        let ctx = engine::posting::read_ctx(r);
        ctx.conn().execute("INSERT INTO seal_data (v) VALUES ('y')", [])?;
        Ok(())
    }
}

impl FromBasis<Act> for Act {
    fn from_basis(
        _basis: &DocDraft<Act>,
        taken: &Taken,
        r: &dyn engine::InteractiveReads,
        _doc: &mut Document,
    ) -> Result<Remainder<()>> {
        r.conn().execute("INSERT INTO seal_data (v) VALUES ('z')", [])?;
        Ok(taken.whole())
    }
}

fn main() {}
