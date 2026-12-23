//! The invariants of «Списання з банківського рахунку» on its structure
//! (`engine::typed::DocInvariants`): the type's own check beyond those the four money documents
//! share (`money_common::validate`), namely the purpose of the payment instruction. The pipeline
//! runs them on posting right after the shared checks, with every error at once (1001).

use engine::prelude::*;
use engine::typed::{DocDraft, DocInvariants};

use super::model::BankPayment;
use crate::documents::money_common::model::BankRequisites;

/// The document is read as a draft, so that the purpose is reported together with the generic
/// errors (a blank amount and a blank purpose at once), just as the shared checks report theirs.
impl DocInvariants for BankPayment {
    type Reading = DocDraft<BankPayment>;

    fn check_reads(
        doc: &Self::Reading,
        _ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        // The shared checks report a blank operation, or one the type does not have, and stop
        // there.
        if doc.header.operation.is_none() {
            return Ok(());
        }
        // The operations without a default purpose («Інше списання») or without the data it is
        // built from (`purpose::fill_purpose`).
        if doc.header.requisites.purpose.is_none() {
            errors.push(BankRequisites::F.purpose.error(
                "Заповніть призначення платежу: без нього банк не прийме платіжну інструкцію",
            ));
        }
        Ok(())
    }
}
