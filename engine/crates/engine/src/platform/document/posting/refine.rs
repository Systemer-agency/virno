//! Refinements of a posting's movements: functions that a layer above the platform registers to
//! finish the movements every document type builds (`PostingCtx::build`, after `post` and the
//! movements of the extensions), so that one rule of the books holds for every writer without each
//! of them repeating it. An example is the analytics of settlements by an invoice for payment
//! (`accounting::settlements::invoice`). A refinement runs inside the read-only window of `post`:
//! it only reads, and changes nothing but the set.

use std::sync::Arc;

use crate::app::AppBuilder;
use crate::error::Result;
use crate::platform::document::posting::PostingReads;
use crate::platform::document::{Document, MovementSet};

/// A refinement of the movements of a posting.
pub(crate) type RefineFn =
    Arc<dyn Fn(&dyn PostingReads, &Document, &mut MovementSet) -> Result<()> + Send + Sync>;

/// The registered refinements (an extension slot of the application), in registration order.
#[derive(Default)]
pub(crate) struct PostingRefinements(pub(crate) Vec<RefineFn>);

/// Registration of a refinement of the movements of a posting (`app.posting_refinement(…)`).
pub(crate) trait PostingRefineExt {
    fn posting_refinement<F>(&mut self, refine: F) -> &mut Self
    where
        F: Fn(&dyn PostingReads, &Document, &mut MovementSet) -> Result<()> + Send + Sync + 'static;
}

impl PostingRefineExt for AppBuilder {
    fn posting_refinement<F>(&mut self, refine: F) -> &mut Self
    where
        F: Fn(&dyn PostingReads, &Document, &mut MovementSet) -> Result<()> + Send + Sync + 'static,
    {
        self.slot_mut::<PostingRefinements>()
            .0
            .push(Arc::new(refine));
        self
    }
}

/// Runs the registered refinements on the movements `set` of `doc`.
pub(crate) fn refine(
    reads: &dyn PostingReads,
    doc: &Document,
    set: &mut MovementSet,
) -> Result<()> {
    let Some(all) = reads.app().slot::<PostingRefinements>() else {
        return Ok(());
    };
    for f in &all.0 {
        f(reads, doc, set)?;
    }
    Ok(())
}
