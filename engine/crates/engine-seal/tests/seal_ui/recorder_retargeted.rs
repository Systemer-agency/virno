//! A module takes the recorder of a document and moves it to another organization
//! (or another document). The fields of `Recorder` are the engine's: a module reads them
//! (`id()`, `org()`, `moment()`) and changes only the moment of the rows (`at`).
use engine::prelude::*;

fn retarget(doc: &Document, other: Id) -> Recorder {
    let mut rec = Recorder::of(doc);
    rec.org = other;
    rec.id = other;
    rec
}

fn main() {
    let _ = retarget;
}
