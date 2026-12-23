//! The employee on the money documents and the advance report of other modules (the bank and cash
//! receipts and payments, «Авансовий звіт»): the soft condition «працює на дату документа» of the
//! personnel records (an advance holder returns the money and a dismissed employee is paid after
//! the dismissal, ст. 116 КЗпП). The module names no type of another module: there is one extension
//! per capability, registered once for each (`crate::hr::extensions::register_choices`), and a type
//! of a module outside the build gets nothing.

use std::marker::PhantomData;

use engine::ChoiceContextKey;
use engine::extension::{ExtDecl, Extension};
use engine::typed::{ByCap, CapKind, NoFields, NoTables};

use crate::hr::documents::common::PersonFields;
use crate::hr::model::choice::{EMPLOYED_ON, EMPLOYED_ON_DOC_DATE, by_context};

/// Filters the employee choice in every document type with the capability `C` by employment on the
/// date of the document.
pub struct EmployedOnDocDate<C>(PhantomData<fn() -> C>);

impl<C: CapKind> Extension for EmployedOnDocDate<C> {
    type On = ByCap<C>;
    type Fields = NoFields;
    type Tables = NoTables;

    fn declare(d: &mut ExtDecl<'_, Self>) {
        d.choice(
            PersonFields::F.employee.name(),
            by_context(&EMPLOYED_ON, ChoiceContextKey::Date)
                .soft()
                .message(EMPLOYED_ON_DOC_DATE),
        );
    }
}
