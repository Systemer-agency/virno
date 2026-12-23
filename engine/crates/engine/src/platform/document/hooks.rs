//! The owner of a document type on the model of an extension: one concept, one mechanism.
//! [`DocumentType::check`](crate::document::DocumentType::check),
//! [`DocumentType::fill`](crate::document::DocumentType::fill),
//! [`DocumentType::view`](crate::document::DocumentType::view) get only the reads of their phase
//! (bounded for `check` and `view`, interactive for `fill`), as the hooks of
//! [`crate::extension::Extension`] do, and report through [`DocChecks`] and [`DocView`];
//! [`DocumentType::after`](crate::document::DocumentType::after) gets the [`Event`] of the
//! transition.
//!
//! | method | when | was (the old hook) |
//! |---|---|---|
//! | `check(Phase::Edit)` | every JSON of the document (`doc.get`, `doc.save`, `doc.post` …): everything added is a warning of the response | `warnings` |
//! | `check(Phase::Commit)` | stage 2 of posting (and the probe of `doc.save {post}` with malformed values): errors block (1001); warnings are the warnings of the posting — the answer of the call that posted shows them beside those of `Edit` | `validate` |
//! | `check_books` | after `check` in [`Phase::Commit`] and [`Phase::Withdraw`] only, with the scans of [`crate::posting::PostingReads`]: the checks and the warnings that read the history of the books or other documents — never for the form (the form warns about the document itself; about other documents — «Потребує уваги» and the posting) | — |
//! | `check(Phase::Withdraw)` | stage 1 of unposting and of a deletion mark: errors block | `before_unpost` |
//! | `fill` | every recalculation, between the recalculation rules of the core | `recalc` |
//! | `view` | `fieldStates` of the document, after the generic states and before those of the extensions | `field_states` |
//! | `after` | in the transaction of a transition that replaces the movements (posting, unposting, a deletion mark of a posted document), before `after` of the extensions | `after_transition` |
//!
//! The old methods are gone from the trait: a type that still writes one does not compile (the
//! `compile_fail` examples of [`super::DocumentType`]). The default methods do nothing. The owner
//! reports on **any** of its fields: [`DocChecks`] has no `GUARDS`.

use crate::error::{Error, FieldError, Result};
use crate::field_states::FieldState;

pub use crate::platform::extension::{Event, Phase};

/// What [`super::DocumentType::check`] (and, as [`crate::catalog::CardChecks`],
/// [`crate::catalog::CatalogType::check`]) reports: errors and warnings in the order of the calls.
/// What they do depends on the phase: in [`Phase::Edit`] everything is a warning of the response;
/// in [`Phase::Commit`] and [`Phase::Withdraw`] the errors block (1001). The warnings of
/// [`Phase::Commit`] are shown after a posting by a user (`posting_warnings`); otherwise they are
/// dropped, as are those of [`Phase::Withdraw`] (the response shows the warnings of its own
/// [`Phase::Edit`]).
///
/// A check may also return an error: a non-validation error (`Error::business`, 1006) stops the
/// call; the messages of an `Error::Validation` it returns join the errors added here (after them).
pub struct DocChecks {
    phase: Phase,
    /// Whether the warnings are shown to anyone ([`DocChecks::shows_warnings`]).
    shows: bool,
    /// `(is an error, message)` in the order of the calls.
    out: Vec<(bool, FieldError)>,
}

impl DocChecks {
    pub(crate) fn new(phase: Phase) -> Self {
        DocChecks {
            phase,
            shows: phase == Phase::Edit,
            out: Vec::new(),
        }
    }

    /// The checks of a blocking phase (stage 2 of posting, stage 1 of unposting) collect errors
    /// only: the warnings of a posting are computed after it is sealed ([`posting_warnings`]).
    pub(crate) fn of_document(phase: Phase, _doc: &kernel::Id) -> Self {
        DocChecks {
            phase,
            shows: phase == Phase::Edit,
            out: Vec::new(),
        }
    }

    /// Checks of `phase` whose warnings are shown: the warning pass for a write made by a user
    /// ([`posting_warnings`], [`crate::catalog::save_warnings`]).
    pub(crate) fn showing(phase: Phase) -> Self {
        DocChecks {
            phase,
            shows: true,
            out: Vec::new(),
        }
    }

    /// The warnings added, in order (the errors are left out).
    pub(crate) fn warnings_only(self) -> Vec<FieldError> {
        self.out
            .into_iter()
            .filter_map(|(is_error, m)| (!is_error).then_some(m))
            .collect()
    }

    /// The phase of the check.
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// Whether a warning added now reaches anyone. It always does in [`Phase::Edit`] (the form) and
    /// never in [`Phase::Withdraw`]. In [`Phase::Commit`] it does only in the pass after the
    /// movements of a user's posting are written, whose response shows the warnings of the posting;
    /// the error stage before the write shows none. A warning that reads other documents or the
    /// history (in `check_books`) is computed only when this is `true`, so reposting a hundred
    /// documents after a backdated change does not pay for warnings nobody sees.
    pub fn shows_warnings(&self) -> bool {
        self.shows
    }

    /// An error on a field of the document, by any of its paths (`counterparty`, `goods[2].price`,
    /// or `""` for the whole document): `out.error(F.amount.error("…"))`,
    /// `out.error(T.goods.row_error(i, R.qty, "…"))`.
    pub fn error(&mut self, e: FieldError) -> &mut Self {
        self.out.push((true, e));
        self
    }

    /// Several errors, in order.
    pub fn errors(&mut self, es: impl IntoIterator<Item = FieldError>) -> &mut Self {
        self.out.extend(es.into_iter().map(|e| (true, e)));
        self
    }

    /// A notice from a catalogue of notices: its kind in the catalogue decides what it does. An
    /// information or a warning becomes a warning of the form; an error or a notice to confirm
    /// rejects the action (1001 with the code, the cause and the action from the catalogue). So the
    /// band of the form and the rejection of the action come from one function instead of two
    /// copies of a predicate: the code that creates the notice does not choose between a warning
    /// and [`DocChecks::error`], and there is no other way to add a warning.
    pub fn notice(&mut self, n: crate::notice::Notice) -> &mut Self {
        let refuses = n.refuses();
        if refuses || self.shows {
            self.out.push((refuses, n.into_field_error()));
        }
        self
    }

    /// A notice of a catalogue a verdict kept rendered (`DocJudgement::stale_calculation`: the
    /// judgement made it with `Notice::into_field_error`), shown as it was made.
    pub(crate) fn kept_notice(&mut self, n: FieldError) -> &mut Self {
        if self.shows {
            self.out.push((false, n));
        }
        self
    }

    /// Several notices, in order ([`DocChecks::notice`]).
    pub fn notices(&mut self, ns: impl IntoIterator<Item = crate::notice::Notice>) -> &mut Self {
        for n in ns {
            self.notice(n);
        }
        self
    }

    /// Returns every message of [`Phase::Edit`] in order, unless the call returned an error.
    pub(crate) fn into_warnings(self, res: Result<()>) -> Result<Vec<FieldError>> {
        res?;
        Ok(self.out.into_iter().map(|(_, m)| m).collect())
    }

    /// The outcome of [`Phase::Commit`] / [`Phase::Withdraw`] with the warnings added: as
    /// [`DocChecks::into_result`], and on success the warnings in order (the warnings of a
    /// posting).
    pub(crate) fn into_outcome(self, res: Result<()>) -> Result<Vec<FieldError>> {
        let warnings: Vec<FieldError> = self
            .out
            .iter()
            .filter(|(is_error, _)| !is_error)
            .map(|(_, m)| m.clone())
            .collect();
        self.into_result(res).map(|()| warnings)
    }

    /// The outcome of [`Phase::Commit`] / [`Phase::Withdraw`]: the result of the call if no error
    /// was added; otherwise the added errors followed by the messages of a returned
    /// `Error::Validation`. Any other returned error takes precedence.
    pub(crate) fn into_result(self, res: Result<()>) -> Result<()> {
        let mut errors: Vec<FieldError> = self
            .out
            .into_iter()
            .filter_map(|(is_error, m)| is_error.then_some(m))
            .collect();
        if errors.is_empty() {
            return res;
        }
        match res {
            Ok(()) => Err(Error::Validation { messages: errors }),
            Err(Error::Validation { messages }) => {
                errors.extend(messages);
                Err(Error::Validation { messages: errors })
            }
            Err(e) => Err(e),
        }
    }
}

/// What [`super::DocumentType::view`] adds to a document in the API (and
/// [`crate::catalog::CatalogType::view`] to a card, as [`crate::catalog::CardView`]): the states of
/// the fields (`fieldStates`; form-relative paths such as `filing`, `rows`, `goods/0/price`).
pub struct DocView {
    pub(crate) states: Vec<(String, FieldState)>,
}

impl DocView {
    pub(crate) fn new() -> Self {
        DocView { states: Vec::new() }
    }

    pub fn state(&mut self, path: impl Into<String>, state: FieldState) -> &mut Self {
        self.states.push((path.into(), state));
        self
    }

    /// Several states, in order.
    pub fn states(&mut self, states: impl IntoIterator<Item = (String, FieldState)>) -> &mut Self {
        self.states.extend(states);
        self
    }
}

/// [`super::DocumentType::check`], then [`super::DocumentType::check_books`], of `ty` in a
/// blocking phase ([`Phase::Commit`], [`Phase::Withdraw`]): `Err` with the errors; on success the
/// warnings (those of [`Phase::Commit`] are the warnings of the posting).
pub(crate) fn check_blocking(
    r: &dyn crate::posting::PostingReads,
    ty: &dyn super::DocumentType,
    doc: &super::Document,
    phase: Phase,
) -> Result<Vec<FieldError>> {
    let mut out = DocChecks::of_document(phase, &doc.id);
    let res = match ty.check(r, doc, phase, &mut out) {
        Ok(()) => ty.check_books(r, doc, phase, &mut out),
        e => e,
    };
    out.into_outcome(res)
}

/// The warnings of a user's posting of `doc`: runs [`super::DocumentType::check`] and
/// [`super::DocumentType::check_books`] of `ty` in [`Phase::Commit`] once more after the posting is
/// sealed (`r` reads its movements and its status in the transaction), so a warning may read the
/// rows the document has just written. The errors were already judged before the write (stage 2),
/// so the errors this pass adds are discarded.
pub(crate) fn posting_warnings(
    r: &dyn crate::posting::PostingReads,
    ty: &dyn super::DocumentType,
    doc: &super::Document,
) -> Result<Vec<FieldError>> {
    let mut out = DocChecks::showing(Phase::Commit);
    ty.check(r, doc, Phase::Commit, &mut out)?;
    ty.check_books(r, doc, Phase::Commit, &mut out)?;
    Ok(out.warnings_only())
}

/// [`super::DocumentType::check`] of `ty` in [`Phase::Edit`]: the warnings of the response.
pub(crate) fn check_edit(
    r: &dyn crate::posting::BoundedReads,
    ty: &dyn super::DocumentType,
    doc: &super::Document,
) -> Result<Vec<FieldError>> {
    let mut out = DocChecks::new(Phase::Edit);
    let res = ty.check(r, doc, Phase::Edit, &mut out);
    // Judges the stored version (the kept verdict of the document): shows as a warning before
    // «Провести» the rejection its posting will give, and reports a calculation that lags behind
    // its data. One trial runs per saved version and state of its inputs.
    if res.is_ok() && ty.judges() {
        let judged = r.document_judgement(doc)?;
        if let Some(reason) = judged.posting_refusal {
            out.notice(crate::notice::Notice::new(
                crate::platform::notices::PlatformNotice::DocumentStale,
                reason,
            ));
        }
        if let Some(kept) = judged.stale_calculation {
            out.kept_notice(kept);
        }
    }
    out.into_warnings(res)
}

/// [`super::DocumentType::view`] of `ty`: the states of the fields, in order.
pub(crate) fn view(
    r: &dyn crate::posting::BoundedReads,
    ty: &dyn super::DocumentType,
    doc: &super::Document,
) -> Result<Vec<(String, FieldState)>> {
    let mut out = DocView::new();
    ty.view(r, doc, &mut out)?;
    Ok(out.states)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A warning from a catalogue of notices on `path` (any code of the kind `WARNING`).
    fn warn(path: &str, text: &str) -> crate::notice::Notice {
        crate::notice::Notice::new(
            crate::platform::notices::PlatformNotice::ChoiceConditionUnmet,
            text,
        )
        .at(path)
    }

    fn fe(path: &str, text: &str) -> FieldError {
        FieldError::new(path, text)
    }

    #[test]
    fn a_blocking_check_without_added_errors_returns_the_call_as_it_is() {
        let business = DocChecks::new(Phase::Withdraw).into_result(Err(Error::business("frozen")));
        assert!(matches!(business, Err(Error::Business(m)) if m == "frozen"));
        // Even an empty validation error is returned unchanged.
        let empty = DocChecks::new(Phase::Commit).into_result(Err(Error::Validation {
            messages: Vec::new(),
        }));
        assert!(matches!(empty, Err(Error::Validation { messages }) if messages.is_empty()));
        // warnings never block
        let mut out = DocChecks::new(Phase::Commit);
        out.notice(warn("a", "w"));
        assert!(out.into_result(Ok(())).is_ok());
    }

    #[test]
    fn added_errors_come_before_the_returned_ones_and_another_error_wins() {
        let mut out = DocChecks::new(Phase::Commit);
        out.error(fe("a", "1"))
            .notice(warn("b", "w"))
            .errors([fe("c", "2")]);
        let res = out.into_result(Err(Error::Validation {
            messages: vec![fe("d", "3")],
        }));
        let Err(Error::Validation { messages }) = res else {
            panic!("validation expected: {res:?}");
        };
        let got: Vec<&str> = messages.iter().map(|m| m.field.as_str()).collect();
        assert_eq!(got, ["a", "c", "d"]);
        let mut out = DocChecks::new(Phase::Withdraw);
        out.error(fe("a", "1"));
        assert!(matches!(
            out.into_result(Err(Error::business("x"))),
            Err(Error::Business(_))
        ));
    }

    #[test]
    fn in_edit_everything_is_a_warning_in_the_order_of_the_calls() {
        let mut out = DocChecks::new(Phase::Edit);
        out.notice(warn("a", "1"))
            .error(fe("b", "2"))
            .notices([warn("c", "3")]);
        let got: Vec<String> = out
            .into_warnings(Ok(()))
            .unwrap()
            .into_iter()
            .map(|m| m.field)
            .collect();
        assert_eq!(got, ["a", "b", "c"]);
        assert!(
            DocChecks::new(Phase::Edit)
                .into_warnings(Err(Error::business("x")))
                .is_err()
        );
    }
}
