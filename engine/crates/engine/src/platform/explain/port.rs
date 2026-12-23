//! The port for presenting explanations: it turns a stored trace into what a user or an agent reads
//! (the «є пояснення» marks on the fields of a form, the subject that an entry and a cell of a
//! report name, the answer about a subject). The core computes, checks and keeps the traces in
//! every build: the checks Г1–Г7 and the `explanation:` expectations of the cases need them, and
//! the column «Розрахунок» and the printed calculations read them. The presentation is a module of
//! another edition (`ee-explanations`) that contributes the port.
//!
//! **Without the port** (the open build) nothing of an explanation reaches an answer: not
//! `fieldStates.<path>.explained` of `doc.get`, `doc.new` or `doc.recalculate`, not `gl[].explains`
//! of `doc.movements.get`, not `rows[].explain` of a report. The data stay as they are (the
//! `explain_subject` column of an entry, the `ReportRow::explain` of a module), so a database opens
//! in either build without a loss.

use kernel::Id;
use serde_json::Value;

use crate::InteractiveReads;
use crate::document::Document;
use crate::error::Result;

/// The presentation of the explanations (module docs): one provider (`Optional`; a second one is
/// D08).
#[engine_macros::scoped]
pub trait Explanations: Send + Sync {
    /// `fieldStates` of `doc`: `(path, explained)` of the subjects its stored version `stored`
    /// explains, when `doc` is that version as it is (none after any change of the form).
    fn field_marks(
        &self,
        ctx: &dyn InteractiveReads,
        doc: &Document,
        stored: Option<&Document>,
    ) -> Result<Vec<(String, bool)>>;

    /// The answers for the subjects `subjects` of version `version` of the document `doc`, as the
    /// card of an explanation reads them: one per subject, in their order. The checks of the cases
    /// judge them (Г2, Г3, Г6 of `golden_tests::explain::checks`).
    fn answers(
        &self,
        ctx: &dyn InteractiveReads,
        doc: &Id,
        version: i64,
        subjects: &[&str],
    ) -> Result<Vec<Result<Value>>>;

    /// The most bytes an answer may take (Г6): a longer one has its tables cut.
    fn budget(&self) -> usize;

    /// What the reading of the notice `code` rests on (its norm is `NoticeNorm::Reading`): the
    /// fields its norm gets in `notices.list` and its citation. `None` if nothing is named.
    fn reading_basis(&self, code: &str) -> Option<(serde_json::Map<String, Value>, String)>;
}

/// The presentation of explanations is an `Optional` platform extension point: without it the
/// concept «пояснення розрахунку» is absent from the answers (see the module doc).
// surface: the port Explanations — presents the stored traces (marks, the subjects of entries and
// cells, answers); without it no explanation reaches an answer
impl crate::platform::app::Point for dyn Explanations {
    type Item = dyn Explanations;
    type Arity = crate::platform::app::Optional;
    const NAME: &'static str = "explanations";

    // The contributor runs on behalf of its own module (the guard of the module tables).
    fn scoped(
        item: std::sync::Arc<dyn Explanations>,
        scope: crate::platform::acting::ModuleScope,
    ) -> std::sync::Arc<dyn Explanations> {
        std::sync::Arc::new(scope.wrap(item))
    }
}

impl<T: Explanations + 'static> crate::platform::app::Accepts<T> for dyn Explanations {
    fn item(value: T) -> std::sync::Arc<dyn Explanations> {
        std::sync::Arc::new(value)
    }
}

/// Whether the build presents explanations (a module contributes [`Explanations`]). Only then do
/// answers name the subjects of entries and of report cells.
pub fn presented(app: &crate::app::App) -> bool {
    app.port::<dyn Explanations>().is_some()
}

/// The JSON field of a reference to the law ([`kernel::trace::Basis`]) that says whether it was
/// checked against the primary source. Like the reading of a notice, it is part of what the
/// reference rests on. A build that presents explanations returns it; the open build leaves it out
/// of `meta.invariants`, `meta.policyOptions`, `review.check.list` and `notices.list` (a citation
/// written by hand keeps its words).
pub const CHECKED: &str = "verified";

/// Adjusts the reference to the law `norm` (JSON) to what the build `app` returns: without
/// [`CHECKED`] if the build does not present explanations.
pub fn present_norm(app: &crate::app::App, norm: &mut Value) {
    if !presented(app)
        && let Some(o) = norm.as_object_mut()
    {
        o.remove(CHECKED);
    }
}
