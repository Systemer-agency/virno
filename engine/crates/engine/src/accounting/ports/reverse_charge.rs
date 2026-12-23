//! The port for the status of the tax invoice of type 14 for a document on a nonresident's services
//! (п. 187.1, 208.2 ПКУ). It gives one answer to both the menu «На підставі» of the VAT module and
//! the warning on another module's document (a purchase of the services, `mod-trade`), so the
//! warning does not tell the user to draw up a tax invoice of type 14 that the menu rejects (an act
//! within a prepayment already taxed, or an act whose first event was an earlier payment without
//! its tax invoice).

use crate::error::Result;
use crate::platform::document::Document;
use crate::posting::PostingReads;

/// Whether a tax invoice of type 14 may be drawn up «на підставі» a document.
#[engine_macros::scoped]
pub trait ReverseChargeStatus: Send + Sync {
    /// Why no tax invoice of type 14 is drawn up «на підставі» `src` (a purchase of a nonresident's
    /// services or a payment to the nonresident): one is drawn up on it already; the document does
    /// not raise the first event of the contract (the answer names the earlier document to draw it
    /// up on, if there is one); or the services are supplied abroad. `None` if one may be drawn up.
    fn refusal(&self, ctx: &dyn PostingReads, src: &Document) -> Result<Option<String>>;
}
