//! The warnings for a FOP when money is received (`Cap::MoneyReceipt` of a bank account and of a
//! cash desk): two generic extensions without fields, registered once per capability (scenario
//! `fop/receipt-warnings-by-capability`). They are only warnings and never block saving or posting.
//! The activity outside the register is checked in the form (`check(Phase::Edit)`, on the receipt's
//! own rows), and the annual limit on posting (`check_books`).

use std::marker::PhantomData;

use engine::extension::{Checks, Draft, Extension, Phase, Read};
use engine::prelude::*;
use engine::typed::{ByCap, CapKind, NoFields, NoTables};

/// Adds the notices of `rows` to `out` (their paths are those of the header of the receipt).
fn warn<E: Extension>(out: &mut Checks<E>, rows: Vec<engine::notice::Notice>) {
    for n in rows {
        out.notice(n);
    }
}

/// The income of the receipt brings the income from 1 January over the limit of the group, or to
/// 90 % of it (п. 291.4, 293.4, 293.5, пп. 298.2.3 ПКУ):
/// `crate::queries::limit::receipt_warnings`.
pub struct IncomeLimitWarning<C>(PhantomData<fn() -> C>);

impl<C: CapKind> Extension for IncomeLimitWarning<C> {
    type On = ByCap<C>;
    type Fields = NoFields;
    type Tables = NoTables;

    /// The income of the year sums the receipts of the year (other documents): a warning of the
    /// posting, not of the form.
    fn check_books(
        r: &dyn PostingReads,
        on: &Read<Self>,
        _ext: &Draft<Self>,
        phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        if phase != Phase::Commit {
            return Ok(());
        }
        warn(out, crate::queries::limit::receipt_warnings(r, &on.doc)?);
        Ok(())
    }
}

/// Warns that the income on a receipt of a FOP of the 3rd group comes from an activity outside the
/// register of single tax payers: the rate stays the group's, and the transition is mandatory
/// (пп. 2 п. 293.4, пп. 7 пп. 298.2.3 ПКУ). See `crate::queries::activity`.
pub struct OutsideRegisterWarning<C>(PhantomData<fn() -> C>);

impl<C: CapKind> Extension for OutsideRegisterWarning<C> {
    type On = ByCap<C>;
    type Fields = NoFields;
    type Tables = NoTables;

    fn check(
        r: &dyn engine::BoundedReads,
        on: &Read<Self>,
        _ext: &Draft<Self>,
        phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {
                warn(
                    out,
                    crate::queries::activity::outside_register_warnings(r, &on.doc)?,
                );
                Ok(())
            }
            Phase::Commit | Phase::Withdraw => Ok(()),
        }
    }
}
