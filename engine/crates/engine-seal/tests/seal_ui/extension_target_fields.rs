//! `GUARDS` and `FILLS` name fields of the target's form (`TargetField<E::On>`: a field of the
//! owner, a field of another extension of the same target, the standard code of a card), and
//! `MOVES` names the registers by the types of their records (`RegisterKey`), not by strings. A
//! field of another catalog, the code of a document and a register named by its code do not
//! compile.
use engine::core_catalogs::CounterpartyData;
use engine::extension::{Checks, Draft, Extension, Of, Phase, Read, RegisterKey, TargetField};
use engine::people::person::Person;
use engine::prelude::*;
use engine::typed::{ByCap, NoFields, NoTables};

struct OnPerson;

impl Extension for OnPerson {
    type On = Of<Person>;
    type Fields = NoFields;
    type Tables = NoTables;
    // A field of another catalog of the core.
    const GUARDS: &'static [TargetField<Of<Person>>] =
        &[TargetField::owner(CounterpartyData::F.address)];
    // A register named by its code.
    const MOVES: &'static [RegisterKey] = &["stock"];

    fn check(
        _r: &dyn engine::BoundedReads,
        _on: &Read<Self>,
        _ext: &Draft<Self>,
        _phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        // A guard named by a string (`PersonData::F.passport` compiles; whether it is in `GUARDS`,
        // the engine checks at the call).
        out.error_on("passport", "помилка");
        Ok(())
    }
}

struct OnPayment;

impl Extension for OnPayment {
    type On = ByCap<engine::caps::refs::MoneyPaymentBankDoc>;
    type Fields = NoFields;
    type Tables = NoTables;
    // Only a card has the standard code.
    const FILLS: &'static [TargetField<Self::On>] = &[TargetField::CODE];
}

fn main() {}
