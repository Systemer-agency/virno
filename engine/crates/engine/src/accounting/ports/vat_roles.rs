//! The port for the roles of VAT entries that a module declares for its own documents and
//! calculators ([`crate::accounting::vat::role`]). It covers the cases where the shape of an entry
//! alone does not tell its role or the period of the return it belongs to: a tax invoice of type 14
//! books its liability Дт 644 Кт 641 (the shape of a decrease of the credit); the credit of a tax
//! invoice of type 14 registered in time belongs to the month it was drawn up (ПКУ п. 198.2), and a
//! registered decreasing adjustment to its own month; line 15 of the accountant's statement is an
//! adjustment of the credit. Without a provider every entry takes the role of its shape.

use crate::accounting::vat::role::VatPosting;
use crate::error::Result;
use crate::platform::document::Document;
use crate::platform::ledger::gl::StoredGlEntry;
use crate::posting::PostingReads;

/// The roles of the VAT entries of a module's documents and calculators.
#[engine_macros::scoped]
pub trait VatPostingRoles: Send + Sync {
    /// The role and the period of the entry `entry` of the document `doc` (its recorder; `None` for
    /// a recorder that is not a document). Returns `None` if the entry is not the module's, or if
    /// its shape tells its role ([`crate::accounting::vat::role::of_shape`]) and its date tells its
    /// period.
    fn role(
        &self,
        ctx: &dyn PostingReads,
        doc: Option<&Document>,
        entry: &StoredGlEntry,
    ) -> Result<Option<VatPosting>>;
}
