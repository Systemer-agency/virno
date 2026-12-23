//! What only the core lets a check report: an `ERROR` and a block.
//!
//! * **A platform adapter** ([`ReviewAdapter`]): the check of a platform crate that adapts a source
//!   which already says how severe its findings are and what they block (the problems of a form of
//!   the DPS block its export). Only [`crate::app::CoreBuilder::review_adapter`] registers it, and
//!   its remarks are built from the diagnostics of the source by [`Adapter::diagnostic`]. By its
//!   types, a module has neither a `CoreBuilder` nor an [`Adapter`] (whose constructor belongs to
//!   the core), so it cannot build such a remark.
//! * **A gate rejection** ([`Refusal`]): what the rules of the books with a gate (the approval of
//!   the statements, `Gate::Approve`) would reject now, evaluated by the core
//!   ([`ReviewCtx::refusals`]). It is the only `ERROR` and the only block that a module's review
//!   shows, and it comes from the gate, not from the module.

use std::sync::Arc;

use crate::error::Result;
use crate::platform::closing::{Diagnostic, Severity};
use crate::platform::integrity::Gate;

use super::{Remark, Review, ReviewCtx, ReviewMeta, ReviewScope};

/// The check of a platform crate that adapts a source which says how severe its findings are and
/// what they block (see the module documentation).
pub trait ReviewAdapter: Send + Sync {
    fn meta(&self) -> ReviewMeta;
    /// Finds the remarks of `scope` into `out`; only reads.
    fn run(&self, ctx: &ReviewCtx<'_>, scope: &ReviewScope, out: &mut Adapter) -> Result<()>;
}

/// What a platform adapter produces; the core creates it only for [`ReviewAdapter::run`].
pub struct Adapter {
    remarks: Vec<Remark>,
}

impl Adapter {
    /// An adapter for the unit tests of a crate of the platform (`test-stubs`: only the tests turn
    /// it on, a production build has none).
    #[cfg(feature = "test-stubs")]
    pub fn stub() -> Self {
        Adapter {
            remarks: Vec::new(),
        }
    }

    /// The remark for a source diagnostic: its severity, code, texts, link, deadline and table; an
    /// `ERROR` blocks `blocks_on_error` (`Gate::Approve` for the export of a form).
    pub fn diagnostic(&self, d: &Diagnostic, blocks_on_error: Option<Gate>) -> Remark {
        Remark::from_diagnostic(d, blocks_on_error)
    }

    /// The remark for a source problem that is not a diagnostic (a remark of a form package, whose
    /// own code is in the details of the remark), with the severity, the code of the remark and the
    /// text; an `ERROR` blocks `blocks_on_error`.
    pub fn problem(
        &self,
        severity: Severity,
        code: &str,
        message: String,
        blocks_on_error: Option<Gate>,
    ) -> Remark {
        Remark::of_problem(severity, code, message, blocks_on_error)
    }

    pub fn push(&mut self, r: Remark) {
        self.remarks.push(r);
    }
}

/// A gate rejection evaluated by the core: what a rule of the books with the gate would reject
/// now ([`ReviewCtx::refusals`]). Only the core creates it.
#[derive(Debug, Clone)]
pub struct Refusal {
    remark: Remark,
}

impl Refusal {
    pub(crate) fn new(remark: Remark) -> Self {
        Refusal { remark }
    }

    /// The remark of the refusal: `ERROR`, the gate it blocks, the code and the texts of the rule;
    /// the right is the source's of the review that shows it.
    pub fn remark(&self) -> Remark {
        self.remark.clone()
    }
}

/// A platform adapter as a review in the registry.
pub(crate) struct AdapterReview(pub(crate) Arc<dyn ReviewAdapter>);

impl Review for AdapterReview {
    fn meta(&self) -> ReviewMeta {
        let mut meta = self.0.meta();
        meta.adapter = true;
        meta
    }

    fn run(&self, ctx: &ReviewCtx<'_>, scope: &ReviewScope, out: &mut Vec<Remark>) -> Result<()> {
        let mut a = Adapter {
            remarks: Vec::new(),
        };
        self.0.run(ctx, scope, &mut a)?;
        out.extend(a.remarks);
        Ok(())
    }
}
