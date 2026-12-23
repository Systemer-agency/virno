//! The HR data of the natural person (`person`, a core catalog). The fields and tables of the
//! extension join the metadata of `person` (generic form, versions, diffs), the checks of the
//! extension reject the card, and the age of the e-ВОД is a warning. The fields, the tables and the
//! checks are in `crate::hr::model::catalogs::person`.

use engine::extension::{Checks, Draft, Extension, Of, Phase, Read};
use engine::people::person::Person;
use engine::prelude::*;

use crate::hr::model::catalogs::person::{PersonHr, PersonTables, check};
use crate::model::settings::VOD_DATE_GAP_WARNING_MONTHS;

/// The personnel records' fields and tables at the end of a person's card.
impl Extension for PersonHr {
    type On = Of<Person>;
    type Fields = Self;
    type Tables = PersonTables;

    /// Checks the military registration and tenure rows: errors when the card is saved, a warning
    /// in every response.
    fn check(
        r: &dyn engine::BoundedReads,
        on: &Read<Self>,
        _ext: &Draft<Self>,
        _phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        check(&on.item, VOD_DATE_GAP_WARNING_MONTHS.get_in_check(r)?, out);
        Ok(())
    }
}
