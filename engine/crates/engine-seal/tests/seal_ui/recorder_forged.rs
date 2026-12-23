//! A module tries to make up the recorder of the rows it writes. The rows take their organization
//! from the recorder, not from the document, so a recorder with another organization books the rows
//! of a document into the books of another organization. The fields of `Recorder` are the engine's;
//! a module takes the recorder of a document it has read (`Recorder::of`, `at` for another moment),
//! of a stored movement or of a stored costing request.
use engine::prelude::*;

fn forge(doc: &Document, other: Id) -> Recorder {
    Recorder {
        id: doc.id,
        org: other,
        moment: doc.moment(),
    }
}

fn main() {
    let _ = forge;
}
