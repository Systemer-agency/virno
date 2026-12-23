//! The responsible person of a division (the core catalog `division`): the personnel records add
//! the soft condition «працює зараз», so a dismissed employee stays selectable with a notice.

use engine::ChoiceContextKey;
use engine::core_catalogs::{Division, DivisionData};
use engine::extension::{ExtDecl, Extension, Of};
use engine::typed::{NoFields, NoTables};

use crate::hr::model::choice::{EMPLOYED_NOW, EMPLOYED_ON, by_context};

/// Filters the choice of a division's «Відповідальна особа» by employment.
pub struct ResponsibleEmployed;

impl Extension for ResponsibleEmployed {
    type On = Of<Division>;
    type Fields = NoFields;
    type Tables = NoTables;

    fn declare(d: &mut ExtDecl<'_, Self>) {
        d.choice(
            DivisionData::F.responsible.name(),
            by_context(&EMPLOYED_ON, ChoiceContextKey::Date)
                .soft()
                .message(EMPLOYED_NOW),
        );
    }
}
