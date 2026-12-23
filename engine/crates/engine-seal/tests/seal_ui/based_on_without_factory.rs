//! `.based_on::<B>()` of a typed document needs its factory «на підставі»
//! (`impl FromBasis<B> for K`); the error message names the missing one and how to name a base
//! document of another module.
use engine::app::TypedDocDecl;
use engine::core_docs::{ManualOperation, OpeningBalance};

fn declare(d: TypedDocDecl<'_, ManualOperation>) {
    d.based_on::<OpeningBalance>();
}

fn main() {
    let _ = declare;
}
