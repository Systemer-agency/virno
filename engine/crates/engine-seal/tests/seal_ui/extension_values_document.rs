//! `Extension::values` gives the values that the API shows instead of the stored ones; a card has
//! them, a document does not. The methods of `Values` exist only for a card target (`Of<K>`), so an
//! extension of documents sets no value, instead of raising an internal error when the view of a
//! document gives one.
use engine::extension::{Draft, Extension, Read, Values};
use engine::prelude::*;
use engine::typed::{ByCap, DocFields, NoTables};

#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct Note {
    #[field(label = "Примітка")]
    pub note: Option<String>,
}

impl Extension for Note {
    type On = ByCap<engine::caps::refs::MoneyPaymentBankDoc>;
    type Fields = Self;
    type Tables = NoTables;

    fn values(
        _r: &dyn PostingReads,
        _on: &Read<Self>,
        _ext: &Draft<Self>,
        out: &mut Values<Self>,
    ) -> Result<()> {
        out.value(Self::F.note, json!("обчислено"));
        Ok(())
    }
}

fn main() {}
