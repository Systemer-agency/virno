//! `Extension::contribute` adds to the posting of another module's document only movements of its
//! own module's registers (`Moves`): there is no method for a ledger entry, and the owner's
//! movement set is out of reach.
use engine::extension::{Draft, Extension, Moves, Read};
use engine::prelude::*;
use engine::typed::{ByCap, NoFields, NoTables};

struct PostsToTheLedger;

impl Extension for PostsToTheLedger {
    type On = ByCap<engine::caps::refs::MoneyPaymentBankDoc>;
    type Fields = NoFields;
    type Tables = NoTables;

    fn contribute(
        _r: &PostingCtx<'_>,
        _on: &Read<Self>,
        _ext: &Draft<Self>,
        out: &mut Moves<Self>,
    ) -> Result<()> {
        out.entry(GlEntry::new("92", "631", Amount::from_int(1)));
        out.regs.push(RegMovement::receipt("stock"));
        Ok(())
    }
}

fn main() {}
